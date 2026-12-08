//! Hardware do PC: processador, memoria, placas de video, monitor e Windows.
//! Lido do registro e de chamadas simples do Windows (rapido, sem WMI).
//! Serve para mostrar o quadro "Seu PC" e para recomendar as configuracoes.

use crate::gpu::{self, Gpu};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

impl Display {
    pub fn label(&self) -> String {
        let name = match (self.width, self.height) {
            (3840, 2160) => " (4K)",
            (2560, 1440) => " (1440p)",
            (1920, 1080) => " (1080p)",
            (3440, 1440) => " (ultrawide)",
            _ => "",
        };
        if self.hz > 1 {
            format!("{}×{}{name} · {} Hz", self.width, self.height, self.hz)
        } else {
            format!("{}×{}{name}", self.width, self.height)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    /// Nome do processador (ex.: AMD Ryzen 7 5800X3D 8-Core Processor).
    pub cpu: Option<String>,
    /// Threads (processadores logicos).
    pub threads: u32,
    pub ram_bytes: u64,
    /// Ex.: Windows 11 Pro 24H2 (build 26100).
    pub os: Option<String>,
    /// Dedicadas primeiro (ver `gpu::list`).
    pub gpus: Vec<Gpu>,
    /// Monitor principal.
    pub display: Option<Display>,
}

/// Faixa geral do PC para o LarpCity, pela placa de video (o que mais pesa).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Sem placa dedicada: o jogo provavelmente nao roda.
    Unsupported,
    /// Dedicada com menos de 8 GB: no limite.
    Low,
    /// 8 a 15 GB: perfil Series S.
    Mid,
    /// 16 GB ou mais: perfil Series X.
    High,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Tier::Unsupported => "Abaixo do mínimo",
            Tier::Low => "No limite",
            Tier::Mid => "Bom",
            Tier::High => "Ótimo",
        }
    }
}

impl Hardware {
    pub fn detect() -> Self {
        let mut hw = detect_impl();
        hw.gpus = gpu::list();
        if hw.threads == 0 {
            hw.threads = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(0);
        }
        hw
    }

    /// Placa usada para jogar: a primeira dedicada, ou a integrada se for so ela.
    pub fn main_gpu(&self) -> Option<&Gpu> {
        self.gpus.first()
    }

    pub fn ram_gb(&self) -> u32 {
        ((self.ram_bytes as f64) / (1u64 << 30) as f64).round() as u32
    }

    pub fn tier(&self) -> Tier {
        match self.main_gpu() {
            None => Tier::Unsupported,
            Some(g) if g.integrated => Tier::Unsupported,
            Some(g) => match g.vram_gb() {
                0..=7 => Tier::Low,
                8..=15 => Tier::Mid,
                _ => Tier::High,
            },
        }
    }

    /// Texto para copiar e colar em pedidos de ajuda.
    pub fn summary(&self) -> String {
        let mut s = String::new();
        if let Some(os) = &self.os {
            s += &format!("Windows: {os}\n");
        }
        if let Some(cpu) = &self.cpu {
            s += &format!("Processador: {} ({} threads)\n", gpu::clean_name(cpu), self.threads);
        }
        if self.ram_bytes > 0 {
            s += &format!("Memória RAM: {} GB\n", self.ram_gb());
        }
        for g in &self.gpus {
            let kind = if g.integrated { "integrada" } else { "dedicada" };
            s += &format!("Placa de vídeo: {} — {} ({kind})", g.short_name(), g.vram_label());
            if let Some(d) = &g.driver {
                s += &format!(", driver {d}");
            }
            s += "\n";
        }
        if let Some(d) = &self.display {
            s += &format!("Monitor: {}\n", d.label());
        }
        s
    }
}

/// Monta o nome do Windows. O registro diz "Windows 10" ate no 11, entao
/// o numero do build decide (22000 ou mais = Windows 11).
pub fn windows_name(product: &str, display_version: Option<&str>, build: Option<u32>) -> String {
    let mut name = product.trim().to_string();
    if build.is_some_and(|b| b >= 22000) {
        name = name.replace("Windows 10", "Windows 11");
    }
    if let Some(v) = display_version.filter(|v| !v.is_empty()) {
        name += &format!(" {v}");
    }
    if let Some(b) = build {
        name += &format!(" (build {b})");
    }
    name
}

