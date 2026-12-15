//! CPU-generated textures of `design/anim-source.js` (glowSprite, DARK, featherTex, RAY, curtainTex, makeFrost).
//! `build()` runs on a background thread (pure CPU, returns `ColorImage`s); `upload()` runs on the UI thread.
//! The rasterizer is written by hand (no new crates): radial/linear gradients, polygon fill with coverage AA,
//! round-capped lines, composite ops 'source-over', 'lighter', 'destination-in', 'source-atop', 'screen',
//! 'saturation' as needed by the JS.
#![allow(dead_code)]
use super::canvas::Sprite;
use eframe::egui::{self, ColorImage, TextureHandle};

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
}

/// `old_png`: bytes of `design/old-launcher.png`.
pub fn build(old_png: &[u8]) -> TexImages { let _ = old_png; todo!() }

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
    /// Keeps the GPU textures alive.
    pub handles: Vec<TextureHandle>,
}

/// Upload every image (LINEAR filtering) and wrap them as full-texture sprites (`uv` = 0..1, `w/h` = pixel size).
pub fn upload(ctx: &egui::Context, images: TexImages) -> Textures { let _ = (ctx, images); todo!() }
