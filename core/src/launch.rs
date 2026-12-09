//! Como iniciar o larp.exe: os mesmos argumentos e variaveis LARP_* dos
//! launchers .bat oficiais (docs/launchers do repositorio LarpCity).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::settings::{Console, Flavor, Input, Settings};
use crate::{GAME_EXE, Runtime};

#[derive(Clone, Debug)]
pub struct Plan {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub remove_env: Vec<&'static str>,
    /// Tira todas as LARP_* herdadas antes (como o bin\launch.ps1 do larp-amd faz).
    pub clear_larp_env: bool,
    pub cwd: PathBuf,
}

pub fn plan(rt: &Runtime, game_dir: &Path, s: &Settings, console: Console) -> Plan {
    let p = |path: PathBuf| path.to_string_lossy().into_owned();
    let mut args = vec![
        "run".to_string(),
        p(game_dir.join(GAME_EXE)),
        "--console".into(),
        console.arg().into(),
        "--execute".into(),
    ];
    if let Some(mb) = s.stream_budget {
        args.push("--stream-budget".into());
        args.push(mb.to_string());
    }
    if s.skip_intro {
        // tudo depois de `--` vai para o jogo
        args.push("--".into());
        args.push("-skipToIIS".into());
    }
    let fork = s.flavor == Flavor::LarpAmd;
    let mut env: Vec<(String, String)> = vec![
        ("LARP_CACHE_DIR".into(), p(rt.cache())),
        ("LARP_DATA_DIR".into(), p(rt.data())),
        ("LARP_DLSS_PATH".into(), p(rt.bin().join("dlss"))),
        ("LARP_FSR_PATH".into(), p(rt.bin().join("fsr"))),
        ("LARP_DISPLAY_MODE".into(), if s.borderless { "borderless" } else { "windowed" }.into()),
    ];
    if !fork {
        // o larp-amd acha a pasta sozinho ao lado do larp.exe (e o launch.ps1 dele nao define)
        env.push(("LARP_SHADER_REPLACE".into(), p(rt.bin().join("shader-replace"))));
    } else {
        // o que o bin\launch.ps1 do larp-amd faz com o options.ini
        let a = &s.amd;
        let fr = if [30, 40, 60].contains(&a.frame_rate) { a.frame_rate } else { 60 };
        env.push(("LARP_FRAME_RATE".into(), fr.to_string()));
        if let Some(w) = a.wave_lanes.filter(|w| *w == 32 || *w == 64) {
            env.push(("LARP_HOST_MAX_WAVE".into(), w.to_string()));
        }
        if a.darner_mouse {
            env.push(("LARP_MNK".into(), "1".into()));
        }
        if let Some(v) = a.fsr_fg_version.as_deref().filter(|v| *v == "3.1" || *v == "4.0") {
            env.push(("LARP_FSR_FG_VERSION".into(), v.into()));
        }
        if a.gpu_debug {
            env.push(("LARP_D3D12_DRED".into(), "1".into()));
        }
        if let Some(on) = a.heap_first_lane {
            env.push(("LARP_HEAP_FIRST_LANE".into(), if on { "1" } else { "0" }.into()));
        }
    }
    if s.pipeline_wait {
        // so de execucao: nao muda o cache de shaders (docs/environment-variables.md do LarpCity)
        env.push(("LARP_PIPELINE_WAIT_MS".into(), PIPELINE_WAIT_MS.to_string()));
    }
    if s.mfg_unlocker {
        // Desligado no launcher: nao mexe, vale o que estiver no menu F10.
        env.push(("LARP_MFG_UNLOCKER".into(), "1".into()));
    }
    let mut remove_env = vec!["LARP_CONTROLS_INI", "LARP_MOUSE_CAMERA", "LARP_VEHICLE_AUTO_CENTER", "LARP_DS_TRIGGERS"];
    let mut set = |k: &str, v: &str| env.push((k.into(), v.into()));
    match s.input {
        Input::KeyboardMouse => {
            set("LARP_CONTROLS", "mnk");
            set("LARP_PROMPTS", "keys");
            set("LARP_CONTROLS_INI", &p(rt.root.join("controls.ini")));
            set("LARP_MOUSE_CAMERA", "direct");
            set("LARP_KEYBOARD_DRIVING", "1");
            set("LARP_VEHICLE_AUTO_CENTER", "0");
        }
        Input::Xbox => {
            set("LARP_CONTROLS", "pad");
            set("LARP_PROMPTS", "xbox");
            set("LARP_KEYBOARD_DRIVING", "0");
        }
        Input::PlayStation => {
            set("LARP_CONTROLS", "pad");
            set("LARP_PROMPTS", "playstation");
            set("LARP_KEYBOARD_DRIVING", "0");
            set("LARP_DS_TRIGGERS", "1");
        }
    }
    extras(&mut env, &mut remove_env, s);
    remove_env.retain(|k| !env.iter().any(|(e, _)| e == k));
    Plan { exe: rt.larp_exe(), args, env, remove_env, clear_larp_env: fork, cwd: rt.root.clone() }
}

