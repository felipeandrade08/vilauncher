//! Janela principal do VILAUNCHER.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2};
use vilauncher_core::backup::{self, Backup};
use vilauncher_core::diagnose::{self, Diagnosis};
use vilauncher_core::gpu::{Gpu, Vendor};
use vilauncher_core::graphics::{self, Picture, Support};
use vilauncher_core::shadercache;
use vilauncher_core::profiles::{self, PerfProfile};
use vilauncher_core::hw::{Hardware, Tier};
use vilauncher_core::launch;
use vilauncher_core::perf::{History, Session};
use vilauncher_core::update;
use vilauncher_core::scan::{self, ScanState};
use vilauncher_core::settings::{self, Channel, Console, Flavor, Input, Settings};
use vilauncher_core::validate::{self, Check, Fix, Level};
use vilauncher_core::{GAME_EXE, RELEASES_PAGE, Runtime, config_dir, human_bytes, tail_lines, winutil};

use crate::tasks::{self, Game, Shared, Upd, Updater, shared};
use crate::theme::*;
use crate::widgets::*;

/// Quanto tempo o aviso (toast) fica na tela, e a duracao da entrada e da saida.
const TOAST_SECS: f32 = 5.0;
const TOAST_FADE_IN: f32 = 0.2;
const TOAST_FADE_OUT: f32 = 0.45;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Play,
    Check,
    Update,
    Settings,
}

enum Modal {
    Info { title: String, body: String, color: Color32 },
    Diagnosis { d: Diagnosis, code: Option<i32>, log: Vec<String>, log_path: Option<PathBuf> },
    ConfirmPlay(Vec<Check>),
    ConfirmClearCache,
    ConfirmRestore(Backup),
    ConfirmRemoveSm86,
    /// O driver da placa mudou desde a ultima compilacao dos shaders.
    DriverChanged { previous: String, current: String },
    NothingFound,
}

pub struct App {
    cfg_dir: PathBuf,
    s: Settings,
    rt: Option<Runtime>,
    gpus: Vec<Gpu>,
    hw: Hardware,
    /// Opcoes de imagem do settings.ini do jogo e o que a placa suporta.
    gfx: Picture,
    gfx_sup: Support,
    tab: Tab,
    bg: Option<egui::TextureHandle>,
    checks: Shared<Option<Vec<Check>>>,
    checks_busy: Shared<bool>,
    scan: Option<Arc<ScanState>>,
    scan_auto: bool,
    scan_handled: bool,
    upd: Updater,
    upd_handled: bool,
    install_target: PathBuf,
    game: Option<Game>,
    /// Medicao de desempenho da sessao em andamento.
    perf: Option<tasks::PerfWatch>,
    /// larp.exe aberto so para compilar os shaders.
    preload: Option<tasks::Preload>,
    /// Perfil pronto que o settings.ini ainda segue (None = personalizado).
    profile_now: Option<PerfProfile>,
    history: History,
    modal: Option<Modal>,
    toast: Option<(String, Color32, Instant)>,
    job: Shared<Option<Result<String, String>>>,
    job_label: Option<&'static str>,
    backups: Vec<Backup>,
    show_all_backups: bool,
    shortcuts_ok: bool,
}

