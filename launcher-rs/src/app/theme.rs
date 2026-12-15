//! Look of the launcher (design/home-photo.html): Outfit font, dark surfaces, green call to action.
use eframe::egui::{self, epaint, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};

pub const BG: Color32 = Color32::from_rgb(11, 12, 15);
pub const BAR: Color32 = Color32::from_rgb(14, 16, 19);
pub const S1: Color32 = Color32::from_rgb(20, 22, 27);
pub const S2: Color32 = Color32::from_rgb(27, 30, 37);
pub const S3: Color32 = Color32::from_rgb(37, 41, 51);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
pub const INK: Color32 = Color32::from_rgb(238, 240, 244);
pub const MUTED: Color32 = Color32::from_rgb(142, 149, 163);
pub const SOFT: Color32 = Color32::from_rgb(205, 210, 220);
pub const GO: Color32 = Color32::from_rgb(61, 220, 132);
pub const GO_LIGHT: Color32 = Color32::from_rgb(79, 240, 149);
pub const GO_DARK: Color32 = Color32::from_rgb(31, 164, 90);
pub const GO_INK: Color32 = Color32::from_rgb(4, 33, 15);
pub const MINT: Color32 = Color32::from_rgb(159, 232, 191);
pub const AMBER: Color32 = Color32::from_rgb(255, 179, 71);
pub const RED: Color32 = Color32::from_rgb(255, 93, 93);
pub const SKY: Color32 = Color32::from_rgb(124, 196, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight { Regular, Medium, Semi, Black }

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Medium => FontFamily::Name("outfit-500".into()),
        Weight::Semi => FontFamily::Name("outfit-600".into()),
        Weight::Black => FontFamily::Name("outfit-800".into()),
    };
    FontId::new(size, family)
}

/// Fonts and widget style, once at startup.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in [
        ("outfit-400", &include_bytes!("../../assets/fonts/Outfit-400.ttf")[..]),
        ("outfit-500", &include_bytes!("../../assets/fonts/Outfit-500.ttf")[..]),
        ("outfit-600", &include_bytes!("../../assets/fonts/Outfit-600.ttf")[..]),
        ("outfit-800", &include_bytes!("../../assets/fonts/Outfit-800.ttf")[..]),
    ] {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_static(bytes)));
        let family = if name == "outfit-400" { FontFamily::Proportional } else { FontFamily::Name(name.into()) };
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned()); // symbols and accents missing from Outfit
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (egui::TextStyle::Small, font(12.0, Weight::Regular)),
            (egui::TextStyle::Body, font(14.0, Weight::Regular)),
            (egui::TextStyle::Button, font(14.0, Weight::Medium)),
            (egui::TextStyle::Heading, font(22.0, Weight::Black)),
            (egui::TextStyle::Monospace, FontId::monospace(13.0)),
        ].into();
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 7.0);
        style.spacing.slider_width = 220.0;
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = S1;
        v.extreme_bg_color = Color32::from_rgb(16, 18, 22);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(16);
        v.selection.bg_fill = GO_DARK;
        v.selection.stroke = Stroke::new(1.0, GO);
        v.hyperlink_color = SKY;
        v.override_text_color = Some(INK);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, S1),
            (&mut v.widgets.inactive, S2),
            (&mut v.widgets.hovered, S3),
            (&mut v.widgets.active, S3),
            (&mut v.widgets.open, S2),
        ] {
            w.corner_radius = CornerRadius::same(10);
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, LINE);
        }
        // Hover feedback: lighter surface, visible outline, 1 px growth and a hand cursor (secondary/danger buttons
        // take their fill from these visuals; the green primary keeps its fill and gets the outline and growth).
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgba_premultiplied(70, 70, 70, 70));
        v.widgets.hovered.expansion = 1.0;
        v.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgba_premultiplied(90, 90, 90, 90));
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, SOFT);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);
        v.widgets.active.fg_stroke = Stroke::new(1.0, INK);
    });
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

/// Outline of a rounded rectangle, clockwise from the top-left corner.
fn rounded_outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (Pos2::new(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (Pos2::new(rect.right() - r, rect.top() + r), 1.5 * std::f32::consts::PI),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 0.5 * std::f32::consts::PI),
    ];
    let mut points = Vec::with_capacity(4 * 9);
    for (center, start) in corners {
        for i in 0..=8 {
            let a = start + i as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
            points.push(center + Vec2::new(a.cos(), a.sin()) * r);
        }
    }
    points
}

/// A rounded rectangle filled with a vertical gradient (egui has no gradient fill), anti-aliased by a thin outline.
pub fn gradient_rect(painter: &egui::Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let outline = rounded_outline(rect, radius);
    let color_at = |y: f32| lerp_color(top, bottom, (y - rect.top()) / rect.height().max(1.0));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center().y));
    for p in &outline { mesh.colored_vertex(*p, color_at(p.y)); }
    let n = outline.len() as u32;
    for i in 0..n { mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n); }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::closed_line(outline, Stroke::new(0.6, color_at(rect.center().y))));
}

