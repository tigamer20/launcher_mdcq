//! JS `render(t)` sections 1-9, the shake/zoom setup and the skip link (anim-source.js lines 310-495).
//!
//! Differences from the JS (the animation is a foreground layer over the LIVE launcher):
//! - Shards are not atlas images: each one textures its polygon from FROST and paints the JS `mkS` overlays itself.
//! - Section 6b draws no image: every opaque background drawn before it (night fill, sky, stars, aurora) and the
//!   additive 6a field/crown stay OUTSIDE the iris circle, so the real launcher shows through; once the iris is fully
//!   open (`fullNew`) nothing opaque is drawn at all.
// Range checks are kept in the JS form to ease line-by-line comparison.
#![allow(clippy::manual_range_contains)]
use super::canvas::{Align, Blend, Canvas, FontWeight, Paint, Sprite};
use super::common::*;
use super::scene::{self, Shard};
use super::tex::{FT_P, FT_S2};
use super::{bird, card, Assets, Frame, Hit, HitId};

/// Indices into `tex.spr` / `tex.glo` (`col::CK` order: white, ice, blue, mint, green).
const I_WHITE: usize = 0;
const I_ICE: usize = 1;
const I_BLUE: usize = 2;
const I_MINT: usize = 3;
const I_GREEN: usize = 4;

/// The JS `render` locals shared by the sections.
struct Fr {
    t: f32,
    lt: f32,
    hb: f32,
    z: f32,
    lox: f32,
    loy: f32,
    iris_r: f32,
    full_new: bool,
    cu: f32,
    /// Offset from the JS landing point (29,20) to the real title-bar mark, for the landing ping sparks.
    land_dx: f32,
    land_dy: f32,
}

impl Fr {
    /// Radius of the open (but not complete) iris inside which nothing opaque may be drawn.
    fn iris(&self) -> Option<f32> {
        if self.iris_r > 1.0 && !self.full_new { Some(self.iris_r) } else { None }
    }
}

fn solid(c: Rgba) -> Paint { Paint::Solid(c) }

/// Draw one frame; returns clickable regions (stage coords). Calls `bird::draw_bird` and `card::draw_card`.
pub fn render(cv: &mut Canvas, a: &Assets, f: &Frame) -> Vec<Hit> {
    let t = f.t;
    let mut hits = Vec::new();
    // JS 312
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
    // JS 313-315: screen shake
    let (mut shx, mut shy) = (0.0f32, 0.0f32);
    {
        let mut shk = |t0: f32, amp: f32, dec: f32| {
            let u = t - t0;
            if u > 0.0 && u < 1.2 {
                let a = amp * (-dec * u).exp();
                shx += (u * 71.0).sin() * a;
                shy += (u * 59.0).cos() * a;
            }
        };
        shk(T_CRACK, 3.5, 13.0);
        shk(T_SHATTER, 4.0, 10.0);
        shk(T_BIRD, 5.0, 8.0);
        shk(T_WAVE, 8.0, 6.5);
        shk(T_TITLE + 0.1, 2.5, 12.0);
    }
    cv.set_shake(shx, shy);
    // JS 317-319: camera pulls back during the wing lift, punches in on the downbeat
    let mut cz = 1.0;
    if t > T_FLAP && t < T_WAVE {
        cz = 1.0 - 0.04 * e_io(cl01((t - T_FLAP) / 0.23));
    } else if t >= T_WAVE && t < T_DIM + 0.3 {
        let u = t - T_WAVE;
        cz = if u < 0.06 { 0.96 + 0.1 * e_out_c(u / 0.06) } else { 1.0 + 0.06 * (-(u - 0.06) * 4.5).exp() };
    }
    cv.set_zoom(cz);
    cv.t0();
    // JS 321-325
    let hb = scene::heart(t);
    let z = if t < T_SHATTER { 1.0 + 0.03 * e_io(cl01(t / T_SHATTER)) + 0.006 * hb } else { 1.03 };
    let iris_r = if t > T_IRIS { 840.0 * e_out_c(cl01((t - T_IRIS) / 0.78)) } else { 0.0 };
    let c = Fr {
        t,
        lt: f.lt,
        hb,
        z,
        // iris origin = logo at the climax
        lox: CX,
        loy: scene::body_y(T_WAVE) + 22.0,
        iris_r,
        full_new: iris_r >= 700.0,
        cu: t - T_WAVE,
        land_dx: f.land[0] - 29.0,
        land_dy: f.land[1] - 20.0,
    };
    // JS 320: night background (outside the iris only; nothing once the launcher is fully revealed)
    if !c.full_new {
        fill_outside_iris(cv, &c, &solid(col::NIGHT));
    }

    if t < T_SHATTER {
        old_frost_cracks(cv, a, &c);
    }
    if t >= T_SHATTER - 0.001 && !c.full_new {
        night_sky(cv, a, &c);
    }
    if t >= T_SHATTER && t < 3.4 {
        shards(cv, a, &c);
    }
    if t > 2.15 && t < T_BIRD + 1.2 {
        singularity(cv, a, &c);
    }
    if t > 2.3 && t < T_BIRD + 0.1 {
        inflow(cv, a, &c);
    }
    if c.cu > -0.1 && c.cu < 0.8 && !c.full_new {
        inside_wings(cv, a, &c);
    }
    if c.iris_r > 1.0 {
        iris_edge(cv, &c);
    }
    // JS 460-461: section 7, the aurora harfang
    if t > T_BIRD - 0.02 && t < T_DISS + 1.1 {
        bird::draw_bird(cv, a, t);
    }
    if c.cu > 0.0 && c.cu < 1.3 {
        climax(cv, a, &c);
    }
    particles(cv, a, &c);

    // JS 489-491: section 10, logo + title card (no zoom), then no shake for the overlay
    cv.set_zoom(1.0);
    card::draw_card(cv, a, f, &mut hits);
    cv.set_shake(0.0, 0.0);
    cv.t0();
    // JS 492-493: skip link
    if f.interactive && t < T_DIM {
        let label = "Passer l'animation ›";
        let size = 13.0;
        let w = cv.measure_text(label, size, FontWeight::Semi);
        cv.set_blend(Blend::Over);
        cv.set_alpha(if f.hover == Some(HitId::Skip) { 1.0 } else { 0.55 });
        cv.fill_text(label, W - 24.0 - w, H - 26.0, size, FontWeight::Semi, Align::Left, col::WHITE);
        cv.set_alpha(1.0);
        hits.push(Hit { id: HitId::Skip, x: W - 170.0, y: H - 42.0, w: 150.0, h: 32.0 });
    }
    hits
}

