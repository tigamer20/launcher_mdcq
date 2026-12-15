//! Native port of the "renaissance" animation (`design/anim-source.js`, the interactive preview's script).
//! Layering: the animation is painted on a foreground layer over the LIVE launcher. Opaque backgrounds are drawn only
//! outside the iris once it opens, so the real Rust launcher (not a screenshot) is revealed.
#![allow(dead_code)]
pub mod canvas;
pub mod common;
pub mod scene;
pub mod tex;
mod bird;
mod card;
mod render;

#[allow(unused_imports)]
pub use render::render;

/// Rasterise the animation's texts at their final sizes (call once the assets are ready, while the screen is static).
pub fn prewarm_text(cv: &canvas::Canvas, _assets: &Assets) {
    card::prewarm(cv);
    cv.prewarm_text(render::SKIP_LABEL, render::SKIP_SIZE, canvas::FontWeight::Semi);
}

pub struct Assets { pub tex: tex::Textures, pub scene: scene::Scene }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitId { Tour, No, Skip }

/// A clickable region in STAGE coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Hit { pub id: HitId, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

/// What the frame needs to know about the live UI and the player.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Timeline time (clamped to `common::T_HOLD` while the card waits; runs from T_OUT to T_END+0.4 on exit).
    pub t: f32,
    /// Live time since the animation started (never clamped): stars, ambient snow, breathing, button glow.
    pub lt: f32,
    /// True while choices are accepted (JS phase === 'anim'): draw the skip link before T_DIM, emit hits.
    pub interactive: bool,
    pub hover: Option<HitId>,
    /// Where the logo lands, in stage coordinates (JS 29,20): the real title-bar mark.
    pub land: [f32; 2],
    /// The real title-bar wordmark rect in stage coordinates (x, y, w, h), for the landing glint (JS TXTGL at 40,6,110,28).
    pub wordmark: [f32; 4],
}
