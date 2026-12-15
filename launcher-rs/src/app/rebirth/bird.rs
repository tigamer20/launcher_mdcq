//! JS drawBird(t), featherSprite, ribbonPath (anim-source.js ~lines 258-270 and 490-560).
use super::canvas::{Canvas, Sprite};
use super::Assets;

pub fn draw_bird(cv: &mut Canvas, a: &Assets, t: f32) { let _ = (cv, a, t); todo!() }
/// JS featherSprite(img, rx, ry, a, L, w, vis): post-multiplies the transform then draws (caller resets with t0/t()).
pub fn feather_sprite(cv: &mut Canvas, img: &Sprite, rx: f32, ry: f32, an: f32, l: f32, w: f32, vis: f32) { let _ = (cv, img, rx, ry, an, l, w, vis); todo!() }
/// JS featherRay(x, y, an, L, w).
pub fn feather_ray(cv: &mut Canvas, a: &Assets, x: f32, y: f32, an: f32, l: f32, w: f32) { let _ = (cv, a, x, y, an, l, w); todo!() }
/// JS sparkle(x, y, s, a, rot).
pub fn sparkle(cv: &mut Canvas, a: &Assets, x: f32, y: f32, s: f32, al: f32, rot: f32) { let _ = (cv, a, x, y, s, al, rot); todo!() }