/// JS `fillRect(-80,-80,W+160,H+160)` of an opaque background, restricted to outside the iris circle when it is open
/// (rect + circle filled even-odd; the rect is grown so it always contains the hole).
fn fill_outside_iris(cv: &mut Canvas, c: &Fr, paint: &Paint) {
    let (mut x0, mut y0, mut x1, mut y1) = (-80.0f32, -80.0f32, W + 80.0, H + 80.0);
    match c.iris() {
        Some(r) => {
            x0 = x0.min(c.lox - r - 2.0);
            y0 = y0.min(c.loy - r - 2.0);
            x1 = x1.max(c.lox + r + 2.0);
            y1 = y1.max(c.loy + r + 2.0);
            cv.begin_path();
            cv.rect(x0, y0, x1 - x0, y1 - y0);
            cv.ellipse(c.lox, c.loy, r, r);
            cv.fill_evenodd(paint);
        }
        None => cv.fill_rect(x0, y0, x1 - x0, y1 - y0, paint),
    }
}

/// JS 336-337 / 340: the frost front blob (n = 96 segments, the last point repeats the first).
fn frost_blob(t: f32) -> Vec<[f32; 2]> {
    const N: usize = 96;
    (0..=N)
        .map(|i| {
            let an = i as f32 / N as f32 * TAU;
            let r = scene::frost_r(t, an);
            [CX + an.cos() * r * 1.12, CY + an.sin() * r]
        })
        .collect()
}

fn polyline(cv: &mut Canvas, pts: &[[f32; 2]]) {
    cv.begin_path();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { cv.move_to(p[0], p[1]) } else { cv.line_to(p[0], p[1]) }
    }
}

