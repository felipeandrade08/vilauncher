//! Janela principal do VILAUNCHER.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2};
use vilauncher_core::backup::{self, Backup};
use vilauncher_core::diagnose::{self, Diagnosis};
use vilauncher_core::gpu::Vendor;
use vilauncher_core::mods::{self, Mod};
use vilauncher_core::optimize::{self, Goal, Profile};
use vilauncher_core::sysinfo::{self, PcInfo};
use vilauncher_core::launch;
use vilauncher_core::update;
use vilauncher_core::scan::{self, ScanState};
use vilauncher_core::settings::{self, Channel, Console, Input, Settings};
use vilauncher_core::validate::{self, Check, Fix, Level};
use vilauncher_core::{GAME_EXE, RELEASES_PAGE, Runtime, config_dir, human_bytes, tail_lines, winutil};

use crate::tasks::{self, Game, SelfUpd, SelfUpdater, Shared, Upd, Updater, shared};
use crate::theme::*;
use crate::widgets::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Play,
    Perf,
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
    ConfirmSelfUpdate(vilauncher_core::update::Release, vilauncher_core::update::Asset),
    NothingFound,
}

pub struct App {
    cfg_dir: PathBuf,
    s: Settings,
    rt: Option<Runtime>,
    pc: PcInfo,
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
    modal: Option<Modal>,
    toast: Option<(String, Color32, Instant)>,
    job: Shared<Option<Result<String, String>>>,
    job_label: Option<&'static str>,
    backups: Vec<Backup>,
    show_all_backups: bool,
    shortcuts_ok: bool,
    mods: Vec<Mod>,
    selfupd: SelfUpdater,
    last_tab: Option<Tab>,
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
        let pc = sysinfo::detect();
        let gpus = pc.gpus.clone();

        // Onde esta o runtime: o salvo, a pasta do launcher, ou Larp\ ao lado dele.
        let here = exe_dir();
        let rt = [s.larp_root.clone(), Some(here.clone()), Some(here.join("Larp")), here.parent().map(Path::to_path_buf)]
            .into_iter()
            .flatten()
            .find(|p| Runtime::looks_valid(p))
            .map(Runtime::new);

        if s.game_dir.as_ref().is_none_or(|g| !g.join(GAME_EXE).is_file()) {
            s.game_dir = rt.as_ref().and_then(|r| settings::read_game_dir_txt(&r.game_dir_txt())).filter(|g| g.join(GAME_EXE).is_file());
        }
        if s.channel.is_none() {
            s.channel = Some(if gpus.first().is_some_and(|g| g.vendor == Vendor::Amd) { Channel::Amd } else { Channel::Nvidia });
        }

