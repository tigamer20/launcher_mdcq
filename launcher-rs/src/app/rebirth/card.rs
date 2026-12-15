//! JS drawLogo, logoXY, drawLine, drawCard (interactive version: 2 buttons, hits) (anim-source.js ~lines 280-300, 560-690).
use super::bird::{feather_sprite, sparkle};
use super::canvas::{Align, Blend, Canvas, FontWeight, Paint};
use super::common::*;
use super::scene::{self, AHOLE, APTS};
use super::tex::{FT_P, FT_P2};
use super::{Assets, Frame, Hit, HitId};

/// JS GLO / SPR indices (`col::CK` order).
const G_WHITE: usize = 0;
const G_ICE: usize = 1;
const G_MINT: usize = 3;
const G_GREEN: usize = 4;

// Line 302-305: fonts (Outfit), strings and layout rows.
const OVER: &str = "VERSION 2.0";
const L1: &str = "Bienvenue dans";
const L2: &str = "le nouveau launcher";
const SUB: &str = "Réécrit de zéro en Rust : plus rapide, plus léger, toujours entre amis.";
const BTN: &str = "Faire le tour des nouveautés";
const BTN_NO: &str = "Non merci";
/// F_OVER '600 15px', F_T1 '800 76px', F_SUB '400 18px', F_BTN '800 18px', F_BTN2 '600 17px'.
const F_OVER: (f32, FontWeight) = (15.0, FontWeight::Semi);
const F_T1: (f32, FontWeight) = (76.0, FontWeight::Black);
const F_SUB: (f32, FontWeight) = (18.0, FontWeight::Regular);
const F_BTN: (f32, FontWeight) = (18.0, FontWeight::Black);
const F_BTN2: (f32, FontWeight) = (17.0, FontWeight::Semi);
const Y_LOGO: f32 = 112.0;
const Y_OVER: f32 = 186.0;
const Y_L1: f32 = 252.0;
const Y_L2: f32 = 336.0;
const Y_SUB: f32 = 398.0;
const Y_BTN: f32 = 452.0;

