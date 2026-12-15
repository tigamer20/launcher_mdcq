//! CPU-generated textures of `design/anim-source.js` (glowSprite, DARK, featherTex, RAY, curtainTex, makeFrost).
//! `build()` runs on a background thread (pure CPU, returns `ColorImage`s); `upload()` runs on the UI thread.
//! The rasterizer is written by hand (no new crates): radial/linear gradients, polygon fill with coverage AA,
//! round-capped lines, composite ops 'source-over', 'lighter', 'destination-in', 'source-atop', 'screen',
//! 'saturation' as needed by the JS.
//!
//! Pixel model (like Canvas2D): f32 premultiplied RGBA in sRGB space (no linearisation), pixel centres at i + 0.5,
//! gradient stops interpolated in NON-premultiplied colour (Skia's canvas behaviour), gradients padded.
//! Random-dependent geometry is computed in f64 so it matches the JS doubles.
#![allow(dead_code)]
use super::canvas::Sprite;
use super::common::{Rgba, Rng, CX, CY, H, W};
use super::scene::Shard;
use eframe::egui::{self, pos2, Color32, ColorImage, Rect, TextureHandle, TextureOptions};

/// Indices into `ft`: the JS `FT` object keys.
pub const FT_P: usize = 0;
pub const FT_P2: usize = 1;
pub const FT_S: usize = 2;
pub const FT_S2: usize = 3;
pub const FT_C: usize = 4;

pub struct TexImages {
    /// JS `SPR` (48 px hard glow sprites), in `common::col::CK` order.
    pub spr: [ColorImage; 5],
    /// JS `GLO` (256 px soft glows), in `CK` order.
    pub glo: [ColorImage; 5],
    pub dark: ColorImage,
    /// JS `FT` feathers (48 x 320), see `FT_*`.
    pub ft: [ColorImage; 5],
    pub ray: ColorImage,
    /// JS `CURT` (1024 x 256, tile horizontally).
    pub curt: [ColorImage; 3],
    /// JS `FROST` made from the old launcher screenshot (1000 x 620).
    pub frost: ColorImage,
    /// The old launcher screenshot itself (JS `OLD`), 1000 x 620.
    pub old: ColorImage,
    /// JS `ATLAS`: every shard pre-composited by `mkS(false)` / `mkS(true)` (JS 141-157).
    pub shards: ShardAtlas,
}

/// Shard sprites packed into pages (JS packs one 2048-wide atlas; pages keep each texture at most 2048 x 2048).
pub struct ShardAtlas {
    pub pages: Vec<ColorImage>,
    /// Per shard (scene order): [unlit, lit] as (page, x, y, w, h) in pixels.
    pub slots: Vec<[(usize, usize, usize, usize, usize); 2]>,
}

/// `old_png`: bytes of `design/old-launcher.png`; `shards`: the scene's shards (baked into the shard atlas);
/// `max_side`: the GPU's maximum texture side (egui `max_texture_side`).
pub fn build(old_png: &[u8], shards: &[Shard], max_side: usize) -> TexImages {
    // JS 45-49: CK = white, ice, blue, mint, green (RGB table of JS 34)
    let rgb = CK_RGB;
    let spr_cv: Vec<Cv> = rgb.iter().map(|c| glow_sprite(*c, 48, true)).collect();
    let glo_cv: Vec<Cv> = rgb.iter().map(|c| glow_sprite(*c, 256, false)).collect();
    let old = decode_old(old_png);
    let old_cv = Cv::from_straight_rgba(old.0, old.1, &old.2);
    let frost_cv = make_frost(&old_cv);
    TexImages {
        spr: std::array::from_fn(|i| spr_cv[i].to_image()),
        glo: std::array::from_fn(|i| glo_cv[i].to_image()),
        dark: dark().to_image(),
        ft: std::array::from_fn(|i| feather_kind(i).to_image()),
        ray: ray().to_image(),
        // JS 82: CURT=[curtainTex(11,'green','blue'),curtainTex(23,'mint','ice'),curtainTex(37,'green','ice')]
        curt: std::array::from_fn(|i| {
            let (seed, lo, hi) = CURT_DEF[i];
            curtain(seed, lo, hi, &glo_cv).to_image()
        }),
        frost: frost_cv.to_image(),
        old: ColorImage::from_rgba_unmultiplied([old.0, old.1], &old.2),
        shards: shard_atlas(&frost_cv, shards, max_side),
    }
}

pub struct Textures {
    pub spr: [Sprite; 5],
    pub glo: [Sprite; 5],
    pub dark: Sprite,
    pub ft: [Sprite; 5],
    pub ray: Sprite,
    /// Must be uploaded with a REPEAT wrap mode horizontally is NOT required: render samples sub-rects inside 0..1024.
    pub curt: [Sprite; 3],
    pub frost: Sprite,
    pub old: Sprite,
    /// Per shard (scene order): [unlit, lit] sub-sprites of the shard atlas.
    pub shards: Vec<[Sprite; 2]>,
    /// Keeps the GPU textures alive.
    pub handles: Vec<TextureHandle>,
}

/// Upload every image (LINEAR filtering) and wrap them as full-texture sprites (`uv` = 0..1, `w/h` = pixel size).
pub fn upload(ctx: &egui::Context, images: TexImages) -> Textures {
    let mut handles = Vec::new();
    let mut up = |name: String, img: ColorImage| -> Sprite {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let handle = ctx.load_texture(name, img, TextureOptions::LINEAR);
        let s = Sprite { id: handle.id(), uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), w, h };
        handles.push(handle);
        s
    };
    let TexImages { spr, glo, dark, ft, ray, curt, frost, old, shards: atlas } = images;
    let mut i = 0;
    let spr = spr.map(|img| { i += 1; up(format!("rebirth-spr-{i}"), img) });
    let mut i = 0;
    let glo = glo.map(|img| { i += 1; up(format!("rebirth-glo-{i}"), img) });
    let dark = up("rebirth-dark".into(), dark);
    let mut i = 0;
    let ft = ft.map(|img| { i += 1; up(format!("rebirth-ft-{i}"), img) });
    let ray = up("rebirth-ray".into(), ray);
    let mut i = 0;
    let curt = curt.map(|img| { i += 1; up(format!("rebirth-curt-{i}"), img) });
    let frost = up("rebirth-frost".into(), frost);
    let old = up("rebirth-old".into(), old);
    let pages: Vec<Sprite> = atlas.pages.into_iter().enumerate().map(|(i, img)| up(format!("rebirth-shards-{i}"), img)).collect();
    let shards = atlas
        .slots
        .iter()
        .map(|slot| {
            slot.map(|(page, x, y, w, h)| {
                let pg = pages.get(page).copied().unwrap_or(Sprite { id: egui::TextureId::default(), uv: Rect::NOTHING, w: 1.0, h: 1.0 });
                let (u, v) = (x as f32 / pg.w, y as f32 / pg.h);
                Sprite { id: pg.id, uv: Rect::from_min_max(pos2(u, v), pos2(u + w as f32 / pg.w, v + h as f32 / pg.h)), w: w as f32, h: h as f32 }
            })
        })
        .collect();
    Textures { spr, glo, dark, ft, ray, curt, frost, old, shards, handles }
}