/// Section 1 (JS 327-366): old launcher, frost creeping in, heartbeat veins, cracks.
fn old_frost_cracks(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let (t, z, hb) = (c.t, c.z, c.hb);
    let tx = &a.tex;
    let edges = &a.scene.edges;
    let tz = |cv: &mut Canvas| cv.t(z, 0.0, 0.0, z, CX - CX * z, CY - CY * z);
    // JS 329-330
    tz(cv);
    cv.draw_image(&tx.old, 0.0, 0.0, W, H);
    // JS 332: old logo glint (the old brand blinks once before the cold takes it)
    if t < 0.7 {
        cv.t0();
        bird::sparkle(cv, a, 104.0, 160.0, 30.0, (PI * cl01((t - 0.08) / 0.5)).sin() * 0.9, t * 1.5);
        tz(cv);
    }
    // JS 333-343
    if t > T_FROST {
        // thin overall rime so the unfrozen centre already reads as cold glass (no dark hole)
        cv.set_alpha(0.72 * sstep(T_FROST, T_FROST + 0.9, t));
        cv.draw_image(&tx.frost, 0.0, 0.0, W, H);
        cv.set_alpha(1.0);
        let blob = frost_blob(t);
        let (mut bx0, mut bx1) = (f32::MAX, f32::MIN);
        for p in &blob {
            bx0 = bx0.min(p[0]);
            bx1 = bx1.max(p[0]);
        }
        if bx1 - bx0 < 1.0 {
            // the blob collapsed to a point: the even-odd clip keeps the whole frost
            cv.draw_image(&tx.frost, 0.0, 0.0, W, H);
        } else {
            cv.draw_image_outside_polygon(&tx.frost, 0.0, 0.0, W, H, &blob[..blob.len() - 1]);
        }
        if t < T_FROST + 1.1 {
            cv.set_blend(Blend::Lighter);
            let fa = 1.0 - sstep(T_FROST + 0.7, T_FROST + 1.05, t);
            polyline(cv, &blob);
            cv.set_alpha(0.2 * fa);
            cv.set_line_width(16.0);
            cv.stroke(&solid(col::BLUE));
            cv.set_alpha(0.7 * fa);
            cv.set_line_width(1.6);
            cv.stroke(&solid(col::ICE));
            cv.set_alpha(1.0);
            cv.set_blend(Blend::Over);
        }
    }
    cv.set_blend(Blend::Lighter);
    // JS 345-355: heartbeat light veins grow along the future crack paths in eased jumps, sparks at the tips
    let vf = scene::vein_front(t);
    let vfade = 1.0 - sstep(T_CRACK, T_CRACK + 0.25, t);
    if vf > 0.0 && vfade > 0.0 {
        let br = (0.45 + 0.75 * hb) * vfade;
        let passes = [(col::GREEN, 7.0, 0.14), (col::BLUE, 2.6, 0.3), (Rgba::rgb(0xe9, 0xff, 0xf4), 1.1, 0.85)];
        for (colr, lw, al) in passes {
            cv.begin_path();
            for e in edges {
                if !e.v || e.d0 > vf {
                    continue;
                }
                let fr = cl01((vf - e.d0) / e.len.max(1.0));
                if fr * e.len < 1e-3 {
                    continue; // zero-length segment (would only be a round-cap dot)
                }
                cv.move_to(e.x0, e.y0);
                cv.line_to(e.x0 + (e.x1 - e.x0) * fr, e.y0 + (e.y1 - e.y0) * fr);
            }
            cv.set_alpha((al * br).min(1.0));
            cv.set_line_width(lw);
            cv.stroke(&solid(colr));
        }
        // tip sparks
        cv.set_alpha((0.9 * br).min(1.0));
        for e in edges {
            if !e.v || e.kind != 0 {
                continue;
            }
            if e.d0 <= vf && e.d0 + e.len > vf {
                let fr = (vf - e.d0) / e.len;
                let (x, y) = (e.x0 + (e.x1 - e.x0) * fr, e.y0 + (e.y1 - e.y0) * fr);
                let s = 16.0 + hb * 14.0;
                cv.draw_image(&tx.spr[I_MINT], x - s / 2.0, y - s / 2.0, s, s);
            }
        }
        // the heart at the impact point
        cv.set_alpha((0.25 + 0.6 * hb).min(1.0) * vfade);
        let hs = 70.0 + hb * 90.0;
        cv.draw_image(&tx.glo[I_MINT], IPX - hs / 2.0, IPY - hs / 2.0, hs, hs);
        cv.set_alpha((0.5 * hb).min(1.0));
        cv.draw_image(&tx.glo[I_WHITE], IPX - hs / 4.0, IPY - hs / 4.0, hs / 2.0, hs / 2.0);
    }
    // JS 356-363: primary network races out from the impact along the veins, secondary cracks flash in before the break
    if t > T_CRACK {
        let cr = 780.0 * e_out_c(cl01((t - T_CRACK) / 0.32));
        let sec = sstep(1.8, 1.97, t);
        for pass in 0..2 {
            cv.begin_path();
            for e in edges {
                if e.kind == 2 {
                    continue;
                }
                let front = if e.kind == 1 { cr * 0.9 } else { cr };
                if e.d0 > front {
                    continue;
                }
                if e.kind == 1 {
                    if front < e.d0 + 20.0 {
                        continue;
                    }
                    cv.move_to(e.x0, e.y0);
                    cv.line_to(e.x1, e.y1);
                } else {
                    let fr = cl01((front - e.d0) / e.len.max(1.0));
                    if fr * e.len < 1e-3 {
                        continue;
                    }
                    cv.move_to(e.x0, e.y0);
                    cv.line_to(e.x0 + (e.x1 - e.x0) * fr, e.y0 + (e.y1 - e.y0) * fr);
                }
            }
            let colr = if pass == 0 {
                cv.set_alpha(0.32);
                cv.set_line_width(5.0);
                col::BLUE
            } else {
                cv.set_alpha(0.95);
                cv.set_line_width(1.4);
                col::WHITE
            };
            cv.stroke(&solid(colr));
        }
        if sec > 0.0 {
            cv.begin_path();
            for e in edges {
                if e.kind != 2 {
                    continue;
                }
                cv.move_to(e.x0, e.y0);
                cv.line_to(e.x1, e.y1);
            }
            cv.set_alpha(0.55 * sec);
            cv.set_line_width(1.0);
            cv.stroke(&solid(col::ICE));
        }
        let u = t - T_CRACK;
        cv.set_alpha((-u * 6.0).exp() * 0.9);
        let s = 120.0 + u * 300.0;
        cv.draw_image(&tx.glo[I_ICE], IPX - s / 2.0, IPY - s / 2.0, s, s);
    }
    // JS 364-365
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
    cv.t0();
}

