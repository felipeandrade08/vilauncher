//! Configuracao recomendada para o PC do usuario, usando so opcoes que existem
//! no LarpCity (docs/environment-variables.md e docs/faq.md do projeto).
//!
//! E uma recomendacao pelo hardware, nao uma medicao de FPS: o usuario sempre
//! pode trocar o objetivo ou passar para o modo manual (menu F10 do jogo).

use serde::{Deserialize, Serialize};

use crate::gpu::Vendor;
use crate::settings::Console;
use crate::sysinfo::PcInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Goal {
    /// Mais quadros por segundo.
    Fps,
    #[default]
    Balanced,
    /// Imagem mais nitida.
    Quality,
}

impl Goal {
    pub fn label(self) -> &'static str {
        match self {
            Goal::Fps => "Mais FPS",
            Goal::Balanced => "Equilibrado",
            Goal::Quality => "Mais qualidade",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gen {
    Rtx20,
    Rtx30,
    Rtx40,
    Rtx50,
    Rdna2,
    Rdna3,
    Rdna4,
    Arc,
    /// Sem ray tracing (GTX, RX 5000 e mais antigas).
    NoRt,
    Unknown,
}

impl Gen {
    pub fn label(self) -> &'static str {
        match self {
            Gen::Rtx20 => "RTX 20",
            Gen::Rtx30 => "RTX 30",
            Gen::Rtx40 => "RTX 40",
            Gen::Rtx50 => "RTX 50",
            Gen::Rdna2 => "Radeon RX 6000",
            Gen::Rdna3 => "Radeon RX 7000",
            Gen::Rdna4 => "Radeon RX 9000",
            Gen::Arc => "Intel Arc",
            Gen::NoRt => "sem ray tracing",
            Gen::Unknown => "desconhecida",
        }
    }
    fn nvidia_rtx(self) -> bool {
        matches!(self, Gen::Rtx20 | Gen::Rtx30 | Gen::Rtx40 | Gen::Rtx50)
    }
}

/// Primeiro numero de 4 digitos depois de um prefixo ("RTX 4070" -> 4070).
fn model_number(name: &str, prefix: &str) -> Option<u32> {
    let up = name.to_ascii_uppercase();
    let i = up.find(prefix)? + prefix.len();
    let digits: String = up[i..].trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() == 4 { digits.parse().ok() } else { None }
}

pub fn generation(name: &str) -> Gen {
    if let Some(n) = model_number(name, "RTX") {
        return match n / 1000 {
            2 => Gen::Rtx20,
            3 => Gen::Rtx30,
            4 => Gen::Rtx40,
            5 => Gen::Rtx50,
            _ => Gen::Unknown,
        };
    }
    if let Some(n) = model_number(name, "RX") {
        return match n / 1000 {
            6 => Gen::Rdna2,
            7 => Gen::Rdna3,
            9 => Gen::Rdna4,
            _ => Gen::NoRt,
        };
    }
    let up = name.to_ascii_uppercase();
    if up.contains("ARC") {
        Gen::Arc
    } else if up.contains("GTX") || up.contains("QUADRO P") {
        Gen::NoRt
    } else {
        Gen::Unknown
    }
}

/// 0 = entrada, 1 = intermediaria, 2 = topo. Placas de notebook descem um degrau.
pub fn tier(name: &str) -> u8 {
    let n = model_number(name, "RTX").or_else(|| model_number(name, "RX")).unwrap_or(0);
    let class = (n % 1000) / 10; // 4070 -> 7, 7900 -> 90
    let t: u8 = if n == 0 {
        0
    } else if model_number(name, "RX").is_some() {
        match n % 1000 {
            x if x >= 800 => 2,
            x if x >= 700 => 1,
            _ => 0,
        }
    } else {
        match class {
            8 | 9 => 2,
            7 => 1,
            _ => 0,
        }
    };
    let laptop = { let l = name.to_ascii_lowercase(); l.contains("laptop") || l.contains("mobile") || l.contains("max-q") };
    if laptop { t.saturating_sub(1) } else { t }
}

/// Uma opcao aplicada ao jogo (variavel LARP_*), com explicacao.
#[derive(Clone, Debug, PartialEq)]
pub struct Tweak {
    pub var: &'static str,
    pub value: String,
    pub label: &'static str,
    pub shown: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub console: Console,
    pub stream_budget: Option<u32>,
    pub tweaks: Vec<Tweak>,
    pub notes: Vec<String>,
}

impl Profile {
    pub fn env(&self) -> Vec<(String, String)> {
        self.tweaks.iter().map(|t| (t.var.to_string(), t.value.clone())).collect()
    }
}

const SCALES: [(&str, &str); 5] = [
    ("ultra performance", "Ultra desempenho (33%)"),
    ("performance", "Desempenho (50%)"),
    ("balanced", "Equilibrado (58%)"),
    ("quality", "Qualidade (67%)"),
    ("ultra quality", "Ultra qualidade (77%)"),
];

/// Limite de streaming por VRAM (docs: 1500 em 6 GB, 2000–2500 em 8 GB, 2500–3000 em 10–12 GB).
pub fn stream_budget_for(vram_gb: u32) -> Option<u32> {
    match vram_gb {
        0 => None,
        1..=6 => Some(1500),
        7..=8 => Some(2000),
        9..=10 => Some(2500),
        11..=12 => Some(3000),
        _ => None,
    }
}

pub fn recommend(pc: &PcInfo, goal: Goal) -> Profile {
    let gpu_name = pc.gpu().map(|g| g.name.clone()).unwrap_or_default();
    let vendor = pc.gpu().map(|g| g.vendor).unwrap_or(Vendor::Other);
    let vram = pc.vram_gb();
    let geracao = generation(&gpu_name);
    let t = tier(&gpu_name) as i32;
    // Tabela do LarpCity: 12 GB podem usar Series X com streaming 3000. Vale a pena
    // quando o monitor e 1440p+ (o Series S sai sempre em 1080p).
    let big_screen = pc.display.as_ref().is_some_and(|d| d.height >= 1440);
    let console = if vram >= 16 || (vram >= 12 && big_screen && goal != Goal::Fps) { Console::SeriesX } else { Console::SeriesS };
    let mut tweaks = Vec::new();
    let mut notes = Vec::new();
    let mut add = |var: &'static str, value: &str, label: &'static str, shown: &str, why: String| {
        tweaks.push(Tweak { var, value: value.into(), label, shown: shown.into(), why });
    };

    // Resolucao de saida: Series X sai em 4K; abaixo disso, usar a do monitor economiza VRAM.
    let mut out_h = if console == Console::SeriesX { 2160 } else { 1080 };
    if let Some(d) = &pc.display {
        if console == Console::SeriesX {
            let res = if d.width == 3440 && d.height == 1440 {
                Some(("3440x1440", "3440x1440 (ultrawide)", 1440))
            } else if d.width == 5120 && d.height == 1440 {
                Some(("5120x1440", "5120x1440 (super ultrawide)", 1440))
            } else if d.height < 1440 {
                Some(("1080p", "1920x1080", 1080))
            } else if d.height < 2160 {
                Some(("1440p", "2560x1440", 1440))
            } else {
                None
            };
            if let Some((v, shown, h)) = res {
                out_h = h;
                add("LARP_RESOLUTION", v, "Resolução", shown, format!("Igual ao seu monitor ({}x{}). Renderizar em 4K para mostrar numa tela menor só gasta VRAM.", d.width, d.height));
            }
        }
    }

    // Upscaler
    let upscaler = if geracao.nvidia_rtx() {
        Some(("dlss", "DLSS"))
    } else if matches!(geracao, Gen::Rdna2 | Gen::Rdna3 | Gen::Rdna4 | Gen::Arc) || vendor == Vendor::Amd || vendor == Vendor::Intel {
        Some(("fsr", "FSR"))
    } else {
        None
    };
    if let Some((u, shown)) = upscaler {
        add(
            "LARP_UPSCALER",
            u,
            "Upscaler",
            shown,
            if u == "dlss" { "Sua placa NVIDIA RTX tem DLSS: melhor imagem por FPS.".into() } else { "FSR funciona em placas AMD e Intel.".into() },
        );
        // escala: comeca pelo nivel da placa, ajusta pela resolucao e pelo objetivo
        let mut idx: i32 = 1 + t; // entrada: desempenho, media: equilibrado, topo: qualidade
        if out_h <= 1080 {
            idx += 1; // em 1080p a imagem interna ja e pequena
        }
        if out_h >= 2160 {
            idx -= 1;
        }
        idx += match goal {
            Goal::Fps => -1,
            Goal::Balanced => 0,
            Goal::Quality => 1,
        };
        let idx = idx.clamp(0, 4) as usize;
        let (v, shown) = SCALES[idx];
        add(
            "LARP_UPSCALER_SCALE",
            v,
            "Escala do upscaler",
            shown,
            format!("Para uma placa {} saindo em {}p com objetivo \"{}\".", ["de entrada", "intermediária", "topo de linha"][t.clamp(0, 2) as usize], out_h, goal.label()),
        );
    }

    // Geracao de quadros (precisa de upscaler)
    let fg: Option<(u8, &str, &str)> = match (geracao, goal) {
        (Gen::Rtx50, Goal::Fps) => Some((4, "dlss", "DLSS 4x")),
        (Gen::Rtx50, _) | (Gen::Rtx40, Goal::Balanced) | (Gen::Rtx40, Goal::Quality) => Some((2, "dlss", "DLSS 2x")),
        (Gen::Rtx40, Goal::Fps) => Some((3, "dlss", "DLSS 3x")),
        (Gen::Rtx20 | Gen::Rtx30, Goal::Fps) => Some((2, "fsr", "FSR 2x")),
        (Gen::Rdna3 | Gen::Rdna4, Goal::Fps | Goal::Balanced) => Some((2, "fsr", "FSR 2x")),
        (Gen::Rdna2 | Gen::Arc, Goal::Fps) => Some((2, "fsr", "FSR 2x")),
        _ => None,
    };
    match fg {
        Some((n, generator, shown)) if upscaler.is_some() => {
            add("LARP_FRAME_GENERATION", &format!("{n}x"), "Geração de quadros", shown, if generator == "dlss" {
                "Placas RTX 40/50 geram quadros extras no hardware: o jogo fica bem mais liso.".into()
            } else {
                "Gera quadros extras pelo FSR. Aumenta a fluidez, com um pouco mais de atraso no controle.".into()
            });
            add("LARP_FRAME_GENERATOR", generator, "Gerador de quadros", &generator.to_uppercase(), "Quem gera os quadros extras.".into());
            if n > 2 {
                add("LARP_MFG_UNLOCKER", "1", "Multi Frame Generation", "Ligado", "Necessário para mais de 2x nas RTX 40/50.".into());
            }
        }
        _ if upscaler.is_some() => {
            add("LARP_FRAME_GENERATION", "off", "Geração de quadros", "Desligada", match goal {
                Goal::Quality => "Objetivo \"Mais qualidade\": sem quadros gerados, menor atraso no controle.".into(),
                _ => "Nesta placa, quadros gerados trazem mais atraso do que ganho. Escolha \"Mais FPS\" para ligar.".into(),
            });
        }
        _ => {}
    }

    if vendor == Vendor::Nvidia && geracao.nvidia_rtx() {
        let (v, shown) = if goal == Goal::Fps { ("boost", "Ligado + Boost") } else { ("on", "Ligado") };
        add("LARP_REFLEX", v, "NVIDIA Reflex", shown, "Diminui o atraso entre o controle e a tela.".into());
    }

    // Texturas e streaming conforme a VRAM
    let td = match vram {
        1..=6 => Some(("2", "2 níveis abaixo")),
        7..=8 => Some(("1", "1 nível abaixo")),
        _ => None,
    };
    if let Some((v, shown)) = td {
        add("LARP_TEXTURE_DETAIL", v, "Detalhe de texturas", shown, format!("Com {vram} GB de VRAM a memória enche e o jogo trava ou fecha depois de alguns minutos (FAQ do LarpCity)."));
    }
    let stream_budget = stream_budget_for(vram);
    if console == Console::SeriesX && vram < 16 {
        notes.push(format!("Com {vram} GB de VRAM e monitor grande, o perfil Series X em 1440p deixa a imagem mais nítida. Se travar, escolha \"Mais FPS\" (volta ao Series S)."));
    }

    // Menos engasgos ao dirigir (FAQ do LarpCity)
    add("LARP_PIPELINE_WAIT_MS", "8", "Espera de shaders", "8 ms por quadro", "Reduz os engasgos quando um shader novo aparece, como ao dirigir por áreas novas.".into());
    if pc.ram_gb >= 64 {
        add("LARP_KEEP_GRAPHICS_PIPELINES", "1", "Shaders na RAM", "Todos", format!("Com {} GB de RAM dá para manter todos os shaders na memória: menos engasgos.", pc.ram_gb));
    }

    // Avisos que nao viram opcao
    if pc.ram_gb > 0 && pc.ram_gb < 16 {
        notes.push(format!("{} GB de RAM é pouco para este jogo (16 GB é o mínimo confortável). Feche navegador e outros programas antes de jogar.", pc.ram_gb));
    } else if pc.ram_gb > 0 && pc.ram_gb <= 16 {
        notes.push("Com 16 GB de RAM, deixe o arquivo de paginação do Windows ligado num SSD (gerenciado pelo sistema).".into());
    }
    if pc.on_battery {
        notes.push("O notebook está na bateria: ligue na tomada, senão a placa de vídeo roda bem mais devagar.".into());
    }
    if let Some(d) = &pc.display {
        if d.hz >= 120 && fg.is_some() {
            notes.push(format!("Seu monitor é de {} Hz: com geração de quadros o jogo aproveita melhor essa taxa.", d.hz));
        }
    }
    if geracao == Gen::NoRt {
        notes.push("Essa placa não tem ray tracing no DirectX 12: o LarpCity não roda nela.".into());
    }

    Profile { console, stream_budget, tweaks, notes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Gpu;
    use crate::sysinfo::Display;

    fn pc(name: &str, vram: u64, ram: u32, w: u32, h: u32) -> PcInfo {
        PcInfo {
            gpus: vec![Gpu { name: name.into(), vram_bytes: vram << 30, vendor: crate::gpu::vendor_of(name) }],
            ram_gb: ram,
            threads: 16,
            display: Some(Display { width: w, height: h, hz: 144 }),
            ..Default::default()
        }
    }

    fn get<'a>(p: &'a Profile, var: &str) -> Option<&'a str> {
        p.tweaks.iter().find(|t| t.var == var).map(|t| t.value.as_str())
    }

