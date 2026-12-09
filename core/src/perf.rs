//! Desempenho de cada sessao: le o `play.log` do LarpCity enquanto o jogo
//! roda e junta com o monitor do sistema ([`crate::sysmon`]) num resumo, que
//! fica num historico por configuracao de graficos.
//!
//! Linhas que o LarpCity grava a cada 5 segundos (crates/larp-gpu/src/host.rs):
//! `87.3 fps, 11.5 ms/frame (... 9.8 ms on the GPU; ...), ...; the card about 97% busy`
//! `  card memory, the system's count: the card's own in use 9123 MB of a budget of 11800 MB, ...`

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sysmon::SysSample;

/// O que uma linha do play.log informa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LogSample {
    /// Media dos ultimos 5 segundos.
    Frames { fps: f32, ms: f32, gpu_ms: Option<f32>, busy: Option<f32> },
    /// Memoria da placa, pela contagem do Windows.
    CardMemory { used_mb: u32, budget_mb: u32 },
    /// Os shaders terminaram de compilar: dali em diante o FPS vale.
    ShadersReady,
}

fn number_before(s: &str, end: usize) -> Option<f32> {
    let head = &s[..end];
    let start = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    head[start..].parse().ok()
}

fn number_after(s: &str, start: usize) -> Option<f32> {
    let tail = s[start..].trim_start();
    let end = tail.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(tail.len());
    tail[..end].parse().ok()
}

pub fn parse_line(line: &str) -> Option<LogSample> {
    if line.contains(crate::launch::SHADERS_READY) {
        return Some(LogSample::ShadersReady);
    }
    if let Some(i) = line.find(" fps, ")
        && let Some(j) = line.find(" ms/frame")
    {
        let fps = number_before(line, i)?;
        let ms = number_before(line, j)?;
        let gpu_ms = line.find(" ms on the GPU").and_then(|k| number_before(line, k));
        let busy = line.find("the card about ").and_then(|k| number_after(line, k + "the card about ".len()));
        return Some(LogSample::Frames { fps, ms, gpu_ms, busy });
    }
    if line.contains("card memory, the system's count") {
        let a = "the card's own in use ";
        let b = " MB of a budget of ";
        let i = line.find(a)? + a.len();
        let used = number_after(line, i)?;
        let j = line[i..].find(b)? + i + b.len();
        let budget = number_after(line, j)?;
        return Some(LogSample::CardMemory { used_mb: used as u32, budget_mb: budget as u32 });
    }
    None
}

/// Le o play.log aos poucos (so o que foi escrito desde a ultima leitura).
#[derive(Debug)]
pub struct LogTail {
    path: PathBuf,
    pos: u64,
    rest: String,
    /// Comeco do arquivo da sessao anterior: se mudar, o LarpCity criou um log novo.
    head: Vec<u8>,
}

fn file_head(path: &Path) -> Vec<u8> {
    let mut buf = vec![0u8; 256];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
    buf.truncate(n);
    buf
}

impl LogTail {
    /// Comeca do fim do arquivo atual (o que ja estava la e de outra sessao).
    /// Se o LarpCity criar um log novo (o comeco do arquivo muda), le do inicio.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let pos = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let head = file_head(&path);
        Self { path, pos, rest: String::new(), head }
    }

    /// Le desde o comeco: para o log que acabou de ser criado para esta sessao.
    pub fn from_start(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), pos: 0, rest: String::new(), head: Vec::new() }
    }

    pub fn read(&mut self) -> Vec<LogSample> {
        let Ok(mut f) = std::fs::File::open(&self.path) else { return Vec::new() };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let head = file_head(&self.path);
        // o comeco de um arquivo que so cresce continua igual: se mudou, e outro arquivo
        if self.pos > 0 && (len < self.pos || !head.starts_with(&self.head)) {
            self.pos = 0;
            self.rest.clear();
        }
        self.head = head;
        if len == self.pos || f.seek(SeekFrom::Start(self.pos)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        // no maximo 4 MB por leitura: o log de uma sessao longa pode ser grande
        let _ = f.by_ref().take(4 << 20).read_to_end(&mut buf);
        self.pos += buf.len() as u64;
        self.rest.push_str(&String::from_utf8_lossy(&buf));
        let mut out = Vec::new();
        while let Some(nl) = self.rest.find('\n') {
            let line: String = self.rest.drain(..=nl).collect();
            if let Some(s) = parse_line(&line) {
                out.push(s);
            }
        }
        out
    }
}

