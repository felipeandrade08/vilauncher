//! Verificacao de tudo que o jogo precisa: runtime LarpCity, arquivos do jogo,
//! espaco em disco, GPU, shader heap da NVIDIA e GPU dedicada.

use std::path::Path;

use crate::gpu::{Gpu, Vendor};
use crate::settings::{Console, Settings};
use crate::{GAME_EXE, Runtime, TTDB_SIZE, human_bytes};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

/// Acao que o launcher sabe fazer para resolver um problema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    InstallRuntime,
    ChooseRuntime,
    ChooseGame,
    ScanPc,
    NvidiaHeap(u32),
    GpuHighPerformance,
    UseSeriesS,
    ClearCache,
    OpenReleases,
    EnableHags,
    EnableGameMode,
    DefenderExclude,
}

impl Fix {
    pub fn label(&self) -> String {
        match self {
            Fix::InstallRuntime => "Baixar LarpCity".into(),
            Fix::ChooseRuntime => "Escolher pasta Larp".into(),
            Fix::ChooseGame => "Escolher pasta".into(),
            Fix::ScanPc => "Procurar no PC".into(),
            Fix::NvidiaHeap(mb) => format!("Corrigir ({mb} MiB)"),
            Fix::GpuHighPerformance => "Usar GPU dedicada".into(),
            Fix::UseSeriesS => "Mudar para Series S".into(),
            Fix::ClearCache => "Limpar cache".into(),
            Fix::OpenReleases => "Abrir releases".into(),
            Fix::EnableHags => "Ligar (pede administrador)".into(),
            Fix::EnableGameMode => "Ligar Modo de Jogo".into(),
            Fix::DefenderExclude => "Excluir do Defender".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Check {
    pub title: String,
    pub level: Level,
    pub detail: String,
    pub fix: Option<Fix>,
}

fn check(title: &str, level: Level, detail: impl Into<String>, fix: Option<Fix>) -> Check {
    Check { title: title.into(), level, detail: detail.into(), fix }
}

pub fn runtime_checks(rt: Option<&Runtime>) -> Vec<Check> {
    let Some(rt) = rt else {
        return vec![check(
            "LarpCity",
            Level::Error,
            "Pasta Larp\\ não encontrada. Baixe o pacote oficial ou indique onde ele está.",
            Some(Fix::InstallRuntime),
        )];
    };
    let mut out = Vec::new();
    if rt.larp_exe().is_file() {
        out.push(check("LarpCity", Level::Ok, rt.root.display().to_string(), None));
    } else {
        out.push(check("LarpCity", Level::Error, "bin\\larp.exe não existe nessa pasta.", Some(Fix::InstallRuntime)));
        return out;
    }
    let missing: Vec<&str> = ["shader-replace", "dlss", "fsr"]
        .into_iter()
        .filter(|d| !rt.bin().join(d).is_dir())
        .collect();
    if missing.is_empty() {
        out.push(check("Arquivos do LarpCity", Level::Ok, "shader-replace, DLSS e FSR presentes.", None));
    } else {
        out.push(check(
            "Arquivos do LarpCity",
            Level::Error,
            format!(
                "Falta bin\\{}. Isso acontece quando se baixa o 'Source code' ou só o larp.exe: é preciso o pacote FULL.",
                missing.join(", bin\\")
            ),
            Some(Fix::InstallRuntime),
        ));
    }
    if !rt.bin().join("D3D12").join("D3D12Core.dll").is_file() {
        out.push(check(
            "DirectX 12 Agility",
            Level::Warn,
            "bin\\D3D12\\D3D12Core.dll não encontrado: o jogo usa o DirectX do Windows, que pode ser mais instável.",
            Some(Fix::InstallRuntime),
        ));
    }
    let probe = rt.root.join(".vilauncher-write-test");
    match std::fs::write(&probe, b"ok") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(_) => out.push(check(
            "Permissão de escrita",
            Level::Error,
            "Não dá para gravar na pasta Larp\\ (saves, cache e logs ficam nela). Mova a pasta para fora de 'Arquivos de Programas'.",
            Some(Fix::ChooseRuntime),
        )),
    }
    if let Some(free) = crate::winutil::free_space(&rt.root) {
        let need = 5u64 << 30;
        if free < need {
            out.push(check(
                "Espaço em disco",
                Level::Warn,
                format!("Só {} livres na unidade do LarpCity. O cache de shaders ocupa ~2,5 GB na 1ª vez.", human_bytes(free)),
                None,
            ));
        }
    }
    out
}

pub fn game_checks(dir: Option<&Path>) -> Vec<Check> {
    let Some(dir) = dir else {
        return vec![check(
            "Pasta do jogo",
            Level::Error,
            "Nenhuma pasta selecionada. Clique em 'Procurar no PC' para o launcher achar sozinho.",
            Some(Fix::ScanPc),
        )];
    };
    let mut out = Vec::new();
    if !dir.join(GAME_EXE).is_file() {
        out.push(check(
            "Pasta do jogo",
            Level::Error,
            format!("{GAME_EXE} não está em {}.", dir.display()),
            Some(Fix::ScanPc),
        ));
        return out;
    }
    out.push(check("Pasta do jogo", Level::Ok, dir.display().to_string(), None));

    let rpfs: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .filter(|n| n.ends_with(".rpf"))
                .collect()
        })
        .unwrap_or_default();
    let core_missing: Vec<&str> = ["common.rpf", "levels.rpf"]
        .into_iter()
        .filter(|n| !rpfs.iter().any(|r| r == n))
        .collect();
    if rpfs.is_empty() {
        out.push(check(
            "Arquivos .rpf",
            Level::Error,
            "Nenhum arquivo .rpf na pasta do jogo. A cópia está incompleta ou ainda compactada.",
            Some(Fix::ChooseGame),
        ));
    } else if !core_missing.is_empty() {
        out.push(check(
            "Arquivos .rpf",
            Level::Warn,
            format!("{} arquivos .rpf, mas falta {}. A cópia pode estar incompleta.", rpfs.len(), core_missing.join(" e ")),
            None,
        ));
    } else {
        out.push(check("Arquivos .rpf", Level::Ok, format!("{} arquivos .rpf encontrados.", rpfs.len()), None));
    }

