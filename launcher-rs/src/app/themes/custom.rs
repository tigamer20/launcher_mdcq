//! Custom themes made on the admin website: their layers drawn in order with the built-in painters (seasonal.rs,
//! winter.rs), parameterised. One mesh per layer keeps the admin's order; images are drawn as textured sprites.
use super::seasonal::{self, bat, disc, egg_with, glow, hidden, polygon, shapes, BLOSSOMS, CHRISTMAS, LEAVES, PASTELS};
use crate::themes::{Corner, CustomTheme, Direction, Kind, Layer, Particles, Rgb};
use eframe::egui::{self, epaint::Vertex, pos2, vec2, Color32, Mesh, Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

#[derive(Clone, Copy)]
struct Part {
    x: f32, y: f32,
    /// Own speed along the layer's direction (px/s at speed 1), and the drift direction of `float`.
    v: f32, fx: f32, fy: f32,
    rot: f32, spin: f32, flip: f32, flip_speed: f32,
    size: f32, phase: f32, color: Color32,
    /// Shape variant (confetti) or palette index (eggs).
    var: u8,
}

#[derive(Default)]
pub(in crate::app) struct Field {
    theme: Option<CustomTheme>,
    rect: Option<Rect>,
    /// Particles of each layer (empty for overlays), same index as `theme.layers`.
    parts: Vec<Vec<Part>>,
    rng: u32,
    last: Option<f64>,
    time: f32,
    images: Images,
}

const SNOW: [Color32; 1] = [Color32::from_rgba_premultiplied(170, 170, 170, 170)];
const STARS: [Color32; 1] = [Color32::from_rgb(255, 216, 112)];
const SPARKLES: [Color32; 1] = [Color32::from_rgb(255, 248, 220)];
const FIREFLIES: [Color32; 1] = [Color32::from_rgb(225, 255, 120)];
const BATS: [Color32; 1] = [Color32::from_rgba_premultiplied(19, 10, 24, 235)];
const EMBERS: [Color32; 3] = [Color32::from_rgb(255, 140, 40), Color32::from_rgb(255, 180, 70), Color32::from_rgb(255, 100, 30)];
const AURORA: [Color32; 2] = [Color32::from_rgb(61, 220, 132), Color32::from_rgb(124, 196, 255)];

/// The kind's own colours (the built-in theme that draws it).
fn kind_colors(kind: Kind) -> &'static [Color32] {
    match kind {
        Kind::Snow => &SNOW,
        Kind::Petals => &BLOSSOMS,
        Kind::Leaves => &LEAVES,
        Kind::Confetti | Kind::Eggs => &PASTELS,
        Kind::Stars => &STARS,
        Kind::Sparkles => &SPARKLES,
        Kind::Fireflies => &FIREFLIES,
        Kind::Bats => &BATS,
        Kind::Embers => &EMBERS,
        Kind::Image => &[Color32::WHITE],
    }
}

