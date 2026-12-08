//! DLSSG for SM86 (github.com/sdli1995/dlssg_for_sm86): mod da comunidade que
//! faz a geracao de quadros DLSS (DLSS-G) rodar nas RTX 30 (SM86) e 20 (SM75).
//! Funciona como uma DLL "proxy" (`version.dll`) ao lado do executavel que
//! desenha o jogo, mais `dlssg_sm86.ini` e a pasta `dlssg_sm86\`.
//!
//! O launcher nao traz nem baixa o mod (ele inclui arquivos da NVIDIA que nao
//! podem ser redistribuidos): so instala a partir do zip ou da pasta que o
//! jogador baixou, liga/desliga pelo .ini e remove.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::Runtime;

pub const PAGE: &str = "https://github.com/sdli1995/dlssg_for_sm86/releases";
pub const PROXY: &str = "version.dll";
pub const INI: &str = "dlssg_sm86.ini";
pub const DIR: &str = "dlssg_sm86";
/// Arquivo que prova que a pasta e do mod (o runtime DLSS-G que ele usa).
const RUNTIME: &str = "dlssg_sm86/runtime/nvngx_dlssg.dll";

/// Estado do mod instalado em `Larp\bin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// `[General] Enabled=1`.
    pub enabled: bool,
    /// Maior multiplicador (MaxGeneratedFrames + 1): 4x por padrao, ate 6x.
    pub max_multiplier: u32,
    /// `[FrameGeneration] Engine` (DLSS ou XeSS; XeSS gera so 2x).
    pub engine: String,
}

/// O mod fica ao lado do larp.exe (o executavel que desenha o jogo).
pub fn bin(rt: &Runtime) -> PathBuf {
    rt.bin()
}

pub fn detect(rt: &Runtime) -> Option<Installed> {
    let b = bin(rt);
    if !(b.join(PROXY).is_file() && b.join(INI).is_file() && b.join(RUNTIME).is_file()) {
        return None;
    }
    let text = std::fs::read_to_string(b.join(INI)).unwrap_or_default();
    Some(parse_ini(&text))
}

/// Le o que importa do dlssg_sm86.ini (valores que faltam ficam no padrao do mod).
pub fn parse_ini(text: &str) -> Installed {
    let mut section = String::new();
    let mut out = Installed { enabled: true, max_multiplier: 4, engine: "DLSS".into() };
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        if t.starts_with([';', '#']) {
            continue;
        }
        let (k, v) = (k.trim().to_ascii_lowercase(), v.split([';', '#']).next().unwrap_or("").trim());
        match (section.as_str(), k.as_str()) {
            ("general", "enabled") => out.enabled = v != "0",
            ("framegeneration", "maxgeneratedframes") => {
                if let Ok(n) = v.parse::<u32>() {
                    out.max_multiplier = (n + 1).clamp(2, 6);
                }
            }
            ("framegeneration", "engine") => out.engine = v.to_string(),
            _ => {}
        }
    }
    if out.engine.eq_ignore_ascii_case("xess") {
        out.max_multiplier = 2;
    }
    out
}