const fn hx(v: u32) -> Rgba { Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

/// JS L2G stops (line 308): horizontal gradient over the second title line.
const L2G: [(f32, Rgba); 3] = [(0.0, hx(0x7dffb2)), (0.55, hx(0xa8f5d6)), (1.0, hx(0xcfe9ff))];

fn grad_at(stops: &[(f32, Rgba)], u: f32) -> Rgba {
    let u = cl01(u);
    for w in stops.windows(2) {
        let ((o0, c0), (o1, c1)) = (w[0], w[1]);
        if u <= o1 { return c0.lerp(c1, if o1 > o0 { (u - o0) / (o1 - o0) } else { 1.0 }); }
    }
    stops.last().map(|s| s.1).unwrap_or(col::WHITE)
}

/// JS measure() (lines 306-308): per-letter widths of OVER and prefix widths of both title lines.
struct Metrics { over_w: Vec<f32>, p1: Vec<f32>, p2: Vec<f32> }

impl Metrics {
    fn new(cv: &Canvas) -> Self {
        let over_w = OVER.chars().map(|c| cv.measure_text(c.encode_utf8(&mut [0u8; 4]), F_OVER.0, F_OVER.1)).collect();
        let pre = |s: &str| {
            let mut a = vec![0.0];
            for (i, c) in s.char_indices() { a.push(cv.measure_text(&s[..i + c.len_utf8()], F_T1.0, F_T1.1)); }
            a
        };
        Metrics { over_w, p1: pre(L1), p2: pre(L2) }
    }
}

/// How a title line is coloured: solid, or the L2 gradient sampled at each letter centre (x0..x1 in user space).
#[derive(Clone, Copy)]
enum Fill { Solid(Rgba), Grad { x0: f32, x1: f32 } }

/// Lay out every card text at its final size (fills the font atlas before the animation starts).
pub(super) fn prewarm(cv: &Canvas) {
    for (text, (size, weight)) in [(OVER, F_OVER), (L1, F_T1), (L2, F_T1), (SUB, F_SUB), (BTN, F_BTN), (BTN_NO, F_BTN2)] {
        cv.prewarm_text(text, size, weight);
    }
}

/// Returns [cx, cy, r] like the JS, but flying to `f.land` instead of (29, 20) (lines 586-592).
pub fn logo_xy(f: &Frame) -> [f32; 3] {
    let t = f.t;
    let mut cx = CX;
    let mut cy = scene::body_y(t.min(T_DIM)) + 22.0;
    let up = e_io(cl01((t - T_DIM) / 0.5));
    cy = lerp(cy, Y_LOGO, up);
    let mut r = lerp(40.0, 30.0, up);
    let fly = cl01((t - T_FLY) / 0.65);
    if fly > 0.0 {
        let [lx, ly] = f.land;
        // JS control point (330, 34) for a landing at (29, 20): (500-330)/(500-29) = 170/471 of the way, 14 px lower.
        let (qx, qy) = (lerp(CX, lx, 170.0 / 471.0), ly + 14.0);
        let fe = e_io(fly);
        let u = 1.0 - fe;
        cx = u * u * CX + 2.0 * u * fe * qx + fe * fe * lx;
        cy = u * u * Y_LOGO + 2.0 * u * fe * qy + fe * fe * ly;
        r = lerp(30.0, 11.0, fe);
        let lu = t - T_LAND;
        if lu > 0.0 { r *= 1.0 + 0.4 * (PI * (lu / 0.22).min(1.0)).sin() * (-lu * 3.0).exp(); }
    }
    [cx, cy, r]
}

/// JS hexPath(cx, cy, r) (line 284).
fn hex_path(cv: &mut Canvas, cx: f32, cy: f32, r: f32) {
    let pts = scene::hex_pts();
    let hn = pts.len().saturating_sub(1);
    cv.begin_path();
    for (i, p) in pts.iter().take(hn).enumerate() {
        if i > 0 { cv.line_to(cx + p[0] * r, cy + p[1] * r) } else { cv.move_to(cx + p[0] * r, cy + p[1] * r) }
    }
    cv.close_path();
}

/// JS drawLogo(cx, cy, r, alpha, fill, flash, aS, rim) (lines 285-299). Uses the caller's transform.
#[allow(clippy::too_many_arguments)]
pub fn draw_logo(cv: &mut Canvas, a: &Assets, cx: f32, cy: f32, r: f32, alpha: f32, fill: f32, flash: f32, a_s: f32, rim: f32) {
    if alpha <= 0.003 { return; }
    let tx = &a.tex;
    cv.set_blend(Blend::Lighter);
    cv.set_alpha(alpha * (0.32 + 0.4 * flash));
    let hs = r * (4.6 + flash * 2.4);
    cv.draw_image(&tx.glo[G_GREEN], cx - hs / 2.0, cy - hs / 2.0, hs, hs);
    cv.set_alpha(alpha * (0.22 + 0.45 * flash));
    let hs2 = r * 2.7;
    cv.draw_image(&tx.glo[G_MINT], cx - hs2 / 2.0, cy - hs2 / 2.0, hs2, hs2);
    cv.set_blend(Blend::Over);
    if fill > 0.0 {
        cv.set_alpha(alpha * fill);
        let g = Paint::Linear { x0: cx, y0: cy - r, x1: cx, y1: cy + r, stops: vec![(0.0, hx(0x6dfaa9)), (0.55, hx(0x3ddc84)), (1.0, hx(0x1c9e57))] };
        hex_path(cv, cx, cy, r);
        cv.fill(&g);
        cv.set_line_width((r * 0.045).max(1.0));
        cv.stroke(&Paint::Solid(Rgba::rgba(207, 255, 228, 0.9)));
        if a_s > 0.01 {
            cv.begin_path();
            let (ar, ay) = (r * 0.92 * a_s, cy + r * 0.06);
            for (i, p) in APTS.iter().enumerate() {
                if i > 0 { cv.line_to(cx + p[0] * ar, ay + p[1] * ar) } else { cv.move_to(cx + p[0] * ar, ay + p[1] * ar) }
            }
            cv.close_path();
            for (i, p) in AHOLE.iter().enumerate() {
                if i > 0 { cv.line_to(cx + p[0] * ar, ay + p[1] * ar) } else { cv.move_to(cx + p[0] * ar, ay + p[1] * ar) }
            }
            cv.close_path();
            cv.fill_evenodd(&Paint::Solid(col::DEEP));
        }
        if flash > 0.0 {
            cv.set_blend(Blend::Lighter);
            cv.set_alpha(alpha * fill * flash * 0.55);
            hex_path(cv, cx, cy, r);
            cv.fill(&Paint::Solid(col::WHITE));
            cv.set_blend(Blend::Over);
        }
    }
    if rim > 0.0 {
        cv.set_blend(Blend::Lighter);
        hex_path(cv, cx, cy, r * 1.04);
        cv.set_alpha(alpha * rim * 0.5);
        cv.set_line_width(7.0);
        cv.stroke(&Paint::Solid(col::MINT));
        cv.set_alpha(alpha * rim);
        cv.set_line_width(2.0);
        cv.stroke(&Paint::Solid(col::WHITE));
        cv.set_blend(Blend::Over);
    }
    cv.set_alpha(1.0);
}

/// JS drawLine(s, pre, y, t0, stag, dur, t, fill, sweepX, ca, dy) (lines 593-597). Text is drawn left-aligned.
#[allow(clippy::too_many_arguments)]
fn draw_line(cv: &mut Canvas, s: &str, pre: &[f32], y: f32, t0: f32, stag: f32, dur: f32, t: f32, fill: Fill, sweep_x: Option<f32>, ca: f32, dy: f32) {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if pre.len() < n + 1 { return; }
    let k = cl01((t - t0) / 1.1);
    let track = lerp(18.0, -0.5, e_out_expo(k));
    let full = pre[n] + track * (n as f32 - 1.0);
    let x0 = CX - full / 2.0;
    let mut buf = [0u8; 4];
    for (i, &ch) in chars.iter().enumerate() {
        if ch == ' ' { continue; }
        let p = cl01((t - t0 - i as f32 * stag) / dur);
        if p <= 0.0 { continue; }
        let x = x0 + pre[i] + track * i as f32;
        let ry = (1.0 - e_out_back(p, 1.7)) * 34.0;
        let cw = pre[i + 1] - pre[i];
        let color = match fill {
            Fill::Solid(c) => c,
            // canvas gradients are per pixel; one colour per letter (at its centre) is close enough here
            Fill::Grad { x0: g0, x1: g1 } => grad_at(&L2G, if g1 > g0 { (x + cw / 2.0 - g0) / (g1 - g0) } else { 0.0 }),
        };
        let st = ch.encode_utf8(&mut buf);
        cv.set_alpha(ca * e_out_c((p * 1.7).min(1.0)));
        cv.fill_text(st, x, y + dy + ry, F_T1.0, F_T1.1, Align::Left, color);
        if let Some(sx) = sweep_x {
            let d = (x + cw / 2.0 - sx) / 64.0;
            let al = (-d * d).exp();
            if al > 0.03 {
                cv.set_blend(Blend::Lighter);
                cv.set_alpha(ca * al * 0.75 * p.min(1.0));
                cv.fill_text(st, x, y + dy + ry, F_T1.0, F_T1.1, Align::Left, hx(0xe6fff2));
                cv.set_blend(Blend::Over);
            }
        }
    }
}

/// Polygon of JS roundRect(x, y, w, h, r), for `draw_image_in_polygon` (replaces `save(); clip()` on the button).
fn round_rect_poly(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<[f32; 2]> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let corners = [(x + w - r, y + r, -PI / 2.0), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, PI / 2.0), (x + r, y + r, PI)];
    let seg = 6;
    let mut out = Vec::with_capacity(corners.len() * (seg + 1));
    for (ccx, ccy, a0) in corners {
        for i in 0..=seg {
            let an = a0 + (PI / 2.0) * i as f32 / seg as f32;
            out.push([ccx + an.cos() * r, ccy + an.sin() * r]);
        }
    }
    out
}

