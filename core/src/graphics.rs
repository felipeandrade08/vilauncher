//! Opcoes de imagem do LarpCity (upscaler, geracao de quadros, Reflex,
//! texturas): o que a placa suporta, a recomendacao para o PC e a leitura e
//! gravacao no `settings.ini` do jogo (`data\7952987A\settings.ini`, secao
//! `[picture]`), o mesmo arquivo do menu F10. Assim o jogador continua podendo
//! ajustar tudo dentro do jogo.
//!
//! Chaves e valores conferidos no codigo do LarpCity
//! (`crates/larp-game/src/settings.rs`) e em `docs/environment-variables.md`.

use std::path::{Path, PathBuf};

use crate::Runtime;
use crate::gpu::{Gpu, Vendor};
use crate::hw::Hardware;

/// Um valor possivel: o texto gravado no arquivo e o que o launcher mostra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub ini: &'static str,
    pub label: &'static str,
}

const fn c(ini: &'static str, label: &'static str) -> Choice {
    Choice { ini, label }
}

/// Uma opcao do arquivo. Sem valor (`None`) = "default": o LarpCity decide.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub key: &'static str,
    pub label: &'static str,
    /// O que "padrao" significa para essa opcao.
    pub default_label: &'static str,
    pub choices: &'static [Choice],
}

pub const UPSCALER: Opt = Opt {
    key: "upscaler",
    label: "Upscaler",
    default_label: "Automático (DLSS ou FSR)",
    choices: &[c("dlss", "DLSS"), c("fsr", "FSR"), c("dittosr", "DittoSR"), c("off", "Desligado (o do jogo)")],
};

pub const MODE: Opt = Opt {
    key: "upscaler_mode",
    label: "Modo do upscaler",
    default_label: "Padrão (desempenho)",
    choices: &[
        c("native", "Nativo (só anti-aliasing)"),
        c("ultra quality", "Ultra qualidade"),
        c("quality", "Qualidade"),
        c("balanced", "Equilibrado"),
        c("performance", "Desempenho"),
        c("ultra performance", "Ultra desempenho"),
    ],
};

pub const FRAME_GENERATION: Opt = Opt {
    key: "frame_generation",
    label: "Geração de quadros",
    default_label: "Padrão (desligada)",
    choices: &[c("off", "Desligada"), c("2x", "2x"), c("3x", "3x"), c("4x", "4x"), c("5x", "5x"), c("6x", "6x")],
};

pub const GENERATOR: Opt = Opt {
    key: "frame_generator",
    label: "Gerador de quadros",
    default_label: "Automático (DLSS ou FSR)",
    choices: &[c("dlss", "DLSS"), c("fsr", "FSR"), c("mvfg", "MVFG (do LarpCity, qualquer placa)"), c("ditto", "DittoSR")],
};

pub const REFLEX: Opt = Opt {
    key: "reflex",
    label: "NVIDIA Reflex",
    default_label: "Padrão (ligado)",
    choices: &[c("on", "Ligado"), c("boost", "Boost (clock máximo)"), c("off", "Desligado")],
};

pub const TEXTURE: Opt = Opt {
    key: "texture_detail",
    label: "Detalhe de textura",
    default_label: "Padrão (completo)",
    choices: &[c("full", "Completo"), c("1 level down", "1 nível abaixo"), c("2 levels down", "2 níveis abaixo")],
};

/// So no larp-amd: AMD Radeon Anti-Lag 2 (desliga sozinho com geracao de quadros).
pub const ANTILAG: Opt = Opt {
    key: "antilag2",
    label: "AMD Anti-Lag 2",
    default_label: "Padrão (desligado)",
    choices: &[c("on", "Ligado"), c("off", "Desligado")],
};

pub const ALL: [Opt; 7] = [UPSCALER, MODE, FRAME_GENERATION, GENERATOR, REFLEX, TEXTURE, ANTILAG];

