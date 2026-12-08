//! Componentes visuais: interruptor, botoes em pilula, cartoes.

use crate::theme::*;
use egui::{Color32, CornerRadius, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

/// Interruptor liga/desliga com texto.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        let size = vec2(42.0, 22.0);
        let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let bg = lerp(Color32::from_rgb(70, 50, 100), PINK, t);
        ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
        let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
        let l = ui.add(egui::Label::new(RichText::new(label).color(TEXT)).sense(Sense::click()));
        if l.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        resp
    })
    .inner
}

/// Grupo de opcoes exclusivas em formato de pilulas.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str, Option<&str>)]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (v, label, tag) in options {
            let selected = *value == *v;
            let mut text = RichText::new(*label).size(14.5);
            text = if selected { text.color(Color32::WHITE).font(bold(14.5)) } else { text.color(MUTED) };
            let mut b = egui::Button::new(text).corner_radius(CornerRadius::same(16)).min_size(vec2(0.0, 32.0));
            b = if selected {
                b.fill(PINK.gamma_multiply(0.85)).stroke(Stroke::new(1.0, GOLD.gamma_multiply(0.7)))
            } else {
                b.fill(field()).stroke(Stroke::new(1.0, Color32::from_white_alpha(25)))
            };
            let r = ui.add(b);
            let r = if let Some(t) = tag { r.on_hover_text(*t) } else { r };
            if r.clicked() && !selected {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// Botao secundario arredondado.
pub fn button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(14.0))
            .corner_radius(CornerRadius::same(10))
            .fill(field())
            .stroke(Stroke::new(1.0, PINK.gamma_multiply(0.55))),
    )
}

/// Botao de destaque (rosa).
pub fn accent_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(14.5).font(bold(14.5)).color(Color32::WHITE))
            .corner_radius(CornerRadius::same(10))
            .fill(PINK.gamma_multiply(0.9))
            .stroke(Stroke::new(1.0, GOLD.gamma_multiply(0.6))),
    )
}

/// Cartao de vidro com titulo opcional.
pub fn card<R>(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(card_fill())
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 62, 138, 70)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(t) = title {
                ui.label(RichText::new(t).font(bold(13.0)).color(GOLD).extra_letter_spacing(1.2));
                ui.add_space(2.0);
            }
            add(ui)
        })
        .inner
}

/// Botao grande JOGAR com degrade rosa -> laranja.
pub fn play_button(ui: &mut Ui, label: &str, sub: &str, enabled: bool) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 74.0), if enabled { Sense::click() } else { Sense::hover() });
    let hover = ui.ctx().animate_bool_responsive(resp.id, enabled && resp.hovered());
    let p = ui.painter();
    if enabled {
        // brilho
        for i in 0..4 {
            let g = rect.expand(2.0 + i as f32 * 3.0 + hover * 3.0);
            p.rect_filled(g, CornerRadius::same(20), Color32::from_rgba_unmultiplied(255, 62, 138, (18 - i * 4) as u8));
        }
        let stops: Vec<(f32, Color32)> = BUTTON_STOPS.iter().map(|(t, c)| (*t, lerp(*c, Color32::WHITE, hover * 0.12))).collect();
        gradient_rounded(p, rect, 16.0, &stops);
        p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.5, GOLD.gamma_multiply(0.8)), StrokeKind::Inside);
    } else {
        p.rect_filled(rect, CornerRadius::same(16), Color32::from_rgb(60, 44, 84));
    }
    let col = if enabled { Color32::WHITE } else { MUTED };
    p.text(rect.center() - vec2(0.0, 9.0), egui::Align2::CENTER_CENTER, label, title_font(32.0), col);
    p.text(rect.center() + vec2(0.0, 22.0), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(12.5), col.gamma_multiply(0.9));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Bolinha de status colorida com icone desenhado (sem depender de fontes).
pub fn status_dot(ui: &mut Ui, level: vilauncher_core::validate::Level) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    paint_status(ui.painter(), rect.center(), 11.0, level);
}

pub fn paint_status(p: &egui::Painter, c: egui::Pos2, r: f32, level: vilauncher_core::validate::Level) {
    use vilauncher_core::validate::Level;
    let col = status_color(level);
    p.circle_filled(c, r, col.gamma_multiply(0.22));
    p.circle_stroke(c, r, Stroke::new(1.5, col));
    let s = Stroke::new(2.2, col);
    let k = r / 11.0;
    match level {
        Level::Ok => {
            p.line_segment([c + vec2(-5.0, 0.5) * k, c + vec2(-1.5, 4.0) * k], s);
            p.line_segment([c + vec2(-1.5, 4.0) * k, c + vec2(5.5, -4.0) * k], s);
        }
        Level::Error => {
            p.line_segment([c + vec2(-4.0, -4.0) * k, c + vec2(4.0, 4.0) * k], s);
            p.line_segment([c + vec2(4.0, -4.0) * k, c + vec2(-4.0, 4.0) * k], s);
        }
        Level::Warn => {
            p.line_segment([c + vec2(0.0, -5.0) * k, c + vec2(0.0, 1.5) * k], s);
            p.circle_filled(c + vec2(0.0, 5.0) * k, 1.4 * k, col);
        }
        Level::Info => {
            p.circle_filled(c + vec2(0.0, -5.0) * k, 1.4 * k, col);
            p.line_segment([c + vec2(0.0, -1.5) * k, c + vec2(0.0, 5.0) * k], s);
        }
    }
}

/// Etiqueta pequena (chip).
pub fn chip(ui: &mut Ui, text: &str, color: Color32) -> Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| ui.label(RichText::new(text).size(12.5).color(TEXT)))
        .response
}
