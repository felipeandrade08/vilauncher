//! Monitor do sistema durante o jogo: uso do processador e da RAM (Windows) e,
//! nas placas NVIDIA, uso, temperatura, memoria, consumo e clock pela NVML
//! (`nvml.dll`, a biblioteca do proprio driver, a mesma do nvidia-smi).
//!
//! Tudo e opcional: o que nao der para ler fica `None` e o painel nao mostra.
//! A temperatura do processador nao tem API publica no Windows sem driver
//! proprio (HWiNFO, LibreHardwareMonitor), entao nao entra aqui.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuStats {
    pub name: String,
    pub util_pct: Option<u32>,
    pub temp_c: Option<u32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub fan_pct: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysSample {
    /// Uso total do processador desde a amostra anterior.
    pub cpu_pct: Option<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub gpu: Option<GpuStats>,
}

/// Le o sistema. Crie um por sessao e chame `sample()` a cada ~1 s.
pub struct Monitor {
    prev_cpu: Option<(u64, u64)>,
    nvml: Option<nvml::Nvml>,
}

impl Monitor {
    /// `gpu_name`: a placa usada para jogar (para escolher a certa quando ha mais de uma NVIDIA).
    pub fn new(gpu_name: Option<&str>) -> Self {
        Self { prev_cpu: None, nvml: nvml::Nvml::open(gpu_name) }
    }

    pub fn has_gpu_sensors(&self) -> bool {
        self.nvml.is_some()
    }

    pub fn sample(&mut self) -> SysSample {
        let cpu_pct = cpu_times().and_then(|(idle, total)| {
            let pct = self.prev_cpu.and_then(|(pi, pt)| {
                let dt = total.saturating_sub(pt);
                (dt > 0).then(|| (100.0 * (1.0 - idle.saturating_sub(pi) as f64 / dt as f64)).clamp(0.0, 100.0) as f32)
            });
            self.prev_cpu = Some((idle, total));
            pct
        });
        let (ram_used, ram_total) = memory().unwrap_or((0, 0));
        SysSample { cpu_pct, ram_used, ram_total, gpu: self.nvml.as_ref().and_then(|n| n.stats()) }
    }
}

// ------------------------------------------------------------------ processador e memoria

/// (ocioso, total) em unidades do sistema, acumulado desde o boot.
#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
    let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // o tempo de kernel ja inclui o ocioso
    ok.then(|| (v(idle), v(kernel) + v(user)))
}

#[cfg(not(windows))]
fn cpu_times() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let nums: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    let idle = nums.get(3)? + nums.get(4).unwrap_or(&0);
    Some((idle, nums.iter().sum()))
}

/// (em uso, total) em bytes.
#[cfg(windows)]
fn memory() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then(|| (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys))
}

#[cfg(not(windows))]
fn memory() -> Option<(u64, u64)> {
    // para testar a interface: VILAUNCHER_FAKE_RAM="18.6,32" (GB usados, GB total)
    if let Some((u, t)) = std::env::var("VILAUNCHER_FAKE_RAM").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.trim().parse::<f64>(), b.trim().parse::<f64>()))) {
        let gb = |x: f64| (x * (1u64 << 30) as f64) as u64;
        return Some((gb(u.ok()?), gb(t.ok()?)));
    }
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let get = |k: &str| info.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|n| n.parse::<u64>().ok()).map(|kb| kb * 1024);
    let total = get("MemTotal:")?;
    Some((total - get("MemAvailable:").unwrap_or(0), total))
}

// ------------------------------------------------------------------ NVIDIA (NVML)

#[cfg(windows)]
mod nvml {
    use super::GpuStats;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Device = *mut c_void;
    type Ret = i32;
    const NVML_SUCCESS: Ret = 0;

    #[repr(C)]
    #[derive(Default)]
    struct Utilization {
        gpu: u32,
        memory: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }

    pub struct Nvml {
        dev: Device,
        name: String,
        temperature: Option<unsafe extern "C" fn(Device, u32, *mut u32) -> Ret>,
        utilization: Option<unsafe extern "C" fn(Device, *mut Utilization) -> Ret>,
        memory: Option<unsafe extern "C" fn(Device, *mut Memory) -> Ret>,
        power: Option<unsafe extern "C" fn(Device, *mut u32) -> Ret>,
        clock: Option<unsafe extern "C" fn(Device, u32, *mut u32) -> Ret>,
        fan: Option<unsafe extern "C" fn(Device, *mut u32) -> Ret>,
    }

