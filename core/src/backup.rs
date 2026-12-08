//! Backup e restauracao dos saves (pasta `data\7952987A`).
//!
//! Cada backup e uma copia da pasta inteira (saves\ e storage\ juntos, como a
//! documentacao do LarpCity pede) em `Larp\backups\saves-AAAA-MM-DD_HH-MM-SS-motivo`.
//! Logs (*.log) ficam de fora. Mantem os `KEEP` mais recentes.

use std::path::{Path, PathBuf};

use crate::Runtime;

pub const KEEP: usize = 12;
const FINGERPRINT: &str = ".vilauncher-fingerprint";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Play,
    Update,
    Manual,
    BeforeRestore,
}

impl Reason {
    fn slug(self) -> &'static str {
        match self {
            Reason::Play => "ao-jogar",
            Reason::Update => "antes-atualizar",
            Reason::Manual => "manual",
            Reason::BeforeRestore => "antes-restaurar",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Reason::Play => "Ao jogar",
            Reason::Update => "Antes de atualizar",
            Reason::Manual => "Manual",
            Reason::BeforeRestore => "Antes de restaurar",
        }
    }
    fn from_slug(s: &str) -> Option<Self> {
        [Reason::Play, Reason::Update, Reason::Manual, Reason::BeforeRestore].into_iter().find(|r| r.slug() == s)
    }
}

#[derive(Clone, Debug)]
pub struct Backup {
    pub path: PathBuf,
    /// "08/12/2026 02:31"
    pub when: String,
    pub reason: Option<Reason>,
    pub bytes: u64,
    pub files: usize,
}

pub fn backups_dir(rt: &Runtime) -> PathBuf {
    rt.root.join("backups")
}

fn is_log(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log"))
}

/// Lista arquivos (caminho relativo, tamanho, segundos de modificacao), sem logs.
fn walk(root: &Path) -> Vec<(PathBuf, u64, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() && !is_log(&p) && p.file_name().is_some_and(|n| n != FINGERPRINT) {
                let m = e.metadata().ok();
                let size = m.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = m
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push((rel.to_path_buf(), size, mtime));
                }
            }
        }
    }
    out.sort();
    out
}

