//! Placas de video instaladas e quanta VRAM cada uma tem (lido do registro,
//! que, ao contrario do WMI, nao trava em 4 GB).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vram_bytes: u64,
    pub vendor: Vendor,
    /// Placa integrada ao processador (usa a RAM do PC, nao tem VRAM propria).
    pub integrated: bool,
    /// Versao do driver como o fabricante mostra (ex.: NVIDIA 566.36, AMD 24.12.1).
    pub driver: Option<String>,
    /// Data do driver (como o Windows guarda, ex.: 12-5-2024).
    pub driver_date: Option<String>,
    /// Versao do pacote do driver como o Windows guarda (ex.: 32.0.16.2147):
    /// e a que o LarpCity usa para separar o cache de shaders.
    pub driver_raw: Option<String>,
}

impl Gpu {
    pub fn new(name: impl Into<String>, vram_bytes: u64) -> Self {
        let name = name.into();
        let vendor = vendor_of(&name);
        Self { integrated: is_integrated(&name, vendor), vendor, name, vram_bytes, driver: None, driver_date: None, driver_raw: None }
    }

    pub fn vram_gb(&self) -> u32 {
        ((self.vram_bytes as f64) / (1u64 << 30) as f64).round() as u32
    }

    /// VRAM para mostrar: "12 GB", ou "512 MB" quando e menos de 1 GB.
    pub fn vram_label(&self) -> String {
        if self.vram_bytes < (1 << 30) - (64 << 20) {
            format!("{} MB", self.vram_bytes >> 20)
        } else {
            format!("{} GB", self.vram_gb())
        }
    }

    /// Nome sem "(R)", "(TM)" e espacos repetidos.
    pub fn short_name(&self) -> String {
        clean_name(&self.name)
    }
}