/// Os valores escolhidos, na ordem de [`ALL`]. `None` = padrao do LarpCity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub values: [Option<&'static str>; 7],
}

impl Picture {
    fn idx(opt: &Opt) -> usize {
        ALL.iter().position(|o| o.key == opt.key).expect("opcao conhecida")
    }
    pub fn get(&self, opt: &Opt) -> Option<&'static str> {
        self.values[Self::idx(opt)]
    }
    pub fn set(&mut self, opt: &Opt, v: Option<&'static str>) {
        self.values[Self::idx(opt)] = v;
    }

    /// Para guardar no historico de desempenho.
    pub fn to_strings(&self) -> Vec<Option<String>> {
        self.values.iter().map(|v| v.map(str::to_owned)).collect()
    }

    /// O contrario de `to_strings` (valores desconhecidos viram padrao).
    pub fn from_strings(v: &[Option<String>]) -> Picture {
        let mut p = Picture::default();
        for (opt, val) in ALL.iter().zip(v) {
            let found = val.as_deref().and_then(|x| opt.choices.iter().find(|c| c.ini == x)).map(|c| c.ini);
            p.set(opt, found);
        }
        p
    }

    /// Texto de uma opcao como o launcher mostra.
    pub fn label(&self, opt: &Opt) -> &'static str {
        match self.get(opt) {
            Some(v) => opt.choices.iter().find(|c| c.ini == v).map(|c| c.label).unwrap_or(v),
            None => opt.default_label,
        }
    }

    /// O upscaler que vai rodar de fato nessa placa.
    pub fn effective_upscaler(&self, sup: &Support) -> &'static str {
        match self.get(&UPSCALER) {
            Some(v) => v,
            None if sup.dlss_sr => "dlss",
            None if sup.fsr => "fsr",
            None => "off",
        }
    }

    /// O gerador de quadros que vai rodar de fato.
    pub fn effective_generator(&self, sup: &Support) -> &'static str {
        match self.get(&GENERATOR) {
            Some(v) => v,
            None if sup.dlss_fg_max > 0 => "dlss",
            None => "fsr",
        }
    }

    /// Multiplicador pedido (1 = desligada).
    pub fn multiplier(&self) -> u32 {
        match self.get(&FRAME_GENERATION) {
            None | Some("off") => 1,
            Some(v) => v.trim_end_matches('x').parse().unwrap_or(1),
        }
    }

    /// Resumo curto para a aba Jogar: "DLSS Qualidade · Geração 2x (FSR)".
    pub fn summary(&self, sup: &Support) -> String {
        let up = self.effective_upscaler(sup);
        let mut s = match up {
            "off" => "Upscaler do jogo".to_string(),
            _ => format!("{} {}", up_label(up), mode_short(self.get(&MODE).unwrap_or("performance"))),
        };
        let m = self.multiplier();
        if m > 1 {
            s += &format!("  ·  Geração {m}x ({})", up_label(self.effective_generator(sup)));
        }
        s
    }

    /// Problemas da combinacao escolhida nessa placa (vazio = tudo certo).
    pub fn problems(&self, sup: &Support) -> Vec<String> {
        let mut out = Vec::new();
        let up = self.effective_upscaler(sup);
        match up {
            "dlss" if !sup.dlss_sr => out.push("DLSS só funciona em placas NVIDIA RTX. Use FSR.".to_string()),
            "fsr" if !sup.fsr => out.push("A pasta bin\\fsr do LarpCity não foi encontrada: o FSR não vai carregar.".into()),
            "dittosr" if !sup.dittosr => out.push("DittoSR não está instalado (pasta bin\\dittosr).".into()),
            _ => {}
        }
        let m = self.multiplier();
        if m > 1 {
            if up == "off" {
                out.push("A geração de quadros precisa de um upscaler (DLSS, FSR ou DittoSR): com o upscaler desligado ela não liga.".into());
            }
            let generator = self.effective_generator(sup);
            let max = sup.max_multiplier(generator);
            if max == 0 {
                out.push(match generator {
                    "dlss" if sup.sm86.as_ref().is_some_and(|m| !m.enabled) => {
                        "O DLSSG for SM86 está instalado mas desativado: ative-o em Gráficos para a geração DLSS funcionar nesta placa.".into()
                    }
                    "dlss" if sup.rtx_gen.is_some_and(|g| g < 40) => {
                        "A geração de quadros DLSS nas RTX 20/30 precisa do mod DLSSG for SM86 (ou do MFG Unlocker com o Streamline). Instale em Gráficos, ou use FSR ou MVFG.".into()
                    }
                    "dlss" => "A geração de quadros DLSS precisa de uma placa NVIDIA RTX 40 ou 50. Use FSR ou MVFG.".into(),
                    "fsr" => "A pasta bin\\fsr do LarpCity não foi encontrada.".into(),
                    "ditto" => "DittoSR não está instalado (pasta bin\\dittosr).".into(),
                    _ => format!("O gerador {generator} não está disponível."),
                });
            } else if m > max {
                out.push(match generator {
                    "fsr" | "ditto" => format!("{} gera só 1 quadro extra: o máximo é 2x.", up_label(generator)),
                    "dlss" if sup.rtx_gen.is_some_and(|g| g < 40) && sup.sm86.is_some() => {
                        format!("O DLSSG for SM86 está limitado a {max}x. Dá para liberar até 6x em Gráficos.")
                    }
                    _ if sup.rtx_gen == Some(40) && !sup.mfg_unlocker => "Na RTX 40 a geração DLSS vai até 2x. Para 3x ou mais, ative o MFG Unlocker ou use MVFG.".into(),
                    _ if sup.rtx_gen == Some(50) && !sup.mfg_unlocker => "Na RTX 50 a geração DLSS vai até 4x. Para 5x ou 6x, ative o MFG Unlocker ou use MVFG.".into(),
                    _ => format!("Nessa placa a geração {} vai até {max}x.", up_label(generator)),
                });
            }
        }
        if sup.fork {
            if matches!(self.get(&GENERATOR), Some("mvfg" | "ditto")) {
                out.push("O larp-amd não tem MVFG nem DittoSR: use FSR ou DLSS.".into());
            }
            if self.get(&UPSCALER) == Some("dittosr") {
                out.push("O larp-amd não tem DittoSR: use FSR ou DLSS.".into());
            }
        }
        // dois proxies ao mesmo tempo (o mod pede um so)
        if sup.sm86.is_some() && sup.mfg_unlocker && sup.unlocker_dll.as_ref().is_some_and(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("winmm.dll"))) {
            out.push("O DLSSG for SM86 e o MFG Unlocker externo (winmm.dll) são dois proxies: use um só. Desligue o MFG Unlocker.".into());
        }
        out
    }
}

