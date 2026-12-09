//! Atualizacao e instalacao do LarpCity pelas releases oficiais do GitHub.
//! So instala um zip cujo SHA-256 confere com o publicado na release.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::settings::Channel;

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    pub html_url: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub published_at: Option<String>,
}

impl Release {
    pub fn body(&self) -> &str {
        self.body.as_deref().unwrap_or("")
    }
    /// As notas listam o SHA-256 do larp.exe; se o nosso esta la, estamos nessa versao.
    pub fn mentions_hash(&self, hash: &str) -> bool {
        !hash.is_empty() && self.body().to_ascii_uppercase().contains(&hash.to_ascii_uppercase())
    }
    /// Linha "Cache: NONE/PARTIAL/FULL" das notas, se houver.
    pub fn cache_label(&self) -> Option<&'static str> {
        let up = self.body().to_ascii_uppercase();
        let i = up.find("CACHE")?;
        let window = &up[i..(i + 60).min(up.len())];
        ["PARTIAL", "NONE", "FULL"].into_iter().find(|w| window.contains(w))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Full,
    Update,
}

fn asset_matches(name: &str, channel: Channel, kind: Kind) -> bool {
    let n = name.to_ascii_lowercase();
    let suffix = match kind {
        Kind::Full => "-full.zip",
        Kind::Update => "-update.zip",
    };
    if !n.ends_with(suffix) || !n.contains("-windows") {
        return false;
    }
    let is_amd = n.contains("-windows-amd-");
    match channel {
        Channel::Amd => is_amd,
        Channel::Nvidia => !is_amd,
    }
}

/// Escolhe a release mais nova do canal que tenha o zip pedido.
/// NVIDIA: so releases estaveis, a nao ser que `test_builds` peca as de teste
/// (release candidates). AMD: aceita pre-releases (o canal AMD sai como teste).
pub fn pick(releases: &[Release], channel: Channel, kind: Kind, test_builds: bool) -> Option<(Release, Asset)> {
    for r in releases {
        if r.draft || (channel == Channel::Nvidia && r.prerelease && !test_builds) {
            continue;
        }
        if let Some(a) = r.assets.iter().find(|a| asset_matches(&a.name, channel, kind)) {
            return Some((r.clone(), a.clone()));
        }
    }
    None
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("VILAUNCHER")
        // usa os certificados do Windows (funciona com antivirus que inspecionam HTTPS)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .new_agent()
}

/// Erro de rede explicado em portugues.
pub fn net_error(e: &ureq::Error) -> String {
    let raw = e.to_string();
    let l = raw.to_lowercase();
    let why = if l.contains("certificate") {
        "a conexão segura foi recusada. Confira se a data e a hora do PC estão certas; alguns antivírus que inspecionam HTTPS também causam isso."
    } else if l.contains("dns") || l.contains("resolve") || l.contains("lookup") {
        "o servidor não foi encontrado. Verifique sua internet."
    } else if l.contains("timed out") || l.contains("timeout") {
        "o servidor demorou demais para responder. Tente de novo em instantes."
    } else if l.contains("403") || l.contains("429") {
        "o servidor limitou as consultas deste PC por um tempo. Tente de novo mais tarde."
    } else if l.contains("refused") || l.contains("connect") {
        "a conexão foi recusada. Verifique a internet, o firewall ou a VPN."
    } else {
        "falha de rede."
    };
    format!("Sem resposta do servidor: {why}\n(detalhe: {raw})")
}

/// De onde vieram as releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    GitHub,
    Mirror,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::GitHub => "GitHub",
            Source::Mirror => "espelho Codeberg",
        }
    }
}

fn fetch_from(url: &str) -> Result<Vec<Release>, String> {
    fetch_json(url)
}

fn fetch_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let mut resp = agent()
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| net_error(&e))?;
    let text = resp
        .body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("Resposta incompleta: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("Resposta inesperada: {e}"))
}

/// larp-amd: a release que o autor marca como "Latest" (testes e versoes
/// retiradas ficam de fora sozinhos) e o zip do pacote completo dela.
/// Versoes do proprio VILAUNCHER (para a pagina Novidades).
pub fn fetch_launcher_releases() -> Result<Vec<Release>, String> {
    let list: Vec<Release> = fetch_json("https://api.github.com/repos/felipeandrade08/vilauncher/releases?per_page=12")?;
    Ok(list.into_iter().filter(|r| !r.draft).collect())
}

