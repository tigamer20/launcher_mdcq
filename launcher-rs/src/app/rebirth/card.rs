//! JS drawLogo, logoXY, drawLine, drawCard (interactive version: 2 buttons, hits) (anim-source.js ~lines 280-300, 560-690).
use super::canvas::Canvas;
use super::{Assets, Frame, Hit};

/// Returns [cx, cy, r] like the JS, but flying to `f.land` instead of (29, 20).
pub fn logo_xy(f: &Frame) -> [f32; 3] { let _ = f; todo!() }
pub fn draw_logo(cv: &mut Canvas, a: &Assets, cx: f32, cy: f32, r: f32, alpha: f32, fill: f32, flash: f32, a_s: f32, rim: f32) { let _ = (cv, a, cx, cy, r, alpha, fill, flash, a_s, rim); todo!() }
/// Draws ignition, welcome card (texts, 2 buttons), logo, landing; pushes Tour/No hits when `f.interactive`.
pub fn draw_card(cv: &mut Canvas, a: &Assets, f: &Frame, hits: &mut Vec<Hit>) { let _ = (cv, a, f, hits); todo!() }