// ---------------------------------------------------------------------------------------------------------------
// Texture recipes (JS 29-101 and 88-104)

/// JS 34 RGB in CK order: white, ice, blue, mint, green.
const CK_RGB: [[u8; 3]; 5] = [[255, 255, 255], [207, 233, 255], [124, 196, 255], [125, 255, 178], [61, 220, 132]];
const WHITE: usize = 0;
const ICE: usize = 1;
const BLUE: usize = 2;
const MINT: usize = 3;
const GREEN: usize = 4;
const CURT_DEF: [(u32, usize, usize); 3] = [(11, GREEN, BLUE), (23, MINT, ICE), (37, GREEN, ICE)];

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Rgba { Rgba::rgba(r, g, b, a) }

/// JS 35-40 glowSprite(rgb, size, hard).
fn glow_sprite(c: [u8; 3], size: usize, hard: bool) -> Cv {
    let mut x = Cv::new(size, size);
    let r = size as f32 / 2.0;
    let [cr, cg, cb] = c;
    let stops = if hard {
        vec![(0.0, rgba(255, 255, 255, 1.0)), (0.12, rgba(cr, cg, cb, 0.95)), (0.3, rgba(cr, cg, cb, 0.28)), (1.0, rgba(cr, cg, cb, 0.0))]
    } else {
        vec![(0.0, rgba(cr, cg, cb, 1.0)), (0.25, rgba(cr, cg, cb, 0.55)), (0.55, rgba(cr, cg, cb, 0.16)), (1.0, rgba(cr, cg, cb, 0.0))]
    };
    let g = Fill::Radial { cx: r, cy: r, r0: 0.0, r1: r, stops: &stops };
    x.fill_rect(0.0, 0.0, size as f32, size as f32, &g);
    x
}

/// JS 47 DARK.
fn dark() -> Cv {
    let mut x = Cv::new(256, 256);
    let stops = [(0.0, rgba(3, 6, 10, 0.92)), (0.5, rgba(3, 6, 10, 0.62)), (1.0, rgba(3, 6, 10, 0.0))];
    x.fill_rect(0.0, 0.0, 256.0, 256.0, &Fill::Radial { cx: 128.0, cy: 128.0, r0: 0.0, r1: 128.0, stops: &stops });
    x
}

const FW: f64 = 48.0;
const FH: f64 = 320.0;

/// JS 72-77 FT = {P, P2, S, S2, C}.
fn feather_kind(i: usize) -> Cv {
    match i {
        FT_P => feather('P', rgba(170, 255, 210, 0.9), rgba(61, 220, 132, 0.6), rgba(124, 196, 255, 0.0)),
        FT_P2 => feather('P', rgba(190, 232, 255, 0.9), rgba(124, 196, 255, 0.6), rgba(125, 255, 178, 0.0)),
        FT_S => feather('S', rgba(125, 255, 178, 0.85), rgba(61, 220, 132, 0.55), rgba(124, 196, 255, 0.05)),
        FT_S2 => feather('S', rgba(207, 233, 255, 0.85), rgba(124, 196, 255, 0.55), rgba(61, 220, 132, 0.05)),
        _ => feather('C', rgba(235, 248, 255, 0.9), rgba(207, 233, 255, 0.55), rgba(125, 255, 178, 0.08)),
    }
}

/// S-curve of the rachis (JS 57 and 66).
fn feather_cx(v: f64) -> f64 { FW / 2.0 + FW * 0.07 * (v * std::f64::consts::PI * 1.2).sin() - FW * 0.03 * v }

/// JS 50-71 featherTex(kind, c0, c1, c2): 48 x 320.
fn feather(kind: char, c0: Rgba, c1: Rgba, c2: Rgba) -> Cv {
    use std::f64::consts::PI;
    let mut x = Cv::new(FW as usize, FH as usize);
    const N: usize = 48;
    // JS 52-58: half widths in f64 (sin(PI) must stay a tiny positive number like in JS)
    let pts: Vec<[f64; 3]> = (0..=N)
        .map(|i| {
            let v = i as f64 / N as f64;
            let hw = match kind {
                'P' => (PI * v.powf(0.62).min(1.0)).sin().powf(0.55) * if v > 0.8 { 1.0 - (v - 0.8) * 1.6 } else { 1.0 },
                'S' => (PI * (v.powf(0.5) * 0.5 + 0.5 * v).min(1.0)).sin().powf(0.3),
                _ => (PI * v.powf(0.45).min(1.0)).sin().powf(0.28),
            };
            [feather_cx(v), hw * FW * 0.46, FH - v * FH]
        })
        .collect();
    // JS 59: blade outline
    let mut poly = vec![[pts[0][0] as f32, FH as f32]];
    poly.extend(pts.iter().map(|p| [(p[0] + p[1] * 0.62) as f32, p[2] as f32]));
    poly.extend(pts.iter().rev().map(|p| [(p[0] - p[1]) as f32, p[2] as f32]));
    // JS 60-61
    let stops = [(0.0, rgba(255, 255, 255, 0.0)), (0.05, rgba(255, 255, 255, 0.95)), (0.2, c0), (0.62, c1), (1.0, c2)];
    x.fill_poly(&poly, &Fill::Linear { x0: 0.0, y0: FH as f32, x1: 0.0, y1: 0.0, stops: &stops });
    // JS 63: trailing-vane alpha falloff
    x.op = Op::DstIn;
    let h = [(0.0, rgba(0, 0, 0, 0.42)), (0.5, rgba(0, 0, 0, 0.9)), (1.0, rgba(0, 0, 0, 1.0))];
    x.fill_rect(0.0, 0.0, FW as f32, FH as f32, &Fill::Linear { x0: 0.0, y0: 0.0, x1: FW as f32, y1: 0.0, stops: &h });
    // JS 65-66: barbs (one path per y, butt caps)
    x.op = Op::Atop;
    let barb = Fill::Solid(rgba(255, 255, 255, 0.2));
    let mut y = FH * 0.95;
    while y > 10.0 {
        let v = 1.0 - y / FH;
        let cx = feather_cx(v);
        let segs = [Seg::new(cx, y, FW, y - 14.0, false, false), Seg::new(cx, y, 0.0, y - 18.0, false, false)];
        x.stroke(&segs, 1.0, &barb);
        y -= 8.0;
    }
    // JS 68-70: rachis (one polyline: butt ends, round-ish joins)
    x.op = Op::Over;
    let q = [(0.0, rgba(255, 255, 255, 0.0)), (0.06, rgba(255, 255, 255, 0.95)), (0.85, rgba(230, 248, 255, 0.15)), (1.0, rgba(230, 248, 255, 0.0))];
    let segs: Vec<Seg> = (0..N)
        .map(|i| Seg::new(pts[i][0], pts[i][2], pts[i + 1][0], pts[i + 1][2], i > 0, i + 1 < N))
        .collect();
    x.stroke(&segs, 1.6, &Fill::Linear { x0: 0.0, y0: FH as f32, x1: 0.0, y1: 0.0, stops: &q });
    x
}