pub fn clean_name(name: &str) -> String {
    let mut s = name.to_string();
    for t in ["(R)", "(r)", "(TM)", "(tm)", "(C)", "®", "™"] {
        s = s.replace(t, "");
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Placa integrada ao processador? Pelo nome, que e mais confiavel que a VRAM
/// (algumas APUs reservam varios GB da RAM e parecem dedicadas).
pub fn is_integrated(name: &str, vendor: Vendor) -> bool {
    let n = clean_name(name).to_ascii_lowercase();
    match vendor {
        Vendor::Nvidia => false,
        // Arc A/B (A770, B580...) sao dedicadas; "Arc Graphics", "Arc 140V", UHD, Iris sao integradas
        Vendor::Intel => !n.split_whitespace().any(|w| {
            let b = w.as_bytes();
            b.len() >= 4 && (b[0] == b'a' || b[0] == b'b') && b[1..4].iter().all(u8::is_ascii_digit)
        }),
        // RX, Radeon Pro W, Radeon VII e FirePro sao dedicadas; "Radeon Graphics", Vega 8, 780M sao integradas
        Vendor::Amd => !(n.contains(" rx ") || n.contains("rx ") || n.contains("pro w") || n.contains("radeon vii") || n.contains("firepro")),
        Vendor::Other => false,
    }
}

/// Converte a versao do driver do registro para a que a NVIDIA mostra
/// (32.0.15.6636 -> 566.36). Outras marcas ficam como estao.
pub fn nvidia_driver_version(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let digits = format!("{}{:0>4}", parts[2], parts[3]);
    if digits.len() < 5 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let last5 = &digits[digits.len() - 5..];
    let major: u32 = last5[..3].parse().ok()?;
    Some(format!("{major}.{}", &last5[3..]))
}

pub fn vendor_of(name: &str) -> Vendor {
    let n = name.to_ascii_lowercase();
    if n.contains("nvidia") || n.contains("geforce") || n.contains("rtx") || n.contains("gtx") {
        Vendor::Nvidia
    } else if n.contains("amd") || n.contains("radeon") {
        Vendor::Amd
    } else if n.contains("intel") {
        Vendor::Intel
    } else {
        Vendor::Other
    }
}

/// Todas as GPUs: dedicadas primeiro, depois a com mais VRAM.
pub fn list() -> Vec<Gpu> {
    sorted(list_impl())
}

/// Ordena e limpa a lista: tira adaptadores virtuais/basicos e repetidos.
/// Integradas ficam mesmo com VRAM 0 (o registro as vezes nao informa).
pub fn sorted(mut v: Vec<Gpu>) -> Vec<Gpu> {
    v.retain(|g| {
        let n = g.name.to_ascii_lowercase();
        (g.vram_bytes > 0 || g.integrated) && !n.contains("basic") && !n.contains("remote") && !n.contains("virtual") && !n.contains("parsec") && !n.contains("meta virtual")
    });
    v.sort_by(|a, b| a.integrated.cmp(&b.integrated).then(b.vram_bytes.cmp(&a.vram_bytes)));
    v.dedup_by(|a, b| a.name == b.name && a.vram_bytes == b.vram_bytes);
    v
}

#[cfg(windows)]
fn list_impl() -> Vec<Gpu> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut out = Vec::new();
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(CLASS, KEY_READ) else {
        return out;
    };
    for sub in class.enum_keys().flatten() {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(k) = class.open_subkey_with_flags(&sub, KEY_READ) else { continue };
        let name: String = k.get_value("DriverDesc").unwrap_or_default();
        let mut vram: u64 = k.get_value::<u64, _>("HardwareInformation.qwMemorySize").unwrap_or(0);
        if vram == 0 {
            if let Ok(raw) = k.get_raw_value("HardwareInformation.MemorySize") {
                if raw.bytes.len() >= 4 {
                    vram = u32::from_le_bytes([raw.bytes[0], raw.bytes[1], raw.bytes[2], raw.bytes[3]]) as u64;
                }
            }
        }
        if !name.is_empty() {
            let mut g = Gpu::new(name, vram);
            let raw: Option<String> = k.get_value("DriverVersion").ok();
            g.driver_raw = raw.clone();
            g.driver = match g.vendor {
                Vendor::Nvidia => raw.as_deref().and_then(nvidia_driver_version).or(raw),
                Vendor::Amd => k.get_value::<String, _>("RadeonSoftwareVersion").ok().or(raw),
                _ => raw,
            };
            g.driver_date = k.get_value("DriverDate").ok();
            out.push(g);
        }
    }
    out
}

/// Fora do Windows nao ha placa para ler. Para testar a interface:
/// `VILAUNCHER_FAKE_GPU="NVIDIA GeForce RTX 3070|8|32.0.16.2147;Intel(R) UHD Graphics|0"`
/// (o terceiro campo, opcional, e a versao do driver como o Windows guarda).
#[cfg(not(windows))]
fn list_impl() -> Vec<Gpu> {
    std::env::var("VILAUNCHER_FAKE_GPU")
        .unwrap_or_default()
        .split(';')
        .filter_map(|g| {
            let mut f = g.split('|');
            let (name, gb) = (f.next()?, f.next()?);
            let mut gpu = Gpu::new(name.trim(), gb.trim().parse::<u64>().ok()? << 30);
            if let Some(raw) = f.next().map(str::trim).filter(|r| !r.is_empty()) {
                gpu.driver_raw = Some(raw.to_string());
                gpu.driver = match gpu.vendor {
                    Vendor::Nvidia => nvidia_driver_version(raw).or(Some(raw.to_string())),
                    _ => Some(raw.to_string()),
                };
            }
            Some(gpu)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vendors() {
        assert_eq!(vendor_of("NVIDIA GeForce RTX 4070"), Vendor::Nvidia);
        assert_eq!(vendor_of("AMD Radeon RX 9070 XT"), Vendor::Amd);
        assert_eq!(vendor_of("Intel(R) UHD Graphics 770"), Vendor::Intel);
    }
    #[test]
    fn gb_rounding() {
        let g = Gpu::new("NVIDIA GeForce RTX 4070", 12 * (1 << 30) - 300 * (1 << 20));
        assert_eq!(g.vram_gb(), 12);
        assert_eq!(g.vram_label(), "12 GB");
        assert_eq!(Gpu::new("Intel(R) UHD Graphics", 128 << 20).vram_label(), "128 MB");
    }
    #[test]
    fn integrated_detection() {
        for n in ["Intel(R) UHD Graphics 770", "Intel(R) Iris(R) Xe Graphics", "Intel(R) Arc(TM) Graphics", "Intel(R) Arc(TM) 140V GPU (16GB)", "Intel(R) HD Graphics 620", "AMD Radeon(TM) Graphics", "AMD Radeon 780M Graphics", "AMD Radeon(TM) Vega 8 Graphics"] {
            assert!(Gpu::new(n, 512 << 20).integrated, "{n} deveria ser integrada");
        }
        for n in ["Intel(R) Arc(TM) A770 Graphics", "Intel(R) Arc(TM) B580 Graphics", "AMD Radeon RX 7800 XT", "Radeon RX Vega 64", "AMD Radeon Pro W7800", "NVIDIA GeForce RTX 3060", "NVIDIA GeForce GTX 1650"] {
            assert!(!Gpu::new(n, 8 << 30).integrated, "{n} deveria ser dedicada");
        }
    }
    #[test]
    fn dedicated_first() {
        // APU com 8 GB reservados nao passa na frente da placa dedicada
        let v = sorted(vec![Gpu::new("AMD Radeon 780M Graphics", 8 << 30), Gpu::new("NVIDIA GeForce RTX 4060 Laptop GPU", 8 << 30), Gpu::new("Microsoft Basic Display Adapter", 0)]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].vendor, Vendor::Nvidia);
        assert!(sorted(vec![Gpu::new("Intel(R) UHD Graphics", 0)]).len() == 1);
    }
    #[test]
    fn nvidia_driver() {
        assert_eq!(nvidia_driver_version("32.0.15.6636").as_deref(), Some("566.36"));
        assert_eq!(nvidia_driver_version("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(nvidia_driver_version("32.0.15.7602").as_deref(), Some("576.02"));
        assert_eq!(nvidia_driver_version("abc"), None);
    }
}
