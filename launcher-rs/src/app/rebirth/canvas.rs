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
#![allow(dead_code)]
use super::common::Rgba;
use eframe::egui::{self, Rect, Shape, TextureId};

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

pub struct Canvas {
    _private: (),
}

impl Canvas {
    /// `screen`: the egui rect the 1000 x 620 stage is mapped onto ("cover" fit, centred).
    pub fn new(ctx: &egui::Context, screen: Rect) -> Self { let _ = (ctx, screen); todo!() }
    /// Stage -> screen scale factor currently used (JS `S`).
    pub fn scale(&self) -> f32 { todo!() }
    /// Map a stage point (no transform) to screen, and back. Used for hit testing and anchors.
    pub fn to_screen(&self, x: f32, y: f32) -> egui::Pos2 { let _ = (x, y); todo!() }
    pub fn to_stage(&self, p: egui::Pos2) -> (f32, f32) { let _ = p; todo!() }

    /// JS globals SHX/SHY (screen shake, in stage units) and CZ (camera zoom about CX,CY). Applied by `t()`.
    pub fn set_shake(&mut self, x: f32, y: f32) { let _ = (x, y); todo!() }
    pub fn set_zoom(&mut self, z: f32) { let _ = z; todo!() }
    /// JS `T(a,b,c,d,e,f)`: set the user transform (shake + zoom applied on top).
    pub fn t(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) { let _ = (a, b, c, d, e, f); todo!() }
    /// JS `T0()`.
    pub fn t0(&mut self) { self.t(1.0, 0.0, 0.0, 1.0, 0.0, 0.0) }
    /// JS `ctx.transform(a,b,c,d,e,f)`: post-multiply the current transform.
    pub fn transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) { let _ = (a, b, c, d, e, f); todo!() }

    /// JS globalAlpha / globalCompositeOperation / lineWidth. Plain fields semantics: they persist until changed.
    pub fn set_alpha(&mut self, a: f32) { let _ = a; todo!() }
    pub fn set_blend(&mut self, b: Blend) { let _ = b; todo!() }
    pub fn set_line_width(&mut self, w: f32) { let _ = w; todo!() }
    /// Clip subsequent drawing to an axis-aligned stage rect (under the CURRENT transform's translation/scale);
    /// `None` removes it. (JS `save(); rect(); clip(); ... restore()` for rectangles only.)
    pub fn set_clip_rect(&mut self, r: Option<(f32, f32, f32, f32)>) { let _ = r; todo!() }

    // ---- path building (user space; points are transformed when added, like canvas) ----
    pub fn begin_path(&mut self) { todo!() }
    pub fn move_to(&mut self, x: f32, y: f32) { let _ = (x, y); todo!() }
    pub fn line_to(&mut self, x: f32, y: f32) { let _ = (x, y); todo!() }
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) { let _ = (cx, cy, x, y); todo!() }
    pub fn bezier_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) { let _ = (c1x, c1y, c2x, c2y, x, y); todo!() }
    /// JS arc(cx,cy,r,a0,a1, ccw). Starts a line from the current point like canvas does.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, ccw: bool) { let _ = (cx, cy, r, a0, a1, ccw); todo!() }
    /// JS ellipse(cx,cy,rx,ry,0,0,TAU) as its own closed subpath.
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) { let _ = (cx, cy, rx, ry); todo!() }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) { let _ = (x, y, w, h); todo!() }
    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) { let _ = (x, y, w, h, r); todo!() }
    pub fn close_path(&mut self) { todo!() }

    /// Fill the current path, non-zero rule, each subpath may be concave (ear clipping).
    pub fn fill(&mut self, paint: &Paint) { let _ = paint; todo!() }
    /// Fill with the even-odd rule: subpaths after the first are holes (enough for the logo "A" and rings).
    pub fn fill_evenodd(&mut self, paint: &Paint) { let _ = paint; todo!() }
    /// Stroke every subpath of the current path with the current line width (round caps and joins).
    pub fn stroke(&mut self, paint: &Paint) { let _ = paint; todo!() }
    /// JS fillRect (does not touch the current path).
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, paint: &Paint) { let _ = (x, y, w, h, paint); todo!() }
    /// Fill an annulus between r0 < r1 centred at (cx,cy), with a paint (typically Radial). JS `arc(r1); arc(r0, ccw); fill()`.
    pub fn fill_ring(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, paint: &Paint) { let _ = (cx, cy, r0, r1, paint); todo!() }

    /// JS drawImage(img, dx, dy, dw, dh).
    pub fn draw_image(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32) { let _ = (s, dx, dy, dw, dh); todo!() }
    /// JS drawImage(img, sx, sy, sw, sh, dx, dy, dw, dh) (source rect in the sprite's pixel units).
    pub fn draw_image_sub(&mut self, s: &Sprite, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32) { let _ = (s, sx, sy, sw, sh, dx, dy, dw, dh); todo!() }
    /// Draw `s` stretched on (dx,dy,dw,dh) but only where it lies inside `polygon` (user-space points, simple polygon,
    /// may be concave). Replaces JS `clip(path); drawImage(...)`.
    pub fn draw_image_in_polygon(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32, polygon: &[[f32; 2]]) { let _ = (s, dx, dy, dw, dh, polygon); todo!() }
    /// Draw `s` stretched on (dx,dy,dw,dh) only OUTSIDE the closed star-shaped `polygon` (around its centroid) and
    /// inside the stage rect enlarged by 80 px: JS `rect(); polygon; clip('evenodd'); drawImage(...)`.
    pub fn draw_image_outside_polygon(&mut self, s: &Sprite, dx: f32, dy: f32, dw: f32, dh: f32, polygon: &[[f32; 2]]) { let _ = (s, dx, dy, dw, dh, polygon); todo!() }

    /// Draw one line of text with its baseline at the vertical MIDDLE of the glyph box (JS textBaseline='middle').
    /// `x` is the left edge (Align::Left) or the centre. Honors alpha, blend and the transform (scale+translate).
    pub fn fill_text(&mut self, text: &str, x: f32, y: f32, size: f32, weight: FontWeight, align: Align, color: Rgba) { let _ = (text, x, y, size, weight, align, color); todo!() }
    /// Width of `text` in stage units at `size` (JS measureText at the stage scale).
    pub fn measure_text(&self, text: &str, size: f32, weight: FontWeight) -> f32 { let _ = (text, size, weight); todo!() }

    /// All recorded shapes, in order.
    pub fn finish(self) -> Vec<Shape> { todo!() }
}