/// Natural speed of a kind in px/s (speed 1), close to its built-in theme.
fn natural_speed(kind: Kind) -> f32 {
    match kind {
        Kind::Snow => 30.0,
        Kind::Petals => 25.0,
        Kind::Leaves | Kind::Eggs | Kind::Image => 30.0,
        Kind::Confetti => 22.0,
        Kind::Stars => 12.0,
        Kind::Sparkles | Kind::Fireflies => 10.0,
        Kind::Bats => 60.0,
        Kind::Embers => 25.0,
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn palette(colors: &[Rgb], fallback: &[Color32]) -> Vec<Color32> {
    if colors.is_empty() { fallback.to_vec() } else { colors.iter().map(|c| rgb(*c)).collect() }
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    super::super::theme::lerp_color(a, b, t)
}

/// Window size the counts are written for (the launcher's default body); bigger windows get more particles.
const REFERENCE_AREA: f32 = 1000.0 * 580.0;

pub(super) fn scaled_count(count: u32, rect: Rect) -> usize {
    (count as f32 * (rect.area() / REFERENCE_AREA).clamp(0.5, 2.0)).round() as usize
}

impl Field {
    pub(super) fn reset(&mut self) {
        self.theme = None;
        self.last = None;
    }

    fn rnd(&mut self) -> f32 {
        super::super::rand_unit(&mut self.rng)
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rnd()
    }

    // Kept out of draw_theme: inlining the three renderers into one function made LLVM overflow its stack when
    // compiling for Windows (release build), so each renderer stays a separate function.
    #[inline(never)]
    pub(super) fn draw(&mut self, ctx: &egui::Context, painter: &egui::Painter, theme: &CustomTheme, speed: f32, exclude: &[Rect]) {
        let rect = painter.clip_rect();
        if rect.width() < 1.0 || rect.height() < 1.0 { return; }
        let now = ctx.input(|i| i.time);
        let dt = self.last.replace(now).map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05)) as f32 * speed;
        if self.theme.as_ref() != Some(theme) || self.rect != Some(rect) { self.init(theme, rect); }
        self.time += dt;
        let still = speed < 1.0;
        let t = self.time;
        if let Some(tint) = theme.tint {
            painter.rect_filled(rect, 0.0, with_alpha(rgb(tint), theme.tint_strength));
        }
        for (index, layer) in theme.layers.iter().enumerate() {
            let mut mesh = Mesh::default();
            match layer {
                Layer::Particles(p) if p.kind == Kind::Image => {
                    let texture = p.image.as_deref().and_then(|path| self.images.texture(ctx, path));
                    match texture {
                        Some((id, aspect)) => {
                            let mut sprites = Mesh::with_texture(id);
                            self.particles(&mut sprites, index, p, rect, dt, still, exclude, Some(aspect));
                            painter.add(egui::Shape::mesh(sprites));
                        }
                        // Still downloading, or failed: the layer is skipped (positions keep their last state).
                        None => {}
                    }
                }
                Layer::Particles(p) => self.particles(&mut mesh, index, p, rect, dt, still, exclude, None),
                Layer::Garland { colors } => seasonal::garland(painter, &mut mesh, rect, t, still, &palette(colors, &CHRISTMAS)),
                Layer::Fog { color, opacity } => fog(&mut mesh, rect, t, rgb(*color), *opacity),
                Layer::Glow { corner, color, rays } => glow_layer(&mut mesh, rect, t, still, *corner, *color, *rays),
                Layer::Moon => seasonal::moon(&mut mesh, rect, 1.0),
                Layer::Aurora { colors } => super::winter::aurora(painter, rect, t, &palette(colors, &AURORA), 22),
            }
            if !mesh.is_empty() { painter.add(egui::Shape::mesh(mesh)); }
        }
        ctx.request_repaint_after(Duration::from_millis(if still { 50 } else { 16 }));
    }

    #[inline(never)]
    fn init(&mut self, theme: &CustomTheme, rect: Rect) {
        self.theme = Some(theme.clone());
        self.rect = Some(rect);
        if self.rng == 0 { self.rng = 0x0c05_7a3e; }
        self.parts = theme.layers.iter().map(|layer| match layer {
            Layer::Particles(p) => (0..scaled_count(p.count, rect)).map(|_| self.spawn(p, rect)).collect(),
            _ => Vec::new(),
        }).collect();
    }

    /// A new particle anywhere on screen (leaving an edge brings it back from the opposite one, see particles()).
    #[inline(never)]
    fn spawn(&mut self, p: &Particles, rect: Rect) -> Part {
        let colors = palette(&p.colors, kind_colors(p.kind));
        let color = colors[(self.rnd() * colors.len() as f32) as usize % colors.len()];
        let size = self.range(p.size[0], p.size[1]);
        let (x, y) = (self.range(rect.left(), rect.right()), self.range(rect.top(), rect.bottom()));
        let angle = self.range(0.0, TAU);
        let tumbles = matches!(p.kind, Kind::Petals | Kind::Leaves | Kind::Confetti);
        Part {
            x, y,
            v: natural_speed(p.kind) * self.range(0.7, 1.3), fx: angle.cos(), fy: angle.sin(),
            rot: self.range(0.0, TAU),
            spin: if p.spin { self.range(-2.2, 2.2) } else { 0.0 },
            flip: self.range(0.0, TAU),
            flip_speed: match p.kind {
                _ if tumbles && p.spin => self.range(1.5, 3.5),
                // Bats flap, stars flare: their own rate, whatever `spin` says.
                Kind::Bats => self.range(9.0, 13.0),
                Kind::Stars => self.range(3.0, 6.0),
                Kind::Sparkles | Kind::Fireflies => self.range(0.25, 0.6),
                _ => 0.0,
            },
            size, phase: self.range(0.0, TAU), color,
            var: match p.kind { Kind::Confetti => (self.rnd() < 0.45) as u8, _ => (self.rnd() * 6.0) as u8 },
        }
    }

    #[allow(clippy::too_many_arguments)]
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
    fn particles(&mut self, mesh: &mut Mesh, index: usize, p: &Particles, rect: Rect, dt: f32, still: bool, exclude: &[Rect], image: Option<Vec2>) {
        let t = self.time;
        let Some(mut parts) = self.parts.get_mut(index).map(std::mem::take) else { return };
        let colors = palette(&p.colors, kind_colors(p.kind));
        let base = match p.direction {
            Direction::Down => vec2(0.0, 1.0),
            Direction::Up => vec2(0.0, -1.0),
            Direction::Left => vec2(-1.0, 0.0),
            Direction::Right => vec2(1.0, 0.0),
            Direction::Float => Vec2::ZERO,
        };
        for part in parts.iter_mut() {
            let dir = if p.direction == Direction::Float { vec2(part.fx, part.fy) * 0.4 } else { base };
            let side = if p.direction == Direction::Float { vec2(1.0, 0.0) } else { vec2(-dir.y, dir.x) };
            let sway = (t * 1.2 + part.phase).sin() * p.sway * 30.0;
            let mut velocity = dir * part.v * p.speed + side * sway + vec2(p.wind * 60.0, 0.0);
            if p.direction == Direction::Float { velocity.y += (t * 0.8 + part.phase).cos() * p.sway * 15.0; }
            part.x += velocity.x * dt;
            part.y += velocity.y * dt;
            part.rot += part.spin * dt;
            part.flip += part.flip_speed * dt;
            // Leaving one edge: back in from the opposite one at a new place.
            let m = margin(p.kind, part.size);
            if part.y > rect.bottom() + m { part.y = rect.top() - m; part.x = self.range(rect.left(), rect.right()); }
            else if part.y < rect.top() - m { part.y = rect.bottom() + m; part.x = self.range(rect.left(), rect.right()); }
            if part.x > rect.right() + m { part.x = rect.left() - m; part.y = self.range(rect.top(), rect.bottom()); }
            else if part.x < rect.left() - m { part.x = rect.right() + m; part.y = self.range(rect.top(), rect.bottom()); }
            if hidden(exclude, part.x, part.y) { continue; }
            match image {
                Some(aspect) => sprite(mesh, pos2(part.x, part.y), part.size, aspect, part.rot, with_alpha(Color32::WHITE, p.opacity)),
                None => draw_part(mesh, part, p.kind, p.opacity, t, still, &colors, p.colors.is_empty()),
            }
        }
        if let Some(slot) = self.parts.get_mut(index) { *slot = parts; }
    }
}