/// Impressao digital dos saves: muda quando algum arquivo muda.
fn fingerprint(root: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (p, size, _) in walk(root) {
        h.update(p.to_string_lossy().replace('\\', "/").as_bytes());
        h.update(size.to_le_bytes());
        // conteudo: saves sao pequenos, e mtime muda ao copiar; usar o conteudo e o certo
        if let Ok(bytes) = std::fs::read(root.join(&p)) {
            h.update(Sha256::digest(&bytes));
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<(u64, usize)> {
    let mut bytes = 0;
    let mut n = 0;
    for (rel, size, _) in walk(from) {
        let dest = to.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from.join(&rel), &dest)?;
        bytes += size;
        n += 1;
    }
    Ok((bytes, n))
}

/// Tem algum save para guardar?
pub fn has_saves(rt: &Runtime) -> bool {
    !walk(&rt.saves()).is_empty()
}

/// Faz um backup. Com `only_if_changed`, nao repete se nada mudou desde o ultimo.
/// Devolve `Ok(None)` quando nao havia o que copiar.
pub fn create(rt: &Runtime, reason: Reason, only_if_changed: bool, stamp: &str) -> Result<Option<Backup>, String> {
    let src = rt.saves();
    if !has_saves(rt) {
        return Ok(None);
    }
    let fp = fingerprint(&src);
    if only_if_changed {
        if let Some(last) = list(rt).first() {
            if std::fs::read_to_string(last.path.join(FINGERPRINT)).is_ok_and(|f| f.trim() == fp) {
                return Ok(None);
            }
        }
    }
    let dir = backups_dir(rt);
    let mut dest = dir.join(format!("saves-{stamp}-{}", reason.slug()));
    let mut i = 2;
    while dest.exists() {
        dest = dir.join(format!("saves-{stamp}-{}-{i}", reason.slug()));
        i += 1;
    }
    let tmp = dest.with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let (bytes, files) = copy_tree(&src, &tmp).map_err(|e| format!("Não foi possível copiar os saves: {e}"))?;
    std::fs::write(tmp.join(FINGERPRINT), &fp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    prune(rt, KEEP);
    Ok(Some(Backup { when: pretty(stamp), reason: Some(reason), bytes, files, path: dest }))
}

/// "2026-12-08_02-31-05" -> "08/12/2026 02:31"
fn pretty(stamp: &str) -> String {
    let (d, t) = stamp.split_once('_').unwrap_or((stamp, ""));
    let dp: Vec<&str> = d.split('-').collect();
    let tp: Vec<&str> = t.split('-').collect();
    if dp.len() == 3 && tp.len() >= 2 {
        format!("{}/{}/{} {}:{}", dp[2], dp[1], dp[0], tp[0], tp[1])
    } else {
        stamp.to_string()
    }
}

/// Backups do mais novo para o mais antigo.
pub fn list(rt: &Runtime) -> Vec<Backup> {
    let Ok(rd) = std::fs::read_dir(backups_dir(rt)) else { return Vec::new() };
    let mut v: Vec<Backup> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix("saves-")?;
            if rest.ends_with(".tmp") || rest.len() < 19 {
                return None;
            }
            let stamp = &rest[..19];
            let reason = rest[19..].trim_start_matches('-').split('-').collect::<Vec<_>>();
            // motivo pode ter hifens ("ao-jogar"); tira um sufixo numerico "-2"
            let mut parts = reason;
            if parts.last().is_some_and(|p| p.chars().all(|c| c.is_ascii_digit())) {
                parts.pop();
            }
            let files = walk(&e.path());
            Some(Backup {
                when: pretty(stamp),
                reason: Reason::from_slug(&parts.join("-")),
                bytes: files.iter().map(|f| f.1).sum(),
                files: files.len(),
                path: e.path(),
            })
        })
        .collect();
    v.sort_by(|a, b| b.path.file_name().cmp(&a.path.file_name()));
    v
}

pub fn prune(rt: &Runtime, keep: usize) {
    for old in list(rt).into_iter().skip(keep) {
        let _ = std::fs::remove_dir_all(old.path);
    }
}

/// Restaura um backup. Antes, guarda os saves atuais (motivo "antes de restaurar").
/// A troca e feita por renomeacao, entao nunca fica uma pasta pela metade.
pub fn restore(rt: &Runtime, backup: &Backup, stamp: &str) -> Result<(), String> {
    if !backup.path.is_dir() {
        return Err("Esse backup não existe mais.".into());
    }
    create(rt, Reason::BeforeRestore, false, stamp)?;
    let saves = rt.saves();
    let parent = saves.parent().ok_or("caminho inválido")?.to_path_buf();
    std::fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let incoming = parent.join(format!("{}.restaurando", crate::TITLE_ID));
    let _ = std::fs::remove_dir_all(&incoming);
    copy_tree(&backup.path, &incoming).map_err(|e| format!("Falha ao copiar o backup: {e}"))?;
    // logs atuais (crashes.log) continuam na pasta
    for (rel, _, _) in walk_logs(&saves) {
        let _ = std::fs::create_dir_all(incoming.join(&rel).parent().unwrap_or(&incoming));
        let _ = std::fs::copy(saves.join(&rel), incoming.join(&rel));
    }
    let old = parent.join(format!("{}.antigo", crate::TITLE_ID));
    let _ = std::fs::remove_dir_all(&old);
    if saves.exists() {
        std::fs::rename(&saves, &old).map_err(|e| format!("Não foi possível trocar os saves (o jogo está aberto?): {e}"))?;
    }
    if let Err(e) = std::fs::rename(&incoming, &saves) {
        let _ = std::fs::rename(&old, &saves); // desfaz
        return Err(format!("Não foi possível trocar os saves: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn walk_logs(root: &Path) -> Vec<(PathBuf, u64, u64)> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    rd.flatten()
        .filter(|e| is_log(&e.path()) && e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (PathBuf::from(e.file_name()), 0, 0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, Runtime) {
        let t = tempfile::tempdir().unwrap();
        let rt = Runtime::new(t.path().join("Larp"));
        fs::create_dir_all(rt.saves().join("saves")).unwrap();
        fs::create_dir_all(rt.saves().join("storage")).unwrap();
        fs::write(rt.saves().join("saves/slot1"), b"progresso 1").unwrap();
        fs::write(rt.saves().join("storage/profile"), b"perfil").unwrap();
        fs::write(rt.saves().join("crashes.log"), b"log antigo").unwrap();
        (t, rt)
    }

    #[test]
    fn backup_skips_when_unchanged_and_lists() {
        let (_t, rt) = setup();
        let b = create(&rt, Reason::Play, true, "2026-12-08_02-31-05").unwrap().unwrap();
        assert_eq!(b.files, 2); // sem o .log
        assert!(b.path.join("saves/slot1").is_file());
        assert!(create(&rt, Reason::Play, true, "2026-12-08_02-40-00").unwrap().is_none());
        fs::write(rt.saves().join("saves/slot1"), b"progresso 2").unwrap();
        assert!(create(&rt, Reason::Play, true, "2026-12-08_02-50-00").unwrap().is_some());
        let l = list(&rt);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].when, "08/12/2026 02:50");
        assert_eq!(l[0].reason, Some(Reason::Play));
    }

    #[test]
    fn restore_swaps_and_keeps_safety_copy() {
        let (_t, rt) = setup();
        let b1 = create(&rt, Reason::Manual, false, "2026-12-08_01-00-00").unwrap().unwrap();
        fs::write(rt.saves().join("saves/slot1"), b"save estragado").unwrap();
        restore(&rt, &b1, "2026-12-08_03-00-00").unwrap();
        assert_eq!(fs::read(rt.saves().join("saves/slot1")).unwrap(), b"progresso 1");
        assert_eq!(fs::read(rt.saves().join("crashes.log")).unwrap(), b"log antigo");
        let l = list(&rt);
        assert_eq!(l[0].reason, Some(Reason::BeforeRestore));
        assert_eq!(fs::read(l[0].path.join("saves/slot1")).unwrap(), b"save estragado");
        assert!(!rt.data().join("7952987A.antigo").exists());
    }

    #[test]
    fn prune_keeps_newest_and_empty_is_noop() {
        let (_t, rt) = setup();
        for i in 0..15 {
            fs::write(rt.saves().join("saves/slot1"), format!("v{i}")).unwrap();
            create(&rt, Reason::Play, true, &format!("2026-12-08_02-{i:02}-00")).unwrap();
        }
        let l = list(&rt);
        assert_eq!(l.len(), KEEP);
        assert_eq!(l[0].when, "08/12/2026 02:14");
        let t2 = tempfile::tempdir().unwrap();
        let empty = Runtime::new(t2.path());
        assert!(create(&empty, Reason::Play, true, "2026-12-08_02-00-00").unwrap().is_none());
    }
}