    let ttdb = dir.join("data").join("ttdb").join("graphics").join("ttdb_graphics.ttpf");
    match std::fs::metadata(&ttdb) {
        Ok(m) if m.len() == TTDB_SIZE => out.push(check("Banco de texturas", Level::Ok, "ttdb_graphics.ttpf correto.", None)),
        Ok(m) => out.push(check(
            "Banco de texturas",
            Level::Error,
            format!(
                "ttdb_graphics.ttpf tem {} bytes; o certo é {TTDB_SIZE}. O arquivo está corrompido: copie de novo do console.",
                m.len()
            ),
            None,
        )),
        Err(_) => out.push(check(
            "Banco de texturas",
            Level::Error,
            "Falta data\\ttdb\\graphics\\ttdb_graphics.ttpf. Sem ele o jogo fecha com o erro -2147483645 depois da tela inicial. Copie a pasta graphics\\ de novo.",
            None,
        )),
    }
    out
}

/// Erros comuns ao copiar saves de outro launcher (docs/setup-and-quickstart.md).
pub fn saves_checks(rt: Option<&Runtime>) -> Vec<Check> {
    let Some(rt) = rt else { return Vec::new() };
    let dir = rt.saves();
    let mut out = Vec::new();
    if dir.join(crate::TITLE_ID).is_dir() {
        out.push(check(
            "Saves",
            Level::Error,
            format!("Há uma pasta {0} dentro de {0}. O jogo não vai achar esses saves e começa do zero: mova o conteúdo um nível para cima (abra a pasta de saves em Ajustes).", crate::TITLE_ID),
            None,
        ));
    }
    let has = |n: &str| dir.join(n).is_dir() && std::fs::read_dir(dir.join(n)).is_ok_and(|mut r| r.next().is_some());
    if has("saves") && !dir.join("storage").is_dir() {
        out.push(check(
            "Saves",
            Level::Warn,
            "Tem a pasta saves, mas falta a storage. Copiando só uma, o jogo trata o perfil como vazio e pode sobrescrever o save. Copie as duas do launcher antigo.",
            None,
        ));
    }
    if out.is_empty() && has("saves") {
        let n = crate::backup::list(rt).len();
        out.push(check("Saves", Level::Ok, format!("Saves encontrados. {n} backup(s) guardado(s)."), None));
    }
    out
}

