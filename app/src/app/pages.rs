//! O visual com menu lateral: a moldura (menu, cabecalho, barra de status)
//! e as paginas Inicio, Graficos, Controles, Desempenho, Mods, Verificacao
//! e Configuracoes.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2};
use vilauncher_core::launch;
use vilauncher_core::profiles;
use vilauncher_core::settings::{Flavor, Input, MOUSE_SENS_BASE, Prompts, VehicleCenter};
use vilauncher_core::shadercache;
use vilauncher_core::validate::{self, Fix, Level};
use vilauncher_core::{human_bytes, tail_lines, winutil};

use super::{App, Tab, minutes_label, session_card};
use crate::tasks;
use crate::theme::*;
use crate::widgets::*;

const SIDEBAR_W: f32 = 228.0;
const STATUS_H: f32 = 52.0;

/// Abas da pagina Configuracoes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SetTab {
    Folders,
    Updates,
    Look,
    Advanced,
    News,
    About,
}

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Graphics,
    Controls,
    Performance,
    Mods,
    Check,
    Settings,
}

const NAV: [(Tab, &str, Icon); 7] = [
    (Tab::Home, "Início", Icon::Home),
    (Tab::Graphics, "Gráficos", Icon::Graphics),
    (Tab::Controls, "Controles", Icon::Controls),
    (Tab::Performance, "Desempenho", Icon::Performance),
    (Tab::Mods, "Mods", Icon::Mods),
    (Tab::Check, "Verificação", Icon::Check),
    (Tab::Settings, "Configurações", Icon::Settings),
];

/// Icones de linha, desenhados na hora (a fonte nao tem simbolos).
fn icon(p: &egui::Painter, c: Pos2, kind: Icon, col: Color32) {
    let s = Stroke::new(1.7, col);
    let o = |x: f32, y: f32| c + vec2(x, y);
    match kind {
        Icon::Home => {
            p.line(vec![o(-8.0, -1.0), o(0.0, -8.0), o(8.0, -1.0)], s);
            p.line(vec![o(-6.0, -2.5), o(-6.0, 7.0), o(6.0, 7.0), o(6.0, -2.5)], s);
            p.line(vec![o(-2.0, 7.0), o(-2.0, 2.0), o(2.0, 2.0), o(2.0, 7.0)], s);
        }
        Icon::Graphics => {
            p.rect_stroke(Rect::from_center_size(o(0.0, -1.5), vec2(17.0, 11.5)), CornerRadius::same(2), s, egui::StrokeKind::Middle);
            p.line_segment([o(0.0, 4.5), o(0.0, 7.5)], s);
            p.line_segment([o(-4.5, 7.5), o(4.5, 7.5)], s);
        }
        Icon::Controls => {
            p.rect_stroke(Rect::from_center_size(c, vec2(18.0, 11.0)), CornerRadius::same(5), s, egui::StrokeKind::Middle);
            p.line_segment([o(-6.0, 0.0), o(-2.0, 0.0)], s);
            p.line_segment([o(-4.0, -2.0), o(-4.0, 2.0)], s);
            p.circle_filled(o(3.5, -1.5), 1.3, col);
            p.circle_filled(o(5.5, 1.5), 1.3, col);
        }
        Icon::Performance => {
            p.line(vec![o(-9.0, 1.0), o(-5.0, 1.0), o(-2.5, -6.0), o(1.0, 7.0), o(4.0, -2.0), o(5.5, 1.0), o(9.0, 1.0)], s);
        }
        Icon::Mods => {
            for (x, y) in [(-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0)] {
                p.rect_stroke(Rect::from_center_size(o(x, y), vec2(6.5, 6.5)), CornerRadius::same(1), s, egui::StrokeKind::Middle);
            }
            p.rect_filled(Rect::from_center_size(o(4.0, 4.0), vec2(6.5, 6.5)), CornerRadius::same(1), col);
        }
        Icon::Check => {
            p.line(vec![o(0.0, -8.5), o(7.0, -5.5), o(6.0, 2.5), o(0.0, 8.0), o(-6.0, 2.5), o(-7.0, -5.5), o(0.0, -8.5)], s);
            p.line(vec![o(-3.0, 0.0), o(-0.5, 2.5), o(3.5, -2.5)], s);
        }
        Icon::Settings => {
            p.circle_stroke(c, 3.0, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.6, c + d * 8.4], Stroke::new(2.4, col));
            }
            p.circle_stroke(c, 6.0, s);
        }
    }
}

/// Grafico de linha simples (sem eixo de tempo: as medidas sao a cada 5 s).
fn line_chart(ui: &mut Ui, values: &[f32], height: f32, color: Color32, unit: &str, guide: Option<(f32, &str)>) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), Color32::from_white_alpha(5));
    if values.len() < 2 {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, "Abra o jogo para ver o gráfico ao vivo", egui::FontId::proportional(13.0), MUTED);
        return;
    }
    let max = values.iter().copied().fold(0.0f32, f32::max).max(guide.map_or(0.0, |g| g.0)) * 1.15;
    let inner = rect.shrink2(vec2(10.0, 14.0));
    let x = |i: usize| inner.left() + inner.width() * i as f32 / (values.len() - 1) as f32;
    let y = |v: f32| inner.bottom() - inner.height() * (v / max.max(1.0)).clamp(0.0, 1.0);
    if let Some((g, label)) = guide {
        let gy = y(g);
        p.line_segment([pos2(inner.left(), gy), pos2(inner.right(), gy)], Stroke::new(1.0, GOLD.gamma_multiply(0.5)));
        p.text(pos2(inner.left() + 2.0, gy - 3.0), egui::Align2::LEFT_BOTTOM, label, bold(10.5), GOLD.gamma_multiply(0.85));
    }
    let pts: Vec<Pos2> = values.iter().enumerate().map(|(i, v)| pos2(x(i), y(*v))).collect();
    // area embaixo da linha
    let mut mesh = egui::Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, color.gamma_multiply(0.28));
        mesh.colored_vertex(pos2(pt.x, inner.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            let k = (i as u32) * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(mesh);
    p.line(pts.clone(), Stroke::new(2.0, color));
    if let (Some(last), Some(v)) = (pts.last(), values.last()) {
        p.circle_filled(*last, 3.5, color);
        p.text(*last + vec2(-6.0, -8.0), egui::Align2::RIGHT_BOTTOM, format!("{v:.0} {unit}"), bold(12.0), TEXT);
    }
}

/// Bloco de numero grande (Desempenho).
fn tile(ui: &mut Ui, label: &str, value: &str, sub: &str, color: Color32) {
    let w = ui.available_width();
    egui::Frame::new().fill(Color32::from_rgba_unmultiplied(20, 10, 40, 200)).stroke(Stroke::new(1.0, Color32::from_white_alpha(22))).corner_radius(CornerRadius::same(12)).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(w - 26.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(12.0).color(MUTED));
            ui.label(RichText::new(value).font(title_font(30.0)).color(color));
            ui.add(egui::Label::new(RichText::new(sub).size(11.5).color(MUTED)).truncate());
        });
    });
}

