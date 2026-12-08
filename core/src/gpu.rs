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
}

impl Gpu {
    pub fn vram_gb(&self) -> u32 {
        ((self.vram_bytes as f64) / (1u64 << 30) as f64).round() as u32
    }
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

/// Todas as GPUs, a com mais VRAM primeiro.
pub fn list() -> Vec<Gpu> {
    let mut v = list_impl();
    v.retain(|g| g.vram_bytes > 0 && !g.name.to_ascii_lowercase().contains("basic"));
    v.sort_by(|a, b| b.vram_bytes.cmp(&a.vram_bytes));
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
            out.push(Gpu { vendor: vendor_of(&name), name, vram_bytes: vram });
        }
    }
    out
}

#[cfg(not(windows))]
fn list_impl() -> Vec<Gpu> {
    Vec::new()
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
        let g = Gpu { name: "x".into(), vram_bytes: 12 * (1 << 30) - 300 * (1 << 20), vendor: Vendor::Nvidia };
        assert_eq!(g.vram_gb(), 12);
    }
}
