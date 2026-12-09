//! Logica do VILAUNCHER, sem interface: configuracoes, busca dos arquivos no PC,
//! verificacao, atualizacao pelas releases oficiais do LarpCity, inicio do jogo
//! e diagnostico de erros. Tudo aqui roda (e e testado) tambem fora do Windows.

pub mod backup;
pub mod diagnose;
pub mod gpu;
pub mod graphics;
pub mod hw;
pub mod launch;
pub mod perf;
pub mod scan;
pub mod settings;
pub mod shadercache;
pub mod sm86;
pub mod sysmon;
pub mod update;
pub mod validate;
pub mod winutil;

use std::path::{Path, PathBuf};

/// Nome do executavel do jogo dentro da pasta do jogo.
pub const GAME_EXE: &str = "game_scarlett_master.exe";
/// Tamanho exato do arquivo de texturas que dumps incompletos deixam de fora.
pub const TTDB_SIZE: u64 = 34_411_776;
/// Pasta de saves dentro de `data\`.
pub const TITLE_ID: &str = "7952987A";
pub const RELEASES_PAGE: &str = "https://github.com/larpcity/larp/releases";
pub const RELEASES_API: &str = "https://api.github.com/repos/larpcity/larp/releases?per_page=20";
/// Espelho oficial (docs/releases.md do LarpCity): mesmos arquivos, API compativel (Forgejo).
/// larp-amd (fork da comunidade focado em Radeon): so a release marcada como "Latest".
pub const LARP_AMD_LATEST_API: &str = "https://api.github.com/repos/iceboerg00/larp-amd/releases/latest";
pub const MIRROR_API: &str = "https://codeberg.org/api/v1/repos/gamingwithhomie/larp/releases?limit=20";

/// Caminhos de uma pasta `Larp\` (o runtime do LarpCity).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub root: PathBuf,
}

impl Runtime {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }
    pub fn larp_exe(&self) -> PathBuf {
        self.bin().join("larp.exe")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn play_log(&self) -> PathBuf {
        self.logs().join("play.log")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
    pub fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn saves(&self) -> PathBuf {
        self.data().join(TITLE_ID)
    }
    pub fn crashes_log(&self) -> PathBuf {
        self.saves().join("crashes.log")
    }
    pub fn options_ini(&self) -> PathBuf {
        self.root.join("options.ini")
    }
    pub fn game_dir_txt(&self) -> PathBuf {
        self.root.join("game-dir.txt")
    }
    /// Uma pasta e um runtime se tiver `bin\larp.exe`.
    pub fn looks_valid(root: &Path) -> bool {
        root.join("bin").join("larp.exe").is_file()
    }
}

/// Le as ultimas `max_lines` linhas de um arquivo de texto (log), sem carregar
/// arquivos enormes inteiros.
pub fn tail_lines(path: &Path, max_lines: usize) -> Option<Vec<String>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(256 * 1024);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().map(|l| l.trim_end().to_string()).collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0); // linha cortada no meio
    }
    let skip = lines.len().saturating_sub(max_lines);
    Some(lines.split_off(skip))
}

/// Pasta de configuracao do launcher: `%APPDATA%\VILAUNCHER`.
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("VILAUNCHER")
}

/// Formata bytes em MB/GB para mostrar ao usuario.
pub fn human_bytes(b: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.1} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else {
        format!("{} KB", (f / 1024.0).ceil() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_reads_last_lines() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.log");
        let text: String = (0..100).map(|i| format!("linha {i}\n")).collect();
        std::fs::write(&p, text).unwrap();
        let t = tail_lines(&p, 3).unwrap();
        assert_eq!(t, vec!["linha 97", "linha 98", "linha 99"]);
    }
}
