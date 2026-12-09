use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Console {
    #[default]
    SeriesS,
    SeriesX,
}

impl Console {
    pub fn arg(self) -> &'static str {
        match self {
            Console::SeriesS => "series-s",
            Console::SeriesX => "series-x",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Console::SeriesS => "Series S",
            Console::SeriesX => "Series X",
        }
    }
    /// Recomendacao da documentacao: Series X so com 16 GB+ de VRAM.
    pub fn recommended(vram_gb: u32) -> Self {
        if vram_gb >= 16 { Console::SeriesX } else { Console::SeriesS }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Input {
    #[default]
    KeyboardMouse,
    Xbox,
    PlayStation,
}

impl Input {
    pub fn label(self) -> &'static str {
        match self {
            Input::KeyboardMouse => "Teclado + Mouse",
            Input::Xbox => "Controle Xbox",
            Input::PlayStation => "DualSense / DS4",
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            Input::KeyboardMouse => "kbm",
            Input::Xbox => "xbox",
            Input::PlayStation => "ps",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    #[default]
    Nvidia,
    Amd,
}

impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Channel::Nvidia => "NVIDIA (Estável)",
            Channel::Amd => "AMD Radeon",
        }
    }
}

/// Qual "larp" o launcher instala e abre. Cada um fica na sua pasta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Flavor {
    /// github.com/larpcity/larp (canais NVIDIA e AMD de teste).
    #[default]
    LarpCity,
    /// github.com/iceboerg00/larp-amd: fork da comunidade focado em Radeon.
    LarpAmd,
}

impl Flavor {
    pub fn label(self) -> &'static str {
        match self {
            Flavor::LarpCity => "LarpCity",
            Flavor::LarpAmd => "larp-amd",
        }
    }
    /// Nome da pasta padrao de instalacao, ao lado do launcher.
    pub fn folder(self) -> &'static str {
        match self {
            Flavor::LarpCity => "Larp",
            Flavor::LarpAmd => "Larp-AMD",
        }
    }
    pub fn page(self) -> &'static str {
        match self {
            Flavor::LarpCity => crate::RELEASES_PAGE,
            Flavor::LarpAmd => "https://github.com/iceboerg00/larp-amd/releases",
        }
    }
}

/// Opcoes do larp-amd (as do options.ini que o bin\launch.ps1 dele traduz em variaveis).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmdOptions {
    /// 30, 40 ou 60 (o pacote do larp-amd usa 60; sem isso o jogo fica nos 30 dele).
    pub frame_rate: u32,
    /// Largura de onda dos shaders: None = a maior da placa; 32 ou 64.
    pub wave_lanes: Option<u32>,
    /// Correcao de travamento AMD: None = padrao (ligada nas RX 6000).
    pub heap_first_lane: Option<bool>,
    /// "3.1" ou "4.0"; None = a mais nova que a placa oferece.
    pub fsr_fg_version: Option<String>,
    /// Dados de travamento da placa (DRED): mais lento, so para mandar log.
    pub gpu_debug: bool,
    /// Mouse e teclado do Darner (camera 1:1).
    pub darner_mouse: bool,
}

impl Default for AmdOptions {
    fn default() -> Self {
        Self { frame_rate: 60, wave_lanes: None, heap_first_lane: None, fsr_fg_version: None, gpu_debug: false, darner_mouse: false }
    }
}

/// Camera do carro depois de mexer o mouse (`LARP_VEHICLE_AUTO_CENTER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VehicleCenter {
    On,
    Auto,
    Off,
}

/// Icones dos botoes no jogo (`LARP_PROMPTS`). `Auto` segue o controle escolhido.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Prompts {
    Auto,
    Keys,
    Xbox,
    PlayStation,
}

/// Opcoes do LarpCity que viram variaveis LARP_* (docs/environment-variables.md).
/// `None` = o padrao do LarpCity / do controle escolhido.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    pub prompts: Prompts,
    pub first_person: bool,
    pub vehicle_center: Option<VehicleCenter>,
    /// Camera do mouse 1:1 (`direct`) ou como analogico (`stick`).
    pub mouse_direct: bool,
    /// Multiplica a sensibilidade padrao (0.0015 rad por contagem).
    pub mouse_sens: f32,
    /// Cor fixa da luz do DualSense (`#RRGGBB`, `off`...); `None` = o jogo controla.
    pub ds_lightbar: Option<String>,
    /// Gatilhos firmes (`wall`) em vez da vibracao dinamica.
    pub ds_trigger_wall: bool,
    /// Vibracao fina do DualSense por USB; `None` = automatico.
    pub ds_haptics: Option<bool>,
    pub ds_gain_db: Option<f32>,
    pub hdr: bool,
    pub hdr_paper_white: u32,
    pub hdr_max_nits: Option<u32>,
    pub stretch: bool,
    /// 0 = nao pula, 1 = videos de abertura, 2 = todos (o menu fica escuro).
    pub skip_videos: u8,
    pub load_mods: bool,
    /// Menus de mod que usam o controle (Z-ROX): `LARP_TRAINER=1`.
    pub trainer: bool,
    /// Registra qual comando da placa falhou num crash 0x887A0005.
    pub dred: bool,
}

pub const MOUSE_SENS_BASE: f32 = 0.0015;