        let mut app = Self {
            install_target: rt.as_ref().map(|r| r.root.clone()).unwrap_or_else(|| here.join("Larp")),
            cfg_dir,
            s,
            rt,
            pc,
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
            modal: None,
            toast: None,
            job: shared(None),
            job_label: None,
            backups: Vec::new(),
            show_all_backups: false,
            shortcuts_ok: winutil::shortcuts_exist(),
            mods: Vec::new(),
            selfupd: SelfUpdater::default(),
            last_tab: None,
        };
        // plano de energia que ficou trocado (launcher fechado com o jogo aberto)
        if let Some(g) = app.s.plan_to_restore.take() {
            sysinfo::set_power_plan(&g);
            app.pc.power_plan = None;
        }
        if app.s.self_update {
            app.selfupd.check(&cc.egui_ctx);
        }
        app.refresh_backups();
        if let Some(p) = app.s.background.clone() {
            app.bg = load_background(&cc.egui_ctx, &p);
        }
        app.save();
        if app.rt.is_none() || app.s.game_dir.is_none() {
            app.start_scan(&cc.egui_ctx, true);
        }
        app.recheck(&cc.egui_ctx);
        if app.s.auto_update || app.rt.is_none() {
            app.upd.check(&cc.egui_ctx, app.channel(), app.rt.clone());
            app.upd_handled = false;
        }
        app
    }

    // ------------------------------------------------------------ estado

    fn save(&mut self) {
        self.s.larp_root = self.rt.as_ref().map(|r| r.root.clone());
        if let Err(e) = self.s.save(&self.cfg_dir) {
            self.toast(format!("Não foi possível salvar as configurações: {e}"), ERR);
        }
    }

    fn toast(&mut self, msg: impl Into<String>, color: Color32) {
        self.toast = Some((msg.into(), color, Instant::now()));
    }

    fn info(&mut self, title: &str, body: impl Into<String>, color: Color32) {
        self.modal = Some(Modal::Info { title: title.into(), body: body.into(), color });
    }

    fn vram_gb(&self) -> u32 {
        self.pc.vram_gb()
    }
    fn nvidia(&self) -> bool {
        self.pc.gpu().is_some_and(|g| g.vendor == Vendor::Nvidia)
    }
    fn console(&self) -> Console {
        self.s.console.unwrap_or_else(|| if self.s.optimize { self.profile().console } else { Console::recommended(self.vram_gb()) })
    }
    fn profile(&self) -> Profile {
        optimize::recommend(&self.pc, self.s.goal)
    }
    /// Limite de streaming que vai valer: o escolhido em Ajustes, senao o do otimizador.
    fn stream_budget(&self) -> Option<u32> {
        self.s.stream_budget.or_else(|| if self.s.optimize { self.profile().stream_budget } else { None })
    }
    fn channel(&self) -> Channel {
        self.s.channel.unwrap_or_default()
    }
    fn heap_mb(&self) -> u32 {
        validate::recommended_heap_mb(self.vram_gb())
    }

    /// Plano de energia de alto desempenho enquanto o jogo roda.
    fn power_boost_on(&mut self) {
        if !self.s.power_boost {
            return;
        }
        let Some(fast) = self.pc.fast_plan.clone() else { return };
        let Some(cur) = sysinfo::active_plan() else { return };
        if sysinfo::is_fast_plan(&cur.guid) {
            return;
        }
        if sysinfo::set_power_plan(&fast) {
            self.s.plan_to_restore = Some(cur.guid);
            self.save();
        }
    }

    fn power_boost_off(&mut self) {
        if let Some(g) = self.s.plan_to_restore.take() {
            sysinfo::set_power_plan(&g);
            self.save();
        }
    }

    fn refresh_backups(&mut self) {
        self.backups = self.rt.as_ref().map(backup::list).unwrap_or_default();
    }

    fn recheck(&mut self, ctx: &egui::Context) {
        tasks::start_checks(ctx, self.checks.clone(), self.checks_busy.clone(), self.rt.clone(), self.s.game_dir.clone(), self.s.clone(), self.pc.gpus.clone());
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
                    self.upd.check(ctx, self.channel(), self.rt.clone());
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
            Fix::EnableHags => {
                self.job_label = Some("Ligando o agendamento de GPU…");
                tasks::enable_hags(ctx, self.job.clone());
                self.toast("Confirme o pedido de administrador do Windows.", GOLD);
            }
            Fix::EnableGameMode => match sysinfo::enable_game_mode() {
                Ok(()) => {
                    self.pc.game_mode = Some(true);
                    self.toast("Modo de Jogo ligado.", OK);
                }
                Err(e) => self.info("Não foi possível ligar", e, ERR),
            },
            Fix::DefenderExclude => {
                if let Some(rt) = &self.rt {
                    self.job_label = Some("Configurando o Windows Defender…");
                    tasks::defender_exclude(ctx, rt.cache().join("pipelines"), self.job.clone());
                    self.toast("Confirme o pedido de administrador do Windows.", GOLD);
                }
            }
        }
    }

    // ------------------------------------------------------------ jogar

    fn try_play(&mut self, ctx: &egui::Context) {
        if self.rt.is_none() {
            self.info("Falta o LarpCity", "Baixe o LarpCity na aba Atualizações ou indique a pasta Larp em Ajustes.", ERR);
            return;
        }
        if self.s.game_dir.is_none() {
            self.info("Falta a pasta do jogo", "Clique em 'Procurar no PC' para o launcher achar o jogo sozinho.", ERR);
            return;
        }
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
        let extra = if self.s.optimize { self.profile().env() } else { Vec::new() };
        let plan = launch::plan(&rt, &game, &self.s, self.console(), &extra, self.stream_budget());
        let log = rt.logs().join("vilauncher-ultimo.log");
        match launch::spawn(&plan, &log) {
            Ok(child) => {
                self.game = Some(Game::start(ctx, child, log));
                self.power_boost_on();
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
                    self.toast(format!("Busca concluída: {} jogo(s) e {} LarpCity encontrados.", games.len(), runtimes.len()), OK);
                }
                if self.rt.is_some() && !self.upd.busy() && matches!(self.upd.get(), Upd::NotInstalled(..)) {
                    self.upd.check(ctx, self.channel(), self.rt.clone());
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
                self.toast(format!("LarpCity {} instalado!", rel.tag_name), OK);
            }
            Upd::Error(_) => self.upd_handled = true,
            _ => {}
        }

        // correcoes / exportar logs
        let job = self.job.lock().unwrap().take();
        if let Some(r) = job {
            self.job_label = None;
            self.refresh_backups();
            self.shortcuts_ok = winutil::shortcuts_exist();
            self.pc = sysinfo::detect();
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
            } else if g.phase != launch::ShaderPhase::Ready && g.last_poll.elapsed() > Duration::from_secs(1) {
                g.last_poll = Instant::now();
                if let Some(rt) = &self.rt {
                    let pl = rt.play_log();
                    if g.fresh(&pl) {
                        if let Some(lines) = tail_lines(&pl, 2000) {
                            g.phase = launch::shader_phase(&lines);
                        }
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
            self.power_boost_off();
            match code {
                Some(0) => self.toast("Jogo fechado.", MUTED),
                None => self.toast("Jogo encerrado.", MUTED),
                Some(c) => {
                    let mut log = play.as_deref().and_then(|p| tail_lines(p, 60)).unwrap_or_default();
                    if log.is_empty() || ran < Duration::from_secs(8) {
                        log.extend(tail_lines(&launcher_log, 40).unwrap_or_default());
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

        match self.selfupd.get() {
            SelfUpd::Checking | SelfUpd::Downloading => ctx.request_repaint_after(Duration::from_millis(150)),
            SelfUpd::Installed(exe) => {
                *self.selfupd.state.lock().unwrap() = SelfUpd::Idle;
                if self.game.is_some() {
                    self.toast("VILAUNCHER atualizado: a nova versão abre na próxima vez.", OK);
                } else if std::process::Command::new(&exe).arg("--depois-de-atualizar").spawn().is_ok() {
                    self.save();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    self.toast("VILAUNCHER atualizado: abra de novo para usar a nova versão.", OK);
                }
            }
            _ => {}
        }
        if self.last_tab != Some(self.tab) {
            self.last_tab = Some(self.tab);
            if self.tab == Tab::Settings {
                self.refresh_backups();
                self.mods = self.rt.as_ref().map(mods::list).unwrap_or_default();
            }
        }

        if let Some((_, _, t)) = &self.toast {
            if t.elapsed() > Duration::from_secs(5) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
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
            card(ui, Some("LARPCITY"), |ui| {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Error);
                    ui.label("O LarpCity (que roda o jogo no PC) não está instalado.");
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
        let rec = if self.s.optimize { self.profile().console } else { Console::recommended(gb) };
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
                    if gb > 0 {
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
        if self.game.is_none() {
            ui.label(RichText::new("Na 1ª vez o LarpCity compila os shaders: pode levar alguns minutos, e os controles só respondem quando o contador chega a 100%.").size(12.0).color(MUTED));
        }
    }

    /// Botao JOGAR, sempre visivel embaixo da coluna.
    fn play_area(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let running = self.game.is_some();
        let (label, sub) = match &self.game {
            Some(g) => {
                let secs = g.started.elapsed().as_secs();
                let sub = match g.phase {
                    launch::ShaderPhase::Ready => "Shaders prontos. Bom jogo!".to_string(),
                    launch::ShaderPhase::Queued(n) => format!("Preparando {} shaders: o controle libera em 100%  ·  {}:{:02}", fmt_thousands(n), secs / 60, secs % 60),
                    launch::ShaderPhase::Starting => format!("Iniciando…  ·  {}:{:02}", secs / 60, secs % 60),
                };
                ("JOGO ABERTO".to_string(), sub)
            }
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
                    if ui.small_button("Parar").clicked() {
                        st.cancel.store(true, Ordering::Relaxed);
                    }
                });
                let cur = st.current.lock().map(|c| c.clone()).unwrap_or_default();
                ui.add(egui::Label::new(RichText::new(cur).size(11.5).color(MUTED)).truncate());
            }
            for g in &games {
                let selected = self.s.game_dir.as_ref() == Some(g);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("JOGO").font(bold(11.0)).color(PINK));
                    ui.add(egui::Label::new(RichText::new(g.display().to_string()).size(13.0)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if selected {
                            ui.label(RichText::new("em uso").color(OK).size(12.5));
                        } else if ui.small_button("Usar").clicked() {
                            self.set_game(&ctx, g.clone());
                        }
                    });
                });
            }
            for r in &runtimes {
                let selected = self.rt.as_ref().is_some_and(|x| &x.root == r);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("LARP").font(bold(11.0)).color(TEAL));
                    ui.add(egui::Label::new(RichText::new(r.display().to_string()).size(13.0)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if selected {
                            ui.label(RichText::new("em uso").color(OK).size(12.5));
                        } else if ui.small_button("Usar").clicked() {
                            self.set_runtime(&ctx, r.clone());
                        }
                    });
                });
            }
        });
    }

    fn tab_perf(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pc = self.pc.clone();
        card(ui, Some("SEU PC"), |ui| {
            egui::Grid::new("pc").num_columns(2).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                let row = |ui: &mut Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).color(MUTED));
                    ui.add(egui::Label::new(RichText::new(v).size(14.0)).truncate());
                    ui.end_row();
                };
                match pc.gpu() {
                    Some(g) => row(ui, "Placa de vídeo", format!("{}  ·  {} GB", g.name, g.vram_gb())),
                    None => row(ui, "Placa de vídeo", "não identificada".into()),
                }
                if let Some(g) = pc.gpu() {
                    row(ui, "Geração", optimize::generation(&g.name).label().to_string());
                }
                let cpu = if pc.cpu.is_empty() { "—".to_string() } else { pc.cpu.clone() };
                row(ui, "Processador", format!("{cpu}  ·  {} threads", pc.threads));
                row(ui, "Memória", if pc.ram_gb > 0 { format!("{} GB", pc.ram_gb) } else { "—".into() });
                row(ui, "Monitor", pc.display.as_ref().map(|d| format!("{}x{} a {} Hz", d.width, d.height, d.hz)).unwrap_or("—".into()));
                if pc.laptop {
                    row(ui, "Notebook", if pc.on_battery { "na bateria".into() } else { "na tomada".into() });
                }
            });
        });

        card(ui, Some("OTIMIZAÇÃO AUTOMÁTICA"), |ui| {
            if toggle(ui, &mut self.s.optimize, "Ajustar o jogo pelo meu PC").changed() {
                self.save();
            }
            if self.s.optimize {
                let mut g = self.s.goal;
                if segmented(ui, &mut g, &[(Goal::Fps, "Mais FPS", Some("Imagem um pouco mais suave, jogo mais fluido")), (Goal::Balanced, "Equilibrado", None), (Goal::Quality, "Mais qualidade", Some("Imagem mais nítida, menos FPS"))]) {
                    self.s.goal = g;
                    self.save();
                }
                ui.label(RichText::new("Estas opções valem sobre o menu F10 do jogo. Para ajustar tudo pelo F10, desligue a otimização.").size(12.0).color(MUTED));
            } else {
                ui.label(RichText::new("Desligado: o jogo usa o que estiver no menu F10.").size(12.5).color(MUTED));
            }
        });

        if self.s.optimize {
            let p = self.profile();
            card(ui, Some("O QUE VAI SER USADO"), |ui| {
                let row = |ui: &mut Ui, label: &str, value: &str, why: &str| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).font(bold(14.0)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            chip(ui, value, TEAL);
                        });
                    });
                    ui.label(RichText::new(why).size(12.0).color(MUTED));
                    ui.add_space(2.0);
                };
                let console_why = if self.s.console.is_some() { "Escolhido por você na aba Jogar." } else { "Pela quantidade de VRAM da placa." };
                row(ui, "Perfil", self.console().label(), console_why);
                match self.stream_budget() {
                    Some(mb) => row(ui, "Limite de streaming", &format!("{mb} MB"), if self.s.stream_budget.is_some() { "Escolhido por você em Ajustes." } else { "Evita encher a VRAM ao andar pelo mapa." }),
                    None => row(ui, "Limite de streaming", "Automático", "Placa com VRAM de sobra."),
                }
                for t in &p.tweaks {
                    row(ui, t.label, &t.shown, &t.why);
                }
            });
            if !p.notes.is_empty() {
                card(ui, Some("DICAS PARA O SEU PC"), |ui| {
                    let w = ui.available_width() - 36.0;
                    for n in &p.notes {
                        ui.horizontal_top(|ui| {
                            status_dot(ui, Level::Warn);
                            ui.vertical(|ui| {
                                ui.set_max_width(w);
                                ui.label(RichText::new(n).size(13.0));
                            });
                        });
                    }
                });
            }
        }

        card(ui, Some("WINDOWS"), |ui| {
            let mut fix = None;
            let w = ui.available_width() - 36.0;
            for c in validate::system_checks(&pc) {
                ui.horizontal_top(|ui| {
                    status_dot(ui, c.level);
                    ui.vertical(|ui| {
                        ui.set_max_width(w);
                        ui.label(RichText::new(&c.title).font(bold(14.0)));
                        ui.label(RichText::new(&c.detail).size(12.5).color(MUTED));
                        if let Some(f) = &c.fix {
                            let show = c.level >= Level::Warn || (c.fix == Some(Fix::DefenderExclude) && self.rt.is_some());
                            if show && button(ui, &f.label()).clicked() {
                                fix = Some(f.clone());
                            }
                        }
                    });
                });
            }
            ui.separator();
            ui.add_enabled_ui(pc.fast_plan.is_some(), |ui| {
                if toggle(ui, &mut self.s.power_boost, "Plano de energia \"Alto desempenho\" enquanto joga").changed() {
                    self.save();
                }
            });
            let txt = match (&pc.fast_plan, &pc.power_plan) {
                (None, _) => "Este PC não tem o plano Alto desempenho (comum em notebooks novos); o Windows já ajusta sozinho.".to_string(),
                (Some(_), Some(p)) => format!("Volta para \"{}\" quando o jogo fecha.", p.name),
                (Some(_), None) => "Volta para o plano anterior quando o jogo fecha.".to_string(),
            };
            ui.label(RichText::new(txt).size(12.0).color(MUTED));
            if let Some(f) = fix {
                self.apply_fix(&ctx, f);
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
                    let c = if checks.iter().any(|c| c.level == Level::Error) { ERR } else { WARN };
                    ui.label(RichText::new(format!("{problems} ponto(s) para resolver")).font(bold(18.0)).color(c));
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
                    let w = ui.available_width() - 36.0;
                    ui.horizontal_top(|ui| {
                        status_dot(ui, c.level);
                        ui.vertical(|ui| {
                            ui.set_max_width(w);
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
        card(ui, Some("CANAL"), |ui| {
            let mut ch = self.channel();
            if segmented(ui, &mut ch, &[(Channel::Nvidia, Channel::Nvidia.label(), None), (Channel::Amd, Channel::Amd.label(), Some("Versão com correções para placas Radeon"))]) && !self.upd.busy() {
                self.s.channel = Some(ch);
                self.save();
                self.upd.check(&ctx, ch, self.rt.clone());
                self.upd_handled = false;
            }
        });
        let show_source = matches!(state, Upd::UpToDate(_) | Upd::Available(..) | Upd::NotInstalled(..));
        card(ui, Some("LARPCITY"), |ui| match state {
            Upd::Idle => {
                ui.label("Clique para procurar a versão mais recente.");
                if accent_button(ui, "Verificar atualizações").clicked() {
                    self.upd.check(&ctx, self.channel(), self.rt.clone());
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
                        self.upd.check(&ctx, self.channel(), self.rt.clone());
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
                ui.label(RichText::new(format!("LarpCity {} — pacote completo", rel.tag_name)).font(bold(17.0)));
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
                            self.install_target = if Runtime::looks_valid(&p) || p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("larp")) { p } else { p.join("Larp") };
                        }
                    }
                });
                if button(ui, "Já tenho o LarpCity: escolher pasta").clicked() {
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
                    ui.label(RichText::new(format!("LarpCity {} instalado!", rel.tag_name)).font(bold(17.0)).color(OK));
                });
                if button(ui, "Ver notas da versão").clicked() {
                    winutil::open_url(&rel.html_url);
                }
            }
            Upd::Error(e) => {
                ui.label(RichText::new("Não foi possível atualizar").font(bold(16.0)).color(ERR));
                ui.label(RichText::new(e).size(13.0).color(MUTED));
                ui.horizontal(|ui| {
                    if accent_button(ui, "Tentar de novo").clicked() {
                        self.upd.check(&ctx, self.channel(), self.rt.clone());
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
            ui.label(RichText::new("Downloads só do GitHub oficial do LarpCity (ou do espelho dele no Codeberg), e só instalados se o SHA-256 bater com o publicado na release. Os saves são copiados antes de cada atualização.").size(12.0).color(MUTED));
        });
    }

    fn tab_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let gb = self.vram_gb();
        card(ui, Some("DESEMPENHO"), |ui| {
            ui.horizontal(|ui| {
                ui.label("Orçamento de streaming");
                let text = self.s.stream_budget.map(|v| format!("{v} MB")).unwrap_or("Automático".into());
                ui.spacing_mut().combo_width = 140.0;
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
            if self.s.stream_budget.is_none() {
                let eff = self.stream_budget().map(|v| format!("{v} MB")).unwrap_or("o padrão do LarpCity".into());
                ui.label(RichText::new(format!("Automático agora usa {eff} (aba Desempenho).")).size(12.5).color(TEAL));
            }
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
                                    if ui.small_button("Restaurar").clicked() {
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

        card(ui, Some("MODS"), |ui| match self.rt.clone() {
            None => {
                ui.label(RichText::new("Configure o LarpCity primeiro.").color(MUTED));
            }
            Some(rt) => {
                if toggle(ui, &mut self.s.no_mods, "Não carregar nenhum mod").changed() {
                    self.save();
                }
                if self.mods.is_empty() {
                    ui.label(RichText::new("Nenhum mod. Coloque arquivos .dll ou .asi na pasta mods.").size(12.5).color(MUTED));
                }
                let mut toggled = None;
                for m in &self.mods {
                    ui.horizontal(|ui| {
                        let mut on = m.enabled;
                        if toggle(ui, &mut on, &m.name).changed() {
                            toggled = Some((m.clone(), on));
                        }
                        ui.label(RichText::new(human_bytes(m.bytes)).size(12.0).color(MUTED));
                    });
                }
                if let Some((m, on)) = toggled {
                    if self.game.is_some() {
                        self.info("Feche o jogo", "Os mods só podem ser ligados ou desligados com o jogo fechado.", WARN);
                    } else if let Err(e) = mods::set_enabled(&m, on) {
                        self.info("Não foi possível mudar o mod", e, ERR);
                    }
                    self.mods = mods::list(&rt);
                }
                ui.horizontal(|ui| {
                    if button(ui, "Abrir pasta mods").clicked() {
                        let _ = std::fs::create_dir_all(mods::dir(&rt));
                        winutil::open_path(&mods::dir(&rt));
                    }
                    if button(ui, "Atualizar lista").clicked() {
                        self.mods = mods::list(&rt);
                    }
                });
                ui.label(RichText::new("Desligar só renomeia o arquivo (.desligado): nada é apagado.").size(12.0).color(MUTED));
            }
        });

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
                    ui.add(egui::Label::new(RichText::new(format!("LarpCity: {}", rt.root.display())).size(13.0)).truncate());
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
                    ui.label(RichText::new("LarpCity não configurado.").color(MUTED));
                    if button(ui, "Escolher pasta Larp…").clicked() {
                        self.apply_fix(&ctx, Fix::ChooseRuntime);
                    }
                }
            }
        });

        card(ui, Some("SOBRE"), |ui| {
            ui.label(RichText::new(format!("VILAUNCHER {}", env!("CARGO_PKG_VERSION"))).font(bold(15.0)));
            if toggle(ui, &mut self.s.self_update, "Procurar novas versões do VILAUNCHER ao abrir").changed() {
                self.save();
            }
            ui.horizontal(|ui| match self.selfupd.get() {
                SelfUpd::Checking => {
                    ui.add(egui::Spinner::new().color(PINK));
                    ui.label("Procurando…");
                }
                SelfUpd::Available(r, a) => {
                    if accent_button(ui, &format!("Atualizar para {}", r.tag_name)).clicked() {
                        self.modal = Some(Modal::ConfirmSelfUpdate(r, a));
                    }
                }
                SelfUpd::Downloading => {
                    let d = self.selfupd.progress.done.load(Ordering::Relaxed);
                    let t = self.selfupd.progress.total.load(Ordering::Relaxed).max(1);
                    ui.add(egui::ProgressBar::new(d as f32 / t as f32).fill(PINK).desired_width(260.0));
                }
                other => {
                    if button(ui, "Procurar atualização").clicked() {
                        self.selfupd.check(&ctx);
                    }
                    match other {
                        SelfUpd::UpToDate => {
                            ui.label(RichText::new("Você está na versão mais nova.").size(12.5).color(OK));
                        }
                        SelfUpd::Error(e) => {
                            ui.label(RichText::new(e.lines().next().unwrap_or("")).size(12.0).color(WARN));
                        }
                        _ => {}
                    }
                }
            });
            if ui.link("github.com/felipeandrade08/vilauncher").clicked() {
                winutil::open_url(vilauncher_core::selfupdate::PAGE);
            }
            ui.label(RichText::new("Launcher para o LarpCity. Não contém nem baixa arquivos do jogo: use a sua própria cópia.").size(12.5).color(MUTED));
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
        egui::Modal::new(egui::Id::new("modal"))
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
                    Modal::ConfirmSelfUpdate(r, a) => {
                        ui.label(RichText::new(format!("Atualizar o VILAUNCHER para {}?", r.tag_name)).font(bold(20.0)));
                        let notes: String = r.body().lines().filter(|l| !l.trim().is_empty()).take(8).collect::<Vec<_>>().join("\n");
                        if !notes.is_empty() {
                            ui.label(RichText::new(notes).size(12.5).color(MUTED));
                        }
                        ui.label(format!("O launcher baixa {} do seu repositório, confere o SHA-256 e reabre sozinho.", human_bytes(a.size)));
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Atualizar e reabrir").clicked() {
                                keep = false;
                                let (r, a) = (r.clone(), a.clone());
                                action = Some(Box::new(move |app, c| app.selfupd.install(c, r, a)));
                            }
                            if button(ui, "Depois").clicked() {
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
                                let txt = format!("{}\n{}\ncódigo: {:?}\n\n{}", d.title, d.message, code, log.join("\n"));
                                ui.ctx().copy_text(txt);
                            }
                            if button(ui, "Fechar").clicked() {
                                keep = false;
                            }
                        });
                    }
                }
            });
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
            Tab::Perf => validate::system_checks(&self.pc).iter().any(|c| c.level == Level::Warn).then_some(WARN),
            _ => None,
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (t, label) in [(Tab::Play, "JOGAR"), (Tab::Perf, "DESEMPENHO"), (Tab::Check, "VERIFICAR"), (Tab::Update, "ATUALIZAR"), (Tab::Settings, "AJUSTES")] {
                let sel = self.tab == t;
                let text = RichText::new(label).font(bold(12.5)).extra_letter_spacing(0.5).color(if sel { Color32::WHITE } else { MUTED });
                let b = egui::Button::new(text)
                    .corner_radius(CornerRadius::same(18))
                    .min_size(vec2(0.0, 32.0))
                    .fill(if sel { PINK.gamma_multiply(0.85) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 10) })
                    .stroke(if sel { Stroke::new(1.0, GOLD.gamma_multiply(0.7)) } else { Stroke::NONE });
                let r = ui.add(b);
                if let Some(c) = self.badge(t) {
                    ui.painter().circle_filled(r.rect.right_top() + vec2(-6.0, 6.0), 5.0, c);
                }
                if r.clicked() {
                    self.tab = t;
                }
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(g) = self.pc.gpu() {
                chip(ui, &format!("{}  ·  {} GB", g.name, g.vram_gb()), LAVENDER);
            }
            if let SelfUpd::Available(r, a) = self.selfupd.get() {
                if chip(ui, &format!("VILAUNCHER {} disponível", r.tag_name), PINK).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.modal = Some(Modal::ConfirmSelfUpdate(r, a));
                }
            }
            match self.upd.get() {
                Upd::UpToDate(r) => {
                    chip(ui, &format!("LarpCity {}", r.tag_name), OK);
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

/// 95120 -> "95.120"
fn fmt_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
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
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.0);
                match self.tab {
                    Tab::Play => self.tab_play(ui),
                    Tab::Perf => self.tab_perf(ui),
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

        if let Some((msg, color, _)) = &self.toast {
            let galley = painter.layout(msg.clone(), egui::FontId::proportional(15.0), TEXT, 520.0);
            let size = galley.size() + vec2(36.0, 22.0);
            let r = Rect::from_center_size(pos2(screen.center().x + screen.width() * 0.2, screen.bottom() - 80.0), size);
            painter.rect_filled(r, CornerRadius::same(14), Color32::from_rgba_unmultiplied(24, 12, 44, 240));
            painter.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.5, *color), egui::StrokeKind::Inside);
            painter.galley(r.min + vec2(18.0, 11.0), galley, TEXT);
        }

        self.show_modal(&ctx);
    }
}
