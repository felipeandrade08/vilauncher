//! Trabalhos em segundo plano (threads) para a janela nunca travar:
//! verificacao, atualizacao/instalacao, correcoes e o jogo rodando.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use vilauncher_core::gpu::{Gpu, Vendor};
use vilauncher_core::settings::{Channel, Flavor, Settings};
use vilauncher_core::backup::{self, Backup, Reason};
use vilauncher_core::update::{self, Asset, Kind, Progress, Release, Source};
use vilauncher_core::validate::{self, Check};
use vilauncher_core::{Runtime, winutil};

pub type Shared<T> = Arc<Mutex<T>>;

pub fn shared<T>(v: T) -> Shared<T> {
    Arc::new(Mutex::new(v))
}

fn spawn(ctx: &egui::Context, f: impl FnOnce() + Send + 'static) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        f();
        ctx.request_repaint();
    });
}

// ------------------------------------------------------------------ verificacao

/// Roda `larp.exe <args>` sem janela e devolve a saida (com limite de tempo).
pub fn larp_output(rt: &Runtime, args: &[&str], timeout: Duration) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(rt.larp_exe());
    cmd.args(args).current_dir(&rt.root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(winutil::CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = rx.recv_timeout(timeout).ok()?.ok()?;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Some(s)
}

/// As primeiras linhas de um arquivo (o comeco do log do jogo).
fn head_lines(path: &Path, max: u64) -> Option<Vec<String>> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(max).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).lines().map(|l| vilauncher_core::strip_ansi(l)).collect())
}

/// Marca de quando a correcao do shader heap rodou sem erro (e com quanto).
fn heap_marker_path(rt: &Runtime) -> PathBuf {
    rt.logs().join("vilauncher-shader-heap.txt")
}

fn heap_marker(rt: &Runtime) -> Option<(u32, std::time::SystemTime)> {
    let p = heap_marker_path(rt);
    let mb = std::fs::read_to_string(&p).ok()?.trim().parse().ok()?;
    Some((mb, std::fs::metadata(&p).and_then(|m| m.modified()).ok()?))
}

pub fn start_checks(ctx: &egui::Context, out: Shared<Option<Vec<Check>>>, busy: Shared<bool>, rt: Option<Runtime>, game: Option<PathBuf>, settings: Settings, gpus: Vec<Gpu>) {
    *busy.lock().unwrap() = true;
    spawn(ctx, move || {
        let mut checks = validate::runtime_checks(rt.as_ref());
        checks.extend(validate::game_checks(game.as_deref()));
        checks.extend(validate::saves_checks(rt.as_ref()));
        let valid_rt = rt.as_ref().filter(|r| r.larp_exe().is_file());
        let nv = match (gpus.first().map(|g| g.vendor), valid_rt) {
            (Some(Vendor::Nvidia), Some(r)) => {
                let status = larp_output(r, &["nv-profile"], Duration::from_secs(10)).and_then(|o| validate::parse_nv_profile(&o));
                // o jogo registra no comeco do log o shader heap que recebeu do driver: e o que vale
                let log = r.logs().join("vilauncher-ultimo.log");
                let game = head_lines(&log, 64 << 10).and_then(|l| validate::parse_game_heap(&l));
                let marker = heap_marker(r);
                let applied = marker.as_ref().map(|(mb, _)| *mb);
                let log_time = std::fs::metadata(&log).and_then(|m| m.modified()).ok();
                let newer = match (log_time, marker.map(|(_, t)| t)) {
                    (Some(l), Some(m)) => l > m,
                    (Some(_), None) => true,
                    _ => false,
                };
                validate::effective_heap(status, game, newer, applied)
            }
            _ => (None, validate::HeapSource::Driver),
        };
        let pref = valid_rt.and_then(|r| winutil::gpu_preference(&r.larp_exe()));
        checks.extend(validate::gpu_checks_from(&gpus, &settings, nv, pref));
        checks.extend(validate::graphics_checks(rt.as_ref(), &gpus, &settings));
        *out.lock().unwrap() = Some(checks);
        *busy.lock().unwrap() = false;
    });
}

// ------------------------------------------------------------------ atualizacao

#[derive(Clone, Default)]
pub enum Upd {
    #[default]
    Idle,
    Checking,
    UpToDate(Release),
    Available(Release, Asset),
    NotInstalled(Release, Asset),
    Downloading(Release),
    Installing(Release),
    Done(Release),
    Error(String),
}

pub struct Updater {
    pub state: Shared<Upd>,
    pub progress: Arc<Progress>,
    /// De onde veio a ultima lista de releases.
    pub source: Shared<Option<Source>>,
    /// Mensagem extra mostrada durante o download (ex.: trocou para o espelho).
    pub note: Shared<Option<String>>,
}

