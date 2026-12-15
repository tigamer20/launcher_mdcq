//! Shared constants, easing and the deterministic RNG of `design/anim-source.js` (lines 1-13).
//! Stage space is 1000 x 620 (the JS `W`, `H`); every function here mirrors its JS namesake.
#![allow(dead_code)]

pub const W: f32 = 1000.0;
pub const H: f32 = 620.0;
pub const CX: f32 = 500.0;
pub const CY: f32 = 310.0;
pub const IPX: f32 = 560.0;
pub const IPY: f32 = 272.0;

pub const T_FROST: f32 = 0.35;
pub const BEATS: [f32; 4] = [0.6, 0.8, 1.15, 1.35];
pub const T_CRACK: f32 = 1.5;
pub const T_SHATTER: f32 = 2.0;
pub const T_BIRD: f32 = 3.35;
pub const T_IGNITE: f32 = 4.26;
pub const T_TRACE: f32 = 4.5;
pub const T_FILL: f32 = 4.66;
pub const T_FLAP: f32 = 4.72;
pub const T_WAVE: f32 = 5.12;
pub const T_IRIS: f32 = 5.18;
pub const T_DISS: f32 = 5.22;
pub const T_DIM: f32 = 5.75;
pub const T_OVER: f32 = 6.35;
pub const T_TITLE: f32 = 6.42;
pub const T_OUT: f32 = 12.4;
pub const T_FLY: f32 = T_OUT + 0.25;
pub const T_LAND: f32 = T_OUT + 0.9;
pub const T_END: f32 = 13.8;
/// The timeline is clamped here while the end card waits for the player's choice.
pub const T_HOLD: f32 = T_OUT - 0.001;

pub const D2R: f32 = std::f32::consts::PI / 180.0;
pub const TAU: f32 = std::f32::consts::TAU;
pub const PI: f32 = std::f32::consts::PI;

/// Linear RGBA colour with straight (non-premultiplied) alpha, components 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self { Rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0) }
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self { Rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a) }
    pub fn lerp(self, o: Rgba, t: f32) -> Rgba { Rgba(lerp(self.0, o.0, t), lerp(self.1, o.1, t), lerp(self.2, o.2, t), lerp(self.3, o.3, t)) }
}

/// The JS `COL` palette.
pub mod col {
    use super::Rgba;
    pub const NIGHT: Rgba = Rgba::rgb(0x05, 0x07, 0x0a);
    pub const GREEN: Rgba = Rgba::rgb(0x3d, 0xdc, 0x84);
    pub const MINT: Rgba = Rgba::rgb(0x7d, 0xff, 0xb2);
    pub const BLUE: Rgba = Rgba::rgb(0x7c, 0xc4, 0xff);
    pub const ICE: Rgba = Rgba::rgb(0xcf, 0xe9, 0xff);
    pub const WHITE: Rgba = Rgba::rgb(0xff, 0xff, 0xff);
    pub const DEEP: Rgba = Rgba::rgb(0x04, 0x15, 0x0c);
    /// `CK` order: white, ice, blue, mint, green (index of SPR / GLO arrays).
    pub const CK: [Rgba; 5] = [WHITE, ICE, BLUE, MINT, GREEN];
}

pub fn clamp(x: f32, a: f32, b: f32) -> f32 { if x < a { a } else if x > b { b } else { x } }
pub fn cl01(x: f32) -> f32 { clamp(x, 0.0, 1.0) }
pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
pub fn sstep(a: f32, b: f32, x: f32) -> f32 { let x = cl01((x - a) / (b - a)); x * x * (3.0 - 2.0 * x) }
pub fn e_out_c(x: f32) -> f32 { 1.0 - (1.0 - x).powi(3) }
pub fn e_in_c(x: f32) -> f32 { x * x * x }
pub fn e_io(x: f32) -> f32 { if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 } }
pub fn e_out_q(x: f32) -> f32 { 1.0 - (1.0 - x).powi(4) }
pub fn e_out_expo(x: f32) -> f32 { if x >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * x) } }
pub fn e_out_quint(x: f32) -> f32 { 1.0 - (1.0 - x).powi(5) }
pub fn e_out_back(x: f32, s: f32) -> f32 { let c3 = s + 1.0; 1.0 + c3 * (x - 1.0).powi(3) + s * (x - 1.0).powi(2) }
/// JS default overshoot of `eOutBack(x)`.
pub const BACK: f32 = 1.70158;

/// mulberry32, bit-exact with the JS `rng(seed)` so layouts match the preview.
pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self { Rng(seed) }
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f32 { self.next_f64() as f32 }
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rng_matches_js_mulberry32() {
        // node -e "...rng(2026)" first three values
        let mut r = Rng::new(2026);
        let v: Vec<f64> = (0..3).map(|_| r.next_f64()).collect();
        let expected = JS_RNG_2026;
        for (a, b) in v.iter().zip(expected) { assert!((a - b).abs() < 1e-12, "{v:?}"); }
    }
    const JS_RNG_2026: [f64; 3] = [0.45540769933722913, 0.30849614599719644, 0.6611574492417276];
}