/// Onde procurar a pasta da versao: a salva e as padroes ao lado do launcher.
fn runtime_candidates(s: &Settings, f: Flavor, here: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = s.root(f).cloned().into_iter().collect();
    match f {
        Flavor::LarpCity => {
            v.extend([here.to_path_buf(), here.join("Larp")]);
            v.extend(here.parent().map(Path::to_path_buf));
        }
        Flavor::LarpAmd => v.push(here.join(f.folder())),
    }
    v
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup(&cc.egui_ctx);
        let cfg_dir = config_dir();
        let mut s = Settings::load(&cfg_dir);
        let hw = Hardware::detect();
        let gpus = hw.gpus.clone();

        // Onde esta o runtime: o salvo, a pasta do launcher, ou Larp\ ao lado dele.
        let here = exe_dir();
        let rt = runtime_candidates(&s, s.flavor, &here).into_iter().find(|p| Runtime::looks_valid(p)).map(Runtime::new);

        if s.game_dir.as_ref().is_none_or(|g| !g.join(GAME_EXE).is_file()) {
            s.game_dir = rt.as_ref().and_then(|r| settings::read_game_dir_txt(&r.game_dir_txt())).filter(|g| g.join(GAME_EXE).is_file());
        }
        if s.channel.is_none() {
            s.channel = Some(if gpus.first().is_some_and(|g| g.vendor == Vendor::Amd) { Channel::Amd } else { Channel::Nvidia });
        }

        let mut app = Self {
            install_target: rt.as_ref().map(|r| r.root.clone()).unwrap_or_else(|| here.join(s.flavor.folder())),
            cfg_dir,
            s,
            rt,
            gpus,
            hw,
            gfx: Picture::default(),
            gfx_sup: Support::default(),
            tab: Tab::Play,
            bg: None,
            checks: shared(None),
            checks_busy: shared(false),
            scan: None,
            scan_auto: false,
            scan_handled: true,
            upd: Updater::default(),
            upd_handled: true,
            game: None,
            preload: None,
            profile_now: None,
            perf: None,
            history: History::default(),
            modal: None,
            toast: None,
            job: shared(None),
            job_label: None,
            backups: Vec::new(),
            show_all_backups: false,
            shortcuts_ok: winutil::shortcuts_exist(),
        };
        app.refresh_backups();
        app.refresh_gfx();
        app.history = History::load(&app.cfg_dir);
        if let Some(p) = app.s.background.clone() {
            app.bg = load_background(&cc.egui_ctx, &p);
        }
        app.save();
        if app.rt.is_none() || app.s.game_dir.is_none() {
            app.start_scan(&cc.egui_ctx, true);
        }
        app.recheck(&cc.egui_ctx);
        if app.s.auto_update || app.rt.is_none() {
            app.upd.check(&cc.egui_ctx, app.channel(), app.s.test_builds, app.s.flavor, app.rt.clone());
            app.upd_handled = false;
        }
        app
    }

    // ------------------------------------------------------------ estado

    fn save(&mut self) {
        let root = self.rt.as_ref().map(|r| r.root.clone());
        self.s.set_root(self.s.flavor, root);
        if let Err(e) = self.s.save(&self.cfg_dir) {
            self.toast(format!("Não foi possível salvar as configurações: {e}"), ERR);
        }
        self.refresh_profile();
    }

    fn toast(&mut self, msg: impl Into<String>, color: Color32) {
        self.toast = Some((msg.into(), color, Instant::now()));
    }

    fn info(&mut self, title: &str, body: impl Into<String>, color: Color32) {
        self.modal = Some(Modal::Info { title: title.into(), body: body.into(), color });
    }

    fn vram_gb(&self) -> u32 {
        self.gpus.first().map(|g| g.vram_gb()).unwrap_or(0)
    }
    fn nvidia(&self) -> bool {
        self.gpus.first().is_some_and(|g| g.vendor == Vendor::Nvidia)
    }
    fn console(&self) -> Console {
        self.s.console.unwrap_or(Console::recommended(self.vram_gb()))
    }
    fn channel(&self) -> Channel {
        self.s.channel.unwrap_or_default()
    }
    fn heap_mb(&self) -> u32 {
        validate::recommended_heap_mb(self.vram_gb())
    }

    /// Rele o settings.ini do jogo (pode ter mudado pelo F10) e o suporte da placa.
    fn refresh_gfx(&mut self) {
        self.gfx_sup = Support::for_flavor(self.gpus.first(), self.rt.as_ref(), self.s.mfg_unlocker, self.s.flavor);
        self.gfx = self.rt.as_ref().map(graphics::load).unwrap_or_default();
        self.refresh_profile();
    }

    /// O perfil escolhido ainda vale? (Mexeu em alguma opcao depois: personalizado.)
    fn refresh_profile(&mut self) {
        self.profile_now = match (&self.rt, self.s.perf_profile) {
            (Some(rt), Some(p)) => {
                let spec = p.spec(&self.gfx_sup);
                let text = std::fs::read_to_string(graphics::settings_ini(rt)).unwrap_or_default();
                (profiles::matches(&text, &spec) && self.console() == spec.console && self.s.stream_budget == spec.stream_budget).then_some(p)
            }
            _ => None,
        };
    }

    fn apply_profile(&mut self, ctx: &egui::Context, p: PerfProfile) {
        let Some(rt) = self.rt.clone() else { return };
        let spec = p.spec(&self.gfx_sup);
        let path = graphics::settings_ini(&rt);
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let new = profiles::apply_text(&old, &spec);
        let r = (|| -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("ini.vilauncher-tmp");
            std::fs::write(&tmp, new)?;
            std::fs::rename(&tmp, &path)
        })();
        if let Err(e) = r {
            self.info("Não foi possível aplicar o perfil", format!("Não deu para gravar o settings.ini: {e}"), ERR);
            return;
        }
        self.s.console = Some(spec.console);
        self.s.stream_budget = spec.stream_budget;
        self.s.perf_profile = Some(p);
        self.save();
        self.refresh_gfx();
        self.recheck(ctx);
        self.toast(format!("Perfil {} aplicado. Dá para ajustar tudo aqui ou no F10.", p.label()), OK);
    }

    fn preload_ready(&self) -> Result<(), &'static str> {
        let Some(rt) = &self.rt else { return Err("Instale o LarpCity primeiro.") };
        if self.s.game_dir.is_none() {
            return Err("Escolha a pasta do jogo primeiro.");
        }
        if !rt.cache().join("pipelines").join("created-pipelines.bin").is_file() {
            return Err("Jogue uma vez primeiro: o pré-carregamento compila a lista de shaders que as partidas anteriores deixaram.");
        }
        Ok(())
    }

    fn start_preload(&mut self, ctx: &egui::Context) {
        if self.game.is_some() || self.preload.is_some() {
            return;
        }
        if let Err(why) = self.preload_ready() {
            self.info("Ainda não dá para pré-carregar", why, WARN);
            return;
        }
        let (Some(rt), Some(game)) = (self.rt.clone(), self.s.game_dir.clone()) else { return };
        for d in [rt.cache(), rt.data(), rt.logs()] {
            let _ = std::fs::create_dir_all(d);
        }
        let plan = launch::preload(launch::plan(&rt, &game, &self.s, self.console()));
        let log = rt.logs().join("vilauncher-preload.log");
        match launch::spawn(&plan, &log) {
            Ok(child) => {
                self.preload = Some(tasks::Preload::start(ctx, child, log));
                self.toast("Pré-carregando os shaders: o jogo abre e fecha sozinho.", OK);
            }
            Err(e) => self.info("Não foi possível pré-carregar", e.to_string(), ERR),
        }
    }

    fn save_gfx(&mut self, ctx: &egui::Context) {
        let Some(rt) = &self.rt else { return };
        if let Err(e) = graphics::save(rt, &self.gfx) {
            self.info("Não foi possível salvar os gráficos", e, ERR);
        }
        self.refresh_profile();
        self.recheck(ctx);
    }

    /// Troca entre LarpCity e larp-amd: cada um com a sua pasta, cache e saves.
    fn switch_flavor(&mut self, ctx: &egui::Context, f: Flavor) {
        if f == self.s.flavor || self.game.is_some() || self.upd.busy() {
            return;
        }
        self.save(); // guarda a pasta da versao atual
        self.s.flavor = f;
        let here = exe_dir();
        self.rt = runtime_candidates(&self.s, f, &here).into_iter().find(|p| Runtime::looks_valid(p)).map(Runtime::new);
        self.install_target = self.rt.as_ref().map(|r| r.root.clone()).unwrap_or_else(|| here.join(f.folder()));
        if let Some(rt) = &self.rt
            && let Some(g) = &self.s.game_dir
        {
            let _ = settings::write_game_dir_txt(&rt.game_dir_txt(), g);
        }
        self.save();
        self.refresh_backups();
        self.refresh_gfx();
        self.recheck(ctx);
        self.upd.check(ctx, self.channel(), self.s.test_builds, f, self.rt.clone());
        self.upd_handled = false;
    }

    /// Onde o larp escreve o log de cada sessao: o LarpCity grava logs\play.log;
    /// no larp-amd o log e a saida do proprio larp.exe (que o launcher guarda).
    /// Onde a sessao do jogo escreve. O larp.exe so escreve na saida de console;
    /// o `logs\play.log` e o atalho do LarpCity que cria. Aberto pelo launcher,
    /// tudo vai para o `vilauncher-ultimo.log`.
    fn session_log(&self, _rt: &Runtime, launcher_log: &Path) -> PathBuf {
        launcher_log.to_path_buf()
    }

    fn refresh_backups(&mut self) {
        self.backups = self.rt.as_ref().map(backup::list).unwrap_or_default();
    }

    fn recheck(&mut self, ctx: &egui::Context) {
        tasks::start_checks(ctx, self.checks.clone(), self.checks_busy.clone(), self.rt.clone(), self.s.game_dir.clone(), self.s.clone(), self.gpus.clone());
    }

    fn current_checks(&self) -> Vec<Check> {
        self.checks.lock().unwrap().clone().unwrap_or_default()
    }

    fn set_game(&mut self, ctx: &egui::Context, dir: PathBuf) {
        if let Some(rt) = &self.rt {
            let _ = settings::write_game_dir_txt(&rt.game_dir_txt(), &dir);
        }
        self.s.game_dir = Some(dir);
        self.save();
        self.recheck(ctx);
    }

    fn set_runtime(&mut self, ctx: &egui::Context, root: PathBuf) {
        let rt = Runtime::new(root);
        if let Some(g) = &self.s.game_dir {
            let _ = settings::write_game_dir_txt(&rt.game_dir_txt(), g);
        } else if let Some(g) = settings::read_game_dir_txt(&rt.game_dir_txt()).filter(|g| g.join(GAME_EXE).is_file()) {
            self.s.game_dir = Some(g);
        }
        self.install_target = rt.root.clone();
        self.rt = Some(rt);
        self.save();
        self.refresh_backups();
        self.refresh_gfx();
        self.recheck(ctx);
    }

    fn start_scan(&mut self, ctx: &egui::Context, auto: bool) {
        if self.scan.as_ref().is_some_and(|s| !s.done.load(Ordering::Acquire)) {
            return;
        }
        let st = Arc::new(ScanState::default());
        let st2 = st.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            scan::scan_pc(&st2);
            ctx2.request_repaint();
        });
        self.scan = Some(st);
        self.scan_auto = auto;
        self.scan_handled = false;
        self.tab = Tab::Play;
    }

    fn pick_folder(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }

    fn apply_fix(&mut self, ctx: &egui::Context, fix: Fix) {
        match fix {
            Fix::InstallRuntime => {
                self.tab = Tab::Update;
                if !self.upd.busy() {
                    self.upd.check(ctx, self.channel(), self.s.test_builds, self.s.flavor, self.rt.clone());
                    self.upd_handled = false;
                }
            }
            Fix::ChooseRuntime => {
                if let Some(p) = Self::pick_folder("Escolha a pasta Larp (a que tem a pasta bin)") {
                    if Runtime::looks_valid(&p) {
                        self.set_runtime(ctx, p);
                        self.toast("Pasta do LarpCity definida.", OK);
                    } else {
                        self.info("Pasta errada", "Essa pasta não tem bin\\larp.exe. Escolha a pasta Larp do pacote FULL, ou baixe o LarpCity na aba Atualizações.", ERR);
                    }
                }
            }
            Fix::ChooseGame => {
                if let Some(p) = Self::pick_folder("Escolha a pasta do jogo (com game_scarlett_master.exe)") {
                    if p.join(GAME_EXE).is_file() {
                        self.set_game(ctx, p);
                        self.toast("Pasta do jogo definida.", OK);
                    } else {
                        self.info("Pasta errada", format!("{GAME_EXE} não está nessa pasta. Escolha a pasta onde ele fica, ou use 'Procurar no PC'."), ERR);
                    }
                }
            }
            Fix::ScanPc => self.start_scan(ctx, true),
            Fix::NvidiaHeap(mb) => {
                if let Some(rt) = self.rt.clone() {
                    *self.job.lock().unwrap() = None;
                    self.job_label = Some("Aplicando correção da NVIDIA…");
                    tasks::fix_nvidia(ctx, rt, mb, self.job.clone());
                    self.toast("Confirme o pedido de administrador do Windows.", GOLD);
                }
            }
            Fix::GpuHighPerformance => {
                if let Some(rt) = &self.rt {
                    match winutil::set_gpu_high_performance(&rt.larp_exe()) {
                        Ok(()) => self.toast("O larp.exe agora usa a GPU dedicada.", OK),
                        Err(e) => self.info("Não foi possível mudar a GPU", e, ERR),
                    }
                    self.recheck(ctx);
                }
            }
            Fix::UseSeriesS => {
                self.s.console = Some(Console::SeriesS);
                self.save();
                self.recheck(ctx);
                self.toast("Perfil Series S selecionado.", OK);
            }
            Fix::ClearCache => self.modal = Some(Modal::ConfirmClearCache),
            Fix::OpenReleases => winutil::open_url(RELEASES_PAGE),
            Fix::OpenGraphics => self.tab = Tab::Settings,
        }
    }

    // ------------------------------------------------------------ jogar

    fn try_play(&mut self, ctx: &egui::Context) {
        if self.preload.is_some() {
            self.toast("Espere o pré-carregamento dos shaders terminar (ou cancele).", WARN);
            return;
        }
        if self.rt.is_none() {
            self.info("Falta o LarpCity", "Baixe o LarpCity na aba Atualizações ou indique a pasta Larp em Ajustes.", ERR);
            return;
        }
        if self.s.game_dir.is_none() {
            self.info("Falta a pasta do jogo", "Clique em 'Procurar no PC' para o launcher achar o jogo sozinho.", ERR);
            return;
        }
        if let Some(rt) = &self.rt {
            let gpu = self.hw.main_gpu();
            let dirs = shadercache::list(&rt.cache());
            if let shadercache::State::DriverChanged { previous, current } = shadercache::state(&dirs, gpu.and_then(|g| g.driver_raw.as_deref())) {
                let nvidia = gpu.is_some_and(|g| g.vendor == Vendor::Nvidia);
                self.modal = Some(Modal::DriverChanged {
                    previous: shadercache::driver_label(previous, nvidia),
                    current: shadercache::driver_label(current, nvidia),
                });
                return;
            }
        }
        self.play_after_driver_check(ctx);
    }

    fn play_after_driver_check(&mut self, ctx: &egui::Context) {
        let errors: Vec<Check> = self.current_checks().into_iter().filter(|c| c.level == Level::Error).collect();
        if errors.is_empty() {
            self.launch(ctx);
        } else {
            self.modal = Some(Modal::ConfirmPlay(errors));
        }
    }

    fn launch(&mut self, ctx: &egui::Context) {
        let (Some(rt), Some(game)) = (self.rt.clone(), self.s.game_dir.clone()) else { return };
        for d in [rt.cache(), rt.data(), rt.logs(), rt.root.join("mods")] {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = settings::write_game_dir_txt(&rt.game_dir_txt(), &game);
        if self.s.auto_backup {
            match backup::create(&rt, backup::Reason::Play, true, &winutil::local_stamp()) {
                Ok(_) => self.refresh_backups(),
                Err(e) => self.toast(format!("Backup dos saves falhou: {e}"), WARN),
            }
        }
        let plan = launch::plan(&rt, &game, &self.s, self.console());
        let log = rt.logs().join("vilauncher-ultimo.log");
        match launch::spawn(&plan, &log) {
            Ok(child) => {
                let slog = self.session_log(&rt, &log);
                self.game = Some(Game::start(ctx, child, log));
                let gpu = self.gpus.first().map(|g| g.short_name()).unwrap_or_default();
                self.perf = Some(tasks::PerfWatch::start(ctx, slog, gpu, self.gfx.summary(&self.gfx_sup), self.gfx.to_strings()));
                self.toast("Jogo iniciado!", OK);
                if self.s.close_on_play {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => {
                let hint = match e.raw_os_error() {
                    Some(225) | Some(5) => "\n\nO Windows ou o antivírus bloqueou o larp.exe. Libere o arquivo no antivírus (ele vem das releases oficiais) e tente de novo.",
                    Some(2) | Some(3) => "\n\nO larp.exe sumiu da pasta bin. Reinstale pela aba Atualizações.",
                    _ => "",
                };
                self.info("Não foi possível abrir o jogo", format!("{e}{hint}"), ERR);
            }
        }
    }

    // ------------------------------------------------------------ eventos de fundo

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(pl) = &self.preload {
            ctx.request_repaint_after(Duration::from_millis(500));
            if let Some(code) = pl.finished() {
                let pr = pl.progress();
                let mins = pl.elapsed().as_secs_f32() / 60.0;
                let log = pl.log.clone();
                self.preload = None;
                match code {
                    Some(0) => self.info(
                        "Shaders pré-carregados",
                        format!("Pronto em {}. Na próxima vez o jogo abre sem a espera da compilação.", minutes_label(mins)),
                        OK,
                    ),
                    None if !pr.done => self.toast("Pré-carregamento cancelado. O que já foi compilado fica salvo.", MUTED),
                    c => {
                        let tail = tail_lines(&log, 12).unwrap_or_default().join("\n");
                        self.info(
                            "O pré-carregamento parou no meio",
                            format!("O larp.exe saiu com código {}. O que já foi compilado fica salvo; dá para tentar de novo ou só abrir o jogo.\n\n{tail}", c.map_or("?".into(), |c| c.to_string())),
                            WARN,
                        );
                    }
                }
                self.recheck(ctx);
            }
        }
        // busca no PC
        if let Some(st) = self.scan.clone() {
            if !st.done.load(Ordering::Acquire) {
                ctx.request_repaint_after(Duration::from_millis(150));
            } else if !self.scan_handled {
                self.scan_handled = true;
                let (games, runtimes) = (st.games(), st.runtimes());
                if self.scan_auto {
                    if self.s.game_dir.is_none() && games.len() == 1 {
                        self.set_game(ctx, games[0].clone());
                    }
                    if self.rt.is_none() && runtimes.len() == 1 {
                        self.set_runtime(ctx, runtimes[0].clone());
                    }
                }
                if games.is_empty() && runtimes.is_empty() {
                    self.modal = Some(Modal::NothingFound);
                } else {
                    let n = games.len();
                    let jogos = if n == 1 { "1 jogo".to_string() } else { format!("{n} jogos") };
                    self.toast(format!("Busca concluída: {jogos} e {} LarpCity encontrados.", runtimes.len()), OK);
                }
                if self.rt.is_some() && !self.upd.busy() && matches!(self.upd.get(), Upd::NotInstalled(..)) {
                    self.upd.check(ctx, self.channel(), self.s.test_builds, self.s.flavor, self.rt.clone());
                }
            }
        }

        // atualizacao
        match self.upd.get() {
            Upd::Downloading(_) | Upd::Installing(_) | Upd::Checking => ctx.request_repaint_after(Duration::from_millis(120)),
            Upd::Done(rel) if !self.upd_handled => {
                self.upd_handled = true;
                if self.rt.as_ref().is_none_or(|r| r.root != self.install_target) || self.rt.is_none() {
                    self.set_runtime(ctx, self.install_target.clone());
                } else {
                    self.recheck(ctx);
                }
                self.toast(format!("{} {} instalado!", self.s.flavor.label(), rel.tag_name), OK);
            }
            Upd::Error(_) => self.upd_handled = true,
            _ => {}
        }

        // correcoes / exportar logs
        let job = self.job.lock().unwrap().take();
        if let Some(r) = job {
            self.job_label = None;
            self.refresh_backups();
            self.refresh_gfx();
            self.shortcuts_ok = winutil::shortcuts_exist();
            match r {
                Ok(m) => self.toast(m, OK),
                Err(e) => self.modal = Some(Modal::Info { title: "Não deu certo".into(), body: e, color: ERR }),
            }
            self.recheck(ctx);
        }
        if self.job_label.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        // jogo
        let mut finished = None;
        if let Some(g) = &mut self.game {
            ctx.request_repaint_after(Duration::from_millis(500));
            if let Some(code) = g.finished() {
                finished = Some((code, g.started.elapsed(), g.launcher_log.clone(), g.started_wall));
            } else if !g.shaders_ready && g.last_poll.elapsed() > Duration::from_secs(1) {
                g.last_poll = Instant::now();
                if self.rt.is_some() {
                    let pl = g.launcher_log.clone();
                    if g.fresh(&pl) && tail_lines(&pl, 400).is_some_and(|l| l.iter().any(|x| x.contains(launch::SHADERS_READY))) {
                        g.shaders_ready = true;
                    }
                }
            }
        }
        if let Some((code, ran, launcher_log, _)) = finished {
            let fresh = |p: &Path| self.game.as_ref().is_some_and(|g| g.fresh(p));
            let rt = self.rt.clone();
            let play = rt.as_ref().map(|r| r.play_log()).filter(|p| fresh(p));
            let crashes = rt.as_ref().map(|r| r.crashes_log()).filter(|p| fresh(p));
            self.game = None;
            self.refresh_gfx();
            let session = self.perf.take().and_then(|p| p.finish());
            if let Some(sess) = &session {
                self.history.push(sess.clone());
                if let Err(e) = self.history.save(&self.cfg_dir) {
                    self.toast(format!("Não foi possível salvar o histórico de desempenho: {e}"), WARN);
                }
            }
            match code {
                Some(0) => match &session {
                    Some(sess) if sess.ram_full_min.is_some() => self.info(
                        "A memória do PC ficou cheia",
                        format!(
                            "Nesta sessão ({:.0} fps de média), a memória passou de 90% por {}. Quando isso acontece o Windows usa o disco no lugar da memória e o jogo engasga.\n\nAntes de jogar, feche navegador, Discord e o que mais não precisar. Com o jogo aberto, o painel Ao vivo mostra quais programas estão usando mais memória.",
                            sess.fps_avg,
                            minutes_label(sess.ram_full_min.unwrap_or(0.0))
                        ),
                        WARN,
                    ),
                    Some(sess) => self.toast(format!("Jogo fechado: {:.0} fps de média.", sess.fps_avg), OK),
                    None => self.toast("Jogo fechado.", MUTED),
                },
                None => self.toast("Jogo encerrado.", MUTED),
                Some(c) => {
                    let mut log = play.as_deref().and_then(|p| tail_lines(p, 60)).unwrap_or_default();
                    let launcher_tail = tail_lines(&launcher_log, 400).unwrap_or_default();
                    if let Some(ex) = vilauncher_core::crash_excerpt(&launcher_tail) {
                        log.extend(ex);
                    } else if log.is_empty() || ran < Duration::from_secs(8) {
                        let n = launcher_tail.len();
                        log.extend(launcher_tail.into_iter().skip(n.saturating_sub(40)));
                    }
                    let crash = crashes.as_deref().and_then(|p| tail_lines(p, 30)).unwrap_or_default();
                    let d = diagnose::diagnose(c, &log, &crash, self.heap_mb(), self.nvidia());
                    let mut shown = log.clone();
                    if !crash.is_empty() {
                        shown.push("── crashes.log ──".into());
                        shown.extend(crash);
                    }
                    let len = shown.len();
                    let shown = shown.split_off(len.saturating_sub(40));
                    self.modal = Some(Modal::Diagnosis { d, code: Some(c), log: shown, log_path: play.or(Some(launcher_log)) });
                }
            }
        }

        if let Some((_, _, t)) = &self.toast {
            let e = t.elapsed().as_secs_f32();
            if e > TOAST_SECS {
                self.toast = None;
            } else if !(TOAST_FADE_IN..=TOAST_SECS - TOAST_FADE_OUT).contains(&e) {
                ctx.request_repaint(); // animando
            } else {
                ctx.request_repaint_after(Duration::from_secs_f32(TOAST_SECS - TOAST_FADE_OUT - e));
            }
        }
    }

    // ------------------------------------------------------------ telas

    fn tab_play(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let checks = self.current_checks();
        let game_level = checks
            .iter()
            .filter(|c| ["Pasta do jogo", "Arquivos .rpf", "Banco de texturas"].contains(&c.title.as_str()))
            .map(|c| c.level)
            .max()
            .unwrap_or(Level::Info);

        if self.game.is_some() {
            self.live_card(ui);
        } else if let Some(last) = self.history.last().cloned() {
            session_card(ui, &last);
        }

        if cfg!(windows) && !self.shortcuts_ok && !self.s.shortcut_dismissed {
            card(ui, None, |ui| {
                ui.label(RichText::new("Criar atalho do VILAUNCHER na Área de Trabalho e no Menu Iniciar?").font(bold(14.5)));
                ui.horizontal(|ui| {
                    if accent_button(ui, "Criar atalhos").clicked() {
                        self.job_label = Some("Criando atalhos…");
                        tasks::make_shortcuts(&ctx, self.job.clone());
                    }
                    if button(ui, "Agora não").clicked() {
                        self.s.shortcut_dismissed = true;
                        self.save();
                    }
                });
            });
        }

        card(ui, Some("PASTA DO JOGO"), |ui| {
            ui.horizontal(|ui| {
                match &self.s.game_dir {
                    Some(g) => {
                        status_dot(ui, game_level);
                        ui.add(egui::Label::new(RichText::new(g.display().to_string()).size(14.0)).truncate());
                    }
                    None => {
                        status_dot(ui, Level::Error);
                        ui.label(RichText::new("Ainda não encontrada").color(MUTED));
                    }
                }
            });
            ui.horizontal(|ui| {
                let scanning = self.scan.as_ref().is_some_and(|s| !s.done.load(Ordering::Acquire));
                if ui.add_enabled_ui(!scanning, |ui| accent_button(ui, "Procurar no PC")).inner.clicked() {
                    self.start_scan(&ctx, false);
                }
                if button(ui, "Escolher pasta…").clicked() {
                    self.apply_fix(&ctx, Fix::ChooseGame);
                }
            });
            self.scan_panel(ui);
        });

        if self.rt.is_none() {
            let name = self.s.flavor.label();
            let title = name.to_uppercase();
            card(ui, Some(&title), |ui| {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Error);
                    ui.label(format!("O {name} (que roda o jogo no PC) não está instalado."));
                });
                ui.horizontal(|ui| {
                    if accent_button(ui, "Baixar LarpCity").clicked() {
                        self.apply_fix(&ctx, Fix::InstallRuntime);
                    }
                    if button(ui, "Já tenho: escolher pasta").clicked() {
                        self.apply_fix(&ctx, Fix::ChooseRuntime);
                    }
                });
            });
        }

        let gb = self.vram_gb();
        let rec = Console::recommended(gb);
        card(ui, Some("COMO JOGAR"), |ui| {
            egui::Grid::new("como").num_columns(2).spacing(vec2(14.0, 10.0)).show(ui, |ui| {
                ui.label(RichText::new("Perfil").color(MUTED));
                ui.horizontal(|ui| {
                    let mut c = self.console();
                    if segmented(ui, &mut c, &[(Console::SeriesS, "Series S", Some("Para placas de 8 a 12 GB de VRAM")), (Console::SeriesX, "Series X", Some("Para placas de 16 GB de VRAM ou mais"))]) {
                        self.s.console = Some(c);
                        self.save();
                        self.recheck(&ctx);
                    }
                    if self.gpus.first().is_some_and(|g| g.integrated) {
                        chip(ui, "Placa integrada: abaixo do mínimo", ERR).on_hover_text("Veja a aba Verificação.");
                    } else if gb > 0 {
                        chip(ui, &format!("{} recomendado", rec.label()), TEAL);
                    }
                });
                ui.end_row();
                ui.label(RichText::new("Controle").color(MUTED));
                let mut i = self.s.input;
                if segmented(ui, &mut i, &[(Input::KeyboardMouse, "Teclado + Mouse", None), (Input::Xbox, "Xbox", None), (Input::PlayStation, "PlayStation", Some("DualSense / DualShock 4 por USB ou Bluetooth. Feche o Steam e o DS4Windows."))]) {
                    self.s.input = i;
                    self.save();
                }
                ui.end_row();
                if self.rt.is_some() {
                    ui.label(RichText::new("Desempenho").color(MUTED));
                    ui.horizontal(|ui| {
                        let txt = self.profile_now.map_or("Personalizado".to_string(), |p| format!("Perfil {}", p.label()));
                        ui.label(RichText::new(txt).size(14.0));
                        if small_button(ui, "Perfis").clicked() {
                            self.tab = Tab::Settings;
                        }
                    });
                    ui.end_row();
                    ui.label(RichText::new("Gráficos").color(MUTED));
                    ui.horizontal(|ui| {
                        let problems = self.gfx.problems(&self.gfx_sup);
                        if !problems.is_empty() {
                            status_dot(ui, Level::Warn);
                        }
                        ui.label(RichText::new(self.gfx.summary(&self.gfx_sup)).size(14.0));
                        if small_button(ui, "Ajustar").clicked() {
                            self.tab = Tab::Settings;
                        }
                    });
                    ui.end_row();
                }
                ui.label("");
                ui.horizontal(|ui| {
                    if toggle(ui, &mut self.s.borderless, "Tela cheia").changed() {
                        self.save();
                    }
                    ui.add_space(14.0);
                    if toggle(ui, &mut self.s.skip_intro, "Pular abertura").changed() {
                        self.save();
                    }
                });
                ui.end_row();
            });
        });
        if self.rt.is_some() && self.game.is_none() {
            self.shaders_card(ui);
        }
    }

    /// Estado do cache de shaders, pre-carregar e a espera por shaders novos.
    fn shaders_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(rt) = self.rt.clone() else { return };
        let gpu = self.hw.main_gpu();
        let state = shadercache::state(&shadercache::list(&rt.cache()), gpu.and_then(|g| g.driver_raw.as_deref()));
        let nvidia = gpu.is_some_and(|g| g.vendor == Vendor::Nvidia);
        let mut start = false;
        let mut cancel = false;
        card(ui, Some("SHADERS"), |ui| {
            if let Some(pl) = &self.preload {
                let pr = pl.progress();
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(PINK));
                    let txt = match (pr.fraction(), pr.queued) {
                        (Some(f), Some(q)) => format!("Pré-carregando: {:.0}% de {} shaders", f * 100.0, q),
                        _ => "Pré-carregando: o jogo está abrindo para compilar…".into(),
                    };
                    ui.label(txt);
                });
                if let Some(f) = pr.fraction() {
                    ui.add(egui::ProgressBar::new(f).desired_height(8.0).fill(PINK));
                }
                ui.label(RichText::new(format!("{} decorridos. O larp.exe fecha sozinho quando terminar; dá para usar o PC enquanto isso.", minutes_label(pl.elapsed().as_secs_f32() / 60.0))).size(12.0).color(MUTED));
                if button(ui, "Cancelar").clicked() {
                    cancel = true;
                }
                return;
            }
            ui.horizontal(|ui| {
                let (level, txt) = match &state {
                    shadercache::State::Ready => (Level::Ok, "Compilados para o driver atual: o jogo abre rápido.".to_string()),
                    shadercache::State::DriverChanged { previous, current } => (
                        Level::Warn,
                        format!("O driver mudou ({} → {}): vão ser compilados de novo.", shadercache::driver_label(*previous, nvidia), shadercache::driver_label(*current, nvidia)),
                    ),
                    shadercache::State::Unknown => (Level::Info, "Ainda não compilados: a 1ª abertura compila (de 10 a 30 minutos).".to_string()),
                };
                status_dot(ui, level);
                ui.label(RichText::new(txt).size(13.5));
            });
            ui.add_space(4.0);
            let ready = self.preload_ready();
            ui.horizontal(|ui| {
                let b = ui.add_enabled_ui(ready.is_ok(), |ui| button(ui, "Pré-carregar shaders")).inner;
                let b = match &ready {
                    Ok(()) => b.on_hover_text("Abre o jogo só para compilar os shaders da sua lista e fecha sozinho. Bom depois de atualizar o jogo ou o driver."),
                    Err(why) => b.on_disabled_hover_text(*why),
                };
                if b.clicked() {
                    start = true;
                }
                ui.add_space(8.0);
                let t = toggle(ui, &mut self.s.pipeline_wait, "Menos travadas ao dirigir");
                if t.on_hover_text(format!("Quando aparece um shader novo, o jogo espera até {} ms por ele em vez de pular o desenho. Não muda o cache.", launch::PIPELINE_WAIT_MS)).changed() {
                    self.save();
                }
            });
        });
        if start {
            self.start_preload(&ctx);
        }
        if cancel && let Some(pl) = &self.preload {
            pl.cancel();
        }
    }

    /// Perfis prontos: um clique ajusta console, graficos e qualidade do jogo.
    fn profile_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.rt.is_none() {
            return;
        }
        let running = self.game.is_some() || self.preload.is_some();
        let rec = profiles::recommended(&self.hw, &self.history);
        let mut chosen = None;
        card(ui, Some("PERFIL DE DESEMPENHO"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                for row in profiles::ALL.chunks(2) {
                    ui.columns(2, |cols| {
                        for (col, &p) in cols.iter_mut().zip(row) {
                            let on = self.profile_now == Some(p);
                            let stroke = if on { Stroke::new(1.6, PINK) } else { Stroke::new(1.0, Color32::from_white_alpha(28)) };
                            let fill = if on { Color32::from_rgba_unmultiplied(255, 62, 138, 26) } else { Color32::from_white_alpha(6) };
                            let w = col.available_width() - 26.0;
                            let r = egui::Frame::new().fill(fill).stroke(stroke).corner_radius(CornerRadius::same(12)).inner_margin(12.0).show(col, |ui| {
                                ui.set_width(w);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(p.label()).font(bold(16.0)));
                                        if p == rec {
                                            ui.label(RichText::new("IDEAL").font(bold(11.0)).color(GOLD));
                                        }
                                    });
                                    ui.label(RichText::new(p.badge()).size(12.0).color(if on { PINK } else { MUTED }));
                                });
                            });
                            let r = col.interact(r.response.rect, col.scope_id().with(("perfil", p.label())), egui::Sense::click()).on_hover_text(p.about());
                            if r.hovered() && !running {
                                col.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if r.clicked() {
                                chosen = Some(p);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });
            let txt = match self.profile_now {
                Some(p) => format!("Em uso: {}. {}", p.label(), p.about()),
                None => "Personalizado: valem as suas escolhas abaixo e no F10. Clique num perfil para começar dele.".to_string(),
            };
            ui.label(RichText::new(txt).size(12.0).color(MUTED));
            ui.label(RichText::new(format!("IDEAL: {} (pela placa, pela memória e pelo FPS das suas últimas partidas).", rec.label())).size(12.0).color(MUTED));
            if running {
                ui.label(RichText::new("Feche o jogo para trocar de perfil.").size(12.0).color(WARN));
            }
        });
        if let Some(p) = chosen
            && !running
        {
            self.apply_profile(&ctx, p);
        }
    }


    /// Botao JOGAR, sempre visivel embaixo da coluna.
    fn play_area(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let running = self.game.is_some();
        let (label, sub) = match &self.game {
            Some(g) if g.shaders_ready => ("JOGO ABERTO".to_string(), "Shaders prontos. Bom jogo!".to_string()),
            Some(g) => ("JOGO ABERTO".to_string(), format!("Compilando shaders: o controle libera em 100%  ·  {}s", g.started.elapsed().as_secs())),
            None => ("JOGAR".to_string(), format!("{}  ·  {}", self.console().label(), self.s.input.label())),
        };
        if play_button(ui, &label, &sub, !running).clicked() {
            self.try_play(&ctx);
        }
        if running {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(PINK));
                ui.label(RichText::new("O jogo está aberto em outra janela.").color(MUTED));
                if button(ui, "Fechar o jogo").clicked() {
                    if let Some(g) = &self.game {
                        g.kill();
                    }
                }
            });
        }
    }

    fn scan_panel(&mut self, ui: &mut Ui) {
        let Some(st) = self.scan.clone() else { return };
        let ctx = ui.ctx().clone();
        let done = st.done.load(Ordering::Acquire);
        let (games, runtimes) = (st.games(), st.runtimes());
        if done && games.is_empty() && runtimes.is_empty() {
            return;
        }
        ui.add_space(4.0);
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(255, 255, 255, 8)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !done {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(PINK));
                    ui.label(RichText::new(format!("Procurando no seu PC…  {} pastas", st.folders_seen.load(Ordering::Relaxed))).font(bold(14.0)));
                    if small_button(ui, "Parar").clicked() {
                        st.cancel.store(true, Ordering::Relaxed);
                    }
                });
                let cur = st.current.lock().map(|c| c.clone()).unwrap_or_default();
                ui.add(egui::Label::new(RichText::new(cur).size(11.5).color(MUTED)).truncate());
            }
            for g in &games {
                let selected = self.s.game_dir.as_ref() == Some(g);
                ui.horizontal(|ui| {
                    kind_tag(ui, "JOGO", PINK);
                    ui.add(egui::Label::new(RichText::new(g.display().to_string()).size(13.0)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if selected {
                            ui.label(RichText::new("em uso").color(OK).size(12.5));
                        } else if small_button(ui, "Usar").clicked() {
                            self.set_game(&ctx, g.clone());
                        }
                    });
                });
            }
            for r in &runtimes {
                let selected = self.rt.as_ref().is_some_and(|x| &x.root == r);
                ui.horizontal(|ui| {
                    kind_tag(ui, "LARP", TEAL);
                    ui.add(egui::Label::new(RichText::new(r.display().to_string()).size(13.0)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if selected {
                            ui.label(RichText::new("em uso").color(OK).size(12.5));
                        } else if small_button(ui, "Usar").clicked() {
                            self.set_runtime(&ctx, r.clone());
                        }
                    });
                });
            }
        });
    }

    fn tab_check(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let busy = *self.checks_busy.lock().unwrap();
        let checks = self.current_checks();
        let problems = checks.iter().filter(|c| c.level >= Level::Warn).count();
        card(ui, None, |ui| {
            ui.horizontal(|ui| {
                if busy {
                    ui.add(egui::Spinner::new().color(PINK));
                    ui.label(RichText::new("Verificando…").font(bold(18.0)));
                } else if problems == 0 && !checks.is_empty() {
                    status_dot(ui, Level::Ok);
                    ui.label(RichText::new("Tudo certo para jogar").font(bold(18.0)).color(OK));
                } else {
                    let worst = if checks.iter().any(|c| c.level == Level::Error) { Level::Error } else { Level::Warn };
                    status_dot(ui, worst);
                    let txt = if problems == 1 { "1 ponto para resolver".to_string() } else { format!("{problems} pontos para resolver") };
                    ui.label(RichText::new(txt).font(bold(18.0)).color(status_color(worst)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled_ui(!busy, |ui| button(ui, "Verificar de novo")).inner.clicked() {
                        self.recheck(&ctx);
                    }
                });
            });
            if let Some(l) = self.job_label {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(GOLD));
                    ui.label(l);
                });
            }
        });
        let mut fix_clicked = None;
        for c in &checks {
            egui::Frame::new()
                .fill(card_fill())
                .stroke(Stroke::new(1.0, status_color(c.level).gamma_multiply(if c.level >= Level::Warn { 0.55 } else { 0.18 })))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        status_dot(ui, c.level);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&c.title).font(bold(15.0)));
                            ui.label(RichText::new(&c.detail).size(13.0).color(MUTED));
                            if let Some(f) = &c.fix {
                                if c.level >= Level::Warn && accent_button(ui, &f.label()).clicked() {
                                    fix_clicked = Some(f.clone());
                                }
                            }
                        });
                    });
                });
        }
        if let Some(f) = fix_clicked {
            self.apply_fix(&ctx, f);
        }
    }

    fn tab_update(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let state = self.upd.get();
        let source = *self.upd.source.lock().unwrap();
        let note = self.upd.note.lock().unwrap().clone();
        let flavor = self.s.flavor;
        let amd_gpu = self.gpus.first().is_some_and(|g| g.vendor == Vendor::Amd && !g.integrated);
        card(ui, Some("VERSÃO DO JOGO"), |ui| {
            let mut f = flavor;
            let can = self.game.is_none() && !self.upd.busy();
            ui.add_enabled_ui(can, |ui| {
                if segmented(ui, &mut f, &[
                    (Flavor::LarpCity, "LarpCity", Some("O projeto principal (github.com/larpcity/larp)")),
                    (Flavor::LarpAmd, "larp-amd", Some("Fork da comunidade feito para placas Radeon (github.com/iceboerg00/larp-amd)")),
                ]) {
                    self.switch_flavor(&ctx, f);
                }
            });
            let txt = match self.s.flavor {
                Flavor::LarpCity => "O projeto principal. Tem os canais NVIDIA e AMD (teste) logo abaixo.",
                Flavor::LarpAmd => "Fork da comunidade feito para placas Radeon RX 6000, 7000 e 9000 (funciona em NVIDIA também). Fica na sua própria pasta, com cache e saves separados. As opções dele ficam em Ajustes.",
            };
            ui.label(RichText::new(txt).size(12.5).color(MUTED));
            if amd_gpu && self.s.flavor == Flavor::LarpCity {
                ui.label(RichText::new("Sua placa é AMD: se o LarpCity travar, experimente o larp-amd.").size(12.5).color(GOLD));
            }
        });
        if self.s.flavor == Flavor::LarpCity {
            card(ui, Some("CANAL"), |ui| {
                let mut ch = self.channel();
                if segmented(ui, &mut ch, &[(Channel::Nvidia, Channel::Nvidia.label(), None), (Channel::Amd, Channel::Amd.label(), Some("Versão com correções para placas Radeon"))]) && !self.upd.busy() {
                    self.s.channel = Some(ch);
                    self.save();
                    self.upd.check(&ctx, ch, self.s.test_builds, self.s.flavor, self.rt.clone());
                    self.upd_handled = false;
                }
                if ch == Channel::Nvidia {
                    ui.add_space(6.0);
                    let mut t = self.s.test_builds;
                    if toggle(ui, &mut t, "Receber versões de teste").changed() && !self.upd.busy() {
                        self.s.test_builds = t;
                        self.save();
                        self.upd.check(&ctx, ch, t, self.s.flavor, self.rt.clone());
                        self.upd_handled = false;
                    }
                    let txt = if t {
                        "Ligado: o launcher instala as versões de teste (release candidate) assim que saem. Podem ter bugs; desligue para voltar a receber só as estáveis."
                    } else {
                        "As versões novas costumam sair primeiro como teste (release candidate). Ligue para recebê-las antes da versão estável."
                    };
                    ui.label(RichText::new(txt).size(12.5).color(MUTED));
                }
            });
        }
        let show_source = matches!(state, Upd::UpToDate(_) | Upd::Available(..) | Upd::NotInstalled(..));
        let name = self.s.flavor.label();
        let title = name.to_uppercase();
        card(ui, Some(&title), |ui| match state {
            Upd::Idle => {
                ui.label("Clique para procurar a versão mais recente.");
                if accent_button(ui, "Verificar atualizações").clicked() {
                    self.upd.check(&ctx, self.channel(), self.s.test_builds, self.s.flavor, self.rt.clone());
                }
            }
            Upd::Checking => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(PINK));
                    ui.label("Consultando as releases oficiais…");
                });
            }
            Upd::UpToDate(rel) => {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Ok);
                    ui.label(RichText::new(format!("Versão mais recente instalada: {}", rel.tag_name)).font(bold(16.0)).color(OK));
                });
                ui.horizontal(|ui| {
                    if button(ui, "Verificar de novo").clicked() {
                        self.upd.check(&ctx, self.channel(), self.s.test_builds, self.s.flavor, self.rt.clone());
                    }
                    if button(ui, "Ver notas da versão").clicked() {
                        winutil::open_url(&rel.html_url);
                    }
                });
            }
            Upd::Available(rel, asset) => {
                ui.label(RichText::new(format!("Nova versão disponível: {}", rel.tag_name)).font(bold(17.0)).color(GOLD));
                ui.horizontal(|ui| {
                    chip(ui, &human_bytes(asset.size), LAVENDER);
                    if rel.prerelease {
                        chip(ui, "Versão de teste", WARN);
                    }
                    if let Some(c) = rel.cache_label() {
                        let (txt, col) = match c {
                            "NONE" => ("Sem recompilar shaders", OK),
                            "PARTIAL" => ("Recompila parte dos shaders", WARN),
                            _ => ("Recompila todos os shaders", ERR),
                        };
                        chip(ui, txt, col);
                    }
                });
                ui.label(RichText::new("Saves, configurações e cache são mantidos. O larp.exe atual fica guardado como larp.exe.bak.").size(12.5).color(MUTED));
                ui.horizontal(|ui| {
                    let ok = self.game.is_none();
                    if ui.add_enabled_ui(ok, |ui| accent_button(ui, "Atualizar agora")).inner.on_disabled_hover_text("Feche o jogo antes.").clicked() {
                        let target = self.rt.as_ref().map(|r| r.root.clone()).unwrap_or(self.install_target.clone());
                        self.install_target = target.clone();
                        self.upd_handled = false;
                        self.upd.install(&ctx, rel.clone(), asset.clone(), target, self.rt.clone());
                    }
                    if button(ui, "Ver notas").clicked() {
                        winutil::open_url(&rel.html_url);
                    }
                });
            }
            Upd::NotInstalled(rel, asset) => {
                ui.label(RichText::new(format!("{name} {} — pacote completo", rel.tag_name)).font(bold(17.0)));
                ui.label(RichText::new("Instalar em:").color(MUTED));
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(self.install_target.display().to_string()).size(13.5)).truncate());
                });
                ui.horizontal(|ui| {
                    if accent_button(ui, &format!("Baixar e instalar ({})", human_bytes(asset.size))).clicked() {
                        self.upd_handled = false;
                        self.upd.install(&ctx, rel.clone(), asset.clone(), self.install_target.clone(), None);
                    }
                    if button(ui, "Mudar pasta…").clicked() {
                        if let Some(p) = Self::pick_folder("Onde instalar o LarpCity?") {
                            self.install_target = if Runtime::looks_valid(&p) || p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("larp")) { p } else { p.join(self.s.flavor.folder()) };
                        }
                    }
                });
                if button(ui, &format!("Já tenho o {name}: escolher pasta")).clicked() {
                    self.apply_fix(&ctx, Fix::ChooseRuntime);
                }
            }
            Upd::Downloading(rel) => {
                let done = self.upd.progress.done.load(Ordering::Relaxed);
                let total = self.upd.progress.total.load(Ordering::Relaxed).max(1);
                ui.label(RichText::new(format!("Baixando {}…", rel.tag_name)).font(bold(16.0)));
                ui.add(egui::ProgressBar::new(done as f32 / total as f32).fill(PINK).text(format!("{} de {}", human_bytes(done), human_bytes(total))));
                if let Some(n) = &note {
                    ui.label(RichText::new(n).size(12.5).color(WARN));
                }
                if button(ui, "Cancelar").clicked() {
                    self.upd.progress.cancel.store(true, Ordering::Relaxed);
                }
            }
            Upd::Installing(rel) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(PINK));
                    ui.label(format!("Conferindo SHA-256 e instalando {}…", rel.tag_name));
                });
            }
            Upd::Done(rel) => {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Ok);
                    ui.label(RichText::new(format!("{name} {} instalado!", rel.tag_name)).font(bold(17.0)).color(OK));
                });
                if button(ui, "Ver notas da versão").clicked() {
                    winutil::open_url(&rel.html_url);
                }
            }
            Upd::Error(e) => {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Error);
                    ui.label(RichText::new("Não foi possível atualizar").font(bold(16.0)).color(ERR));
                });
                ui.label(RichText::new(e).size(13.0).color(MUTED));
                ui.horizontal(|ui| {
                    if accent_button(ui, "Tentar de novo").clicked() {
                        self.upd.check(&ctx, self.channel(), self.s.test_builds, self.s.flavor, self.rt.clone());
                        self.upd_handled = false;
                    }
                    if button(ui, "Abrir página de releases").clicked() {
                        winutil::open_url(RELEASES_PAGE);
                    }
                });
            }
        });
        if let Some(src) = source {
            if show_source {
                let txt = match src {
                    update::Source::GitHub if flavor == Flavor::LarpAmd => "Fonte: GitHub do larp-amd (iceboerg00), a versão que o autor marca como a mais recente.".to_string(),
                    update::Source::GitHub => "Fonte: GitHub oficial do LarpCity.".to_string(),
                    update::Source::Mirror => "O GitHub não respondeu: usando o espelho oficial no Codeberg (os mesmos arquivos).".to_string(),
                };
                ui.label(RichText::new(txt).size(12.0).color(if src == update::Source::Mirror { WARN } else { MUTED }));
            }
        }
        card(ui, None, |ui| {
            if toggle(ui, &mut self.s.auto_update, "Procurar atualizações ao abrir").changed() {
                self.save();
            }
            let txt = match self.s.flavor {
                Flavor::LarpCity => "Downloads só do GitHub oficial do LarpCity (ou do espelho dele no Codeberg), e só instalados se o SHA-256 bater com o publicado na release. Os saves são copiados antes de cada atualização.",
                Flavor::LarpAmd => "Downloads só do GitHub do larp-amd, e só instalados se o SHA-256 bater com o publicado na release. Os saves são copiados antes de cada atualização.",
            };
            ui.label(RichText::new(txt).size(12.0).color(MUTED));
        });
    }

    /// Quadro "Seu PC": o hardware detectado e o que ele significa para o jogo.
    fn pc_card(&mut self, ui: &mut Ui) {
        let hw = &self.hw;
        let tier = hw.tier();
        let tier_col = match tier {
            Tier::Unsupported => ERR,
            Tier::Low => WARN,
            Tier::Mid => TEAL,
            Tier::High => OK,
        };
        let mut copy = false;
        card(ui, Some("SEU PC"), |ui| {
            ui.horizontal(|ui| {
                if hw.gpus.is_empty() {
                    chip(ui, "Placa não identificada", MUTED);
                } else {
                    chip(ui, tier.label(), tier_col);
                }
                let hint = match tier {
                    Tier::Unsupported if hw.gpus.is_empty() => "Não deu para identificar a placa de vídeo.",
                    Tier::Unsupported => "Sem placa de vídeo dedicada: o LarpCity provavelmente não roda.",
                    Tier::Low => "Roda no limite: use o perfil Series S e streaming 1500.",
                    Tier::Mid => "Bom para o perfil Series S.",
                    Tier::High => "Aguenta o perfil Series X.",
                };
                ui.label(RichText::new(hint).size(13.0).color(MUTED));
            });
            ui.add_space(2.0);
            egui::Grid::new("seu_pc").num_columns(2).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                let row = |ui: &mut Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).size(13.0).color(MUTED));
                    ui.add(egui::Label::new(RichText::new(v).size(13.5)).truncate());
                    ui.end_row();
                };
                for (i, g) in hw.gpus.iter().enumerate() {
                    let kind = if g.integrated { "integrada".to_string() } else { format!("{} de VRAM", g.vram_label()) };
                    let mut v = format!("{}  ·  {kind}", g.short_name());
                    if let Some(d) = &g.driver {
                        v += &format!("  ·  driver {d}");
                    }
                    row(ui, if i == 0 { "Placa de vídeo" } else { "Outra placa" }, v);
                }
                if hw.gpus.is_empty() {
                    row(ui, "Placa de vídeo", "Não identificada".into());
                }
                if let Some(cpu) = &hw.cpu {
                    row(ui, "Processador", format!("{}  ·  {} threads", vilauncher_core::gpu::clean_name(cpu), hw.threads));
                }
                if hw.ram_bytes > 0 {
                    row(ui, "Memória RAM", format!("{} GB", hw.ram_gb()));
                }
                if let Some(d) = &hw.display {
                    row(ui, "Monitor", d.label());
                }
                if let Some(os) = &hw.os {
                    row(ui, "Sistema", os.clone());
                }
            });
            if button(ui, "Copiar especificações").on_hover_text("Para colar quando for pedir ajuda.").clicked() {
                ui.ctx().copy_text(hw.summary());
                copy = true;
            }
        });
        if copy {
            self.toast("Especificações copiadas.", OK);
        }
    }

    /// Quadro "Ao vivo" durante o jogo: FPS do LarpCity e sensores do PC.
    fn live_card(&mut self, ui: &mut Ui) {
        let Some(pw) = &self.perf else { return };
        let live = pw.live();
        let gpu_name = self.gpus.first().map(|g| g.short_name()).unwrap_or_else(|| "Placa de vídeo".into());
        card(ui, Some("AO VIVO"), |ui| {
            ui.horizontal(|ui| {
                match (live.fps, live.shaders_ready) {
                    (Some(fps), true) => {
                        ui.label(RichText::new(format!("{fps:.0}")).font(title_font(40.0)).color(fps_color(fps)));
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.label(RichText::new("fps").font(bold(14.0)).color(MUTED));
                            if let Some(ms) = live.ms {
                                ui.label(RichText::new(format!("{} ms por quadro", dec(ms, 1))).size(12.5).color(MUTED));
                            }
                        });
                    }
                    _ => {
                        ui.add(egui::Spinner::new().color(PINK));
                        ui.label(RichText::new("Compilando shaders: o FPS aparece quando terminar.").color(MUTED));
                    }
                }
            });
            let sys = live.sys.clone().unwrap_or_default();
            egui::Grid::new("ao_vivo").num_columns(2).spacing(vec2(12.0, 7.0)).show(ui, |ui| {
                // placa: sensores da NVIDIA, senao o que o LarpCity informa
                ui.label(RichText::new("Placa").size(13.0).color(MUTED));
                let mut parts: Vec<RichText> = Vec::new();
                let util = sys.gpu.as_ref().and_then(|g| g.util_pct.map(|u| u as f32)).or(live.busy);
                if let Some(u) = util {
                    parts.push(RichText::new(format!("{u:.0}% em uso")).size(13.5)); // 100% na placa e o normal num jogo
                }
                if let Some(t) = sys.gpu.as_ref().and_then(|g| g.temp_c) {
                    parts.push(RichText::new(format!("{t} °C")).size(13.5).color(temp_color(t as f32)));
                }
                if let Some(w) = sys.gpu.as_ref().and_then(|g| g.power_w) {
                    parts.push(RichText::new(format!("{w:.0} W")).size(13.5).color(MUTED));
                }
                if let Some(c) = sys.gpu.as_ref().and_then(|g| g.clock_mhz) {
                    parts.push(RichText::new(format!("{c} MHz")).size(13.5).color(MUTED));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(gpu_name.clone()).size(13.5));
                    if !parts.is_empty() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (i, p) in parts.into_iter().enumerate() {
                                if i > 0 {
                                    ui.label(RichText::new("·").color(MUTED));
                                }
                                ui.add(egui::Label::new(p).extend());
                            }
                        });
                    }
                });
                ui.end_row();
                let vram = match sys.gpu.as_ref().filter(|g| g.vram_total > 0) {
                    Some(g) => Some((g.vram_used, g.vram_total)),
                    None => live.card_mb.map(|(u, b)| ((u as u64) << 20, (b as u64) << 20)),
                };
                if let Some((used, total)) = vram {
                    ui.label(RichText::new("VRAM").size(13.0).color(MUTED));
                    meter(ui, used as f32 / total.max(1) as f32, format!("{} / {} GB", gb(used), gb(total)));
                    ui.end_row();
                }
                if sys.ram_total > 0 {
                    ui.label(RichText::new("RAM").size(13.0).color(MUTED));
                    meter(ui, sys.ram_used as f32 / sys.ram_total as f32, format!("{} / {} GB", gb(sys.ram_used), gb(sys.ram_total)));
                    ui.end_row();
                }
                if let Some(c) = sys.cpu_pct {
                    ui.label(RichText::new("Processador").size(13.0).color(MUTED));
                    meter(ui, c / 100.0, format!("{c:.0}%"));
                    ui.end_row();
                }
            });
            if sys.gpu.is_none() {
                ui.label(RichText::new("Temperatura e consumo da placa só aparecem em placas NVIDIA (pelo driver). Uso e VRAM vêm do LarpCity.").size(11.5).color(MUTED));
            }
            if live.ram_full {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 179, 71, 22))
                    .stroke(Stroke::new(1.0, WARN))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Memória do PC quase cheia").font(bold(15.0)).color(WARN));
                        ui.label(RichText::new("Com a memória cheia o Windows passa a usar o disco no lugar dela, e o jogo engasga. Feche o que não estiver usando:").size(12.5));
                        ui.add_space(4.0);
                        if live.top.is_empty() {
                            ui.label(RichText::new("Vendo quais programas usam mais…").size(12.5).color(MUTED));
                        }
                        egui::Grid::new("ram_top").num_columns(2).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
                            for p in &live.top {
                                let name = p.name.trim_end_matches(".exe").trim_end_matches(".EXE");
                                let name = if p.count > 1 { format!("{name} ({} janelas/processos)", p.count) } else { name.to_string() };
                                ui.label(RichText::new(name).size(13.0));
                                ui.label(RichText::new(format!("{} GB", gb(p.bytes))).size(13.0).color(MUTED));
                                ui.end_row();
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(RichText::new("O launcher só mostra: não fecha nada nem mexe na memória de ninguém.").size(11.5).color(MUTED));
                    });
            }
        });
    }

    /// Opcoes do larp-amd (as mesmas do launcher dele; viram variaveis LARP_* ao abrir).
    fn amd_card(&mut self, ui: &mut Ui) {
        let before = self.s.amd.clone();
        let running = self.game.is_some();
        card(ui, Some("OPÇÕES DO LARP-AMD"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                egui::Grid::new("larp_amd").num_columns(2).spacing(vec2(14.0, 9.0)).show(ui, |ui| {
                    let a = &mut self.s.amd;
                    ui.label(RichText::new("Limite de FPS").size(13.5).color(MUTED));
                    segmented(ui, &mut a.frame_rate, &[(30, "30", None), (40, "40", None), (60, "60", Some("Padrão do larp-amd"))]);
                    ui.end_row();
                    ui.label(RichText::new("Correção AMD").size(13.5).color(MUTED)).on_hover_text("heap_first_lane: corrige o travamento \"device removed\" das RX 6000 logo ao entrar no mundo.");
                    segmented(ui, &mut a.heap_first_lane, &[(None, "Padrão", Some("Ligada nas RX 6000, desligada nas outras")), (Some(true), "Ligada", Some("Experimente numa RX 7000/9000 que trava jogando")), (Some(false), "Desligada", None)]);
                    ui.end_row();
                    ui.label(RichText::new("Largura de onda").size(13.5).color(MUTED));
                    segmented(ui, &mut a.wave_lanes, &[(None, "Padrão", None), (Some(32), "32", Some("Experimente numa RX 9000 com a tela preta")), (Some(64), "64", None)]);
                    ui.end_row();
                    let mut fsr = a.fsr_fg_version.clone().unwrap_or_default();
                    ui.label(RichText::new("FSR (geração)").size(13.5).color(MUTED));
                    let fsr_opts: [(&str, &str, Option<&str>); 3] = [("", "Mais nova", None), ("3.1", "3.1", Some("Experimente numa RX 9000 com a tela preta na geração de quadros")), ("4.0", "4.0", None)];
                    let mut idx = fsr_opts.iter().position(|o| o.0 == fsr).unwrap_or(0);
                    if segmented(ui, &mut idx, &[(0, fsr_opts[0].1, fsr_opts[0].2), (1, fsr_opts[1].1, fsr_opts[1].2), (2, fsr_opts[2].1, fsr_opts[2].2)]) {
                        fsr = fsr_opts[idx].0.to_string();
                        a.fsr_fg_version = (!fsr.is_empty()).then_some(fsr);
                    }
                    ui.end_row();
                });
                ui.add_space(2.0);
                toggle(ui, &mut self.s.amd.darner_mouse, "Mouse do Darner (câmera 1:1; F6 solta o mouse)");
                toggle(ui, &mut self.s.amd.gpu_debug, "Dados de travamento da placa (mais lento: só para mandar log)");
            });
            ui.label(RichText::new("Mudar a correção AMD ou a largura de onda traduz todos os shaders de novo no próximo início (20 a 30 minutos).").size(12.0).color(MUTED));
        });
        if self.s.amd != before {
            let recompile = self.s.amd.heap_first_lane != before.heap_first_lane || self.s.amd.wave_lanes != before.wave_lanes;
            self.save();
            if recompile {
                self.toast("Salvo. O próximo início vai recompilar os shaders.", GOLD);
            }
        }
    }

    /// Medias por configuracao de graficos, nesta placa.
    fn history_card(&mut self, ui: &mut Ui) {
        let gpu = self.gpus.first().map(|g| g.short_name()).unwrap_or_default();
        let stats = self.history.by_config(&gpu);
        let mut apply: Option<Vec<Option<String>>> = None;
        let mut clear = false;
        card(ui, Some("HISTÓRICO DE DESEMPENHO"), |ui| {
            if stats.is_empty() {
                ui.label(RichText::new("Ainda vazio. A cada vez que você joga pelo launcher, ele guarda o FPS e os sensores da sessão junto com os gráficos usados. Aqui aparece qual configuração rendeu mais neste PC.").size(12.5).color(MUTED));
                return;
            }
            ui.label(RichText::new(format!("Média por configuração, nesta placa ({gpu}). FPS contado só depois dos shaders.")).size(12.0).color(MUTED));
            ui.add_space(2.0);
            for (i, c) in stats.iter().enumerate() {
                egui::Frame::new().fill(Color32::from_white_alpha(if i == 0 { 14 } else { 7 })).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{:.0}", c.fps_avg)).font(bold(20.0)).color(fps_color(c.fps_avg)));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&c.config).font(bold(13.5)));
                            let sessoes = if c.sessions == 1 { "1 sessão".to_string() } else { format!("{} sessões", c.sessions) };
                            let mut t = format!("fps de média · pior {:.0} · {sessoes}, {:.0} min", c.fps_low, c.minutes);
                            if let Some(temp) = c.gpu_temp_max {
                                t += &format!(" · até {temp:.0} °C");
                            }
                            ui.label(RichText::new(t).size(12.0).color(MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(p) = &c.picture
                                && graphics::Picture::from_strings(p) != self.gfx
                                && self.game.is_none()
                                && small_button(ui, "Usar").on_hover_text("Aplica estes gráficos").clicked()
                            {
                                apply = Some(p.clone());
                            }
                        });
                    });
                });
            }
            if ui.link("Limpar histórico").clicked() {
                clear = true;
            }
        });
        if let Some(p) = apply {
            self.gfx = graphics::Picture::from_strings(&p);
            let ctx = ui.ctx().clone();
            self.save_gfx(&ctx);
            self.toast("Gráficos aplicados.", OK);
        }
        if clear {
            self.history = History::default();
            let _ = self.history.save(&self.cfg_dir);
        }
    }

    /// Quadro "Graficos": upscaler, geracao de quadros etc., gravados no settings.ini do jogo.
    fn graphics_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(_) = &self.rt else {
            card(ui, Some("GRÁFICOS"), |ui| {
                ui.label(RichText::new("Configure o LarpCity primeiro.").color(MUTED));
            });
            return;
        };
        let running = self.game.is_some();
        let sup = self.gfx_sup.clone();
        let rec = graphics::recommend(&self.hw, &sup);
        let mut changed = false;
        let mut preset: Option<(Picture, &str)> = None;
        let mut unlocker_changed = false;
        card(ui, Some("GRÁFICOS"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if accent_button(ui, "Recomendado para o meu PC").on_hover_text(rec.summary(&sup)).clicked() {
                        preset = Some((rec.clone(), "Configuração recomendada aplicada."));
                    }
                    if button(ui, "Padrão do LarpCity").on_hover_text("Deixa o LarpCity decidir cada opção.").clicked() {
                        preset = Some((Picture::default(), "Gráficos no padrão do LarpCity."));
                    }
                    if self.gfx == rec {
                        ui.label(RichText::new("Recomendado em uso").font(bold(13.0)).color(OK));
                    }
                });
                ui.add_space(2.0);
                egui::Grid::new("graficos").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                    for opt in graphics::ALL {
                        if !sup.shows(&opt) {
                            continue;
                        }
                        ui.label(RichText::new(opt.label).size(13.5).color(MUTED));
                        let mut v = self.gfx.get(&opt);
                        egui::ComboBox::from_id_salt(opt.key).width(ui.available_width().min(290.0)).selected_text(self.gfx.label(&opt)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut v, None, opt.default_label);
                            for ch in opt.choices {
                                let ok = sup.allows(&opt, ch.ini);
                                let text = if ok { ch.label.to_string() } else { format!("{}  (não disponível)", ch.label) };
                                ui.add_enabled_ui(ok, |ui| ui.selectable_value(&mut v, Some(ch.ini), text));
                            }
                        });
                        if v != self.gfx.get(&opt) {
                            self.gfx.set(&opt, v);
                            changed = true;
                        }
                        ui.end_row();
                    }
                });
                for p in self.gfx.problems(&sup) {
                    ui.horizontal_top(|ui| {
                        status_dot(ui, Level::Warn);
                        ui.add(egui::Label::new(RichText::new(p).size(13.0).color(WARN)).wrap());
                    });
                }
                if sup.rtx_gen.is_some_and(|g| g < 40) {
                    ui.add_space(4.0);
                    self.sm86_section(ui, &sup);
                }
                // Nas RTX 20/30 o caminho principal e o DLSSG for SM86; o MFG Unlocker
                // (com Streamline) so aparece para quem ja tem os arquivos dele.
                let show_unlocker = sup.rtx_gen.is_some_and(|g| g >= 40) || (sup.unlocker_useful() && (sup.unlocker_dll.is_some() || self.s.mfg_unlocker));
                if show_unlocker {
                    ui.add_space(4.0);
                    if toggle(ui, &mut self.s.mfg_unlocker, "MFG Unlocker").changed() {
                        unlocker_changed = true;
                    }
                    let series = sup.rtx_gen.unwrap_or(0);
                    let missing = sup.unlocker_missing();
                    let (txt, col) = if series >= 40 {
                        ("Libera a geração DLSS de 3x a 6x. Já vem no LarpCity, não precisa instalar nada.".to_string(), MUTED)
                    } else if missing.is_empty() {
                        ("Arquivos encontrados: libera a geração de quadros DLSS nesta RTX 20/30 (em geral até 2x). Depois, escolha o multiplicador no menu do unlocker (Backspace).".to_string(), MUTED)
                    } else {
                        (format!("Para a geração DLSS nesta RTX 20/30, falta {}. Sem isso, use FSR ou MVFG.", missing.join(" e ")), WARN)
                    };
                    ui.label(RichText::new(txt).size(12.5).color(col));
                    if series < 40 && ui.link("Como instalar o MFG Unlocker").clicked() {
                        winutil::open_url("https://github.com/larpcity/larp/blob/main/docs/setup-and-quickstart.md#6-mfg-unlocker-and-streamline-dlss-frame-generation");
                    }
                }
            });
            let note = if running {
                "Feche o jogo para mudar daqui. Com o jogo aberto, use o menu F10."
            } else {
                "Grava no settings.ini do jogo, o mesmo do menu F10: dá para ajustar tudo lá dentro também."
            };
            ui.label(RichText::new(note).size(12.0).color(if running { WARN } else { MUTED }));
        });
        if let Some((p, msg)) = preset {
            self.gfx = p;
            changed = true;
            self.toast(msg, OK);
        }
        if unlocker_changed {
            self.save();
            self.refresh_gfx();
            self.recheck(&ctx);
        }
        if changed {
            self.save_gfx(&ctx);
        }
    }

    /// DLSSG for SM86: geracao de quadros DLSS nas RTX 20/30 (mod da comunidade).
    fn sm86_section(&mut self, ui: &mut Ui, sup: &Support) {
        let ctx = ui.ctx().clone();
        let Some(rt) = self.rt.clone() else { return };
        let busy = self.job_label.is_some();
        ui.label(RichText::new("DLSSG for SM86  ·  geração DLSS nas RTX 20/30").font(bold(14.0)));
        match &sup.sm86 {
            Some(m) => {
                let mut on = m.enabled;
                ui.horizontal(|ui| {
                    if toggle(ui, &mut on, "Ativado").changed() {
                        match vilauncher_core::sm86::set_enabled(&rt, on) {
                            Ok(()) => self.toast(if on { "DLSSG for SM86 ativado." } else { "DLSSG for SM86 desativado." }, OK),
                            Err(e) => self.info("Não deu certo", e, ERR),
                        }
                        self.refresh_gfx();
                        self.recheck(&ctx);
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Até").size(13.0).color(MUTED));
                    let mut max = m.max_multiplier;
                    if segmented(ui, &mut max, &[(4, "4x", Some("Padrão do mod")), (6, "6x", Some("Mais quadros gerados, mais artefatos"))]) {
                        if let Err(e) = vilauncher_core::sm86::set_max_multiplier(&rt, max) {
                            self.info("Não deu certo", e, ERR);
                        }
                        self.refresh_gfx();
                    }
                });
                let txt = if m.engine.eq_ignore_ascii_case("xess") {
                    "Instalado com o motor XeSS (gera só 2x). Para DLSS, troque Engine=DLSS no dlssg_sm86.ini."
                } else {
                    "Instalado em Larp\\bin. Escolha DLSS no gerador de quadros. É um mod da comunidade, não oficial: se o jogo fechar ao abrir, desative aqui."
                };
                ui.label(RichText::new(txt).size(12.5).color(MUTED));
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(!busy, |ui| button(ui, "Remover")).inner.clicked() {
                        self.modal = Some(Modal::ConfirmRemoveSm86);
                    }
                    if ui.link("Página do mod").clicked() {
                        winutil::open_url(vilauncher_core::sm86::PAGE);
                    }
                });
            }
            None => {
                ui.label(
                    RichText::new("Mod da comunidade que faz a geração de quadros DLSS (até 4x, ou 6x) rodar nesta placa. Baixe a release do mod (ou use a pasta native do NeuralScreen) e instale por aqui: o launcher copia só os arquivos do mod para Larp\\bin.")
                        .size(12.5)
                        .color(MUTED),
                );
                ui.horizontal_wrapped(|ui| {
                    let enabled = !busy && self.game.is_none();
                    if ui.add_enabled_ui(enabled, |ui| accent_button(ui, "Instalar do .zip…")).inner.clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_title("Zip do DLSSG for SM86").add_filter("Zip", &["zip"]).pick_file() {
                            self.job_label = Some("Instalando o DLSSG for SM86…");
                            tasks::install_sm86(&ctx, rt.clone(), p, self.job.clone());
                        }
                    }
                    if ui.add_enabled_ui(enabled, |ui| button(ui, "Instalar de uma pasta…")).inner.clicked() {
                        if let Some(p) = Self::pick_folder("Pasta do DLSSG for SM86 (ou a pasta native do NeuralScreen)") {
                            self.job_label = Some("Instalando o DLSSG for SM86…");
                            tasks::install_sm86(&ctx, rt.clone(), p, self.job.clone());
                        }
                    }
                    if ui.link("Baixar o mod").clicked() {
                        winutil::open_url(vilauncher_core::sm86::PAGE);
                    }
                });
            }
        }
        if let Some(l) = self.job_label {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(GOLD));
                ui.label(RichText::new(l).size(13.0));
            });
        }
    }

    fn tab_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let gb = self.vram_gb();
        self.pc_card(ui);
        self.profile_card(ui);
        self.graphics_card(ui);
        if self.s.flavor == Flavor::LarpAmd {
            self.amd_card(ui);
        }
        self.history_card(ui);
        card(ui, Some("DESEMPENHO"), |ui| {
            ui.horizontal(|ui| {
                ui.label("Orçamento de streaming");
                let text = self.s.stream_budget.map(|v| format!("{v} MB")).unwrap_or("Automático".into());
                let before = self.s.stream_budget;
                egui::ComboBox::from_id_salt("budget").selected_text(text).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.s.stream_budget, None, "Automático");
                    for v in [1500, 2000, 2500, 3000, 4000, 5000, 6000] {
                        ui.selectable_value(&mut self.s.stream_budget, Some(v), format!("{v} MB"));
                    }
                });
                if before != self.s.stream_budget {
                    self.save();
                }
            });
            let tip = match gb {
                0 => "Recomendado: 2500 para 8–12 GB, Automático para 16 GB+.".to_string(),
                g if g <= 6 => format!("Para {g} GB de VRAM a documentação recomenda 1500."),
                g if g <= 10 => format!("Para {g} GB de VRAM a documentação recomenda 2500."),
                g if g <= 12 => format!("Para {g} GB de VRAM: 3000 (ou 2500 se travar)."),
                g => format!("Com {g} GB de VRAM, Automático."),
            };
            ui.label(RichText::new(tip).size(12.5).color(MUTED));
        });

        card(ui, Some("SAVES E BACKUPS"), |ui| {
            match self.rt.clone() {
                None => {
                    ui.label(RichText::new("Configure o LarpCity primeiro.").color(MUTED));
                }
                Some(rt) => {
                    if toggle(ui, &mut self.s.auto_backup, "Backup automático antes de jogar").changed() {
                        self.save();
                    }
                    ui.label(RichText::new(format!("Só copia quando algo mudou. Guarda os {} mais recentes, e também copia antes de cada atualização e de cada restauração.", backup::KEEP)).size(12.0).color(MUTED));
                    ui.horizontal(|ui| {
                        let busy = self.job_label.is_some();
                        if ui.add_enabled_ui(!busy, |ui| accent_button(ui, "Fazer backup agora")).inner.clicked() {
                            self.job_label = Some("Copiando saves…");
                            tasks::backup_now(&ctx, rt.clone(), self.job.clone());
                        }
                        if button(ui, "Abrir pasta de backups").clicked() {
                            let d = backup::backups_dir(&rt);
                            let _ = std::fs::create_dir_all(&d);
                            winutil::open_path(&d);
                        }
                    });
                    if self.backups.is_empty() {
                        ui.label(RichText::new("Nenhum backup ainda.").color(MUTED));
                    }
                    let n = if self.show_all_backups { self.backups.len() } else { 4 };
                    let mut restore = None;
                    for b in self.backups.iter().take(n) {
                        egui::Frame::new().fill(Color32::from_white_alpha(8)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&b.when).font(bold(14.0)));
                                ui.label(RichText::new(b.reason.map(|r| r.label()).unwrap_or("")).size(12.5).color(MUTED));
                                ui.label(RichText::new(human_bytes(b.bytes)).size(12.5).color(MUTED));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if small_button(ui, "Restaurar").clicked() {
                                        restore = Some(b.clone());
                                    }
                                });
                            });
                        });
                    }
                    if self.backups.len() > 4 {
                        let t = if self.show_all_backups { "Mostrar menos" } else { "Ver todos" };
                        if ui.link(t).clicked() {
                            self.show_all_backups = !self.show_all_backups;
                        }
                    }
                    if let Some(b) = restore {
                        if self.game.is_some() {
                            self.info("Feche o jogo", "Feche o jogo antes de restaurar um backup.", WARN);
                        } else {
                            self.modal = Some(Modal::ConfirmRestore(b));
                        }
                    }
                }
            }
        });

        if cfg!(windows) {
            card(ui, Some("ATALHOS"), |ui| {
                ui.horizontal(|ui| {
                    if self.shortcuts_ok {
                        status_dot(ui, Level::Ok);
                        ui.label("Atalhos na Área de Trabalho e no Menu Iniciar.");
                    } else {
                        status_dot(ui, Level::Info);
                        ui.label("Sem atalhos ainda.");
                    }
                });
                let label = if self.shortcuts_ok { "Recriar atalhos" } else { "Criar atalhos" };
                if button(ui, label).on_hover_text("Use depois de mudar o VILAUNCHER.exe de pasta.").clicked() {
                    self.job_label = Some("Criando atalhos…");
                    tasks::make_shortcuts(&ctx, self.job.clone());
                }
            });
        }

        card(ui, Some("APARÊNCIA"), |ui| {
            ui.horizontal(|ui| {
                if accent_button(ui, "Trocar fundo").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title("Escolha uma imagem de fundo").add_filter("Imagens", &["png", "jpg", "jpeg", "bmp", "webp"]).pick_file() {
                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
                        let dest = self.cfg_dir.join(format!("fundo.{ext}"));
                        let _ = std::fs::create_dir_all(&self.cfg_dir);
                        match std::fs::copy(&p, &dest) {
                            Ok(_) => match load_background(&ctx, &dest) {
                                Some(t) => {
                                    self.bg = Some(t);
                                    self.s.background = Some(dest);
                                    self.save();
                                }
                                None => self.info("Imagem inválida", "Não foi possível abrir essa imagem. Use PNG ou JPG.", ERR),
                            },
                            Err(e) => self.info("Erro", e.to_string(), ERR),
                        }
                    }
                }
                if self.bg.is_some() && button(ui, "Fundo padrão").clicked() {
                    self.bg = None;
                    self.s.background = None;
                    self.save();
                }
            });
            if toggle(ui, &mut self.s.close_on_play, "Fechar o launcher ao abrir o jogo").changed() {
                self.save();
            }
            if self.s.close_on_play {
                ui.label(RichText::new("Com isso ligado o launcher não consegue avisar se o jogo fechar com erro.").size(12.0).color(WARN));
            }
        });

        card(ui, Some("PASTAS E FERRAMENTAS"), |ui| {
            match self.rt.clone() {
                Some(rt) => {
                    ui.add(egui::Label::new(RichText::new(format!("{}: {}", self.s.flavor.label(), rt.root.display())).size(13.0)).truncate());
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, "Pasta Larp").clicked() {
                            winutil::open_path(&rt.root);
                        }
                        if button(ui, "Logs").clicked() {
                            let _ = std::fs::create_dir_all(rt.logs());
                            winutil::open_path(&rt.logs());
                        }
                        if button(ui, "Saves").clicked() {
                            let _ = std::fs::create_dir_all(rt.saves());
                            winutil::open_path(&rt.saves());
                        }
                        if button(ui, "options.ini").clicked() {
                            if rt.options_ini().is_file() {
                                winutil::open_in_notepad(&rt.options_ini());
                            } else {
                                self.info("options.ini", "Esse arquivo ainda não existe. Ele aparece depois da 1ª vez que o jogo abre.", LAVENDER);
                            }
                        }
                        if button(ui, "Exportar logs").on_hover_text("Roda larp.exe zip-logs: junta os logs num .zip para reportar problemas.").clicked() {
                            self.job_label = Some("Exportando logs…");
                            tasks::zip_logs(&ctx, rt.clone(), self.job.clone());
                        }
                        if button(ui, "Limpar cache").clicked() {
                            self.apply_fix(&ctx, Fix::ClearCache);
                        }
                    });
                    if button(ui, "Mudar pasta do LarpCity…").clicked() {
                        self.apply_fix(&ctx, Fix::ChooseRuntime);
                    }
                }
                None => {
                    ui.label(RichText::new(format!("{} não configurado.", self.s.flavor.label())).color(MUTED));
                    if button(ui, "Escolher pasta Larp…").clicked() {
                        self.apply_fix(&ctx, Fix::ChooseRuntime);
                    }
                }
            }
        });

        card(ui, Some("SOBRE"), |ui| {
            ui.label(RichText::new(format!("VILAUNCHER {}", env!("CARGO_PKG_VERSION"))).font(bold(15.0)));
            ui.label(RichText::new("Launcher para o LarpCity (GPL-3.0). Não contém nem baixa arquivos do jogo: use a sua própria cópia.").size(12.5).color(MUTED));
            if ui.link("github.com/larpcity/larp").clicked() {
                winutil::open_url("https://github.com/larpcity/larp");
            }
        });
    }

    // ------------------------------------------------------------ janelas

    fn show_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.take() else { return };
        let mut keep = true;
        let mut action: Option<Box<dyn FnOnce(&mut App, &egui::Context)>> = None;
        let resp = egui::Modal::new(egui::Id::unique("modal"))
            .frame(egui::Frame::new().fill(Color32::from_rgb(26, 14, 48)).stroke(Stroke::new(1.0, PINK.gamma_multiply(0.6))).corner_radius(CornerRadius::same(18)).inner_margin(egui::Margin::same(22)))
            .backdrop_color(Color32::from_black_alpha(150))
            .show(ctx, |ui| {
                ui.set_width(560.0);
                match &modal {
                    Modal::Info { title, body, color } => {
                        ui.label(RichText::new(title).font(bold(20.0)).color(*color));
                        ui.label(body);
                        if accent_button(ui, "OK").clicked() {
                            keep = false;
                        }
                    }
                    Modal::NothingFound => {
                        ui.label(RichText::new("Não encontrei o jogo no PC").font(bold(20.0)).color(WARN));
                        ui.label("Procurei nas unidades do computador por game_scarlett_master.exe e por uma pasta do LarpCity e não achei.");
                        ui.label(RichText::new("• O jogo precisa estar extraído (não dentro de .zip/.rar).\n• Se estiver num HD externo, conecte e procure de novo.\n• Você também pode escolher a pasta manualmente.").color(MUTED));
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Escolher pasta do jogo").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| a.apply_fix(c, Fix::ChooseGame)));
                            }
                            if self.rt.is_none() && button(ui, "Baixar LarpCity").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| a.apply_fix(c, Fix::InstallRuntime)));
                            }
                            if button(ui, "Fechar").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Modal::ConfirmPlay(errors) => {
                        ui.label(RichText::new("Tem problemas que podem impedir o jogo").font(bold(20.0)).color(WARN));
                        for c in errors {
                            ui.horizontal_top(|ui| {
                                status_dot(ui, c.level);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&c.title).font(bold(14.5)));
                                    ui.label(RichText::new(&c.detail).size(12.5).color(MUTED));
                                });
                            });
                        }
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Ver e resolver").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, _| a.tab = Tab::Check));
                            }
                            if button(ui, "Jogar mesmo assim").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| a.launch(c)));
                            }
                        });
                    }
                    Modal::DriverChanged { previous, current } => {
                        ui.label(RichText::new("O driver da placa de vídeo mudou").font(bold(20.0)).color(WARN));
                        ui.label(format!(
                            "Os shaders do jogo foram compilados com o driver {previous}, e agora o driver é o {current}. O que foi compilado só vale para o driver em que foi feito, então o jogo vai compilar tudo de novo nesta abertura."
                        ));
                        ui.label(RichText::new("Pode levar de 10 a 30 minutos (mais em processadores antigos). Não feche durante a compilação: nas próximas aberturas fica rápido de novo.").size(13.0).color(MUTED));
                        ui.label(RichText::new("Se você não atualizou o driver, algum programa trocou por você. Driver Booster e o Windows Update costumam fazer isso: desligue a troca automática de drivers neles para não compilar de novo toda hora.").size(13.0).color(MUTED));
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Jogar e compilar").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| a.play_after_driver_check(c)));
                            }
                            if button(ui, "Só pré-carregar agora").on_hover_text("Compila sem entrar no jogo: o larp.exe abre, compila e fecha sozinho.").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| a.start_preload(c)));
                            }
                            if button(ui, "Agora não").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Modal::ConfirmClearCache => {
                        ui.label(RichText::new("Limpar o cache de shaders?").font(bold(20.0)));
                        ui.label("Saves e configurações não são afetados, mas a próxima abertura vai compilar todos os shaders de novo (pode levar vários minutos).");
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Limpar").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, _| {
                                    if let Some(rt) = &a.rt {
                                        let p = rt.cache().join("pipelines");
                                        match std::fs::remove_dir_all(&p) {
                                            Ok(()) => a.toast("Cache de shaders apagado.", OK),
                                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => a.toast("O cache já estava vazio.", MUTED),
                                            Err(e) => a.info("Não foi possível apagar", format!("{e}. O jogo está aberto?"), ERR),
                                        }
                                    }
                                }));
                            }
                            if button(ui, "Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Modal::ConfirmRestore(b) => {
                        ui.label(RichText::new("Restaurar este backup?").font(bold(20.0)));
                        ui.label(format!("Os saves voltam para como estavam em {} ({}).", b.when, b.reason.map(|r| r.label()).unwrap_or("backup")));
                        ui.label(RichText::new("Os saves atuais não se perdem: são copiados antes, como \"Antes de restaurar\".").size(12.5).color(MUTED));
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Restaurar").clicked() {
                                keep = false;
                                let b = b.clone();
                                action = Some(Box::new(move |a, c| {
                                    if let Some(rt) = a.rt.clone() {
                                        a.job_label = Some("Restaurando saves…");
                                        tasks::restore(c, rt, b, a.job.clone());
                                    }
                                }));
                            }
                            if button(ui, "Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Modal::ConfirmRemoveSm86 => {
                        ui.label(RichText::new("Remover o DLSSG for SM86?").font(bold(20.0)));
                        ui.label("Apaga o version.dll, o dlssg_sm86.ini e a pasta dlssg_sm86 de Larp\\bin. A geração de quadros DLSS para de funcionar nesta placa; FSR e MVFG continuam.");
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Remover").clicked() {
                                keep = false;
                                action = Some(Box::new(|a, c| {
                                    if let Some(rt) = a.rt.clone() {
                                        match vilauncher_core::sm86::uninstall(&rt) {
                                            Ok(()) => a.toast("DLSSG for SM86 removido.", OK),
                                            Err(e) => a.info("Não foi possível remover", e, ERR),
                                        }
                                        a.refresh_gfx();
                                        a.recheck(c);
                                    }
                                }));
                            }
                            if button(ui, "Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Modal::Diagnosis { d, code, log, log_path } => {
                        if let Some(c) = code {
                            ui.label(RichText::new(format!("O jogo fechou  ·  código {c} ({})", diagnose::hex(*c))).size(12.5).color(MUTED));
                        }
                        ui.label(RichText::new(&d.title).font(bold(21.0)).color(ERR));
                        ui.label(&d.message);
                        for (i, s) in d.steps.iter().enumerate() {
                            ui.label(RichText::new(format!("{}. {s}", i + 1)).color(TEXT));
                        }
                        if !log.is_empty() {
                            ui.collapsing("Ver o final do log", |ui| {
                                egui::ScrollArea::vertical().max_height(180.0).stick_to_bottom(true).show(ui, |ui| {
                                    for l in log {
                                        ui.label(RichText::new(l).monospace().size(11.0).color(MUTED));
                                    }
                                });
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            if let Some(f) = &d.fix {
                                if accent_button(ui, &f.label()).clicked() {
                                    keep = false;
                                    let f = f.clone();
                                    action = Some(Box::new(move |a, c| a.apply_fix(c, f)));
                                }
                            }
                            if let Some(p) = log_path {
                                if button(ui, "Abrir log").clicked() {
                                    winutil::open_in_notepad(p);
                                }
                            }
                            if button(ui, "Copiar detalhes").clicked() {
                                let txt = format!("{}\n{}\ncódigo: {:?}\n\n{}\n{}", d.title, d.message, code, self.hw.summary(), log.join("\n"));
                                ui.ctx().copy_text(txt);
                            }
                            if button(ui, "Fechar").clicked() {
                                keep = false;
                            }
                        });
                    }
                }
            });
        // Esc ou clique fora fecham (nas confirmacoes, equivale a cancelar)
        if resp.should_close() && action.is_none() {
            keep = false;
        }
        if keep {
            self.modal = Some(modal);
        }
        if let Some(a) = action {
            a(self, ctx);
        }
    }

    fn badge(&self, tab: Tab) -> Option<Color32> {
        match tab {
            Tab::Check => {
                let c = self.current_checks();
                match validate::worst(&c) {
                    Level::Error => Some(ERR),
                    Level::Warn => Some(WARN),
                    _ => None,
                }
            }
            Tab::Update => matches!(self.upd.get(), Upd::Available(..) | Upd::NotInstalled(..)).then_some(GOLD),
            _ => None,
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (t, label) in [(Tab::Play, "JOGAR"), (Tab::Check, "VERIFICAÇÃO"), (Tab::Update, "ATUALIZAÇÕES"), (Tab::Settings, "AJUSTES")] {
                let r = tab_button(ui, label, self.tab == t);
                if let Some(c) = self.badge(t) {
                    // bolinha de aviso com anel escuro para destacar da pilula
                    let p = r.rect.right_top() + vec2(-5.0, 5.0);
                    ui.painter().circle_filled(p, 6.5, Color32::from_rgb(16, 8, 32));
                    ui.painter().circle_filled(p, 4.5, c);
                }
                if r.clicked() {
                    self.tab = t;
                }
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(g) = self.gpus.first() {
                let (txt, col) = if g.integrated {
                    (format!("{}  ·  integrada", g.short_name()), ERR)
                } else {
                    (format!("{}  ·  {}", g.short_name(), g.vram_label()), LAVENDER)
                };
                if chip(ui, &txt, col).interact(egui::Sense::click()).on_hover_text("Ver o hardware do PC").clicked() {
                    self.tab = Tab::Settings;
                }
            }
            match self.upd.get() {
                Upd::UpToDate(r) => {
                    chip(ui, &format!("{} {}", self.s.flavor.label(), r.tag_name), OK);
                }
                Upd::Available(r, _) => {
                    if chip(ui, &format!("Atualização {} disponível", r.tag_name), GOLD).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.tab = Tab::Update;
                    }
                }
                _ => {}
            }
        });
    }
}

