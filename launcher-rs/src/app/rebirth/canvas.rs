//! A small Canvas2D look-alike that records egui meshes, so `design/anim-source.js` can be ported almost line by line.
//!
//! Coordinates: every call takes STAGE coordinates (1000 x 620, see `common::W/H`) transformed by the current
//! transform, exactly like the JS `T(...)` helper: `screen = stage_map( CZ-zoom-about-centre( shake + M * p ) )`.
//! Output: `finish()` returns `egui::Shape`s to append to a painter, in draw order.
//!
//! Blending: `Blend::Over` is normal source-over; `Blend::Lighter` is additive (JS 'lighter'), achieved in egui by
//! premultiplied vertex colours whose alpha is 0. Textures are premultiplied (egui default).
//! Gradients are evaluated per vertex: implementations must subdivide geometry enough that gradients look smooth
//! (split rects into bands at stops, rings for radial gradients, etc.).
//! Anti-aliasing: there is no MSAA. Filled shapes get a ~1 screen-pixel feather on their outline (like egui's
//! tessellator); thin strokes use egui-style feathered tessellation too.
//!
//! Implementation notes:
//! - The current transform is kept fully composed (user matrix, zoom, shake, stage->screen map), like the canvas
//!   matrix set by the JS `T()`; `transform()` post-multiplies it, so the result is the same.
//! - Paths are stored as screen-space points (canvas transforms points when they are added). Gradients use the
//!   transform active at fill time (canvas semantics), through its inverse.
//! - `fill()` fills each subpath on its own (overlapping subpaths blend twice); use `fill_evenodd`/`fill_ring` for
//!   holes and annuli, as the port does.
#![allow(dead_code)]
use super::common::{Rgba, CX, CY, H, TAU, W};
use eframe::egui::{
    self,
    epaint::{Mesh, Vertex, WHITE_UV},
    pos2, vec2, Color32, FontFamily, FontId, Pos2, Rect, Shape, TextureId, Vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend { Over, Lighter }

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Rgba),
    /// JS createLinearGradient(x0,y0,x1,y1) in the user space active when filling; stops are (offset 0..1, colour).
    Linear { x0: f32, y0: f32, x1: f32, y1: f32, stops: Vec<(f32, Rgba)> },
    /// JS createRadialGradient(cx,cy,r0,cx,cy,r1) (concentric only).
    Radial { cx: f32, cy: f32, r0: f32, r1: f32, stops: Vec<(f32, Rgba)> },
}

