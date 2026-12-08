//! Cores, fontes e desenhos (fundo de por do sol, degrades, botoes).

use egui::epaint::Mesh;
use egui::{Color32, FontFamily, FontId, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::sync::Arc;

pub const PINK: Color32 = Color32::from_rgb(255, 62, 138);
pub const ORANGE: Color32 = Color32::from_rgb(255, 138, 61);
pub const GOLD: Color32 = Color32::from_rgb(255, 209, 102);
pub const LAVENDER: Color32 = Color32::from_rgb(169, 139, 255);
pub const TEAL: Color32 = Color32::from_rgb(79, 209, 197);
pub const TEXT: Color32 = Color32::from_rgb(246, 238, 252);
pub const MUTED: Color32 = Color32::from_rgb(196, 182, 214);
pub const OK: Color32 = Color32::from_rgb(91, 224, 143);
pub const WARN: Color32 = Color32::from_rgb(255, 193, 77);
pub const ERR: Color32 = Color32::from_rgb(255, 92, 108);

pub fn card_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(16, 10, 34, 215)
}
pub fn field() -> Color32 {
    Color32::from_rgba_unmultiplied(40, 26, 66, 230)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// Degrade de varias cores (posicoes 0..1).
pub fn ramp(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (a, ca) = w[0];
        let (b, cb) = w[1];
        if t <= b {
            return lerp(ca, cb, if b > a { (t - a) / (b - a) } else { 0.0 });
        }
    }
    stops.last().map(|s| s.1).unwrap_or(Color32::BLACK)
}

pub fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Usa as fontes do Windows (Segoe UI e Impact) quando existem.
pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let win = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(win.join("Fonts").join(file)) {
            Ok(bytes) => {
                fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let segoe = load("segoe", "segoeui.ttf");
    let semibold = load("segoe-sb", "seguisb.ttf");
    let impact = load("impact", "impact.ttf");
    if segoe {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut bold_list = defaults.clone();
    if semibold {
        bold_list.insert(0, "segoe-sb".into());
    } else if segoe {
        bold_list.insert(0, "segoe".into());
    }
    let mut title_list = bold_list.clone();
    if impact {
        title_list.insert(0, "impact".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), bold_list);
    fonts.families.insert(FontFamily::Name("title".into()), title_list);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = PINK.gamma_multiply(0.8);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = GOLD;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = Color32::from_rgb(24, 14, 46);
        v.window_stroke = Stroke::new(1.0, PINK.gamma_multiply(0.6));
        v.window_corner_radius = 16.into();
        v.extreme_bg_color = field();
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = 10.into();
        }
        v.widgets.inactive.weak_bg_fill = field();
        v.widgets.inactive.bg_fill = field();
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(70, 36, 100);
        v.widgets.hovered.bg_fill = Color32::from_rgb(70, 36, 100);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, PINK);
        v.widgets.active.weak_bg_fill = PINK.gamma_multiply(0.7);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(18));
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        // barra de rolagem fina e sempre visivel: mostra que tem mais conteudo embaixo
        s.spacing.scroll = egui::style::ScrollStyle { dormant_background_opacity: 0.0, active_background_opacity: 0.35, ..egui::style::ScrollStyle::thin() };
        // a alca da barra usa bg_fill (os botoes usam weak_bg_fill)
        v.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 62, 138, 110);
        v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 62, 138, 190);
        v.widgets.active.bg_fill = PINK;
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.5));
        s.text_styles.insert(egui::TextStyle::Heading, bold(20.0));
    });
}

/// Retangulo com uma cor em cada canto (sup-esq, sup-dir, inf-dir, inf-esq).
pub fn gradient_rect(painter: &egui::Painter, r: Rect, c: [Color32; 4]) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), c[0]);
    m.colored_vertex(r.right_top(), c[1]);
    m.colored_vertex(r.right_bottom(), c[2]);
    m.colored_vertex(r.left_bottom(), c[3]);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(m));
}