/// Resumo da ultima sessao (aba Jogar).
fn session_card(ui: &mut Ui, s: &Session) {
    card(ui, Some("ÚLTIMA SESSÃO"), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{:.0}", s.fps_avg)).font(title_font(32.0)).color(fps_color(s.fps_avg)));
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.label(RichText::new(format!("fps de média  ·  pior {:.0}  ·  máx. {:.0}", s.fps_low, s.fps_max)).font(bold(13.5)));
                ui.label(RichText::new(format!("{}  ·  {:.0} min  ·  {}", s.when_short(), s.minutes, s.config)).size(12.0).color(MUTED));
            });
        });
        let mut gpu = vec![s.gpu.clone()];
        if let Some(b) = s.gpu_busy {
            gpu.push(format!("{b:.0}%"));
        }
        if let Some(t) = s.gpu_temp_max {
            gpu.push(format!("até {t:.0} °C"));
        }
        if let Some(w) = s.gpu_power_avg {
            gpu.push(format!("{w:.0} W"));
        }
        if let Some(v) = s.vram_peak_mb {
            gpu.push(format!("VRAM até {} GB", gb((v as u64) << 20)));
        }
        ui.label(RichText::new(gpu.join("  ·  ")).size(12.5));
        let mut pc = Vec::new();
        if let Some(c) = s.cpu_avg {
            pc.push(format!("Processador {c:.0}%"));
        }
        if let Some(r) = s.ram_peak_mb {
            pc.push(format!("RAM até {} GB", gb((r as u64) << 20)));
        }
        if !pc.is_empty() {
            ui.label(RichText::new(pc.join("  ·  ")).size(12.5).color(MUTED));
        }
    });
}