    #[test]
    fn generations_and_tiers() {
        assert_eq!(generation("NVIDIA GeForce RTX 4070 SUPER"), Gen::Rtx40);
        assert_eq!(generation("NVIDIA GeForce RTX 5090"), Gen::Rtx50);
        assert_eq!(generation("AMD Radeon RX 7800 XT"), Gen::Rdna3);
        assert_eq!(generation("AMD Radeon RX 9070 XT"), Gen::Rdna4);
        assert_eq!(generation("NVIDIA GeForce GTX 1660 SUPER"), Gen::NoRt);
        assert_eq!(generation("Intel(R) Arc(TM) A770 Graphics"), Gen::Arc);
        assert_eq!(tier("NVIDIA GeForce RTX 4060"), 0);
        assert_eq!(tier("NVIDIA GeForce RTX 4070"), 1);
        assert_eq!(tier("NVIDIA GeForce RTX 4090"), 2);
        assert_eq!(tier("NVIDIA GeForce RTX 4080 Laptop GPU"), 1);
        assert_eq!(tier("AMD Radeon RX 7900 XTX"), 2);
        assert_eq!(tier("AMD Radeon RX 6600"), 0);
    }

    #[test]
    fn rtx4060_8gb_1080p() {
        let p = recommend(&pc("NVIDIA GeForce RTX 4060", 8, 16, 1920, 1080), Goal::Balanced);
        assert_eq!(p.console, Console::SeriesS);
        assert_eq!(p.stream_budget, Some(2000));
        assert_eq!(get(&p, "LARP_UPSCALER"), Some("dlss"));
        assert_eq!(get(&p, "LARP_UPSCALER_SCALE"), Some("balanced"));
        assert_eq!(get(&p, "LARP_FRAME_GENERATION"), Some("2x"));
        assert_eq!(get(&p, "LARP_TEXTURE_DETAIL"), Some("1"));
        assert_eq!(get(&p, "LARP_RESOLUTION"), None);
        assert!(get(&p, "LARP_MFG_UNLOCKER").is_none());
    }

