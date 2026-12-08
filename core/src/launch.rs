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
