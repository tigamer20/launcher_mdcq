//! JS drawBird(t), featherSprite, ribbonPath (anim-source.js ~lines 258-270 and 490-560).
use super::canvas::{Blend, Canvas, Paint, Sprite};
use super::common::{cl01, col, e_out_back, sstep, Rgba, CX, PI, TAU, T_BIRD, T_DISS, T_WAVE};
use super::scene::{self, BS, ROWS};
use super::Assets;

/// JS FW, FH: feather texture size (tex::FT images are 48 x 320).
const FW: f32 = 48.0;
const FH: f32 = 320.0;
/// JS GLO / SPR indices (`col::CK` order).
const G_WHITE: usize = 0;
const G_ICE: usize = 1;
const G_MINT: usize = 3;
const G_GREEN: usize = 4;

const fn hx(v: u32) -> Rgba { Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

/// JS ribbonPath(cxs, cys, n, w0, taper) (lines 263-268): closed ribbon around a polyline, half-width w0*taper(s).
fn ribbon_path(cv: &mut Canvas, cxs: &[f32], cys: &[f32], w0: f32, taper: impl Fn(f32) -> f32) {
    let n = cxs.len().min(cys.len());
    if n < 2 { return; }
    let mut r = Vec::with_capacity(n);
    let mut l = Vec::with_capacity(n);
    for i in 0..n {
        let s = i as f32 / (n - 1) as f32;
        let (dx, dy) = if i == 0 { (cxs[1] - cxs[0], cys[1] - cys[0]) }
            else if i == n - 1 { (cxs[i] - cxs[i - 1], cys[i] - cys[i - 1]) }
            else { (cxs[i + 1] - cxs[i - 1], cys[i + 1] - cys[i - 1]) };
        let len = { let h = dx.hypot(dy); if h == 0.0 { 1.0 } else { h } };
        let (nx, ny) = (-dy / len, dx / len);
        let w = w0 * taper(s);
        r.push([cxs[i] + nx * w, cys[i] + ny * w]);
        l.push([cxs[i] - nx * w, cys[i] - ny * w]);
    }
    cv.begin_path();
    cv.move_to(r[0][0], r[0][1]);
    for p in &r[1..] { cv.line_to(p[0], p[1]); }
    for p in l.iter().rev() { cv.line_to(p[0], p[1]); }
    cv.close_path();
}

/// JS TB(sd, by) (line 517): bird-local space (x out from the body, y up), mirrored per side.
fn tb(cv: &mut Canvas, sd: f32, by: f32) { cv.t(BS * sd, 0.0, 0.0, -BS, CX, by); }

/// JS drawBird(t) (lines 518-583).
pub fn draw_bird(cv: &mut Canvas, a: &Assets, t: f32) {
    let tx = &a.tex;
    let p = scene::pose(t);
    let by = p.by;
    let vis = sstep(T_BIRD - 0.02, T_BIRD + 0.15, t) * (1.0 - 0.72 * sstep(T_WAVE + 0.04, T_WAVE + 0.28, t));
    let body_fade = 1.0 - sstep(T_DISS, T_DISS + 0.6, t);
    let grow = e_out_back(cl01((t - T_BIRD) / 0.7), 1.6);
    cv.t0();
    cv.set_blend(Blend::Lighter);
    cv.set_alpha(0.3 * vis * body_fade);
    let s = 760.0;
    cv.draw_image(&tx.glo[G_GREEN], CX - s / 2.0, by - s * 0.42, s, s * 0.7);
    // wings (lines 526-541)
    for si in 0..2 {
        let sd = if si == 1 { 1.0 } else { -1.0 };
        // translucent veil (wing volume): leading edge -> secondary/primary tips
        let wv0 = 1.0 - sstep(T_DISS, T_DISS + 0.5, t);
        if wv0 > 0.0 && t > T_BIRD + 0.15 {
            tb(cv, sd, by);
            cv.begin_path();
            let n = 16;
            for k in 0..n {
                let c = scene::chain_at(&p, k as f32 / (n - 1) as f32);
                if k > 0 { cv.line_to(c[0], c[1]) } else { cv.move_to(c[0], c[1]) }
            }
            for row in [0usize, 1] {
                let rw = ROWS[row];
                let mut i = rw.n as i32 - 1;
                while i >= 0 {
                    let fd = scene::feather_def(&p, t, row, i as usize);
                    let q = scene::feather_pt(&fd, 0.78 * fd.vis);
                    cv.line_to(q[0], q[1]);
                    i -= 2;
                }
            }
            cv.close_path();
            let g = Paint::Linear { x0: 0.0, y0: 0.0, x1: 560.0, y1: 160.0, stops: vec![(0.0, col::GREEN), (0.6, col::BLUE), (1.0, col::ICE)] };
            cv.set_alpha(0.1 * vis * wv0);
            cv.fill(&g);
        }
        for (row, rw) in ROWS.iter().enumerate() {
            for i in 0..rw.n {
                let fd = scene::feather_def(&p, t, row, i);
                if fd.g <= 0.01 || fd.vis <= 0.01 { continue; }
                let al = rw.al * vis * (fd.g * 1.5).min(1.0);
                if al < 0.01 { continue; }
                tb(cv, sd, by);
                cv.set_alpha(al);
                feather_sprite(cv, &tx.ft[rw.tex[i & 1]], fd.rx, fd.ry, fd.a, fd.l, rw.w * (0.55 + 0.45 * fd.g.min(1.0)), fd.vis);
            }
        }
        // leading edge (bone of light)
        let wv = 1.0 - sstep(T_DISS, T_DISS + 0.55, t);
        let bq = cl01((t - T_BIRD - 0.08) / 0.6) * wv;
        if bq > 0.0 {
            tb(cv, sd, by);
            let n = 20;
            let mut cxs = [0f32; 20];
            let mut cys = [0f32; 20];
            for k in 0..n {
                let c = scene::chain_at(&p, k as f32 / (n - 1) as f32 * bq);
                cxs[k] = c[0];
                cys[k] = c[1];
            }
            let tp = |s: f32| 1.0 - s * 0.8;
            let bone_a = vis * sstep(T_BIRD + 0.2, T_BIRD + 0.6, t);
            cv.set_alpha(0.16 * bone_a);
            ribbon_path(cv, &cxs, &cys, 14.0, tp);
            cv.fill(&Paint::Solid(col::ICE));
            cv.set_alpha(0.6 * bone_a);
            ribbon_path(cv, &cxs, &cys, 3.6, tp);
            cv.fill(&Paint::Solid(col::WHITE));
        }
    }
    cv.t0();
    let ba = vis * body_fade;
    if ba > 0.01 {
        let gs = grow.max(0.01);
        // tail: short wide rounded fan (line 546)
        for j in 0..9 {
            let jj = j as f32 - 4.0;
            let an = PI / 2.0 + jj * 0.17 + (t * 1.7 + j as f32).sin() * 0.02;
            cv.t0();
            cv.set_alpha(0.24 * ba);
            let img = if j & 1 == 1 { &tx.ft[super::tex::FT_C] } else { &tx.ft[super::tex::FT_S2] };
            feather_sprite(cv, img, CX + jj * 6.0 * gs, by + 46.0 * gs, an, (112.0 - jj.abs() * 5.0) * gs, 44.0 * gs, 1.0);
        }
        cv.t(gs, 0.0, 0.0, gs, CX - CX * gs, by - by * gs);
        // body: broad soft teardrop (dark base for silhouette, then light) (lines 549-555)
        let body_path = |cv: &mut Canvas| {
            cv.begin_path();
            cv.move_to(CX, by - 78.0);
            cv.bezier_to(CX + 70.0, by - 78.0, CX + 74.0, by + 8.0, CX + 58.0, by + 58.0);
            cv.quad_to(CX + 40.0, by + 104.0, CX, by + 106.0);
            cv.quad_to(CX - 40.0, by + 104.0, CX - 58.0, by + 58.0);
            cv.bezier_to(CX - 74.0, by + 8.0, CX - 70.0, by - 78.0, CX, by - 78.0);
            cv.close_path();
        };
        cv.set_blend(Blend::Over);
        cv.set_alpha(0.85 * ba);
        body_path(cv);
        cv.fill(&Paint::Solid(hx(0x06201f)));
        cv.set_blend(Blend::Lighter);
        let g = Paint::Linear { x0: CX, y0: by - 74.0, x1: CX, y1: by + 102.0, stops: vec![
            (0.0, Rgba::rgba(235, 248, 255, 0.9)), (0.45, Rgba::rgba(190, 230, 255, 0.7)), (1.0, Rgba::rgba(125, 255, 178, 0.55))] };
        cv.set_alpha(0.55 * ba);
        body_path(cv);
        cv.fill(&g);
        cv.set_line_width(5.0);
        cv.set_alpha(0.14 * ba);
        cv.stroke(&Paint::Solid(col::ICE));
        cv.set_alpha(0.3 * ba);
        cv.draw_image(&tx.glo[G_ICE], CX - 130.0, by - 120.0, 260.0, 260.0);
        // snowy-owl barring (dark-teal chevrons) (lines 557-560)
        cv.set_blend(Blend::Over);
        cv.set_alpha(0.32 * ba);
        cv.begin_path();
        const BAR: [[f32; 2]; 11] = [[-36.0, 40.0], [36.0, 40.0], [-42.0, 58.0], [42.0, 58.0], [-30.0, 74.0], [30.0, 74.0], [-14.0, 84.0], [14.0, 84.0], [0.0, 92.0], [-46.0, 22.0], [46.0, 22.0]];
        for [bx, byy] in BAR {
            let (x, y) = (CX + bx, by + byy);
            cv.move_to(x - 7.0, y - 2.0);
            cv.line_to(x, y + 2.0);
            cv.line_to(x + 7.0, y - 2.0);
            cv.line_to(x + 7.0, y + 1.0);
            cv.line_to(x, y + 5.0);
            cv.line_to(x - 7.0, y + 1.0);
            cv.close_path();
        }
        cv.fill(&Paint::Solid(hx(0x0b4a48)));
        // head: big, round, no tufts, merges into the shoulders (lines 562-565)
        let hy = by - 70.0;
        cv.set_alpha(0.65 * ba);
        cv.begin_path();
        cv.arc(CX, hy, 46.0, 0.0, TAU, false);
        cv.fill(&Paint::Solid(hx(0x06201f)));
        cv.set_blend(Blend::Lighter);
        let g = Paint::Linear { x0: CX, y0: hy - 46.0, x1: CX, y1: hy + 46.0, stops: vec![
            (0.0, Rgba::rgba(240, 250, 255, 0.95)), (1.0, Rgba::rgba(180, 225, 255, 0.7))] };
        cv.set_alpha(0.55 * ba);
        cv.begin_path();
        cv.arc(CX, hy, 46.0, 0.0, TAU, false);
        cv.fill(&g);
        // facial disc (line 567): the JS fills two overlapping circles in one non-zero path, i.e. their union.
        // Built here as one outline so the additive fill does not double up where they overlap.
        cv.set_alpha(0.16 * ba);
        cv.begin_path();
        let (dr, dd) = (23.0f32, 16.0f32);
        let ai = (-dd / dr).acos(); // angle of the intersection points seen from the right centre
        cv.arc(CX + dd, hy + 5.0, dr, -ai, ai, false);
        cv.arc(CX - dd, hy + 5.0, dr, PI - ai, PI + ai, false);
        cv.close_path();
        cv.fill(&Paint::Solid(col::WHITE));
        cv.set_alpha(0.25 * ba);
        cv.draw_image(&tx.glo[G_WHITE], CX - 70.0, hy - 70.0, 140.0, 140.0);
        // brow V (line 570)
        cv.set_line_width(2.6);
        cv.set_alpha(0.55 * ba);
        cv.begin_path();
        cv.move_to(CX - 36.0, hy - 10.0);
        cv.quad_to(CX - 16.0, hy - 12.0, CX, hy + 2.0);
        cv.quad_to(CX + 16.0, hy - 12.0, CX + 36.0, hy - 10.0);
        cv.stroke(&Paint::Solid(col::ICE));
        // eyes: dark socket, mint iris, pupil, white glint (open at birth, one blink) (lines 572-577)
        let eo = sstep(T_BIRD + 0.35, T_BIRD + 0.6, t) * (1.0 - (PI * cl01((t - 4.05) / 0.14)).sin());
        if eo > 0.02 {
            for e in [-1.0f32, 1.0] {
                let (ex, ey) = (CX + e * 16.0, hy + 4.0);
                cv.set_blend(Blend::Over);
                cv.set_alpha(0.85 * ba);
                cv.begin_path();
                cv.ellipse(ex, ey, 11.0, 11.0 * eo);
                cv.fill(&Paint::Solid(hx(0x03140f)));
                cv.set_blend(Blend::Lighter);
                cv.set_alpha(ba);
                cv.begin_path();
                cv.ellipse(ex, ey, 8.0, 8.0 * eo);
                cv.fill(&Paint::Solid(col::MINT));
                cv.set_blend(Blend::Over);
                cv.set_alpha(0.9 * ba);
                cv.begin_path();
                cv.ellipse(ex, ey, 3.6, 3.6 * eo);
                cv.fill(&Paint::Solid(hx(0x04150c)));
                cv.set_blend(Blend::Lighter);
                cv.set_alpha(ba);
                cv.draw_image(&tx.glo[G_MINT], ex - 20.0, ey - 20.0, 40.0, 40.0);
                cv.begin_path();
                cv.arc(ex - 2.5, ey - 2.5 * eo, 1.8, 0.0, TAU, false);
                cv.fill(&Paint::Solid(col::WHITE));
            }
        }
        // beak (lines 579-580)
        cv.set_blend(Blend::Over);
        cv.set_alpha(0.8 * ba);
        cv.begin_path();
        cv.move_to(CX - 5.0, hy + 12.0);
        cv.line_to(CX + 5.0, hy + 12.0);
        cv.line_to(CX, hy + 22.0);
        cv.close_path();
        cv.fill(&Paint::Solid(hx(0x0a2a26)));
        cv.set_blend(Blend::Lighter);
        cv.set_line_width(1.0);
        cv.set_alpha(0.6 * ba);
        cv.stroke(&Paint::Solid(col::ICE));
        cv.t0();
    }
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}

/// JS featherSprite(img, rx, ry, a, L, w, vis) (lines 270-272): post-multiplies the transform then draws (caller resets with t0/t()).
#[allow(clippy::too_many_arguments)]
pub fn feather_sprite(cv: &mut Canvas, img: &Sprite, rx: f32, ry: f32, an: f32, l: f32, w: f32, vis: f32) {
    let (dx, dy) = (an.cos(), an.sin());
    cv.transform(-dy * w / FW, dx * w / FW, -dx * l / FH, -dy * l / FH, rx, ry);
    if vis >= 1.0 {
        cv.draw_image(img, -FW / 2.0, -FH, FW, FH);
    } else {
        // tip crop = image sub-rect
        let h = FH * vis;
        cv.draw_image_sub(img, 0.0, FH - h, FW, h, -FW / 2.0, -h, FW, h);
    }
}

/// JS featherRay(x, y, an, L, w) (line 514): post-multiplies the transform (caller resets).
pub fn feather_ray(cv: &mut Canvas, a: &Assets, x: f32, y: f32, an: f32, l: f32, w: f32) {
    let (dx, dy) = (an.cos(), an.sin());
    cv.transform(-dy * w / 32.0, dx * w / 32.0, -dx * l / 512.0, -dy * l / 512.0, x, y);
    cv.draw_image(&a.tex.ray, -16.0, -512.0, 32.0, 512.0);
}

/// JS sparkle(x, y, s, a, rot) (lines 273-275). Leaves the transform at T0, alpha 1, blend Over.
pub fn sparkle(cv: &mut Canvas, a: &Assets, x: f32, y: f32, s: f32, al: f32, rot: f32) {
    if al <= 0.01 { return; }
    cv.set_blend(Blend::Lighter);
    let (c, sn) = (rot.cos(), rot.sin());
    cv.t(c, sn, -sn, c, x, y);
    cv.set_alpha(al);
    cv.draw_image(&a.tex.glo[G_WHITE], -s, -s * 0.07, 2.0 * s, s * 0.14);
    cv.draw_image(&a.tex.glo[G_WHITE], -s * 0.07, -s, s * 0.14, 2.0 * s);
    cv.set_alpha(al * 0.7);
    cv.draw_image(&a.tex.glo[G_MINT], -s * 0.5, -s * 0.5, s, s);
    cv.t0();
    cv.set_alpha(1.0);
    cv.set_blend(Blend::Over);
}