    // O handle da NVML pode ser usado de qualquer thread (a biblioteca e thread-safe).
    unsafe impl Send for Nvml {}

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe fn sym<T: Copy>(lib: HMODULE, name: &str) -> Option<T> {
        let c = format!("{name}\0");
        let f = unsafe { GetProcAddress(lib, c.as_ptr()) }?;
        debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of_val(&f));
        // SAFETY: T e um ponteiro de funcao com a assinatura documentada no nvml.h.
        Some(unsafe { std::mem::transmute_copy::<_, T>(&f) })
    }

    impl Nvml {
        pub fn open(want: Option<&str>) -> Option<Self> {
            let mut lib = unsafe { LoadLibraryW(wide("nvml.dll").as_ptr()) };
            if lib.is_null() {
                let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
                lib = unsafe { LoadLibraryW(wide(&format!("{pf}\\NVIDIA Corporation\\NVSMI\\nvml.dll")).as_ptr()) };
            }
            if lib.is_null() {
                return None;
            }
            unsafe {
                let init: unsafe extern "C" fn() -> Ret = sym(lib, "nvmlInit_v2")?;
                if init() != NVML_SUCCESS {
                    return None;
                }
                let count: unsafe extern "C" fn(*mut u32) -> Ret = sym(lib, "nvmlDeviceGetCount_v2")?;
                let by_index: unsafe extern "C" fn(u32, *mut Device) -> Ret = sym(lib, "nvmlDeviceGetHandleByIndex_v2")?;
                let get_name: Option<unsafe extern "C" fn(Device, *mut u8, u32) -> Ret> = sym(lib, "nvmlDeviceGetName");
                let mut n = 0u32;
                if count(&mut n) != NVML_SUCCESS || n == 0 {
                    return None;
                }
                // a placa com o nome da principal; senao a primeira
                let mut chosen: Option<(Device, String)> = None;
                for i in 0..n {
                    let mut dev: Device = std::ptr::null_mut();
                    if by_index(i, &mut dev) != NVML_SUCCESS {
                        continue;
                    }
                    let mut buf = [0u8; 96];
                    let name = match get_name {
                        Some(f) if f(dev, buf.as_mut_ptr(), buf.len() as u32) == NVML_SUCCESS => {
                            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                            String::from_utf8_lossy(&buf[..end]).into_owned()
                        }
                        _ => String::new(),
                    };
                    let matches = want.is_some_and(|w| !name.is_empty() && w.to_ascii_lowercase().contains(&name.to_ascii_lowercase().replace("nvidia ", "")));
                    if chosen.is_none() || matches {
                        chosen = Some((dev, name));
                        if matches {
                            break;
                        }
                    }
                }
                let (dev, name) = chosen?;
                Some(Nvml {
                    dev,
                    name,
                    temperature: sym(lib, "nvmlDeviceGetTemperature"),
                    utilization: sym(lib, "nvmlDeviceGetUtilizationRates"),
                    memory: sym(lib, "nvmlDeviceGetMemoryInfo"),
                    power: sym(lib, "nvmlDeviceGetPowerUsage"),
                    clock: sym(lib, "nvmlDeviceGetClockInfo"),
                    fan: sym(lib, "nvmlDeviceGetFanSpeed"),
                })
            }
        }

        pub fn stats(&self) -> Option<GpuStats> {
            let d = self.dev;
            let mut g = GpuStats { name: self.name.clone(), ..Default::default() };
            unsafe {
                let mut v = 0u32;
                if let Some(f) = self.temperature
                    && f(d, 0 /* NVML_TEMPERATURE_GPU */, &mut v) == NVML_SUCCESS
                {
                    g.temp_c = Some(v);
                }
                let mut u = Utilization::default();
                if let Some(f) = self.utilization
                    && f(d, &mut u) == NVML_SUCCESS
                {
                    g.util_pct = Some(u.gpu.min(100));
                }
                let mut m = Memory::default();
                if let Some(f) = self.memory
                    && f(d, &mut m) == NVML_SUCCESS
                {
                    g.vram_used = m.used;
                    g.vram_total = m.total;
                }
                let mut mw = 0u32;
                if let Some(f) = self.power
                    && f(d, &mut mw) == NVML_SUCCESS
                {
                    g.power_w = Some(mw as f32 / 1000.0);
                }
                let mut mhz = 0u32;
                if let Some(f) = self.clock
                    && f(d, 0 /* NVML_CLOCK_GRAPHICS */, &mut mhz) == NVML_SUCCESS
                {
                    g.clock_mhz = Some(mhz);
                }
                let mut fan = 0u32;
                if let Some(f) = self.fan
                    && f(d, &mut fan) == NVML_SUCCESS
                {
                    g.fan_pct = Some(fan);
                }
            }
            (g.temp_c.is_some() || g.util_pct.is_some() || g.vram_total > 0).then_some(g)
        }
    }
}

/// Fora do Windows nao ha NVML. Para testar a interface:
/// `VILAUNCHER_FAKE_NVML="98,72,9.1,12,280"` (uso %, °C, GB usados, GB total, W).
#[cfg(not(windows))]
mod nvml {
    use super::GpuStats;

    pub struct Nvml {
        name: String,
        v: Vec<f32>,
    }