/// JS 79-80 RAY: 32 x 512.
fn ray() -> Cv {
    let mut x = Cv::new(32, 512);
    let stops = [(0.0, rgba(220, 245, 255, 0.9)), (0.3, rgba(160, 220, 255, 0.3)), (1.0, rgba(125, 255, 178, 0.0))];
    let g = Fill::Linear { x0: 0.0, y0: 512.0, x1: 0.0, y1: 0.0, stops: &stops };
    x.fill_poly(&[[13.0, 512.0], [19.0, 512.0], [32.0, 0.0], [0.0, 0.0]], &g);
    x
}

/// JS 72-81 curtainTex(seed, lo, hi): 1024 x 256, `glo` in CK order.
fn curtain(seed: u32, lo: usize, hi: usize, glo: &[Cv]) -> Cv {
    const CW: f64 = 1024.0;
    const CH: f64 = 256.0;
    let mut x = Cv::new(CW as usize, CH as usize);
    let mut r = Rng::new(seed);
    let mut rr = || r.next_f64();
    x.op = Op::Lighter;
    let put = |x: &mut Cv, img: &Cv, cx: f64, y: f64, w: f64, h: f64, a: f64| {
        x.alpha = a as f32;
        for o in [-CW, 0.0, CW] {
            x.draw_image(img, (cx + o - w / 2.0) as f32, y as f32, w as f32, h as f32);
        }
    };
    // JS 75: argument order = cx, w, h, then y's R(), then alpha's R()
    for _ in 0..70 {
        let cx = rr() * CW;
        let w = 24.0 + rr() * 70.0;
        let h = 150.0 + rr() * 110.0;
        let y = CH - h - 10.0 + rr() * 20.0;
        let a = 0.10 + rr() * 0.14;
        put(&mut x, &glo[hi], cx, y, w, h * 1.1, a);
    }
    // JS 76
    for _ in 0..80 {
        let cx = rr() * CW;
        let w = 20.0 + rr() * 56.0;
        let h = 80.0 + rr() * 90.0;
        let a = 0.12 + rr() * 0.18;
        put(&mut x, &glo[lo], cx, CH - h - 4.0, w, h, a);
    }
    // JS 77
    for i in 0..60 {
        let cx = rr() * CW;
        let w = 26.0 + rr() * 60.0;
        let h = 24.0 + rr() * 30.0;
        let y = CH - h - 8.0 + rr() * 8.0;
        let a = 0.12 + rr() * 0.16;
        put(&mut x, &glo[if i % 3 != 0 { lo } else { WHITE }], cx, y, w, h, a);
    }
    // JS 78
    x.alpha = 1.0;
    x.op = Op::DstIn;
    let stops = [(0.0, rgba(0, 0, 0, 0.0)), (0.35, rgba(0, 0, 0, 0.55)), (0.86, rgba(0, 0, 0, 1.0)), (1.0, rgba(0, 0, 0, 0.0))];
    x.fill_rect(0.0, 0.0, CW as f32, CH as f32, &Fill::Linear { x0: 0.0, y0: 0.0, x1: 0.0, y1: CH as f32, stops: &stops });
    x
}

/// JS `Number.prototype.toFixed(2)` then parsed back by the colour parser.
fn to_fixed2(v: f64) -> f32 {
    let s = format!("{v:.2}");
    let mut r: f64 = s.parse().unwrap_or(v);
    // Rust rounds exact decimal ties to even, JS picks the larger value.
    let t = v * 200.0;
    if t.fract() == 0.0 && (t as i64) % 2 != 0 && t / 200.0 == v { r = (t + 1.0) / 200.0; }
    r as f32
}