/// Opcoes do Windows que pesam na fluidez.
pub fn system_checks(pc: &crate::sysinfo::PcInfo) -> Vec<Check> {
    let mut out = Vec::new();
    match pc.hags {
        Some(true) => out.push(check("Agendamento de GPU (HAGS)", Level::Ok, "Ligado.", None)),
        _ => out.push(check(
            "Agendamento de GPU (HAGS)",
            Level::Warn,
            "\"Agendamento de GPU acelerado por hardware\" parece desligado. A documentação do LarpCity pede ligado: menos travadas. Vale depois de reiniciar o PC.",
            Some(Fix::EnableHags),
        )),
    }
    if pc.game_mode == Some(false) {
        out.push(check("Modo de Jogo do Windows", Level::Warn, "Desligado. Ligado, o Windows dá prioridade ao jogo.", Some(Fix::EnableGameMode)));
    } else if pc.game_mode == Some(true) {
        out.push(check("Modo de Jogo do Windows", Level::Ok, "Ligado.", None));
    }
    if pc.on_battery {
        out.push(check("Energia", Level::Warn, "O notebook está na bateria: ligue na tomada para a placa de vídeo dar tudo.", None));
    }
    if pc.ram_gb > 0 && pc.ram_gb < 16 {
        out.push(check("Memória RAM", Level::Warn, format!("{} GB. O jogo pede 16 GB: feche navegador e outros programas antes de jogar.", pc.ram_gb), None));
    } else if pc.ram_gb > 0 {
        out.push(check("Memória RAM", Level::Ok, format!("{} GB.", pc.ram_gb), None));
    }
    out.push(check(
        "Antivírus e cache de shaders",
        Level::Info,
        "Opcional: na 1ª abertura o LarpCity grava ~75 mil arquivos de shader e o Windows Defender analisa cada um. Excluir só essa pasta deixa a 1ª compilação alguns % mais rápida.",
        Some(Fix::DefenderExclude),
    ));
    out
}

/// Interpreta a saida de `larp.exe nv-profile`.
/// `Some(Some(mb))` = configurado, `Some(None)` = padrao de 512 MiB, `None` = nao deu para ler.
pub fn parse_nv_profile(output: &str) -> Option<Option<u32>> {
    let lower = output.to_lowercase();
    if lower.contains("not set") || lower.contains("in no profile") {
        return Some(None);
    }
    let idx = lower.find("shader heap ")?;
    let rest = &lower[idx + "shader heap ".len()..];
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    num.parse().ok().map(Some)
}

pub fn recommended_heap_mb(vram_gb: u32) -> u32 {
    if vram_gb >= 12 { 2048 } else { 1024 }
}