    impl Nvml {
        pub fn open(want: Option<&str>) -> Option<Self> {
            let v: Vec<f32> = std::env::var("VILAUNCHER_FAKE_NVML").ok()?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (v.len() >= 5).then(|| Nvml { name: want.unwrap_or("GPU").to_string(), v })
        }

        pub fn stats(&self) -> Option<GpuStats> {
            // um pouco de variacao para o painel parecer vivo
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 4).unwrap_or(0) as f32;
            Some(GpuStats {
                name: self.name.clone(),
                util_pct: Some((self.v[0] - t).max(0.0) as u32),
                temp_c: Some((self.v[1] + t) as u32),
                vram_used: (self.v[2] * (1u64 << 30) as f32) as u64,
                vram_total: (self.v[3] * (1u64 << 30) as f32) as u64,
                power_w: Some(self.v[4] - t * 3.0),
                clock_mhz: Some(1905),
                fan_pct: Some(62),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_cpu_and_ram() {
        let mut m = Monitor::new(None);
        let a = m.sample();
        assert_eq!(a.cpu_pct, None, "a primeira amostra so guarda a base");
        std::thread::sleep(std::time::Duration::from_millis(120));
        let b = m.sample();
        if cfg!(target_os = "linux") {
            assert!(b.cpu_pct.is_some());
            assert!(b.ram_total > 0 && b.ram_used <= b.ram_total);
        }
    }
}

// ------------------------------------------------------------------ programas

/// Memoria que um programa usa agora (somando todos os processos com o mesmo nome).
#[derive(Clone, Debug, PartialEq)]
pub struct ProcMem {
    pub name: String,
    pub bytes: u64,
    pub count: u32,
}

/// Processos do proprio Windows e do jogo: nao adianta sugerir fechar.
const NOT_CLOSABLE: &[&str] = &[
    "system", "registry", "memory compression", "secure system", "smss.exe", "csrss.exe", "wininit.exe", "services.exe",
    "lsass.exe", "winlogon.exe", "dwm.exe", "svchost.exe", "fontdrvhost.exe", "explorer.exe", "msmpeng.exe",
    "larp.exe", "vilauncher.exe", "game_scarlett_master.exe",
];

/// Junta por nome, tira o que nao da para fechar e devolve os `n` maiores.
pub fn group_top(list: impl IntoIterator<Item = (String, u64)>, n: usize) -> Vec<ProcMem> {
    let mut by: std::collections::HashMap<String, ProcMem> = std::collections::HashMap::new();
    for (name, bytes) in list {
        let key = name.to_ascii_lowercase();
        if NOT_CLOSABLE.contains(&key.as_str()) || bytes == 0 {
            continue;
        }
        let e = by.entry(key).or_insert(ProcMem { name, bytes: 0, count: 0 });
        e.bytes += bytes;
        e.count += 1;
    }
    let mut v: Vec<ProcMem> = by.into_values().collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    v.truncate(n);
    v
}

/// Os programas que mais usam memoria agora. So le: nao mexe em nada.
pub fn top_processes(n: usize) -> Vec<ProcMem> {
    group_top(process_memory(), n)
}

#[cfg(windows)]
fn process_memory() -> Vec<(String, u64)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = Vec::new();
    // SAFETY: chamadas do Windows com estruturas do tamanho que pedem; os handles sao fechados.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
            if !h.is_null() {
                let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                if K32GetProcessMemoryInfo(h, &mut m, m.cb) != 0 {
                    out.push((name, m.WorkingSetSize as u64));
                }
                CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// Para testar a interface: `VILAUNCHER_FAKE_PROCS="chrome.exe:2.1;chrome.exe:0.6;Discord.exe:0.8"` (GB).
#[cfg(not(windows))]
fn process_memory() -> Vec<(String, u64)> {
    std::env::var("VILAUNCHER_FAKE_PROCS")
        .unwrap_or_default()
        .split(';')
        .filter_map(|p| {
            let (n, gb) = p.rsplit_once(':')?;
            Some((n.trim().to_string(), (gb.trim().parse::<f64>().ok()? * (1u64 << 30) as f64) as u64))
        })
        .collect()
}

#[cfg(test)]
mod proc_tests {
    use super::*;
    #[test]
    fn groups_and_skips_windows_and_game() {
        let g = 1u64 << 30;
        let top = group_top(
            [
                ("chrome.exe".to_string(), 2 * g),
                ("Chrome.exe".to_string(), g),
                ("Discord.exe".to_string(), g / 2),
                ("larp.exe".to_string(), 9 * g),
                ("svchost.exe".to_string(), g),
                ("obs64.exe".to_string(), g),
                ("zero.exe".to_string(), 0),
            ],
            2,
        );
        assert_eq!(top.len(), 2);
        assert_eq!((top[0].name.as_str(), top[0].bytes, top[0].count), ("chrome.exe", 3 * g, 2));
        assert_eq!(top[1].name, "obs64.exe");
    }
}
