//! O VILAUNCHER se atualizando pelas releases de github.com/felipeandrade08/vilauncher.
//!
//! O Windows deixa renomear um .exe aberto: o atual vira `VILAUNCHER.old.exe`,
//! o novo assume o nome original, e o novo apaga o velho quando abre.

use std::path::{Path, PathBuf};

use crate::update::{self, Asset, Progress, Release};

pub const API: &str = "https://api.github.com/repos/felipeandrade08/vilauncher/releases?per_page=10";
pub const PAGE: &str = "https://github.com/felipeandrade08/vilauncher/releases";
pub const ASSET: &str = "VILAUNCHER.exe";

/// "v1.2.0" / "1.2" -> (1, 2, 0)
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let a = it.next()?.ok()?;
    let b = it.next().unwrap_or(Ok(0)).ok()?;
    let c = it.next().unwrap_or(Ok(0)).ok()?;
    Some((a, b, c))
}

/// Release estavel mais nova que `current` que tenha o VILAUNCHER.exe.
pub fn newer(releases: &[Release], current: &str) -> Option<(Release, Asset)> {
    let cur = parse_version(current)?;
    releases
        .iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let v = parse_version(&r.tag_name)?;
            let a = r.assets.iter().find(|a| a.name.eq_ignore_ascii_case(ASSET))?;
            (v > cur).then(|| (v, r.clone(), a.clone()))
        })
        .max_by_key(|(v, _, _)| *v)
        .map(|(_, r, a)| (r, a))
}

pub fn check(current: &str) -> Result<Option<(Release, Asset)>, String> {
    let list = update::fetch_url(API)?;
    Ok(newer(&list, current))
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name("VILAUNCHER.old.exe")
}

/// Apaga o .exe antigo deixado pela ultima atualizacao.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

/// Baixa, confere o SHA-256 e troca o .exe. Devolve o caminho do novo para abrir.
pub fn install(rel: &Release, asset: &Asset, progress: &Progress) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = exe.with_file_name("VILAUNCHER.new.exe");
    update::download(&asset.browser_download_url, &new, progress).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        if e.contains("criar") { format!("{e}\nA pasta do VILAUNCHER não aceita gravação: mova o launcher para outra pasta.") } else { e }
    })?;
    if let Err(e) = update::verify(rel, asset, &new) {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    swap(&exe, &new)?;
    Ok(exe)
}

/// Troca `exe` por `new` (com volta atras se der errado).
pub fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Não foi possível trocar o launcher: {e}"))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Não foi possível trocar o launcher: {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, pre: bool, asset: &str) -> Release {
        Release {
            tag_name: tag.into(),
            name: None,
            body: None,
            html_url: String::new(),
            prerelease: pre,
            draft: false,
            assets: vec![Asset { name: asset.into(), size: 1, browser_download_url: String::new(), digest: None }],
        }
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.0"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert_eq!(parse_version("v2.0.1-beta"), Some((2, 0, 1)));
        assert!(parse_version("latest").is_none());
        let list = vec![rel("v1.3.0", true, ASSET), rel("v1.2.1", false, ASSET), rel("v1.2.0", false, ASSET), rel("v1.4.0", false, "outro.zip")];
        assert_eq!(newer(&list, "1.1.0").unwrap().0.tag_name, "v1.2.1");
        assert!(newer(&list, "1.2.1").is_none());
    }

    #[test]
    fn swap_and_rollback() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("VILAUNCHER.exe");
        let new = t.path().join("VILAUNCHER.new.exe");
        std::fs::write(&exe, b"v1").unwrap();
        std::fs::write(&new, b"v2").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"v2");
        assert_eq!(std::fs::read(t.path().join("VILAUNCHER.old.exe")).unwrap(), b"v1");
        // novo inexistente: volta o original
        assert!(swap(&exe, &t.path().join("nao-existe.exe")).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"v2");
    }
}