/// A rectangle of a texture, with the size in source pixels (what JS drawImage source coordinates refer to).
#[derive(Clone, Copy, Debug)]
pub struct Sprite { pub id: TextureId, pub uv: Rect, pub w: f32, pub h: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align { Left, Center }

/// Font weights available (Outfit, see `app::theme`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight { Regular, Semi, Black }

/// Affine matrix in canvas order (a, b, c, d, e, f): x' = a x + c y + e, y' = b x + d y + f.
type Mat = [f32; 6];

const IDENT: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m * n` (apply `n` first), i.e. canvas `transform(n)` on top of `m`.
fn mat_mul(m: &Mat, n: &Mat) -> Mat {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

#[inline]
fn mat_apply(m: &Mat, x: f32, y: f32) -> Pos2 { pos2(m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]) }

fn mat_inv(m: &Mat) -> Option<Mat> {
    let det = m[0] * m[3] - m[1] * m[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let id = 1.0 / det;
    let (a, b, c, d) = (m[3] * id, -m[1] * id, -m[2] * id, m[0] * id);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// Average linear scale of a matrix (used for line widths, text sizes, segment counts).
fn mat_scale(m: &Mat) -> f32 { (m[0] * m[3] - m[1] * m[2]).abs().sqrt() }

#[inline]
fn cross(a: Vec2, b: Vec2) -> f32 { a.x * b.y - a.y * b.x }

/// Twice the signed area (positive for the orientation whose outward edge normal is (dy, -dx)).
fn signed_area2(p: &[Pos2]) -> f32 {
    let n = p.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        s += a.x * b.y - b.x * a.y;
    }
    s
}

fn cl01(x: f32) -> f32 { x.clamp(0.0, 1.0) }

/// Canvas gradient colour at offset `t` (clamped: first/last stop colour outside 0..1).
fn eval_stops(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    let Some(first) = stops.first() else { return Rgba(0.0, 0.0, 0.0, 0.0) };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (o0, c0) = w[0];
        let (o1, c1) = w[1];
        if t <= o1 {
            let span = o1 - o0;
            return if span <= 1e-9 { c1 } else { c0.lerp(c1, (t - o0) / span) };
        }
    }
    stops[stops.len() - 1].1
}

/// Straight colour * global alpha -> premultiplied egui colour; additive blend keeps alpha at 0.
fn to_c32(c: Rgba, alpha: f32, blend: Blend) -> Color32 {
    let a = cl01(c.3) * alpha;
    let q = |v: f32| (cl01(v) * 255.0 + 0.5) as u8;
    let (r, g, b) = (q(c.0 * a), q(c.1 * a), q(c.2 * a));
    match blend {
        Blend::Over => Color32::from_rgba_premultiplied(r, g, b, q(a)),
        Blend::Lighter => Color32::from_rgba_premultiplied(r, g, b, 0),
    }
}

/// A paint resolved for screen-space evaluation (alpha and blend folded in).
enum SPaint<'a> {
    Solid(Color32),
    /// `t = tx * x + ty * y + t0` in screen space (affine maps keep it affine).
    Lin { tx: f32, ty: f32, t0: f32, stops: &'a [(f32, Rgba)], alpha: f32, blend: Blend },
    Rad { inv: Mat, cx: f32, cy: f32, r0: f32, r1: f32, stops: &'a [(f32, Rgba)], alpha: f32, blend: Blend },
}

impl SPaint<'_> {
    fn at(&self, p: Pos2) -> Color32 {
        match self {
            SPaint::Solid(c) => *c,
            SPaint::Lin { tx, ty, t0, stops, alpha, blend } => to_c32(eval_stops(stops, tx * p.x + ty * p.y + t0), *alpha, *blend),
            SPaint::Rad { inv, cx, cy, r0, r1, stops, alpha, blend } => {
                let u = mat_apply(inv, p.x, p.y);
                let d = (u.x - cx).hypot(u.y - cy);
                to_c32(eval_stops(stops, (d - r0) / (r1 - r0)), *alpha, *blend)
            }
        }
    }
    fn lin_t(&self, p: Pos2) -> f32 {
        match self {
            SPaint::Lin { tx, ty, t0, .. } => tx * p.x + ty * p.y + t0,
            _ => 0.0,
        }
    }
}

/// Vertex used by the CPU clippers (premultiplied float colour so interpolation matches the GPU).
#[derive(Clone, Copy, Debug)]
struct CV { p: Pos2, uv: Pos2, c: [f32; 4] }

impl CV {
    fn from_vertex(v: &Vertex) -> CV {
        let a = v.color.to_array();
        CV { p: v.pos, uv: v.uv, c: [a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32] }
    }
    fn lerp(&self, o: &CV, t: f32) -> CV {
        let l = |a: f32, b: f32| a + (b - a) * t;
        CV {
            p: pos2(l(self.p.x, o.p.x), l(self.p.y, o.p.y)),
            uv: pos2(l(self.uv.x, o.uv.x), l(self.uv.y, o.uv.y)),
            c: [l(self.c[0], o.c[0]), l(self.c[1], o.c[1]), l(self.c[2], o.c[2]), l(self.c[3], o.c[3])],
        }
    }
    fn vertex(&self) -> Vertex {
        let q = |v: f32| (v.clamp(0.0, 255.0) + 0.5) as u8;
        Vertex { pos: self.p, uv: self.uv, color: Color32::from_rgba_premultiplied(q(self.c[0]), q(self.c[1]), q(self.c[2]), q(self.c[3])) }
    }
}

/// Sutherland-Hodgman against one half plane `f(v) >= 0` (f affine in the vertex position).
fn clip_half(input: &[CV], out: &mut Vec<CV>, f: impl Fn(&CV) -> f32) {
    out.clear();
    let n = input.len();
    if n == 0 {
        return;
    }
    for i in 0..n {
        let a = &input[i];
        let b = &input[(i + 1) % n];
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(*a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            out.push(a.lerp(b, t));
        }
    }
}

/// Clip a convex polygon against an axis-aligned rect, in place (`tmp` is scratch).
fn clip_to_rect(poly: &mut Vec<CV>, tmp: &mut Vec<CV>, r: Rect) {
    clip_half(poly, tmp, |v| v.p.x - r.min.x);
    clip_half(tmp, poly, |v| r.max.x - v.p.x);
    clip_half(poly, tmp, |v| v.p.y - r.min.y);
    clip_half(tmp, poly, |v| r.max.y - v.p.y);
}

#[derive(Clone, Copy, Debug)]
struct Sub { start: usize, closed: bool }

pub struct Canvas {
    ctx: egui::Context,
    /// The egui rect the stage is fitted on.
    screen: Rect,
    /// Stage -> screen: `screen = (ox, oy) + s * stage`.
    s: f32,
    ox: f32,
    oy: f32,
    /// One physical pixel in points (feather width) and the curve flattening tolerance in points.
    feather: f32,
    tol: f32,
    shx: f32,
    shy: f32,
    cz: f32,
    /// Fully composed current matrix (user -> screen) and its cached inverse.
    m: Mat,
    inv: Option<Option<Mat>>,
    alpha: f32,
    blend: Blend,
    lw: f32,
    clip: Option<Rect>,
    /// Font atlas size the text UVs were normalised with (see `finish`).
    font_res: Option<[usize; 2]>,
    // path
    pts: Vec<Pos2>,
    subs: Vec<Sub>,
    open: bool,
    start: Option<Pos2>,
    // output
    mesh: Mesh,
    shapes: Vec<Shape>,
    // scratch buffers (reused between calls)
    sc_a: Vec<Pos2>,
    sc_b: Vec<Pos2>,
    sc_c: Vec<Pos2>,
    sc_tri: Vec<u32>,
    sc_ring: Vec<u32>,
    sc_cv: Vec<CV>,
    sc_cv2: Vec<CV>,
    sc_cv3: Vec<CV>,
}

impl Canvas {
    /// `screen`: the egui rect the 1000 x 620 stage is mapped onto ("cover" fit, centred).
    pub fn new(ctx: &egui::Context, screen: Rect) -> Self {
        let s = (screen.width() / W).max(screen.height() / H).max(1e-6);
        let c = screen.center();
        let ppp = ctx.pixels_per_point().max(0.1);
        let mut cv = Canvas {
            ctx: ctx.clone(),
            screen,
            s,
            ox: c.x - s * CX,
            oy: c.y - s * CY,
            feather: 1.0 / ppp,
            tol: 0.25 / ppp,
            shx: 0.0,
            shy: 0.0,
            cz: 1.0,
            m: IDENT,
            inv: None,
            alpha: 1.0,
            blend: Blend::Over,
            lw: 1.0,
            clip: None,
            font_res: None,
            pts: Vec::with_capacity(256),
            subs: Vec::with_capacity(16),
            open: false,
            start: None,
            mesh: Mesh::with_texture(TextureId::default()),
            shapes: Vec::with_capacity(64),
            sc_a: Vec::new(),
            sc_b: Vec::new(),
            sc_c: Vec::new(),
            sc_tri: Vec::new(),
            sc_ring: Vec::new(),
            sc_cv: Vec::new(),
            sc_cv2: Vec::new(),
            sc_cv3: Vec::new(),
        };
        cv.t0();
        cv
    }
    /// Stage -> screen scale factor currently used (JS `S`).
    pub fn scale(&self) -> f32 { self.s }
    /// Map a stage point (no transform) to screen, and back. Used for hit testing and anchors.
    pub fn to_screen(&self, x: f32, y: f32) -> egui::Pos2 { pos2(self.ox + self.s * x, self.oy + self.s * y) }
    pub fn to_stage(&self, p: egui::Pos2) -> (f32, f32) { ((p.x - self.ox) / self.s, (p.y - self.oy) / self.s) }
    /// The part of the stage visible on screen ("cover" fit crops it), as (x0, y0, x1, y1) in stage coordinates.
    pub fn visible_stage(&self) -> (f32, f32, f32, f32) {
        let (x0, y0) = self.to_stage(self.screen.min);
        let (x1, y1) = self.to_stage(self.screen.max);
        (x0, y0, x1, y1)
    }

    /// JS globals SHX/SHY (screen shake, in stage units) and CZ (camera zoom about CX,CY). Applied by `t()`.
    pub fn set_shake(&mut self, x: f32, y: f32) { self.shx = x; self.shy = y; }
    pub fn set_zoom(&mut self, z: f32) { self.cz = z; }
    /// JS `T(a,b,c,d,e,f)`: set the user transform (shake + zoom applied on top).
    pub fn t(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        // anim-source.js line 24: setTransform(S*z*a,S*z*b,S*z*c,S*z*d,S*(CX+z*(e-CX)+SHX),S*(CY+z*(f-CY)+SHY))
        let (s, z) = (self.s, self.cz);
        self.m = [
            s * z * a,
            s * z * b,
            s * z * c,
            s * z * d,
            self.ox + s * (CX + z * (e - CX) + self.shx),
            self.oy + s * (CY + z * (f - CY) + self.shy),
        ];
        self.inv = None;
    }
    /// JS `T0()`.
    pub fn t0(&mut self) { self.t(1.0, 0.0, 0.0, 1.0, 0.0, 0.0) }
    /// JS `ctx.transform(a,b,c,d,e,f)`: post-multiply the current transform.
    pub fn transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        self.m = mat_mul(&self.m, &[a, b, c, d, e, f]);
        self.inv = None;
    }

    /// JS globalAlpha / globalCompositeOperation / lineWidth. Plain fields semantics: they persist until changed.
    pub fn set_alpha(&mut self, a: f32) { self.alpha = if a.is_finite() { cl01(a) } else { 0.0 }; }
    pub fn set_blend(&mut self, b: Blend) { self.blend = b; }
    pub fn set_line_width(&mut self, w: f32) { if w.is_finite() && w > 0.0 { self.lw = w; } }
    /// Clip subsequent drawing to an axis-aligned stage rect (under the CURRENT transform's translation/scale);
    /// `None` removes it. (JS `save(); rect(); clip(); ... restore()` for rectangles only.)
    pub fn set_clip_rect(&mut self, r: Option<(f32, f32, f32, f32)>) {
        self.clip = r.map(|(x, y, w, h)| {
            let mut b = Rect::NOTHING;
            for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                b.extend_with(mat_apply(&self.m, px, py));
            }
            b
        });
    }

    // ---- path building (user space; points are transformed when added, like canvas) ----
    pub fn begin_path(&mut self) {
        self.pts.clear();
        self.subs.clear();
        self.open = false;
        self.start = None;
    }
    pub fn move_to(&mut self, x: f32, y: f32) {
        let p = mat_apply(&self.m, x, y);
        self.move_to_screen(p);
    }
    pub fn line_to(&mut self, x: f32, y: f32) {
        let p = mat_apply(&self.m, x, y);
        self.line_to_screen(p);
    }
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let c = mat_apply(&self.m, cx, cy);
        let p = mat_apply(&self.m, x, y);
        let p0 = self.ensure_current(c);
        let dd = (p0.to_vec2() - 2.0 * c.to_vec2() + p.to_vec2()).length();
        let n = ((dd / (8.0 * self.tol)).sqrt().ceil() as usize).clamp(1, 200);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let q = pos2(u * u * p0.x + 2.0 * u * t * c.x + t * t * p.x, u * u * p0.y + 2.0 * u * t * c.y + t * t * p.y);
            self.push_pt(q);
        }
    }
    pub fn bezier_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let c1 = mat_apply(&self.m, c1x, c1y);
        let c2 = mat_apply(&self.m, c2x, c2y);
        let p = mat_apply(&self.m, x, y);
        let p0 = self.ensure_current(c1);
        let d1 = (p0.to_vec2() - 2.0 * c1.to_vec2() + c2.to_vec2()).length();
        let d2 = (c1.to_vec2() - 2.0 * c2.to_vec2() + p.to_vec2()).length();
        let n = ((0.75 * d1.max(d2) / self.tol).sqrt().ceil() as usize).clamp(1, 200);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.push_pt(pos2(
                b0 * p0.x + b1 * c1.x + b2 * c2.x + b3 * p.x,
                b0 * p0.y + b1 * c1.y + b2 * c2.y + b3 * p.y,
            ));
        }
    }
    /// JS arc(cx,cy,r,a0,a1, ccw). Starts a line from the current point like canvas does.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, ccw: bool) {
        let r = r.max(0.0);
        // Canvas sweep rules: >= one turn draws the full circle, otherwise the sweep is reduced modulo TAU.
        let sweep = if !ccw {
            if a1 - a0 >= TAU { TAU } else { (a1 - a0).rem_euclid(TAU) }
        } else if a0 - a1 >= TAU {
            -TAU
        } else {
            -((a0 - a1).rem_euclid(TAU))
        };
        let n = self.arc_segments(r, sweep.abs());
        let first = mat_apply(&self.m, cx + r * a0.cos(), cy + r * a0.sin());
        if self.open {
            self.push_pt(first);
        } else {
            self.line_to_screen(first);
        }
        for i in 1..=n {
            let a = a0 + sweep * i as f32 / n as f32;
            let p = mat_apply(&self.m, cx + r * a.cos(), cy + r * a.sin());
            self.push_pt(p);
        }
    }
    /// JS ellipse(cx,cy,rx,ry,0,0,TAU) as its own closed subpath.
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) {
        let n = self.arc_segments(rx.abs().max(ry.abs()), TAU);
        self.move_to(cx + rx, cy);
        for i in 1..n {
            let a = TAU * i as f32 / n as f32;
            self.line_to(cx + rx * a.cos(), cy + ry * a.sin());
        }
        self.close_path();
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close_path();
    }
    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
        if r <= 0.0 {
            self.rect(x, y, w, h);
            return;
        }
        let hp = std::f32::consts::FRAC_PI_2;
        self.move_to(x + r, y);
        self.arc(x + w - r, y + r, r, -hp, 0.0, false);
        self.arc(x + w - r, y + h - r, r, 0.0, hp, false);
        self.arc(x + r, y + h - r, r, hp, 2.0 * hp, false);
        self.arc(x + r, y + r, r, 2.0 * hp, 3.0 * hp, false);
        self.close_path();
        // canvas: roundRect ends with moveTo(x, y)
        self.start = Some(mat_apply(&self.m, x, y));
    }
    pub fn close_path(&mut self) {
        if self.open {
            if let Some(s) = self.subs.last_mut() {
                s.closed = true;
                self.start = self.pts.get(s.start).copied();
            }
            self.open = false;
        }
    }

    /// Fill the current path, non-zero rule, each subpath may be concave (ear clipping).
    pub fn fill(&mut self, paint: &Paint) {
        if self.alpha <= 0.0 {
            return;
        }
        let Some(sp) = self.spaint(paint) else { return };
        let mut poly = std::mem::take(&mut self.sc_c);
        for i in 0..self.subs.len() {
            let (s, e) = self.sub_range(i);
            poly.clear();
            poly.extend_from_slice(&self.pts[s..e]);
            clean_ring(&mut poly);
            if poly.len() < 3 {
                continue;
            }
            // A self-intersecting outline (e.g. the wing veil near the tip) is cut into simple loops at its crossings,
            // which the non-zero rule fills (ear clipping a crossing ring leaves spikes).
            for mut lp in split_simple(&poly) {
                clean_ring(&mut lp);
                if lp.len() < 3 {
                    continue;
                }
                if signed_area2(&lp) < 0.0 {
                    lp.reverse();
                }
                let n = lp.len();
                self.fill_rings(&lp, &[(0, n)], &sp);
            }
        }
        self.sc_c = poly;
    }
    /// Fill with the even-odd rule: subpaths after the first are holes (enough for the logo "A" and rings).
    pub fn fill_evenodd(&mut self, paint: &Paint) {
        if self.alpha <= 0.0 {
            return;
        }
        let Some(sp) = self.spaint(paint) else { return };
        // Rings: the largest one is the outer boundary (normally the first), the others are holes.
        let mut all = std::mem::take(&mut self.sc_c);
        all.clear();
        let mut rings: Vec<(usize, usize)> = Vec::with_capacity(self.subs.len());
        let mut tmp = Vec::new();
        for i in 0..self.subs.len() {
            let (s, e) = self.sub_range(i);
            tmp.clear();
            tmp.extend_from_slice(&self.pts[s..e]);
            clean_ring(&mut tmp);
            if tmp.len() < 3 || signed_area2(&tmp).abs() < 1e-6 {
                continue;
            }
            let st = all.len();
            all.extend_from_slice(&tmp);
            rings.push((st, all.len()));
        }
        if rings.is_empty() {
            self.sc_c = all;
            return;
        }
        let outer = (0..rings.len())
            .max_by(|&a, &b| {
                let aa = signed_area2(&all[rings[a].0..rings[a].1]).abs();
                let bb = signed_area2(&all[rings[b].0..rings[b].1]).abs();
                aa.total_cmp(&bb)
            })
            .unwrap_or(0);
        rings.swap(0, outer);
        for (k, &(s, e)) in rings.iter().enumerate() {
            let a = signed_area2(&all[s..e]);
            if (k == 0) != (a > 0.0) {
                all[s..e].reverse();
            }
        }
        self.fill_rings(&all, &rings, &sp);
        self.sc_c = all;
    }
    /// Stroke every subpath of the current path with the current line width (round caps and joins).
    /// Canvas2D strokes a whole path as ONE coverage mask; egui can only blend each triangle. So open subpaths that
    /// share an endpoint with exactly one other are chained into one polyline (a real join, no double cap), and an
    /// endpoint shared by 3+ subpaths gets no cap at all (the segments meeting there already cover it). Otherwise
    /// every crack-network junction would get one additive round cap per edge.
    pub fn stroke(&mut self, paint: &Paint) {
        if self.alpha <= 0.0 {
            return;
        }
        let Some(sp) = self.spaint(paint) else { return };
        let w = self.lw * mat_scale(&self.m);
        if w <= 0.0 || !w.is_finite() {
            return;
        }
        let mut poly = std::mem::take(&mut self.sc_c);
        let mut opens: Vec<Vec<Pos2>> = Vec::new();
        for i in 0..self.subs.len() {
            let (s, e) = self.sub_range(i);
            poly.clear();
            poly.extend_from_slice(&self.pts[s..e]);
            let closed = self.subs[i].closed;
            dedup(&mut poly);
            if closed && poly.len() > 2 && poly[0].distance(poly[poly.len() - 1]) < 1e-4 {
                poly.pop();
            }
            if closed && poly.len() > 2 {
                self.stroke_poly(&poly, true, w, &sp, true, true);
            } else if poly.len() >= 2 {
                opens.push(poly.clone());
            }
        }
        self.sc_c = poly;
        if opens.len() == 1 {
            self.stroke_poly(&opens[0], false, w, &sp, true, true);
        } else if !opens.is_empty() {
            for (pts, closed, cap0, cap1) in chain_open(opens) {
                self.stroke_poly(&pts, closed, w, &sp, cap0, cap1);
            }
        }
    }
    /// JS fillRect (does not touch the current path).
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
        if self.alpha <= 0.0 || w == 0.0 || h == 0.0 {
            return;
        }
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        if let Paint::Radial { cx, cy, r0, r1, stops } = paint {
            self.radial_rect(x, y, w, h, *cx, *cy, *r0, *r1, stops);
            return;
        }
        let Some(sp) = self.spaint(paint) else { return };
        let mut poly = std::mem::take(&mut self.sc_c);
        poly.clear();
        for (px, py) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] {
            poly.push(mat_apply(&self.m, px, py));
        }
        if signed_area2(&poly) < 0.0 {
            poly.reverse();
        }
        self.fill_rings(&poly, &[(0, 4)], &sp);
        self.sc_c = poly;
    }
    /// Fill an annulus between r0 < r1 centred at (cx,cy), with a paint (typically Radial). JS `arc(r1); arc(r0, ccw); fill()`.
    pub fn fill_ring(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, paint: &Paint) {
        if self.alpha <= 0.0 {
            return;
        }
        let (r0, r1) = (r0.max(0.0).min(r1), r1.max(r0).max(0.0));
        if r1 <= 0.0 || r1 - r0 <= 1e-6 {
            return;
        }
        let Some(sp) = self.spaint(paint) else { return };
        let sc = mat_scale(&self.m).max(1e-6);
        let fu = self.feather / sc; // one pixel in user units
        let n = self.arc_segments(r1, TAU).max(24);
        // Radii where the colour has a kink: the stops (if the gradient shares the ring's centre), else even steps.
        let mut radii: Vec<f32> = vec![r0];
        match paint {
            Paint::Radial { cx: gx, cy: gy, r0: g0, r1: g1, stops } if (gx - cx).abs() < 1e-3 && (gy - cy).abs() < 1e-3 => {
                for (o, _) in stops.iter() {
                    let r = g0 + o * (g1 - g0);
                    if r > r0 && r < r1 {
                        radii.push(r);
                    }
                }
            }
            Paint::Solid(_) => {}
            _ => {
                for k in 1..16 {
                    radii.push(r0 + (r1 - r0) * k as f32 / 16.0);
                }
            }
        }
        radii.push(r1);
        radii.sort_by(f32::total_cmp);
        radii.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        let start = self.prim_begin(TextureId::default());
        // full-colour bands
        for k in 0..radii.len() - 1 {
            self.ring_band(cx, cy, radii[k], radii[k + 1], n, &sp, false, false);
        }
        // feathered edges: transparent just outside r1 and just inside r0
        self.ring_band(cx, cy, r1, r1 + fu, n, &sp, false, true);
        if r0 > 0.0 {
            self.ring_band(cx, cy, (r0 - fu).max(0.0), r0, n, &sp, true, false);
        }
        self.prim_end(start);
    }

    /// JS drawImage(img, dx, dy, dw, dh).
    pub fn draw_image(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32) {
        self.draw_image_sub(s, 0.0, 0.0, s.w, s.h, dx, dy, dw, dh);
    }
    /// JS drawImage(img, sx, sy, sw, sh, dx, dy, dw, dh) (source rect in the sprite's pixel units).
    pub fn draw_image_sub(&mut self, s: &Sprite, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32) {
        if self.alpha <= 0.0 || dw == 0.0 || dh == 0.0 || s.w <= 0.0 || s.h <= 0.0 {
            return;
        }
        let tint = self.tint();
        let (u0, v0) = (s.uv.min.x + s.uv.width() * sx / s.w, s.uv.min.y + s.uv.height() * sy / s.h);
        let (u1, v1) = (s.uv.min.x + s.uv.width() * (sx + sw) / s.w, s.uv.min.y + s.uv.height() * (sy + sh) / s.h);
        let m = self.m;
        let start = self.prim_begin(s.id);
        let b = self.mesh.vertices.len() as u32;
        let vs = &mut self.mesh.vertices;
        vs.push(Vertex { pos: mat_apply(&m, dx, dy), uv: pos2(u0, v0), color: tint });
        vs.push(Vertex { pos: mat_apply(&m, dx + dw, dy), uv: pos2(u1, v0), color: tint });
        vs.push(Vertex { pos: mat_apply(&m, dx + dw, dy + dh), uv: pos2(u1, v1), color: tint });
        vs.push(Vertex { pos: mat_apply(&m, dx, dy + dh), uv: pos2(u0, v1), color: tint });
        self.mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        self.prim_end(start);
    }
    /// Draw `s` stretched on (dx,dy,dw,dh) but only where it lies inside `polygon` (user-space points, simple polygon,
    /// may be concave). Replaces JS `clip(path); drawImage(...)`.
    pub fn draw_image_in_polygon(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32, polygon: &[[f32; 2]]) {
        if self.alpha <= 0.0 || dw == 0.0 || dh == 0.0 || polygon.len() < 3 {
            return;
        }
        let Some(uvm) = self.uv_mapper(s, dx, dy, dw, dh) else { return };
        let mut poly = std::mem::take(&mut self.sc_c);
        poly.clear();
        poly.extend(polygon.iter().map(|p| mat_apply(&self.m, p[0], p[1])));
        clean_ring(&mut poly);
        if poly.len() < 3 || signed_area2(&poly).abs() < 1e-6 {
            self.sc_c = poly;
            return;
        }
        if signed_area2(&poly) < 0.0 {
            poly.reverse();
        }
        let tint = self.tint();
        let n = poly.len();
        let (mut inner, mut outer) = (std::mem::take(&mut self.sc_a), std::mem::take(&mut self.sc_b));
        offset_ring(&poly, self.feather * 0.5, &mut inner, &mut outer);
        let mut tri = std::mem::take(&mut self.sc_tri);
        let mut ring = std::mem::take(&mut self.sc_ring);
        tri.clear();
        ring.clear();
        ring.extend(0..n as u32);
        earclip(&inner, &ring, &mut tri);
        let start = self.prim_begin(s.id);
        let b = self.mesh.vertices.len() as u32;
        for p in inner.iter() {
            self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: tint });
        }
        for p in outer.iter() {
            self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: Color32::TRANSPARENT });
        }
        self.mesh.indices.extend(tri.iter().map(|i| b + i));
        let nn = n as u32;
        for i in 0..nn {
            let j = (i + 1) % nn;
            self.mesh.indices.extend_from_slice(&[b + i, b + nn + i, b + nn + j, b + i, b + nn + j, b + j]);
        }
        self.prim_end(start);
        self.sc_a = inner;
        self.sc_b = outer;
        self.sc_tri = tri;
        self.sc_ring = ring;
        self.sc_c = poly;
    }
    /// Draw `s` stretched on (dx,dy,dw,dh) only OUTSIDE the closed star-shaped `polygon` (around its centroid) and
    /// inside the stage rect enlarged by 80 px: JS `rect(); polygon; clip('evenodd'); drawImage(...)`.
    pub fn draw_image_outside_polygon(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32, polygon: &[[f32; 2]]) {
        if self.alpha <= 0.0 || dw == 0.0 || dh == 0.0 {
            return;
        }
        let Some(uvm) = self.uv_mapper(s, dx, dy, dw, dh) else { return };
        let m = self.m;
        let mut q: Vec<Pos2> = [(-80.0, -80.0), (W + 80.0, -80.0), (W + 80.0, H + 80.0), (-80.0, H + 80.0)]
            .iter()
            .map(|&(x, y)| mat_apply(&m, x, y))
            .collect();
        if signed_area2(&q) < 0.0 {
            q.reverse();
        }
        let mut poly = std::mem::take(&mut self.sc_c);
        poly.clear();
        poly.extend(polygon.iter().map(|p| mat_apply(&m, p[0], p[1])));
        clean_ring(&mut poly);
        let tint = self.tint();
        if poly.len() < 3 || signed_area2(&poly).abs() < 1e-6 {
            // Nothing to cut out: the whole rect.
            let start = self.prim_begin(s.id);
            let b = self.mesh.vertices.len() as u32;
            for p in &q {
                self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: tint });
            }
            self.mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            self.prim_end(start);
            self.sc_c = poly;
            return;
        }
        if signed_area2(&poly) < 0.0 {
            poly.reverse();
        }
        let n = poly.len();
        let (mut inner, mut outer) = (std::mem::take(&mut self.sc_a), std::mem::take(&mut self.sc_b));
        offset_ring(&poly, self.feather * 0.5, &mut inner, &mut outer);
        let c = poly.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / n as f32;
        let c = c.to_pos2();
        // Ray from the centroid through each (outer-offset) vertex to the rect boundary: (point, edge index).
        let hits: Vec<Option<(Pos2, usize)>> = outer.iter().map(|p| ray_exit(c, *p - c, &q)).collect();
        let start = self.prim_begin(s.id);
        let mut piece: Vec<Pos2> = Vec::with_capacity(10);
        let mut ring: Vec<u32> = Vec::with_capacity(10);
        let mut tri: Vec<u32> = Vec::with_capacity(24);
        for i in 0..n {
            let j = (i + 1) % n;
            let (Some((qi, ei)), Some((qj, ej))) = (hits[i], hits[j]) else { continue };
            piece.clear();
            piece.push(outer[i]);
            piece.push(qi);
            let mut k = ei;
            let mut guard = 0;
            while k != ej && guard < 4 {
                k = (k + 1) % 4;
                piece.push(q[k]);
                guard += 1;
            }
            piece.push(qj);
            piece.push(outer[j]);
            clean_ring(&mut piece);
            if piece.len() < 3 {
                continue;
            }
            if signed_area2(&piece) < 0.0 {
                piece.reverse();
            }
            ring.clear();
            ring.extend(0..piece.len() as u32);
            tri.clear();
            earclip(&piece, &ring, &mut tri);
            let b = self.mesh.vertices.len() as u32;
            for p in &piece {
                self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: tint });
            }
            self.mesh.indices.extend(tri.iter().map(|t| b + t));
        }
        // feather on the inner edge: full at the outer offset, transparent inside the polygon
        let b = self.mesh.vertices.len() as u32;
        for p in outer.iter() {
            self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: tint });
        }
        for p in inner.iter() {
            self.mesh.vertices.push(Vertex { pos: *p, uv: uvm.at(*p), color: Color32::TRANSPARENT });
        }
        let nn = n as u32;
        for i in 0..nn {
            let j = (i + 1) % nn;
            self.mesh.indices.extend_from_slice(&[b + i, b + nn + i, b + nn + j, b + i, b + nn + j, b + j]);
        }
        self.prim_end(start);
        self.sc_a = inner;
        self.sc_b = outer;
        self.sc_c = poly;
    }

    /// Draw one line of text with its baseline at the vertical MIDDLE of the glyph box (JS textBaseline='middle').
    /// `x` is the left edge (Align::Left) or the centre. Honors alpha, blend and the transform (scale+translate).
    pub fn fill_text(&mut self, text: &str, x: f32, y: f32, size: f32, weight: FontWeight, align: Align, color: Rgba) {
        if self.alpha <= 0.0 || text.is_empty() {
            return;
        }
        // Lay out at the UNANIMATED size (stage scale only) and transform the glyph quads by the current matrix:
        // scale animations then reuse the same rasterised glyphs instead of filling the font atlas with a new size
        // every frame (each atlas growth re-uploads the whole atlas). Rotation, skew and the clip rect apply too.
        let px = quant_size(size * self.s);
        if px < 1.0 || mat_scale(&self.m) * size < 0.5 {
            return;
        }
        let galley = self.layout(text, px, weight);
        let res = self.ctx.fonts(|f| f.font_image_resolution());
        self.font_res.get_or_insert(res);
        let norm = vec2(1.0 / res[0].max(1) as f32, 1.0 / res[1].max(1) as f32);
        let k = size / px; // galley points -> user units
        let sz = galley.size() * k;
        let (x0, y0) = (match align { Align::Left => x, Align::Center => x - sz.x / 2.0 }, y - sz.y / 2.0);
        let c = to_c32(color, self.alpha, self.blend);
        let m = self.m;
        // At rest (no scale animation, no rotation) keep egui's pixel-exact glyph placement: crisp text.
        let rest = (m[1].abs() + m[2].abs()) < 1e-6 && (m[0] - self.s).abs() < 1e-4 && (m[3] - self.s).abs() < 1e-4;
        let ppp = self.ctx.pixels_per_point().max(0.1);
        let origin = mat_apply(&m, x0, y0);
        let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        let start = self.prim_begin(TextureId::default());
        for row in &galley.rows {
            let mesh = &row.visuals.mesh;
            if mesh.is_empty() {
                continue;
            }
            let b = self.mesh.vertices.len() as u32;
            for v in &mesh.vertices {
                let (gx, gy) = (row.pos.x + v.pos.x, row.pos.y + v.pos.y);
                let pos = if rest { origin + vec2(gx, gy) } else { mat_apply(&m, x0 + gx * k, y0 + gy * k) };
                self.mesh.vertices.push(Vertex { pos, uv: pos2(v.uv.x * norm.x, v.uv.y * norm.y), color: c });
            }
            self.mesh.indices.extend(mesh.indices.iter().map(|i| b + i));
        }
        self.prim_end(start);
    }
    /// Width of `text` in stage units at `size` (JS measureText at the stage scale).
    pub fn measure_text(&self, text: &str, size: f32, weight: FontWeight) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let px = quant_size(size * self.s).max(1.0);
        self.layout(text, px, weight).size().x * size / px
    }

    /// All recorded shapes, in order.
    pub fn finish(mut self) -> Vec<Shape> {
        self.flush();
        // Text UVs were normalised with the font atlas size of the first fill_text; if a later layout this frame
        // grew the atlas, rescale them (non-text vertices of the font texture use WHITE_UV = (0, 0): unchanged).
        if let Some(old) = self.font_res {
            let res = self.ctx.fonts(|f| f.font_image_resolution());
            if res != old {
                let f = vec2(old[0] as f32 / res[0].max(1) as f32, old[1] as f32 / res[1].max(1) as f32);
                for shape in &mut self.shapes {
                    if let Shape::Mesh(mesh) = shape {
                        if mesh.texture_id == TextureId::default() {
                            for v in &mut std::sync::Arc::make_mut(mesh).vertices {
                                v.uv = pos2(v.uv.x * f.x, v.uv.y * f.y);
                            }
                        }
                    }
                }
            }
        }
        self.shapes
    }

    /// Lay out (and so rasterise) `text` at its unanimated size, without drawing it: pre-warms the font atlas.
    pub fn prewarm_text(&self, text: &str, size: f32, weight: FontWeight) {
        let px = quant_size(size * self.s);
        if px >= 1.0 && !text.is_empty() {
            let _ = self.layout(text, px, weight);
        }
    }

    // ---------------------------------------------------------------------------------------------------------
    // internals

    fn layout(&self, text: &str, px: f32, weight: FontWeight) -> std::sync::Arc<egui::Galley> {
        let family = match weight {
            FontWeight::Regular => FontFamily::Proportional,
            FontWeight::Semi => FontFamily::Name("outfit-600".into()),
            FontWeight::Black => FontFamily::Name("outfit-800".into()),
        };
        self.ctx.fonts_mut(|f| {
            // Fall back to the default family if the theme fonts are not installed (tests, early frames).
            let family = if f.definitions().families.contains_key(&family) { family } else { FontFamily::Proportional };
            f.layout_no_wrap(text.to_owned(), FontId::new(px, family), Color32::WHITE)
        })
    }

    /// White tint for images: premultiplied alpha, or additive (alpha 0) for 'lighter'.
    fn tint(&self) -> Color32 {
        let a = (self.alpha * 255.0 + 0.5) as u8;
        match self.blend {
            Blend::Over => Color32::from_rgba_premultiplied(a, a, a, a),
            Blend::Lighter => Color32::from_rgba_premultiplied(a, a, a, 0),
        }
    }

    fn inverse(&mut self) -> Option<Mat> {
        if self.inv.is_none() {
            self.inv = Some(mat_inv(&self.m));
        }
        self.inv.flatten()
    }

    fn uv_mapper(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32) -> Option<UvMap> {
        if s.w <= 0.0 || s.h <= 0.0 {
            return None;
        }
        let inv = self.inverse()?;
        Some(UvMap { inv, dx, dy, sx: s.uv.width() / dw, sy: s.uv.height() / dh, u0: s.uv.min.x, v0: s.uv.min.y })
    }

    fn spaint<'a>(&mut self, paint: &'a Paint) -> Option<SPaint<'a>> {
        let (alpha, blend) = (self.alpha, self.blend);
        match paint {
            Paint::Solid(c) => Some(SPaint::Solid(to_c32(*c, alpha, blend))),
            Paint::Linear { x0, y0, x1, y1, stops } => {
                let (gx, gy) = (x1 - x0, y1 - y0);
                let gg = gx * gx + gy * gy;
                if gg <= 1e-12 || stops.is_empty() {
                    return None; // canvas paints nothing with a degenerate linear gradient
                }
                let i = self.inverse()?;
                Some(SPaint::Lin {
                    tx: (gx * i[0] + gy * i[1]) / gg,
                    ty: (gx * i[2] + gy * i[3]) / gg,
                    t0: (gx * (i[4] - x0) + gy * (i[5] - y0)) / gg,
                    stops,
                    alpha,
                    blend,
                })
            }
            Paint::Radial { cx, cy, r0, r1, stops } => {
                if (r1 - r0).abs() <= 1e-9 || stops.is_empty() {
                    return None;
                }
                let inv = self.inverse()?;
                Some(SPaint::Rad { inv, cx: *cx, cy: *cy, r0: *r0, r1: *r1, stops, alpha, blend })
            }
        }
    }

    fn arc_segments(&self, r: f32, sweep: f32) -> usize {
        let rs = (r * mat_scale(&self.m)).max(0.01);
        let step = if rs <= self.tol { std::f32::consts::FRAC_PI_2 } else { 2.0 * (1.0 - self.tol / rs).clamp(-1.0, 1.0).acos() };
        let step = step.max(1e-3);
        ((sweep / step).ceil() as usize).clamp(2, 512)
    }

    fn sub_range(&self, i: usize) -> (usize, usize) {
        let s = self.subs[i].start;
        let e = self.subs.get(i + 1).map_or(self.pts.len(), |n| n.start);
        (s, e)
    }

    fn move_to_screen(&mut self, p: Pos2) {
        // a subpath holding a single point is dropped (it draws nothing)
        if self.open {
            if let Some(last) = self.subs.last() {
                if self.pts.len() - last.start <= 1 {
                    self.pts.truncate(last.start);
                    self.subs.pop();
                }
            }
        }
        self.subs.push(Sub { start: self.pts.len(), closed: false });
        self.pts.push(p);
        self.open = true;
        self.start = Some(p);
    }

    fn line_to_screen(&mut self, p: Pos2) {
        if !self.open {
            match self.start {
                // after closePath/rect, a new subpath starts at the previous subpath's start point
                Some(s) => self.move_to_screen(s),
                None => {
                    self.move_to_screen(p);
                    return;
                }
            }
        }
        self.push_pt(p);
    }

    /// Current point for curves (canvas: with no subpath, the curve starts at its first control point).
    fn ensure_current(&mut self, c: Pos2) -> Pos2 {
        if !self.open {
            match self.start {
                Some(s) => self.move_to_screen(s),
                None => self.move_to_screen(c),
            }
        }
        *self.pts.last().unwrap_or(&c)
    }

    fn push_pt(&mut self, p: Pos2) {
        if !self.open {
            self.move_to_screen(p);
            return;
        }
        if let Some(l) = self.pts.last() {
            if (l.x - p.x).abs() < 1e-5 && (l.y - p.y).abs() < 1e-5 {
                return;
            }
        }
        self.pts.push(p);
    }

    // ---- mesh batching ----

    fn flush(&mut self) {
        if self.mesh.indices.is_empty() {
            self.mesh.vertices.clear();
            return;
        }
        let tex = self.mesh.texture_id;
        let m = std::mem::replace(&mut self.mesh, Mesh::with_texture(tex));
        self.shapes.push(Shape::mesh(m));
    }

    /// Select the texture for the next primitive (closing the batch if it changes); returns the index start.
    fn prim_begin(&mut self, tex: TextureId) -> (usize, usize) {
        if self.mesh.texture_id != tex {
            self.flush();
            self.mesh.texture_id = tex;
        }
        (self.mesh.vertices.len(), self.mesh.indices.len())
    }

    /// Apply the clip rect (CPU side) to the triangles added since `prim_begin`.
    fn prim_end(&mut self, (v0, i0): (usize, usize)) {
        let Some(r) = self.clip else { return };
        let all_in = self.mesh.vertices[v0..].iter().all(|v| r.contains(v.pos));
        if all_in {
            return;
        }
        let mut bb = Rect::NOTHING;
        for v in &self.mesh.vertices[v0..] {
            bb.extend_with(v.pos);
        }
        if !bb.intersects(r) {
            self.mesh.vertices.truncate(v0);
            self.mesh.indices.truncate(i0);
            return;
        }
        let verts: Vec<Vertex> = self.mesh.vertices.split_off(v0);
        let idx: Vec<u32> = self.mesh.indices.split_off(i0);
        let (mut poly, mut tmp) = (std::mem::take(&mut self.sc_cv), std::mem::take(&mut self.sc_cv2));
        for t in idx.chunks_exact(3) {
            let get = |k: u32| (k as usize).checked_sub(v0).and_then(|k| verts.get(k));
            let (Some(a), Some(b), Some(c)) = (get(t[0]), get(t[1]), get(t[2])) else { continue };
            if r.contains(a.pos) && r.contains(b.pos) && r.contains(c.pos) {
                let base = self.mesh.vertices.len() as u32;
                self.mesh.vertices.extend_from_slice(&[*a, *b, *c]);
                self.mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
                continue;
            }
            poly.clear();
            poly.extend_from_slice(&[CV::from_vertex(a), CV::from_vertex(b), CV::from_vertex(c)]);
            clip_to_rect(&mut poly, &mut tmp, r);
            self.push_fan(&poly);
        }
        self.sc_cv = poly;
        self.sc_cv2 = tmp;
    }

    /// Emit a convex polygon of clip vertices as a triangle fan.
    fn push_fan(&mut self, poly: &[CV]) {
        if poly.len() < 3 {
            return;
        }
        let base = self.mesh.vertices.len() as u32;
        self.mesh.vertices.extend(poly.iter().map(CV::vertex));
        for k in 1..poly.len() as u32 - 1 {
            self.mesh.indices.extend_from_slice(&[base, base + k, base + k + 1]);
        }
    }

    // ---- fills ----

    /// Fill `rings` of `pts` (screen space; ring 0 positive-oriented outer boundary, the rest negative holes)
    /// with a 1-pixel feather on every ring.
    fn fill_rings(&mut self, pts: &[Pos2], rings: &[(usize, usize)], sp: &SPaint) {
        let (mut inner, mut outer) = (std::mem::take(&mut self.sc_a), std::mem::take(&mut self.sc_b));
        inner.clear();
        outer.clear();
        let (mut ri, mut ro) = (Vec::new(), Vec::new());
        for &(s, e) in rings {
            offset_ring(&pts[s..e], self.feather * 0.5, &mut ri, &mut ro);
            inner.extend_from_slice(&ri);
            outer.extend_from_slice(&ro);
        }
        let mut tri = std::mem::take(&mut self.sc_tri);
        tri.clear();
        // `inner` may grow with the duplicated bridge vertices.
        let n_inner = inner.len();
        triangulate_with_holes(&mut inner, rings, &mut tri);
        let start = self.prim_begin(TextureId::default());
        match sp {
            SPaint::Solid(c) => {
                let b = self.mesh.vertices.len() as u32;
                self.mesh.vertices.extend(inner.iter().map(|p| Vertex { pos: *p, uv: WHITE_UV, color: *c }));
                self.mesh.indices.extend(tri.iter().map(|i| b + i));
            }
            SPaint::Lin { stops, .. } => {
                let mut poly = std::mem::take(&mut self.sc_cv);
                let (mut t1, mut t2) = (std::mem::take(&mut self.sc_cv2), std::mem::take(&mut self.sc_cv3));
                for t in tri.chunks_exact(3) {
                    let tp = [inner[t[0] as usize], inner[t[1] as usize], inner[t[2] as usize]];
                    self.lin_triangle(&tp, sp, stops, &mut poly, &mut t1, &mut t2);
                }
                self.sc_cv = poly;
                self.sc_cv2 = t1;
                self.sc_cv3 = t2;
            }
            SPaint::Rad { r0, r1, .. } => {
                // Subdivide until edges are short compared with the gradient so per-vertex colours look smooth.
                let sc = mat_scale(&self.m);
                let lmax = ((r1 - r0).abs() * sc / 24.0).max(3.0 * self.feather);
                for t in tri.chunks_exact(3) {
                    let tp = [inner[t[0] as usize], inner[t[1] as usize], inner[t[2] as usize]];
                    self.subdiv_triangle(tp, lmax, sp, 0);
                }
            }
        }
        // feather strips
        let b = self.mesh.vertices.len() as u32;
        for k in 0..n_inner {
            self.mesh.vertices.push(Vertex { pos: inner[k], uv: WHITE_UV, color: sp.at(inner[k]) });
        }
        for p in outer.iter() {
            self.mesh.vertices.push(Vertex { pos: *p, uv: WHITE_UV, color: Color32::TRANSPARENT });
        }
        let no = n_inner as u32;
        for &(s, e) in rings {
            let (s, e) = (s as u32, e as u32);
            let len = e - s;
            for k in 0..len {
                let i = s + k;
                let j = s + (k + 1) % len;
                self.mesh.indices.extend_from_slice(&[b + i, b + no + i, b + no + j, b + i, b + no + j, b + j]);
            }
        }
        self.prim_end(start);
        self.sc_a = inner;
        self.sc_b = outer;
        self.sc_tri = tri;
    }

    /// Emit a triangle split at every stop line of an (affine in screen space) linear gradient.
    fn lin_triangle(&mut self, tp: &[Pos2; 3], sp: &SPaint, stops: &[(f32, Rgba)], poly: &mut Vec<CV>, t1: &mut Vec<CV>, t2: &mut Vec<CV>) {
        let ts = [sp.lin_t(tp[0]), sp.lin_t(tp[1]), sp.lin_t(tp[2])];
        let tmin = ts[0].min(ts[1]).min(ts[2]);
        let tmax = ts[0].max(ts[1]).max(ts[2]);
        let cv = |p: Pos2| {
            let a = sp.at(p).to_array();
            CV { p, uv: WHITE_UV, c: [a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32] }
        };
        // Bands: (-inf, s0], [s0, s1], ..., [s_last, inf).
        let nb = stops.len() + 1;
        for k in 0..nb {
            let lo = if k == 0 { f32::NEG_INFINITY } else { stops[k - 1].0 };
            let hi = if k == stops.len() { f32::INFINITY } else { stops[k].0 };
            if hi < lo || tmax < lo || tmin > hi {
                continue;
            }
            if tmin >= lo && tmax <= hi {
                // the whole triangle is in one band: colours are exact per vertex
                poly.clear();
                poly.extend_from_slice(&[cv(tp[0]), cv(tp[1]), cv(tp[2])]);
                self.push_fan(poly);
                return;
            }
            t1.clear();
            t1.extend_from_slice(&[
                CV { p: tp[0], uv: WHITE_UV, c: [0.0; 4] },
                CV { p: tp[1], uv: WHITE_UV, c: [0.0; 4] },
                CV { p: tp[2], uv: WHITE_UV, c: [0.0; 4] },
            ]);
            if lo.is_finite() {
                clip_half(t1, t2, |v| sp.lin_t(v.p) - lo);
            } else {
                std::mem::swap(t1, t2);
            }
            if hi.is_finite() {
                clip_half(t2, t1, |v| hi - sp.lin_t(v.p));
            } else {
                std::mem::swap(t1, t2);
            }
            if t1.len() < 3 {
                continue;
            }
            poly.clear();
            poly.extend(t1.iter().map(|v| cv(v.p)));
            self.push_fan(poly);
        }
    }

    fn subdiv_triangle(&mut self, tp: [Pos2; 3], lmax: f32, sp: &SPaint, depth: u32) {
        let l = [tp[0].distance(tp[1]), tp[1].distance(tp[2]), tp[2].distance(tp[0])];
        let (k, lm) = l.iter().enumerate().fold((0, 0.0f32), |acc, (i, &v)| if v > acc.1 { (i, v) } else { acc });
        if lm <= lmax || depth >= 12 {
            let b = self.mesh.vertices.len() as u32;
            for p in tp {
                self.mesh.vertices.push(Vertex { pos: p, uv: WHITE_UV, color: sp.at(p) });
            }
            self.mesh.indices.extend_from_slice(&[b, b + 1, b + 2]);
            return;
        }
        let (a, b, c) = (tp[k], tp[(k + 1) % 3], tp[(k + 2) % 3]);
        let mid = a + (b - a) * 0.5;
        self.subdiv_triangle([a, mid, c], lmax, sp, depth + 1);
        self.subdiv_triangle([mid, b, c], lmax, sp, depth + 1);
    }

    /// One annulus band between user radii ra < rb; `fade_in`/`fade_out` make the inner/outer edge transparent.
    fn ring_band(&mut self, cx: f32, cy: f32, ra: f32, rb: f32, n: usize, sp: &SPaint, fade_in: bool, fade_out: bool) {
        if rb - ra <= 1e-6 {
            return;
        }
        let m = self.m;
        let b = self.mesh.vertices.len() as u32;
        for i in 0..n {
            let a = TAU * i as f32 / n as f32;
            let (c, s) = (a.cos(), a.sin());
            let pa = mat_apply(&m, cx + ra * c, cy + ra * s);
            let pb = mat_apply(&m, cx + rb * c, cy + rb * s);
            let ca = if fade_in { Color32::TRANSPARENT } else { sp.at(pa) };
            let cb = if fade_out { Color32::TRANSPARENT } else { sp.at(pb) };
            self.mesh.vertices.push(Vertex { pos: pa, uv: WHITE_UV, color: ca });
            self.mesh.vertices.push(Vertex { pos: pb, uv: WHITE_UV, color: cb });
        }
        let nn = n as u32;
        for i in 0..nn {
            let j = (i + 1) % nn;
            let (ia, ib, ja, jb) = (b + 2 * i, b + 2 * i + 1, b + 2 * j, b + 2 * j + 1);
            if ra <= 0.0 {
                self.mesh.indices.extend_from_slice(&[ia, ib, jb]);
            } else {
                self.mesh.indices.extend_from_slice(&[ia, ib, jb, ia, jb, ja]);
            }
        }
    }

    /// fillRect with a radial gradient: concentric rings at the stops, clipped to the rect in user space (no feather).
    fn radial_rect(&mut self, x: f32, y: f32, w: f32, h: f32, gx: f32, gy: f32, g0: f32, g1: f32, stops: &[(f32, Rgba)]) {
        if stops.is_empty() || (g1 - g0).abs() <= 1e-9 {
            return;
        }
        let (alpha, blend) = (self.alpha, self.blend);
        let col = |r: f32| {
            let a = to_c32(eval_stops(stops, (r - g0) / (g1 - g0)), alpha, blend).to_array();
            [a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32]
        };
        let rect = Rect::from_min_max(pos2(x, y), pos2(x + w, y + h));
        let far = [rect.min, rect.max, pos2(rect.min.x, rect.max.y), pos2(rect.max.x, rect.min.y)]
            .iter()
            .map(|p| (p.x - gx).hypot(p.y - gy))
            .fold(0.0f32, f32::max);
        let (glo, ghi) = (g0.min(g1), g0.max(g1));
        let mut radii: Vec<f32> = Vec::with_capacity(stops.len() + 3);
        radii.push(0.0);
        for (o, _) in stops {
            radii.push((g0 + o * (g1 - g0)).max(0.0));
        }
        radii.push(glo.max(0.0));
        radii.push(ghi.max(0.0));
        let n = self.arc_segments(ghi.max(1.0), TAU).max(32);
        let big = far / (std::f32::consts::PI / n as f32).cos() + 1.0;
        radii.push(big.max(ghi + 1.0));
        radii.sort_by(f32::total_cmp);
        radii.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        // Skip rings fully outside the rect.
        let near = {
            let px = gx.clamp(rect.min.x, rect.max.x);
            let py = gy.clamp(rect.min.y, rect.max.y);
            (px - gx).hypot(py - gy)
        };
        let m = self.m;
        let start = self.prim_begin(TextureId::default());
        let (mut poly, mut tmp) = (std::mem::take(&mut self.sc_cv), std::mem::take(&mut self.sc_cv2));
        let cs: Vec<(f32, f32)> = (0..=n).map(|i| {
            let a = TAU * i as f32 / n as f32;
            (a.cos(), a.sin())
        }).collect();
        for k in 0..radii.len() - 1 {
            let (ra, rb) = (radii[k], radii[k + 1]);
            if rb < near || ra > far {
                continue;
            }
            // colours at the band edges (inside the band the colour is linear in the radius)
            let (ca, cb) = (col(ra + 1e-4 * (rb - ra)), col(rb - 1e-4 * (rb - ra)));
            if ca == [0.0; 4] && cb == [0.0; 4] {
                continue;
            }
            for i in 0..n {
                let (c0, s0) = cs[i];
                let (c1, s1) = cs[i + 1];
                poly.clear();
                let p = |r: f32, c: f32, s: f32| pos2(gx + r * c, gy + r * s);
                if ra <= 0.0 {
                    poly.push(CV { p: pos2(gx, gy), uv: WHITE_UV, c: ca });
                } else {
                    poly.push(CV { p: p(ra, c0, s0), uv: WHITE_UV, c: ca });
                }
                poly.push(CV { p: p(rb, c0, s0), uv: WHITE_UV, c: cb });
                poly.push(CV { p: p(rb, c1, s1), uv: WHITE_UV, c: cb });
                if ra > 0.0 {
                    poly.push(CV { p: p(ra, c1, s1), uv: WHITE_UV, c: ca });
                }
                let mut bb = Rect::NOTHING;
                for v in poly.iter() {
                    bb.extend_with(v.p);
                }
                if !bb.intersects(rect) {
                    continue;
                }
                if !(rect.contains(bb.min) && rect.contains(bb.max)) {
                    clip_to_rect(&mut poly, &mut tmp, rect);
                }
                for v in poly.iter_mut() {
                    v.p = mat_apply(&m, v.p.x, v.p.y);
                }
                self.push_fan(&poly);
            }
        }
        self.sc_cv = poly;
        self.sc_cv2 = tmp;
        self.prim_end(start);
    }

    /// Stroke one polyline (screen space) of width `w` with round joins and caps and a 1-pixel feather.
    /// `cap0` / `cap1`: round cap at the first / last point of an open polyline (else butt).
    fn stroke_poly(&mut self, pts: &[Pos2], closed: bool, w: f32, sp: &SPaint, cap0: bool, cap1: bool) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let f = self.feather;
        // Thin lines: keep a 1-pixel wide feathered line and fade it, like egui.
        let (hi, ho, fade) = if w < f { (0.0, f, w / f) } else { (w / 2.0 - f / 2.0, w / 2.0 + f / 2.0, 1.0) };
        let colour = |p: Pos2| {
            let c = sp.at(p);
            if fade < 1.0 { c.gamma_multiply(fade) } else { c }
        };
        let start = self.prim_begin(TextureId::default());
        let dir = |i: usize| -> Vec2 { (pts[(i + 1) % n] - pts[i]).normalized() };
        let left = |d: Vec2| vec2(-d.y, d.x);
        // stations: 4 vertices each (Lo, Li, Ri, Ro)
        let b0 = self.mesh.vertices.len() as u32;
        let push_station = |mesh: &mut Mesh, lo: Pos2, li: Pos2, ri: Pos2, ro: Pos2, c: Color32| {
            mesh.vertices.push(Vertex { pos: lo, uv: WHITE_UV, color: Color32::TRANSPARENT });
            mesh.vertices.push(Vertex { pos: li, uv: WHITE_UV, color: c });
            mesh.vertices.push(Vertex { pos: ri, uv: WHITE_UV, color: c });
            mesh.vertices.push(Vertex { pos: ro, uv: WHITE_UV, color: Color32::TRANSPARENT });
        };
        let tol = self.tol;
        let arc_steps = |angle: f32| -> usize {
            if ho <= tol {
                return 1;
            }
            let step = 2.0 * (1.0 - tol / ho).clamp(-1.0, 1.0).acos();
            ((angle.abs() / step.max(0.05)).ceil() as usize).clamp(1, 64)
        };
        let first_vertex = if closed { 0 } else { 1 };
        let last_vertex = if closed { n } else { n - 1 };
        if !closed {
            let p = pts[0];
            let nl = left(dir(0));
            push_station(&mut self.mesh, p + nl * ho, p + nl * hi, p - nl * hi, p - nl * ho, colour(p));
        }
        for v in first_vertex..last_vertex {
            let p = pts[v];
            let d0 = dir((v + n - 1) % n);
            let d1 = dir(v % n);
            let (n0, n1) = (left(d0), left(d1));
            let cr = cross(d0, d1);
            let dt = d0.dot(d1);
            let theta = cr.atan2(dt);
            let c = colour(p);
            if theta.abs() < 1e-3 {
                push_station(&mut self.mesh, p + n0 * ho, p + n0 * hi, p - n0 * hi, p - n0 * ho, c);
                continue;
            }
            // inner side: mitre point (capped); outer side: round join
            let msum = n0 + n1;
            let (mdir, k) = if msum.length() < 1e-3 {
                (Vec2::ZERO, 0.0)
            } else {
                let md = msum.normalized();
                (md, (1.0 / md.dot(n0).max(0.25)).min(4.0))
            };
            let steps = arc_steps(theta);
            for sidx in 0..=steps {
                let a = theta * sidx as f32 / steps as f32;
                let (sa, ca) = a.sin_cos();
                let nl = vec2(n0.x * ca - n0.y * sa, n0.x * sa + n0.y * ca);
                if cr > 0.0 {
                    // turning towards the left normal: left side is inner
                    push_station(&mut self.mesh, p + mdir * ho * k, p + mdir * hi * k, p - nl * hi, p - nl * ho, c);
                } else {
                    push_station(&mut self.mesh, p + nl * ho, p + nl * hi, p - mdir * hi * k, p - mdir * ho * k, c);
                }
            }
        }
        if !closed {
            let p = pts[n - 1];
            let nl = left(dir(n - 2));
            push_station(&mut self.mesh, p + nl * ho, p + nl * hi, p - nl * hi, p - nl * ho, colour(p));
        }
        let b1 = self.mesh.vertices.len() as u32;
        let count = (b1 - b0) / 4;
        let link = |mesh: &mut Mesh, a: u32, b: u32| {
            let (a, b) = (b0 + 4 * a, b0 + 4 * b);
            for q in 0..3 {
                mesh.indices.extend_from_slice(&[a + q, a + q + 1, b + q + 1, a + q, b + q + 1, b + q]);
            }
        };
        for s in 0..count.saturating_sub(1) {
            link(&mut self.mesh, s, s + 1);
        }
        if closed && count > 1 {
            link(&mut self.mesh, count - 1, 0);
        }
        if !closed {
            // round caps: half discs behind the first and after the last point
            let d_start = dir(0);
            let d_end = dir(n - 2);
            if cap0 { self.cap(pts[0], -d_start, hi, ho, colour(pts[0]), arc_steps(std::f32::consts::PI)); }
            if cap1 { self.cap(pts[n - 1], d_end, hi, ho, colour(pts[n - 1]), arc_steps(std::f32::consts::PI)); }
        }
        self.prim_end(start);
    }

    /// Feathered half disc at `p` bulging towards `d` (unit).
    fn cap(&mut self, p: Pos2, d: Vec2, hi: f32, ho: f32, c: Color32, steps: usize) {
        let nl = vec2(-d.y, d.x);
        let b = self.mesh.vertices.len() as u32;
        self.mesh.vertices.push(Vertex { pos: p, uv: WHITE_UV, color: c });
        let steps = steps.max(2) as u32;
        for i in 0..=steps {
            // from +nl through d to -nl
            let a = std::f32::consts::PI * i as f32 / steps as f32;
            let (s, co) = a.sin_cos();
            let r = nl * co + d * s;
            self.mesh.vertices.push(Vertex { pos: p + r * hi, uv: WHITE_UV, color: c });
            self.mesh.vertices.push(Vertex { pos: p + r * ho, uv: WHITE_UV, color: Color32::TRANSPARENT });
        }
        for i in 0..steps {
            let (ii, io, ji, jo) = (b + 1 + 2 * i, b + 2 + 2 * i, b + 3 + 2 * i, b + 4 + 2 * i);
            self.mesh.indices.extend_from_slice(&[b, ii, ji, ii, io, jo, ii, jo, ji]);
        }
    }
}

/// Maps screen positions back to texture coordinates of a sprite drawn on (dx, dy, dw, dh).
struct UvMap { inv: Mat, dx: f32, dy: f32, sx: f32, sy: f32, u0: f32, v0: f32 }
impl UvMap {
    #[inline]
    fn at(&self, p: Pos2) -> Pos2 {
        let u = mat_apply(&self.inv, p.x, p.y);
        pos2(self.u0 + (u.x - self.dx) * self.sx, self.v0 + (u.y - self.dy) * self.sy)
    }
}

/// Font sizes are quantised to half points so the glyph atlas does not fill up with near-identical sizes.
fn quant_size(px: f32) -> f32 { (px * 2.0).round() / 2.0 }

/// Chain open polylines (screen space) that meet end to end at a point shared by exactly two of them. Returns
/// (points, closed, cap at start, cap at end); an end gets a cap only when no other polyline ends there.
fn chain_open(subs: Vec<Vec<Pos2>>) -> Vec<(Vec<Pos2>, bool, bool, bool)> {
    use std::collections::HashMap;
    // Same JS coordinates give bit-identical screen points (same matrix), so exact keys are enough.
    let key = |p: Pos2| (p.x.to_bits(), p.y.to_bits());
    let mut ends: HashMap<(u32, u32), Vec<usize>> = HashMap::new(); // value: sub * 2 + (0 = first, 1 = last point)
    for (i, s) in subs.iter().enumerate() {
        ends.entry(key(s[0])).or_default().push(i * 2);
        ends.entry(key(s[s.len() - 1])).or_default().push(i * 2 + 1);
    }
    let degree = |p: Pos2| ends.get(&key(p)).map_or(0, Vec::len);
    // The other polyline end at the point of end `slot`, when exactly two ends meet there.
    let partner = |slot: usize, p: Pos2| -> Option<usize> {
        let list = ends.get(&key(p))?;
        if list.len() != 2 { return None; }
        list.iter().copied().find(|&o| o != slot)
    };
    let mut used = vec![false; subs.len()];
    let mut out = Vec::new();
    for i in 0..subs.len() {
        if used[i] { continue; }
        used[i] = true;
        let mut chain: std::collections::VecDeque<Pos2> = subs[i].iter().copied().collect();
        // forward from the last point, then backward from the first
        for forward in [true, false] {
            let mut slot = i * 2 + forward as usize;
            loop {
                let p = if forward { chain[chain.len() - 1] } else { chain[0] };
                let Some(o) = partner(slot, p) else { break };
                let j = o / 2;
                if used[j] { break; }
                used[j] = true;
                let pts = &subs[j];
                // enter j at end o, leave by its other end
                let it: Vec<Pos2> = if o % 2 == 0 { pts[1..].to_vec() } else { pts[..pts.len() - 1].iter().rev().copied().collect() };
                if forward { chain.extend(it); } else { for q in it { chain.push_front(q); } }
                slot = j * 2 + (1 - o % 2);
            }
        }
        let mut pts: Vec<Pos2> = chain.into_iter().collect();
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        if pts.len() > 3 && key(first) == key(last) && degree(first) == 2 {
            pts.pop();
            out.push((pts, true, false, false));
        } else if key(first) == key(last) {
            // a polyline that comes back to its own start without closing: both ends are capped, like Canvas2D
            out.push((pts, false, true, true));
        } else {
            out.push((pts, false, degree(first) == 1, degree(last) == 1));
        }
    }
    out
}

fn dedup(p: &mut Vec<Pos2>) { p.dedup_by(|a, b| a.distance(*b) < 1e-4); }

/// Remove duplicate consecutive points and the closing duplicate.
/// Proper crossing point of segments ab and cd (shared endpoints and touching do not count).
fn seg_cross(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> Option<Pos2> {
    let r = b - a;
    let q = d - c;
    let den = cross(r, q);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = cross(c - a, q) / den;
    let u = cross(c - a, r) / den;
    let eps = 1e-5;
    (t > eps && t < 1.0 - eps && u > eps && u < 1.0 - eps).then(|| a + r * t)
}

/// Cut a closed ring into simple loops at its self-crossings (a ring without crossings is returned as is).
fn split_simple(ring: &[Pos2]) -> Vec<Vec<Pos2>> {
    let mut out = Vec::new();
    let mut work = vec![ring.to_vec()];
    // Bounded: each split removes one crossing; pathological input falls back to plain ear clipping.
    let mut budget = 64;
    while let Some(r) = work.pop() {
        let n = r.len();
        let mut found = None;
        if n >= 4 && budget > 0 {
            'outer: for i in 0..n {
                for j in i + 2..n {
                    if i == 0 && j == n - 1 {
                        continue;
                    }
                    if let Some(x) = seg_cross(r[i], r[(i + 1) % n], r[j], r[(j + 1) % n]) {
                        found = Some((i, j, x));
                        break 'outer;
                    }
                }
            }
        }
        match found {
            Some((i, j, x)) => {
                budget -= 1;
                // loop A: 0..=i, x, j+1..n ; loop B: x, i+1..=j
                let mut a: Vec<Pos2> = r[..=i].to_vec();
                a.push(x);
                a.extend_from_slice(&r[j + 1..]);
                let mut b = vec![x];
                b.extend_from_slice(&r[i + 1..=j]);
                work.push(a);
                work.push(b);
            }
            None => out.push(r),
        }
    }
    out
}

fn clean_ring(p: &mut Vec<Pos2>) {
    dedup(p);
    while p.len() > 1 && p[0].distance(p[p.len() - 1]) < 1e-4 {
        p.pop();
    }
}

/// Offset a positive-oriented ring by `d` along its outward vertex normals (mitre, capped): `inner` = -d, `outer` = +d.
fn offset_ring(p: &[Pos2], d: f32, inner: &mut Vec<Pos2>, outer: &mut Vec<Pos2>) {
    inner.clear();
    outer.clear();
    let n = p.len();
    for i in 0..n {
        let a = p[(i + n - 1) % n];
        let b = p[i];
        let c = p[(i + 1) % n];
        let e0 = (b - a).normalized();
        let e1 = (c - b).normalized();
        let n0 = vec2(e0.y, -e0.x);
        let n1 = vec2(e1.y, -e1.x);
        let s = n0 + n1;
        let nv = if s.length() < 1e-4 {
            n0
        } else {
            let m = s.normalized();
            m * (1.0 / m.dot(n0).max(0.3)).min(3.0)
        };
        inner.push(b - nv * d);
        outer.push(b + nv * d);
    }
}

/// Exit point of the ray `c + t * d` from a positive-oriented convex polygon, with the index of the edge it crosses.
fn ray_exit(c: Pos2, d: Vec2, q: &[Pos2]) -> Option<(Pos2, usize)> {
    if d.length_sq() < 1e-12 {
        return None;
    }
    let mut best: Option<(f32, usize)> = None;
    let n = q.len();
    for k in 0..n {
        let a = q[k];
        let e = q[(k + 1) % n] - a;
        let den = cross(d, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let ac = a - c;
        let t = cross(ac, e) / den;
        let s = cross(ac, d) / den;
        if t > 0.0 && (-1e-4..=1.0 + 1e-4).contains(&s) && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, k));
        }
    }
    best.map(|(t, k)| (c + d * t, k))
}

/// Ear clipping of the positive-oriented polygon `ring` (indices into `v`); appends triangles to `out`.
fn earclip(v: &[Pos2], ring: &[u32], out: &mut Vec<u32>) {
    let n = ring.len();
    if n < 3 {
        return;
    }
    if n == 3 {
        out.extend_from_slice(ring);
        return;
    }
    let p = |i: usize| v[ring[i] as usize];
    // Fast path: convex polygon -> fan.
    let convex = (0..n).all(|i| cross(p(i) - p((i + n - 1) % n), p((i + 1) % n) - p(i)) >= -1e-6);
    if convex {
        for i in 1..n - 1 {
            out.extend_from_slice(&[ring[0], ring[i], ring[i + 1]]);
        }
        return;
    }
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut alive = n;
    let mut i = 0usize;
    let mut stall = 0usize;
    while alive > 3 {
        let (a, b, c) = (prev[i], i, next[i]);
        let (pa, pb, pc) = (p(a), p(b), p(c));
        let cr = cross(pb - pa, pc - pb);
        let area_eps = 1e-7 * (1.0 + (pc - pa).length_sq());
        let remove = if cr.abs() <= area_eps {
            // collinear or a zero-width spike: drop the vertex without a triangle
            Some(false)
        } else if cr > 0.0 && is_ear(&p, &next, a, b, c) {
            Some(true)
        } else if stall >= alive {
            // no ear found in a full turn (self-intersection or numeric trouble): force progress
            Some(cr > 0.0)
        } else {
            None
        };
        match remove {
            Some(emit) => {
                if emit {
                    out.extend_from_slice(&[ring[a], ring[b], ring[c]]);
                }
                next[a] = c;
                prev[c] = a;
                alive -= 1;
                i = a;
                stall = 0;
            }
            None => {
                i = c;
                stall += 1;
            }
        }
    }
    let (a, b, c) = (prev[i], i, next[i]);
    if cross(p(b) - p(a), p(c) - p(b)) > 0.0 {
        out.extend_from_slice(&[ring[a], ring[b], ring[c]]);
    }
}

fn is_ear(p: &impl Fn(usize) -> Pos2, next: &[usize], a: usize, b: usize, c: usize) -> bool {
    let (pa, pb, pc) = (p(a), p(b), p(c));
    let mut k = next[c];
    while k != a {
        let q = p(k);
        let same = |r: Pos2| (r.x - q.x).abs() < 1e-6 && (r.y - q.y).abs() < 1e-6;
        if !(same(pa) || same(pb) || same(pc))
            && cross(pb - pa, q - pa) >= 0.0
            && cross(pc - pb, q - pb) >= 0.0
            && cross(pa - pc, q - pc) >= 0.0
        {
            return false;
        }
        k = next[k];
    }
    true
}

/// Triangulate ring 0 of `v` with the other rings as holes (bridged into the outer ring, earcut style).
/// Ring 0 must be positive-oriented and holes negative. Bridge vertices are appended to `v`.
fn triangulate_with_holes(v: &mut Vec<Pos2>, rings: &[(usize, usize)], out: &mut Vec<u32>) {
    let Some(&(s0, e0)) = rings.first() else { return };
    let mut outer: Vec<u32> = (s0 as u32..e0 as u32).collect();
    // Holes by decreasing rightmost x; each is joined to the outer ring with a ray towards +x.
    let mut holes: Vec<(usize, usize, usize)> = rings[1..]
        .iter()
        .filter(|(s, e)| e - s >= 3)
        .map(|&(s, e)| {
            let r = (s..e).max_by(|&a, &b| v[a].x.total_cmp(&v[b].x)).unwrap_or(s);
            (s, e, r)
        })
        .collect();
    holes.sort_by(|a, b| v[b.2].x.total_cmp(&v[a.2].x));
    for (s, e, hr) in holes {
        let h = v[hr];
        // nearest outer edge crossed by the ray from h towards +x
        let mut best: Option<(f32, usize)> = None;
        let n = outer.len();
        for k in 0..n {
            let a = v[outer[k] as usize];
            let b = v[outer[(k + 1) % n] as usize];
            if h.y < a.y.min(b.y) || h.y > a.y.max(b.y) || (a.y - b.y).abs() < 1e-9 {
                continue;
            }
            let x = a.x + (h.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if x >= h.x && best.is_none_or(|(bx, _)| x < bx) {
                best = Some((x, k));
            }
        }
        let Some((ix, k)) = best else { continue };
        let ka = k;
        let kb = (k + 1) % n;
        let mut m = if v[outer[ka] as usize].x > v[outer[kb] as usize].x { ka } else { kb };
        // A vertex inside the triangle (h, i, m) would block the bridge: take the one closest in angle to the ray.
        let ipt = pos2(ix, h.y);
        let pm = v[outer[m] as usize];
        let mut best_tan = f32::INFINITY;
        for (kk, &oi) in outer.iter().enumerate() {
            let q = v[oi as usize];
            if kk == m || q.x < h.x {
                continue;
            }
            let (c1, c2, c3) = (cross(ipt - h, q - h), cross(pm - ipt, q - ipt), cross(h - pm, q - pm));
            let inside = (c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0) || (c1 <= 0.0 && c2 <= 0.0 && c3 <= 0.0);
            if inside && q != pm {
                let tan = (q.y - h.y).abs() / (q.x - h.x).max(1e-9);
                if tan < best_tan || (tan == best_tan && q.x < v[outer[m] as usize].x) {
                    best_tan = tan;
                    m = kk;
                }
            }
        }
        // splice: ..., M, H, hole..., H', M', ...
        let len = (e - s) as u32;
        let mut ins: Vec<u32> = Vec::with_capacity(len as usize + 2);
        for t in 0..len {
            ins.push(s as u32 + (hr as u32 - s as u32 + t) % len);
        }
        let hdup = v.len() as u32;
        v.push(h);
        let mdup = v.len() as u32;
        v.push(v[outer[m] as usize]);
        ins.push(hdup);
        ins.push(mdup);
        outer.splice(m + 1..m + 1, ins);
    }
    earclip(v, &outer, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri_area(v: &[Pos2], t: &[u32]) -> f32 {
        t.chunks_exact(3)
            .map(|c| {
                let (a, b, d) = (v[c[0] as usize], v[c[1] as usize], v[c[2] as usize]);
                cross(b - a, d - a).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn concave_polygon_triangulation_covers_its_area() {
        // An "L"/arrow-like concave polygon, positive orientation.
        let mut v = vec![pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(5.0, 4.0), pos2(0.0, 10.0)];
        if signed_area2(&v) < 0.0 {
            v.reverse();
        }
        let ring: Vec<u32> = (0..v.len() as u32).collect();
        let mut out = Vec::new();
        earclip(&v, &ring, &mut out);
        assert_eq!(out.len(), 9);
        let expected = signed_area2(&v).abs() / 2.0;
        assert!((tri_area(&v, &out) - expected).abs() < 1e-3, "{} vs {expected}", tri_area(&v, &out));
        // every triangle is positively oriented (no flipped triangles outside the polygon)
        for c in out.chunks_exact(3) {
            let (a, b, d) = (v[c[0] as usize], v[c[1] as usize], v[c[2] as usize]);
            assert!(cross(b - a, d - a) > 0.0);
        }
    }

    #[test]
    fn stroke_chains_shared_endpoints() {
        let (a, b, c, d, e) = (pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(20.0, 0.0), pos2(10.0, -10.0));
        // a-b and c-b (reversed) chain through b; b is then shared by 3 ends once b-d is added
        let two = chain_open(vec![vec![a, b], vec![c, b]]);
        assert_eq!(two.len(), 1);
        assert_eq!(two[0].0, vec![a, b, c]);
        assert!(!two[0].1 && two[0].2 && two[0].3);
        let star = chain_open(vec![vec![a, b], vec![b, c], vec![b, d], vec![e, b]]);
        assert_eq!(star.len(), 4);
        // the junction end is butt, the free end capped
        assert!(star.iter().all(|(p, closed, c0, c1)| !closed && *c0 == (p[0] != b) && *c1 == (p[p.len() - 1] != b)));
        // a square made of 4 separate segments becomes one closed polyline
        let sq = chain_open(vec![vec![a, b], vec![b, c], vec![c, pos2(0.0, 10.0)], vec![pos2(0.0, 10.0), a]]);
        assert_eq!(sq.len(), 1);
        assert!(sq[0].1 && sq[0].0.len() == 4);
    }

    #[test]
    fn star_triangulation_area() {
        let mut v = Vec::new();
        for i in 0..10 {
            let a = TAU * i as f32 / 10.0;
            let r = if i % 2 == 0 { 50.0 } else { 20.0 };
            v.push(pos2(100.0 + r * a.cos(), 80.0 + r * a.sin()));
        }
        if signed_area2(&v) < 0.0 {
            v.reverse();
        }
        let ring: Vec<u32> = (0..10).collect();
        let mut out = Vec::new();
        earclip(&v, &ring, &mut out);
        assert!((tri_area(&v, &out) - signed_area2(&v) / 2.0).abs() < 1e-2);
    }

    #[test]
    fn evenodd_hole_is_left_out() {
        // 100x100 square with a 20x20 square hole (and a triangle hole, like the logo "A").
        let mut v = vec![pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0), pos2(0.0, 100.0)];
        if signed_area2(&v) < 0.0 {
            v.reverse();
        }
        let mut hole = vec![pos2(40.0, 40.0), pos2(60.0, 40.0), pos2(60.0, 60.0), pos2(40.0, 60.0)];
        if signed_area2(&hole) > 0.0 {
            hole.reverse();
        }
        let mut tri_hole = vec![pos2(20.0, 10.0), pos2(30.0, 30.0), pos2(10.0, 30.0)];
        if signed_area2(&tri_hole) > 0.0 {
            tri_hole.reverse();
        }
        let rings = vec![(0, 4), (4, 8), (8, 11)];
        v.extend_from_slice(&hole);
        v.extend_from_slice(&tri_hole);
        let mut out = Vec::new();
        triangulate_with_holes(&mut v, &rings, &mut out);
        let expected = 100.0 * 100.0 - 20.0 * 20.0 - 0.5 * 20.0 * 20.0;
        let got = tri_area(&v, &out);
        assert!((got - expected).abs() < 1e-2, "{got} vs {expected}");
        // no triangle centroid falls inside a hole
        for c in out.chunks_exact(3) {
            let g = (v[c[0] as usize].to_vec2() + v[c[1] as usize].to_vec2() + v[c[2] as usize].to_vec2()) / 3.0;
            assert!(!(g.x > 40.0 && g.x < 60.0 && g.y > 40.0 && g.y < 60.0), "centroid {g:?} in hole");
        }
    }

    #[test]
    fn transform_matches_js_t() {
        let ctx = egui::Context::default();
        // 2000 x 1240 -> S = 2, no offset.
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 1240.0)));
        assert!((cv.scale() - 2.0).abs() < 1e-6);
        cv.set_zoom(0.9);
        cv.set_shake(3.0, -2.0);
        let (a, b, c, d, e, f) = (0.8, 0.1, -0.2, 1.1, 40.0, -15.0);
        cv.t(a, b, c, d, e, f);
        // JS: setTransform(S*z*a,S*z*b,S*z*c,S*z*d,S*(CX+z*(e-CX)+SHX),S*(CY+z*(f-CY)+SHY))
        let (s, z) = (2.0f32, 0.9f32);
        let js = [s * z * a, s * z * b, s * z * c, s * z * d, s * (CX + z * (e - CX) + 3.0), s * (CY + z * (f - CY) - 2.0)];
        let (x, y) = (123.0f32, 45.0f32);
        let want = pos2(js[0] * x + js[2] * y + js[4], js[1] * x + js[3] * y + js[5]);
        let got = mat_apply(&cv.m, x, y);
        assert!((got - want).length() < 1e-3, "{got:?} vs {want:?}");
        // ctx.transform post-multiplies
        cv.transform(1.0, 0.0, 0.0, 1.0, 10.0, 0.0);
        let got2 = mat_apply(&cv.m, x, y);
        let want2 = pos2(js[0] * (x + 10.0) + js[2] * y + js[4], js[1] * (x + 10.0) + js[3] * y + js[5]);
        assert!((got2 - want2).length() < 1e-3);
        // cover fit, centred: a wide window crops top and bottom
        let cv2 = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 1000.0)));
        assert!((cv2.scale() - 2.0).abs() < 1e-6);
        let p = cv2.to_screen(CX, CY);
        assert!((p - pos2(1000.0, 500.0)).length() < 1e-3);
        let (sx, sy) = cv2.to_stage(pos2(0.0, 0.0));
        assert!(sx.abs() < 1e-3 && (sy - 60.0).abs() < 1e-3);
    }

    #[test]
    fn linear_gradient_bands_split_at_stops() {
        let ctx = egui::Context::default();
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        let red = Rgba(1.0, 0.0, 0.0, 1.0);
        let green = Rgba(0.0, 1.0, 0.0, 1.0);
        let blue = Rgba(0.0, 0.0, 1.0, 1.0);
        let paint = Paint::Linear { x0: 0.0, y0: 0.0, x1: 0.0, y1: 100.0, stops: vec![(0.0, red), (0.5, green), (1.0, blue)] };
        cv.fill_rect(0.0, 0.0, 200.0, 100.0, &paint);
        let shapes = cv.finish();
        let Some(Shape::Mesh(mesh)) = shapes.first() else { panic!("no mesh") };
        // vertices on the middle stop line exist and are pure green
        let mid: Vec<&Vertex> = mesh.vertices.iter().filter(|v| (v.pos.y - 50.0).abs() < 1e-3).collect();
        assert!(mid.len() >= 2, "no vertex on the stop line");
        for v in mid {
            assert_eq!(v.color, Color32::from_rgba_premultiplied(0, 255, 0, 255));
        }
        // no interior triangle spans across a stop line
        for t in mesh.indices.chunks_exact(3) {
            let ys: Vec<f32> = t.iter().map(|&i| mesh.vertices[i as usize].pos.y).collect();
            let opaque = t.iter().all(|&i| mesh.vertices[i as usize].color.a() == 255);
            if opaque {
                let (lo, hi) = (ys.iter().cloned().fold(f32::MAX, f32::min), ys.iter().cloned().fold(f32::MIN, f32::max));
                assert!(!(lo < 49.9 && hi > 50.1), "triangle spans the stop: {ys:?}");
            }
        }
    }

    #[test]
    fn colours_and_blend() {
        let c = Rgba(1.0, 0.5, 0.0, 0.5);
        assert_eq!(to_c32(c, 1.0, Blend::Over), Color32::from_rgba_premultiplied(128, 64, 0, 128));
        assert_eq!(to_c32(c, 1.0, Blend::Lighter), Color32::from_rgba_premultiplied(128, 64, 0, 0));
        let stops = [(0.0, Rgba(0.0, 0.0, 0.0, 1.0)), (1.0, Rgba(1.0, 1.0, 1.0, 1.0))];
        assert_eq!(eval_stops(&stops, -1.0), stops[0].1);
        assert_eq!(eval_stops(&stops, 2.0), stops[1].1);
        assert!((eval_stops(&stops, 0.25).0 - 0.25).abs() < 1e-6);
    }

    #[test]
    fn clip_rect_cuts_images() {
        let ctx = egui::Context::default();
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        let s = Sprite { id: TextureId::User(7), uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), w: 10.0, h: 10.0 };
        cv.set_clip_rect(Some((0.0, 0.0, 50.0, 50.0)));
        cv.draw_image(&s, 25.0, 25.0, 100.0, 100.0);
        cv.set_clip_rect(None);
        cv.draw_image(&s, 0.0, 0.0, 10.0, 10.0);
        let shapes = cv.finish();
        assert_eq!(shapes.len(), 1, "same texture must be batched");
        let Some(Shape::Mesh(mesh)) = shapes.first() else { panic!() };
        for v in &mesh.vertices {
            assert!(v.pos.x <= 50.0 + 1e-3 && v.pos.y <= 50.0 + 1e-3);
            assert!(v.uv.x <= 0.25 + 1e-4 || v.pos.x <= 10.0 + 1e-3);
        }
    }

    #[test]
    fn stroke_and_paths_build() {
        let ctx = egui::Context::default();
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        cv.begin_path();
        cv.move_to(10.0, 10.0);
        cv.line_to(100.0, 10.0);
        cv.line_to(100.0, 100.0);
        cv.quad_to(50.0, 150.0, 10.0, 100.0);
        cv.arc(500.0, 300.0, 50.0, 0.0, TAU, false);
        cv.set_line_width(4.0);
        cv.stroke(&Paint::Solid(Rgba(1.0, 1.0, 1.0, 1.0)));
        cv.begin_path();
        cv.round_rect(10.0, 10.0, 200.0, 50.0, 14.0);
        cv.fill(&Paint::Solid(Rgba(1.0, 1.0, 1.0, 0.5)));
        cv.fill_ring(500.0, 300.0, 50.0, 100.0, &Paint::Radial { cx: 500.0, cy: 300.0, r0: 50.0, r1: 100.0, stops: vec![(0.0, Rgba(1.0, 1.0, 1.0, 0.0)), (1.0, Rgba(1.0, 1.0, 1.0, 1.0))] });
        cv.fill_rect(0.0, 0.0, 1000.0, 620.0, &Paint::Radial { cx: 500.0, cy: 300.0, r0: 0.0, r1: 720.0, stops: vec![(0.0, Rgba(1.0, 1.0, 1.0, 0.8)), (1.0, Rgba(0.0, 0.0, 1.0, 0.2))] });
        let shapes = cv.finish();
        let Some(Shape::Mesh(mesh)) = shapes.first() else { panic!() };
        assert!(mesh.is_valid());
        assert!(mesh.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()));
        // the radial rect is clipped to the stage
        assert!(mesh.vertices.iter().all(|v| v.pos.x > -10.0 && v.pos.x < 1010.0));
    }

    #[test]
    fn outside_polygon_covers_the_rest() {
        let ctx = egui::Context::default();
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        let s = Sprite { id: TextureId::User(1), uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), w: 1000.0, h: 620.0 };
        let poly: Vec<[f32; 2]> = (0..64).map(|i| {
            let a = TAU * i as f32 / 64.0;
            [500.0 + 200.0 * a.cos(), 310.0 + 150.0 * a.sin()]
        }).collect();
        cv.draw_image_outside_polygon(&s, 0.0, 0.0, 1000.0, 620.0, &poly);
        let shapes = cv.finish();
        let Some(Shape::Mesh(mesh)) = shapes.first() else { panic!() };
        // full-colour area ~ enlarged rect minus ellipse
        let area: f32 = mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| mesh.vertices[i as usize].color.a() == 255)).map(|t| {
            let (a, b, c) = (mesh.vertices[t[0] as usize].pos, mesh.vertices[t[1] as usize].pos, mesh.vertices[t[2] as usize].pos);
            cross(b - a, c - a).abs() / 2.0
        }).sum();
        let expected = 1160.0 * 780.0 - std::f32::consts::PI * 200.0 * 150.0;
        assert!((area - expected).abs() / expected < 0.01, "{area} vs {expected}");
    }
}

#[cfg(test)]
mod perf {
    use super::*;

    /// A frame-sized workload: `cargo test --release perf_frame -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn perf_frame() {
        let ctx = egui::Context::default();
        let sprites: Vec<Sprite> = (0..5)
            .map(|i| Sprite { id: TextureId::User(i), uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), w: 48.0, h: 48.0 })
            .collect();
        let t0 = std::time::Instant::now();
        let runs = 50;
        for _ in 0..runs {
            let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 992.0)));
            cv.set_blend(Blend::Lighter);
            for i in 0..5000 {
                let f = i as f32;
                cv.set_alpha(0.3 + (f * 0.37).sin().abs() * 0.7);
                cv.draw_image(&sprites[i % 5], (f * 7.3) % 1000.0, (f * 3.1) % 620.0, 12.0, 12.0);
            }
            cv.set_blend(Blend::Over);
            for k in 0..200 {
                let f = k as f32;
                cv.begin_path();
                cv.move_to(500.0 + f, 300.0);
                cv.line_to(500.0 + f * 2.0, 320.0 + f);
                cv.set_line_width(1.4);
                cv.stroke(&Paint::Solid(Rgba(1.0, 1.0, 1.0, 0.9)));
            }
            cv.begin_path();
            cv.arc(500.0, 310.0, 300.0, 0.0, TAU, false);
            cv.fill(&Paint::Linear { x0: 0.0, y0: 0.0, x1: 0.0, y1: 620.0, stops: vec![(0.0, Rgba(0.0, 0.0, 0.0, 1.0)), (0.6, Rgba(0.1, 0.2, 0.3, 1.0)), (1.0, Rgba(0.2, 0.3, 0.4, 1.0))] });
            cv.fill_rect(0.0, 0.0, 1000.0, 620.0, &Paint::Radial { cx: 500.0, cy: 310.0, r0: 0.0, r1: 720.0, stops: vec![(0.0, Rgba(1.0, 1.0, 1.0, 0.8)), (0.5, Rgba(0.2, 0.5, 0.5, 0.5)), (1.0, Rgba(0.0, 0.0, 1.0, 0.2))] });
            std::hint::black_box(cv.finish());
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        println!("frame build: {ms:.3} ms");
    }

    #[test]
    fn text_layout_does_not_panic() {
        let ctx = egui::Context::default();
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        let w = cv.measure_text("Bienvenue", 20.0, FontWeight::Black);
        assert!(w > 20.0 && w < 400.0, "{w}");
        cv.set_blend(Blend::Lighter);
        cv.fill_text("Bienvenue", 500.0, 300.0, 20.0, FontWeight::Semi, Align::Center, Rgba(1.0, 1.0, 1.0, 1.0));
        let shapes = cv.finish();
        let Some(Shape::Mesh(mesh)) = shapes.last() else { panic!("text should be a mesh") };
        assert_eq!(mesh.texture_id, TextureId::default());
        assert!(!mesh.vertices.is_empty() && mesh.vertices.iter().all(|v| v.color.a() == 0 && v.color.r() > 0));
        // a scaled copy reuses the same glyphs (same UVs), only the positions grow
        let mut cv = Canvas::new(&ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 620.0)));
        cv.fill_text("Bienvenue", 500.0, 300.0, 20.0, FontWeight::Semi, Align::Center, Rgba(1.0, 1.0, 1.0, 1.0));
        cv.transform(1.37, 0.0, 0.0, 1.37, 0.0, 0.0);
        cv.fill_text("Bienvenue", 0.0, 0.0, 20.0, FontWeight::Semi, Align::Center, Rgba(1.0, 1.0, 1.0, 1.0));
        let shapes = cv.finish();
        let Some(Shape::Mesh(mesh)) = shapes.last() else { panic!("text should be a mesh") };
        let half = mesh.vertices.len() / 2;
        assert!((0..half).all(|i| mesh.vertices[i].uv == mesh.vertices[half + i].uv));
    }

    #[test]
    fn bowtie_splits_into_two_loops() {
        let ring = [pos2(0.0, 0.0), pos2(10.0, 10.0), pos2(10.0, 0.0), pos2(0.0, 10.0)];
        let loops = split_simple(&ring);
        assert_eq!(loops.len(), 2);
        let area: f32 = loops.iter().map(|l| signed_area2(l).abs() / 2.0).sum();
        assert!((area - 50.0).abs() < 1e-3, "{area}");
        let square = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        assert_eq!(split_simple(&square).len(), 1);
    }
}