/// Glow layer (sun-like). Its own function: inlined into Field::draw it crashed LLVM's instruction selection
/// when compiling for Windows in release mode.
#[inline(never)]
fn glow_layer(mesh: &mut Mesh, rect: Rect, t: f32, still: bool, corner: Corner, color: Rgb, rays: bool) {
    let c = rgb(color);
    let inner = lerp(c, Color32::WHITE, 0.5);
    seasonal::sun(mesh, rect, t, still, corner == Corner::TopLeft, c, with_alpha(c, 70.0 / 255.0), with_alpha(inner, 150.0 / 255.0), rays);
}

/// How far outside the window a particle may go before it comes back (its whole shape must be out).
fn margin(kind: Kind, size: f32) -> f32 {
    match kind {
        Kind::Bats => size * 1.3 + 10.0,
        Kind::Stars | Kind::Fireflies | Kind::Embers => size * 2.5 + 10.0,
        _ => size + 10.0,
    }
}

/// One particle of a built-in kind; `size` is its overall size in px.
#[allow(clippy::too_many_arguments)]
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
fn draw_part(mesh: &mut Mesh, part: &Part, kind: Kind, opacity: f32, t: f32, still: bool, colors: &[Color32], own_colors: bool) {
    let c = pos2(part.x, part.y);
    let r = part.size / 2.0;
    let color = with_alpha(part.color, opacity);
    let squash = part.flip.cos();
    match kind {
        Kind::Snow => disc(mesh, c, r, color),
        Kind::Petals => polygon(mesh, c, &shapes().petal, r * squash, r, part.rot, color),
        Kind::Leaves => {
            polygon(mesh, c, &shapes().leaf, r * squash, r, part.rot, color);
            let stem = vec2(-part.rot.sin(), part.rot.cos()) * r * 0.48;
            polygon(mesh, c + stem, &shapes().square, r * 0.05 * squash.abs().max(0.3), r * 0.2, part.rot, color);
        }
        Kind::Confetti => {
            if part.var == 0 { polygon(mesh, c, &shapes().square, r * squash, r * 0.5, part.rot, color); }
            else { polygon(mesh, c, &shapes().circle, r * squash, r * 0.62, part.rot, color); }
        }
        Kind::Eggs => {
            let tilt = if part.spin != 0.0 { part.rot } else if still { 0.08 } else { (t * 0.9 + part.phase).sin() * 0.13 };
            egg_with(mesh, c, tilt, r / 19.0, colors, part.var as usize, opacity);
        }
        Kind::Stars => {
            let flare = if still { 0.5 } else { (t * TAU / part.flip_speed.max(0.1) + part.phase).sin().max(0.0).powi(4) };
            glow(mesh, c, r * 5.0, with_alpha(part.color, opacity * 0.5 * flare));
            let s = r * (0.7 + 0.4 * flare);
            polygon(mesh, c, &shapes().star5, s, s, t * 0.2 + part.phase + part.rot, with_alpha(part.color, opacity * (0.3 + 0.7 * flare)));
        }
        Kind::Sparkles => {
            let pulse = if still { 0.7 } else { 0.5 + 0.5 * (t * part.flip_speed * 4.0 + part.phase).sin() };
            let flare = pulse.powi(3);
            let s = r * (0.5 + 0.5 * flare);
            polygon(mesh, c, &shapes().star4, s, s, part.rot, with_alpha(part.color, opacity * (60.0 + 190.0 * flare) / 255.0));
        }
        Kind::Fireflies => {
            let pulse = if still { 0.7 } else { 0.5 + 0.5 * (t * part.flip_speed * 4.0 + part.phase).sin() };
            glow(mesh, c, r * 4.0, with_alpha(part.color, opacity * 0.47 * pulse));
            let core = if own_colors { Color32::from_rgb(250, 255, 205) } else { lerp(part.color, Color32::WHITE, 0.6) };
            disc(mesh, c, r * 0.6, with_alpha(core, opacity * (150.0 + 100.0 * pulse) / 255.0));
        }
        Kind::Bats => {
            let flap = if still { 0.3 } else { (t * part.flip_speed + part.phase).sin() };
            // The built-in look: a faint moonlit rim behind the dark silhouette, so bats read on a dark photo.
            if own_colors { bat(mesh, c - vec2(0.0, 0.6), r * 1.1, flap, with_alpha(Color32::from_rgba_unmultiplied(170, 120, 235, 120), opacity)); }
            bat(mesh, c, r, flap, color);
        }
        Kind::Embers => {
            let flicker = if still { 0.8 } else { 0.6 + 0.4 * (t * 7.0 + part.phase * 3.0).sin() };
            glow(mesh, c, r * 3.0, with_alpha(part.color, opacity * 0.43 * flicker));
            disc(mesh, c, r * 0.5, with_alpha(lerp(part.color, Color32::WHITE, 0.4), opacity * (0.7 + 0.3 * flicker)));
        }
        Kind::Image => {}
    }
}