fn up_label(v: &str) -> &'static str {
    match v {
        "dlss" => "DLSS",
        "fsr" => "FSR",
        "dittosr" | "ditto" => "DittoSR",
        "mvfg" => "MVFG",
        _ => "?",
    }
}

fn mode_short(v: &str) -> &'static str {
    match v {
        "native" => "Nativo",
        "ultra quality" => "Ultra qualidade",
        "quality" => "Qualidade",
        "balanced" => "Equilibrado",
        "performance" => "Desempenho",
        "ultra performance" => "Ultra desempenho",
        _ => "",
    }
}

/// Geracao da RTX pelo nome: "RTX 4070" -> 40, "RTX 3060 Laptop" -> 30.
pub fn rtx_generation(name: &str) -> Option<u32> {
    let n = name.to_ascii_lowercase();
    let after = &n[n.find("rtx")? + 3..];
    let digits: String = after.trim_start().chars().take_while(char::is_ascii_digit).collect();
    if digits.len() == 4 {
        let g: u32 = digits[..2].parse().ok()?;
        (20..=90).contains(&g).then_some(g)
    } else {
        None
    }
}

/// O que a placa e o LarpCity instalado conseguem fazer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Support {
    pub vendor: Option<Vendor>,
    /// 20, 30, 40, 50... para NVIDIA RTX.
    pub rtx_gen: Option<u32>,
    pub dlss_sr: bool,
    /// Maior multiplicador da geracao DLSS (0 = nao gera).
    pub dlss_fg_max: u32,
    pub fsr: bool,
    pub dittosr: bool,
    pub reflex: bool,
    /// O MFG Unlocker esta ligado no launcher.
    pub mfg_unlocker: bool,
    /// DLL externa do MFG Unlocker encontrada (necessaria nas RTX 20/30).
    pub unlocker_dll: Option<PathBuf>,
    /// Pasta com os arquivos do NVIDIA Streamline (sl.interposer.dll...).
    pub streamline: Option<PathBuf>,
    /// Mod DLSSG for SM86 instalado em Larp\bin (geracao DLSS nas RTX 20/30).
    pub sm86: Option<crate::sm86::Installed>,
    /// larp-amd: sem DittoSR e MVFG, geracao ate 4x, com Anti-Lag 2.
    pub fork: bool,
}

