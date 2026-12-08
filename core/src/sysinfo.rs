//! O que o PC tem: GPU, processador, memoria, monitor, bateria, e algumas
//! opcoes do Windows que pesam no desempenho (HAGS, Modo de Jogo, plano de energia).

use crate::gpu::{self, Gpu};

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PowerPlan {
    pub guid: String,
    pub name: String,
}

pub const PLAN_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const PLAN_HIGH: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const PLAN_ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcInfo {
    pub gpus: Vec<Gpu>,
    pub cpu: String,
    pub threads: usize,
    pub ram_gb: u32,
    pub display: Option<Display>,
    pub laptop: bool,
    pub on_battery: bool,
    /// Agendamento de GPU acelerado por hardware. `None` = nao deu para ler.
    pub hags: Option<bool>,
    pub game_mode: Option<bool>,
    pub power_plan: Option<PowerPlan>,
    /// GUID de um plano de alto desempenho que existe neste PC.
    pub fast_plan: Option<String>,
}

impl PcInfo {
    pub fn gpu(&self) -> Option<&Gpu> {
        self.gpus.first()
    }
    pub fn vram_gb(&self) -> u32 {
        self.gpu().map(|g| g.vram_gb()).unwrap_or(0)
    }
}

pub fn detect() -> PcInfo {
    let mut pc = PcInfo {
        gpus: gpu::list(),
        threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
        ..Default::default()
    };
    detect_windows(&mut pc);
    pc
}

/// Le a GUID do plano ativo na saida do `powercfg /getactivescheme`.
pub fn parse_powercfg_active(out: &str) -> Option<PowerPlan> {
    let line = out.lines().find(|l| l.contains('-') && l.contains('('))?;
    let guid = line
        .split_whitespace()
        .find(|w| w.len() == 36 && w.chars().filter(|c| *c == '-').count() == 4)?
        .to_ascii_lowercase();
    let name = line.split_once('(').and_then(|(_, r)| r.rsplit_once(')')).map(|(n, _)| n.trim().to_string()).unwrap_or_default();
    Some(PowerPlan { guid, name })
}

/// Melhor plano rapido listado no `powercfg /list`.
pub fn parse_powercfg_fast(list: &str) -> Option<String> {
    let l = list.to_ascii_lowercase();
    [PLAN_ULTIMATE, PLAN_HIGH].into_iter().find(|g| l.contains(g)).map(str::to_string)
}

pub fn is_fast_plan(guid: &str) -> bool {
    guid.eq_ignore_ascii_case(PLAN_HIGH) || guid.eq_ignore_ascii_case(PLAN_ULTIMATE)
}

#[cfg(windows)]
fn powercfg(args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powercfg").args(args).creation_flags(crate::winutil::CREATE_NO_WINDOW).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Plano de energia ativo agora.
#[cfg(windows)]
pub fn active_plan() -> Option<PowerPlan> {
    powercfg(&["/getactivescheme"]).and_then(|o| parse_powercfg_active(&o))
}

#[cfg(not(windows))]
pub fn active_plan() -> Option<PowerPlan> {
    None
}

/// Troca o plano de energia (nao precisa de administrador).
#[cfg(windows)]
pub fn set_power_plan(guid: &str) -> bool {
    powercfg(&["/setactive", guid]).is_some()
}

#[cfg(not(windows))]
pub fn set_power_plan(_guid: &str) -> bool {
    false
}

#[cfg(windows)]
fn detect_windows(pc: &mut PcInfo) {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            // a memoria "visivel" fica um pouco abaixo da instalada: arredonda
            pc.ram_gb = ((m.ullTotalPhys as f64) / (1u64 << 30) as f64).round() as u32;
        }
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
            pc.display = Some(Display { width: dm.dmPelsWidth, height: dm.dmPelsHeight, hz: dm.dmDisplayFrequency });
        }
        let mut ps: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut ps) != 0 {
            pc.laptop = ps.BatteryFlag != 128 && ps.BatteryFlag != 255;
            pc.on_battery = pc.laptop && ps.ACLineStatus == 0;
        }
    }
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    pc.cpu = hklm
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    pc.hags = hklm
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("HwSchMode").ok())
        .map(|v| v == 2);
    // Modo de Jogo vem ligado por padrao; so esta desligado se o valor for 0.
    pc.game_mode = Some(
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\GameBar")
            .ok()
            .and_then(|k| k.get_value::<u32, _>("AutoGameModeEnabled").ok())
            != Some(0),
    );
    pc.power_plan = powercfg(&["/getactivescheme"]).and_then(|o| parse_powercfg_active(&o));
    pc.fast_plan = powercfg(&["/list"]).and_then(|o| parse_powercfg_fast(&o));
}