/// Inicia o jogo. A saida de console do larp.exe vai para `launcher_log`
/// (o proprio larp grava o `logs\play.log`).
pub fn spawn(plan: &Plan, launcher_log: &Path) -> std::io::Result<Child> {
    if let Some(dir) = launcher_log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let log = std::fs::File::create(launcher_log)?;
    let mut cmd = Command::new(&plan.exe);
    cmd.args(&plan.args)
        .current_dir(&plan.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    for k in &plan.remove_env {
        cmd.env_remove(k);
    }
    if plan.clear_larp_env {
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().to_ascii_uppercase().starts_with("LARP_") {
                cmd.env_remove(&k);
            }
        }
    }
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::winutil::CREATE_NO_WINDOW);
    }
    cmd.spawn()
}

/// As opcoes extras (Controles, Tela, Mods). So entra o que difere do padrao do LarpCity.
fn extras(env: &mut Vec<(String, String)>, remove_env: &mut Vec<&'static str>, s: &Settings) {
    use crate::settings::{Prompts, VehicleCenter};
    let x = &s.extras;
    let mut put = |k: &str, v: String| {
        env.retain(|(e, _)| e != k);
        env.push((k.into(), v));
    };
    match x.prompts {
        Prompts::Auto => {}
        Prompts::Keys => put("LARP_PROMPTS", "keys".into()),
        Prompts::Xbox => put("LARP_PROMPTS", "xbox".into()),
        Prompts::PlayStation => put("LARP_PROMPTS", "playstation".into()),
    }
    if x.first_person {
        put("LARP_FIRST_PERSON", "1".into());
    }
    if let Some(c) = x.vehicle_center {
        put("LARP_VEHICLE_AUTO_CENTER", match c { VehicleCenter::On => "1", VehicleCenter::Auto => "auto", VehicleCenter::Off => "0" }.into());
    }
    if s.input == Input::KeyboardMouse {
        if !x.mouse_direct {
            put("LARP_MOUSE_CAMERA", "stick".into());
        }
        if (x.mouse_sens - 1.0).abs() > 0.01 {
            put("LARP_MOUSE_CAMERA_SENS", format!("{:.5}", crate::settings::MOUSE_SENS_BASE * x.mouse_sens.clamp(0.2, 4.0)));
        }
    }
    if let Some(c) = x.ds_lightbar.as_deref().filter(|c| !c.is_empty()) {
        put("LARP_DS_LIGHTBAR", c.into());
    }
    if x.ds_trigger_wall {
        put("LARP_DS_TRIGGER_RUMBLE", "wall".into());
    }
    if let Some(h) = x.ds_haptics {
        put("LARP_DS_HAPTICS", if h { "1" } else { "0" }.into());
    }
    if let Some(g) = x.ds_gain_db {
        put("LARP_HAPTICS_GAIN_DB", format!("{:.1}", g.clamp(-24.0, 24.0)));
    }
    if x.hdr {
        put("LARP_HDR", "1".into());
        put("LARP_HDR_PAPER_WHITE", x.hdr_paper_white.clamp(80, 500).to_string());
        if let Some(n) = x.hdr_max_nits {
            put("LARP_HDR_MAX_NITS", n.clamp(200, 10000).to_string());
        }
    }
    if x.stretch {
        put("LARP_STRETCH", "1".into());
    }
    match x.skip_videos {
        1 => put("LARP_SKIP_BINK", "1".into()),
        2 => put("LARP_SKIP_BINK", "all".into()),
        _ => {}
    }
    if !x.load_mods {
        put("LARP_NO_MODS", "1".into());
    }
    if x.trainer {
        put("LARP_TRAINER", "1".into());
    }
    if x.dred && s.flavor == Flavor::LarpCity {
        put("LARP_D3D12_DRED", "1".into());
    }
    // o que o usuario pode ter deixado no Windows e o launcher agora decide
    for k in ["LARP_PROMPTS", "LARP_FIRST_PERSON", "LARP_MOUSE_CAMERA_SENS", "LARP_DS_LIGHTBAR", "LARP_DS_TRIGGER_RUMBLE", "LARP_HDR", "LARP_STRETCH", "LARP_SKIP_BINK", "LARP_NO_MODS", "LARP_TRAINER"] {
        if !remove_env.contains(&k) {
            remove_env.push(k);
        }
    }
}