/// Arquivos do Streamline que o LarpCity pede para o MFG Unlocker externo.
pub const STREAMLINE_FILES: &[&str] = &["sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll", "nvngx_dlssg.dll"];

impl Support {
    pub fn new(gpu: Option<&Gpu>, rt: Option<&Runtime>, mfg_unlocker: bool) -> Self {
        Self::for_flavor(gpu, rt, mfg_unlocker, crate::settings::Flavor::LarpCity)
    }

    pub fn for_flavor(gpu: Option<&Gpu>, rt: Option<&Runtime>, mfg_unlocker: bool, flavor: crate::settings::Flavor) -> Self {
        let mut s = Support { mfg_unlocker, fork: flavor == crate::settings::Flavor::LarpAmd, ..Default::default() };
        if let Some(rt) = rt {
            let bin = rt.bin();
            s.fsr = bin.join("fsr").is_dir();
            s.dittosr = !s.fork && bin.join("dittosr").is_dir();
            s.unlocker_dll = unlocker_dirs(rt)
                .into_iter()
                .flat_map(|d| [d.join("winmm.dll"), d.join("MFGUnlocker.dll")])
                .chain([bin.join("winmm.dll")])
                .find(|p| p.is_file());
            s.streamline = [bin.join("streamline"), bin.join("dlss")]
                .into_iter()
                .find(|d| STREAMLINE_FILES.iter().all(|f| d.join(f).is_file()));
            s.sm86 = crate::sm86::detect(rt);
        }
        let Some(g) = gpu else { return s };
        s.vendor = Some(g.vendor);
        if g.vendor == Vendor::Nvidia {
            s.rtx_gen = rtx_generation(&g.name);
            s.dlss_sr = s.rtx_gen.is_some();
            s.reflex = true;
            s.dlss_fg_max = match s.rtx_gen {
                Some(g) if g >= 50 => {
                    if mfg_unlocker { 6 } else { 4 }
                }
                Some(40) => {
                    if mfg_unlocker { 6 } else { 2 }
                }
                // RTX 20/30: com o mod DLSSG for SM86 (ate 4x, ou 6x pelo .ini)...
                Some(_) if s.sm86.as_ref().is_some_and(|m| m.enabled) => s.sm86.as_ref().map_or(2, |m| m.max_multiplier),
                // ...ou com o unlocker externo + Streamline, que em geral fica em 2x
                Some(_) if mfg_unlocker && s.unlocker_dll.is_some() && s.streamline.is_some() => 2,
                _ => 0,
            };
        }
        if s.fork {
            s.dlss_fg_max = s.dlss_fg_max.min(4);
        }
        s
    }