/// Section 2 (JS 368-385): night sky behind the shards (stars + aurora veils + gap light), outside the iris only.
fn night_sky(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let t = c.t;
    let sc = &a.scene;
    cv.t0();
    // JS 371
    let sky = Paint::Linear {
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: H,
        stops: vec![(0.0, Rgba::rgb(0x04, 0x07, 0x0c)), (0.6, Rgba::rgb(0x08, 0x14, 0x20)), (1.0, Rgba::rgb(0x0b, 0x1a, 0x26))],
    };
    fill_outside_iris(cv, c, &sky);
    // JS 372-373: stars twinkle on live time (stars inside the iris are skipped)
    let ice = solid(col::ICE);
    for i in 0..sc.st_x.len() {
        let s = sc.st_s[i];
        let (x, y) = (sc.st_x[i], sc.st_y[i]);
        if let Some(r) = c.iris() {
            if (x + s / 2.0 - c.lox).hypot(y + s / 2.0 - c.loy) < r {
                continue;
            }
        }
        cv.set_alpha(0.25 + 0.3 * (c.lt * 2.3 + sc.st_p[i]).sin() + 0.3);
        cv.fill_rect(x, y, s, s, &ice);
    }
    // JS 374-380: aurora curtains in 64 vertical strips per layer
    let au = 0.35 * sstep(T_SHATTER, T_SHATTER + 0.3, t)
        + 0.3 * sstep(T_SHATTER + 0.3, T_BIRD, t)
        + 0.35 * sstep(T_BIRD, T_BIRD + 0.6, t);
    if au > 0.0 {
        cv.set_blend(Blend::Lighter);
        const NSL: usize = 64;
        let dw = W / NSL as f32;
        let sw = 1024 / NSL;
        for cc in 0..3 {
            let tex = &a.tex.curt[cc];
            let base = 200.0 + cc as f32 * 40.0;
            let ph = cc as f32 * 2.1;
            let amp = if cc == 2 { 0.55 } else { 1.0 };
            for i in 0..NSL {
                let x = i as f32 * dw;
                let y = base + 34.0 * (x * 0.0055 + t * 0.42 + ph).sin() + 14.0 * (x * 0.016 - t * 0.8 + ph * 2.0).sin();
                let h = 200.0 * (1.0 + 0.22 * (x * 0.009 + t * 0.6 + ph * 1.7).sin());
                let al = au * amp * (0.42 + 0.38 * (x * 0.0042 + t * 0.5 + ph * 1.3).sin())
                    * (0.35 + 0.65 * ((x / W).min(1.0) * PI).sin());
                if al <= 0.02 {
                    continue;
                }
                cv.set_alpha(al);
                let sx = ((i * sw + cc * 300) % 1024) as f32;
                aurora_strip(cv, c, tex, sx, sw as f32, x, y - h, dw + 1.0, h);
            }
        }
        cv.set_blend(Blend::Over);
    }
    // JS 381-383: light leaking through the gaps between the shards (ends at 3.1 s, long before the iris opens)
    let bl = sstep(T_SHATTER - 0.01, T_SHATTER + 0.08, t) * (1.0 - sstep(2.6, 3.1, t));
    if bl > 0.0 {
        cv.set_blend(Blend::Lighter);
        cv.set_alpha(0.55 * bl);
        cv.draw_image(&a.tex.glo[I_BLUE], IPX - 760.0, IPY - 560.0, 1520.0, 1120.0);
        cv.set_alpha(0.4 * bl);
        cv.draw_image(&a.tex.glo[I_MINT], CX - 260.0, CY - 260.0, 520.0, 520.0);
        cv.set_blend(Blend::Over);
    }
    cv.set_alpha(1.0);
}

/// One aurora strip: JS `drawImage(tex, sx, 0, sw, 256, dx, dy, dw, dh)` (JS 379). The source rect is clipped to the
/// texture like canvas does (destination scaled to match); with the iris open, the part of the strip covered by the
/// circle (chord at the strip's centre column) is left out.
#[allow(clippy::too_many_arguments)]
fn aurora_strip(cv: &mut Canvas, c: &Fr, tex: &Sprite, sx: f32, sw: f32, dx: f32, dy: f32, dw: f32, dh: f32) {
    const SH: f32 = 256.0;
    let sw2 = sw.min(tex.w - sx);
    if sw2 <= 0.0 || dh <= 0.0 {
        return;
    }
    let dw2 = dw * sw2 / sw;
    let r = match c.iris() {
        Some(r) => r,
        None => return cv.draw_image_sub(tex, sx, 0.0, sw2, SH, dx, dy, dw2, dh),
    };
    let ddx = dx + dw2 / 2.0 - c.lox;
    if ddx.abs() >= r {
        return cv.draw_image_sub(tex, sx, 0.0, sw2, SH, dx, dy, dw2, dh);
    }
    let hc = (r * r - ddx * ddx).sqrt();
    let mut piece = |ya: f32, yb: f32| {
        if yb - ya > 0.01 {
            cv.draw_image_sub(tex, sx, (ya - dy) / dh * SH, sw2, (yb - ya) / dh * SH, dx, ya, dw2, yb - ya);
        }
    };
    piece(dy, (dy + dh).min(c.loy - hc));
    piece(dy.max(c.loy + hc), dy + dh);
}

/// Section 3 (JS 387-409): shards pop, tumble (frost back faces), spiral-suck into the singularity.
fn shards(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let (t, z) = (c.t, c.z);
    let hit = t - T_SHATTER;
    let kp = e_out_c(cl01(hit / 0.3));
    for pass in 0..2 {
        if pass == 1 {
            cv.set_blend(Blend::Lighter);
        }
        for sh in &a.scene.shards {
            let k = cl01((t - sh.s0) / sh.dur);
            if k >= 1.0 {
                continue;
            }
            let ng = if pass == 0 { 1 } else { 2 };
            for gi in 0..ng {
                let kk = (k - gi as f32 * 0.05).max(0.0);
                let e = e_in_c(kk);
                let bx = sh.cx + kp * sh.px * sh.pop;
                let by = sh.cy + kp * sh.py * sh.pop + kp * sh.lift * (1.0 - e);
                let (rx, ry) = (bx - CX, by - CY);
                let r = rx.hypot(ry) * (1.0 - e);
                let an = ry.atan2(rx) + e * sh.swirl;
                let (px, py) = (CX + an.cos() * r * z, CY + an.sin() * r * z);
                let sc = z * (1.0 + kp * 0.05) * (1.0 - e * 0.9);
                if gi > 0 && sc > 0.5 {
                    continue;
                }
                let sp = kp * sh.f0 * 0.5 + e * sh.spin;
                let cs = sp.cos();
                let (sx, sy) = (sc * cs, sc);
                let ro = sh.rot * (kp * 0.14 + e * 1.6);
                let (co, si) = (ro.cos(), ro.sin());
                cv.t(co * sx, si * sx, -si * sy, co * sy, px, py);
                if pass == 0 {
                    cv.set_alpha(1.0 - sstep(0.84, 1.0, k));
                    draw_shard(cv, a, sh, cs < 0.0);
                } else {
                    let lit = if gi == 0 {
                        0.28 * e * e + 0.45 * (1.0 - cs.abs()).powi(3) * (hit * 3.0).min(1.0)
                    } else {
                        0.16 * (k * 3.0).min(1.0)
                    };
                    let al = clamp(lit, 0.0, 1.0) * (1.0 - sstep(0.85, 1.0, k));
                    if al > 0.1 {
                        cv.set_alpha(al);
                        draw_shard(cv, a, sh, true);
                    }
                }
            }
        }
    }
    // JS 408-409: ice flash on the break
    cv.t0();
    let fl = (-hit * 8.0).exp() * 0.3;
    if fl > 0.01 {
        cv.set_blend(Blend::Lighter);
        cv.set_alpha(fl);
        cv.fill_rect(0.0, 0.0, W, H, &solid(col::ICE));
    }
    cv.set_blend(Blend::Over);
    cv.set_alpha(1.0);
    cv.t0();
}