/// A full-width vertical gradient band (scrims over photos).
pub fn vertical_band(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// A horizontal gradient band (left scrim).
pub fn horizontal_band(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

pub fn shadow(painter: &egui::Painter, rect: Rect, radius: u8, color: Color32, offset_y: i8, blur: u8) {
    let shadow = epaint::Shadow { offset: [0, offset_y], blur, spread: 0, color };
    painter.add(shadow.as_shape(rect, CornerRadius::same(radius)));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CtaKind { Go, Amber, Muted, Accent(Color32) }

/// The big contextual button of the home screen (JOUER, Se connecter, Mise à jour...).
pub fn big_button(ui: &mut egui::Ui, rect: Rect, label: &str, icon_play: bool, kind: CtaKind, enabled: bool) -> egui::Response {
    let id = ui.scope_id().with(("cta", label));
    let response = ui.interact(rect, id, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let painter = ui.painter();
    let hover = ui.ctx().animate_bool(id.with("hover"), enabled && response.hovered());
    let press = if response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let rect = rect.translate(Vec2::new(0.0, press - hover * 2.0));
    let (top, bottom, ink, glow) = match (kind, enabled) {
        (_, false) => (S3, S2, MUTED, Color32::TRANSPARENT),
        (CtaKind::Go, _) => (GO_LIGHT, GO_DARK, GO_INK, Color32::from_rgba_unmultiplied(61, 220, 132, (70.0 + 40.0 * hover) as u8)),
        (CtaKind::Amber, _) => (Color32::from_rgb(255, 200, 110), Color32::from_rgb(214, 130, 30), Color32::from_rgb(43, 24, 0), Color32::from_rgba_unmultiplied(255, 179, 71, (60.0 + 40.0 * hover) as u8)),
        (CtaKind::Muted, _) => (S3, S2, INK, Color32::from_black_alpha(90)),
        (CtaKind::Accent(c), _) => {
            // dark text on light accents, white on dark ones
            let light = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32 > 150.0;
            (lerp_color(c, Color32::WHITE, 0.22), lerp_color(c, Color32::BLACK, 0.2), if light { Color32::from_rgb(11, 12, 15) } else { Color32::WHITE }, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (70.0 + 40.0 * hover) as u8))
        }
    };
    shadow(painter, rect.translate(Vec2::new(0.0, 10.0)), 18, glow, 4, 30);
    gradient_rect(painter, rect, 18.0, top, bottom);
    // bottom inner edge (inset 0 -4px rgba(0,0,0,.18))
    let edge = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.bottom() - 4.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 1.0));
    painter.rect_filled(edge, CornerRadius::same(2), Color32::from_black_alpha(if enabled { 40 } else { 0 }));
    let size = if label.chars().count() > 14 { 18.0 } else { 24.0 };
    let galley = painter.layout_no_wrap(label.to_string(), font(size, Weight::Black), ink);
    let icon_w = if icon_play { 30.0 } else { 0.0 };
    let start = rect.center().x - (galley.size().x + icon_w) / 2.0;
    if icon_play {
        let c = Pos2::new(start + 9.0, rect.center().y);
        painter.add(egui::Shape::convex_polygon(vec![c + Vec2::new(-7.0, -10.0), c + Vec2::new(11.0, 0.0), c + Vec2::new(-7.0, 10.0)], ink, Stroke::NONE));
    }
    painter.galley(Pos2::new(start + icon_w, rect.center().y - galley.size().y / 2.0), galley, ink);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// A rounded "pill" with a dark translucent background (photo credit, chips).
pub fn pill(painter: &egui::Painter, right_top: Pos2, text: &[(&str, bool)]) -> Rect {
    let mut job = egui::text::LayoutJob::default();
    for (part, bold) in text {
        job.append(part, 0.0, egui::TextFormat::simple(font(12.0, if *bold { Weight::Semi } else { Weight::Regular }), if *bold { Color32::WHITE } else { Color32::from_rgb(223, 227, 234) }));
    }
    let galley = painter.layout_job(job);
    let rect = Rect::from_min_size(Pos2::new(right_top.x - galley.size().x - 24.0, right_top.y), Vec2::new(galley.size().x + 24.0, 28.0));
    painter.rect(rect, CornerRadius::same(14), Color32::from_black_alpha(150), Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    painter.galley(Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, INK);
    rect
}

/// A small square "face" for a player, colored from the name (no skin server needed).
pub fn face(painter: &egui::Painter, rect: Rect, name: &str) {
    let hash = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let palette = [(122, 82, 48), (200, 138, 90), (232, 184, 138), (90, 64, 40), (160, 110, 70), (70, 110, 160), (110, 160, 90)];
    let (r, g, b) = palette[(hash % palette.len() as u32) as usize];
    let hair = Color32::from_rgb((r as f32 * 0.5) as u8, (g as f32 * 0.45) as u8, (b as f32 * 0.4) as u8);
    painter.rect_filled(rect, CornerRadius::same(5), Color32::from_rgb(r, g, b));
    let top = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + rect.height() * 0.34));
    painter.rect_filled(top, CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, hair);
}

/// A card surface (news items, settings groups).
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(S1).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::same(16))
}

/// A section label in small caps, mint colored ("SAISON 3 · HIVER").
pub fn kicker(text: &str) -> egui::RichText {
    egui::RichText::new(text.to_uppercase()).font(font(12.0, Weight::Semi)).color(MINT).extra_letter_spacing(1.6)
}

/// Primary (green) and secondary buttons for forms. No `.fill()` on secondary/danger: egui's fill override
/// disables the hover colour (that was why the Paramètres buttons did not react to the mouse).
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).font(font(14.0, Weight::Semi)).color(GO_INK)).fill(GO).corner_radius(CornerRadius::same(10))
}
pub fn secondary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).font(font(14.0, Weight::Medium)).color(INK)).corner_radius(CornerRadius::same(10))
}
pub fn danger(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).font(font(14.0, Weight::Medium)).color(RED)).corner_radius(CornerRadius::same(10))
}