/// JS 89-104 makeFrost(OLD).
fn make_frost(img: &Cv) -> Cv {
    let (w, h) = (W as f64, H as f64);
    let mut x = Cv::new(W as usize, H as usize);
    let mut r = Rng::new(7);
    x.draw_image(img, 0.0, 0.0, W, H);
    // JS 92-94
    x.op = Op::Saturation;
    x.alpha = 0.75;
    x.fill_rect(0.0, 0.0, W, H, &Fill::Solid(rgba(0x80, 0x80, 0x80, 1.0)));
    x.alpha = 1.0;
    x.op = Op::Screen;
    x.fill_rect(0.0, 0.0, W, H, &Fill::Solid(rgba(70, 130, 190, 0.42)));
    x.op = Op::Lighter;
    x.fill_rect(0.0, 0.0, W, H, &Fill::Solid(rgba(10, 36, 64, 0.25)));
    // JS 95-97
    x.op = Op::Over;
    let stops = [(0.0, rgba(220, 240, 255, 0.05)), (0.6, rgba(220, 240, 255, 0.18)), (1.0, rgba(235, 248, 255, 0.6))];
    x.fill_rect(0.0, 0.0, W, H, &Fill::Radial { cx: CX, cy: CY, r0: 120.0, r1: 640.0, stops: &stops });
    // JS 98-101: recursive branches, one path (= one coverage union) per i
    fn br(segs: &mut Vec<Seg>, r: &mut Rng, px: f64, py: f64, a: f64, len: f64, d: i32) {
        let (ex, ey) = (px + a.cos() * len, py + a.sin() * len);
        segs.push(Seg::new(px, py, ex, ey, true, true));
        if d <= 0 { return; }
        for m in 1..=3 {
            let f = m as f64 / 4.0;
            let (qx, qy) = (px + (ex - px) * f, py + (ey - py) * f);
            let l = len * 0.42 * (1.0 - m as f64 * 0.17);
            br(segs, r, qx, qy, a + 1.05, l, d - 1);
            br(segs, r, qx, qy, a - 1.05, l, d - 1);
        }
        let na = a + (r.next_f64() - 0.5) * 0.5;
        br(segs, r, ex, ey, na, len * 0.62, d - 1);
    }
    let mut segs = Vec::with_capacity(400);
    for _ in 0..170 {
        let e = r.next_f64();
        let (px, py);
        if e < 0.25 { px = r.next_f64() * w; py = r.next_f64() * 60.0; }
        else if e < 0.5 { px = r.next_f64() * w; py = h - r.next_f64() * 60.0; }
        else if e < 0.7 { px = r.next_f64() * 70.0; py = r.next_f64() * h; }
        else if e < 0.9 { px = w - r.next_f64() * 70.0; py = r.next_f64() * h; }
        else { px = r.next_f64() * w; py = r.next_f64() * h; }
        let a = (CY as f64 - py).atan2(CX as f64 - px) + (r.next_f64() - 0.5) * 1.6;
        let len = 22.0 + r.next_f64() * 38.0;
        segs.clear();
        br(&mut segs, &mut r, px, py, a, len, 3);
        let alpha = to_fixed2(0.16 + r.next_f64() * 0.2);
        let lw = 0.6 + r.next_f64() * 0.7;
        x.stroke(&segs, lw as f32, &Fill::Solid(Rgba(236.0 / 255.0, 248.0 / 255.0, 1.0, alpha)));
    }
    // JS 102: sparkles (fillStyle's R() first, then size, then position)
    for _ in 0..500 {
        let a = to_fixed2(r.next_f64() * 0.5);
        let s = r.next_f64() * 1.8 + 0.4;
        let px = r.next_f64() * w;
        let py = r.next_f64() * h;
        x.fill_rect(px as f32, py as f32, s as f32, s as f32, &Fill::Solid(Rgba(1.0, 1.0, 1.0, a)));
    }
    x
}

/// Decode the old launcher screenshot to straight RGBA8 at 1000 x 620; a night-blue placeholder if it is unreadable.
/// The old launcher screenshot alone (JS `OLD`), decoded synchronously: shown while the other textures are built.
pub fn old_image(old_png: &[u8]) -> ColorImage {
    let (w, h, rgba) = decode_old(old_png);
    ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

fn decode_old(png: &[u8]) -> (usize, usize, Vec<u8>) {
    let (w, h) = (W as u32, H as u32);
    match image::load_from_memory(png) {
        Ok(img) => {
            let mut rgba = img.to_rgba8();
            if rgba.dimensions() != (w, h) {
                rgba = image::imageops::resize(&rgba, w, h, image::imageops::FilterType::Triangle);
            }
            (w as usize, h as usize, rgba.into_raw())
        }
        Err(_) => (w as usize, h as usize, [5u8, 7, 10, 255].repeat((w * h) as usize)),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Software rasterizer

type Px4 = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op { Over, Lighter, DstIn, Atop, Screen, Saturation }

enum Fill<'a> {
    Solid(Rgba),
    Linear { x0: f32, y0: f32, x1: f32, y1: f32, stops: &'a [(f32, Rgba)] },
    Radial { cx: f32, cy: f32, r0: f32, r1: f32, stops: &'a [(f32, Rgba)] },
}

fn premul(c: Rgba) -> Px4 { [c.0 * c.3, c.1 * c.3, c.2 * c.3, c.3] }

/// Colour at gradient offset `t` (padded), interpolated in straight alpha then premultiplied.
fn stop_at(stops: &[(f32, Rgba)], t: f32) -> Px4 {
    let (first, last) = match (stops.first(), stops.last()) {
        (Some(f), Some(l)) => (f, l),
        _ => return [0.0; 4],
    };
    if t <= first.0 { return premul(first.1); }
    if t >= last.0 { return premul(last.1); }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let span = b.0 - a.0;
            let f = if span > 0.0 { (t - a.0) / span } else { 1.0 };
            return premul(a.1.lerp(b.1, f));
        }
    }
    premul(last.1)
}

impl Fill<'_> {
    fn at(&self, x: f32, y: f32) -> Px4 {
        match self {
            Fill::Solid(c) => premul(*c),
            Fill::Linear { x0, y0, x1, y1, stops } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 0.0 { ((x - x0) * dx + (y - y0) * dy) / l2 } else { 0.0 };
                stop_at(stops, t)
            }
            Fill::Radial { cx, cy, r0, r1, stops } => {
                let d = ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
                let t = if r1 > r0 { (d - r0) / (r1 - r0) } else { 0.0 };
                stop_at(stops, t)
            }
        }
    }
}

/// One stroked segment; `round0/1` = round cap (or join) at that end, else butt.
#[derive(Clone, Copy, Debug)]
struct Seg { ax: f32, ay: f32, bx: f32, by: f32, round0: bool, round1: bool }
impl Seg {
    fn new(ax: f64, ay: f64, bx: f64, by: f64, round0: bool, round1: bool) -> Self {
        Seg { ax: ax as f32, ay: ay as f32, bx: bx as f32, by: by as f32, round0, round1 }
    }
}

/// Coverage of a pixel box by a band of half width `hw` at distance `d` (1-D box filter, also right for hw < 0.5).
fn band(d: f32, hw: f32) -> f32 { ((d + 0.5).min(hw) - (d - 0.5).max(-hw)).clamp(0.0, 1.0) }

/// Overlap length of [a0, a1] and [b0, b1].
fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 { (a1.min(b1) - a0.max(b0)).max(0.0) }

/// A coverage mask over a canvas-clipped pixel box.
struct Mask { x0: usize, y0: usize, w: usize, h: usize, cov: Vec<f32> }