/// Barra fina com texto (VRAM, RAM, processador).
fn meter(ui: &mut Ui, frac: f32, text: String) {
    let frac = frac.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, 10.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), Color32::from_white_alpha(18));
        let mut fill = rect;
        fill.set_width(rect.width() * frac);
        p.rect_filled(fill, CornerRadius::same(5), load_color(frac * 100.0));
        ui.label(RichText::new(text).size(13.0));
    });
}

/// Numero com virgula (pt-BR).
fn dec(v: f32, places: usize) -> String {
    format!("{v:.places$}").replace('.', ",")
}

fn gb(bytes: u64) -> String {
    dec(bytes as f32 / (1u64 << 30) as f32, 1)
}

fn fps_color(fps: f32) -> Color32 {
    if fps >= 55.0 {
        OK
    } else if fps >= 30.0 {
        WARN
    } else {
        ERR
    }
}

fn load_color(pct: f32) -> Color32 {
    if pct < 75.0 {
        TEAL
    } else if pct < 92.0 {
        WARN
    } else {
        ERR
    }
}

fn temp_color(c: f32) -> Color32 {
    if c < 75.0 {
        OK
    } else if c < 85.0 {
        WARN
    } else {
        ERR
    }
}

/// Etiqueta de largura fixa (JOGO / LARP) para os caminhos ficarem alinhados.
fn kind_tag(ui: &mut Ui, text: &str, color: Color32) {
    ui.allocate_ui_with_layout(vec2(40.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(40.0);
        ui.label(RichText::new(text).font(bold(11.0)).color(color).extra_letter_spacing(0.6));
    });
}