impl Default for Updater {
    fn default() -> Self {
        Self { state: shared(Upd::Idle), progress: Arc::new(Progress::default()), source: shared(None), note: shared(None) }
    }
}

impl Updater {
    pub fn get(&self) -> Upd {
        self.state.lock().unwrap().clone()
    }

    pub fn busy(&self) -> bool {
        matches!(self.get(), Upd::Checking | Upd::Downloading(_) | Upd::Installing(_))
    }

    /// Consulta as releases. Sem runtime instalado, procura o pacote FULL.
    pub fn check(&self, ctx: &egui::Context, channel: Channel, test_builds: bool, flavor: Flavor, rt: Option<Runtime>) {
        let state = self.state.clone();
        let source = self.source.clone();
        *state.lock().unwrap() = Upd::Checking;
        spawn(ctx, move || {
            let installed = rt.as_ref().map(|r| r.larp_exe()).filter(|p| p.is_file());
            if flavor == Flavor::LarpAmd {
                // larp-amd: so a release "Latest" do autor, sempre o pacote completo
                let new = match update::fetch_larp_amd() {
                    Err(e) => Upd::Error(e),
                    Ok((rel, asset)) => {
                        *source.lock().unwrap() = Some(Source::GitHub);
                        match installed {
                            None => Upd::NotInstalled(rel, asset),
                            Some(exe) => {
                                let hash = update::sha256_file(&exe).unwrap_or_default();
                                if rel.mentions_hash(&hash) { Upd::UpToDate(rel) } else { Upd::Available(rel, asset) }
                            }
                        }
                    }
                };
                *state.lock().unwrap() = new;
                return;
            }
            let kind = if installed.is_some() { Kind::Update } else { Kind::Full };
            let new = match update::fetch_releases() {
                Err(e) => Upd::Error(e),
                Ok((list, src)) => {
                    *source.lock().unwrap() = Some(src);
                    match update::pick(&list, channel, kind, test_builds) {
                        None => Upd::Error(format!("Nenhuma release do canal {} encontrada.", channel.label())),
                        Some((rel, asset)) => match installed {
                            None => Upd::NotInstalled(rel, asset),
                            Some(exe) => {
                                let hash = update::sha256_file(&exe).unwrap_or_default();
                                if rel.mentions_hash(&hash) { Upd::UpToDate(rel) } else { Upd::Available(rel, asset) }
                            }
                        },
                    }
                }
            };
            *state.lock().unwrap() = new;
        });
    }

    /// Baixa, confere o SHA-256 e instala em `target`.
    /// `rt`: instalacao atual (para guardar os saves antes).
    pub fn install(&self, ctx: &egui::Context, rel: Release, asset: Asset, target: PathBuf, rt: Option<Runtime>) {
        let state = self.state.clone();
        let progress = self.progress.clone();
        let note = self.note.clone();
        *note.lock().unwrap() = None;
        progress.done.store(0, Ordering::Relaxed);
        progress.total.store(asset.size, Ordering::Relaxed);
        progress.cancel.store(false, Ordering::Relaxed);
        *state.lock().unwrap() = Upd::Downloading(rel.clone());
        spawn(ctx, move || {
            let tmp = std::env::temp_dir().join(format!("vilauncher-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp);
            let zip = tmp.join(&asset.name);
            let result = (|| -> Result<(), String> {
                if let Err(first) = update::download(&asset.browser_download_url, &zip, &progress) {
                    if progress.cancel.load(Ordering::Relaxed) {
                        return Err(first);
                    }
                    // tenta o mesmo arquivo no espelho; a conferencia continua sendo a da release original
                    let mirror = update::mirror_asset(&rel.tag_name, &asset.name)
                        .filter(|m| m.browser_download_url != asset.browser_download_url)
                        .ok_or(first.clone())?;
                    *note.lock().unwrap() = Some("O download principal falhou; baixando do espelho Codeberg.".into());
                    progress.done.store(0, Ordering::Relaxed);
                    update::download(&mirror.browser_download_url, &zip, &progress).map_err(|e| format!("{first}\n\nEspelho: {e}"))?;
                }
                *state.lock().unwrap() = Upd::Installing(rel.clone());
                if let Some(rt) = &rt {
                    backup::create(rt, Reason::Update, true, &winutil::local_stamp())?;
                }
                update::verify(&rel, &asset, &zip)?;
                update::install_zip(&zip, &target)?;
                Ok(())
            })();
            let _ = std::fs::remove_dir_all(&tmp);
            *state.lock().unwrap() = match result {
                Ok(()) => Upd::Done(rel),
                Err(e) => Upd::Error(e),
            };
        });
    }
}

// ------------------------------------------------------------------ jogo rodando

pub struct Game {
    pub child: Shared<Option<Child>>,
    pub exit: Shared<Option<Option<i32>>>,
    pub started: Instant,
    pub started_wall: SystemTime,
    pub shaders_ready: bool,
    pub last_poll: Instant,
    pub launcher_log: PathBuf,
}

impl Game {
    pub fn start(ctx: &egui::Context, child: Child, launcher_log: PathBuf) -> Self {
        let child = shared(Some(child));
        let exit: Shared<Option<Option<i32>>> = shared(None);
        let (c2, e2, ctx2) = (child.clone(), exit.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let status = {
                    let mut g = c2.lock().unwrap();
                    match g.as_mut() {
                        Some(ch) => ch.try_wait(),
                        None => break,
                    }
                };
                match status {
                    Ok(Some(st)) => {
                        *e2.lock().unwrap() = Some(st.code());
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(400)),
                    Err(_) => {
                        *e2.lock().unwrap() = Some(None);
                        break;
                    }
                }
            }
            ctx2.request_repaint();
        });
        Self {
            child,
            exit,
            started: Instant::now(),
            started_wall: SystemTime::now(),
            shaders_ready: false,
            last_poll: Instant::now(),
            launcher_log,
        }
    }