impl Mask {
    /// Pixel box of the float rect, clipped to the canvas; `None` when empty.
    fn new(cw: usize, ch: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Mask> {
        let ix0 = x0.floor().max(0.0) as usize;
        let iy0 = y0.floor().max(0.0) as usize;
        let ix1 = (x1.ceil().max(0.0) as usize).min(cw);
        let iy1 = (y1.ceil().max(0.0) as usize).min(ch);
        if !(x1 > x0 && y1 > y0) || ix1 <= ix0 || iy1 <= iy0 { return None; }
        let (w, h) = (ix1 - ix0, iy1 - iy0);
        Some(Mask { x0: ix0, y0: iy0, w, h, cov: vec![0.0; w * h] })
    }
}

/// A Canvas2D-like f32 premultiplied buffer with globalAlpha and globalCompositeOperation.
#[derive(Clone)]
struct Cv { w: usize, h: usize, px: Vec<Px4>, alpha: f32, op: Op, clip: Option<Vec<f32>> }

impl Cv {
    fn new(w: usize, h: usize) -> Self { Cv { w, h, px: vec![[0.0; 4]; w * h], alpha: 1.0, op: Op::Over, clip: None } }

    fn from_straight_rgba(w: usize, h: usize, rgba: &[u8]) -> Self {
        let mut c = Cv::new(w, h);
        for (p, s) in c.px.iter_mut().zip(rgba.chunks_exact(4)) {
            let a = s[3] as f32 / 255.0;
            *p = [s[0] as f32 / 255.0 * a, s[1] as f32 / 255.0 * a, s[2] as f32 / 255.0 * a, a];
        }
        c
    }

    fn to_image(&self) -> ColorImage {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let px = self.px.iter().map(|p| {
            let a = q(p[3]);
            Color32::from_rgba_premultiplied(q(p[0]).min(a), q(p[1]).min(a), q(p[2]).min(a), a)
        });
        ColorImage::new([self.w, self.h], px.collect())
    }

    /// Composite a premultiplied source colour (coverage and globalAlpha already applied) onto pixel `i`.
    fn put(&mut self, i: usize, s: Px4) {
        let d = &mut self.px[i];
        let sa = s[3];
        match self.op {
            Op::DstIn => { for c in d.iter_mut() { *c *= sa; } }
            _ if sa <= 0.0 => {}
            Op::Over => { for k in 0..4 { d[k] = s[k] + d[k] * (1.0 - sa); } }
            Op::Lighter => { for k in 0..4 { d[k] = (s[k] + d[k]).min(1.0); } }
            Op::Atop => { let da = d[3]; for k in 0..3 { d[k] = s[k] * da + d[k] * (1.0 - sa); } }
            Op::Screen | Op::Saturation => {
                // W3C compositing: Cs' = (1 - ab) Cs + ab B(Cb, Cs), then source-over
                let da = d[3];
                let cs = [s[0] / sa, s[1] / sa, s[2] / sa];
                let cb = if da > 0.0 { [d[0] / da, d[1] / da, d[2] / da] } else { [0.0; 3] };
                let b = if self.op == Op::Screen {
                    [cb[0] + cs[0] - cb[0] * cs[0], cb[1] + cs[1] - cb[1] * cs[1], cb[2] + cs[2] - cb[2] * cs[2]]
                } else {
                    set_lum(set_sat(cb, sat(cs)), lum(cb))
                };
                for k in 0..3 { d[k] = sa * ((1.0 - da) * cs[k] + da * b[k]) + (1.0 - sa) * d[k]; }
                d[3] = sa + da * (1.0 - sa);
            }
        }
    }

    /// Paint `fill` through a coverage mask. 'destination-in' is unbounded: it also clears outside the mask.
    fn paint_mask(&mut self, m: &Mask, fill: &Fill) {
        let alpha = self.alpha;
        if self.op == Op::DstIn {
            for y in 0..self.h {
                for x in 0..self.w {
                    let inside = x >= m.x0 && x < m.x0 + m.w && y >= m.y0 && y < m.y0 + m.h;
                    let cov = if inside { m.cov[(y - m.y0) * m.w + x - m.x0] } else { 0.0 };
                    let c = fill.at(x as f32 + 0.5, y as f32 + 0.5);
                    self.put(y * self.w + x, [0.0, 0.0, 0.0, c[3] * cov * alpha]);
                }
            }
            return;
        }
        for my in 0..m.h {
            let y = m.y0 + my;
            for mx in 0..m.w {
                let x = m.x0 + mx;
                let clip = self.clip.as_ref().map_or(1.0, |c| c[y * self.w + x]);
                let cov = m.cov[my * m.w + mx] * alpha * clip;
                if cov <= 0.0 { continue; }
                let c = fill.at(x as f32 + 0.5, y as f32 + 0.5);
                self.put(y * self.w + x, [c[0] * cov, c[1] * cov, c[2] * cov, c[3] * cov]);
            }
        }
    }

    /// JS fillRect, with fractional edge coverage.
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: &Fill) {
        let Some(mut m) = Mask::new(self.w, self.h, x, y, x + w, y + h) else {
            if self.op == Op::DstIn { self.px.iter_mut().for_each(|p| *p = [0.0; 4]); }
            return;
        };
        for my in 0..m.h {
            let py = (m.y0 + my) as f32;
            let cy = overlap(py, py + 1.0, y, y + h);
            for mx in 0..m.w {
                let px = (m.x0 + mx) as f32;
                m.cov[my * m.w + mx] = cy * overlap(px, px + 1.0, x, x + w);
            }
        }
        self.paint_mask(&m, fill);
    }

    /// Fill a closed polygon (non-zero rule): 4 sub-scanlines per row, exact horizontal span coverage.
    fn fill_poly(&mut self, pts: &[[f32; 2]], fill: &Fill) {
        if let Some(m) = self.poly_mask(pts) { self.paint_mask(&m, fill); }
    }

