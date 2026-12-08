//! Mods da pasta `Larp\mods\` (.dll / .asi). Desligar = renomear para
//! `nome.dll.desligado`, entao nada e apagado.

use std::path::{Path, PathBuf};

use crate::Runtime;

pub const OFF_SUFFIX: &str = ".desligado";

#[derive(Clone, Debug, PartialEq)]
pub struct Mod {
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub bytes: u64,
}

pub fn dir(rt: &Runtime) -> PathBuf {
    rt.root.join("mods")
}

fn is_mod_name(n: &str) -> Option<(String, bool)> {
    let l = n.to_ascii_lowercase();
    let (base, enabled) = match l.strip_suffix(OFF_SUFFIX) {
        Some(_) => (&n[..n.len() - OFF_SUFFIX.len()], false),
        None => (n, true),
    };
    let lb = base.to_ascii_lowercase();
    (lb.ends_with(".dll") || lb.ends_with(".asi")).then(|| (base.to_string(), enabled))
}

pub fn list(rt: &Runtime) -> Vec<Mod> {
    let Ok(rd) = std::fs::read_dir(dir(rt)) else { return Vec::new() };
    let mut v: Vec<Mod> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let (name, enabled) = is_mod_name(&file)?;
            Some(Mod { name, enabled, bytes: e.metadata().map(|m| m.len()).unwrap_or(0), path: e.path() })
        })
        .collect();
    v.sort_by_key(|m| m.name.to_lowercase());
    v
}

/// Liga ou desliga um mod renomeando o arquivo.
pub fn set_enabled(m: &Mod, on: bool) -> Result<PathBuf, String> {
    if m.enabled == on {
        return Ok(m.path.clone());
    }
    let parent = m.path.parent().unwrap_or(Path::new("."));
    let target = if on { parent.join(&m.name) } else { parent.join(format!("{}{OFF_SUFFIX}", m.name)) };
    if target.exists() {
        return Err(format!("Já existe um arquivo {}.", target.display()));
    }
    std::fs::rename(&m.path, &target).map_err(|e| format!("Não foi possível renomear {} (o jogo está aberto?): {e}", m.name))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_toggle() {
        let t = tempfile::tempdir().unwrap();
        let rt = Runtime::new(t.path());
        std::fs::create_dir_all(dir(&rt)).unwrap();
        std::fs::write(dir(&rt).join("Trainer.asi"), b"x").unwrap();
        std::fs::write(dir(&rt).join("cam.dll.desligado"), b"yy").unwrap();
        std::fs::write(dir(&rt).join("leia.txt"), b"z").unwrap();
        let l = list(&rt);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].name.as_str(), l[0].enabled), ("cam.dll", false));
        assert_eq!((l[1].name.as_str(), l[1].enabled), ("Trainer.asi", true));
        set_enabled(&l[1], false).unwrap();
        set_enabled(&l[0], true).unwrap();
        assert!(dir(&rt).join("Trainer.asi.desligado").is_file());
        assert!(dir(&rt).join("cam.dll").is_file());
    }
}
