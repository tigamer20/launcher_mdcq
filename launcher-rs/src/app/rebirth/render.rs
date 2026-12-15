//! JS `render(t)` sections 1-9 + the skip link (anim-source.js ~lines 306-500).
use super::canvas::Canvas;
use super::{Assets, Frame, Hit};

/// Draw one frame; returns clickable regions (stage coords). Calls `bird::draw_bird` and `card::draw_card`.
pub fn render(cv: &mut Canvas, a: &Assets, f: &Frame) -> Vec<Hit> { let _ = (cv, a, f); todo!() }
