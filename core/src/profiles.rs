//! Perfis prontos: um clique escolhe o console, os graficos da secao
//! `[picture]` e as opcoes de qualidade do proprio jogo (secao `[untested]`
//! do `settings.ini`, as mesmas do menu F10), e o limite de memoria de streaming.
//!
//! Os valores sao um ponto de partida: tudo continua editavel aqui e no F10.
//! O que mais pesa no processador no LarpCity e o numero de desenhos por quadro
//! (distancias de detalhe, arvores, carros em alta, sombras); textura pesa na
//! placa e na VRAM, nao no processador.

use crate::graphics::{self, Picture, Support};
use crate::hw::Hardware;
use crate::perf::History;
use crate::settings::Console;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerfProfile {
    Light,
    Balanced,
    Quality,
    MaxFps,
}

pub const ALL: [PerfProfile; 4] = [PerfProfile::Light, PerfProfile::Balanced, PerfProfile::Quality, PerfProfile::MaxFps];

/// Opcoes de qualidade do jogo (`[untested]`) que os perfis mexem. Valores
/// conferidos na tabela de opcoes do LarpCity (larp-game/src/settings.rs).
pub const QUALITY_KEYS: &[&str] = &[
    "texture_quality",
    "texture_streaming_quality",
    "people_texture_limit",
    "vehicle_texture_limit",
    "vehicle_hd_count",
    "object_detail_distance",
    "grass_lod",
    "tree_quality",
    "tree_tessellation_enabled",
    "directional_shadow_quality",
    "local_shadow_quality",
    "shadow_long_shadows",
    "shadow_grass_shadows",
    "rt_directional_shadows",
    "rt_local_shadows",
    "bvh_quality",
    "reflection_quality",
    "mirror_quality",
    "water_reflection_ssr",
    "volumetrics_quality",
    "particle_quality",
    "hair_simulation_quality",
];

pub struct Spec {
    pub console: Console,
    pub picture: Picture,
    /// Na ordem de `QUALITY_KEYS`.
    pub quality: [&'static str; 22],
    /// MB para `--stream-budget`; `None` = o do jogo.
    pub stream_budget: Option<u32>,
}

impl PerfProfile {
    pub fn label(self) -> &'static str {
        match self {
            PerfProfile::Light => "Leve",
            PerfProfile::Balanced => "Equilibrado",
            PerfProfile::Quality => "Qualidade",
            PerfProfile::MaxFps => "Máximo FPS",
        }
    }