fn row(ui: &mut Ui, title: &str, sub: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() * 0.5).max(220.0));
            ui.label(RichText::new(title).font(bold(14.5)));
            if !sub.is_empty() {
                ui.label(RichText::new(sub).size(12.0).color(MUTED));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
    ui.add_space(8.0);
}

impl App {
    // ------------------------------------------------------------ moldura

    pub(super) fn shell(&mut self, ui: &mut Ui) {
        let screen = ui.max_rect();
        let painter = ui.painter().clone();
        // menu lateral
        let side = Rect::from_min_max(screen.min, pos2(screen.left() + SIDEBAR_W, screen.bottom()));
        painter.rect_filled(side, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(12, 6, 26, 228));
        painter.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, Color32::from_white_alpha(18)));
        // escurece o conteudo para leitura, deixando o fundo aparecer
        let content_bg = Rect::from_min_max(pos2(side.right(), screen.top()), screen.max);
        vgradient(&painter, content_bg, &[(0.0, Color32::from_rgba_unmultiplied(14, 7, 30, 150)), (1.0, Color32::from_rgba_unmultiplied(10, 5, 22, 215))]);

        ui.scope_builder(UiBuilder::new().max_rect(side), |ui| self.sidebar(ui));

        let status = Rect::from_min_max(pos2(side.right(), screen.bottom() - STATUS_H), screen.max);
        painter.rect_filled(status, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(10, 5, 22, 230));
        painter.line_segment([status.left_top(), status.right_top()], Stroke::new(1.0, Color32::from_white_alpha(16)));
        ui.scope_builder(UiBuilder::new().max_rect(status.shrink2(vec2(22.0, 9.0))), |ui| self.status_bar(ui));

        let content = Rect::from_min_max(pos2(side.right() + 34.0, screen.top() + 26.0), pos2(screen.right() - 30.0, status.top() - 8.0));
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            let (title, sub) = match self.tab {
                Tab::Home => ("Início", "Tudo para abrir o LarpCity bem configurado."),
                Tab::Graphics => ("Gráficos", "Perfis prontos, tela, upscaling, geração de quadros e a qualidade do jogo."),
                Tab::Controls => ("Controles", "Teclado e mouse, controle e DualSense."),
                Tab::Performance => ("Desempenho", "FPS, memória e placa em tempo real, histórico e diagnóstico."),
                Tab::Mods => ("Mods", "Mods da pasta mods e menus de mod."),
                Tab::Check => ("Verificação", "O que o launcher conferiu no PC, no jogo e no LarpCity."),
                Tab::Settings => ("Configurações", "Pastas, atualizações, aparência, opções avançadas, novidades e créditos."),
            };
            ui.label(RichText::new(title).font(title_font(40.0)).color(TEXT));
            ui.label(RichText::new(sub).size(14.0).color(MUTED));
            ui.add_space(10.0);
            if self.tab == Tab::Settings {
                ui.horizontal(|ui| {
                    for (t, l) in [
                        (SetTab::Folders, "Pastas"),
                        (SetTab::Updates, "Atualizações"),
                        (SetTab::Look, "Aparência"),
                        (SetTab::Advanced, "Avançado"),
                        (SetTab::News, "Novidades"),
                        (SetTab::About, "Sobre"),
                    ] {
                        let r = tab_button(ui, l, self.set_tab == t);
                        if t == SetTab::Updates && matches!(self.upd.get(), tasks::Upd::Available(..) | tasks::Upd::NotInstalled(..)) {
                            let p = r.rect.right_top() + vec2(-5.0, 5.0);
                            ui.painter().circle_filled(p, 6.0, Color32::from_rgb(16, 8, 32));
                            ui.painter().circle_filled(p, 4.0, GOLD);
                        }
                        if r.clicked() {
                            self.set_tab = t;
                        }
                    }
                });
                ui.add_space(6.0);
            }
            egui::ScrollArea::vertical().id_salt(("pagina", self.tab as u8, self.set_tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                match self.tab {
                    Tab::Home => self.page_home(ui),
                    Tab::Graphics => self.page_graphics(ui),
                    Tab::Controls => self.page_controls(ui),
                    Tab::Performance => self.page_performance(ui),
                    Tab::Mods => self.page_mods(ui),
                    Tab::Check => self.tab_check(ui),
                    Tab::Settings => self.page_settings(ui),
                }
                ui.add_space(10.0);
            });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let r = ui.max_rect();
        let p = ui.painter().clone();
        let t = gradient_text(&p, pos2(r.left() + 24.0, r.top() + 26.0), "VILAUNCHER", title_font(34.0), TITLE_STOPS);
        p.text(pos2(r.left() + 25.0, t.bottom() + 3.0), egui::Align2::LEFT_TOP, format!("Para o LarpCity  ·  v{}", env!("CARGO_PKG_VERSION")), egui::FontId::proportional(12.0), MUTED);

        let mut y = t.bottom() + 40.0;
        for (tab, label, ic) in NAV {
            let item = Rect::from_min_size(pos2(r.left() + 14.0, y), vec2(SIDEBAR_W - 28.0, 42.0));
            let resp = ui.interact(item, ui.scope_id().with(("nav", tab as u8)), egui::Sense::click());
            let on = self.tab == tab;
            if on {
                p.rect_filled(item, CornerRadius::same(12), Color32::from_rgba_unmultiplied(255, 62, 138, 34));
                hgradient(&p, Rect::from_min_size(item.min + vec2(0.0, 9.0), vec2(3.0, 24.0)), &[(0.0, PINK), (1.0, ORANGE)]);
            } else if resp.hovered() {
                p.rect_filled(item, CornerRadius::same(12), Color32::from_white_alpha(10));
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let col = if on { TEXT } else { MUTED };
            icon(&p, pos2(item.left() + 22.0, item.center().y), ic, if on { PINK } else { col });
            p.text(pos2(item.left() + 44.0, item.center().y), egui::Align2::LEFT_CENTER, label, if on { bold(15.0) } else { egui::FontId::proportional(15.0) }, col);
            if let Some(c) = self.nav_badge(tab) {
                let d = pos2(item.right() - 16.0, item.center().y);
                p.circle_filled(d, 4.5, c);
            }
            if resp.clicked() {
                self.tab = tab;
            }
            y += 46.0;
        }

        // atalho para jogar de qualquer pagina
        if self.tab != Tab::Home {
            let b = Rect::from_min_size(pos2(r.left() + 16.0, r.bottom() - 132.0), vec2(SIDEBAR_W - 32.0, 80.0));
            ui.scope_builder(UiBuilder::new().max_rect(b), |ui| {
                let running = self.game.is_some();
                let (txt, sub) = if running { ("JOGO ABERTO", "em outra janela".to_string()) } else { ("JOGAR", self.console().label().to_string()) };
                if play_button(ui, txt, &sub, !running).clicked() {
                    self.try_play(&ctx);
                }
            });
        }
        let larp = match self.upd.get() {
            tasks::Upd::UpToDate(r) | tasks::Upd::Available(r, _) if self.rt.is_some() => format!("{} instalado", self.s.flavor.label()).replace("instalado", &format!("· canal {}", r.tag_name)),
            _ => self.s.flavor.label().to_string(),
        };
        p.text(pos2(r.left() + 24.0, r.bottom() - 30.0), egui::Align2::LEFT_CENTER, larp, egui::FontId::proportional(11.5), MUTED.gamma_multiply(0.8));
    }

    fn nav_badge(&self, tab: Tab) -> Option<Color32> {
        match tab {
            Tab::Check => match validate::worst(&self.current_checks()) {
                Level::Error => Some(ERR),
                Level::Warn => Some(WARN),
                _ => None,
            },
            Tab::Settings => matches!(self.upd.get(), tasks::Upd::Available(..) | tasks::Upd::NotInstalled(..)).then_some(GOLD),
            _ => None,
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(g) = self.gpus.first() {
                let mut bits = vec![g.short_name()];
                if !g.integrated {
                    bits.push(g.vram_label());
                }
                if let Some(d) = &g.driver {
                    bits.push(format!("driver {d}"));
                }
                if let Some(os) = &self.hw.os {
                    bits.push(os.clone());
                }
                let col = if g.integrated { ERR } else { OK };
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, col);
                ui.add(egui::Label::new(RichText::new(bits.join("  ·  ")).size(12.5).color(MUTED)).truncate());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_button(ui, "Configurações").clicked() {
                    self.tab = Tab::Settings;
                }
                if let Some(rt) = self.rt.clone()
                    && small_button(ui, "Logs").clicked()
                {
                    let _ = std::fs::create_dir_all(rt.logs());
                    winutil::open_path(&rt.logs());
                }
                if let Some(g) = self.s.game_dir.clone()
                    && small_button(ui, "Pasta do jogo").clicked()
                {
                    winutil::open_path(&g);
                }
                if let tasks::Upd::Available(r, _) = self.upd.get()
                    && chip(ui, &format!("{} {} disponível", self.s.flavor.label(), r.tag_name), GOLD).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                {
                    self.tab = Tab::Settings;
                    self.set_tab = SetTab::Updates;
                }
            });
        });
    }

    // ------------------------------------------------------------ Inicio

    fn page_home(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        if w < 820.0 {
            self.home_left(ui);
            self.home_right(ui);
            return;
        }
        let lw = (w * 0.57).floor();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(lw);
                self.home_left(ui);
            });
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.set_width(w - lw - 14.0);
                self.home_right(ui);
            });
        });
    }

    fn home_left(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let checks = self.current_checks();
        let worst = validate::worst(&checks);
        let (pill, pill_col) = if self.s.game_dir.is_none() {
            ("Escolha a pasta do jogo", ERR)
        } else if self.rt.is_none() {
            ("Instale o LarpCity", ERR)
        } else if worst == Level::Error {
            ("Precisa de atenção", ERR)
        } else if worst == Level::Warn {
            ("Pronto, com avisos", WARN)
        } else {
            ("Tudo pronto", OK)
        };
        card(ui, None, |ui| {
            chip(ui, pill, pill_col);
            ui.add_space(4.0);
            let headline = if self.game.is_some() { "BOM JOGO" } else { "PRONTO PARA LEONIDA" };
            let at = ui.cursor().min;
            let r = gradient_text(ui.painter(), at, headline, title_font(44.0), TITLE_STOPS);
            ui.allocate_space(vec2(r.width(), r.height()));
            let profile = self.profile_now.map_or("perfil personalizado".to_string(), |p| format!("perfil {}", p.label()));
            ui.label(RichText::new(format!("{}  ·  {}  ·  {}", self.console().label(), self.gfx.summary(&self.gfx_sup), profile)).size(13.0).color(MUTED));
            ui.add_space(8.0);
            if self.s.game_dir.is_none() || self.rt.is_none() {
                ui.horizontal(|ui| {
                    let scanning = self.scan.as_ref().is_some_and(|s| !s.done.load(Ordering::Acquire));
                    if self.s.game_dir.is_none() {
                        if ui.add_enabled_ui(!scanning, |ui| accent_button(ui, "Procurar o jogo no PC")).inner.clicked() {
                            self.start_scan(&ctx, false);
                        }
                        if button(ui, "Escolher pasta…").clicked() {
                            self.apply_fix(&ctx, Fix::ChooseGame);
                        }
                    } else {
                        if accent_button(ui, "Baixar LarpCity").clicked() {
                            self.apply_fix(&ctx, Fix::InstallRuntime);
                        }
                        if button(ui, "Já tenho: escolher pasta").clicked() {
                            self.apply_fix(&ctx, Fix::ChooseRuntime);
                        }
                    }
                });
                self.scan_panel(ui);
            } else {
                self.play_area(ui);
            }
        });
        if cfg!(windows) && !self.shortcuts_ok && !self.s.shortcut_dismissed {
            self.shortcuts_card(ui);
        }
        self.profile_card(ui);
        self.status_card(ui);
        if self.rt.is_some() && self.game.is_none() {
            self.shaders_card(ui);
        }
    }

    fn home_right(&mut self, ui: &mut Ui) {
        if self.game.is_some() {
            self.live_card(ui);
        } else {
            card(ui, Some("DESEMPENHO"), |ui| {
                let fps: Vec<f32> = self.history.sessions.iter().rev().take(20).rev().map(|s| s.fps_avg).collect();
                if fps.is_empty() {
                    ui.label(RichText::new("Aguardando a primeira partida").font(bold(15.0)));
                    ui.label(RichText::new("Jogue pelo launcher para ver aqui FPS, memória e placa ao vivo, e a média de cada partida.").size(12.5).color(MUTED));
                } else {
                    ui.label(RichText::new("FPS médio das últimas partidas").size(12.0).color(MUTED));
                    line_chart(ui, &fps, 110.0, TEAL, "fps", Some((60.0, "60 FPS")));
                }
            });
            if let Some(last) = self.history.last().cloned() {
                session_card(ui, &last);
            }
        }
        self.news_mini(ui);
    }

    /// O que a verificacao achou, resumido, e o botao Corrigir tudo.
    fn status_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let checks = self.current_checks();
        let fixable = self.auto_fixes(&checks);
        card(ui, Some("STATUS DO JOGO"), |ui| {
            let mut shown = 0;
            for c in checks.iter().filter(|c| c.level >= Level::Warn).take(4) {
                ui.horizontal(|ui| {
                    status_dot(ui, c.level);
                    ui.add(egui::Label::new(RichText::new(&c.title).font(bold(13.5))).truncate());
                });
                shown += 1;
            }
            if shown == 0 {
                ui.horizontal(|ui| {
                    status_dot(ui, Level::Ok);
                    ui.label(RichText::new("Nada pendente: pasta do jogo, LarpCity e placa conferidos.").size(13.5));
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if !fixable.is_empty() {
                    let names: Vec<String> = fixable.iter().map(|f| f.label()).collect();
                    if accent_button(ui, "Corrigir tudo").on_hover_text(format!("Faz em sequência: {}", names.join(", "))).clicked() {
                        self.fix_all(&ctx);
                    }
                }
                if button(ui, "Ver verificação").clicked() {
                    self.tab = Tab::Check;
                }
            });
        });
    }

    /// Correcoes que o launcher consegue fazer sozinho (as de escolher pasta ficam para a pessoa).
    pub(super) fn auto_fixes(&self, checks: &[validate::Check]) -> Vec<Fix> {
        let mut out: Vec<Fix> = Vec::new();
        for c in checks.iter().filter(|c| c.level >= Level::Warn) {
            if let Some(f) = &c.fix {
                let ok = matches!(f, Fix::NvidiaHeap(_) | Fix::GpuHighPerformance | Fix::UseSeriesS | Fix::InstallRuntime | Fix::OpenGraphics);
                if ok && !out.contains(f) {
                    out.push(f.clone());
                }
            }
        }
        out
    }

    /// Corrigir tudo: aplica em sequencia o que da para fazer sem perguntar pasta.
    pub(super) fn fix_all(&mut self, ctx: &egui::Context) {
        let fixes = self.auto_fixes(&self.current_checks());
        let mut done: Vec<String> = Vec::new();
        for f in fixes {
            match f {
                Fix::OpenGraphics => {
                    let p = profiles::recommended(&self.hw, &self.history);
                    self.apply_profile(ctx, p);
                    done.push(format!("gráficos no perfil {}", p.label()));
                }
                Fix::InstallRuntime => {
                    self.apply_fix(ctx, Fix::InstallRuntime);
                    done.push("download do LarpCity iniciado".into());
                }
                other => {
                    done.push(other.label().to_lowercase());
                    self.apply_fix(ctx, other);
                }
            }
        }
        self.recheck(ctx);
        let msg = if done.is_empty() { "Nada para corrigir automaticamente.".to_string() } else { format!("Feito: {}.", done.join(", ")) };
        self.toast(msg, OK);
    }

    fn news_mini(&mut self, ui: &mut Ui) {
        card(ui, Some("NOVIDADES"), |ui| {
            match self.upd.get() {
                tasks::Upd::UpToDate(r) => {
                    ui.label(RichText::new(format!("{} {} instalado", self.s.flavor.label(), r.tag_name)).font(bold(14.0)));
                    ui.label(RichText::new("É a versão mais nova do seu canal.").size(12.5).color(MUTED));
                }
                tasks::Upd::Available(r, _) => {
                    ui.label(RichText::new(format!("{} {} disponível", self.s.flavor.label(), r.tag_name)).font(bold(14.0)).color(GOLD));
                    if button(ui, "Ver atualização").clicked() {
                        self.tab = Tab::Settings;
                        self.set_tab = SetTab::Updates;
                    }
                }
                _ => {
                    ui.label(RichText::new(format!("{} ainda não conferido", self.s.flavor.label())).size(13.0).color(MUTED));
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("VILAUNCHER {}", env!("CARGO_PKG_VERSION"))).size(13.0));
                if ui.link("O que mudou").clicked() {
                    self.tab = Tab::Settings;
                    self.set_tab = SetTab::News;
                }
            });
        });
    }

    // ------------------------------------------------------------ Graficos

    fn page_graphics(&mut self, ui: &mut Ui) {
        if self.rt.is_none() {
            card(ui, None, |ui| {
                ui.label(RichText::new("Instale ou aponte o LarpCity primeiro (Configurações → Atualizações).").color(MUTED));
            });
            return;
        }
        self.profile_card(ui);
        self.screen_card(ui);
        self.graphics_card(ui);
        self.quality_card(ui);
        self.stream_card(ui);
        if self.s.flavor == Flavor::LarpAmd {
            self.amd_card(ui);
        }
    }

    fn screen_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let running = self.game.is_some();
        let mut changed = false;
        let gb = self.vram_gb();
        card(ui, Some("TELA"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                row(ui, "Console de referência", "Series S é mais leve; Series X tem qualidade completa e ray tracing.", |ui| {
                    let mut c = self.console();
                    if segmented(ui, &mut c, &[(vilauncher_core::settings::Console::SeriesX, "Series X", None), (vilauncher_core::settings::Console::SeriesS, "Series S", None)]) {
                        self.s.console = Some(c);
                        changed = true;
                    }
                    let rec = vilauncher_core::settings::Console::recommended(gb);
                    chip(ui, &format!("{} recomendado", rec.label()), TEAL);
                });
                row(ui, "Modo de tela", "Sem bordas é o mais prático (Alt+Enter alterna no jogo).", |ui| {
                    let mut b = self.s.borderless;
                    if segmented(ui, &mut b, &[(false, "Janela", None), (true, "Sem bordas", None)]) {
                        self.s.borderless = b;
                        changed = true;
                    }
                });
                row(ui, "Esticar a imagem", "Preenche a tela toda em monitores que não são 16:9, sem as faixas pretas.", |ui| {
                    if toggle(ui, &mut self.s.extras.stretch, "").changed() {
                        changed = true;
                    }
                });
                row(ui, "HDR", "HDR10 de verdade. Precisa do HDR ligado no Windows.", |ui| {
                    if toggle(ui, &mut self.s.extras.hdr, "").changed() {
                        changed = true;
                    }
                });
                if self.s.extras.hdr {
                    row(ui, "Brilho do menu e do HUD", "Em nits. O padrão do LarpCity é 150.", |ui| {
                        let mut v = self.s.extras.hdr_paper_white as f32;
                        if ui.add(egui::Slider::new(&mut v, 80.0..=500.0).step_by(10.0).suffix(" nits")).changed() {
                            self.s.extras.hdr_paper_white = v as u32;
                            changed = true;
                        }
                    });
                    row(ui, "Brilho máximo do monitor", "Deixe no automático a não ser que o seu monitor informe errado.", |ui| {
                        let mut auto = self.s.extras.hdr_max_nits.is_none();
                        if toggle(ui, &mut auto, "Automático").changed() {
                            self.s.extras.hdr_max_nits = if auto { None } else { Some(1000) };
                            changed = true;
                        }
                        if let Some(n) = &mut self.s.extras.hdr_max_nits {
                            let mut v = *n as f32;
                            if ui.add(egui::Slider::new(&mut v, 200.0..=4000.0).step_by(50.0).suffix(" nits")).changed() {
                                *n = v as u32;
                                changed = true;
                            }
                        }
                    });
                }
                row(ui, "Pular abertura", "Vai direto para o jogo, sem a introdução.", |ui| {
                    if toggle(ui, &mut self.s.skip_intro, "").changed() {
                        changed = true;
                    }
                });
                row(ui, "Pular vídeos", "Os de abertura (logos) ou todos; com todos, o fundo do menu fica escuro.", |ui| {
                    let mut v = self.s.extras.skip_videos;
                    if segmented(ui, &mut v, &[(0, "Não", None), (1, "Abertura", None), (2, "Todos", None)]) {
                        self.s.extras.skip_videos = v;
                        changed = true;
                    }
                });
            });
            if running {
                ui.label(RichText::new("Vale na próxima vez que o jogo abrir.").size(12.0).color(WARN));
            }
        });
        if changed {
            self.save();
            self.recheck(&ctx);
        }
    }

    /// As opcoes de qualidade do proprio jogo (as do F10), as mesmas que os perfis mexem.
    fn quality_card(&mut self, ui: &mut Ui) {
        let Some(rt) = self.rt.clone() else { return };
        let running = self.game.is_some();
        let path = vilauncher_core::graphics::settings_ini(&rt);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut set: Option<(&'static str, String)> = None;
        card(ui, Some("QUALIDADE DO JOGO"), |ui| {
            ui.label(RichText::new("As mesmas opções do menu F10. Distâncias, árvores, carros em alta e sombras pesam no processador; texturas pesam na placa.").size(12.5).color(MUTED));
            ui.add_space(4.0);
            ui.add_enabled_ui(!running, |ui| {
                egui::Grid::new("qualidade").num_columns(2).spacing(vec2(14.0, 7.0)).show(ui, |ui| {
                    for (key, label, choices) in QUALITY_UI {
                        ui.label(RichText::new(*label).size(13.5).color(MUTED));
                        let cur = profiles::get(&text, key).filter(|v| *v != "default").map(str::to_string);
                        let shown = cur.as_deref().map_or("Padrão do jogo".to_string(), |v| choice_label(v));
                        egui::ComboBox::from_id_salt(*key).width(200.0).selected_text(shown).show_ui(ui, |ui| {
                            if ui.selectable_label(cur.is_none(), "Padrão do jogo").clicked() {
                                set = Some((key, "default".into()));
                            }
                            for c in *choices {
                                if ui.selectable_label(cur.as_deref() == Some(*c), choice_label(c)).clicked() {
                                    set = Some((key, c.to_string()));
                                }
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        });
        if let Some((k, v)) = set {
            let new = profiles::set_keys(&text, "untested", &[(k, v.as_str())]);
            if let Err(e) = std::fs::write(&path, new) {
                self.info("Não foi possível salvar", e.to_string(), ERR);
            }
            self.refresh_profile();
        }
    }

    // ------------------------------------------------------------ Controles

    fn page_controls(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let running = self.game.is_some();
        card(ui, Some("ENTRADA"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                row(ui, "Controle", "Com controle, o mouse fica livre; com teclado, a câmera segue o mouse.", |ui| {
                    let mut i = self.s.input;
                    if segmented(ui, &mut i, &[(Input::PlayStation, "PlayStation", None), (Input::Xbox, "Xbox", None), (Input::KeyboardMouse, "Teclado + Mouse", None)]) {
                        self.s.input = i;
                        changed = true;
                    }
                });
                row(ui, "Ícones dos botões", "Quais botões aparecem nas dicas do jogo.", |ui| {
                    let mut p = self.s.extras.prompts;
                    if segmented(ui, &mut p, &[(Prompts::PlayStation, "PlayStation", None), (Prompts::Xbox, "Xbox", None), (Prompts::Keys, "Teclado", None), (Prompts::Auto, "Automático", None)]) {
                        self.s.extras.prompts = p;
                        changed = true;
                    }
                });
                row(ui, "Começar em primeira pessoa", "Liga a visão em 1ª pessoa do jogo (o F7 alterna).", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.first_person, "").changed();
                });
                row(ui, "Centralizar a câmera no carro", "Automático volta ao centro 1,5 s depois de mexer; Desligado deixa onde você deixou.", |ui| {
                    let default = if self.s.input == Input::KeyboardMouse { VehicleCenter::Off } else { VehicleCenter::On };
                    let mut v = self.s.extras.vehicle_center.unwrap_or(default);
                    if segmented(ui, &mut v, &[(VehicleCenter::Off, "Desligado", None), (VehicleCenter::Auto, "Automático", None), (VehicleCenter::On, "Ligado", None)]) {
                        self.s.extras.vehicle_center = Some(v);
                        changed = true;
                    }
                });
            });
        });
        card(ui, Some("TECLADO E MOUSE"), |ui| {
            ui.add_enabled_ui(!running && self.s.input == Input::KeyboardMouse, |ui| {
                row(ui, "Câmera direta", "1:1 com o mouse, sem zona morta nem suavização. Desligado: o mouse imita o analógico.", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.mouse_direct, "").changed();
                });
                row(ui, "Sensibilidade", &format!("Base do LarpCity: {MOUSE_SENS_BASE} por movimento do mouse."), |ui| {
                    let mut v = self.s.extras.mouse_sens;
                    if ui.add(egui::Slider::new(&mut v, 0.25..=3.0).step_by(0.05).suffix("×")).changed() {
                        self.s.extras.mouse_sens = v;
                        changed = true;
                    }
                });
            });
            if self.s.input != Input::KeyboardMouse {
                ui.label(RichText::new("Escolha Teclado + Mouse em Controle para mexer aqui.").size(12.0).color(MUTED));
            }
            if let Some(rt) = self.rt.clone() {
                ui.horizontal(|ui| {
                    if button(ui, "Editar teclas (controls.ini)").on_hover_text("Cria o controls.ini a partir do exemplo do LarpCity, se ainda não existir.").clicked() {
                        let ini = rt.root.join("controls.ini");
                        if !ini.is_file() {
                            let _ = std::fs::copy(rt.root.join("controls.example.ini"), &ini);
                        }
                        if ini.is_file() {
                            winutil::open_in_notepad(&ini);
                        } else {
                            self.info("controls.ini", "O LarpCity desta pasta não trouxe o controls.example.ini. Atualize o LarpCity.", WARN);
                        }
                    }
                });
            }
        });
        card(ui, Some("DUALSENSE"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                row(ui, "Luz do controle", "Do jogo acompanha o que acontece (sirene da polícia, personagem).", |ui| {
                    let cur = self.s.extras.ds_lightbar.clone();
                    let label = LIGHTS.iter().find(|(v, _)| Some(*v) == cur.as_deref()).map_or("Do jogo", |(_, l)| l);
                    egui::ComboBox::from_id_salt("luz").selected_text(label).show_ui(ui, |ui| {
                        if ui.selectable_label(cur.is_none(), "Do jogo").clicked() {
                            self.s.extras.ds_lightbar = None;
                            changed = true;
                        }
                        for (v, l) in LIGHTS {
                            if ui.selectable_label(cur.as_deref() == Some(*v), *l).clicked() {
                                self.s.extras.ds_lightbar = Some(v.to_string());
                                changed = true;
                            }
                        }
                    });
                });
                row(ui, "Gatilhos firmes", "Resistência rígida em vez da vibração que muda com o carro.", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.ds_trigger_wall, "").changed();
                });
                row(ui, "Vibração fina (hápticos)", "Pelo cabo USB. Automático liga quando acha o controle.", |ui| {
                    let mut v = self.s.extras.ds_haptics;
                    if segmented(ui, &mut v, &[(Some(false), "Desligada", None), (None, "Automático", None), (Some(true), "Ligada", None)]) {
                        self.s.extras.ds_haptics = v;
                        changed = true;
                    }
                });
                row(ui, "Força da vibração", "Em dB. O padrão do LarpCity é +8.", |ui| {
                    let mut v = self.s.extras.ds_gain_db.unwrap_or(8.0);
                    if ui.add(egui::Slider::new(&mut v, -12.0..=14.0).step_by(1.0).suffix(" dB")).changed() {
                        self.s.extras.ds_gain_db = Some(v);
                        changed = true;
                    }
                });
            });
            ui.label(RichText::new("Tudo isso também muda ao vivo no F10 → Controles.").size(12.0).color(MUTED));
        });
        if changed {
            self.save();
        }
    }

    // ------------------------------------------------------------ Desempenho

    fn page_performance(&mut self, ui: &mut Ui) {
        let live = self.perf.as_ref().map(|p| p.live());
        ui.columns(4, |c| {
            let fps = live.as_ref().and_then(|l| l.fps);
            tile(&mut c[0], "FPS", &fps.map_or("—".into(), |f| format!("{f:.0}")), &live.as_ref().and_then(|l| l.ms).map_or("Aguardando o jogo".into(), |m| format!("{m:.1} ms por quadro")), fps.map_or(MUTED, super::fps_color));
            let g = live.as_ref().and_then(|l| l.sys.as_ref()).and_then(|s| s.gpu.clone());
            tile(&mut c[1], "Placa de vídeo", &g.as_ref().and_then(|g| g.util_pct).map_or("—".into(), |u| format!("{u}%")), &g.as_ref().and_then(|g| g.temp_c).map_or("uso e temperatura".into(), |t| format!("{t} °C")), TEAL);
            let vram = live.as_ref().and_then(|l| l.card_mb);
            tile(&mut c[2], "Memória de vídeo", &vram.map_or("—".into(), |(u, _)| format!("{:.1} GB", u as f32 / 1024.0)), &vram.map_or("VRAM em uso".into(), |(_, b)| format!("de {:.1} GB", b as f32 / 1024.0)), LAVENDER);
            let ready = live.as_ref().is_some_and(|l| l.shaders_ready);
            tile(&mut c[3], "Shaders", if self.game.is_none() { "—" } else if ready { "Prontos" } else { "Compilando" }, "pipelines da placa", if ready { OK } else { GOLD });
        });
        ui.add_space(10.0);
        card(ui, Some("FPS DA PARTIDA"), |ui| {
            let series = live.as_ref().map(|l| l.series.clone()).unwrap_or_default();
            line_chart(ui, &series, 150.0, PINK, "fps", Some((60.0, "60 FPS")));
            ui.label(RichText::new("Uma medida a cada 5 segundos (últimos 10 minutos), como o LarpCity informa.").size(11.5).color(MUTED));
        });
        if self.game.is_some() {
            self.live_card(ui);
        }
        self.history_card(ui);
        self.pc_card(ui);
        self.diag_card(ui);
    }

    fn diag_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        card(ui, Some("DIAGNÓSTICO"), |ui| {
            ui.add_enabled_ui(self.game.is_none() && self.s.flavor == Flavor::LarpCity, |ui| {
                row(ui, "Registrar falhas da placa (DRED)", "Se o jogo cair com 0x887A0005, o log diz qual comando da placa falhou. Custa um pouco de processador: ligue só para investigar.", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.dred, "").changed();
                });
            });
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, "Copiar resumo para IA").on_hover_text("Copia PC, versões, configurações, a última partida e os avisos do log, para colar numa conversa e pedir ajuda.").clicked() {
                    let text = self.ai_summary();
                    ctx.copy_text(text);
                    self.toast("Resumo copiado. Cole na conversa para pedir ajuda.", OK);
                }
                if let Some(rt) = self.rt.clone() {
                    if button(ui, "Gerar pacote de logs").on_hover_text("Roda larp.exe zip-logs: junta os logs num .zip para reportar problemas.").clicked() {
                        self.job_label = Some("Exportando logs…");
                        tasks::zip_logs(&ctx, rt.clone(), self.job.clone());
                    }
                    if button(ui, "Abrir o log da última partida").clicked() {
                        let l = rt.logs().join("vilauncher-ultimo.log");
                        if l.is_file() {
                            winutil::open_in_notepad(&l);
                        } else {
                            self.info("Log", "Ainda não há log: ele aparece depois que o jogo abre pelo launcher.", LAVENDER);
                        }
                    }
                }
            });
        });
        if changed {
            self.save();
        }
    }

    /// Texto para colar numa conversa com uma IA ao pedir ajuda.
    fn ai_summary(&self) -> String {
        let mut t = String::new();
        t.push_str(&format!("VILAUNCHER {} · {}\n", env!("CARGO_PKG_VERSION"), self.s.flavor.label()));
        if let tasks::Upd::UpToDate(r) | tasks::Upd::Available(r, _) = self.upd.get() {
            t.push_str(&format!("Versão do LarpCity no canal: {}\n", r.tag_name));
        }
        t.push_str(&format!("PC: {}\n", self.hw.summary()));
        if let Some(g) = self.gpus.first() {
            t.push_str(&format!("Placa: {} · {} · driver {}\n", g.name, g.vram_label(), g.driver.clone().unwrap_or_default()));
        }
        t.push_str(&format!("Console: {} · Controle: {}\n", self.console().label(), self.s.input.label()));
        t.push_str(&format!("Gráficos: {}\n", self.gfx.summary(&self.gfx_sup)));
        t.push_str(&format!("Perfil: {}\n", self.profile_now.map_or("personalizado", |p| p.label())));
        if let Some(rt) = &self.rt {
            let text = std::fs::read_to_string(vilauncher_core::graphics::settings_ini(rt)).unwrap_or_default();
            let q: Vec<String> = profiles::QUALITY_KEYS.iter().filter_map(|k| profiles::get(&text, k).map(|v| format!("{k}={v}"))).collect();
            if !q.is_empty() {
                t.push_str(&format!("Qualidade do jogo: {}\n", q.join(", ")));
            }
        }
        if let Some(s) = self.history.last() {
            t.push_str(&format!(
                "Última partida: {:.0} fps de média (piores {:.0}), {:.0} min, placa {}%, processador {}%, RAM até {} MB\n",
                s.fps_avg,
                s.fps_low,
                s.minutes,
                s.gpu_busy.map_or("?".into(), |v| format!("{v:.0}")),
                s.cpu_avg.map_or("?".into(), |v| format!("{v:.0}")),
                s.ram_peak_mb.map_or("?".into(), |v| v.to_string())
            ));
        }
        let checks: Vec<String> = self.current_checks().iter().filter(|c| c.level >= Level::Warn).map(|c| format!("- {}: {}", c.title, c.detail)).collect();
        if !checks.is_empty() {
            t.push_str("Verificação:\n");
            t.push_str(&checks.join("\n"));
            t.push('\n');
        }
        if let Some(rt) = &self.rt {
            let lines = tail_lines(&rt.logs().join("vilauncher-ultimo.log"), 2000).unwrap_or_default();
            let warn: Vec<&String> = lines.iter().filter(|l| l.contains(" WARN") || l.contains("ERROR") || l.contains("unhandled exception")).collect();
            let tail: Vec<&&String> = warn.iter().rev().take(25).collect();
            if !tail.is_empty() {
                t.push_str("Avisos do log (os mais recentes):\n");
                for l in tail.into_iter().rev() {
                    t.push_str(&l.chars().take(300).collect::<String>());
                    t.push('\n');
                }
            }
        }
        t
    }

    // ------------------------------------------------------------ Mods

    fn page_mods(&mut self, ui: &mut Ui) {
        let Some(rt) = self.rt.clone() else {
            card(ui, None, |ui| {
                ui.label(RichText::new("Instale ou aponte o LarpCity primeiro.").color(MUTED));
            });
            return;
        };
        let dir = rt.root.join("mods");
        let mut files: Vec<(String, u64)> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("dll") || x.eq_ignore_ascii_case("asi")))
                    .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().map(|m| m.len()).unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let mut changed = false;
        let running = self.game.is_some();
        card(ui, Some("PASTA MODS"), |ui| {
            ui.add_enabled_ui(!running, |ui| {
                row(ui, "Carregar mods", "O LarpCity carrega os .dll e .asi da pasta mods ao abrir. Desligue para testar o jogo sem eles.", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.load_mods, "").changed();
                });
                row(ui, "Menus de mod pelo controle", "Para menus como o Z-ROX: o controle navega no menu sem mexer no jogo.", |ui| {
                    changed |= toggle(ui, &mut self.s.extras.trainer, "").changed();
                });
            });
            ui.separator();
            if files.is_empty() {
                ui.label(RichText::new("Nenhum mod na pasta. Coloque os arquivos .dll ou .asi dentro dela.").color(MUTED));
            }
            for (name, bytes) in &files {
                ui.horizontal(|ui| {
                    status_dot(ui, if self.s.extras.load_mods { Level::Ok } else { Level::Info });
                    ui.label(RichText::new(name).font(bold(13.5)));
                    ui.label(RichText::new(human_bytes(*bytes)).size(12.0).color(MUTED));
                });
            }
            ui.add_space(4.0);
            if button(ui, "Abrir a pasta mods").clicked() {
                let _ = std::fs::create_dir_all(&dir);
                winutil::open_path(&dir);
            }
            ui.label(RichText::new("Use só mods de quem você confia: eles rodam com o jogo e acessam o seu PC.").size(12.0).color(MUTED));
        });
        if changed {
            self.save();
        }
    }

    // ------------------------------------------------------------ Configuracoes

    fn page_settings(&mut self, ui: &mut Ui) {
        match self.set_tab {
            SetTab::Folders => {
                self.game_folder_card(ui);
                self.tools_card(ui);
            }
            SetTab::Updates => self.tab_update(ui),
            SetTab::Look => {
                self.appearance_card(ui);
                self.rotation_card(ui);
            }
            SetTab::Advanced => {
                self.backups_card(ui);
                self.shaders_card(ui);
                self.shortcuts_card(ui);
            }
            SetTab::News => self.news_page(ui),
            SetTab::About => self.about_page(ui),
        }
    }

    fn game_folder_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        card(ui, Some("PASTA DO JOGO"), |ui| {
            ui.horizontal(|ui| match &self.s.game_dir {
                Some(g) => {
                    status_dot(ui, Level::Ok);
                    ui.add(egui::Label::new(RichText::new(g.display().to_string()).size(14.0)).truncate());
                }
                None => {
                    status_dot(ui, Level::Error);
                    ui.label(RichText::new("Ainda não encontrada").color(MUTED));
                }
            });
            ui.label(RichText::new("É a pasta com o game_scarlett_master.exe e a pasta data.").size(12.0).color(MUTED));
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
    }

    /// Fundos que trocam sozinhos: imagens de uma pasta.
    fn rotation_card(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        card(ui, Some("FUNDOS QUE TROCAM"), |ui| {
            match self.s.bg_folder.clone() {
                Some(dir) => {
                    ui.add(egui::Label::new(RichText::new(dir.display().to_string()).size(13.0)).truncate());
                    ui.label(RichText::new(format!("{} imagens na pasta.", self.bg_list.len())).size(12.0).color(MUTED));
                    row(ui, "Trocar a cada", "", |ui| {
                        let mut m = self.s.bg_minutes;
                        if segmented(ui, &mut m, &[(30, "30 min", None), (10, "10 min", None), (3, "3 min", None), (1, "1 min", None)]) {
                            self.s.bg_minutes = m;
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        if button(ui, "Próximo fundo").clicked() {
                            self.next_background(&ctx);
                        }
                        if button(ui, "Parar de trocar").clicked() {
                            self.s.bg_folder = None;
                            self.bg_list.clear();
                            changed = true;
                        }
                    });
                }
                None => {
                    ui.label(RichText::new("Escolha uma pasta com imagens (PNG, JPG ou WEBP) e o fundo troca sozinho.").size(13.0).color(MUTED));
                    if accent_button(ui, "Escolher pasta de imagens…").clicked()
                        && let Some(dir) = rfd::FileDialog::new().set_title("Pasta com imagens de fundo").pick_folder()
                    {
                        self.s.bg_folder = Some(dir);
                        self.load_bg_list();
                        if self.bg_list.is_empty() {
                            self.info("Nenhuma imagem", "Essa pasta não tem PNG, JPG nem WEBP.", WARN);
                            self.s.bg_folder = None;
                        } else {
                            self.next_background(&ctx);
                        }
                        changed = true;
                    }
                }
            }
        });
        if changed {
            self.save();
        }
    }

    pub(super) fn load_bg_list(&mut self) {
        self.bg_list = self
            .s
            .bg_folder
            .as_ref()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|rd| {
                let mut v: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["png", "jpg", "jpeg", "webp", "bmp"].contains(&x.to_ascii_lowercase().as_str())))
                    .collect();
                v.sort();
                v
            })
            .unwrap_or_default();
    }

    pub(super) fn next_background(&mut self, ctx: &egui::Context) {
        if self.bg_list.is_empty() {
            return;
        }
        for _ in 0..self.bg_list.len() {
            self.bg_idx = (self.bg_idx + 1) % self.bg_list.len();
            if let Some(t) = super::load_background(ctx, &self.bg_list[self.bg_idx]) {
                self.bg = Some(t);
                break;
            }
        }
        self.bg_at = Instant::now();
    }

    /// Troca o fundo quando passa o tempo escolhido (chamado a cada quadro).
    pub(super) fn tick_background(&mut self, ctx: &egui::Context) {
        if self.s.bg_folder.is_none() || self.bg_list.len() < 2 {
            return;
        }
        let every = Duration::from_secs(self.s.bg_minutes.max(1) as u64 * 60);
        if self.bg_at.elapsed() >= every {
            self.next_background(ctx);
            ctx.request_repaint();
        }
        ctx.request_repaint_after(every.saturating_sub(self.bg_at.elapsed()).max(Duration::from_secs(1)));
    }

    fn news_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.news_asked {
            self.news_asked = true;
            let out = self.news.clone();
            std::thread::spawn(move || {
                *out.lock().unwrap() = Some(vilauncher_core::update::fetch_launcher_releases());
                ctx.request_repaint();
            });
        }
        let news = self.news.lock().unwrap().clone();
        match news {
            None => {
                card(ui, None, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().color(PINK));
                        ui.label("Buscando as novidades do VILAUNCHER…");
                    });
                });
            }
            Some(Err(e)) => {
                card(ui, None, |ui| {
                    ui.label(RichText::new(format!("Não deu para buscar as novidades agora: {e}")).color(MUTED));
                    if ui.link("Ver no GitHub").clicked() {
                        winutil::open_url("https://github.com/felipeandrade08/vilauncher/releases");
                    }
                });
            }
            Some(Ok(list)) => {
                for r in list.iter().take(8) {
                    let title = r.name.clone().unwrap_or_else(|| r.tag_name.clone());
                    let date = r.published_at.as_deref().and_then(|d| d.get(..10)).map(|d| format!("{}/{}/{}", &d[8..10], &d[5..7], &d[0..4])).unwrap_or_default();
                    card(ui, None, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(title).font(bold(16.0)));
                            if r.tag_name.trim_start_matches('v') == env!("CARGO_PKG_VERSION") {
                                chip(ui, "Esta versão", OK);
                            }
                            ui.label(RichText::new(date).size(12.0).color(MUTED));
                        });
                        for l in r.body.as_deref().unwrap_or("").lines().map(str::trim).take_while(|l| !l.starts_with("## Como usar")).filter(|l| !l.is_empty()).take(14) {
                            if let Some(h) = l.strip_prefix("## ").or_else(|| l.strip_prefix("**").and_then(|x| x.strip_suffix("**"))) {
                                ui.label(RichText::new(h.replace("**", "")).font(bold(13.5)).color(GOLD));
                            } else if l.starts_with("## Como usar") || l.contains("Baixe o `VILAUNCHER.exe`") {
                                continue;
                            } else {
                                let t = l.trim_start_matches("- ").replace("**", "").replace('`', "");
                                ui.label(RichText::new(format!("• {t}")).size(12.5));
                            }
                        }
                    });
                }
            }
        }
    }

    fn about_page(&mut self, ui: &mut Ui) {
        self.about_card(ui);
        card(ui, Some("CRÉDITOS"), |ui| {
            ui.label(RichText::new("O VILAUNCHER só organiza e configura. Quem faz o jogo rodar no PC:").size(13.0));
            for (name, what, url) in [
                ("LarpCity", "o motor que roda o jogo no PC (gamingwithhomie e colaboradores)", "https://github.com/larpcity/larp"),
                ("larp-amd", "a versão da comunidade para placas Radeon (iceboerg00)", "https://github.com/iceboerg00/larp-amd"),
                ("DLSSG for SM86", "geração de quadros DLSS nas RTX 20/30 (sdli1995)", "https://github.com/sdli1995/dlssg_for_sm86"),
            ] {
                ui.horizontal(|ui| {
                    if ui.link(RichText::new(name).font(bold(13.5))).clicked() {
                        winutil::open_url(url);
                    }
                    ui.label(RichText::new(what).size(12.5).color(MUTED));
                });
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Código aberto sob GPL-3.0. Não contém nem baixa arquivos do jogo: use a sua própria cópia.").size(12.0).color(MUTED));
            if ui.link("Código do VILAUNCHER").clicked() {
                winutil::open_url("https://github.com/felipeandrade08/vilauncher");
            }
        });
        let _ = launch::PIPELINE_WAIT_MS;
        let _ = shadercache::State::Unknown;
        let _ = minutes_label;
    }
}