fn load_background(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?;
    let img = if img.width() > 2560 { img.resize(2560, 2560, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture("fundo", ci, egui::TextureOptions::LINEAR))
}

/// Desenha a imagem cobrindo a janela inteira, cortando o que sobra.
fn paint_cover(painter: &egui::Painter, rect: Rect, tex: &egui::TextureHandle) {
    let [w, h] = tex.resolution();
    let img_aspect = w as f32 / h as f32;
    let win_aspect = rect.width() / rect.height();
    let uv = if img_aspect > win_aspect {
        let f = win_aspect / img_aspect;
        Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
    } else {
        let f = img_aspect / win_aspect;
        Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
    };
    painter.image(tex.id(), rect, uv, Color32::WHITE);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        let screen = ui.max_rect();
        let painter = ui.painter().clone();
        match &self.bg {
            Some(t) => paint_cover(&painter, screen, t),
            None => {
                sunset(&painter, screen, ctx.input(|i| i.time));
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        readability_overlay(&painter, screen, self.bg.is_some());

        // coluna da esquerda
        let col_w = (screen.width() * 0.46).clamp(470.0, 560.0);
        let left = screen.left() + 40.0;
        let title_rect = gradient_text(&painter, pos2(left, screen.top() + 22.0), "VILAUNCHER", title_font(58.0), TITLE_STOPS);
        painter.text(
            pos2(left + 3.0, title_rect.bottom() + 2.0),
            egui::Align2::LEFT_TOP,
            "LAUNCHER PARA O LARPCITY",
            bold(12.5),
            Color32::from_rgba_unmultiplied(255, 255, 255, 190),
        );
        let top = title_rect.bottom() + 26.0;
        let play_h = if self.game.is_some() { 120.0 } else { 84.0 };
        let bottom = screen.bottom() - 56.0;
        let content = Rect::from_min_max(pos2(left, top), pos2(left + col_w, bottom - play_h - 4.0));
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            self.tabs(ui);
            ui.add_space(2.0);
            // cada aba com a sua rolagem (senao uma aba abre rolada onde a outra parou)
            egui::ScrollArea::vertical().id_salt(("aba", self.tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 2.0); // alinha os cartoes com o botao JOGAR
                match self.tab {
                    Tab::Play => self.tab_play(ui),
                    Tab::Check => self.tab_check(ui),
                    Tab::Update => self.tab_update(ui),
                    Tab::Settings => self.tab_settings(ui),
                }
                ui.add_space(8.0);
            });
        });
        let play_rect = Rect::from_min_max(pos2(left, bottom - play_h + 10.0), pos2(left + col_w - 8.0, bottom));
        ui.scope_builder(UiBuilder::new().max_rect(play_rect), |ui| self.play_area(ui));

        let foot = Rect::from_min_max(pos2(left, screen.bottom() - 44.0), pos2(screen.right() - 20.0, screen.bottom() - 8.0));
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| self.footer(ui));

        if let Some((msg, color, t0)) = &self.toast {
            // entra subindo e some aos poucos
            let e = t0.elapsed().as_secs_f32();
            let a = (e / TOAST_FADE_IN).min((TOAST_SECS - e) / TOAST_FADE_OUT).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - a).powi(3);
            let galley = painter.layout(msg.clone(), egui::FontId::proportional(15.0), TEXT.gamma_multiply(a), 520.0);
            let size = galley.size() + vec2(36.0, 22.0);
            let r = Rect::from_center_size(pos2(screen.center().x + screen.width() * 0.2, screen.bottom() - 80.0 + (1.0 - ease) * 14.0), size);
            painter.rect_filled(r.translate(vec2(0.0, 4.0)).expand(2.0), CornerRadius::same(16), Color32::from_black_alpha((70.0 * a) as u8));
            painter.rect_filled(r, CornerRadius::same(14), Color32::from_rgba_unmultiplied(24, 12, 44, (240.0 * a) as u8));
            painter.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.5, color.gamma_multiply(a)), egui::StrokeKind::Inside);
            painter.galley(r.min + vec2(18.0, 11.0), galley, TEXT);
        }

        self.show_modal(&ctx);
    }
}

fn minutes_label(m: f32) -> String {
    match m.round() as u32 {
        0 | 1 => "cerca de 1 minuto".into(),
        n => format!("cerca de {n} minutos"),
    }
}