pub fn vgradient(painter: &egui::Painter, r: Rect, stops: &[(f32, Color32)]) {
    for w in stops.windows(2) {
        let y0 = r.top() + r.height() * w[0].0;
        let y1 = r.top() + r.height() * w[1].0;
        let band = Rect::from_x_y_ranges(r.x_range(), y0..=y1);
        gradient_rect(painter, band, [w[0].1, w[0].1, w[1].1, w[1].1]);
    }
}

pub fn hgradient(painter: &egui::Painter, r: Rect, stops: &[(f32, Color32)]) {
    for w in stops.windows(2) {
        let x0 = r.left() + r.width() * w[0].0;
        let x1 = r.left() + r.width() * w[1].0;
        let band = Rect::from_x_y_ranges(x0..=x1, r.y_range());
        gradient_rect(painter, band, [w[0].1, w[1].1, w[1].1, w[0].1]);
    }
}

/// Retangulo arredondado com degrade horizontal (botao JOGAR).
pub fn gradient_rounded(painter: &egui::Painter, r: Rect, radius: f32, stops: &[(f32, Color32)]) {
    let mut pts: Vec<Pos2> = Vec::new();
    let corners = [
        (pos2(r.right() - radius, r.top() + radius), -90.0f32),
        (pos2(r.right() - radius, r.bottom() - radius), 0.0),
        (pos2(r.left() + radius, r.bottom() - radius), 90.0),
        (pos2(r.left() + radius, r.top() + radius), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=8 {
            let a = (start + 90.0 * i as f32 / 8.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * radius);
        }
    }
    let mut m = Mesh::default();
    let center = r.center();
    m.colored_vertex(center, ramp(stops, 0.5));
    for p in &pts {
        m.colored_vertex(*p, ramp(stops, (p.x - r.left()) / r.width()));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(m));
}

/// Texto com degrade letra por letra e sombra.
pub fn gradient_text(painter: &egui::Painter, pos: Pos2, text: &str, font: FontId, stops: &[(f32, Color32)]) -> Rect {
    use egui::text::{LayoutJob, TextFormat};
    let n = text.chars().count().max(2) as f32 - 1.0;
    let mut job = LayoutJob::default();
    let mut shadow = LayoutJob::default();
    for (i, ch) in text.chars().enumerate() {
        let s = ch.to_string();
        job.append(&s, 0.0, TextFormat::simple(font.clone(), ramp(stops, i as f32 / n)));
        shadow.append(&s, 0.0, TextFormat::simple(font.clone(), Color32::from_rgba_unmultiplied(20, 0, 30, 170)));
    }
    let sg = painter.layout_job(shadow);
    painter.galley(pos + vec2(3.0, 4.0), sg, Color32::BLACK);
    let g = painter.layout_job(job);
    let rect = Rect::from_min_size(pos, g.size());
    painter.galley(pos, g, TEXT);
    rect
}

pub const TITLE_STOPS: &[(f32, Color32)] = &[(0.0, PINK), (0.55, ORANGE), (1.0, GOLD)];
pub const BUTTON_STOPS: &[(f32, Color32)] = &[(0.0, PINK), (1.0, ORANGE)];

/// Por do sol de Vice City desenhado na hora (fundo padrao, sem arquivo de imagem).
pub fn sunset(painter: &egui::Painter, r: Rect, time: f64) {
    let horizon = r.top() + r.height() * 0.62;
    let sky = Rect::from_x_y_ranges(r.x_range(), r.top()..=horizon);
    vgradient(
        painter,
        sky,
        &[
            (0.0, Color32::from_rgb(20, 10, 48)),
            (0.35, Color32::from_rgb(78, 30, 120)),
            (0.7, Color32::from_rgb(214, 52, 128)),
            (1.0, Color32::from_rgb(255, 150, 80)),
        ],
    );
    // estrelas
    let mut seed: u32 = 7;
    let mut rnd = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for i in 0..70 {
        let p = pos2(r.left() + rnd() * r.width(), r.top() + rnd() * r.height() * 0.3);
        let tw = (0.5 + 0.5 * ((time * 1.3 + i as f64) as f32).sin()) * 140.0 + 60.0;
        painter.circle_filled(p, 1.1, Color32::from_white_alpha(tw as u8));
    }
    // brilho do sol: degrade radial continuo (sem aneis visiveis)
    let rad = r.height() * 0.24;
    let c = pos2(r.left() + r.width() * 0.62, horizon);
    let glow = |a: u8| Color32::from_rgba_unmultiplied(255, 90, 150, a);
    radial(painter, c, &[(0.0, glow(70)), (rad, glow(62)), (rad * 1.3, glow(30)), (rad * 1.65, glow(10)), (rad * 2.0, glow(0))]);
    // sol com faixas: cada faixa e um trapezio que segue o circulo, sem serrilhado
    sun_disc(painter, c, rad);
    // mar
    let sea = Rect::from_x_y_ranges(r.x_range(), horizon..=r.bottom());
    // o topo do mar comeca perto da cor do ceu, para o horizonte nao virar uma linha dura
    vgradient(
        painter,
        sea,
        &[
            (0.0, Color32::from_rgb(150, 48, 112)),
            (0.1, Color32::from_rgb(70, 22, 96)),
            (0.45, Color32::from_rgb(30, 12, 58)),
            (1.0, Color32::from_rgb(10, 6, 22)),
        ],
    );
    for i in 0..14 {
        let y = horizon + 6.0 + i as f32 * (6.0 + i as f32 * 1.6);
        let w = rad * 2.1 * (1.0 - i as f32 * 0.05) * (0.85 + 0.15 * ((time * 0.8 + i as f64) as f32).sin());
        let a = (170.0 - i as f32 * 11.0).max(10.0) as u8;
        painter.rect_filled(
            Rect::from_center_size(pos2(c.x, y), vec2(w.max(10.0), 2.0 + i as f32 * 0.25)),
            1.0,
            Color32::from_rgba_unmultiplied(255, 120, 160, a),
        );
    }
    // nevoa no horizonte: suaviza a linha entre o ceu e o mar
    let haze = |a: u8| Color32::from_rgba_unmultiplied(255, 130, 165, a);
    vgradient(painter, Rect::from_x_y_ranges(r.x_range(), (horizon - 28.0)..=(horizon + 22.0)), &[(0.0, haze(0)), (0.56, haze(48)), (1.0, haze(0))]);
    // linha da costa e palmeiras
    let ink = Color32::from_rgb(12, 6, 24);
    let mut island = Vec::new();
    let (ix0, ix1) = (r.right() - r.width() * 0.3, r.right() + 20.0);
    for i in 0..=30 {
        let t = i as f32 / 30.0;
        let x = ix0 + (ix1 - ix0) * t;
        let y = horizon + 6.0 - (t * std::f32::consts::PI).sin().max(0.0).powf(0.6) * 22.0 - t * 6.0;
        island.push(pos2(x, y));
    }
    island.push(pos2(ix1, horizon + 14.0));
    island.push(pos2(ix0, horizon + 14.0));
    painter.add(Shape::convex_polygon(island, ink, Stroke::NONE));
    palm(painter, pos2(r.right() - 110.0, horizon - 8.0), r.height() * 0.40, -1.0, time, ink);
    palm(painter, pos2(r.right() - 250.0, horizon - 2.0), r.height() * 0.27, 1.0, time + 1.7, ink);
    palm(painter, pos2(r.right() - 30.0, horizon - 4.0), r.height() * 0.5, -1.0, time + 0.6, ink);
}

/// Degrade radial: aneis concentricos (raio, cor) ligados por uma malha.
fn radial(painter: &egui::Painter, c: Pos2, stops: &[(f32, Color32)]) {
    const SEG: u32 = 96;
    let mut m = Mesh::default();
    for &(rad, col) in stops {
        for i in 0..SEG {
            let a = std::f32::consts::TAU * i as f32 / SEG as f32;
            m.colored_vertex(c + vec2(a.cos(), a.sin()) * rad, col);
        }
    }
    for ring in 0..stops.len() as u32 - 1 {
        let (a, b) = (ring * SEG, (ring + 1) * SEG);
        for i in 0..SEG {
            let j = (i + 1) % SEG;
            m.add_triangle(a + i, a + j, b + i);
            m.add_triangle(a + j, b + j, b + i);
        }
    }
    painter.add(Shape::mesh(m));
}

/// Metade de cima do sol, com degrade e as faixas recortadas na parte de baixo.
/// Feito como malha (bordas seguem o circulo) com contorno suavizado.
fn sun_disc(painter: &egui::Painter, c: Pos2, rad: f32) {
    let visible = |k: f32| k <= 0.45 || ((k - 0.45) * 9.0).fract() >= 0.18 + (k - 0.45) * 0.9;
    let color = |t: f32| lerp(Color32::from_rgb(255, 62, 138), Color32::from_rgb(255, 228, 120), t);
    let half = |y: f32| (rad * rad - (c.y - y).powi(2)).max(0.0).sqrt();
    let steps = (rad * 1.5) as usize;
    let mut seg: Vec<f32> = Vec::new();
    let flush = |seg: &mut Vec<f32>| {
        if seg.len() >= 2 {
            let mut m = Mesh::default();
            for &y in seg.iter() {
                let col = color((c.y - y) / rad);
                m.colored_vertex(pos2(c.x - half(y), y), col);
                m.colored_vertex(pos2(c.x + half(y), y), col);
            }
            for i in 0..seg.len() as u32 - 1 {
                let b = i * 2;
                m.add_triangle(b, b + 1, b + 2);
                m.add_triangle(b + 1, b + 3, b + 2);
            }
            painter.add(Shape::mesh(m));
            // contorno fino para suavizar a borda curva
            for w in seg.windows(2) {
                let col = color((c.y - w[0]) / rad).gamma_multiply(0.7);
                for s in [-1.0f32, 1.0] {
                    painter.line_segment([pos2(c.x + s * half(w[0]), w[0]), pos2(c.x + s * half(w[1]), w[1])], Stroke::new(1.0, col));
                }
            }
        }
        seg.clear();
    };
    for i in 0..=steps {
        let y = c.y - rad + rad * i as f32 / steps as f32;
        if visible(1.0 - (c.y - y) / rad) {
            seg.push(y);
        } else {
            flush(&mut seg);
        }
    }
    flush(&mut seg);
}

fn bez(p: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let a = p[0].to_vec2() * (u * u * u) + p[1].to_vec2() * (3.0 * u * u * t) + p[2].to_vec2() * (3.0 * u * t * t) + p[3].to_vec2() * (t * t * t);
    a.to_pos2()
}

/// Linha curva que afina do inicio ao fim.
fn tapered(painter: &egui::Painter, p: [Pos2; 4], w0: f32, w1: f32, ink: Color32) {
    let n = 18;
    for i in 0..n {
        let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let w = w0 + (w1 - w0) * t0;
        painter.line_segment([bez(p, t0), bez(p, t1)], Stroke::new(w, ink));
        painter.circle_filled(bez(p, t1), w * 0.5, ink);
    }
}

fn palm(painter: &egui::Painter, base: Pos2, h: f32, lean: f32, time: f64, ink: Color32) {
    let sway = ((time * 0.7) as f32).sin() * 3.0;
    let top = base + vec2(lean * h * 0.22 + sway, -h);
    let trunk = [base, base + vec2(lean * h * 0.02, -h * 0.45), top + vec2(-lean * h * 0.12, h * 0.25), top];
    tapered(painter, trunk, h * 0.05, h * 0.025, ink);
    // aneis do tronco
    for i in 1..14 {
        let t = i as f32 / 14.0;
        let c = bez(trunk, t);
        let w = h * (0.05 - 0.025 * t) * 0.62;
        painter.line_segment([c - vec2(w, -1.0), c + vec2(w, 1.0)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(60, 20, 70, 120)));
    }
    // folhas: tronco da folha curvo, que cai nas pontas, com foliolos dos dois lados
    let fronds: [(f32, f32, f32); 9] = [
        (-1.0, 0.55, 0.55),
        (-0.82, 0.62, 0.25),
        (-0.55, 0.5, -0.05),
        (-0.22, 0.4, -0.25),
        (0.12, 0.42, -0.25),
        (0.45, 0.55, -0.02),
        (0.75, 0.62, 0.28),
        (0.98, 0.55, 0.6),
        (0.05, 0.32, -0.42),
    ];
    for (dir, len, lift) in fronds {
        let l = h * len;
        let s = sway * 0.6;
        let p = [
            top,
            top + vec2(dir * l * 0.35 + s, -l * 0.18 + lift * l * 0.2),
            top + vec2(dir * l * 0.75 + s, -l * 0.08 + lift * l * 0.5),
            top + vec2(dir * l + s * 1.4, l * 0.18 + lift * l * 0.6),
        ];
        tapered(painter, p, h * 0.014, h * 0.004, ink);
        let steps = 16;
        for k in 2..steps {
            let t = k as f32 / steps as f32;
            let c = bez(p, t);
            let next = bez(p, (t + 0.05).min(1.0));
            let tan = (next - c).normalized();
            let normal = vec2(-tan.y, tan.x);
            let leaf = h * 0.085 * (1.0 - t * 0.75) * (0.6 + 0.4 * (t * 3.0).min(1.0));
            for side in [-1.0f32, 1.0] {
                let tip = c + (normal * side * 0.75 + tan * 0.35 + vec2(0.0, 0.55)).normalized() * leaf;
                painter.line_segment([c, tip], Stroke::new((h * 0.007).max(1.2), ink));
            }
        }
    }
    painter.circle_filled(top, h * 0.03, ink);
}

/// Escurece a lateral esquerda (onde ficam os controles) e a base, para leitura.
pub fn readability_overlay(painter: &egui::Painter, r: Rect, photo: bool) {
    let (a0, a1) = if photo { (200, 120) } else { (235, 190) };
    let dark = Color32::from_rgba_unmultiplied(12, 6, 28, a0);
    let left = Rect::from_x_y_ranges(r.left()..=(r.left() + r.width() * if photo { 0.55 } else { 0.66 }), r.y_range());
    hgradient(painter, left, &[(0.0, dark), (0.62, Color32::from_rgba_unmultiplied(12, 6, 28, a1)), (1.0, Color32::TRANSPARENT)]);
    let bottom = Rect::from_x_y_ranges(r.x_range(), (r.bottom() - 90.0)..=r.bottom());
    vgradient(painter, bottom, &[(0.0, Color32::TRANSPARENT), (1.0, Color32::from_rgba_unmultiplied(8, 4, 20, 220))]);
}

/// Icone da janela (sol com faixas), gerado na hora.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let rr = s * 0.22;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // quadrado arredondado
            let dx = (fx - s / 2.0).abs() - (s / 2.0 - rr);
            let dy = (fy - s / 2.0).abs() - (s / 2.0 - rr);
            let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() - rr;
            if d > 0.5 {
                continue;
            }
            let t = fy / s;
            let mut c = ramp(&[(0.0, Color32::from_rgb(40, 14, 80)), (0.6, Color32::from_rgb(200, 40, 120)), (1.0, Color32::from_rgb(255, 140, 70))], t);
            // sol
            let (cx, cy, sr) = (s * 0.5, s * 0.66, s * 0.3);
            let sd = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if sd < sr && fy < cy {
                let k = (cy - fy) / sr;
                let stripe = k < 0.5 && ((k * 8.0).fract() < 0.35);
                if !stripe {
                    c = lerp(Color32::from_rgb(255, 70, 140), Color32::from_rgb(255, 225, 120), k);
                }
            }
            if fy >= cy && fy < cy + s * 0.04 {
                c = Color32::from_rgb(255, 120, 160);
            }
            let a = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
            let i = ((y * size + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), a]);
        }
    }
    out
}

pub fn status_color(level: vilauncher_core::validate::Level) -> Color32 {
    use vilauncher_core::validate::Level;
    match level {
        Level::Ok => OK,
        Level::Info => LAVENDER,
        Level::Warn => WARN,
        Level::Error => ERR,
    }
}