    /// Coverage mask of a closed polygon (non-zero rule), see `fill_poly`.
    fn poly_mask(&self, pts: &[[f32; 2]]) -> Option<Mask> {
        if pts.len() < 3 { return None; }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in pts { x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]); }
        let mut m = Mask::new(self.w, self.h, x0, y0, x1, y1)?;
        let mut xs: Vec<(f32, i32)> = Vec::new();
        for my in 0..m.h {
            for k in 0..4 {
                let y = (m.y0 + my) as f32 + (k as f32 + 0.5) / 4.0;
                xs.clear();
                for i in 0..pts.len() {
                    let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                    if p[1] == q[1] { continue; }
                    let (lo, hi, dir) = if p[1] < q[1] { (p[1], q[1], 1) } else { (q[1], p[1], -1) };
                    if y >= lo && y < hi { xs.push((p[0] + (y - p[1]) * (q[0] - p[0]) / (q[1] - p[1]), dir)); }
                }
                xs.sort_by(|a, b| a.0.total_cmp(&b.0));
                let row = &mut m.cov[my * m.w..(my + 1) * m.w];
                let mut wind = 0;
                let mut prev = 0.0;
                for &(x, d) in &xs {
                    if wind != 0 { add_span(row, prev - m.x0 as f32, x - m.x0 as f32, 0.25); }
                    wind += d;
                    prev = x;
                }
            }
        }
        Some(m)
    }

    /// Stroke one path: the coverage of all its segments is unioned (max) so overlaps do not double the alpha,
    /// then painted once, like a canvas stroke().
    fn stroke(&mut self, segs: &[Seg], width: f32, fill: &Fill) {
        if segs.is_empty() { return; }
        let hw = width / 2.0;
        let pad = hw + 1.0;
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in segs {
            x0 = x0.min(s.ax.min(s.bx)); y0 = y0.min(s.ay.min(s.by));
            x1 = x1.max(s.ax.max(s.bx)); y1 = y1.max(s.ay.max(s.by));
        }
        let Some(mut m) = Mask::new(self.w, self.h, x0 - pad, y0 - pad, x1 + pad, y1 + pad) else { return };
        for s in segs { seg_cov(&mut m, s, hw); }
        self.paint_mask(&m, fill);
    }

    /// Bilinear sample at a point of the image (pixel centres at i + 0.5), clamped to the edges.
    fn sample(&self, u: f32, v: f32) -> Px4 {
        let (fx, fy) = (u - 0.5, v - 0.5);
        let (ix, iy) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - ix, fy - iy);
        let cx = |i: f32| (i.max(0.0) as usize).min(self.w - 1);
        let cy = |i: f32| (i.max(0.0) as usize).min(self.h - 1);
        let (x0, x1, y0, y1) = (cx(ix), cx(ix + 1.0), cy(iy), cy(iy + 1.0));
        let (a, b, c, d) = (self.px[y0 * self.w + x0], self.px[y0 * self.w + x1], self.px[y1 * self.w + x0], self.px[y1 * self.w + x1]);
        let mut o = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bot = c[k] + (d[k] - c[k]) * tx;
            o[k] = top + (bot - top) * ty;
        }
        o
    }

    /// JS drawImage(img, dx, dy, dw, dh): bilinear, fractional edge coverage, globalAlpha and the current op.
    fn draw_image(&mut self, img: &Cv, dx: f32, dy: f32, dw: f32, dh: f32) {
        if img.w == 0 || img.h == 0 { return; }
        let Some(m) = Mask::new(self.w, self.h, dx, dy, dx + dw, dy + dh) else { return };
        let (sw, sh) = (img.w as f32, img.h as f32);
        let cols: Vec<(f32, f32)> = (0..m.w)
            .map(|mx| {
                let px = (m.x0 + mx) as f32;
                ((px + 0.5 - dx) / dw * sw, overlap(px, px + 1.0, dx, dx + dw))
            })
            .collect();
        for my in 0..m.h {
            let py = (m.y0 + my) as f32;
            let v = (py + 0.5 - dy) / dh * sh;
            let cy = overlap(py, py + 1.0, dy, dy + dh) * self.alpha;
            for (mx, &(u, cx)) in cols.iter().enumerate() {
                let i = (m.y0 + my) * self.w + m.x0 + mx;
                let cov = cx * cy * self.clip.as_ref().map_or(1.0, |c| c[i]);
                if cov <= 0.0 { continue; }
                let s = img.sample(u, v);
                if s[3] <= 0.0 { continue; }
                self.put(i, [s[0] * cov, s[1] * cov, s[2] * cov, s[3] * cov]);
            }
        }
    }
}

/// Add `weight` x the exact horizontal coverage of [a, b] (row-local x) to a mask row.
fn add_span(row: &mut [f32], a: f32, b: f32, weight: f32) {
    let n = row.len() as f32;
    let (a, b) = (a.clamp(0.0, n), b.clamp(0.0, n));
    if b <= a { return; }
    let (ia, ib) = (a.floor() as usize, b.floor() as usize);
    if ia == ib {
        row[ia.min(row.len() - 1)] += (b - a) * weight;
        return;
    }
    row[ia] += (ia as f32 + 1.0 - a) * weight;
    for c in &mut row[ia + 1..ib] { *c += weight; }
    if ib < row.len() { row[ib] += (b - ib as f32) * weight; }
}

/// Union (max) the coverage of one stroked segment into the mask.
fn seg_cov(m: &mut Mask, s: &Seg, hw: f32) {
    let pad = hw + 1.0;
    let (dx, dy) = (s.bx - s.ax, s.by - s.ay);
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 && !(s.round0 || s.round1) { return; } // a zero-length butt segment draws nothing
    let (ux, uy) = if len > 0.0 { (dx / len, dy / len) } else { (1.0, 0.0) };
    let bx0 = ((s.ax.min(s.bx) - pad).floor() - m.x0 as f32).max(0.0) as usize;
    let by0 = ((s.ay.min(s.by) - pad).floor() - m.y0 as f32).max(0.0) as usize;
    let bx1 = (((s.ax.max(s.bx) + pad).ceil() - m.x0 as f32).max(0.0) as usize).min(m.w);
    let by1 = (((s.ay.max(s.by) + pad).ceil() - m.y0 as f32).max(0.0) as usize).min(m.h);
    for my in by0..by1 {
        let py = (m.y0 + my) as f32 + 0.5 - s.ay;
        for mx in bx0..bx1 {
            let px = (m.x0 + mx) as f32 + 0.5 - s.ax;
            let t = px * ux + py * uy; // along the segment
            let n = (px * uy - py * ux).abs(); // across
            let d = if t < 0.0 {
                if s.round0 { (t * t + n * n).sqrt() } else { n }
            } else if t > len {
                if s.round1 { ((t - len) * (t - len) + n * n).sqrt() } else { n }
            } else {
                n
            };
            let mut c = band(d, hw);
            if !s.round0 { c *= (t + 0.5).clamp(0.0, 1.0); }
            if !s.round1 { c *= (len - t + 0.5).clamp(0.0, 1.0); }
            let slot = &mut m.cov[my * m.w + mx];
            if c > *slot { *slot = c; }
        }
    }
}