/// Verificacoes de placa de video. `nv_heap` vem de `larp.exe nv-profile`.
pub fn gpu_checks(gpus: &[Gpu], settings: &Settings, nv_heap: Option<Option<u32>>, gpu_pref: Option<u32>) -> Vec<Check> {
    let mut out = Vec::new();
    let Some(main) = gpus.first() else {
        out.push(check("Placa de vídeo", Level::Info, "Não foi possível identificar a GPU.", None));
        return out;
    };
    let gb = main.vram_gb();
    let level = if gb < 6 { Level::Warn } else { Level::Ok };
    let mut detail = format!("{} — {} GB de VRAM", main.name, gb);
    if gb < 8 {
        detail.push_str(". Abaixo de 8 GB o jogo fica no limite: use Series S e streaming 1500.");
    }
    out.push(check("Placa de vídeo", level, detail, None));

    if main.name.to_lowercase().contains("gtx 10") || main.name.to_lowercase().contains("gtx 9") {
        out.push(check(
            "Ray tracing",
            Level::Error,
            "Essa placa não tem ray tracing no DirectX 12 e o LarpCity fecha com o código 78.",
            None,
        ));
    }

    let console = settings.console.unwrap_or(Console::recommended(gb));
    if console == Console::SeriesX && gb < 12 {
        out.push(check(
            "Perfil",
            Level::Warn,
            format!("Series X pede 16 GB+ de VRAM (12 GB com streaming 3000) e sua placa tem {gb} GB. Pode travar com -2005270523."),
            Some(Fix::UseSeriesS),
        ));
    } else if console == Console::SeriesX && gb < 16 {
        out.push(check("Perfil", Level::Info, format!("Series X com {gb} GB: use streaming 3000 (o otimizador já faz isso). Se travar, volte ao Series S."), None));
    }

    if main.vendor == Vendor::Nvidia {
        let want = recommended_heap_mb(gb);
        match nv_heap {
            Some(Some(mb)) if mb >= 1024 => {
                out.push(check("Shader heap NVIDIA", Level::Ok, format!("Configurado em {mb} MiB."), None))
            }
            Some(_) => out.push(check(
                "Shader heap NVIDIA",
                Level::Error,
                "Está no padrão de 512 MiB do driver: o jogo cai com -2005270523 logo depois da tela de carregamento.",
                Some(Fix::NvidiaHeap(want)),
            )),
            None => out.push(check(
                "Shader heap NVIDIA",
                Level::Warn,
                "Não deu para ler a configuração do driver. Se o jogo cair com -2005270523, aplique a correção.",
                Some(Fix::NvidiaHeap(want)),
            )),
        }
    }

    if main.vendor == Vendor::Amd && settings.channel == Some(crate::settings::Channel::Nvidia) {
        out.push(check(
            "Versão do LarpCity",
            Level::Warn,
            "Você tem placa AMD mas o canal NVIDIA está selecionado. Use o canal AMD na aba Atualizações.",
            None,
        ));
    }

    if gpus.len() > 1 {
        if gpu_pref == Some(2) {
            out.push(check("GPU dedicada", Level::Ok, "O larp.exe usa a GPU de alto desempenho.", None));
        } else {
            out.push(check(
                "GPU dedicada",
                Level::Warn,
                "O PC tem mais de uma GPU. Sem forçar a dedicada, o jogo pode abrir na integrada e fechar com -1073740791.",
                Some(Fix::GpuHighPerformance),
            ));
        }
    }
    out
}