pub fn fetch_larp_amd() -> Result<(Release, Asset), String> {
    let rel: Release = fetch_json(crate::LARP_AMD_LATEST_API)?;
    let asset = pick_larp_amd(&rel).ok_or_else(|| format!("A release {} do larp-amd não tem o zip do pacote.", rel.tag_name))?;
    Ok((rel, asset))
}

/// O zip do pacote completo (ex.: larp-amd-fix-4.2.zip); nunca o larp.exe solto.
pub fn pick_larp_amd(rel: &Release) -> Option<Asset> {
    rel.assets
        .iter()
        .filter(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".zip") && n.contains("larp")
        })
        .max_by_key(|a| a.size)
        .cloned()
}

/// Busca no GitHub; se falhar, no espelho oficial do Codeberg.
pub fn fetch_releases() -> Result<(Vec<Release>, Source), String> {
    // Fora do Windows, para testar a interface sem rede: VILAUNCHER_FAKE_RELEASES=<arquivo .json>
    #[cfg(not(windows))]
    if let Some(p) = std::env::var_os("VILAUNCHER_FAKE_RELEASES") {
        let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        return serde_json::from_str(&text).map(|v| (v, Source::GitHub)).map_err(|e| e.to_string());
    }
    match fetch_from(crate::RELEASES_API) {
        Ok(v) if !v.is_empty() => Ok((v, Source::GitHub)),
        first => {
            let gh_err = first.err().unwrap_or_else(|| "lista vazia".into());
            match fetch_from(crate::MIRROR_API) {
                Ok(v) if !v.is_empty() => Ok((v, Source::Mirror)),
                Ok(_) => Err(gh_err),
                Err(m) => Err(format!("{gh_err}\n\nO espelho Codeberg também falhou: {m}")),
            }
        }
    }
}

/// Mesmo arquivo da mesma versao no espelho (para quando o download do GitHub cai).
pub fn mirror_asset(tag: &str, name: &str) -> Option<Asset> {
    let list = fetch_from(crate::MIRROR_API).ok()?;
    list.into_iter()
        .find(|r| r.tag_name == tag)?
        .assets
        .into_iter()
        .find(|a| a.name == name)
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02X}")).collect())
}

/// Progresso de download, lido pela interface.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

