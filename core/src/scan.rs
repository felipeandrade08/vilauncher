//! Procura no PC a pasta do jogo (com game_scarlett_master.exe) e pastas do
//! runtime LarpCity (com bin\larp.exe). Roda numa thread; a interface le o
//! progresso por `ScanState`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::GAME_EXE;

#[derive(Default)]
pub struct ScanState {
    pub folders_seen: AtomicU64,
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    pub current: Mutex<String>,
    pub games: Mutex<Vec<PathBuf>>,
    pub runtimes: Mutex<Vec<PathBuf>>,
}

impl ScanState {
    pub fn games(&self) -> Vec<PathBuf> {
        self.games.lock().unwrap().clone()
    }
    pub fn runtimes(&self) -> Vec<PathBuf> {
        self.runtimes.lock().unwrap().clone()
    }
}

/// Pastas que nunca tem o jogo e so deixam a busca lenta.
const SKIP: &[&str] = &[
    "windows",
    "$recycle.bin",
    "system volume information",
    "programdata",
    "appdata",
    "recovery",
    "perflogs",
    "windowsapps",
    "$windows.~bt",
    "$windows.~ws",
    "$winreagent",
    "msocache",
    "node_modules",
    ".git",
    "winsxs",
    "intel",
    "amd",
    "nvidia",
    "drivers",
    "microsoft",
    "common files",
    "windows defender",
    "windowspowershell",
];

pub const MAX_DEPTH: usize = 7;

/// Busca rapida (pastas do usuario) e depois completa (todas as unidades).
pub fn scan_pc(state: &ScanState) {
    let mut roots = crate::winutil::user_folders();
    roots.extend(crate::winutil::drives());
    scan_roots(&roots, state, MAX_DEPTH);
}

pub fn scan_roots(roots: &[PathBuf], state: &ScanState, max_depth: usize) {
    let mut visited = HashSet::new();
    for root in roots {
        if state.cancel.load(Ordering::Relaxed) {
            break;
        }
        walk(root, 0, max_depth, state, &mut visited);
    }
    state.done.store(true, Ordering::Release);
}

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().trim_end_matches(['\\', '/']).to_string()
}

fn walk(dir: &Path, depth: usize, max_depth: usize, state: &ScanState, visited: &mut HashSet<String>) {
    if state.cancel.load(Ordering::Relaxed) || !visited.insert(key(dir)) {
        return;
    }
    state.folders_seen.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut cur) = state.current.try_lock() {
        *cur = dir.display().to_string();
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    let mut is_game = false;
    let mut has_bin = false;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue; // atalhos/junctions: evita loops e duplicatas
        }
        if ft.is_file() && name.eq_ignore_ascii_case(GAME_EXE) {
            is_game = true;
        } else if ft.is_dir() {
            if name.eq_ignore_ascii_case("bin") {
                has_bin = true;
            }
            subdirs.push((name.to_string(), entry.path()));
        }
    }
    if is_game {
        push_unique(&state.games, dir);
        return; // nao precisa descer dentro do jogo
    }
    if has_bin && crate::Runtime::looks_valid(dir) {
        push_unique(&state.runtimes, dir);
        return;
    }
    if depth >= max_depth {
        return;
    }
    for (name, path) in subdirs {
        let lower = name.to_lowercase();
        if SKIP.contains(&lower.as_str()) || lower.starts_with('.') {
            continue;
        }
        walk(&path, depth + 1, max_depth, state, visited);
    }
}

fn push_unique(list: &Mutex<Vec<PathBuf>>, p: &Path) {
    let mut l = list.lock().unwrap();
    if !l.iter().any(|x| key(x) == key(p)) {
        l.push(p.to_path_buf());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_game_and_runtime_and_skips_noise() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let game = r.join("Jogos").join("GTA VI dump");
        fs::create_dir_all(game.join("data")).unwrap();
        fs::write(game.join(GAME_EXE), b"x").unwrap();
        let larp = r.join("Downloads").join("Larp");
        fs::create_dir_all(larp.join("bin")).unwrap();
        fs::write(larp.join("bin").join("larp.exe"), b"x").unwrap();
        // dentro de AppData nao deve achar
        let hidden = r.join("AppData").join("x");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join(GAME_EXE), b"x").unwrap();
        // muito fundo nao deve achar
        let deep = r.join("a/b/c/d/e/f/g/h/i");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join(GAME_EXE), b"x").unwrap();

        let st = ScanState::default();
        scan_roots(&[r.to_path_buf(), r.join("Jogos")], &st, MAX_DEPTH);
        assert!(st.done.load(Ordering::Acquire));
        assert_eq!(st.games(), vec![game]);
        assert_eq!(st.runtimes(), vec![larp]);
    }

    #[test]
    fn cancel_stops() {
        let t = tempfile::tempdir().unwrap();
        let st = ScanState::default();
        st.cancel.store(true, Ordering::Relaxed);
        scan_roots(&[t.path().to_path_buf()], &st, MAX_DEPTH);
        assert_eq!(st.folders_seen.load(Ordering::Relaxed), 0);
    }
}