/// One shard under the current transform, in coordinates relative to its centre (JS `mkS(lit)`, lines 141-148, drawn
/// at (ox, oy) like the atlas sub-image). The polygon is clipped to the stage like the JS `rect(0,0,W,H); clip()`.
fn draw_shard(cv: &mut Canvas, a: &Assets, sh: &Shard, lit: bool) {
    let poly = clip_to_stage(&sh.poly);
    if poly.len() < 3 {
        return;
    }
    let rel: Vec<[f32; 2]> = poly.iter().map(|p| [p[0] - sh.cx, p[1] - sh.cy]).collect();
    cv.draw_image_in_polygon(&a.tex.frost, -sh.cx, -sh.cy, W, H, &rel);
    let (ox, oy) = (sh.bx - sh.cx, sh.by - sh.cy);
    let grad = |stops: Vec<(f32, Rgba)>| Paint::Linear { x0: ox, y0: oy, x1: ox + sh.bw, y1: oy + sh.bh, stops };
    let fill_poly = |cv: &mut Canvas, paint: &Paint| {
        polyline(cv, &rel);
        cv.close_path();
        cv.fill(paint);
    };
    let (edge, lw) = if lit {
        fill_poly(cv, &solid(Rgba::rgba(215, 240, 255, 0.16)));
        fill_poly(
            cv,
            &grad(vec![
                (0.0, Rgba::rgba(255, 255, 255, 0.5)),
                (0.5, Rgba::rgba(160, 220, 255, 0.05)),
                (1.0, Rgba::rgba(125, 255, 178, 0.25)),
            ]),
        );
        // JS lineWidth 3, half of it clipped away by the polygon
        (Rgba::rgba(255, 255, 255, 0.95), 1.5)
    } else {
        fill_poly(
            cv,
            &grad(vec![
                (0.0, Rgba::rgba(255, 255, 255, 0.22)),
                (0.5, Rgba::rgba(255, 255, 255, 0.0)),
                (1.0, Rgba::rgba(180, 220, 255, 0.14)),
            ]),
        );
        // JS lineWidth 2.2, half of it clipped away by the polygon
        (Rgba::rgba(230, 248, 255, 0.7), 1.1)
    };
    // Outline, except the edges created by the stage clip (the JS clip hides the stroke there).
    cv.begin_path();
    let n = poly.len();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        if on_same_stage_border(p, q) {
            continue;
        }
        cv.move_to(rel[i][0], rel[i][1]);
        cv.line_to(rel[(i + 1) % n][0], rel[(i + 1) % n][1]);
    }
    cv.set_line_width(lw);
    cv.stroke(&solid(edge));
}

fn on_same_stage_border(p: [f32; 2], q: [f32; 2]) -> bool {
    (p[0] == 0.0 && q[0] == 0.0) || (p[0] == W && q[0] == W) || (p[1] == 0.0 && q[1] == 0.0) || (p[1] == H && q[1] == H)
}

/// Sutherland-Hodgman clip of a polygon to the stage rect (0..W, 0..H). Points created on a border get the exact
/// border coordinate so `on_same_stage_border` can recognise the cut edges.
fn clip_to_stage(poly: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut out = poly.to_vec();
    for &(ax, b, keep_ge) in &[(0usize, 0.0f32, true), (0, W, false), (1, 0.0, true), (1, H, false)] {
        let inp = std::mem::take(&mut out);
        let n = inp.len();
        if n == 0 {
            break;
        }
        let inside = |p: &[f32; 2]| if keep_ge { p[ax] >= b } else { p[ax] <= b };
        for i in 0..n {
            let cur = inp[i];
            let prev = inp[(i + n - 1) % n];
            let (ci, pi) = (inside(&cur), inside(&prev));
            if ci != pi {
                let s = (b - prev[ax]) / (cur[ax] - prev[ax]);
                let mut q = [prev[0] + (cur[0] - prev[0]) * s, prev[1] + (cur[1] - prev[1]) * s];
                q[ax] = b;
                out.push(q);
            }
            if ci {
                out.push(cur);
            }
        }
    }
    out
}