/// Draws ignition, welcome card (texts, 2 buttons), logo, landing; pushes Tour/No hits when `f.interactive`
/// (JS drawCard, lines 598-689).
pub fn draw_card(cv: &mut Canvas, a: &Assets, f: &Frame, hits: &mut Vec<Hit>) {
    let t = f.t;
    let lt = f.lt;
    let tx = &a.tex;
    let sc_ = &a.scene;
    cv.t0();
    // ---- ignition: comets swirl in, two sparks trace the hexagon from the top both ways, fill, flash, 'A' springs ----
    let [lx, ly, lr0] = logo_xy(f);
    let hexp = scene::hex_pts();
    let hn = hexp.len().saturating_sub(1) as i32;
    if t > T_IGNITE && t < T_FILL + 0.12 && hn > 0 {
        cv.set_blend(Blend::Lighter);
        let (tvx, tvy) = (lx, ly - lr0 * 1.04); // top vertex
        let nc = sc_.cm_t.len().min(sc_.cm_a.len()).min(sc_.cm_r.len()).min(sc_.cm_sw.len());
        // lines 604-609: comet trails
        for pass in 0..2 {
            cv.begin_path();
            for i in 0..nc {
                let d = T_TRACE - sc_.cm_t[i];
                for j in 0..9 {
                    let p = cl01((t - sc_.cm_t[i] - j as f32 * 0.008) / d);
                    let rho = lr0 * 1.04 + (sc_.cm_r[i] - lr0) * (1.0 - p * p);
                    let th = -PI / 2.0 - sc_.cm_sw[i] * (1.0 - p).powf(1.3);
                    let x = lx + (th + sc_.cm_a[i] * (1.0 - p)).cos() * rho;
                    let y = ly + (th + sc_.cm_a[i] * (1.0 - p)).sin() * rho * 0.85;
                    if t < sc_.cm_t[i] || (j == 0 && p >= 1.0 && t > T_TRACE + 0.03) { break; }
                    if j > 0 { cv.line_to(x, y) } else { cv.move_to(x, y) }
                }
            }
            cv.set_alpha(if pass == 1 { 0.8 } else { 0.25 });
            cv.set_line_width(if pass == 1 { 1.3 } else { 5.0 });
            cv.stroke(&Paint::Solid(if pass == 1 { col::WHITE } else { col::MINT }));
        }
        // lines 610-611: comet heads
        for i in 0..nc {
            let p = cl01((t - sc_.cm_t[i]) / (T_TRACE - sc_.cm_t[i]));
            if t < sc_.cm_t[i] || p >= 1.0 { continue; }
            let rho = lr0 * 1.04 + (sc_.cm_r[i] - lr0) * (1.0 - p * p);
            let th = -PI / 2.0 - sc_.cm_sw[i] * (1.0 - p).powf(1.3) + sc_.cm_a[i] * (1.0 - p);
            cv.set_alpha(0.9);
            cv.draw_image(&tx.spr[0], lx + th.cos() * rho - 7.0, ly + th.sin() * rho * 0.85 - 7.0, 14.0, 14.0);
        }
        // gathering light at the top vertex, then the two tracing sparks (lines 613-619)
        let gat = sstep(T_IGNITE + 0.08, T_TRACE, t) * (1.0 - sstep(T_TRACE, T_TRACE + 0.08, t));
        if gat > 0.0 {
            cv.set_alpha(gat);
            cv.draw_image(&tx.glo[G_WHITE], tvx - 30.0, tvy - 30.0, 60.0, 60.0);
        }
        if t > T_TRACE {
            let p = e_io(cl01((t - T_TRACE) / (T_FILL - T_TRACE)));
            let m = p * 21.0;
            let fa = 1.0 - sstep(T_FILL, T_FILL + 0.12, t);
            let at = |dir: i32, f: f32| -> [f32; 2] {
                let i0 = f.floor();
                let fr = f - i0;
                let i0 = i0 as i32;
                let pa = hexp[(3 + dir * i0).rem_euclid(hn) as usize];
                let pb = hexp[(3 + dir * (i0 + 1)).rem_euclid(hn) as usize];
                [lx + (pa[0] + (pb[0] - pa[0]) * fr) * lr0 * 1.04, ly + (pa[1] + (pb[1] - pa[1]) * fr) * lr0 * 1.04]
            };
            for pass in 0..2 {
                cv.begin_path();
                for dir in [1, -1] {
                    for j in 0..=(m.ceil() as i32) {
                        let q = at(dir, (j as f32).min(m));
                        if j > 0 { cv.line_to(q[0], q[1]) } else { cv.move_to(q[0], q[1]) }
                    }
                }
                cv.set_alpha((if pass == 1 { 0.95 } else { 0.45 }) * fa);
                cv.set_line_width(if pass == 1 { 2.2 } else { 8.0 });
                cv.stroke(&Paint::Solid(if pass == 1 { col::WHITE } else { col::BLUE }));
            }
            if p < 1.0 {
                for dir in [1, -1] {
                    let q = at(dir, m);
                    cv.set_alpha(1.0);
                    cv.draw_image(&tx.spr[0], q[0] - 14.0, q[1] - 14.0, 28.0, 28.0);
                }
            }
        }
        cv.set_alpha(1.0);
        cv.set_blend(Blend::Over);
    }
    // chest light before the logo exists (line 622)
    if t > T_IGNITE - 0.3 && t < T_FILL + 0.05 {
        cv.set_blend(Blend::Lighter);
        let pre = sstep(T_IGNITE - 0.3, T_IGNITE + 0.2, t) * (1.0 - sstep(T_FILL - 0.02, T_FILL + 0.05, t));
        cv.set_alpha(pre * 0.8);
        let s = 70.0 + 70.0 * pre;
        cv.draw_image(&tx.glo[G_MINT], lx - s / 2.0, ly - s / 2.0, s, s);
        cv.set_blend(Blend::Over);
        cv.set_alpha(1.0);
    }

    // ---- welcome card (radial dark halo behind the text, launcher edges kept visible) (lines 625-668) ----
    if t >= T_DIM {
        let m = Metrics::new(cv);
        let dim = sstep(T_DIM, T_DIM + 0.45, t) * (1.0 - sstep(T_OUT + 0.15, T_OUT + 0.75, t));
        if dim > 0.0 {
            cv.set_alpha(0.36 * dim);
            cv.fill_rect(-20.0, -20.0, W + 40.0, H + 40.0, &Paint::Solid(col::NIGHT));
            cv.set_alpha(0.94 * dim);
            cv.draw_image(&tx.dark, CX - 640.0, 20.0, 1280.0, 560.0);
            cv.set_blend(Blend::Lighter);
            cv.set_alpha(0.1 * dim);
            cv.draw_image(&tx.glo[G_GREEN], CX - 460.0, 60.0, 920.0, 360.0);
            cv.set_blend(Blend::Over);
            cv.set_alpha(1.0);
        }
        // crisp exit: slide up 24px + fade, staggered
        let ex = |i: f32| e_io(cl01((t - T_OUT - i * 0.045) / 0.35));
        // wing lockup behind the logo (faint, breathing) (lines 631-635)
        let lk = e_out_back(cl01((t - T_DIM - 0.45) / 0.5), 1.5) * (1.0 - ex(0.0));
        if lk > 0.01 {
            cv.set_blend(Blend::Lighter);
            let br = 0.85 + 0.15 * (lt * 2.2).sin();
            let dyk = -24.0 * ex(0.0);
            for sd in [-1.0f32, 1.0] {
                for j in 0..7 {
                    let an = (-8.0 - j as f32 * 10.5 - 2.0 * (lt * 2.2).sin()) * D2R;
                    let l = (58.0 + 30.0 * (j as f32 / 6.0 * PI * 0.9).sin()) * lk;
                    let (dx, dy) = (an.cos(), an.sin());
                    cv.t0();
                    cv.set_alpha(0.24 * br * lk.min(1.0));
                    let img = &tx.ft[if j & 1 == 1 { FT_P2 } else { FT_P }];
                    feather_sprite(cv, img, CX + sd * 24.0, Y_LOGO + 8.0 + dyk, dy.atan2(sd * dx), l, 20.0, 1.0);
                }
            }
            cv.t0();
            cv.set_blend(Blend::Over);
            cv.set_alpha(1.0);
        }
        // overline + rules (lines 637-641)
        let ov = cl01((t - T_OVER) / 0.6);
        let o1 = ex(1.0);
        let ca1 = 1.0 - o1;
        if ov > 0.0 && ca1 > 0.0 {
            let sp = lerp(16.0, 6.0, e_out_quint(ov));
            let tw = m.over_w.iter().sum::<f32>() + sp * (m.over_w.len() as f32 - 1.0);
            let mut x = CX - tw / 2.0;
            let y = Y_OVER - 24.0 * o1;
            cv.set_alpha(ca1 * sstep(0.0, 0.4, ov));
            let mut buf = [0u8; 4];
            for (ch, w) in OVER.chars().zip(&m.over_w) {
                if ch != ' ' { cv.fill_text(ch.encode_utf8(&mut buf), x, y, F_OVER.0, F_OVER.1, Align::Left, col::MINT); }
                x += w + sp;
            }
            let rl = 56.0 * e_out_c(cl01((t - T_OVER - 0.15) / 0.55));
            if rl > 1.0 {
                cv.set_line_width(1.2);
                cv.set_alpha(ca1 * 0.6);
                cv.begin_path();
                cv.move_to(CX - tw / 2.0 - 14.0, y);
                cv.line_to(CX - tw / 2.0 - 14.0 - rl, y);
                cv.move_to(CX + tw / 2.0 + 14.0, y);
                cv.line_to(CX + tw / 2.0 + 14.0 + rl, y);
                cv.stroke(&Paint::Solid(col::MINT));
            }
        }
        // title: two-line expo slam with ghost, per-letter rise + overshoot, closing letter spacing, letter-by-letter
        // light sweep (lines 643-651)
        let l2w = m.p2.last().copied().unwrap_or(0.0);
        let swp = cl01((t - T_TITLE - 0.85) / 0.8);
        let sw_x = if swp > 0.0 && swp < 1.0 { Some(lerp(CX - l2w / 2.0 - 140.0, CX + l2w / 2.0 + 140.0, e_io(swp))) } else { None };
        let lines: [(&str, &[f32], f32, f32, Fill, f32); 2] = [
            (L1, m.p1.as_slice(), Y_L1, T_TITLE, Fill::Solid(hx(0xf4fbff)), 2.0),
            (L2, m.p2.as_slice(), Y_L2, T_TITLE + 0.1, Fill::Grad { x0: CX - l2w / 2.0, x1: CX + l2w / 2.0 }, 3.0),
        ];
        for (s, pre, y, t0, fill, ei) in lines {
            let k = cl01((t - t0) / 0.6);
            if k <= 0.0 { continue; }
            let o = ex(ei);
            let ca = 1.0 - o;
            if ca <= 0.0 { continue; }
            let dy = -24.0 * o;
            let sc = 1.1 - 0.1 * e_out_expo(k);
            if k < 0.3 {
                let g = sc * 1.07;
                cv.t(g, 0.0, 0.0, g, CX - CX * g, y - y * g);
                draw_line(cv, s, pre, y, t0, 0.022, 0.55, t, fill, None, ca * 0.2 * (1.0 - k / 0.3), dy);
            }
            cv.t(sc, 0.0, 0.0, sc, CX - CX * sc, y - y * sc);
            draw_line(cv, s, pre, y, t0, 0.022, 0.55, t, fill, sw_x.map(|x| x - (ei - 2.0) * 70.0), ca, dy);
        }
        cv.t0();
        // impact streak (line 652)
        let im = t - T_TITLE - 0.1;
        if im > 0.0 && im < 0.8 {
            cv.set_blend(Blend::Lighter);
            cv.set_alpha((-im * 5.0).exp() * 0.6 * (1.0 - ex(2.0)));
            let wv = e_out_c(cl01(im / 0.4));
            cv.draw_image(&tx.glo[G_ICE], CX - 560.0 * wv, Y_L1 + 42.0 - 8.0, 1120.0 * wv, 16.0);
            cv.set_blend(Blend::Over);
        }
        // subtitle (line 654)
        let ks = cl01((t - T_TITLE - 0.55) / 0.5);
        let o4 = ex(4.0);
        if ks > 0.0 && o4 < 1.0 {
            cv.set_alpha((1.0 - o4) * 0.85 * e_out_c(ks));
            cv.fill_text(SUB, CX, Y_SUB - 24.0 * o4 + 10.0 * (1.0 - e_out_c(ks)), F_SUB.0, F_SUB.1, Align::Center, hx(0xeaf4ff));
        }
        // two buttons: the card waits for the player's choice (it never closes by itself) (lines 656-667)
        let kb = cl01((t - T_TITLE - 0.72) / 0.6);
        let o5 = ex(5.0);
        if kb > 0.0 && o5 < 1.0 {
            let ca = 1.0 - o5;
            let bs = 0.6 + 0.4 * e_out_back(kb, 2.2);
            let by = Y_BTN - 24.0 * o5;
            let (x0, pw, gw, bh) = (CX - 232.0, 300.0, 150.0, 54.0);
            let pcx = x0 + pw / 2.0;
            let gcx = x0 + pw + 14.0 + gw / 2.0;
            cv.set_blend(Blend::Lighter);
            cv.set_alpha(ca * 0.45 * e_out_c(kb) * (0.85 + 0.15 * (lt * 3.0).sin()));
            cv.draw_image(&tx.glo[G_GREEN], pcx - 200.0 * bs, by - 62.0 * bs, 400.0 * bs, 124.0 * bs);
            cv.set_blend(Blend::Over);
            cv.t(bs, 0.0, 0.0, bs, CX - CX * bs, by - by * bs);
            let al = ca * cl01(kb * 3.0);
            let hp = f.hover == Some(HitId::Tour);
            let hg = f.hover == Some(HitId::No);
            let lift = if hp { 2.0 } else { 0.0 };
            // primary
            cv.set_alpha(al);
            cv.begin_path();
            cv.round_rect(pcx - pw / 2.0, by - bh / 2.0 - lift, pw, bh, 14.0);
            let g = Paint::Linear { x0: 0.0, y0: by - bh / 2.0, x1: 0.0, y1: by + bh / 2.0,
                stops: vec![(0.0, hx(if hp { 0x74f7b0 } else { 0x5ef3a2 })), (1.0, hx(0x2cc070))] };
            cv.fill(&g);
            cv.set_line_width(1.0);
            cv.stroke(&Paint::Solid(Rgba::rgba(220, 255, 236, 0.55)));
            let shn = cl01((t - T_TITLE - 1.6) / 0.6);
            if shn > 0.0 && shn < 1.0 {
                cv.set_blend(Blend::Lighter);
                cv.set_alpha(0.45 * ca);
                let sx = lerp(pcx - pw / 2.0 - 40.0, pcx + pw / 2.0 + 40.0, e_io(shn));
                let poly = round_rect_poly(pcx - pw / 2.0, by - bh / 2.0 - lift, pw, bh, 14.0);
                cv.draw_image_in_polygon(&tx.glo[G_WHITE], sx - 30.0, by - 50.0, 60.0, 100.0, &poly);
                // JS restore()
                cv.set_blend(Blend::Over);
            }
            cv.set_alpha(al);
            cv.fill_text(BTN, pcx, by + 1.0 - lift, F_BTN.0, F_BTN.1, Align::Center, hx(0x03170b));
            // ghost
            cv.begin_path();
            cv.round_rect(gcx - gw / 2.0, by - bh / 2.0, gw, bh, 14.0);
            cv.fill(&Paint::Solid(Rgba::rgba(255, 255, 255, if hg { 0.16 } else { 0.07 })));
            cv.stroke(&Paint::Solid(Rgba::rgba(207, 233, 255, 0.28)));
            cv.fill_text(BTN_NO, gcx, by + 1.0, F_BTN2.0, F_BTN2.1, Align::Center, hx(0xeaf4ff));
            cv.t0();
            if kb > 0.5 && f.interactive {
                hits.push(Hit { id: HitId::Tour, x: pcx - pw / 2.0, y: by - bh / 2.0, w: pw, h: bh });
                hits.push(Hit { id: HitId::No, x: gcx - gw / 2.0, y: by - bh / 2.0, w: gw, h: bh });
            }
        }
    }
    // ---- the logo itself (always on top) (lines 670-679) ----
    if t >= T_FILL - 0.01 {
        let ig = t - T_FILL - 0.04;
        let fill = sstep(T_FILL, T_FILL + 0.08, t);
        let flash = ((if ig > 0.0 { (-ig * 6.0).exp() } else { 0.0 })
            + (if t > T_WAVE { 0.35 * (-(t - T_WAVE) * 6.0).exp() } else { 0.0 })).min(0.75);
        let pop = 1.0
            + (if ig > 0.0 { 0.22 * (-ig * 7.0).exp() * (ig * 20.0).cos() } else { 0.0 })
            + (if t > T_WAVE { 0.12 * (-(t - T_WAVE) * 6.0).exp() * ((t - T_WAVE) * 18.0).cos() } else { 0.0 });
        let a_s = if ig > 0.0 { e_out_back(cl01(ig / 0.32), 2.6) } else { 0.0 };
        let rim = sstep(T_WAVE - 0.03, T_WAVE, t) * (1.0 - sstep(T_WAVE + 0.1, T_WAVE + 0.7, t));
        let al = 1.0 - sstep(T_LAND + 0.35, T_LAND + 0.6, t);
        draw_logo(cv, a, lx, ly, lr0 * pop, al, fill, flash, a_s, rim);
    }
    // ---- landing: two-ring ping, sparkle echo of the old logo's glint, title-bar glint (lines 681-687) ----
    let [mx, my] = f.land;
    let lu = t - T_LAND;
    if lu > 0.0 && lu < 0.8 {
        cv.set_blend(Blend::Lighter);
        for r in 0..2 {
            let u = cl01((lu - r as f32 * 0.1) / 0.6);
            if u <= 0.0 || u >= 1.0 { continue; }
            cv.set_alpha((1.0 - u) * if r == 1 { 0.6 } else { 0.95 });
            cv.set_line_width(if r == 1 { 1.5 } else { 2.4 });
            cv.begin_path();
            cv.arc(mx, my, 8.0 + e_out_c(u) * if r == 1 { 44.0 } else { 56.0 }, 0.0, TAU, false);
            cv.stroke(&Paint::Solid(if r == 1 { col::BLUE } else { col::MINT }));
        }
        cv.set_alpha((1.0 - lu / 0.5).max(0.0) * 0.9);
        cv.draw_image(&tx.glo[G_MINT], mx - 45.0, my - 45.0, 90.0, 90.0);
        cv.set_blend(Blend::Over);
        cv.set_alpha(1.0);
        // JS sparkle(41, 9) for a landing at (29, 20)
        sparkle(cv, a, mx + 12.0, my - 11.0, 24.0, (PI * cl01((lu - 0.05) / 0.45)).sin() * 0.9, lu * 1.5);
    }
    // Title-bar glint: the JS shows a mint-tinted copy of the wordmark through a sliding window; here a soft mint
    // glow sweeps across the real wordmark, clipped to its rect.
    let gl = cl01((lu - 0.12) / 0.45);
    let [wx, wy, ww, wh] = f.wordmark;
    if gl > 0.0 && gl < 1.0 && ww > 0.0 && wh > 0.0 {
        cv.t0();
        cv.set_clip_rect(Some((wx, wy, ww, wh)));
        cv.set_blend(Blend::Lighter);
        cv.set_alpha((PI * gl).sin());
        let gx = lerp(wx - 4.0, wx + ww, e_io(gl));
        let (gw, gh) = (40.0, wh * 1.6);
        cv.draw_image(&tx.glo[G_MINT], gx - gw / 2.0, wy + wh / 2.0 - gh / 2.0, gw, gh);
        cv.set_clip_rect(None);
        cv.set_alpha(1.0);
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn l2_gradient_stops() {
        assert_eq!(grad_at(&L2G, -1.0), hx(0x7dffb2));
        assert_eq!(grad_at(&L2G, 0.55), hx(0xa8f5d6));
        assert_eq!(grad_at(&L2G, 2.0), hx(0xcfe9ff));
    }
    #[test]
    fn round_rect_polygon_stays_in_bounds() {
        let p = round_rect_poly(10.0, 20.0, 300.0, 54.0, 14.0);
        assert_eq!(p.len(), 28);
        for [x, y] in p { assert!((9.999..=310.001).contains(&x) && (19.999..=74.001).contains(&y)); }
    }
}