pub fn worst(checks: &[Check]) -> Level {
    checks.iter().map(|c| c.level).max().unwrap_or(Level::Ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn nv_profile_parsing() {
        assert_eq!(parse_nv_profile(r#"C:\L\bin\larp.exe: profile "Larp (shader heap)", shader heap 2048 MiB (0x80000000)"#), Some(Some(2048)));
        assert_eq!(parse_nv_profile(r"C:\L\bin\larp.exe: in no profile, shader heap not set (the driver's 512 MiB)"), Some(None));
        assert_eq!(parse_nv_profile(r#"x: profile "Other", shader heap not set (the driver's 512 MiB)"#), Some(None));
        assert_eq!(parse_nv_profile("error: NVAPI not found"), None);
    }

    fn make_game(dir: &Path, ttdb_len: u64, rpfs: &[&str]) {
        fs::create_dir_all(dir.join("data/ttdb/graphics")).unwrap();
        fs::write(dir.join(GAME_EXE), b"x").unwrap();
        for r in rpfs {
            fs::write(dir.join(r), b"x").unwrap();
        }
        let f = fs::File::create(dir.join("data/ttdb/graphics/ttdb_graphics.ttpf")).unwrap();
        f.set_len(ttdb_len).unwrap();
    }

    #[test]
    fn good_game_passes() {
        let t = tempfile::tempdir().unwrap();
        make_game(t.path(), TTDB_SIZE, &["common.rpf", "levels.rpf", "appdata0.rpf"]);
        let c = game_checks(Some(t.path()));
        assert_eq!(worst(&c), Level::Ok, "{c:?}");
    }

    #[test]
    fn broken_game_reports() {
        let t = tempfile::tempdir().unwrap();
        make_game(t.path(), 1000, &["appdata0.rpf"]);
        let c = game_checks(Some(t.path()));
        assert_eq!(worst(&c), Level::Error);
        assert!(c.iter().any(|x| x.title == "Arquivos .rpf" && x.level == Level::Warn));
        assert!(c.iter().any(|x| x.title == "Banco de texturas" && x.level == Level::Error));
        assert_eq!(game_checks(None)[0].fix, Some(Fix::ScanPc));
    }

    #[test]
    fn system_rules() {
        let mut pc = crate::sysinfo::PcInfo { hags: Some(false), game_mode: Some(false), ram_gb: 8, on_battery: true, ..Default::default() };
        let c = system_checks(&pc);
        assert!(c.iter().any(|x| x.fix == Some(Fix::EnableHags)));
        assert!(c.iter().any(|x| x.fix == Some(Fix::EnableGameMode)));
        assert!(c.iter().any(|x| x.title == "Energia"));
        pc = crate::sysinfo::PcInfo { hags: Some(true), game_mode: Some(true), ram_gb: 32, ..Default::default() };
        assert_eq!(worst(&system_checks(&pc)), Level::Info);
    }

    #[test]
    fn saves_problems() {
        let t = tempfile::tempdir().unwrap();
        let rt = Runtime::new(t.path());
        assert!(saves_checks(Some(&rt)).is_empty());
        fs::create_dir_all(rt.saves().join("saves")).unwrap();
        fs::write(rt.saves().join("saves/a"), b"x").unwrap();
        assert_eq!(saves_checks(Some(&rt))[0].level, Level::Warn);
        fs::create_dir_all(rt.saves().join("storage")).unwrap();
        assert_eq!(saves_checks(Some(&rt))[0].level, Level::Ok);
        fs::create_dir_all(rt.saves().join(crate::TITLE_ID).join("saves")).unwrap();
        assert_eq!(saves_checks(Some(&rt))[0].level, Level::Error);
    }

    #[test]
    fn runtime_package_checks() {
        let t = tempfile::tempdir().unwrap();
        let rt = Runtime::new(t.path());
        fs::create_dir_all(rt.bin()).unwrap();
        fs::write(rt.larp_exe(), b"x").unwrap();
        let c = runtime_checks(Some(&rt));
        assert!(c.iter().any(|x| x.title == "Arquivos do LarpCity" && x.level == Level::Error));
        for d in ["shader-replace", "dlss", "fsr", "D3D12"] {
            fs::create_dir_all(rt.bin().join(d)).unwrap();
        }
        fs::write(rt.bin().join("D3D12/D3D12Core.dll"), b"x").unwrap();
        assert_eq!(worst(&runtime_checks(Some(&rt))), Level::Ok);
    }

    #[test]
    fn gpu_rules() {
        let nv8 = Gpu { name: "NVIDIA GeForce RTX 3070".into(), vram_bytes: 8 << 30, vendor: Vendor::Nvidia };
        let igpu = Gpu { name: "Intel UHD".into(), vram_bytes: 1 << 30, vendor: Vendor::Intel };
        let mut s = Settings::default();
        s.console = Some(Console::SeriesX);
        let c = gpu_checks(&[nv8.clone(), igpu], &s, Some(None), None);
        assert!(c.iter().any(|x| x.fix == Some(Fix::UseSeriesS)));
        assert!(c.iter().any(|x| x.fix == Some(Fix::NvidiaHeap(1024))));
        assert!(c.iter().any(|x| x.fix == Some(Fix::GpuHighPerformance)));
        s.console = Some(Console::SeriesS);
        let c = gpu_checks(&[nv8], &s, Some(Some(1024)), None);
        assert_eq!(worst(&c), Level::Ok, "{c:?}");
    }
}