    pub fn finished(&self) -> Option<Option<i32>> {
        *self.exit.lock().unwrap()
    }

    pub fn kill(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }

    /// Um log so conta se foi escrito depois que este jogo abriu.
    pub fn fresh(&self, path: &std::path::Path) -> bool {
        std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|t| t >= self.started_wall)
    }
}

// ------------------------------------------------------------------ pre-carregamento

/// O larp.exe aberto so para compilar os shaders (`LARP_PRELOAD=1`): ele sai sozinho.
pub struct Preload {
    game: Game,
    pub progress: Shared<vilauncher_core::launch::PreloadProgress>,
    pub log: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Preload {
    pub fn start(ctx: &egui::Context, child: Child, log: PathBuf) -> Self {
        let game = Game::start(ctx, child, log.clone());
        let progress = shared(vilauncher_core::launch::PreloadProgress::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (p2, s2, l2, ctx2) = (progress.clone(), stop.clone(), log.clone(), ctx.clone());
        std::thread::spawn(move || {
            use std::io::{Read, Seek, SeekFrom};
            let mut pos = 0u64;
            let mut rest = String::new();
            while !s2.load(Ordering::Relaxed) {
                if let Ok(mut f) = std::fs::File::open(&l2)
                    && f.seek(SeekFrom::Start(pos)).is_ok()
                {
                    let mut buf = Vec::new();
                    if f.take(4 << 20).read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                        pos += buf.len() as u64;
                        rest.push_str(&String::from_utf8_lossy(&buf));
                        let mut pr = p2.lock().unwrap();
                        while let Some(i) = rest.find('\n') {
                            pr.line(&rest[..i]);
                            rest.drain(..=i);
                        }
                        drop(pr);
                        ctx2.request_repaint();
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Self { game, progress, log, stop }
    }

    pub fn finished(&self) -> Option<Option<i32>> {
        self.game.finished()
    }

    pub fn cancel(&self) {
        self.game.kill();
    }

    pub fn elapsed(&self) -> Duration {
        self.game.started.elapsed()
    }

    pub fn progress(&self) -> vilauncher_core::launch::PreloadProgress {
        self.progress.lock().unwrap().clone()
    }
}

impl Drop for Preload {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// ------------------------------------------------------------------ desempenho

/// Le o play.log e o sistema a cada segundo enquanto o jogo roda.
pub struct PerfWatch {
    pub rec: Shared<vilauncher_core::perf::Recorder>,
    /// Graficos e placa no momento em que o jogo abriu.
    pub config: String,
    pub picture: Vec<Option<String>>,
    pub gpu: String,
    stop: Arc<AtomicBool>,
}

impl PerfWatch {
    pub fn start(ctx: &egui::Context, play_log: PathBuf, gpu: String, config: String, picture: Vec<Option<String>>) -> Self {
        let rec = shared(vilauncher_core::perf::Recorder::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (rec2, stop2, ctx2, gpu2) = (rec.clone(), stop.clone(), ctx.clone(), gpu.clone());
        std::thread::spawn(move || {
            let mut tail = vilauncher_core::perf::LogTail::from_start(play_log);
            let mut mon = vilauncher_core::sysmon::Monitor::new(Some(&gpu2));
            let mut last = Instant::now();
            let mut top_at: Option<Instant> = None;
            mon.sample(); // base do processador
            while !stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1000));
                let s = mon.sample();
                let lines = tail.read();
                let dt = last.elapsed().as_secs_f32();
                last = Instant::now();
                {
                    let mut r = rec2.lock().unwrap();
                    for l in lines {
                        r.log(l);
                    }
                    r.sys(s, dt);
                    // com a memoria cheia, quem esta usando (a cada 10 s; so le)
                    if !r.live.ram_full {
                        r.live.top.clear();
                        top_at = None;
                    } else if top_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(10)) {
                        top_at = Some(Instant::now());
                        drop(r);
                        let top = vilauncher_core::sysmon::top_processes(5);
                        rec2.lock().unwrap().live.top = top;
                    }
                }
                ctx2.request_repaint();
            }
        });
        Self { rec, config, picture, gpu, stop }
    }

    pub fn live(&self) -> vilauncher_core::perf::Live {
        self.rec.lock().unwrap().live.clone()
    }

    /// Para de ler e devolve o resumo (se o jogo chegou a rodar).
    pub fn finish(self) -> Option<vilauncher_core::perf::Session> {
        self.stop.store(true, Ordering::Relaxed);
        // pega o que o larp escreveu no fim
        self.rec.lock().unwrap().finish(self.config.clone(), self.picture.clone(), self.gpu.clone(), winutil::local_stamp())
    }
}

// ------------------------------------------------------------------ correcoes

pub fn fix_nvidia(ctx: &egui::Context, rt: Runtime, mb: u32, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = winutil::run_elevated(&rt.larp_exe(), &format!("nv-profile --mb {mb}")).and_then(|code| {
            let status = larp_output(&rt, &["nv-profile"], Duration::from_secs(10)).unwrap_or_default();
            if code == 0 {
                let _ = std::fs::create_dir_all(rt.logs());
                let _ = std::fs::write(heap_marker_path(&rt), mb.to_string());
            }
            match validate::parse_nv_profile(&status) {
                Some(Some(set)) if set >= 1024 => Ok(format!("Shader heap configurado em {set} MiB.")),
                _ if code == 0 => Ok(format!("Shader heap de {mb} MiB aplicado. O jogo confirma no log quando abrir.")),
                _ => Err(format!("O larp.exe saiu com código {code}. {}", status.trim())),
            }
        });
        *result.lock().unwrap() = Some(r);
    });
}

pub fn zip_logs(ctx: &egui::Context, rt: Runtime, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = match larp_output(&rt, &["zip-logs"], Duration::from_secs(60)) {
            Some(out) => {
                let _ = std::fs::create_dir_all(rt.logs());
                winutil::open_path(&rt.logs());
                Ok(out.lines().last().unwrap_or("Logs exportados para a pasta logs.").to_string())
            }
            None => Err("O larp.exe não respondeu ao zip-logs.".into()),
        };
        *result.lock().unwrap() = Some(r);
    });
}