/// JS 141-148 mkS(lit): FROST clipped to the stage rect and the shard polygon, then the overlay fills and the outline,
/// composited source-over into one sprite of the shard's bbox (bx, by, bw, bh).
fn shard_sprite(frost: &Cv, sh: &Shard, lit: bool) -> Cv {
    let (w, h) = (sh.bw.max(1.0) as usize, sh.bh.max(1.0) as usize);
    let (bx, by) = (sh.bx, sh.by);
    let mut x = Cv::new(w, h);
    // JS 141-142: rect(0,0,W,H) clip, then the polygon clip (anti-aliased masks multiply)
    let local: Vec<[f32; 2]> = sh.poly.iter().map(|p| [p[0] - bx, p[1] - by]).collect();
    let mut clip = vec![0.0f32; w * h];
    if let Some(m) = x.poly_mask(&local) {
        for my in 0..m.h {
            let py = (m.y0 + my) as f32;
            let cy = overlap(py, py + 1.0, -by, H - by);
            for mx in 0..m.w {
                let px = (m.x0 + mx) as f32;
                let cx = overlap(px, px + 1.0, -bx, W - bx);
                clip[(m.y0 + my) * w + m.x0 + mx] = m.cov[my * m.w + mx].min(1.0) * cx * cy;
            }
        }
    }
    x.clip = Some(clip);
    // JS 143
    x.draw_image(frost, -bx, -by, W, H);
    let (wf, hf) = (w as f32, h as f32);
    let n = local.len();
    let segs: Vec<Seg> = (0..n)
        .map(|i| {
            let (p, q) = (local[i], local[(i + 1) % n]);
            Seg::new(p[0] as f64, p[1] as f64, q[0] as f64, q[1] as f64, true, true)
        })
        .collect();
    if lit {
        // JS 144-145
        x.fill_rect(0.0, 0.0, wf, hf, &Fill::Solid(rgba(215, 240, 255, 0.16)));
        let stops = [(0.0, rgba(255, 255, 255, 0.5)), (0.5, rgba(160, 220, 255, 0.05)), (1.0, rgba(125, 255, 178, 0.25))];
        x.fill_rect(0.0, 0.0, wf, hf, &Fill::Linear { x0: 0.0, y0: 0.0, x1: wf, y1: hf, stops: &stops });
        x.stroke(&segs, 3.0, &Fill::Solid(rgba(255, 255, 255, 0.95)));
    } else {
        // JS 146-147
        let stops = [(0.0, rgba(255, 255, 255, 0.22)), (0.5, rgba(255, 255, 255, 0.0)), (1.0, rgba(180, 220, 255, 0.14))];
        x.fill_rect(0.0, 0.0, wf, hf, &Fill::Linear { x0: 0.0, y0: 0.0, x1: wf, y1: hf, stops: &stops });
        x.stroke(&segs, 2.2, &Fill::Solid(rgba(230, 248, 255, 0.7)));
    }
    x.clip = None;
    x
}

/// JS 155-157: shelf-pack every shard's [unlit, lit] pair, tallest first, with a 1 px gap. Pages are square, 4096
/// when the GPU allows it (one page: all shards batch into one mesh), else 2048 (two pages).
fn shard_atlas(frost: &Cv, shards: &[Shard], max_side: usize) -> ShardAtlas {
    let side = if max_side >= 4096 { 4096 } else { 2048 };
    let (aw, ah) = (side, side);
    let sprites: Vec<[Cv; 2]> = shards.iter().map(|sh| [shard_sprite(frost, sh, false), shard_sprite(frost, sh, true)]).collect();
    let mut order: Vec<usize> = (0..sprites.len()).collect();
    order.sort_by(|&a, &b| sprites[b][0].h.cmp(&sprites[a][0].h));
    let mut slots = vec![[(0, 0, 0, 0, 0); 2]; sprites.len()];
    let (mut page, mut ax, mut ay, mut rh) = (0usize, 0usize, 0usize, 0usize);
    let mut used: Vec<usize> = vec![0];
    for &i in &order {
        let (w, h) = (sprites[i][0].w, sprites[i][0].h);
        let iw = (2 * (w + 1)).min(aw);
        if ax + iw > aw { ax = 0; ay += rh; rh = 0; }
        if ay + h + 1 > ah { page += 1; used.push(0); ax = 0; ay = 0; rh = 0; }
        slots[i] = [(page, ax, ay, w, h), (page, ax + w + 1, ay, w, h)];
        ax += iw;
        rh = rh.max(h + 1);
        used[page] = used[page].max(ay + rh);
    }
    let mut pages: Vec<Cv> = used.iter().map(|&hh| Cv::new(aw, hh.clamp(1, ah))).collect();
    for (i, pair) in sprites.iter().enumerate() {
        for (k, sp) in pair.iter().enumerate() {
            let (pg, x0, y0, w, h) = slots[i][k];
            let dst = &mut pages[pg];
            for yy in 0..h.min(dst.h.saturating_sub(y0)) {
                for xx in 0..w.min(dst.w.saturating_sub(x0)) {
                    dst.px[(y0 + yy) * dst.w + x0 + xx] = sp.px[yy * sp.w + xx];
                }
            }
        }
    }
    ShardAtlas { pages: pages.iter().map(Cv::to_image).collect(), slots }
}