/// A textured quad whose longest side is `size`, rotated by `rot`, around `c`.
fn sprite(mesh: &mut Mesh, c: Pos2, size: f32, aspect: Vec2, rot: f32, tint: Color32) {
    let half = aspect * (size / 2.0);
    let (sin, cos) = rot.sin_cos();
    let base = mesh.vertices.len() as u32;
    for (dx, dy, u, v) in [(-1.0, -1.0, 0.0, 0.0), (1.0, -1.0, 1.0, 0.0), (1.0, 1.0, 1.0, 1.0), (-1.0, 1.0, 0.0, 1.0)] {
        let local = vec2(dx * half.x, dy * half.y);
        let pos = c + vec2(local.x * cos - local.y * sin, local.x * sin + local.y * cos);
        mesh.vertices.push(Vertex { pos, uv: pos2(u, v), color: tint });
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// Big soft blobs drifting along the bottom (Halloween's fog), from the clock alone.
#[inline(never)] // see draw() in custom.rs: keeps LLVM within its stack on Windows
fn fog(mesh: &mut Mesh, rect: Rect, t: f32, color: Color32, opacity: f32) {
    for i in 0..8u32 {
        let h = |k: u32| { let mut s = (i * 7 + k).wrapping_mul(0x9e37_79b9) | 1; super::super::rand_unit(&mut s) };
        let size = 120.0 + 90.0 * h(1);
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let speed = 5.0 + 7.0 * h(2);
        let span = rect.width() + 2.0 * size;
        let start = rect.width() * (i as f32 + 0.5) / 8.0 + size;
        let x = rect.left() - size + (start + dir * speed * t).rem_euclid(span);
        let breathe = (t * 0.3 + h(3) * TAU).sin();
        let y = rect.bottom() + (h(4) * 30.0 - 15.0) + breathe * 8.0;
        glow(mesh, pos2(x, y), size * (1.0 + 0.08 * breathe), with_alpha(color, opacity * if i % 2 == 0 { 0.5 } else { 0.32 }));
    }
}

// ---------- images: <serverUrl><path>, cached in <userData>/theme-assets/, checked against the sha256 name ----------

enum ImageState { Loading, Ready(egui::TextureHandle, Vec2), Failed }

struct Images {
    states: HashMap<String, ImageState>,
    tx: Sender<(String, Option<egui::ColorImage>)>,
    rx: Receiver<(String, Option<egui::ColorImage>)>,
}

impl Default for Images {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Images { states: HashMap::new(), tx, rx }
    }
}

/// Decoded sprites are reduced to this size (they are drawn at most 96 px).
const MAX_SPRITE: u32 = 128;
/// The admin site refuses images over 256 KB.
const MAX_BYTES: u64 = 512 * 1024;

impl Images {
    /// The texture and its unit aspect (longest side 1), starting the download the first time; None until ready
    /// or when the image failed (the layer is then skipped).
    #[inline(never)]
    fn texture(&mut self, ctx: &egui::Context, path: &str) -> Option<(egui::TextureId, Vec2)> {
        while let Ok((done, image)) = self.rx.try_recv() {
            let state = match image {
                Some(image) => {
                    let [w, h] = image.resolution();
                    let aspect = vec2(w as f32, h as f32) / (w.max(h).max(1) as f32);
                    ImageState::Ready(ctx.load_texture(format!("theme-{done}"), image, egui::TextureOptions::LINEAR), aspect)
                }
                None => ImageState::Failed,
            };
            self.states.insert(done, state);
        }
        match self.states.get(path) {
            Some(ImageState::Ready(texture, aspect)) => Some((texture.id(), *aspect)),
            Some(_) => None,
            None => {
                self.states.insert(path.to_string(), ImageState::Loading);
                let (tx, path, ctx) = (self.tx.clone(), path.to_string(), ctx.clone());
                std::thread::spawn(move || {
                    let dir = crate::paths::user_data();
                    let image = load_image(&dir, &path, |p| crate::http::get_bytes(&crate::config::server(p), MAX_BYTES).ok());
                    let _ = tx.send((path, image));
                    ctx.request_repaint();
                });
                None
            }
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// `path` is `theme-assets/<sha256>.<ext>` (validated by crate::themes); the cached file is `<dir>/<path>`.
/// A missing or corrupt cache is downloaded again; bytes whose sha256 differs from the name are refused.
fn load_image(dir: &Path, path: &str, download: impl Fn(&str) -> Option<Vec<u8>>) -> Option<egui::ColorImage> {
    if !crate::themes::valid_image_path(path) { return None; }
    let hash = path.strip_prefix("theme-assets/")?.split('.').next()?;
    let file = dir.join(path);
    let bytes = match std::fs::read(&file) {
        Ok(bytes) if sha256_hex(&bytes) == hash => bytes,
        _ => {
            let bytes = download(path)?;
            if sha256_hex(&bytes) != hash { return None; }
            if let Some(parent) = file.parent() { let _ = std::fs::create_dir_all(parent); }
            let tmp = file.with_extension("part");
            if std::fs::write(&tmp, &bytes).is_ok() { let _ = std::fs::rename(&tmp, &file); }
            bytes
        }
    };
    decode_sprite(&bytes)
}

/// PNG / WebP / JPEG with size limits (no decompression bombs), reduced to MAX_SPRITE px.
fn decode_sprite(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = if image.width() > MAX_SPRITE || image.height() > MAX_SPRITE { image.resize(MAX_SPRITE, MAX_SPRITE, image::imageops::FilterType::Triangle) } else { image };
    let rgba = image.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("atm-theme-assets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn decode_reduces_big_images_and_refuses_garbage() {
        let image = decode_sprite(&png(512, 256)).unwrap();
        assert_eq!(image.resolution(), [128, 64]);
        assert_eq!(decode_sprite(&png(40, 30)).unwrap().resolution(), [40, 30]);
        assert!(decode_sprite(b"not an image").is_none());
        assert!(decode_sprite(&[]).is_none());
    }

    #[test]
    fn images_are_downloaded_once_and_checked() {
        let dir = temp_dir("cache");
        let bytes = png(16, 16);
        let path = format!("theme-assets/{}.png", sha256_hex(&bytes));
        let calls = Cell::new(0);
        let fetch = |_: &str| { calls.set(calls.get() + 1); Some(bytes.clone()) };
        assert_eq!(load_image(&dir, &path, fetch).unwrap().resolution(), [16, 16]);
        assert_eq!(calls.get(), 1);
        assert!(dir.join(&path).is_file());
        // Cached: no second download.
        assert!(load_image(&dir, &path, fetch).is_some());
        assert_eq!(calls.get(), 1);
        // Corrupt cache: downloaded again.
        std::fs::write(dir.join(&path), b"broken").unwrap();
        assert!(load_image(&dir, &path, fetch).is_some());
        assert_eq!(calls.get(), 2);
        // Bytes that don't match the name are refused and not cached.
        let other = format!("theme-assets/{}.png", "0".repeat(64));
        assert!(load_image(&dir, &other, fetch).is_none());
        assert!(!dir.join(&other).exists());
        // Failed download, or a path outside the contract.
        assert!(load_image(&dir, &format!("theme-assets/{}.webp", "1".repeat(64)), |_| None).is_none());
        assert!(load_image(&dir, "../secret.png", fetch).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn counts_scale_with_the_window() {
        let at = |w: f32, h: f32| scaled_count(100, Rect::from_min_size(Pos2::ZERO, vec2(w, h)));
        assert_eq!(at(1000.0, 580.0), 100);
        assert_eq!(at(400.0, 300.0), 50);
        assert_eq!(at(4000.0, 2000.0), 200);
        assert_eq!(scaled_count(0, Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 580.0))), 0);
    }

    #[test]
    fn every_kind_draws_without_panicking() {
        let mut mesh = Mesh::default();
        for kind in [Kind::Snow, Kind::Petals, Kind::Leaves, Kind::Confetti, Kind::Eggs, Kind::Stars, Kind::Sparkles, Kind::Fireflies, Kind::Bats, Kind::Embers] {
            let part = Part { x: 10.0, y: 10.0, v: 1.0, fx: 1.0, fy: 0.0, rot: 0.3, spin: 0.0, flip: 0.2, flip_speed: 1.0, size: 12.0, phase: 0.0, color: Color32::WHITE, var: 5 };
            for still in [false, true] { draw_part(&mut mesh, &part, kind, 0.5, 1.0, still, kind_colors(kind), true); }
        }
        assert!(!mesh.vertices.is_empty());
        assert!(mesh.indices.iter().all(|i| (*i as usize) < mesh.vertices.len()));
    }
}