    /// Para quem e (a etiqueta do cartao).
    pub fn badge(self) -> &'static str {
        match self {
            PerfProfile::Light => "8 GB de VRAM · 16 GB de RAM",
            PerfProfile::Balanced => "12 GB de VRAM",
            PerfProfile::Quality => "16 GB+ de VRAM · 32 GB de RAM",
            PerfProfile::MaxFps => "Processador mais fraco",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            PerfProfile::Light => "Series S, upscaler em desempenho, texturas um nível abaixo e menos memória de streaming. Para placas de 8 GB e PCs com 16 GB de RAM.",
            PerfProfile::Balanced => "Series S, upscaler em qualidade, texturas completas e qualidade alta no resto. Sem geração de quadros.",
            PerfProfile::Quality => "Series X, upscaler em qualidade, geração de quadros 2x e quase tudo no alto ou no máximo.",
            PerfProfile::MaxFps => "Corta o que pesa no processador (distâncias de detalhe, árvores, carros em alta, sombras) e mantém as texturas. Sem geração de quadros.",
        }
    }

    pub fn spec(self, sup: &Support) -> Spec {
        let mut p = Picture::default();
        p.set(&graphics::UPSCALER, Some(if sup.dlss_sr { "dlss" } else { "fsr" }));
        let reflex = |p: &mut Picture, v| {
            if sup.reflex {
                p.set(&graphics::REFLEX, Some(v));
            }
        };
        //                 tex    stream  people  vehtex  vehHD  objdist grass  tree   treeTes dirSh  locSh  long  grassSh rtDir  rtLoc  bvh    refl   mirror wSSR  volum  partic hair
        let (console, mode, texture, fg, quality, stream) = match self {
            PerfProfile::Light => (
                Console::SeriesS,
                "performance",
                "1 level down",
                false,
                ["medium", "medium", "medium", "medium", "2", "0.75", "0.5", "medium", "off", "medium", "low", "off", "low", "low", "low", "low", "medium", "low", "off", "medium", "medium", "low"],
                Some(3000),
            ),
            PerfProfile::Balanced => (
                Console::SeriesS,
                "quality",
                "full",
                false,
                ["high", "high", "high", "high", "4", "1", "1", "high", "on", "high", "medium", "on", "medium", "medium", "medium", "medium", "high", "medium", "on", "high", "high", "medium"],
                None,
            ),
            PerfProfile::Quality => (
                Console::SeriesX,
                "quality",
                "full",
                true,
                ["ultra", "ultra", "ultra", "ultra", "6", "1", "1", "ultra", "on", "ultra", "high", "on", "high", "high", "high", "high", "ultra", "high", "on", "ultra", "high", "high"],
                None,
            ),
            PerfProfile::MaxFps => (
                Console::SeriesS,
                "performance",
                "full",
                false,
                ["high", "high", "medium", "high", "1", "0.5", "0.5", "low", "off", "low", "low", "off", "low", "low", "low", "low", "low", "low", "off", "low", "low", "low"],
                Some(3000),
            ),
        };
        p.set(&graphics::MODE, Some(mode));
        p.set(&graphics::TEXTURE, Some(texture));
        if fg {
            p.set(&graphics::FRAME_GENERATION, Some("2x"));
            let generator = if sup.dlss_fg_max >= 2 {
                "dlss"
            } else if sup.fsr || sup.fork {
                "fsr"
            } else {
                "mvfg"
            };
            p.set(&graphics::GENERATOR, Some(generator));
        } else {
            p.set(&graphics::FRAME_GENERATION, Some("off"));
        }
        reflex(&mut p, if self == PerfProfile::MaxFps { "boost" } else { "on" });
        Spec { console, picture: p, quality, stream_budget: stream }
    }
}

/// Qual perfil serve para este PC. Se o historico mostra o jogo abaixo de
/// 40 FPS (mediana das ultimas sessoes), quem segura e o processador.
pub fn recommended(hw: &Hardware, history: &History) -> PerfProfile {
    let mut recent: Vec<f32> = history.sessions.iter().rev().take(3).map(|s| s.fps_avg).filter(|f| *f > 0.0).collect();
    if !recent.is_empty() {
        recent.sort_by(|a, b| a.total_cmp(b));
        if recent[recent.len() / 2] < 40.0 {
            return PerfProfile::MaxFps;
        }
    }
    let vram = hw.main_gpu().map(|g| g.vram_gb()).unwrap_or(0);
    let ram_gb = hw.ram_bytes >> 30;
    match vram {
        16.. if ram_gb >= 24 => PerfProfile::Quality,
        10.. => PerfProfile::Balanced,
        _ => PerfProfile::Light,
    }
}

// ------------------------------------------------------------------ settings.ini

fn entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    let v = v.split([';', '#']).next().unwrap_or("").trim();
    Some((k.trim(), v))
}

/// Valor de uma chave do arquivo (qualquer secao).
pub fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().rev().find_map(|l| entry(l).filter(|(k, _)| *k == key).map(|(_, v)| v))
}