    /// Maior multiplicador de um gerador nessa placa (0 = indisponivel).
    pub fn max_multiplier(&self, generator: &str) -> u32 {
        match generator {
            "dlss" => self.dlss_fg_max,
            "fsr" => {
                if self.fsr { 2 } else { 0 }
            }
            "ditto" => {
                if self.dittosr { 2 } else { 0 }
            }
            "mvfg" if !self.fork => 6,
            _ => 0,
        }
    }

    /// Valor disponivel nessa placa? (para desabilitar no menu)
    pub fn allows(&self, opt: &Opt, v: &str) -> bool {
        match (opt.key, v) {
            ("upscaler", "dlss") => self.dlss_sr,
            ("upscaler", "fsr") => self.fsr,
            ("upscaler", "dittosr") => self.dittosr,
            ("frame_generator", g) => self.max_multiplier(g) > 0,
            ("reflex", _) => self.reflex,
            ("antilag2", _) => self.fork && self.vendor == Some(Vendor::Amd),
            ("frame_generation", m) if self.fork => !matches!(m, "5x" | "6x"),
            _ => true,
        }
    }

    /// A opcao aparece nessa versao/placa?
    pub fn shows(&self, opt: &Opt) -> bool {
        match opt.key {
            "reflex" => self.reflex,
            "antilag2" => self.fork && self.vendor == Some(Vendor::Amd),
            _ => true,
        }
    }

    /// O MFG Unlocker faz diferenca nessa placa?
    pub fn unlocker_useful(&self) -> bool {
        self.rtx_gen.is_some_and(|g| g >= 20)
    }

    /// O que falta para o MFG Unlocker funcionar (RTX 20/30 precisam da DLL externa e do Streamline).
    pub fn unlocker_missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.rtx_gen.is_some_and(|g| g < 40) {
            if self.unlocker_dll.is_none() {
                out.push("a DLL do MFG Unlocker (winmm.dll ou MFGUnlocker.dll) em Larp\\bin\\mfg");
            }
            if self.streamline.is_none() {
                out.push("os arquivos do NVIDIA Streamline (sl.interposer.dll e outros) em Larp\\bin\\streamline");
            }
        }
        out
    }
}

/// Pastas onde o LarpCity procura a DLL externa do MFG Unlocker.
pub fn unlocker_dirs(rt: &Runtime) -> Vec<PathBuf> {
    let mut v = vec![rt.bin().join("mfg"), rt.root.join("mfg")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for d in ["larp\\mfg", "larp\\mfg-unlocker", "darner\\mfg", "darner\\mfg-unlocker"] {
            v.push(local.join(d));
        }
    }
    v
}

/// Recomendacao para o PC, seguindo a tabela de docs/setup-and-quickstart.md
/// do LarpCity (passo 4), pela VRAM e pelo que a placa suporta.
pub fn recommend(hw: &Hardware, sup: &Support) -> Picture {
    let mut p = Picture::default();
    let gpu = hw.main_gpu();
    let gb = gpu.map(|g| g.vram_gb()).unwrap_or(0);
    let integrated = gpu.is_none_or(|g| g.integrated);

    p.set(&UPSCALER, Some(if sup.dlss_sr { "dlss" } else { "fsr" }));
    let mode = match gb {
        _ if integrated => "ultra performance",
        16.. => "quality",
        12..=15 => "quality",
        8..=11 => "balanced",
        _ => "performance",
    };
    p.set(&MODE, Some(mode));

    // geracao 2x a partir de 8 GB (a tabela pede 2x; com 16 GB+ ate 4x, mas 2x e o mais estavel)
    if !integrated && gb >= 8 {
        p.set(&FRAME_GENERATION, Some("2x"));
        let generator = if sup.dlss_fg_max >= 2 {
            "dlss"
        } else if sup.fsr || sup.fork {
            "fsr"
        } else {
            "mvfg"
        };
        p.set(&GENERATOR, Some(generator));
    } else {
        p.set(&FRAME_GENERATION, Some("off"));
    }

    let texture = match gb {
        _ if integrated => "2 levels down",
        0..=6 => "2 levels down",
        7..=8 => "1 level down",
        _ => "full",
    };
    p.set(&TEXTURE, Some(texture));
    if sup.reflex {
        p.set(&REFLEX, Some("on"));
    }
    p
}