/// O que esta acontecendo agora (para o painel ao vivo).
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub fps: Option<f32>,
    pub ms: Option<f32>,
    pub busy: Option<f32>,
    pub card_mb: Option<(u32, u32)>,
    pub shaders_ready: bool,
    pub sys: Option<SysSample>,
    /// Memoria do PC acima de `RAM_FULL` agora.
    pub ram_full: bool,
    /// Programas que mais usam memoria (lido so quando ela esta cheia).
    pub top: Vec<crate::sysmon::ProcMem>,
    /// FPS das ultimas medidas (uma a cada 5 s), para o grafico.
    pub series: Vec<f32>,
    /// Tempo por quadro das mesmas medidas, em ms.
    pub frame_ms: Vec<f32>,
}

/// Quantas medidas o grafico guarda (10 minutos).
pub const SERIES_KEEP: usize = 120;

/// Acima disto o Windows comeca a usar o disco no lugar da memoria e o jogo engasga.
pub const RAM_FULL: f64 = 0.90;

pub fn ram_full(used: u64, total: u64) -> bool {
    total > 0 && used as f64 / total as f64 >= RAM_FULL
}

/// Junta os numeros de uma sessao de jogo.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    pub live: Live,
    fps: Vec<f32>,
    busy: Vec<f32>,
    card_peak_mb: u32,
    card_budget_mb: u32,
    gpu_temp: Vec<f32>,
    gpu_util: Vec<f32>,
    gpu_power: Vec<f32>,
    gpu_vram_peak: u64,
    cpu: Vec<f32>,
    ram_peak: u64,
    ram_total: u64,
    seconds: f32,
    ram_full_secs: f32,
}