    #[test]
    fn rtx4070_12gb_1440p_uses_series_x() {
        let p = recommend(&pc("NVIDIA GeForce RTX 4070", 12, 32, 2560, 1440), Goal::Balanced);
        assert_eq!(p.console, Console::SeriesX);
        assert_eq!(get(&p, "LARP_RESOLUTION"), Some("1440p"));
        assert_eq!(p.stream_budget, Some(3000));
        let f = recommend(&pc("NVIDIA GeForce RTX 4070", 12, 32, 2560, 1440), Goal::Fps);
        assert_eq!(f.console, Console::SeriesS);
        let small = recommend(&pc("NVIDIA GeForce RTX 4070", 12, 32, 1920, 1080), Goal::Balanced);
        assert_eq!(small.console, Console::SeriesS);
    }

    #[test]
    fn rtx4090_1440p_fps() {
        let p = recommend(&pc("NVIDIA GeForce RTX 4090", 24, 64, 2560, 1440), Goal::Fps);
        assert_eq!(p.console, Console::SeriesX);
        assert_eq!(get(&p, "LARP_RESOLUTION"), Some("1440p"));
        assert_eq!(get(&p, "LARP_UPSCALER_SCALE"), Some("balanced"));
        assert_eq!(get(&p, "LARP_FRAME_GENERATION"), Some("3x"));
        assert_eq!(get(&p, "LARP_MFG_UNLOCKER"), Some("1"));
        assert_eq!(get(&p, "LARP_REFLEX"), Some("boost"));
        assert_eq!(get(&p, "LARP_KEEP_GRAPHICS_PIPELINES"), Some("1"));
        assert_eq!(p.stream_budget, None);
    }