pub fn download(url: &str, dest: &Path, progress: &Progress) -> Result<(), String> {
    let mut resp = agent().get(url).call().map_err(|e| net_error(&e))?;
    if let Some(len) = resp.body().content_length() {
        progress.total.store(len, Ordering::Relaxed);
    }
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let part = dest.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(|e| format!("Não foi possível criar {}: {e}", part.display()))?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if progress.cancel.load(Ordering::Relaxed) {
            drop(out);
            let _ = std::fs::remove_file(&part);
            return Err("Download cancelado.".into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("A conexão caiu durante o download: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("Erro ao gravar o arquivo (disco cheio?): {e}"))?;
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())
}

/// Confere o SHA-256 do zip com o `digest` do GitHub ou com o publicado nas notas.
pub fn verify(release: &Release, asset: &Asset, file: &Path) -> Result<String, String> {
    let hash = sha256_file(file).map_err(|e| e.to_string())?;
    let by_digest = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .is_some_and(|d| d.eq_ignore_ascii_case(&hash));
    if by_digest || release.mentions_hash(&hash) {
        Ok(hash)
    } else {
        Err(format!(
            "O SHA-256 do arquivo baixado ({hash}) não confere com o da release oficial. Nada foi instalado."
        ))
    }
}

/// Arquivos do usuario que uma atualizacao nunca sobrescreve se ja existirem.
const KEEP: &[&str] = &["options.ini", "controls.ini", "settings.ini", "game-dir.txt"];

#[derive(Debug, Default)]
pub struct InstallReport {
    pub written: usize,
    pub kept: usize,
}

/// Extrai o zip em `target`. Aceita zips com ou sem uma pasta `Larp\` por fora:
/// a raiz do pacote e a pasta que contem `bin/larp.exe`.
pub fn install_zip(zip_path: &Path, target: &Path) -> Result<InstallReport, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Zip inválido: {e}"))?;

    let mut prefix: Option<PathBuf> = None;
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| e.to_string())?;
        if let Some(p) = e.enclosed_name() {
            let s = p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            if s == "bin/larp.exe" || s.ends_with("/bin/larp.exe") {
                prefix = Some(p.parent().and_then(|b| b.parent()).map(Path::to_path_buf).unwrap_or_default());
                break;
            }
        }
    }
    let prefix = prefix.ok_or("O zip não tem bin\\larp.exe: não parece um pacote do LarpCity.")?;

    std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let exe = target.join("bin").join("larp.exe");
    if exe.is_file() {
        std::fs::copy(&exe, target.join("bin").join("larp.exe.bak")).map_err(|e| format!("Não foi possível fazer backup do larp.exe: {e}"))?;
    }

    let mut report = InstallReport::default();
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(p) = e.enclosed_name() else { continue };
        let Ok(rel) = p.strip_prefix(&prefix) else { continue };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest = target.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            continue;
        }
        let rel_s = rel.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        let protected = KEEP.contains(&rel_s.as_str()) || rel_s.starts_with("data/") || rel_s.starts_with("cache/");
        if protected && dest.exists() {
            report.kept += 1;
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&dest).map_err(|err| {
            format!("Não foi possível gravar {} ({err}). O jogo ainda está aberto?", dest.display())
        })?;
        std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
        report.written += 1;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, pre: bool, names: &[&str], body: &str) -> Release {
        Release {
            tag_name: tag.into(),
            name: None,
            body: Some(body.into()),
            html_url: format!("https://x/{tag}"),
            prerelease: pre,
            draft: false,
            assets: names
                .iter()
                .map(|n| Asset { name: n.to_string(), size: 1, browser_download_url: format!("https://x/{n}"), digest: None })
                .collect(),
            published_at: None,
        }
    }

    fn sample() -> Vec<Release> {
        vec![
            rel("v1.2.0", false, &["larp-v1.2.0-windows-FULL.zip", "larp-v1.2.0-windows-UPDATE.zip", "larp-v1.2.0-windows-amd-FULL.zip", "larp-v1.2.0-windows-amd-UPDATE.zip", "larp-v1.2.0-linux-UPDATE.zip"], "larp.exe SHA-256: `8750A433B0A6B7B1`\nCache: **PARTIAL**"),
            rel("v1.1.12-amd.2", true, &["larp-v1.1.12.2-windows-amd-UPDATE.zip"], ""),
            rel("v1.1.12", false, &["larp-v1.1.12-windows-nvidia-FULL.zip", "larp-v1.1.12-windows-nvidia-UPDATE.zip"], ""),
        ]
    }

    #[test]
    fn picks_by_channel_and_kind() {
        let r = sample();
        let (a, asset) = pick(&r, Channel::Nvidia, Kind::Update, false).unwrap();
        assert_eq!((a.tag_name.as_str(), asset.name.as_str()), ("v1.2.0", "larp-v1.2.0-windows-UPDATE.zip"));
        let amd_fork = rel("v2026.12.05-amd-4.2", false, &["larp.exe", "larp-amd-fix-4.2.zip", "notas.txt"], "SHA-256 of the zip: `9c02a99a`");
        assert_eq!(pick_larp_amd(&amd_fork).unwrap().name, "larp-amd-fix-4.2.zip");
        assert!(amd_fork.mentions_hash("9C02A99A"));
        assert!(pick_larp_amd(&rel("x", false, &["larp.exe"], "")).is_none());
        let (_, asset) = pick(&r, Channel::Amd, Kind::Full, false).unwrap();
        assert_eq!(asset.name, "larp-v1.2.0-windows-amd-FULL.zip");
        // so as antigas: canal AMD pega a pre-release, NVIDIA ignora pre-release
        let old = &r[1..];
        assert_eq!(pick(old, Channel::Amd, Kind::Update, false).unwrap().0.tag_name, "v1.1.12-amd.2");
        assert_eq!(pick(old, Channel::Nvidia, Kind::Update, false).unwrap().1.name, "larp-v1.1.12-windows-nvidia-UPDATE.zip");
    }

    #[test]
    fn test_builds_opt_in() {
        let r = vec![
            rel("v1.2.6-rc.2", true, &["larp-v1.2.6-rc.2-windows-FULL.zip", "larp-v1.2.6-rc.2-windows-UPDATE.zip"], ""),
            rel("v1.2.4", false, &["larp-v1.2.4-windows-FULL.zip", "larp-v1.2.4-windows-UPDATE.zip"], ""),
        ];
        assert_eq!(pick(&r, Channel::Nvidia, Kind::Update, false).unwrap().0.tag_name, "v1.2.4");
        let (rc, a) = pick(&r, Channel::Nvidia, Kind::Update, true).unwrap();
        assert_eq!((rc.tag_name.as_str(), a.name.as_str()), ("v1.2.6-rc.2", "larp-v1.2.6-rc.2-windows-UPDATE.zip"));
    }

    #[test]
    fn hash_and_cache_label() {
        let r = &sample()[0];
        assert!(r.mentions_hash("8750a433b0a6b7b1"));
        assert!(!r.mentions_hash(""));
        assert_eq!(r.cache_label(), Some("PARTIAL"));
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opt: zip::write::SimpleFileOptions = Default::default();
        for (n, d) in entries {
            z.start_file(*n, opt).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn install_handles_prefix_and_protects_user_files() {
        let t = tempfile::tempdir().unwrap();
        let target = t.path().join("Larp");
        std::fs::create_dir_all(target.join("bin")).unwrap();
        std::fs::create_dir_all(target.join("data/7952987A")).unwrap();
        std::fs::write(target.join("bin/larp.exe"), b"old").unwrap();
        std::fs::write(target.join("options.ini"), b"meu").unwrap();
        std::fs::write(target.join("data/7952987A/save"), b"save").unwrap();

        let z = t.path().join("u.zip");
        make_zip(&z, &[
            ("Larp/bin/larp.exe", b"new"),
            ("Larp/options.ini", b"padrao"),
            ("Larp/series-s.cmd", b"cmd"),
            ("Larp/data/7952987A/save", b"vazio"),
            ("Larp/bin/shader-replace/a.bin", b"s"),
        ]);
        let rep = install_zip(&z, &target).unwrap();
        assert_eq!(std::fs::read(target.join("bin/larp.exe")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("bin/larp.exe.bak")).unwrap(), b"old");
        assert_eq!(std::fs::read(target.join("options.ini")).unwrap(), b"meu");
        assert_eq!(std::fs::read(target.join("data/7952987A/save")).unwrap(), b"save");
        assert!(target.join("bin/shader-replace/a.bin").is_file());
        assert_eq!((rep.written, rep.kept), (3, 2));

        // zip sem pasta por fora
        let z2 = t.path().join("u2.zip");
        make_zip(&z2, &[("bin/larp.exe", b"v3"), ("configure.cmd", b"c")]);
        install_zip(&z2, &target).unwrap();
        assert_eq!(std::fs::read(target.join("bin/larp.exe")).unwrap(), b"v3");
        assert!(target.join("configure.cmd").is_file());

        // zip estranho
        let z3 = t.path().join("u3.zip");
        make_zip(&z3, &[("readme.txt", b"x")]);
        assert!(install_zip(&z3, &target).is_err());
    }

    #[test]
    fn mirror_json_format_parses() {
        let json = r#"[{"id":1,"tag_name":"v1.2.0","name":"LARP v1.2.0","body":"x","html_url":"https://codeberg.org/r/releases/tag/v1.2.0","prerelease":false,"draft":false,
            "assets":[{"id":9,"name":"larp-v1.2.0-windows-UPDATE.zip","size":16000000,"download_count":3,"uuid":"abc","browser_download_url":"https://codeberg.org/attachments/abc","type":"attachment"}]}]"#;
        let v: Vec<Release> = serde_json::from_str(json).unwrap();
        let (r, a) = pick(&v, Channel::Nvidia, Kind::Update, false).unwrap();
        assert_eq!((r.tag_name.as_str(), a.size), ("v1.2.0", 16_000_000));
        assert!(a.digest.is_none());
    }

    #[test]
    fn verify_checks_hash() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.zip");
        std::fs::write(&f, b"abc").unwrap();
        let h = sha256_file(&f).unwrap();
        assert_eq!(h, "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD");
        let mut r = rel("v1", false, &["a.zip"], "nada");
        let a = r.assets[0].clone();
        assert!(verify(&r, &a, &f).is_err());
        r.body = Some(format!("| a.zip | 1 | `{}` |", h.to_lowercase()));
        assert!(verify(&r, &a, &f).is_ok());
        let mut a2 = a.clone();
        a2.digest = Some(format!("sha256:{}", h.to_lowercase()));
        r.body = None;
        assert!(verify(&r, &a2, &f).is_ok());
    }
}