fn avg(v: &[f32]) -> Option<f32> {
    (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
}

fn max(v: &[f32]) -> Option<f32> {
    v.iter().copied().reduce(f32::max)
}

impl Recorder {
    pub fn log(&mut self, s: LogSample) {
        match s {
            LogSample::ShadersReady => self.live.shaders_ready = true,
            LogSample::Frames { fps, ms, busy, .. } => {
                self.live.fps = Some(fps);
                self.live.ms = Some(ms);
                for (v, x) in [(&mut self.live.series, fps), (&mut self.live.frame_ms, ms)] {
                    v.push(x);
                    if v.len() > SERIES_KEEP {
                        v.remove(0);
                    }
                }
                self.live.busy = busy;
                // so conta depois dos shaders: antes o jogo esta compilando e o FPS nao diz nada
                if self.live.shaders_ready && fps > 0.0 {
                    self.fps.push(fps);
                    if let Some(b) = busy {
                        self.busy.push(b);
                    }
                }
            }
            LogSample::CardMemory { used_mb, budget_mb } => {
                self.live.card_mb = Some((used_mb, budget_mb));
                self.card_peak_mb = self.card_peak_mb.max(used_mb);
                self.card_budget_mb = budget_mb;
            }
        }
    }

    /// Uma amostra do sistema (a cada ~1 s).
    pub fn sys(&mut self, s: SysSample, dt: f32) {
        self.seconds += dt;
        if self.live.shaders_ready {
            if let Some(c) = s.cpu_pct {
                self.cpu.push(c);
            }
            self.ram_peak = self.ram_peak.max(s.ram_used);
            self.ram_total = s.ram_total;
            if let Some(g) = &s.gpu {
                if let Some(t) = g.temp_c {
                    self.gpu_temp.push(t as f32);
                }
                if let Some(u) = g.util_pct {
                    self.gpu_util.push(u as f32);
                }
                if let Some(w) = g.power_w {
                    self.gpu_power.push(w);
                }
                self.gpu_vram_peak = self.gpu_vram_peak.max(g.vram_used);
            }
        }
        self.live.ram_full = ram_full(s.ram_used, s.ram_total);
        if self.live.ram_full {
            self.ram_full_secs += dt;
        }
        self.live.sys = Some(s);
    }

    /// Resumo da sessao; `None` se o jogo nao chegou a rodar de verdade (menos de 3 medidas de FPS).
    pub fn finish(&self, config: String, picture: Vec<Option<String>>, gpu: String, when: String) -> Option<Session> {
        if self.fps.len() < 3 {
            return None;
        }
        let mut sorted = self.fps.clone();
        sorted.sort_by(f32::total_cmp);
        // pior 10% dos trechos de 5 s: mostra os engasgos melhor que o minimo isolado
        let low_n = (sorted.len() / 10).max(1);
        let low = sorted[..low_n].iter().sum::<f32>() / low_n as f32;
        Some(Session {
            when,
            config,
            picture: Some(picture),
            gpu,
            minutes: self.seconds / 60.0,
            fps_avg: avg(&self.fps).unwrap_or(0.0),
            fps_low: low,
            fps_max: max(&self.fps).unwrap_or(0.0),
            gpu_busy: avg(&self.busy).or(avg(&self.gpu_util)),
            gpu_temp_avg: avg(&self.gpu_temp),
            gpu_temp_max: max(&self.gpu_temp),
            gpu_power_avg: avg(&self.gpu_power),
            vram_peak_mb: if self.gpu_vram_peak > 0 { Some((self.gpu_vram_peak >> 20) as u32) } else { (self.card_peak_mb > 0).then_some(self.card_peak_mb) },
            vram_budget_mb: (self.card_budget_mb > 0).then_some(self.card_budget_mb),
            cpu_avg: avg(&self.cpu),
            ram_peak_mb: (self.ram_peak > 0).then_some((self.ram_peak >> 20) as u32),
            ram_total_mb: (self.ram_total > 0).then_some((self.ram_total >> 20) as u32),
            ram_full_min: (self.ram_full_secs >= 30.0).then_some(self.ram_full_secs / 60.0),
        })
    }
}

/// Resumo de uma sessao de jogo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub when: String,
    /// Resumo dos graficos (ex.: "DLSS Equilibrado · Geração 2x (FSR)").
    pub config: String,
    /// As opcoes exatas (na ordem de `graphics::ALL`), para reaplicar.
    pub picture: Option<Vec<Option<String>>>,
    pub gpu: String,
    pub minutes: f32,
    pub fps_avg: f32,
    /// Media dos piores 10% dos trechos de 5 s.
    pub fps_low: f32,
    pub fps_max: f32,
    pub gpu_busy: Option<f32>,
    pub gpu_temp_avg: Option<f32>,
    pub gpu_temp_max: Option<f32>,
    pub gpu_power_avg: Option<f32>,
    pub vram_peak_mb: Option<u32>,
    pub vram_budget_mb: Option<u32>,
    pub cpu_avg: Option<f32>,
    pub ram_peak_mb: Option<u32>,
    pub ram_total_mb: Option<u32>,
    /// Minutos com a memoria do PC acima de 90%.
    pub ram_full_min: Option<f32>,
}

/// Historico salvo em `perf-history.json` na pasta de configuracao.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub sessions: Vec<Session>,
}

/// Media por configuracao de graficos.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigStats {
    pub config: String,
    pub sessions: usize,
    pub minutes: f32,
    pub fps_avg: f32,
    pub fps_low: f32,
    pub gpu_temp_max: Option<f32>,
    /// Opcoes da sessao mais recente com essa configuracao.
    pub picture: Option<Vec<Option<String>>>,
}

impl Session {
    /// "2026-12-08_05-40-12" -> "08/12 05:40".
    pub fn when_short(&self) -> String {
        let w = &self.when;
        if w.len() >= 16 && w.as_bytes()[10] == b'_' {
            format!("{}/{} {}:{}", &w[8..10], &w[5..7], &w[11..13], &w[14..16])
        } else {
            w.clone()
        }
    }
}

impl History {
    pub const KEEP: usize = 60;

    pub fn path(dir: &Path) -> PathBuf {
        dir.join("perf-history.json")
    }

    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("perf-history.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        std::fs::rename(tmp, Self::path(dir))
    }

    pub fn push(&mut self, s: Session) {
        self.sessions.push(s);
        let extra = self.sessions.len().saturating_sub(Self::KEEP);
        self.sessions.drain(..extra);
    }