/// Espera por quadro de um shader novo (a sugestao da documentacao do LarpCity).
pub const PIPELINE_WAIT_MS: u32 = 8;

/// A mesma abertura, mas so para compilar: o larp faz os pipelines que as
/// partidas anteriores listaram, grava e sai sozinho antes de qualquer
/// controle (`LARP_PRELOAD=1`, que nao muda o cache).
pub fn preload(mut plan: Plan) -> Plan {
    plan.env.retain(|(k, _)| k != "LARP_PRELOAD");
    plan.env.push(("LARP_PRELOAD".into(), "1".into()));
    plan
}

/// Andamento do pre-carregamento lido do log.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreloadProgress {
    /// Pipelines na fila no comeco (as que partidas anteriores listaram).
    pub queued: Option<u64>,
    /// Ainda sendo feitas (da linha de FPS a cada 5 s).
    pub left: Option<u64>,
    pub done: bool,
}

impl PreloadProgress {
    pub fn line(&mut self, line: &str) {
        let l = crate::strip_ansi(line);
        if l.contains("earlier runs are queued") {
            self.queued = num_after(&l, "queued=");
        } else if l.contains("preload done") {
            self.done = true;
        } else if let Some(at) = l.find(" being made)") {
            let digits: String = l[..at].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
            if let Ok(n) = digits.parse() {
                self.left = Some(n);
            }
        }
    }

    /// 0..1, quando da para saber.
    pub fn fraction(&self) -> Option<f32> {
        if self.done {
            return Some(1.0);
        }
        let q = self.queued.filter(|q| *q > 0)?;
        let left = self.left.unwrap_or(q).min(q);
        Some(1.0 - left as f32 / q as f32)
    }
}