// ------------------------------------------------------------------ arquivo

/// O settings.ini do menu F10 (ao lado dos saves).
pub fn settings_ini(rt: &Runtime) -> PathBuf {
    rt.saves().join("settings.ini")
}

const SECTION: &str = "picture";

/// `key = value` de uma linha (sem comentario no fim), como o LarpCity le.
fn entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.split([';', '#']).next().unwrap_or("").trim()))
}

/// Le as opcoes de imagem de um texto de settings.ini. Valor desconhecido
/// ou "default" = padrao.
pub fn parse(text: &str) -> Picture {
    let mut p = Picture::default();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let Some((k, v)) = entry(line) else { continue };
        if let Some(opt) = ALL.iter().find(|o| o.key == k) {
            let found = opt.choices.iter().find(|c| c.ini.eq_ignore_ascii_case(v)).map(|c| c.ini);
            p.set(opt, found);
        }
    }
    p
}

/// Grava as opcoes num texto de settings.ini, mexendo so nas linhas delas
/// (o resto do arquivo e os comentarios ficam), como o menu F10 faz.
pub fn apply(text: &str, p: &Picture) -> String {
    let mut lines: Vec<String> = text.trim_start_matches('\u{FEFF}').lines().map(str::to_owned).collect();
    for opt in ALL {
        let line = format!("{} = {}", opt.key, p.get(&opt).unwrap_or("default"));
        let existing = lines.iter().rposition(|l| entry(l).is_some_and(|(k, _)| k == opt.key));
        // padrao numa chave que o arquivo nem tem: nada a escrever
        if existing.is_none() && p.get(&opt).is_none() {
            continue;
        }
        if let Some(i) = existing {
            let comment = lines[i].split_once('=').and_then(|(_, v)| v.find([';', '#']).map(|at| v[at..].trim_end().to_string()));
            lines[i] = match comment {
                Some(cm) => format!("{line} {cm}"),
                None => line,
            };
            continue;
        }
        let header = format!("[{SECTION}]");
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

pub fn load(rt: &Runtime) -> Picture {
    std::fs::read_to_string(settings_ini(rt)).map(|t| parse(&t)).unwrap_or_default()
}

/// Grava no settings.ini do jogo (troca segura: escreve num .tmp e renomeia).
pub fn save(rt: &Runtime, p: &Picture) -> Result<(), String> {
    let path = settings_ini(rt);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let new = apply(&old, p);
    if new == old {
        return Ok(());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("Não foi possível criar {}: {e}", dir.display()))?;
    let tmp = path.with_extension("ini.vilauncher-tmp");
    std::fs::write(&tmp, new).map_err(|e| format!("Não foi possível gravar o settings.ini: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("Não foi possível gravar o settings.ini: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu;

    fn hw(name: &str, gb: u64) -> Hardware {
        Hardware { gpus: gpu::sorted(vec![Gpu::new(name, gb << 30)]), ..Default::default() }
    }
    fn sup(name: &str, unlocker: bool) -> Support {
        let mut s = Support::new(Some(&Gpu::new(name, 8 << 30)), None, unlocker);
        s.fsr = true;
        s
    }

    #[test]
    fn rtx_generations() {
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 4070 SUPER"), Some(40));
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 3060 Laptop GPU"), Some(30));
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 5090"), Some(50));
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 2060"), Some(20));
        assert_eq!(rtx_generation("NVIDIA GeForce GTX 1660 SUPER"), None);
    }

    #[test]
    fn dlss_frame_generation_by_card() {
        assert_eq!(sup("NVIDIA GeForce RTX 5080", false).dlss_fg_max, 4);
        assert_eq!(sup("NVIDIA GeForce RTX 4070", false).dlss_fg_max, 2);
        assert_eq!(sup("NVIDIA GeForce RTX 4070", true).dlss_fg_max, 6);
        // RTX 30 sem os arquivos do unlocker: nao gera
        assert_eq!(sup("NVIDIA GeForce RTX 3070", true).dlss_fg_max, 0);
        let mut s = sup("NVIDIA GeForce RTX 3070", true);
        assert!(s.dlss_sr);
        assert_eq!(s.unlocker_missing().len(), 2);
        s.unlocker_dll = Some("x".into());
        s.streamline = Some("y".into());
        assert!(s.unlocker_missing().is_empty());
        assert!(!sup("AMD Radeon RX 7800 XT", false).dlss_sr);
        assert!(!sup("AMD Radeon RX 7800 XT", false).reflex);
    }

    #[test]
    fn larp_amd_has_fewer_options() {
        let g = Gpu::new("AMD Radeon RX 7800 XT", 16 << 30);
        let mut s = Support::for_flavor(Some(&g), None, false, crate::settings::Flavor::LarpAmd);
        s.fsr = true;
        assert!(s.shows(&ANTILAG) && s.allows(&ANTILAG, "on"));
        assert!(!s.allows(&GENERATOR, "mvfg"));
        assert!(!s.allows(&FRAME_GENERATION, "6x"));
        let p = recommend(&hw("AMD Radeon RX 7800 XT", 16), &s);
        assert_eq!(p.get(&GENERATOR), Some("fsr"));
        let mut q = Picture::default();
        q.set(&GENERATOR, Some("mvfg"));
        q.set(&FRAME_GENERATION, Some("2x"));
        assert!(q.problems(&s).iter().any(|m| m.contains("não tem MVFG")));
        let city = Support::new(Some(&g), None, false);
        assert!(!city.shows(&ANTILAG));
        let rtx = Support::for_flavor(Some(&Gpu::new("NVIDIA GeForce RTX 5090", 32 << 30)), None, true, crate::settings::Flavor::LarpAmd);
        assert_eq!(rtx.dlss_fg_max, 4);
    }

    #[test]
    fn sm86_mod_unlocks_rtx30() {
        let mut s = sup("NVIDIA GeForce RTX 3070", false);
        s.sm86 = Some(crate::sm86::Installed { enabled: true, max_multiplier: 4, engine: "DLSS".into() });
        // recalcula como o Support::new faria
        s.dlss_fg_max = 4;
        let p = recommend(&hw("NVIDIA GeForce RTX 3070", 8), &s);
        assert_eq!(p.get(&GENERATOR), Some("dlss"));
        let mut q = p.clone();
        q.set(&FRAME_GENERATION, Some("6x"));
        assert!(q.problems(&s)[0].contains("limitado a 4x"), "{:?}", q.problems(&s));
        // desativado: avisa
        s.sm86.as_mut().unwrap().enabled = false;
        s.dlss_fg_max = 0;
        assert!(p.problems(&s)[0].contains("desativado"));
    }

    #[test]
    fn recommendations_follow_the_table() {
        let s = sup("NVIDIA GeForce RTX 4070", false);
        let p = recommend(&hw("NVIDIA GeForce RTX 4070", 12), &s);
        assert_eq!(p.get(&UPSCALER), Some("dlss"));
        assert_eq!(p.get(&MODE), Some("quality"));
        assert_eq!(p.get(&FRAME_GENERATION), Some("2x"));
        assert_eq!(p.get(&GENERATOR), Some("dlss"));
        assert!(p.problems(&s).is_empty(), "{:?}", p.problems(&s));

        // RTX 3070 8 GB sem unlocker: DLSS para upscaling, FSR gera os quadros
        let s = sup("NVIDIA GeForce RTX 3070", false);
        let p = recommend(&hw("NVIDIA GeForce RTX 3070", 8), &s);
        assert_eq!(p.get(&UPSCALER), Some("dlss"));
        assert_eq!(p.get(&MODE), Some("balanced"));
        assert_eq!(p.get(&GENERATOR), Some("fsr"));
        assert_eq!(p.get(&TEXTURE), Some("1 level down"));
        assert!(p.problems(&s).is_empty());

        // AMD: FSR em tudo, sem Reflex
        let s = sup("AMD Radeon RX 7900 XTX", false);
        let p = recommend(&hw("AMD Radeon RX 7900 XTX", 24), &s);
        assert_eq!(p.get(&UPSCALER), Some("fsr"));
        assert_eq!(p.get(&REFLEX), None);

        // 6 GB: desempenho, sem geracao, texturas 2 niveis abaixo
        let s = sup("NVIDIA GeForce RTX 2060", false);
        let p = recommend(&hw("NVIDIA GeForce RTX 2060", 6), &s);
        assert_eq!(p.get(&MODE), Some("performance"));
        assert_eq!(p.multiplier(), 1);
        assert_eq!(p.get(&TEXTURE), Some("2 levels down"));
    }

    #[test]
    fn problems_found() {
        let s = sup("NVIDIA GeForce RTX 3070", false);
        let mut p = Picture::default();
        p.set(&FRAME_GENERATION, Some("2x"));
        p.set(&GENERATOR, Some("dlss"));
        assert!(p.problems(&s)[0].contains("MFG Unlocker"));
        p.set(&GENERATOR, Some("fsr"));
        p.set(&FRAME_GENERATION, Some("4x"));
        assert!(p.problems(&s)[0].contains("2x"));
        p.set(&GENERATOR, Some("mvfg"));
        assert!(p.problems(&s).is_empty());
        p.set(&UPSCALER, Some("off"));
        assert!(p.problems(&s)[0].contains("precisa de um upscaler"));
        let amd = sup("AMD Radeon RX 6700 XT", false);
        let mut p = Picture::default();
        p.set(&UPSCALER, Some("dlss"));
        assert!(p.problems(&amd)[0].contains("RTX"));
    }

    #[test]
    fn file_roundtrip_keeps_everything_else() {
        let text = "; meu arquivo\n[picture]\nresolution = 1920x1080\nupscaler = fsr ; escolhi\nframe_rate = 60\n\n[layer]\npipeline_cache_dir = D:\\cache\n";
        let mut p = parse(text);
        assert_eq!(p.get(&UPSCALER), Some("fsr"));
        assert_eq!(p.get(&MODE), None);
        p.set(&UPSCALER, Some("dlss"));
        p.set(&MODE, Some("quality"));
        let out = apply(text, &p);
        assert!(out.contains("upscaler = dlss ; escolhi"), "{out}");
        assert!(out.contains("; meu arquivo"));
        assert!(out.contains("pipeline_cache_dir = D:\\cache"));
        // chave nova entra na secao picture, antes de [layer]
        let pic = out.find("upscaler_mode = quality").unwrap();
        assert!(pic < out.find("[layer]").unwrap(), "{out}");
        assert_eq!(parse(&out), p);
        assert_eq!(Picture::from_strings(&p.to_strings()), p);
        // arquivo vazio
        let out = apply("", &p);
        assert!(out.starts_with("[picture]\n"), "{out}");
        assert_eq!(parse(&out), p);
        // valores com outra caixa e "default"
        let p = parse("[picture]\nupscaler_mode = Ultra Performance\nupscaler = default\n");
        assert_eq!(p.get(&MODE), Some("ultra performance"));
        assert_eq!(p.get(&UPSCALER), None);
    }

    #[test]
    fn save_writes_the_real_file() {
        let dir = tempfile::tempdir().unwrap();
        let rt = Runtime::new(dir.path());
        let mut p = Picture::default();
        p.set(&FRAME_GENERATION, Some("3x"));
        p.set(&GENERATOR, Some("mvfg"));
        save(&rt, &p).unwrap();
        assert_eq!(load(&rt), p);
        assert!(settings_ini(&rt).ends_with("data/7952987A/settings.ini") || settings_ini(&rt).ends_with("data\\7952987A\\settings.ini"));
    }
}