    #[test]
    fn rtx3070_quality_no_fg_and_amd_fsr() {
        let p = recommend(&pc("NVIDIA GeForce RTX 3070", 8, 32, 1920, 1080), Goal::Quality);
        assert_eq!(get(&p, "LARP_FRAME_GENERATION"), Some("off"));
        assert_eq!(get(&p, "LARP_UPSCALER_SCALE"), Some("ultra quality"));
        let a = recommend(&pc("AMD Radeon RX 7800 XT", 16, 32, 3840, 2160), Goal::Balanced);
        assert_eq!(a.console, Console::SeriesX);
        assert_eq!(get(&a, "LARP_UPSCALER"), Some("fsr"));
        assert_eq!(get(&a, "LARP_FRAME_GENERATOR"), Some("fsr"));
        assert_eq!(get(&a, "LARP_RESOLUTION"), None); // monitor 4K: fica em 4K
        assert_eq!(get(&a, "LARP_UPSCALER_SCALE"), Some("balanced"));
        assert!(get(&a, "LARP_REFLEX").is_none());
    }

    #[test]
    fn notes_for_weak_pc() {
        let mut x = pc("NVIDIA GeForce RTX 3050 Laptop GPU", 4, 8, 1920, 1080);
        x.on_battery = true;
        let p = recommend(&x, Goal::Balanced);
        assert_eq!(p.stream_budget, Some(1500));
        assert_eq!(get(&p, "LARP_TEXTURE_DETAIL"), Some("2"));
        assert!(p.notes.iter().any(|n| n.contains("bateria")));
        assert!(p.notes.iter().any(|n| n.contains("8 GB de RAM")));
    }
}