fn num_after(line: &str, key: &str) -> Option<u64> {
    let at = line.find(key)? + key.len();
    line[at..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

/// Linha que o larp grava quando termina de compilar os shaders e libera os controles.
pub const SHADERS_READY: &str = "every queued one is made";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_matches_official_bat() {
        let rt = Runtime::new("C:/Larp");
        let mut s = Settings::default();
        s.input = Input::PlayStation;
        s.stream_budget = Some(2500);
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS);
        let a = pl.args.join(" ");
        assert!(a.starts_with("run D:/GTA"), "{a}");
        assert!(a.contains("--console series-s --execute --stream-budget 2500 -- -skipToIIS"), "{a}");
        let get = |k: &str| pl.env.iter().find(|(e, _)| e == k).map(|(_, v)| v.as_str());
        assert_eq!(get("LARP_PROMPTS"), Some("playstation"));
        assert_eq!(get("LARP_DS_TRIGGERS"), Some("1"));
        assert_eq!(get("LARP_DISPLAY_MODE"), Some("borderless"));
        assert!(pl.remove_env.contains(&"LARP_MOUSE_CAMERA"));
        assert!(!pl.remove_env.contains(&"LARP_DS_TRIGGERS"));
        // LARP_LOG e um filtro de log do larp: o launcher nunca deve mexer nele
        assert!(get("LARP_LOG").is_none());
        assert!(get("LARP_MFG_UNLOCKER").is_none());
        s.mfg_unlocker = true;
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS);
        assert_eq!(pl.env.iter().find(|(k, _)| k == "LARP_MFG_UNLOCKER").map(|(_, v)| v.as_str()), Some("1"));
        s.mfg_unlocker = false;

        s.skip_intro = false;
        s.stream_budget = None;
        s.input = Input::KeyboardMouse;
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesX);
        assert!(pl.args.ends_with(&["--console".into(), "series-x".into(), "--execute".into()]));
        assert!(!pl.clear_larp_env);
        assert!(get_in(&pl, "LARP_SHADER_REPLACE").is_some());
    }

    #[test]
    fn pipeline_wait_and_preload() {
        let rt = Runtime::new("C:/Larp");
        let mut s = Settings::default();
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS);
        assert_eq!(get_in(&pl, "LARP_PIPELINE_WAIT_MS"), Some("8"));
        assert!(get_in(&pl, "LARP_PRELOAD").is_none());
        let pre = preload(pl.clone());
        assert_eq!(get_in(&pre, "LARP_PRELOAD"), Some("1"));
        assert_eq!(pre.args, pl.args, "mesmos argumentos: mesmo cache");
        s.pipeline_wait = false;
        assert!(get_in(&plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS), "LARP_PIPELINE_WAIT_MS").is_none());

        let mut p = PreloadProgress::default();
        assert_eq!(p.fraction(), None);
        p.line("\u{1b}[2m2026\u{1b}[0m INFO larp_gpu::pipeline::make: pipelines: those of the title's creations in earlier runs are queued \u{1b}[3mlisted\u{1b}[0m=93725 \u{1b}[3mqueued\u{1b}[0m=90000 quad_mask_variants=505");
        assert_eq!(p.queued, Some(90000));
        assert_eq!(p.fraction(), Some(0.0));
        p.line("INFO larp_gpu::host: 33.7 fps, 29.7 ms/frame (0.6 ms preparing), 1 draws/frame; dropped per frame: 0 without a host pipeline (22500 being made), 0 indirect executions");
        assert_eq!(p.left, Some(22500));
        assert!((p.fraction().unwrap() - 0.75).abs() < 1e-6);
        p.line("INFO larp_gpu::pipeline::make: pipelines: preload done, leaving made=90000 blobs_not_written=0");
        assert!(p.done);
        assert_eq!(p.fraction(), Some(1.0));
    }

    #[test]
    fn extras_become_larp_variables() {
        use crate::settings::{Prompts, VehicleCenter};
        let rt = Runtime::new("C:/Larp");
        let mut s = Settings::default();
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS);
        for k in ["LARP_HDR", "LARP_STRETCH", "LARP_SKIP_BINK", "LARP_NO_MODS", "LARP_TRAINER", "LARP_D3D12_DRED", "LARP_FIRST_PERSON", "LARP_MOUSE_CAMERA_SENS"] {
            assert!(get_in(&pl, k).is_none(), "{k} so quando pedido");
        }
        assert_eq!(get_in(&pl, "LARP_VEHICLE_AUTO_CENTER"), Some("0"), "teclado: o padrao de antes continua");
        assert!(pl.remove_env.contains(&"LARP_HDR"));
        let x = &mut s.extras;
        x.prompts = Prompts::PlayStation;
        x.first_person = true;
        x.vehicle_center = Some(VehicleCenter::Auto);
        x.mouse_sens = 2.0;
        x.mouse_direct = false;
        x.ds_lightbar = Some("#FF3E8A".into());
        x.ds_trigger_wall = true;
        x.ds_haptics = Some(false);
        x.hdr = true;
        x.hdr_paper_white = 9999;
        x.stretch = true;
        x.skip_videos = 2;
        x.load_mods = false;
        x.trainer = true;
        x.dred = true;
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS);
        let want = [
            ("LARP_PROMPTS", "playstation"),
            ("LARP_FIRST_PERSON", "1"),
            ("LARP_VEHICLE_AUTO_CENTER", "auto"),
            ("LARP_MOUSE_CAMERA", "stick"),
            ("LARP_MOUSE_CAMERA_SENS", "0.00300"),
            ("LARP_DS_LIGHTBAR", "#FF3E8A"),
            ("LARP_DS_TRIGGER_RUMBLE", "wall"),
            ("LARP_DS_HAPTICS", "0"),
            ("LARP_HDR", "1"),
            ("LARP_HDR_PAPER_WHITE", "500"),
            ("LARP_STRETCH", "1"),
            ("LARP_SKIP_BINK", "all"),
            ("LARP_NO_MODS", "1"),
            ("LARP_TRAINER", "1"),
            ("LARP_D3D12_DRED", "1"),
        ];
        for (k, v) in want {
            assert_eq!(get_in(&pl, k), Some(v), "{k}");
            assert_eq!(pl.env.iter().filter(|(e, _)| e == k).count(), 1, "{k} uma vez so");
            assert!(!pl.remove_env.contains(&k), "{k} nao pode ser removida depois de definida");
        }
    }

    fn get_in<'a>(pl: &'a Plan, k: &str) -> Option<&'a str> {
        pl.env.iter().find(|(e, _)| e == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn larp_amd_matches_its_launch_ps1() {
        let rt = Runtime::new("C:/Larp-AMD");
        let mut s = Settings::default();
        s.flavor = Flavor::LarpAmd;
        let pl = plan(&rt, Path::new("D:/Jogo"), &s, Console::SeriesS);
        assert!(pl.clear_larp_env);
        assert_eq!(get_in(&pl, "LARP_FRAME_RATE"), Some("60"));
        assert!(get_in(&pl, "LARP_SHADER_REPLACE").is_none());
        assert!(get_in(&pl, "LARP_HEAP_FIRST_LANE").is_none(), "padrao: o larp-amd decide pela placa");
        s.amd.wave_lanes = Some(32);
        s.amd.heap_first_lane = Some(false);
        s.amd.fsr_fg_version = Some("3.1".into());
        s.amd.gpu_debug = true;
        s.amd.darner_mouse = true;
        s.amd.frame_rate = 40;
        let pl = plan(&rt, Path::new("D:/Jogo"), &s, Console::SeriesS);
        for (k, v) in [("LARP_HOST_MAX_WAVE", "32"), ("LARP_HEAP_FIRST_LANE", "0"), ("LARP_FSR_FG_VERSION", "3.1"), ("LARP_D3D12_DRED", "1"), ("LARP_MNK", "1"), ("LARP_FRAME_RATE", "40")] {
            assert_eq!(get_in(&pl, k), Some(v), "{k}");
        }
        // valores fora do que o launch.ps1 aceita nao vao
        s.amd.wave_lanes = Some(48);
        s.amd.frame_rate = 144;
        let pl = plan(&rt, Path::new("D:/Jogo"), &s, Console::SeriesS);
        assert!(get_in(&pl, "LARP_HOST_MAX_WAVE").is_none());
        assert_eq!(get_in(&pl, "LARP_FRAME_RATE"), Some("60"));
    }
}