#[cfg(not(windows))]
fn detect_windows(pc: &mut PcInfo) {
    // So para testar a interface fora do Windows: VILAUNCHER_FAKE_PC="RTX 4070|12|32|2560x1440@165"
    if let Ok(f) = std::env::var("VILAUNCHER_FAKE_PC") {
        let p: Vec<&str> = f.split('|').collect();
        if p.len() == 4 {
            let name = format!("NVIDIA GeForce {}", p[0]);
            pc.gpus = vec![Gpu { vendor: gpu::vendor_of(&name), name, vram_bytes: p[1].parse::<u64>().unwrap_or(8) << 30 }];
            pc.ram_gb = p[2].parse().unwrap_or(16);
            if let Some((wh, hz)) = p[3].split_once('@') {
                if let Some((w, h)) = wh.split_once('x') {
                    pc.display = Some(Display { width: w.parse().unwrap_or(1920), height: h.parse().unwrap_or(1080), hz: hz.parse().unwrap_or(60) });
                }
            }
            pc.cpu = "AMD Ryzen 7 7800X3D 8-Core Processor".into();
            pc.hags = Some(false);
            pc.game_mode = Some(true);
            pc.fast_plan = Some(PLAN_HIGH.into());
            pc.power_plan = Some(PowerPlan { guid: PLAN_BALANCED.into(), name: "Equilibrado".into() });
            return;
        }
    }
    if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
        if let Some(kb) = m.lines().find(|l| l.starts_with("MemTotal")).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()) {
            pc.ram_gb = ((kb as f64) / (1u64 << 20) as f64).round() as u32;
        }
    }
}

/// Liga o Modo de Jogo do Windows (nao precisa de administrador).
#[cfg(windows)]
pub fn enable_game_mode() -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Microsoft\GameBar").map_err(|e| e.to_string())?;
    k.set_value("AutoGameModeEnabled", &1u32).map_err(|e| e.to_string())?;
    k.set_value("AllowAutoGameMode", &1u32).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn enable_game_mode() -> Result<(), String> {
    Err("Só no Windows.".into())
}

/// Liga o HAGS (pede administrador; vale depois de reiniciar o PC).
pub fn enable_hags() -> Result<(), String> {
    let reg = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("reg.exe");
    let code = crate::winutil::run_elevated(&reg, r"add HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers /v HwSchMode /t REG_DWORD /d 2 /f")?;
    if code == 0 { Ok(()) } else { Err(format!("O reg.exe saiu com código {code}.")) }
}

/// Exclui so a pasta de pipelines do Windows Defender (opcao dos launchers oficiais).
pub fn defender_exclude(folder: &std::path::Path) -> Result<(), String> {
    let ps = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let p = folder.to_string_lossy().replace('\'', "''");
    let args = format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"Add-MpPreference -ExclusionPath '{p}'\"");
    let code = crate::winutil::run_elevated(&ps, &args)?;
    if code == 0 { Ok(()) } else { Err(format!("O Windows Defender recusou a exclusão (código {code}).")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Roda de verdade no Windows (CI): a deteccao nao pode quebrar.
    #[cfg(windows)]
    #[test]
    fn detect_on_windows() {
        let pc = detect();
        assert!(pc.threads > 0);
        assert!(pc.ram_gb >= 1, "{pc:?}");
        assert!(pc.game_mode.is_some());
        assert!(active_plan().is_some() || pc.power_plan.is_none());
        println!("{pc:#?}");
    }

    #[test]
    fn powercfg_parsing() {
        let pt = "GUID do Esquema de Energia: 381b4222-f694-41f0-9685-ff5bb260df2e  (Equilibrado)";
        let p = parse_powercfg_active(pt).unwrap();
        assert_eq!(p.guid, PLAN_BALANCED);
        assert_eq!(p.name, "Equilibrado");
        let list = "Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *\nPower Scheme GUID: 8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C  (High performance)";
        assert_eq!(parse_powercfg_fast(list).as_deref(), Some(PLAN_HIGH));
        assert!(is_fast_plan("8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C"));
        assert!(parse_powercfg_fast("Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e (Balanced)").is_none());
    }
}
