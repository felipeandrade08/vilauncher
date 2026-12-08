//! Como iniciar o larp.exe: os mesmos argumentos e variaveis LARP_* dos
//! launchers .bat oficiais (docs/launchers do repositorio LarpCity).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::settings::{Console, Input, Settings};
use crate::{GAME_EXE, Runtime};

#[derive(Clone, Debug)]
pub struct Plan {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub remove_env: Vec<&'static str>,
    pub cwd: PathBuf,
}

/// `extra`: opcoes do otimizador (LARP_*); `stream_budget`: valor efetivo em MB.
pub fn plan(rt: &Runtime, game_dir: &Path, s: &Settings, console: Console, extra: &[(String, String)], stream_budget: Option<u32>) -> Plan {
    let p = |path: PathBuf| path.to_string_lossy().into_owned();
    let mut args = vec![
        "run".to_string(),
        p(game_dir.join(GAME_EXE)),
        "--console".into(),
        console.arg().into(),
        "--execute".into(),
    ];
    if let Some(mb) = stream_budget {
        args.push("--stream-budget".into());
        args.push(mb.to_string());
    }
    if s.skip_intro {
        // tudo depois de `--` vai para o jogo
        args.push("--".into());
        args.push("-skipToIIS".into());
    }
    let mut env: Vec<(String, String)> = vec![
        ("LARP_CACHE_DIR".into(), p(rt.cache())),
        ("LARP_DATA_DIR".into(), p(rt.data())),
        ("LARP_DLSS_PATH".into(), p(rt.bin().join("dlss"))),
        ("LARP_FSR_PATH".into(), p(rt.bin().join("fsr"))),
        ("LARP_SHADER_REPLACE".into(), p(rt.bin().join("shader-replace"))),
        ("LARP_DISPLAY_MODE".into(), if s.borderless { "borderless" } else { "windowed" }.into()),
    ];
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
    if s.no_mods {
        set("LARP_NO_MODS", "1");
    }
    for (k, v) in extra {
        if k.starts_with("LARP_") && !env.iter().any(|(e, _)| e == k) {
            env.push((k.clone(), v.clone()));
        }
    }
    remove_env.retain(|k| !env.iter().any(|(e, _)| e == k));
    Plan { exe: rt.larp_exe(), args, env, remove_env, cwd: rt.root.clone() }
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

/// Fase da preparacao dos shaders lida do play.log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderPhase {
    Starting,
    /// `n` shaders de execucoes anteriores na fila.
    Queued(u64),
    Ready,
}

pub fn shader_phase(lines: &[String]) -> ShaderPhase {
    if lines.iter().any(|l| l.contains(SHADERS_READY)) {
        return ShaderPhase::Ready;
    }
    for l in lines.iter().rev() {
        if l.contains("creations in earlier runs are queued") {
            if let Some(i) = l.find(" queued=") {
                let n: String = l[i + 8..].chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = n.parse() {
                    return ShaderPhase::Queued(n);
                }
            }
        }
    }
    ShaderPhase::Starting
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_matches_official_bat() {
        let rt = Runtime::new("C:/Larp");
        let mut s = Settings::default();
        s.input = Input::PlayStation;
        s.stream_budget = Some(2500);
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesS, &[("LARP_REFLEX".into(), "on".into()), ("LARP_CONTROLS".into(), "pad".into())], Some(2500));
        let a = pl.args.join(" ");
        assert!(a.starts_with("run D:/GTA"), "{a}");
        assert!(a.contains("--console series-s --execute --stream-budget 2500 -- -skipToIIS"), "{a}");
        let get = |k: &str| pl.env.iter().find(|(e, _)| e == k).map(|(_, v)| v.as_str());
        assert_eq!(get("LARP_PROMPTS"), Some("playstation"));
        assert_eq!(get("LARP_DS_TRIGGERS"), Some("1"));
        assert_eq!(get("LARP_DISPLAY_MODE"), Some("borderless"));
        assert_eq!(get("LARP_REFLEX"), Some("on"));
        // o otimizador nao sobrescreve o que o launcher ja definiu
        assert_eq!(get("LARP_CONTROLS"), Some("pad"));
        assert_eq!(pl.env.iter().filter(|(k, _)| k == "LARP_CONTROLS").count(), 1);
        assert!(pl.remove_env.contains(&"LARP_MOUSE_CAMERA"));
        assert!(!pl.remove_env.contains(&"LARP_DS_TRIGGERS"));
        // LARP_LOG e um filtro de log do larp: o launcher nunca deve mexer nele
        assert!(get("LARP_LOG").is_none());

        s.skip_intro = false;
        s.stream_budget = None;
        s.input = Input::KeyboardMouse;
        let pl = plan(&rt, Path::new("D:/GTA"), &s, Console::SeriesX, &[], None);
        assert!(pl.args.ends_with(&["--console".into(), "series-x".into(), "--execute".into()]));
    }

    #[test]
    fn shader_phases() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(shader_phase(&l(&["x"])), ShaderPhase::Starting);
        let q = "2026-12-08T05:00:00Z  INFO larp_gpu::pipeline::make: pipelines: those of the title's creations in earlier runs are queued listed=96000 queued=95120 quad_mask_variants=3";
        assert_eq!(shader_phase(&l(&[q])), ShaderPhase::Queued(95120));
        assert_eq!(shader_phase(&l(&[q, "pipelines: every queued one is made, the title gets its input"])), ShaderPhase::Ready);
    }
}