#[cfg(windows)]
fn detect_impl() -> Hardware {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut hw = Hardware::default();

    if let Ok(k) = hklm.open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", KEY_READ) {
        hw.cpu = k.get_value::<String, _>("ProcessorNameString").ok().map(|s| s.trim().to_string());
    }

    if let Ok(k) = hklm.open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ) {
        let product: String = k.get_value("ProductName").unwrap_or_else(|_| "Windows".into());
        let version: Option<String> = k.get_value("DisplayVersion").ok();
        let build: Option<u32> = k.get_value::<String, _>("CurrentBuildNumber").ok().and_then(|b| b.trim().parse().ok());
        hw.os = Some(windows_name(&product, version.as_deref(), build));
    }

    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            hw.ram_bytes = m.ullTotalPhys;
        }
    }

    unsafe {
        use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 && dm.dmPelsWidth > 0 {
            hw.display = Some(Display { width: dm.dmPelsWidth, height: dm.dmPelsHeight, hz: dm.dmDisplayFrequency });
        }
    }

    hw
}

#[cfg(not(windows))]
fn detect_impl() -> Hardware {
    // Fora do Windows (testes e desenvolvimento): o basico do Linux.
    let mut hw = Hardware::default();
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        hw.cpu = info.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string());
    }
    if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
        hw.ram_bytes = info
            .lines()
            .find(|l| l.starts_with("MemTotal"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<u64>().ok())
            .map(|kb| kb * 1024)
            .unwrap_or(0);
    }
    hw
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_from_build() {
        assert_eq!(windows_name("Windows 10 Pro", Some("24H2"), Some(26100)), "Windows 11 Pro 24H2 (build 26100)");
        assert_eq!(windows_name("Windows 10 Home", Some("22H2"), Some(19045)), "Windows 10 Home 22H2 (build 19045)");
        assert_eq!(windows_name("Windows 10 Pro", None, None), "Windows 10 Pro");
    }

    #[test]
    fn tiers() {
        let hw = |gpus: Vec<Gpu>| Hardware { gpus: gpu::sorted(gpus), ..Default::default() };
        assert_eq!(hw(vec![]).tier(), Tier::Unsupported);
        assert_eq!(hw(vec![Gpu::new("Intel(R) UHD Graphics 630", 128 << 20)]).tier(), Tier::Unsupported);
        assert_eq!(hw(vec![Gpu::new("NVIDIA GeForce GTX 1650", 4 << 30)]).tier(), Tier::Low);
        assert_eq!(hw(vec![Gpu::new("Intel(R) UHD Graphics", 128 << 20), Gpu::new("NVIDIA GeForce RTX 4070", 12 << 30)]).tier(), Tier::Mid);
        assert_eq!(hw(vec![Gpu::new("AMD Radeon RX 7900 XTX", 24 << 30)]).tier(), Tier::High);
    }

    #[test]
    fn summary_text() {
        let mut g = Gpu::new("NVIDIA GeForce RTX 4070", 12 << 30);
        g.driver = Some("566.36".into());
        let hw = Hardware {
            cpu: Some("AMD Ryzen(TM) 7 5800X3D 8-Core Processor".into()),
            threads: 16,
            ram_bytes: 32 << 30,
            os: Some("Windows 11 Pro 24H2 (build 26100)".into()),
            gpus: vec![g],
            display: Some(Display { width: 2560, height: 1440, hz: 165 }),
        };
        let s = hw.summary();
        assert!(s.contains("Processador: AMD Ryzen 7 5800X3D 8-Core Processor (16 threads)"), "{s}");
        assert!(s.contains("Memória RAM: 32 GB"));
        assert!(s.contains("RTX 4070 — 12 GB (dedicada), driver 566.36"));
        assert!(s.contains("Monitor: 2560×1440 (1440p) · 165 Hz"));
    }
}