const LIGHTS: &[(&str, &str)] = &[("off", "Apagada"), ("#FF3E8A", "Rosa"), ("blue", "Azul"), ("red", "Vermelha"), ("amber", "Âmbar"), ("magenta", "Magenta"), ("white", "Branca")];

/// Opcoes de qualidade com rotulo em portugues e os valores que o jogo aceita.
const QUALITY_UI: &[(&str, &str, &[&str])] = &[
    ("texture_quality", "Texturas", Q),
    ("texture_streaming_quality", "Carregamento de texturas", Q),
    ("object_detail_distance", "Distância dos detalhes", DIST),
    ("grass_lod", "Distância da grama", DIST),
    ("tree_quality", "Árvores", Q),
    ("tree_tessellation_enabled", "Detalhe das árvores", SW),
    ("vehicle_hd_count", "Carros em alta definição", &["0", "1", "2", "3", "4", "6", "8"]),
    ("vehicle_texture_limit", "Texturas dos carros", Q),
    ("people_texture_limit", "Texturas das pessoas", Q),
    ("directional_shadow_quality", "Sombras do sol", Q),
    ("local_shadow_quality", "Sombras das luzes", Q),
    ("shadow_long_shadows", "Sombras longas", SW),
    ("shadow_grass_shadows", "Sombras da grama", Q),
    ("rt_directional_shadows", "Sombras do sol com ray tracing", Q),
    ("rt_local_shadows", "Sombras das luzes com ray tracing", Q),
    ("bvh_quality", "Estruturas do ray tracing", Q),
    ("reflection_quality", "Reflexos", Q),
    ("mirror_quality", "Espelhos", Q),
    ("water_reflection_ssr", "Reflexo na água", SW),
    ("volumetrics_quality", "Neblina e feixes de luz", Q),
    ("particle_quality", "Partículas", Q),
    ("hair_simulation_quality", "Cabelo", Q),
];
const Q: &[&str] = &["low", "medium", "high", "ultra"];
const SW: &[&str] = &["off", "on"];
const DIST: &[&str] = &["0.25", "0.5", "0.75", "1", "1.5", "2", "4"];

fn choice_label(v: &str) -> String {
    match v {
        "low" => "Baixo".into(),
        "medium" => "Médio".into(),
        "high" => "Alto".into(),
        "ultra" => "Ultra".into(),
        "off" => "Desligado".into(),
        "on" => "Ligado".into(),
        n => match n.parse::<f32>() {
            Ok(x) if n.contains('.') || x <= 4.0 && !n.chars().all(|c| c.is_ascii_digit()) => format!("{n}×"),
            _ => n.into(),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quality_ui_matches_profile_keys() {
        for k in vilauncher_core::profiles::QUALITY_KEYS {
            assert!(super::QUALITY_UI.iter().any(|(q, _, _)| q == k), "{k} sem rotulo");
        }
    }
}