impl Default for Extras {
    fn default() -> Self {
        Self {
            prompts: Prompts::Auto,
            first_person: false,
            vehicle_center: None,
            mouse_direct: true,
            mouse_sens: 1.0,
            ds_lightbar: None,
            ds_trigger_wall: false,
            ds_haptics: None,
            ds_gain_db: None,
            hdr: false,
            hdr_paper_white: 150,
            hdr_max_nits: None,
            stretch: false,
            skip_videos: 0,
            load_mods: true,
            trainer: false,
            dred: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Pasta do LarpCity.
    pub larp_root: Option<PathBuf>,
    /// Pasta do larp-amd.
    pub amd_root: Option<PathBuf>,
    pub flavor: Flavor,
    pub amd: AmdOptions,
    pub game_dir: Option<PathBuf>,
    pub console: Option<Console>,
    pub input: Input,
    pub channel: Option<Channel>,
    pub borderless: bool,
    pub skip_intro: bool,
    /// MB para `--stream-budget`; `None` = automatico do larp.
    pub stream_budget: Option<u32>,
    pub auto_update: bool,
    /// Imagem de fundo escolhida pelo usuario (copiada para a pasta de configuracao).
    pub background: Option<PathBuf>,
    pub close_on_play: bool,
    /// Copia os saves antes de cada jogo (so quando mudaram).
    pub auto_backup: bool,
    /// Usuario disse "agora nao" para os atalhos.
    pub shortcut_dismissed: bool,
    /// Liga o MFG Unlocker do LarpCity (`LARP_MFG_UNLOCKER=1`).
    pub mfg_unlocker: bool,
    /// Canal NVIDIA: tambem oferece as versoes de teste (release candidates).
    pub test_builds: bool,
    /// Ultimo perfil pronto aplicado (vale enquanto o settings.ini continuar igual a ele).
    pub perf_profile: Option<crate::profiles::PerfProfile>,
    /// `LARP_PIPELINE_WAIT_MS=8`: espera ate 8 ms por quadro um shader novo em vez de pular o desenho.
    pub pipeline_wait: bool,
    pub extras: Extras,
    /// Pasta com imagens que trocam de fundo; `None` = fundo unico.
    pub bg_folder: Option<PathBuf>,
    /// Minutos entre um fundo e outro.
    pub bg_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            larp_root: None,
            amd_root: None,
            flavor: Flavor::LarpCity,
            amd: AmdOptions::default(),
            game_dir: None,
            console: None,
            input: Input::KeyboardMouse,
            channel: None,
            borderless: true,
            skip_intro: true,
            stream_budget: None,
            auto_update: true,
            background: None,
            close_on_play: false,
            auto_backup: true,
            shortcut_dismissed: false,
            mfg_unlocker: false,
            test_builds: false,
            perf_profile: None,
            pipeline_wait: true,
            extras: Extras::default(),
            bg_folder: None,
            bg_minutes: 10,
        }
    }
}

impl Settings {
    /// Pasta salva da versao escolhida.
    pub fn root(&self, f: Flavor) -> Option<&PathBuf> {
        match f {
            Flavor::LarpCity => self.larp_root.as_ref(),
            Flavor::LarpAmd => self.amd_root.as_ref(),
        }
    }

    pub fn set_root(&mut self, f: Flavor, p: Option<PathBuf>) {
        match f {
            Flavor::LarpCity => self.larp_root = p,
            Flavor::LarpAmd => self.amd_root = p,
        }
    }

    pub fn path(dir: &Path) -> PathBuf {
        dir.join("config.json")
    }

    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        std::fs::rename(tmp, Self::path(dir))
    }
}

/// Le `game-dir.txt` (formato do configure.cmd: caminho na 1a linha, UTF-8).
pub fn read_game_dir_txt(path: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.trim_start_matches('\u{feff}').lines().next()?.trim().trim_matches('"');
    let line = line.trim_end_matches(['\\', '/']);
    if line.is_empty() { None } else { Some(PathBuf::from(line)) }
}

/// Grava `game-dir.txt` igual ao configure.cmd (UTF-8 sem BOM, CRLF), para os
/// .cmd originais do pacote continuarem funcionando.
pub fn write_game_dir_txt(path: &Path, game_dir: &Path) -> std::io::Result<()> {
    std::fs::write(path, format!("{}\r\n", game_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
        let mut s = Settings::default();
        s.console = Some(Console::SeriesX);
        s.input = Input::PlayStation;
        s.stream_budget = Some(2500);
        s.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), s);
    }

    #[test]
    fn partial_json_keeps_defaults() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(Settings::path(dir.path()), r#"{"input":"xbox"}"#).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.input, Input::Xbox);
        assert!(s.borderless && s.skip_intro && s.auto_update);
    }

    #[test]
    fn game_dir_txt() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("game-dir.txt");
        std::fs::write(&p, "\u{feff}\"D:\\Jogos\\GTA VI\\\"\r\n").unwrap();
        assert_eq!(read_game_dir_txt(&p).unwrap(), PathBuf::from("D:\\Jogos\\GTA VI"));
        write_game_dir_txt(&p, Path::new("E:\\Ação")).unwrap();
        assert_eq!(read_game_dir_txt(&p).unwrap(), PathBuf::from("E:\\Ação"));
    }

    #[test]
    fn old_config_loads_with_defaults() {
        let s: Settings = serde_json::from_str(r#"{"larp_root":"C:/Larp","console":"series-s"}"#).unwrap();
        assert_eq!(s.flavor, Flavor::LarpCity);
        assert_eq!(s.amd.frame_rate, 60);
        assert_eq!(s.root(Flavor::LarpCity).map(|p| p.to_string_lossy().into_owned()), Some("C:/Larp".into()));
        assert!(s.root(Flavor::LarpAmd).is_none());
    }

    #[test]
    fn recommended_console() {
        assert_eq!(Console::recommended(8), Console::SeriesS);
        assert_eq!(Console::recommended(12), Console::SeriesS);
        assert_eq!(Console::recommended(16), Console::SeriesX);
    }
}
