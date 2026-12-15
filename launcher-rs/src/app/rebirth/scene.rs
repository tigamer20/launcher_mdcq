//! Pure, deterministic data and kinematics of `design/anim-source.js`: makeShards (rng 42), buildParticles (rng 2026),
//! heart/veinFront, bird pose (flapDeg, bodyY, pose, chainAt, ROWS, featherDef, featherPt, toScreen), frostR, logo
//! geometry (HEXPTS, APTS, AHOLE). Random draws MUST happen in exactly the JS order so layouts match the preview.
//! Unlike the JS, shards are NOT pre-rendered images: each keeps its polygon and render.rs textures it from FROST.
#![allow(dead_code)]

#[derive(Clone, Debug, Default)]
pub struct Shard {
    /// Polygon in stage space (3 or 4 points).
    pub poly: Vec<[f32; 2]>,
    /// JS bbox (bx, by, bw, bh) — kept for reference/tests; `ox = bx - cx`, `oy = by - cy`.
    pub bx: f32, pub by: f32, pub bw: f32, pub bh: f32,
    pub cx: f32, pub cy: f32, pub rc: f32,
    pub px: f32, pub py: f32, pub pop: f32, pub rot: f32, pub spin: f32, pub f0: f32, pub swirl: f32,
    pub s0: f32, pub dur: f32, pub lift: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Edge { pub x0: f32, pub y0: f32, pub x1: f32, pub y1: f32, pub d0: f32, pub len: f32, pub kind: u8, pub v: bool, pub k: i32 }

/// Analytic particles (JS P_* arrays). `c` indexes `col::CK` / `tex.spr`.
#[derive(Clone, Debug, Default)]
pub struct Particles {
    pub ts: Vec<f32>, pub life: Vec<f32>, pub x: Vec<f32>, pub y: Vec<f32>, pub vx: Vec<f32>, pub vy: Vec<f32>,
    pub k: Vec<f32>, pub g: Vec<f32>, pub sz: Vec<f32>, pub c: Vec<u8>, pub sw: Vec<f32>, pub ph: Vec<f32>, pub a: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub shards: Vec<Shard>,
    pub edges: Vec<Edge>,
    pub p: Particles,
    /// JS I_* (inflow streaks, NI = 480).
    pub i_ts: Vec<f32>, pub i_r: Vec<f32>, pub i_a: Vec<f32>, pub i_d: Vec<f32>, pub i_c: Vec<u8>,
    /// JS S_* (ambient snow, 240).
    pub s_x: Vec<f32>, pub s_y: Vec<f32>, pub s_v: Vec<f32>, pub s_sz: Vec<f32>, pub s_w: Vec<f32>, pub s_ph: Vec<f32>, pub s_a: Vec<f32>,
    /// JS ST_* (stars, 170).
    pub st_x: Vec<f32>, pub st_y: Vec<f32>, pub st_s: Vec<f32>, pub st_p: Vec<f32>,
    /// JS CM_* (ignition comets, 14).
    pub cm_a: Vec<f32>, pub cm_r: Vec<f32>, pub cm_sw: Vec<f32>, pub cm_t: Vec<f32>,
    /// JS RY_* (climax rays, 30).
    pub ry_a: Vec<f32>, pub ry_l: Vec<f32>, pub ry_w: Vec<f32>,
}

impl Scene {
    /// makeShards() then buildParticles(), like the JS init.
    pub fn build() -> Scene { todo!() }
}

pub fn heart(t: f32) -> f32 { let _ = t; todo!() }
pub fn vein_front(t: f32) -> f32 { let _ = t; todo!() }
pub fn frost_r(t: f32, a: f32) -> f32 { let _ = (t, a); todo!() }

/// Bird local -> screen scale (JS `BS`).
pub const BS: f32 = 0.62;
pub fn flap_deg(t: f32) -> f32 { let _ = t; todo!() }
pub fn body_y(t: f32) -> f32 { let _ = t; todo!() }

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose { pub j: [f32; 8], pub a: [f32; 3], pub l: [f32; 3], pub tot: f32, pub by: f32, pub fv: f32 }
pub fn pose(t: f32) -> Pose { let _ = t; todo!() }
/// Returns [x, y, angle] (JS CQ).
pub fn chain_at(p: &Pose, q: f32) -> [f32; 3] { let _ = (p, q); todo!() }

#[derive(Clone, Copy, Debug)]
pub struct Row { pub n: usize, pub q0: f32, pub q1: f32, pub tex: [usize; 2], pub w: f32, pub al: f32, pub delay: f32 }
/// JS ROWS (tex indices are `tex::FT_*`).
pub const ROWS: [Row; 4] = [
    Row { n: 10, q0: 0.70, q1: 1.0, tex: [0, 1], w: 36.0, al: 0.6, delay: 0.12 },
    Row { n: 14, q0: 0.14, q1: 0.70, tex: [2, 3], w: 54.0, al: 0.5, delay: 0.07 },
    Row { n: 16, q0: 0.10, q1: 0.92, tex: [4, 3], w: 46.0, al: 0.42, delay: 0.03 },
    Row { n: 12, q0: 0.04, q1: 0.82, tex: [4, 4], w: 36.0, al: 0.5, delay: 0.0 },
];
/// JS ROWS[row].off(q) / .len(q).
pub fn row_off(row: usize, q: f32) -> f32 { let _ = (row, q); todo!() }
pub fn row_len(row: usize, q: f32) -> f32 { let _ = (row, q); todo!() }

#[derive(Clone, Copy, Debug, Default)]
pub struct Feather { pub rx: f32, pub ry: f32, pub a: f32, pub l: f32, pub q: f32, pub g: f32, pub vis: f32 }
pub fn feather_def(p: &Pose, t: f32, row: usize, i: usize) -> Feather { let _ = (p, t, row, i); todo!() }
pub fn feather_pt(f: &Feather, s: f32) -> [f32; 2] { let _ = (f, s); todo!() }
pub fn to_screen(lx: f32, ly: f32, side: f32, by: f32) -> [f32; 2] { let _ = (lx, ly, side, by); todo!() }

/// JS HEXPTS (43 points, the last repeats the first; HN = 42, top vertex index 3).
pub fn hex_pts() -> &'static [[f32; 2]] { todo!() }
pub const APTS: [[f32; 2]; 8] = [[-0.15, -0.52], [0.15, -0.52], [0.5, 0.5], [0.24, 0.5], [0.165, 0.27], [-0.165, 0.27], [-0.24, 0.5], [-0.5, 0.5]];
pub const AHOLE: [[f32; 2]; 3] = [[0.0, -0.2], [0.095, 0.08], [-0.095, 0.08]];