    pub fn last(&self) -> Option<&Session> {
        self.sessions.last()
    }

    /// Medias por configuracao (ponderadas pelo tempo jogado), melhor FPS primeiro.
    /// So conta sessoes da placa `gpu` (trocar de placa muda tudo).
    pub fn by_config(&self, gpu: &str) -> Vec<ConfigStats> {
        let mut out: Vec<ConfigStats> = Vec::new();
        for s in self.sessions.iter().filter(|s| s.gpu == gpu) {
            let w = s.minutes.max(0.1);
            match out.iter_mut().find(|c| c.config == s.config) {
                Some(c) => {
                    let total = c.minutes + w;
                    c.fps_avg = (c.fps_avg * c.minutes + s.fps_avg * w) / total;
                    c.fps_low = (c.fps_low * c.minutes + s.fps_low * w) / total;
                    c.minutes = total;
                    c.sessions += 1;
                    c.gpu_temp_max = match (c.gpu_temp_max, s.gpu_temp_max) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (a, b) => a.or(b),
                    };
                    if s.picture.is_some() {
                        c.picture = s.picture.clone();
                    }
                }
                None => out.push(ConfigStats {
                    config: s.config.clone(),
                    sessions: 1,
                    minutes: w,
                    fps_avg: s.fps_avg,
                    fps_low: s.fps_low,
                    gpu_temp_max: s.gpu_temp_max,
                    picture: s.picture.clone(),
                }),
            }
        }
        out.sort_by(|a, b| b.fps_avg.total_cmp(&a.fps_avg));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysmon::{GpuStats, SysSample};
    use std::io::Write;

    // formato real (crates/larp-gpu/src/host.rs), com o prefixo do tracing
    const FRAMES: &str = "2026-12-08T08:01:05.123Z  INFO larp_gpu::host: 87.3 fps, 11.5 ms/frame (1.2 ms preparing: copies 0.3 ms 4.1 MB; 9.8 ms on the GPU; 0.1 ms copying back 0.2 MB), 5321 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 12 indirect executions; the card about 97% busy";
    const MEMORY: &str = "2026-12-08T08:01:05.124Z  INFO larp_gpu::host:   card memory, the system's count: the card's own in use 9123 MB of a budget of 11800 MB, the PC's shared with the card in use 410 MB of 16300 MB";

    #[test]
    fn parses_larpcity_lines() {
        assert_eq!(parse_line(FRAMES), Some(LogSample::Frames { fps: 87.3, ms: 11.5, gpu_ms: Some(9.8), busy: Some(97.0) }));
        assert_eq!(parse_line(MEMORY), Some(LogSample::CardMemory { used_mb: 9123, budget_mb: 11800 }));
        let unknown = "12.0 fps, 83.3 ms/frame (...); the card's busy share unknown (no card clock)";
        assert!(matches!(parse_line(unknown), Some(LogSample::Frames { busy: None, .. })));
        assert_eq!(parse_line("pipelines: every queued one is made, the title gets its input"), Some(LogSample::ShadersReady));
        assert_eq!(parse_line("qualquer outra coisa"), None);
    }

    #[test]
    fn tail_reads_only_new_lines() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("play.log");
        std::fs::write(&p, format!("{FRAMES}\n")).unwrap();
        let mut t = LogTail::new(&p);
        assert!(t.read().is_empty(), "linha antiga de outra sessao");
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        write!(f, "{MEMORY}\n87.").unwrap();
        assert_eq!(t.read().len(), 1);
        writeln!(f, "0 fps, 11.4 ms/frame").unwrap();
        assert!(matches!(t.read()[..], [LogSample::Frames { fps, .. }] if fps == 87.0));
        // larp recria o arquivo numa sessao nova
        std::fs::write(&p, "pipelines: every queued one is made\n").unwrap();
        assert_eq!(t.read(), vec![LogSample::ShadersReady]);