// ------------------------------------------------------------------ backups

pub fn backup_now(ctx: &egui::Context, rt: Runtime, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = match backup::create(&rt, Reason::Manual, false, &winutil::local_stamp()) {
            Ok(Some(b)) => Ok(format!("Backup feito: {} arquivo(s).", b.files)),
            Ok(None) => Err("Ainda não há saves para guardar. Eles aparecem depois que você salva no jogo.".into()),
            Err(e) => Err(e),
        };
        *result.lock().unwrap() = Some(r);
    });
}

pub fn restore(ctx: &egui::Context, rt: Runtime, b: Backup, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = backup::restore(&rt, &b, &winutil::local_stamp())
            .map(|_| format!("Saves de {} restaurados. Os anteriores ficaram guardados como backup.", b.when));
        *result.lock().unwrap() = Some(r);
    });
}

/// Instala o DLSSG for SM86 a partir do zip/pasta que o jogador baixou (pode ter centenas de MB).
pub fn install_sm86(ctx: &egui::Context, rt: Runtime, source: PathBuf, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = vilauncher_core::sm86::install(&rt, &source).map(|n| format!("DLSSG for SM86 instalado ({n} arquivos). Escolha a geração DLSS em Gráficos."));
        *result.lock().unwrap() = Some(r);
    });
}

pub fn make_shortcuts(ctx: &egui::Context, result: Shared<Option<Result<String, String>>>) {
    spawn(ctx, move || {
        let r = winutil::create_shortcuts().map(|_| "Atalhos criados na Área de Trabalho e no Menu Iniciar.".to_string());
        *result.lock().unwrap() = Some(r);
    });
}