/// Troca `chave=valor` dentro de `[secao]`, mantendo o resto e os comentarios.
pub fn set_ini_value(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.trim_start_matches('\u{FEFF}').lines().map(str::to_owned).collect();
    let header = format!("[{section}]");
    let start = lines.iter().position(|l| l.trim().eq_ignore_ascii_case(&header));
    match start {
        Some(s) => {
            let end = lines[s + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |n| s + 1 + n);
            let found = (s + 1..end).find(|&i| {
                let t = lines[i].trim();
                !t.starts_with([';', '#']) && t.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
            });
            match found {
                Some(i) => lines[i] = format!("{key}={value}"),
                None => lines.insert(s + 1, format!("{key}={value}")),
            }
        }
        None => {
            lines.push(String::new());
            lines.push(header);
            lines.push(format!("{key}={value}"));
        }
    }
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// Liga ou desliga o mod sem remover (`[General] Enabled`).
pub fn set_enabled(rt: &Runtime, on: bool) -> Result<(), String> {
    edit_ini(rt, "General", "Enabled", if on { "1" } else { "0" })
}

/// Maior multiplicador permitido: 4x (padrao do mod) ou 6x.
pub fn set_max_multiplier(rt: &Runtime, mult: u32) -> Result<(), String> {
    edit_ini(rt, "FrameGeneration", "MaxGeneratedFrames", &(mult.clamp(2, 6) - 1).to_string())
}

fn edit_ini(rt: &Runtime, section: &str, key: &str, value: &str) -> Result<(), String> {
    let path = bin(rt).join(INI);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Não foi possível ler o {INI}: {e}"))?;
    std::fs::write(&path, set_ini_value(&text, section, key, value)).map_err(|e| format!("Não foi possível gravar o {INI}: {e}"))
}

/// Onde o mod esta dentro de uma pasta escolhida: ela mesma, ou uma subpasta
/// (o zip da release costuma ter uma pasta por cima; no NeuralScreen e `native\`).
pub fn find_in_folder(folder: &Path) -> Option<PathBuf> {
    let ok = |d: &Path| d.join(PROXY).is_file() && d.join(INI).is_file() && d.join(RUNTIME).is_file();
    if ok(folder) {
        return Some(folder.to_path_buf());
    }
    let mut stack = vec![(folder.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if ok(&p) {
                    return Some(p);
                }
                if depth < 3 {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    None
}

/// Instala a partir de uma pasta ou de um .zip (release do mod ou a pasta
/// `native` do NeuralScreen). Faz copia de seguranca de um version.dll que
/// nao seja do mod. Devolve quantos arquivos copiou.
pub fn install(rt: &Runtime, source: &Path) -> Result<usize, String> {
    let dest = bin(rt);
    if !dest.join("larp.exe").is_file() {
        return Err("Não achei o larp.exe na pasta bin do LarpCity.".into());
    }
    let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // Um version.dll que ja estava la e nao e do mod: guarda antes de sobrescrever.
    let old = dest.join(PROXY);
    if old.is_file() && !dest.join(INI).is_file() {
        let _ = std::fs::rename(&old, dest.join("version.dll.antes-do-dlssg-sm86"));
    }
    if source.is_dir() {
        let root = find_in_folder(source).ok_or(
            "Essa pasta não tem o DLSSG for SM86 (version.dll, dlssg_sm86.ini e a pasta dlssg_sm86). Escolha a pasta extraída da release do mod.",
        )?;
        let mut n = copy_file(&root.join(PROXY), &dest.join(PROXY))? + copy_file(&root.join(INI), &dest.join(INI))?;
        n += copy_dir(&root.join(DIR), &dest.join(DIR))?;
        Ok(n)
    } else if ext == "zip" {
        install_zip(source, &dest)
    } else {
        Err("Escolha o .zip da release do DLSSG for SM86 ou a pasta extraída.".into())
    }
}

fn copy_file(from: &Path, to: &Path) -> Result<usize, String> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::copy(from, to).map_err(|e| format!("Não foi possível copiar {}: {e}", from.display()))?;
    Ok(1)
}

fn copy_dir(from: &Path, to: &Path) -> Result<usize, String> {
    let mut n = 0;
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() {
            // logs do mod na maquina de quem empacotou: nao precisa levar
            if name.eq_ignore_ascii_case("logs") {
                std::fs::create_dir_all(to.join(&name)).map_err(|e| e.to_string())?;
                continue;
            }
            n += copy_dir(&p, &to.join(&name))?;
        } else {
            n += copy_file(&p, &to.join(&name))?;
        }
    }
    Ok(n)
}

fn install_zip(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Zip inválido: {e}"))?;
    // a pasta do zip que tem o dlssg_sm86.ini e o version.dll juntos
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().and_then(|e| e.enclosed_name()).map(|p| p.to_string_lossy().replace('\\', "/")))
        .collect();
    let prefix = names
        .iter()
        .filter_map(|n| n.strip_suffix(INI))
        .find(|pre| names.iter().any(|m| m == &format!("{pre}{PROXY}")) && names.iter().any(|m| m.eq_ignore_ascii_case(&format!("{pre}{RUNTIME}"))))
        .map(str::to_owned)
        .ok_or("Esse zip não tem o DLSSG for SM86 (version.dll, dlssg_sm86.ini e a pasta dlssg_sm86).")?;
    let mut n = 0;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = e.enclosed_name().map(|p| p.to_string_lossy().replace('\\', "/")) else { continue };
        let Some(rel) = name.strip_prefix(&prefix) else { continue };
        let wanted = rel == PROXY || rel == INI || rel.starts_with(&format!("{DIR}/"));
        if !wanted || rel.starts_with(&format!("{DIR}/logs/")) {
            continue;
        }
        let out = dest.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::with_capacity(e.size() as usize);
        e.read_to_end(&mut buf).map_err(|err| format!("Erro ao ler {name} do zip: {err}"))?;
        std::fs::write(&out, buf).map_err(|err| format!("Não foi possível gravar {}: {err}", out.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Remove o mod de `Larp\bin` (e devolve o version.dll antigo, se havia).
pub fn uninstall(rt: &Runtime) -> Result<(), String> {
    let b = bin(rt);
    let rm = |p: PathBuf| match std::fs::remove_file(&p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Não foi possível apagar {}: {e}. O jogo está aberto?", p.display())),
    };
    rm(b.join(PROXY))?;
    rm(b.join(INI))?;
    match std::fs::remove_dir_all(b.join(DIR)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Não foi possível apagar a pasta {DIR}: {e}. O jogo está aberto?")),
    }
    let bak = b.join("version.dll.antes-do-dlssg-sm86");
    if bak.is_file() {
        let _ = std::fs::rename(bak, b.join(PROXY));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const INI_TEXT: &str = "; comentario\r\n[General]\r\n; liga\r\nEnabled=1\r\n\r\n[FrameGeneration]\r\nEngine=DLSS\r\nMaxGeneratedFrames=3\r\n";

    fn fake_mod(dir: &Path) {
        std::fs::create_dir_all(dir.join("dlssg_sm86/runtime")).unwrap();
        std::fs::create_dir_all(dir.join("dlssg_sm86/logs")).unwrap();
        std::fs::write(dir.join(PROXY), b"proxy").unwrap();
        std::fs::write(dir.join(INI), INI_TEXT).unwrap();
        std::fs::write(dir.join(RUNTIME), b"rt").unwrap();
        std::fs::write(dir.join("dlssg_sm86/logs/backend_1.jsonl"), b"").unwrap();
    }

    fn fake_rt() -> (tempfile::TempDir, Runtime) {
        let d = tempfile::tempdir().unwrap();
        let rt = Runtime::new(d.path().join("Larp"));
        std::fs::create_dir_all(rt.bin()).unwrap();
        std::fs::write(rt.larp_exe(), b"x").unwrap();
        (d, rt)
    }

    #[test]
    fn ini_values() {
        let i = parse_ini(INI_TEXT);
        assert_eq!(i, Installed { enabled: true, max_multiplier: 4, engine: "DLSS".into() });
        let off = set_ini_value(INI_TEXT, "General", "Enabled", "0");
        assert!(off.contains("; comentario") && off.contains("; liga"));
        assert!(!parse_ini(&off).enabled);
        let six = set_ini_value(INI_TEXT, "FrameGeneration", "MaxGeneratedFrames", "5");
        assert_eq!(parse_ini(&six).max_multiplier, 6);
        assert_eq!(parse_ini("[FrameGeneration]\nEngine=XeSS\nMaxGeneratedFrames=5").max_multiplier, 2);
        // secao que falta e criada
        assert!(set_ini_value("", "General", "Enabled", "1").contains("[General]\r\nEnabled=1"));
    }

    #[test]
    fn install_from_neuralscreen_folder_and_uninstall() {
        let (_d, rt) = fake_rt();
        let src = tempfile::tempdir().unwrap();
        fake_mod(&src.path().join("NeuralScreen/native"));
        std::fs::write(rt.bin().join(PROXY), b"outro").unwrap();
        assert!(detect(&rt).is_none());
        let n = install(&rt, src.path()).unwrap();
        assert_eq!(n, 3);
        assert_eq!(detect(&rt).unwrap().max_multiplier, 4);
        // logs de outra maquina nao vem junto
        assert!(!rt.bin().join("dlssg_sm86/logs/backend_1.jsonl").exists());
        set_enabled(&rt, false).unwrap();
        assert!(!detect(&rt).unwrap().enabled);
        set_max_multiplier(&rt, 6).unwrap();
        assert_eq!(detect(&rt).unwrap().max_multiplier, 6);
        uninstall(&rt).unwrap();
        assert!(detect(&rt).is_none());
        // o version.dll que ja existia volta
        assert_eq!(std::fs::read(rt.bin().join(PROXY)).unwrap(), b"outro");
        assert!(rt.larp_exe().is_file());
    }

    #[test]
    fn install_from_release_zip() {
        let (_d, rt) = fake_rt();
        let dir = tempfile::tempdir().unwrap();
        let zpath = dir.path().join("dlssg-release-0.4.3-x64.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("dlssg-release/version.dll", &b"p"[..]),
            ("dlssg-release/dlssg_sm86.ini", INI_TEXT.as_bytes()),
            ("dlssg-release/dlssg_sm86/runtime/nvngx_dlssg.dll", b"r"),
            ("dlssg-release/dlssg_sm86/kernels/fg_kernels.dll", b"k"),
            ("dlssg-release/alternatives/winmm.dll", b"nao"),
            ("dlssg-release/docs/INSTALL.md", b"doc"),
        ] {
            z.start_file(name, opt).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        assert_eq!(install(&rt, &zpath).unwrap(), 4);
        assert!(detect(&rt).is_some());
        // os proxies alternativos nao sao copiados (so um proxy por vez)
        assert!(!rt.bin().join("winmm.dll").exists());
        assert!(!rt.bin().join("alternatives").exists());
    }

    #[test]
    fn wrong_sources() {
        let (_d, rt) = fake_rt();
        let empty = tempfile::tempdir().unwrap();
        assert!(install(&rt, empty.path()).unwrap_err().contains("não tem o DLSSG"));
        assert!(install(&rt, Path::new("x.rar")).is_err());
    }
}

#[cfg(test)]
mod real_zip {
    /// `VILAUNCHER_SM86_ZIP=<zip> cargo test -p vilauncher-core real_zip -- --ignored`
    #[test]
    #[ignore]
    fn installs_a_real_package() {
        let Ok(zip) = std::env::var("VILAUNCHER_SM86_ZIP") else { return };
        let d = tempfile::tempdir().unwrap();
        let rt = crate::Runtime::new(d.path().join("Larp"));
        std::fs::create_dir_all(rt.bin()).unwrap();
        std::fs::write(rt.larp_exe(), b"x").unwrap();
        let n = super::install(&rt, std::path::Path::new(&zip)).unwrap();
        let i = super::detect(&rt).expect("instalado");
        println!("copiados: {n}  estado: {i:?}");
        for e in walk(&rt.bin()) {
            println!("  {}", e.strip_prefix(rt.bin()).unwrap().display());
        }
    }
    fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(p).unwrap().flatten() {
            if e.path().is_dir() { v.extend(walk(&e.path())) } else { v.push(e.path()) }
        }
        v.sort();
        v
    }
}