        // log que nasce vazio e cresce: nada e lido duas vezes
        let q = dir.path().join("vilauncher-ultimo.log");
        std::fs::write(&q, "").unwrap();
        let mut t = LogTail::from_start(&q);
        assert!(t.read().is_empty());
        let mut f = std::fs::OpenOptions::new().append(true).open(&q).unwrap();
        writeln!(f, "build          Xbox Series master").unwrap();
        writeln!(f, "{FRAMES}").unwrap();
        assert_eq!(t.read().len(), 1);
        for _ in 0..5 {
            writeln!(f, "{}", "x".repeat(120)).unwrap();
        }
        writeln!(f, "pipelines: every queued one is made, the title gets its input").unwrap();
        assert_eq!(t.read(), vec![LogSample::ShadersReady]);
        assert!(t.read().is_empty());
        // arquivo novo ja maior que o antigo na primeira leitura: comeco diferente
        std::fs::write(&p, format!("{FRAMES}\n")).unwrap();
        let mut t = LogTail::new(&p);
        std::fs::write(&p, format!("2026 novo log\n{MEMORY}\n{MEMORY}\n{FRAMES}\n")).unwrap();
        assert_eq!(t.read().len(), 3);
    }

    fn sys(temp: u32) -> SysSample {
        SysSample {
            cpu_pct: Some(40.0),
            ram_used: 18 << 30,
            ram_total: 32 << 30,
            gpu: Some(GpuStats { name: "RTX".into(), util_pct: Some(98), temp_c: Some(temp), vram_used: 9 << 30, vram_total: 12 << 30, power_w: Some(280.0), clock_mhz: Some(1900), fan_pct: None }),
        }
    }

    #[test]
    fn session_ignores_shader_compilation() {
        let mut r = Recorder::default();
        r.log(LogSample::Frames { fps: 5.0, ms: 200.0, gpu_ms: None, busy: Some(100.0) });
        r.sys(sys(60), 1.0);
        assert!(r.finish("x".into(), vec![], "g".into(), "t".into()).is_none());
        r.log(LogSample::ShadersReady);
        for f in [60.0, 62.0, 58.0, 30.0, 61.0, 63.0, 60.0, 59.0, 62.0, 60.0] {
            r.log(LogSample::Frames { fps: f, ms: 1000.0 / f, gpu_ms: None, busy: Some(95.0) });
            r.sys(sys(70), 5.0);
        }
        r.sys(sys(78), 5.0);
        let s = r.finish("DLSS".into(), vec![Some("dlss".into())], "RTX 3070".into(), "2026-12-08_05-40-12".into()).unwrap();
        assert_eq!(s.when_short(), "08/12 05:40");
        assert!((s.fps_avg - 57.5).abs() < 0.01, "{}", s.fps_avg);
        assert_eq!(s.fps_low, 30.0);
        assert_eq!(s.fps_max, 63.0);
        assert_eq!(s.gpu_temp_max, Some(78.0));
        assert_eq!(s.vram_peak_mb, Some(9 * 1024));
        assert_eq!(s.ram_peak_mb, Some(18 * 1024));
        assert_eq!(s.gpu_busy, Some(95.0));
    }

    #[test]
    fn history_by_config() {
        let mk = |config: &str, fps: f32, min: f32| Session {
            when: "t".into(),
            config: config.into(),
            gpu: "RTX 3070".into(),
            minutes: min,
            fps_avg: fps,
            fps_low: fps - 10.0,
            fps_max: fps + 5.0,
            gpu_temp_max: Some(70.0),
            ..Default::default()
        };
        let mut h = History::default();
        h.push(mk("FSR", 70.0, 30.0));
        h.push(mk("DLSS", 90.0, 10.0));
        h.push(mk("DLSS", 80.0, 30.0));
        let mut other = mk("DLSS", 200.0, 60.0);
        other.gpu = "RTX 5090".into();
        h.push(other);
        let c = h.by_config("RTX 3070");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].config, "DLSS");
        assert!((c[0].fps_avg - 82.5).abs() < 0.01);
        assert_eq!(c[0].sessions, 2);
        for _ in 0..100 {
            h.push(mk("x", 1.0, 1.0));
        }
        assert_eq!(h.sessions.len(), History::KEEP);
        let dir = tempfile::tempdir().unwrap();
        h.save(dir.path()).unwrap();
        assert_eq!(History::load(dir.path()).sessions.len(), History::KEEP);
    }
}
