//! O cache de shaders do LarpCity e a versao do driver da placa.
//!
//! O jogo guarda os pipelines compilados em `cache\pipelines\` numa pasta
//! por placa e por versao do driver:
//! `blobs-windows-v1-<placa (blake3)>-<driver (16 hex)>-plain`. O driver e a
//! versao do pacote que o Windows guarda (32.0.16.2147) em quatro partes de
//! 16 bits. Quando o driver muda, a pasta antiga deixa de servir e o jogo
//! compila tudo de novo, o que leva de 10 a 30 minutos. Daqui o launcher
//! sabe avisar antes de abrir o jogo.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

const PREFIX: &str = "blobs-windows-v1-";

/// Uma pasta de pipelines compilados.
#[derive(Clone, Debug, PartialEq)]
pub struct BlobDir {
    pub path: PathBuf,
    /// Identidade da placa (blake3 do id e do caminho do dispositivo).
    pub adapter: String,
    /// Versao do driver em que foi compilada.
    pub driver: u64,
    /// Ultima vez que o jogo mexeu nela (o manifesto, ou a propria pasta).
    pub modified: Option<SystemTime>,
}

/// O que o cache diz sobre o driver de agora.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Nada compilado ainda (primeira abertura) ou o driver nao foi lido.
    Unknown,
    /// Ha shaders compilados com este driver.
    Ready,
    /// Tudo o que esta compilado e de outro driver: o jogo vai compilar de novo.
    DriverChanged { previous: u64, current: u64 },
}

/// `32.0.16.2147` -> `0x0020_0000_0010_0863`, como o LarpCity nomeia a pasta.
pub fn driver_u64(raw: &str) -> Option<u64> {
    let parts: Vec<u16> = raw.trim().split('.').map(|p| p.parse::<u16>().ok()).collect::<Option<_>>()?;
    let [a, b, c, d] = parts[..] else { return None };
    Some((a as u64) << 48 | (b as u64) << 32 | (c as u64) << 16 | d as u64)
}

/// A versao como o Windows mostra (32.0.16.2147).
pub fn driver_raw(v: u64) -> String {
    format!("{}.{}.{}.{}", v >> 48, (v >> 32) & 0xffff, (v >> 16) & 0xffff, v & 0xffff)
}

/// A versao como o fabricante mostra (NVIDIA 621.47; as outras como o Windows).
pub fn driver_label(v: u64, nvidia: bool) -> String {
    let raw = driver_raw(v);
    if nvidia { crate::gpu::nvidia_driver_version(&raw).unwrap_or(raw) } else { raw }
}

fn parse_name(name: &str) -> Option<(String, u64)> {
    let rest = name.strip_prefix(PREFIX)?.strip_suffix("-plain")?;
    let (adapter, driver) = rest.split_once('-')?;
    if adapter.len() != 64 || !adapter.bytes().all(|b| b.is_ascii_hexdigit()) || driver.len() != 16 {
        return None;
    }
    Some((adapter.to_string(), u64::from_str_radix(driver, 16).ok()?))
}

/// As pastas de pipelines em `cache\pipelines`, a mais recente primeiro.
pub fn list(cache: &Path) -> Vec<BlobDir> {
    let Ok(rd) = std::fs::read_dir(cache.join("pipelines")) else { return Vec::new() };
    let mut out: Vec<BlobDir> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let (adapter, driver) = parse_name(&e.file_name().to_string_lossy())?;
            let path = e.path();
            let modified = std::fs::metadata(path.join("warm-manifest-v1.bin"))
                .or_else(|_| e.metadata())
                .and_then(|m| m.modified())
                .ok();
            Some(BlobDir { path, adapter, driver, modified })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// Compara o driver de agora (`32.0.16.2147`) com o que ja esta compilado.
pub fn state(dirs: &[BlobDir], current_raw: Option<&str>) -> State {
    let Some(current) = current_raw.and_then(driver_u64) else { return State::Unknown };
    let Some(newest) = dirs.first() else { return State::Unknown };
    if dirs.iter().any(|d| d.driver == current) {
        State::Ready
    } else {
        State::DriverChanged { previous: newest.driver, current }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "fec0db284bd2fd752fac02a04a8eeff45834b7cdccc0ac86acd9628d61e4fd53";

    #[test]
    fn driver_numbers() {
        assert_eq!(driver_u64("32.0.16.2147"), Some(0x0020_0000_0010_0863));
        assert_eq!(driver_u64("32.0.16.2124"), Some(0x0020_0000_0010_084c));
        assert_eq!(driver_u64("32.0.16"), None);
        assert_eq!(driver_u64("abc"), None);
        assert_eq!(driver_raw(0x0020_0000_0010_0863), "32.0.16.2147");
        assert_eq!(driver_label(0x0020_0000_0010_0863, true), "621.47");
        assert_eq!(driver_label(0x0020_0000_0010_084c, true), "621.24");
    }

    #[test]
    fn folder_names() {
        assert_eq!(parse_name(&format!("{PREFIX}{A}-0020000000100863-plain")), Some((A.to_string(), 0x0020_0000_0010_0863)));
        assert_eq!(parse_name(&format!("{PREFIX}{A}-0020000000100863-pix")), None);
        assert_eq!(parse_name("blobs-pix"), None);
    }

    #[test]
    fn changed_driver_is_noticed() {
        let tmp = std::env::temp_dir().join(format!("vl-sc-{}", std::process::id()));
        let p = tmp.join("pipelines");
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(state(&list(&tmp), Some("32.0.16.2147")), State::Unknown);
        std::fs::create_dir_all(p.join(format!("{PREFIX}{A}-002000000010084c-plain"))).unwrap();
        std::fs::create_dir_all(p.join("blobs-pix")).unwrap();
        let dirs = list(&tmp);
        assert_eq!(dirs.len(), 1);
        assert_eq!(
            state(&dirs, Some("32.0.16.2147")),
            State::DriverChanged { previous: 0x0020_0000_0010_084c, current: 0x0020_0000_0010_0863 }
        );
        assert_eq!(state(&dirs, Some("32.0.16.2124")), State::Ready);
        assert_eq!(state(&dirs, None), State::Unknown);
        std::fs::create_dir_all(p.join(format!("{PREFIX}{A}-0020000000100863-plain"))).unwrap();
        assert_eq!(state(&list(&tmp), Some("32.0.16.2147")), State::Ready);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