/// Section 4 (JS 411-421): singularity core (glow, orbiting arcs, converging rays, horizon streak, boom ring).
fn singularity(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let t = c.t;
    let tx = &a.tex;
    cv.t0();
    cv.set_blend(Blend::Lighter);
    let ab = sstep(2.25, 3.15, t);
    let con = e_in_c(cl01((t - 3.12) / (T_BIRD - 3.12)));
    let boom = if t > T_BIRD { (-(t - T_BIRD) * 3.4).exp() } else { 0.0 };
    let s = (50.0 + 230.0 * ab) * (1.0 - 0.82 * con) * (if t < T_BIRD { 1.0 } else { 0.0 }) + boom * 560.0;
    let al = (0.5 + ab * 0.6).min(1.0);
    let ice = solid(col::ICE);
    if t < T_BIRD {
        cv.set_alpha(al * 0.8);
        cv.draw_image(&tx.glo[I_MINT], CX - s / 2.0, CY - s / 2.0, s, s);
        cv.set_alpha(al);
        let s2 = s * 0.4;
        cv.draw_image(&tx.glo[I_WHITE], CX - s2 / 2.0, CY - s2 / 2.0, s2, s2);
        cv.set_line_width(2.0);
        for j in 0..5 {
            let jf = j as f32;
            let rr = (30.0 + jf * 26.0) * (1.0 - 0.7 * con) * (0.4 + ab);
            cv.set_alpha(0.35 * ab * (1.0 - jf / 6.0));
            cv.begin_path();
            let a0 = t * (5.0 - jf * 0.6) + jf * 1.3;
            cv.arc(CX, CY, rr, a0, a0 + 2.2, false);
            cv.stroke(&ice);
        }
        if con > 0.0 {
            for j in 0..14 {
                let jf = j as f32;
                let ra = jf / 14.0 * TAU + t * 0.7;
                let len = (260.0 + 120.0 * (jf * 2.7).sin()) * con;
                let wd = 0.035;
                cv.set_alpha(0.16 * con);
                cv.begin_path();
                cv.move_to(CX, CY);
                cv.line_to(CX + (ra - wd).cos() * len, CY + (ra - wd).sin() * len);
                cv.line_to(CX + (ra + wd).cos() * len, CY + (ra + wd).sin() * len);
                cv.close_path();
                cv.fill(&ice);
            }
        }
        let st = ab * 0.5 + con * 0.9;
        cv.set_alpha(st.min(1.0) * 0.9);
        cv.draw_image(&tx.glo[I_ICE], CX - 450.0 * st, CY - 9.0, 900.0 * st, 18.0);
    }
    if boom > 0.0 {
        cv.set_alpha(boom * 0.8);
        cv.draw_image(&tx.glo[I_MINT], CX - s / 2.0, CY - s / 2.0, s, s);
        cv.set_alpha(boom);
        cv.draw_image(&tx.glo[I_WHITE], CX - 700.0 * boom, CY - 12.0 * boom, 1400.0 * boom, 24.0 * boom);
        let rr = 40.0 + 700.0 * e_out_c(cl01((t - T_BIRD) / 0.9));
        cv.set_alpha(boom * 0.7);
        cv.set_line_width(2.0);
        cv.begin_path();
        cv.arc(CX, CY, rr, 0.0, TAU, false);
        cv.stroke(&ice);
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

/// Section 5 (JS 423-431): inflow streaks spiralling into the core, one path per colour (ice, blue, mint).
fn inflow(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let t = c.t;
    let sc = &a.scene;
    cv.t0();
    cv.set_blend(Blend::Lighter);
    for cc in [1u8, 2, 3] {
        cv.begin_path();
        for i in 0..sc.i_ts.len() {
            if sc.i_c[i] != cc {
                continue;
            }
            let k = (t - sc.i_ts[i]) / sc.i_d[i];
            if k <= 0.0 || k >= 1.0 {
                continue;
            }
            let e1 = k * k;
            let e0 = (k - 0.12).max(0.0);
            let e0e = e0 * e0;
            let (r1, a1) = (sc.i_r[i] * (1.0 - e1), sc.i_a[i] + e1 * 1.6);
            let (r0, a0) = (sc.i_r[i] * (1.0 - e0e), sc.i_a[i] + e0e * 1.6);
            cv.move_to(CX + a0.cos() * r0 * 1.1, CY + a0.sin() * r0);
            cv.line_to(CX + a1.cos() * r1 * 1.1, CY + a1.sin() * r1);
        }
        cv.set_line_width(1.6);
        cv.set_alpha(0.7);
        cv.stroke(&solid(col::CK[cc as usize]));
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

/// Section 6a (JS 433-443): 'inside the wings' aurora field + crown of great feathers around the blazing logo.
/// In the JS the new launcher image covers this inside the iris, so here the field is a ring outside the iris and each
/// feather loses the part of its length (from the root) that lies inside the circle.
fn inside_wings(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let cu = c.cu;
    cv.t0();
    cv.set_blend(Blend::Lighter);
    let fa = sstep(-0.1, 0.03, cu) * (1.0 - sstep(0.25, 0.7, cu));
    if fa > 0.0 {
        let paint = Paint::Radial {
            cx: c.lox,
            cy: c.loy,
            r0: 0.0,
            r1: 720.0,
            stops: vec![
                (0.0, Rgba::rgba(207, 233, 255, 0.85)),
                (0.12, Rgba::rgba(110, 235, 190, 0.7)),
                (0.42, Rgba::rgba(30, 140, 130, 0.5)),
                (0.75, Rgba::rgba(16, 70, 110, 0.35)),
                (1.0, Rgba::rgba(8, 30, 60, 0.2)),
            ],
        };
        cv.set_alpha(fa * 0.85);
        match c.iris() {
            // 720 > the farthest visible stage corner from the iris origin (~625 with zoom and shake)
            Some(r) => {
                if r < 720.0 {
                    cv.fill_ring(c.lox, c.loy, r, 720.0, &paint);
                }
            }
            None => cv.fill_rect(0.0, 0.0, W, H, &paint),
        }
    }
    if cu > 0.0 {
        let gr = e_out_expo(cl01(cu / 0.32));
        let cf = 1.0 - sstep(0.2, 0.7, cu);
        for i in 0..24usize {
            let fi = i as f32;
            let odd = i & 1 == 1;
            let an = fi / 24.0 * TAU + cu * 0.7 + if odd { 0.13 } else { 0.0 };
            let l = (300.0 + 110.0 * (fi * 2.7).sin()) * gr;
            let w = 78.0 * (0.6 + 0.4 * gr);
            let r0 = 26.0 + 60.0 * gr;
            cv.t0();
            cv.set_alpha(0.4 * cf * if odd { 0.8 } else { 1.0 });
            let img = &a.tex.ft[if i % 3 != 0 { FT_S2 } else { FT_P }];
            let cut = c.iris().map_or(0.0, |r| r - r0);
            crown_feather(cv, img, c.lox + an.cos() * r0, c.loy + an.sin() * r0, an, l, w, cut);
        }
        cv.t0();
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

/// JS `featherSprite(img, rx, ry, a, L, w, 1)` (line 270) with the first `cut` units of length from the root hidden
/// (the feather is radial from the iris centre, so that is exactly the part inside the iris).
#[allow(clippy::too_many_arguments)]
fn crown_feather(cv: &mut Canvas, img: &Sprite, rx: f32, ry: f32, an: f32, l: f32, w: f32, cut: f32) {
    if cut <= 0.0 {
        bird::feather_sprite(cv, img, rx, ry, an, l, w, 1.0);
        return;
    }
    if l <= 0.0 || cut >= l {
        return;
    }
    let (fw, fh) = (img.w, img.h);
    let (dx, dy) = (an.cos(), an.sin());
    cv.transform(-dy * w / fw, dx * w / fw, -dx * l / fh, -dy * l / fh, rx, ry);
    // image row 0 is the tip (local y = -FH), row FH the root (local y = 0)
    let hv = fh * (1.0 - cut / l);
    cv.draw_image_sub(img, 0.0, 0.0, fw, hv, -fw / 2.0, -fh, fw, hv);
}

/// Section 6b (JS 445-458): the new launcher shows through the iris. No image is drawn (the live launcher is under
/// this layer); only the feathered dark inner edge and the ice halo straddling the edge.
fn iris_edge(cv: &mut Canvas, c: &Fr) {
    if c.full_new {
        return;
    }
    let (lox, loy, ir) = (c.lox, c.loy, c.iris_r);
    cv.t0();
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
    let r0 = (ir - 110.0).max(0.0);
    let edge = Paint::Radial {
        cx: lox,
        cy: loy,
        r0,
        r1: ir,
        stops: vec![(0.0, Rgba::rgba(14, 52, 62, 0.0)), (1.0, Rgba::rgba(14, 52, 62, 0.55))],
    };
    cv.fill_ring(lox, loy, r0, ir, &edge);
    cv.set_blend(Blend::Lighter);
    let (r1, r2) = ((ir - 70.0).max(0.0), ir + 70.0);
    let halo = Paint::Radial {
        cx: lox,
        cy: loy,
        r0: r1,
        r1: r2,
        stops: vec![
            (0.0, Rgba::rgba(124, 196, 255, 0.0)),
            (0.5, Rgba::rgba(170, 225, 255, 0.2)),
            (0.62, Rgba::rgba(125, 255, 178, 0.1)),
            (1.0, Rgba::rgba(125, 255, 178, 0.0)),
        ],
    };
    cv.fill_ring(lox, loy, r1, r2, &halo);
    cv.set_blend(Blend::Over);
    cv.set_alpha(1.0);
}

/// Section 8 (JS 463-474): climax chest flash, light rays, two-ring shockwave.
fn climax(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let (cu, lox, loy) = (c.cu, c.lox, c.loy);
    let sc = &a.scene;
    cv.t0();
    cv.set_blend(Blend::Lighter);
    // rays
    if cu < 0.95 {
        let rl = e_out_c(cl01(cu / 0.22));
        let ra = (1.0 - cu / 0.95).powi(2) * 0.34;
        for i in 0..sc.ry_a.len() {
            let an = sc.ry_a[i] + cu * 0.25;
            let l = sc.ry_l[i] * rl;
            cv.t0();
            cv.set_alpha(ra);
            bird::feather_ray(cv, a, lox, loy, an, l, sc.ry_w[i]);
        }
        cv.t0();
    }
    for ring in 0..2 {
        let u = cu - ring as f32 * 0.12;
        if u <= 0.0 {
            continue;
        }
        let k = cl01(u / 1.15);
        let r = 1250.0 * e_out_q(k) * if ring == 1 { 0.8 } else { 1.0 };
        let fa = (1.0 - k) * (1.0 - k) * (if ring == 1 { 0.35 } else { 1.0 }) * (u / 0.07).min(1.0);
        cv.begin_path();
        cv.arc(lox, loy, (r - 12.0).max(1.0), 0.0, TAU, false);
        cv.set_alpha(0.16 * fa);
        cv.set_line_width(22.0);
        cv.stroke(&solid(col::GREEN));
        cv.begin_path();
        cv.arc(lox, loy, (r - 4.0).max(1.0), 0.0, TAU, false);
        cv.set_alpha(0.34 * fa);
        cv.set_line_width(8.0);
        cv.stroke(&solid(col::BLUE));
        // a sub-pixel circle is only a dot in the JS: skipped to avoid degenerate geometry
        if ring == 0 && r > 0.5 {
            cv.begin_path();
            cv.arc(lox, loy, r, 0.0, TAU, false);
            cv.set_alpha(0.8 * fa);
            cv.set_line_width(2.4);
            cv.stroke(&solid(col::WHITE));
        }
    }
    // chest flash: capped at ~85%, two frames, quick decay
    let fl = if cu < 0.06 { 0.85 } else { 0.85 * (-(cu - 0.06) * 12.0).exp() };
    if fl > 0.01 {
        cv.set_alpha(fl * 0.8);
        cv.draw_image(&a.tex.glo[I_WHITE], lox - 120.0, loy - 120.0, 240.0, 240.0);
        cv.set_alpha(fl * 0.6);
        cv.draw_image(&a.tex.glo[I_ICE], lox - 520.0, loy - 14.0, 1040.0, 28.0);
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

/// Section 9 (JS 476-487): analytic particles, then ambient snow (positions on live time).
fn particles(cv: &mut Canvas, a: &Assets, c: &Fr) {
    let t = c.t;
    let sc = &a.scene;
    let p = &sc.p;
    let spr = &a.tex.spr;
    cv.t0();
    cv.set_blend(Blend::Lighter);
    // JS 250: the 12 landing ping sparks (just before the last 110 title-kick particles) start at (29,20); move them
    // to the real title-bar mark.
    let np = p.ts.len();
    let ping = np.saturating_sub(122)..np.saturating_sub(110);
    for i in 0..np {
        let u = t - p.ts[i];
        if u < 0.0 {
            continue;
        }
        let life = p.life[i];
        if u > life {
            continue;
        }
        let k = p.k[i];
        let f = (1.0 - (-k * u).exp()) / k;
        let mut x = p.x[i] + p.vx[i] * f;
        let mut y = p.y[i] + p.vy[i] * f + p.g[i] * (u - f) / k;
        if ping.contains(&i) {
            x += c.land_dx;
            y += c.land_dy;
        }
        let sw = p.sw[i];
        if sw > 0.0 {
            x += (u * 2.2 + p.ph[i]).sin() * sw * u.min(1.0);
        }
        if x < -20.0 || x > W + 20.0 || y < -20.0 || y > H + 20.0 {
            continue;
        }
        let lk = u / life;
        let al = p.a[i]
            * (u * 14.0).min(1.0)
            * (if lk < 0.55 { 1.0 } else { 1.0 - (lk - 0.55) / 0.45 })
            * (0.8 + 0.2 * (u * 9.0 + p.ph[i]).sin());
        if al <= 0.01 {
            continue;
        }
        let s = p.sz[i] * (1.0 - lk * 0.35);
        cv.set_alpha(al);
        cv.draw_image(&spr[p.c[i] as usize], x - s, y - s, s * 2.0, s * 2.0);
    }
    let sa = sstep(T_WAVE + 0.2, T_WAVE + 1.6, t);
    if sa > 0.0 {
        let tt = c.lt - T_WAVE;
        for i in 0..sc.s_x.len() {
            // `%` keeps the dividend's sign, like JS
            let y = ((sc.s_y[i] + sc.s_v[i] * tt) % (H + 40.0)) - 20.0;
            let x = ((sc.s_x[i] + (tt * sc.s_w[i] + sc.s_ph[i]).sin() * 22.0 + tt * 8.0) % W + W) % W;
            cv.set_alpha(sa * sc.s_a[i] * 0.8);
            let s = sc.s_sz[i];
            cv.draw_image(&spr[i & 1], x - s, y - s, s * 2.0, s * 2.0);
        }
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_keeps_inner_polygon() {
        let p = vec![[10.0, 10.0], [50.0, 10.0], [30.0, 40.0]];
        assert_eq!(clip_to_stage(&p), p);
    }

    #[test]
    fn clip_cuts_at_borders_exactly() {
        let p = vec![[-20.0, 100.0], [100.0, 100.0], [100.0, -50.0]];
        let q = clip_to_stage(&p);
        assert!(q.iter().all(|v| v[0] >= 0.0 && v[0] <= W && v[1] >= 0.0 && v[1] <= H));
        // the two cuts create edges lying on x = 0 or y = 0
        let n = q.len();
        let cut_edges = (0..n).filter(|&i| on_same_stage_border(q[i], q[(i + 1) % n])).count();
        assert!(cut_edges >= 1, "{q:?}");
        let outside = vec![[-30.0, -30.0], [-10.0, -30.0], [-20.0, -5.0]];
        assert!(clip_to_stage(&outside).is_empty());
    }

    #[test]
    fn clip_square_covering_stage_gives_stage() {
        let p = vec![[-100.0, -100.0], [W + 100.0, -100.0], [W + 100.0, H + 100.0], [-100.0, H + 100.0]];
        let q = clip_to_stage(&p);
        assert_eq!(q.len(), 4);
        let n = q.len();
        assert!((0..n).all(|i| on_same_stage_border(q[i], q[(i + 1) % n])));
    }
}