// W3C non-separable blend helpers (compositing spec, "saturation").
fn lum(c: [f32; 3]) -> f32 { 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] }
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut o = c;
    if n < 0.0 { for v in &mut o { *v = l + (*v - l) * l / (l - n); } }
    if x > 1.0 { for v in &mut o { *v = l + (*v - l) * (1.0 - l) / (x - l); } }
    o
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] { let d = l - lum(c); clip_color([c[0] + d, c[1] + d, c[2] + d]) }
fn sat(c: [f32; 3]) -> f32 { c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]) }
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (lo, mid, hi) = (idx[0], idx[1], idx[2]);
    let mut o = [0.0; 3];
    if c[hi] > c[lo] {
        o[mid] = (c[mid] - c[lo]) * s / (c[hi] - c[lo]);
        o[hi] = s;
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(img: &ColorImage, x: usize, y: usize) -> f32 { img.pixels()[y * img.width() + x].a() as f32 / 255.0 }

    fn hash(img: &ColorImage) -> u64 {
        // FNV-1a over the premultiplied bytes
        let mut h: u64 = 0xcbf29ce484222325;
        for p in img.pixels() {
            for b in p.to_array() { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
        }
        h
    }

    #[test]
    fn glow_sprite_matches_stops() {
        let spr = glow_sprite(CK_RGB[BLUE], 48, true).to_image();
        // centre pixel: t = 0.707/24 between stop 0 (a=1) and .12 (a=.95)
        let c = alpha(&spr, 24, 24);
        assert!((c - (1.0 - 0.05 * (0.5f32.sqrt() / 24.0) / 0.12)).abs() < 0.01, "{c}");
        // between stops .12 (.95) and .3 (.28): pixel centre 6.5 px right, 0.5 px down from the centre
        let t = alpha(&spr, 24 + 6, 24);
        let d = (6.5f32 * 6.5 + 0.25).sqrt() / 24.0;
        let expect = 0.95 + (0.28 - 0.95) * (d - 0.12) / 0.18;
        assert!((t - expect).abs() < 0.01, "{t} vs {expect}");
        assert_eq!(alpha(&spr, 0, 0), 0.0);
        assert!(alpha(&spr, 0, 24) < 0.02);
        let glo = glow_sprite(CK_RGB[GREEN], 256, false).to_image();
        assert!(alpha(&glo, 128, 128) > 0.98);
        assert_eq!(alpha(&glo, 0, 0), 0.0);
        let mid = alpha(&glo, 128 + 32, 128); // t ~ .25 -> .55
        assert!((mid - 0.55).abs() < 0.02, "{mid}");
    }

    #[test]
    fn feather_tip_clear_blade_visible() {
        for i in 0..5 {
            let f = feather_kind(i).to_image();
            assert_eq!([f.width(), f.height()], [48, 320]);
            let top: f32 = (0..48).map(|x| alpha(&f, x, 0)).fold(0.0, f32::max);
            // the tip stop is at most .08 (FT C) and the blade is only a few px wide there
            assert!(top < 0.06, "feather {i} tip alpha {top}");
            let mid: f32 = (0..48).map(|x| alpha(&f, x, 200)).fold(0.0, f32::max);
            assert!(mid > 0.3, "feather {i} mid alpha {mid}");
        }
    }

    #[test]
    fn curtain_is_deterministic() {
        let glo: Vec<Cv> = CK_RGB.iter().map(|c| glow_sprite(*c, 256, false)).collect();
        let a = curtain(11, GREEN, BLUE, &glo).to_image();
        let b = curtain(11, GREEN, BLUE, &glo).to_image();
        assert_eq!([a.width(), a.height()], [1024, 256]);
        assert_eq!(hash(&a), hash(&b));
        assert_ne!(hash(&a), hash(&curtain(23, MINT, ICE, &glo).to_image()));
        // fully faded at the top row and the bottom row, visible near the hem
        assert!((0..1024).all(|x| alpha(&a, x, 0) < 0.01));
        assert!((0..1024).any(|x| alpha(&a, x, 220) > 0.2));
    }

    #[test]
    fn frost_size_and_old_fallback() {
        let old = decode_old(b"not a png");
        assert_eq!((old.0, old.1, old.2.len()), (1000, 620, 1000 * 620 * 4));
        let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/design/old-launcher.png")).unwrap_or_default();
        let old = decode_old(&png);
        let cv = Cv::from_straight_rgba(old.0, old.1, &old.2);
        let frost = make_frost(&cv).to_image();
        assert_eq!([frost.width(), frost.height()], [1000, 620]);
        assert!(frost.pixels().iter().all(|p| p.a() == 255));
    }

    #[test]
    fn saturation_greys_and_fixed() {
        let mut c = Cv::new(1, 1);
        c.px[0] = [1.0, 0.0, 0.0, 1.0];
        c.op = Op::Saturation;
        c.fill_rect(0.0, 0.0, 1.0, 1.0, &Fill::Solid(rgba(128, 128, 128, 1.0)));
        let p = c.px[0];
        assert!((p[0] - 0.3).abs() < 1e-5 && (p[1] - 0.3).abs() < 1e-5 && (p[2] - 0.3).abs() < 1e-5, "{p:?}");
        assert_eq!(to_fixed2(0.125), 0.13);
        assert_eq!(to_fixed2(0.2049), 0.2);
    }

    #[test]
    fn shard_sprite_is_clipped_and_lit_is_brighter() {
        let mut frost = Cv::new(W as usize, H as usize);
        frost.fill_rect(0.0, 0.0, W, H, &Fill::Solid(rgba(150, 150, 150, 1.0)));
        // a triangle crossing the left stage border: bbox like makeShards (floor(max(0,x0))-2 ...)
        let sh = Shard { poly: vec![[-20.0, 10.0], [40.0, 10.0], [10.0, 50.0]], bx: -2.0, by: 8.0, bw: 44.0, bh: 44.0, ..Shard::default() };
        let (u, l) = (shard_sprite(&frost, &sh, false), shard_sprite(&frost, &sh, true));
        assert_eq!((u.w, u.h), (44, 44));
        // outside the polygon (bottom-right corner) and left of the stage (x < 0) stay transparent
        assert_eq!(u.px[43 * 44 + 43][3], 0.0);
        assert_eq!(u.px[20 * 44][3], 0.0);
        // inside: opaque, and the lit version is lighter but never above 1
        let i = 15 * 44 + 14;
        assert!(u.px[i][3] > 0.99 && l.px[i][0] > u.px[i][0] && l.px[i][0] <= 1.0);
        let atlas = shard_atlas(&frost, &[sh.clone(), sh], 2048);
        assert_eq!(atlas.slots.len(), 2);
        assert!(atlas.pages.iter().all(|p| p.width() <= 2048 && p.height() <= 2048));
    }

    /// Writes every texture as PNG to the temp dir (unpremultiplied) for a visual check.
    #[test]
    #[ignore]
    fn dump_textures_png() {
        let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/design/old-launcher.png")).expect("old-launcher.png");
        let t0 = std::time::Instant::now();
        let scene = super::super::scene::Scene::build();
        let t = build(&png, &scene.shards, 4096);
        eprintln!("build: {:?}, {} shard page(s)", t0.elapsed(), t.shards.pages.len());
        let dir = std::env::temp_dir().join("rebirth-tex");
        std::fs::create_dir_all(&dir).expect("dir");
        let save = |name: &str, img: &ColorImage| {
            let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
            let out = image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, raw).expect("size");
            out.save(dir.join(format!("{name}.png"))).expect("save");
        };
        for (i, img) in t.spr.iter().enumerate() { save(&format!("spr{i}"), img); }
        for (i, img) in t.glo.iter().enumerate() { save(&format!("glo{i}"), img); }
        for (i, img) in t.ft.iter().enumerate() { save(&format!("ft{i}"), img); }
        for (i, img) in t.curt.iter().enumerate() { save(&format!("curt{i}"), img); }
        save("dark", &t.dark);
        save("ray", &t.ray);
        save("frost", &t.frost);
        save("old", &t.old);
        for (i, img) in t.shards.pages.iter().enumerate() { save(&format!("shards{i}"), img); }
        eprintln!("written to {}", dir.display());
    }
}