/// Grava `key = value` mexendo so nas linhas dessas chaves; as que faltam
/// entram no fim da secao `[section]` (criada se nao existir).
pub fn set_keys(text: &str, section: &str, pairs: &[(&str, &str)]) -> String {
    let mut lines: Vec<String> = text.trim_start_matches('\u{FEFF}').lines().map(str::to_owned).collect();
    for (key, value) in pairs {
        let line = format!("{key} = {value}");
        if let Some(i) = lines.iter().rposition(|l| entry(l).is_some_and(|(k, _)| k == *key)) {
            lines[i] = line;
            continue;
        }
        let header = format!("[{section}]");
        match lines.iter().position(|l| l.trim() == header) {
            Some(start) => {
                let end = lines[start + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |n| start + 1 + n);
                let after = (start + 1..end).rev().find(|&i| entry(&lines[i]).is_some()).unwrap_or(start);
                lines.insert(after + 1, line);
            }
            None => {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.push(line);
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// O texto do settings.ini com o perfil aplicado (graficos e qualidade do jogo).
pub fn apply_text(text: &str, spec: &Spec) -> String {
    let t = graphics::apply(text, &spec.picture);
    let pairs: Vec<(&str, &str)> = QUALITY_KEYS.iter().copied().zip(spec.quality.iter().copied()).collect();
    set_keys(&t, "untested", &pairs)
}

/// O arquivo ainda esta como o perfil deixou? (Senao e "Personalizado".)
pub fn matches(text: &str, spec: &Spec) -> bool {
    let p = graphics::parse(text);
    graphics::ALL.iter().all(|o| spec.picture.get(o).is_none_or(|v| p.get(o) == Some(v)))
        && QUALITY_KEYS.iter().zip(spec.quality.iter()).all(|(k, v)| get(text, k).is_some_and(|x| x.eq_ignore_ascii_case(v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sup() -> Support {
        let mut s = Support::default();
        s.dlss_sr = true;
        s.reflex = true;
        s.fsr = true;
        s
    }

    #[test]
    fn quality_values_are_ones_the_game_offers() {
        let quality = ["low", "medium", "high", "ultra"];
        let switch = ["off", "on"];
        for p in ALL {
            let s = p.spec(&sup());
            for (k, v) in QUALITY_KEYS.iter().zip(s.quality) {
                let ok = match *k {
                    "vehicle_hd_count" => ["0", "1", "2", "3", "4", "6", "8"].contains(&v),
                    "object_detail_distance" | "grass_lod" => ["0.25", "0.5", "0.75", "1", "1.5", "2", "4"].contains(&v),
                    "tree_tessellation_enabled" | "shadow_long_shadows" | "water_reflection_ssr" => switch.contains(&v),
                    _ => quality.contains(&v),
                };
                assert!(ok, "{p:?}: {k} = {v}");
            }
        }
    }

    #[test]
    fn applies_and_recognises_itself() {
        let ini = "; comentario\n[picture]\nupscaler = fsr\nframe_generation = 2x\n\n[untested]\ndesired_fps = 60\ntree_quality = ultra\n";
        let spec = PerfProfile::MaxFps.spec(&sup());
        assert!(!matches(ini, &spec));
        let out = apply_text(ini, &spec);
        assert!(matches(&out, &spec), "{out}");
        assert!(out.starts_with("; comentario\n[picture]\n"));
        assert_eq!(get(&out, "tree_quality"), Some("low"));
        assert_eq!(get(&out, "desired_fps"), Some("60"));
        assert_eq!(get(&out, "frame_generation"), Some("off"));
        assert_eq!(get(&out, "upscaler"), Some("dlss"));
        assert_eq!(out.matches("[untested]").count(), 1);
        // a qualidade entrou na secao [untested], nao na [picture]
        let untested_at = out.find("[untested]").unwrap();
        assert!(out.find("vehicle_hd_count").unwrap() > untested_at);
        // mexer em uma opcao vira "Personalizado"
        let edited = set_keys(&out, "untested", &[("tree_quality", "high")]);
        assert!(!matches(&edited, &spec));
        assert!(!matches(&out, &PerfProfile::Quality.spec(&sup())));
    }

    #[test]
    fn recommendation() {
        use crate::gpu::Gpu;
        let mut hw = Hardware::default();
        hw.ram_bytes = 16 << 30;
        hw.gpus = vec![Gpu::new("NVIDIA GeForce RTX 3080 Ti", 12 << 30)];
        let mut h = History::default();
        assert_eq!(recommended(&hw, &h), PerfProfile::Balanced);
        for fps in [18.0, 22.0, 35.0] {
            h.sessions.push(crate::perf::Session { fps_avg: fps, ..Default::default() });
        }
        assert_eq!(recommended(&hw, &h), PerfProfile::MaxFps);
        hw.gpus = vec![Gpu::new("NVIDIA GeForce RTX 4080", 16 << 30)];
        h.sessions.clear();
        assert_eq!(recommended(&hw, &h), PerfProfile::Balanced, "16 GB de RAM nao segura o Qualidade");
        hw.ram_bytes = 32 << 30;
        assert_eq!(recommended(&hw, &h), PerfProfile::Quality);
        hw.gpus = vec![Gpu::new("NVIDIA GeForce RTX 3060 Ti", 8 << 30)];
        assert_eq!(recommended(&hw, &h), PerfProfile::Light);
    }
}
