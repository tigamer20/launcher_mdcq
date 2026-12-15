//! Pure, deterministic data and kinematics of `design/anim-source.js`: makeShards (rng 42), buildParticles (rng 2026),
//! heart/veinFront, bird pose (flapDeg, bodyY, pose, chainAt, ROWS, featherDef, featherPt, toScreen), frostR, logo
//! geometry (HEXPTS, APTS, AHOLE). Random draws MUST happen in exactly the JS order so layouts match the preview.
//! Unlike the JS, shards are NOT pre-rendered images: each keeps its polygon and render.rs textures it from FROST.
//!
//! Precision: the JS computes in f64 but stores some values in Float32Array (pose joints, CQ, TMP, particles). The
//! private `*64` functions mirror that exactly (so the `F.g < .3` skip in the wing motes and the shard bbox skips match
//! the preview); the public f32 API wraps them.
#![allow(dead_code)]
use super::common::Rng;
use std::f64::consts::PI as PI64;
use std::sync::OnceLock;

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
    /// makeShards() then buildParticles(), like the JS init (line 419).
    pub fn build() -> Scene {
        let (shards, edges) = make_shards();
        let mut s = Scene { shards, edges, ..Scene::default() };
        build_particles(&mut s);
        s
    }
}

// ---- f64 mirrors of the JS constants and helpers (common.rs holds the f32 versions) ----
const W: f64 = 1000.0;
const H: f64 = 620.0;
const CX: f64 = 500.0;
const CY: f64 = 310.0;
const IPX: f64 = 560.0;
const IPY: f64 = 272.0;
const TAU: f64 = PI64 * 2.0;
const D2R: f64 = PI64 / 180.0;
const T_FROST: f64 = 0.35;
const BEATS: [f64; 4] = [0.6, 0.8, 1.15, 1.35];
const T_CRACK: f64 = 1.5;
const T_SHATTER: f64 = 2.0;
const T_BIRD: f64 = 3.35;
const T_IGNITE: f64 = 4.26;
const T_FLAP: f64 = 4.72;
const T_WAVE: f64 = 5.12;
const T_DISS: f64 = 5.22;
const T_TITLE: f64 = 6.42;
const T_OUT: f64 = 12.4;
const T_LAND: f64 = T_OUT + 0.9;

fn cl01(x: f64) -> f64 { if x < 0.0 { 0.0 } else if x > 1.0 { 1.0 } else { x } }
fn clamp(x: f64, a: f64, b: f64) -> f64 { if x < a { a } else if x > b { b } else { x } }
fn lerp(a: f64, b: f64, t: f64) -> f64 { a + (b - a) * t }
fn sstep(a: f64, b: f64, x: f64) -> f64 { let x = cl01((x - a) / (b - a)); x * x * (3.0 - 2.0 * x) }
fn e_out_c(x: f64) -> f64 { 1.0 - (1.0 - x).powi(3) }
fn e_in_c(x: f64) -> f64 { x * x * x }
fn e_io(x: f64) -> f64 { if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 } }
fn e_out_back(x: f64, s: f64) -> f64 { let c3 = s + 1.0; 1.0 + c3 * (x - 1.0).powi(3) + s * (x - 1.0).powi(2) }
/// JS `x || 1` for a number.
fn or1(x: f64) -> f64 { if x == 0.0 || x.is_nan() { 1.0 } else { x } }

// ---- struck glass (JS makeShards, lines 108-159) ----
fn make_shards() -> (Vec<Shard>, Vec<Edge>) {
    let mut r = Rng::new(42);
    let mut rf = move || r.next_f64();
    const RINGS: [f64; 10] = [0.0, 34.0, 80.0, 142.0, 218.0, 308.0, 414.0, 536.0, 690.0, 880.0];
    const NSP: usize = 13;
    const NR: usize = RINGS.len();
    // line 111
    let base: Vec<f64> = (0..NSP).map(|k| k as f64 * TAU / NSP as f64 + (rf() - 0.5) * 0.36).collect();
    // line 113: rows 1..NR (row 0 is the impact point)
    let mut p: Vec<[[f64; 2]; NSP]> = vec![[[IPX, IPY]; NSP]];
    for j in 1..NR {
        let mut row = [[0.0; 2]; NSP];
        for (k, pt) in row.iter_mut().enumerate() {
            let a = base[k] + (rf() - 0.5) * if j > 1 { 0.2 } else { 0.1 };
            let rr = RINGS[j] * (1.0 + (rf() - 0.5) * 0.3);
            *pt = [IPX + a.cos() * rr * 1.06, IPY + a.sin() * rr];
        }
        p.push(row);
    }
    let pv = |j: usize, k: usize| -> [f64; 2] { if j == 0 { p[0][0] } else { p[j][k % NSP] } };
    // line 116: `.sort(()=>0)` keeps the order, then Fisher-Yates
    let mut ord: Vec<usize> = (0..NSP).collect();
    for i in (1..NSP).rev() {
        let j = (rf() * (i + 1) as f64).floor() as usize;
        ord.swap(i, j);
    }
    // line 118
    let mut reach = [0usize; NSP];
    let mut vein = [false; NSP];
    for (i, &k) in ord.iter().enumerate() {
        reach[k] = if i < 8 { 6 + (rf() * 4.0).floor() as usize } else { 2 + (rf() * 3.0).floor() as usize };
        if i < 5 { vein[k] = true; }
    }
    // line 120
    let mut e: Vec<Edge> = Vec::with_capacity(400);
    let mut add_e = |a: [f64; 2], b: [f64; 2], kind: u8, v: bool, k: i32| {
        let di = |x: f64, y: f64| (x - IPX).hypot(y - IPY);
        let (d0, d1) = (di(a[0], a[1]), di(b[0], b[1]));
        let (a, b) = if d1 < d0 { (b, a) } else { (a, b) };
        e.push(Edge {
            x0: a[0] as f32, y0: a[1] as f32, x1: b[0] as f32, y1: b[1] as f32,
            d0: d0.min(d1) as f32, len: (b[0] - a[0]).hypot(b[1] - a[1]) as f32, kind, v, k,
        });
    };
    // lines 122-126: spokes, with small side branches on visible cracks
    for k in 0..NSP {
        for j in 0..NR - 1 {
            let (a, b) = (pv(j, k), pv(j + 1, k));
            let prim = j < reach[k];
            add_e(a, b, if prim { 0 } else { 2 }, prim && vein[k], k as i32);
            if prim && j > 0 && rf() < 0.6 {
                let f = 0.3 + rf() * 0.4;
                let (sx, sy) = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
                let sign = if rf() < 0.5 { -1.0 } else { 1.0 };
                let mut an = (b[1] - a[1]).atan2(b[0] - a[0]) + sign * (0.5 + rf() * 0.5);
                let (mut px, mut py) = (sx, sy);
                let ns = 2 + (rf() * 2.0).floor() as usize;
                for _ in 0..ns {
                    let l = 12.0 + rf() * 18.0 * (1.0 + j as f64 * 0.2);
                    an += (rf() - 0.5) * 0.6;
                    let (nx, ny) = (px + an.cos() * l, py + an.sin() * l);
                    add_e([px, py], [nx, ny], 3, vein[k], k as i32);
                    px = nx;
                    py = ny;
                }
            }
        }
    }
    // line 127: ring arcs (R() only drawn when the first two conditions hold)
    for j in 1..NR - 1 {
        for k in 0..NSP {
            let vis = j <= reach[k].min(reach[(k + 1) % NSP]) && j <= 6 && rf() < 0.42;
            add_e(pv(j, k), pv(j, k + 1), if vis { 1 } else { 2 }, false, -1);
        }
    }
    // lines 128-131
    let mut polys: Vec<Vec<[f64; 2]>> = Vec::with_capacity(220);
    for k in 0..NSP { polys.push(vec![pv(0, 0), pv(1, k), pv(1, k + 1)]); }
    for j in 1..NR - 1 {
        for k in 0..NSP {
            let (a, b, c, d) = (pv(j, k), pv(j + 1, k), pv(j + 1, k + 1), pv(j, k + 1));
            if j < 3 {
                polys.push(vec![a, b, c, d]);
            } else if rf() < 0.5 {
                polys.push(vec![a, b, c]);
                polys.push(vec![a, c, d]);
                add_e(a, c, 2, false, -1);
            } else {
                polys.push(vec![a, b, d]);
                polys.push(vec![b, c, d]);
                add_e(b, d, 2, false, -1);
            }
        }
    }
    // lines 135-154 (mkS() draws no random numbers; the polygon is kept instead of baked images)
    let mut out = Vec::with_capacity(polys.len());
    for pl in &polys {
        let (mut x0, mut y0, mut x1, mut y1) = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
        for v in pl { x0 = x0.min(v[0]); y0 = y0.min(v[1]); x1 = x1.max(v[0]); y1 = y1.max(v[1]); }
        if x1 < 0.0 || y1 < 0.0 || x0 > W || y0 > H { continue; }
        let bx = x0.max(0.0).floor() - 2.0;
        let by = y0.max(0.0).floor() - 2.0;
        let bw = x1.min(W).ceil() - bx + 2.0;
        let bh = y1.min(H).ceil() - by + 2.0;
        if bw < 4.0 || bh < 4.0 { continue; }
        let n = pl.len() as f64;
        let cx = pl.iter().map(|v| v[0]).sum::<f64>() / n;
        let cy = pl.iter().map(|v| v[1]).sum::<f64>() / n;
        let (dx, dy) = (cx - IPX, cy - IPY);
        let dl = or1(dx.hypot(dy));
        let rc = (cx - CX).hypot(cy - CY);
        let s0 = 2.16 + (rc / 620.0).min(1.0) * 0.34 + rf() * 0.1;
        // object literal order: pop, rot, spin (2 draws), f0, swirl, dur, lift
        let pop = (0.5 + rf() * 0.8) * (12.0 + (dl * 0.06).min(30.0));
        let rot = (rf() - 0.5) * 1.4;
        let spin_m = 1.0 + rf() * 2.0;
        let spin = spin_m * PI64 * if rf() < 0.5 { -1.0 } else { 1.0 };
        let f0 = (rf() - 0.5) * 2.6;
        let swirl = 1.4 + rf() * 1.1;
        let dur = (0.72 + rf() * 0.14).min(3.3 - s0);
        let lift = (rf() - 0.3) * 16.0;
        out.push(Shard {
            poly: pl.iter().map(|v| [v[0] as f32, v[1] as f32]).collect(),
            bx: bx as f32, by: by as f32, bw: bw as f32, bh: bh as f32,
            cx: cx as f32, cy: cy as f32, rc: rc as f32,
            px: (dx / dl) as f32, py: (dy / dl) as f32, pop: pop as f32, rot: rot as f32, spin: spin as f32,
            f0: f0 as f32, swirl: swirl as f32, s0: s0 as f32, dur: dur as f32, lift: lift as f32,
        });
    }
    (out, e)
}

// ---- heartbeat (lines 161-165) ----
const HAMP: [f64; 4] = [0.8, 0.55, 1.0, 0.75];
const VINC: [f64; 4] = [62.0, 46.0, 118.0, 104.0];
fn heart64(t: f64) -> f64 {
    let mut h = 0.0;
    for i in 0..4 {
        let x = t - BEATS[i];
        if x > 0.0 { h += HAMP[i] * (-x * 9.0).exp() * (x * 40.0).min(1.0); }
    }
    h
}
fn vein_front64(t: f64) -> f64 {
    let mut f = 34.0 * sstep(0.42, 0.6, t);
    for i in 0..4 { f += VINC[i] * e_out_c(cl01((t - BEATS[i]) / 0.22)); }
    f
}
/// Line 259.
fn frost_r64(t: f64, a: f64) -> f64 {
    let f = e_io(cl01((t - T_FROST) / 1.2));
    let n = 1.0 + 0.16 * (a * 3.0 + 1.3).sin() + 0.1 * (a * 7.0 + t * 0.8).sin() + 0.05 * (a * 17.0 + 2.0).sin() + 0.035 * (a * 31.0).sin();
    660.0 * (1.0 - f) * n
}
pub fn heart(t: f32) -> f32 { heart64(t as f64) as f32 }
pub fn vein_front(t: f32) -> f32 { vein_front64(t as f64) as f32 }
pub fn frost_r(t: f32, a: f32) -> f32 { frost_r64(t as f64, a as f64) as f32 }

// ---- wing / bird kinematics (lines 167-213) ----
/// Bird local -> screen scale (JS `BS`).
pub const BS: f32 = 0.62;
const BS64: f64 = 0.62;
const BL: [f64; 3] = [150.0, 168.0, 190.0];
const OPEN: [f64; 3] = [30.0, 16.0, 4.0];
const CLOSED: [f64; 3] = [100.0, 190.0, 282.0];
const FM: [f64; 3] = [1.3, 1.15, 1.0];

fn spring_u(tau: f64) -> f64 {
    if tau <= 0.0 { return 0.0; }
    1.0 - (-3.4 * tau).exp() * ((5.4 * tau).cos() + 0.63 * (5.4 * tau).sin())
}
fn flap_deg64(t: f64) -> f64 {
    if t < T_FLAP {
        let b = sstep(T_BIRD + 0.8, T_BIRD + 1.1, t);
        b * 3.5 * ((t - T_BIRD - 0.8) * 5.2).sin()
    } else if t < T_FLAP + 0.23 {
        let b0 = 3.5 * ((T_FLAP - T_BIRD - 0.8) * 5.2).sin();
        lerp(b0, 18.0, e_io((t - T_FLAP) / 0.23))
    } else if t < T_WAVE {
        lerp(18.0, -42.0, e_in_c((t - T_FLAP - 0.23) / (T_WAVE - T_FLAP - 0.23)))
    } else {
        let u = t - T_WAVE;
        -26.0 - 16.0 * (-4.2 * u).exp() * (5.2 * u).cos()
    }
}
fn body_y64(t: f64) -> f64 {
    let f = flap_deg64(t);
    CY - 4.0 + f * 0.28 + if t > T_BIRD { ((t - T_BIRD) * 2.4).sin() * 2.0 } else { 0.0 }
}
pub fn flap_deg(t: f32) -> f32 { flap_deg64(t as f64) as f32 }
pub fn body_y(t: f32) -> f32 { body_y64(t as f64) as f32 }

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose { pub j: [f32; 8], pub a: [f32; 3], pub l: [f32; 3], pub tot: f32, pub by: f32, pub fv: f32 }

/// JS PO: J/A/L are Float32Array, tot/by/fv plain numbers.
#[derive(Clone, Copy, Debug, Default)]
struct Pose64 { j: [f32; 8], a: [f32; 3], l: [f32; 3], tot: f64, by: f64, fv: f64 }

impl Pose64 {
    fn from_pub(p: &Pose) -> Self { Pose64 { j: p.j, a: p.a, l: p.l, tot: p.tot as f64, by: p.by as f64, fv: p.fv as f64 } }
}

/// Line 180 (the JS cache on PO.t does not change results).
fn pose64(t: f64) -> Pose64 {
    let tau = t - T_BIRD;
    let f = flap_deg64(t);
    let mut p = Pose64 { fv: (f - flap_deg64(t - 0.03)) / 0.03, by: body_y64(t), ..Pose64::default() };
    let (mut x, mut y) = (40.0f64, 40.0f64);
    p.j[0] = x as f32;
    p.j[1] = y as f32;
    let mut tot = 0.0;
    for k in 0..3 {
        let u = spring_u(tau - 0.02 - k as f64 * 0.075).min(1.16);
        let uc = u.min(1.12);
        let a = (lerp(CLOSED[k], OPEN[k], uc) + f * FM[k]) * D2R;
        let l = BL[k] * (0.05 + 0.95 * u.min(1.08));
        p.a[k] = a as f32;
        p.l[k] = l as f32;
        x += a.cos() * l;
        y += a.sin() * l;
        p.j[2 + k * 2] = x as f32;
        p.j[3 + k * 2] = y as f32;
        tot += l;
    }
    p.tot = tot;
    p
}
pub fn pose(t: f32) -> Pose {
    let p = pose64(t as f64);
    Pose { j: p.j, a: p.a, l: p.l, tot: p.tot as f32, by: p.by as f32, fv: p.fv as f32 }
}

/// Line 189: Catmull-Rom along the 4 joints; CQ is a Float32Array.
fn chain_at64(p: &Pose64, q: f64) -> [f32; 3] {
    let jj = |i: usize| p.j[i] as f64;
    let mut d = q * p.tot;
    let mut k = 0;
    while k < 2 && d > p.l[k] as f64 { d -= p.l[k] as f64; k += 1; }
    let lk = p.l[k] as f64;
    let f = if lk > 0.0 { cl01(d / lk) } else { 0.0 };
    let (i1, i2, i0, i3) = (k, k + 1, k.saturating_sub(1), (k + 2).min(3));
    let (mut x0, mut y0, mut x3, mut y3) = (jj(i0 * 2), jj(i0 * 2 + 1), jj(i3 * 2), jj(i3 * 2 + 1));
    let (x1, y1, x2, y2) = (jj(i1 * 2), jj(i1 * 2 + 1), jj(i2 * 2), jj(i2 * 2 + 1));
    if i0 == i1 { x0 = 2.0 * x1 - x2; y0 = 2.0 * y1 - y2; }
    if i3 == i2 { x3 = 2.0 * x2 - x1; y3 = 2.0 * y2 - y1; }
    let (t, t2) = (f, f * f);
    let t3 = t2 * t;
    let cx = 0.5 * ((2.0 * x1) + (-x0 + x2) * t + (2.0 * x0 - 5.0 * x1 + 4.0 * x2 - x3) * t2 + (-x0 + 3.0 * x1 - 3.0 * x2 + x3) * t3);
    let cy = 0.5 * ((2.0 * y1) + (-y0 + y2) * t + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2 + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3);
    let dx = 0.5 * ((-x0 + x2) + 2.0 * (2.0 * x0 - 5.0 * x1 + 4.0 * x2 - x3) * t + 3.0 * (-x0 + 3.0 * x1 - 3.0 * x2 + x3) * t2);
    let dy = 0.5 * ((-y0 + y2) + 2.0 * (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t + 3.0 * (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t2);
    let ak = p.a[k] as f64;
    let mut c2: f32 = if dx * dx + dy * dy > 1e-6 { dy.atan2(dx) as f32 } else { p.a[k] };
    while c2 as f64 - ak > PI64 { c2 = (c2 as f64 - TAU) as f32; }
    while (c2 as f64) - ak < -PI64 { c2 = (c2 as f64 + TAU) as f32; }
    [cx as f32, cy as f32, c2]
}
/// Returns [x, y, angle] (JS CQ).
pub fn chain_at(p: &Pose, q: f32) -> [f32; 3] { chain_at64(&Pose64::from_pub(p), q as f64) }

#[derive(Clone, Copy, Debug)]
pub struct Row { pub n: usize, pub q0: f32, pub q1: f32, pub tex: [usize; 2], pub w: f32, pub al: f32, pub delay: f32 }
/// JS ROWS (tex indices are `tex::FT_*`).
pub const ROWS: [Row; 4] = [
    Row { n: 10, q0: 0.70, q1: 1.0, tex: [0, 1], w: 36.0, al: 0.6, delay: 0.12 },
    Row { n: 14, q0: 0.14, q1: 0.70, tex: [2, 3], w: 54.0, al: 0.5, delay: 0.07 },
    Row { n: 16, q0: 0.10, q1: 0.92, tex: [4, 3], w: 46.0, al: 0.42, delay: 0.03 },
    Row { n: 12, q0: 0.04, q1: 0.82, tex: [4, 4], w: 36.0, al: 0.5, delay: 0.0 },
];
/// f64 copies of ROWS q0, q1, delay (the JS literals), so `q` matches the JS exactly.
const ROWS64: [(f64, f64, f64); 4] = [(0.70, 1.0, 0.12), (0.14, 0.70, 0.07), (0.10, 0.92, 0.03), (0.04, 0.82, 0.0)];

/// Lines 202-205: ROWS[row].off(q).
fn row_off64(row: usize, q: f64) -> f64 {
    match row {
        0 => lerp(72.0, -8.0, (q - 0.7) / 0.3),
        1 => lerp(102.0, 80.0, (q - 0.14) / 0.56),
        2 => if q < 0.7 { lerp(100.0, 82.0, (q - 0.1) / 0.6) } else { lerp(82.0, 30.0, (q - 0.7) / 0.22) },
        _ => lerp(118.0, 72.0, q / 0.82),
    }
}
/// Lines 202-205: ROWS[row].len(q).
fn row_len64(row: usize, q: f64) -> f64 {
    match row {
        0 => { let u = (q - 0.7) / 0.3; 205.0 + 80.0 * (u * PI64 * 0.82).sin() }
        1 => 172.0 + 26.0 * ((q - 0.14) / 0.56),
        2 => 92.0 + 26.0 * q,
        _ => 54.0 - 14.0 * q,
    }
}
/// JS ROWS[row].off(q) / .len(q).
pub fn row_off(row: usize, q: f32) -> f32 { row_off64(row, q as f64) as f32 }
pub fn row_len(row: usize, q: f32) -> f32 { row_len64(row, q as f64) as f32 }

#[derive(Clone, Copy, Debug, Default)]
pub struct Feather { pub rx: f32, pub ry: f32, pub a: f32, pub l: f32, pub q: f32, pub g: f32, pub vis: f32 }

/// JS FD (plain numbers; rx/ry come from the Float32Array CQ).
#[derive(Clone, Copy, Debug, Default)]
struct Feather64 { rx: f64, ry: f64, a: f64, l: f64, q: f64, g: f64, vis: f64 }

/// Line 207.
fn feather_def64(p: &Pose64, t: f64, row: usize, i: usize) -> Feather64 {
    let (q0, q1, delay) = ROWS64[row];
    let q = lerp(q0, q1, (i as f64 + 0.5) / ROWS[row].n as f64);
    let tau = t - T_BIRD;
    let g = e_out_back(cl01((tau - 0.12 - q * 0.42 - delay) / 0.55), 1.4);
    let cq = chain_at64(p, q);
    let a = cq[2] as f64 - (row_off64(row, q) + (1.0 - g.min(1.0)) * 30.0) * D2R
        + clamp(-p.fv * 0.0009, -0.28, 0.28) * if row < 2 { 1.0 } else { 0.5 };
    let l = row_len64(row, q) * g * (1.0 + 0.03 * (t * 3.1 + i as f64 * 1.7 + row as f64).sin());
    let vis = 1.0 - cl01((t - T_DISS - (1.0 - q) * 0.2) / 0.55);
    Feather64 { rx: cq[0] as f64, ry: cq[1] as f64, a, l, q, g, vis }
}
/// Line 213 (out is a Float32Array).
fn feather_pt64(f: &Feather64, s: f64) -> [f32; 2] {
    [(f.rx + f.a.cos() * f.l * s) as f32, (f.ry + f.a.sin() * f.l * s) as f32]
}
/// Line 227 (out is a Float32Array).
fn to_screen64(lx: f64, ly: f64, side: f64, by: f64) -> [f32; 2] {
    [(CX + side * lx * BS64) as f32, (by - ly * BS64) as f32]
}
pub fn feather_def(p: &Pose, t: f32, row: usize, i: usize) -> Feather {
    let f = feather_def64(&Pose64::from_pub(p), t as f64, row, i);
    Feather { rx: f.rx as f32, ry: f.ry as f32, a: f.a as f32, l: f.l as f32, q: f.q as f32, g: f.g as f32, vis: f.vis as f32 }
}
pub fn feather_pt(f: &Feather, s: f32) -> [f32; 2] {
    let f = Feather64 { rx: f.rx as f64, ry: f.ry as f64, a: f.a as f64, l: f.l as f64, q: f.q as f64, g: f.g as f64, vis: f.vis as f64 };
    feather_pt64(&f, s as f64)
}
pub fn to_screen(lx: f32, ly: f32, side: f32, by: f32) -> [f32; 2] { to_screen64(lx as f64, ly as f64, side as f64, by as f64) }

// ---- particles (lines 215-258) ----
const NP: usize = 3900;

impl Particles {
    /// JS addP (silently drops beyond NP like the JS).
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, ts: f64, life: f64, x: f64, y: f64, vx: f64, vy: f64, k: f64, g: f64, sz: f64, c: u8, sw: f64, ph: f64, a: f64) {
        if self.ts.len() >= NP { return; }
        self.ts.push(ts as f32); self.life.push(life as f32); self.x.push(x as f32); self.y.push(y as f32);
        self.vx.push(vx as f32); self.vy.push(vy as f32); self.k.push(k as f32); self.g.push(g as f32);
        self.sz.push(sz as f32); self.c.push(c); self.sw.push(sw as f32); self.ph.push(ph as f32); self.a.push(a as f32);
    }
    fn reserve(&mut self, n: usize) {
        for v in [&mut self.ts, &mut self.life, &mut self.x, &mut self.y, &mut self.vx, &mut self.vy, &mut self.k, &mut self.g,
            &mut self.sz, &mut self.sw, &mut self.ph, &mut self.a] { v.reserve(n); }
        self.c.reserve(n);
    }
}

/// Line 228. Every `let` below is one JS argument/expression in source order, so draws happen in the JS order
/// (including the short-circuit `?:` colour chains, which draw a variable number of values).
fn build_particles(sc: &mut Scene) {
    let mut r = Rng::new(2026);
    let mut rf = move || r.next_f64();
    let p = &mut sc.p;
    p.reserve(NP);
    // line 230: frost front flakes
    for _ in 0..200 {
        let ts = T_FROST + 0.1 + rf() * 1.1;
        let a = rf() * TAU;
        let rr = frost_r64(ts, a);
        let life = 0.35 + rf() * 0.4;
        let vx = (rf() - 0.5) * 10.0;
        let vy = (rf() - 0.5) * 10.0;
        let sz = 6.0 + rf() * 10.0;
        let c = if rf() < 0.5 { 0 } else { 1 };
        p.add(ts, life, CX + a.cos() * rr * 1.12, CY + a.sin() * rr, vx, vy, 2.0, 0.0, sz, c, 0.0, 0.0, 0.9);
    }
    // line 231: crack burst
    for _ in 0..90 {
        let a = rf() * TAU;
        let sp = 60.0 + rf() * 280.0;
        let ts = T_CRACK + rf() * 0.05;
        let life = 0.5 + rf() * 0.5;
        let sz = 4.0 + rf() * 6.0;
        let c = if rf() < 0.5 { 0 } else { 1 };
        p.add(ts, life, IPX, IPY, a.cos() * sp, a.sin() * sp, 3.0, 40.0, sz, c, 0.0, 0.0, 1.0);
    }
    // line 232: shatter dust
    for _ in 0..200 {
        let a = rf() * TAU;
        let r0 = rf() * 420.0;
        let sp = 40.0 + rf() * 140.0;
        let ts = T_SHATTER + rf() * 0.08;
        let life = 0.6 + rf() * 0.6;
        let sz = 4.0 + rf() * 7.0;
        let c = if rf() < 0.6 { 1 } else { 0 };
        p.add(ts, life, IPX + a.cos() * r0 * 1.12, IPY + a.sin() * r0, a.cos() * sp, a.sin() * sp, 2.5, 0.0, sz, c, 0.0, 0.0, 0.8);
    }
    // lines 234-236: wing motes (5 draws, then the `continue`, then 7 more)
    for _ in 0..420 {
        let ts = T_BIRD + 0.35 + rf() * (T_DISS - T_BIRD - 0.35);
        let side = if rf() < 0.5 { -1.0 } else { 1.0 };
        let row = if rf() < 0.7 { 0 } else { 1 };
        let fi = (rf() * ROWS[row].n as f64).floor() as usize;
        let s = 0.75 + rf() * 0.25;
        let pp = pose64(ts);
        let f = feather_def64(&pp, ts, row, fi);
        if f.g < 0.3 { continue; }
        let tmp = feather_pt64(&f, s);
        let tmp2 = to_screen64(tmp[0] as f64, tmp[1] as f64, side, pp.by);
        let life = 0.9 + rf() * 1.1;
        let vx = (rf() - 0.5) * 40.0 + side * 20.0;
        let vy = (rf() - 0.5) * 30.0 + 10.0;
        let sz = 4.0 + rf() * 7.0;
        let c = [0u8, 1, 3, 2][(rf() * 4.0).floor() as usize];
        let sw = 8.0 + rf() * 14.0;
        let ph = rf() * TAU;
        p.add(ts, life, tmp2[0] as f64, tmp2[1] as f64, vx, vy, 1.2, 30.0, sz, c, sw, ph, 0.8);
    }
    // line 238: shockwave snow blast
    let by_wave = body_y64(T_WAVE);
    for _ in 0..760 {
        let a = rf() * TAU;
        let r0 = 20.0 + rf() * 50.0;
        let sp = 380.0 + rf().powf(0.6) * 1300.0;
        let ts = T_WAVE + rf() * 0.06;
        let life = 1.1 + rf() * 1.7;
        let sz = 2.5 + rf() * 6.0;
        let c = if rf() < 0.45 { 0 } else if rf() < 0.6 { 1 } else if rf() < 0.5 { 3 } else { 2 };
        let sw = 10.0 + rf() * 20.0;
        let ph = rf() * TAU;
        p.add(ts, life, CX + a.cos() * r0, by_wave + 22.0 + a.sin() * r0 * 0.8, a.cos() * sp, a.sin() * sp * 0.8, 2.6, 36.0, sz, c, sw, ph, 0.55);
    }
    // lines 240-245: dissolve, feathers crumble into falling snow
    for _ in 0..1100 {
        let side = if rf() < 0.5 { -1.0 } else { 1.0 };
        let row = if rf() < 0.4 { 0 } else if rf() < 0.6 { 1 } else if rf() < 0.6 { 2 } else { 3 };
        let fi = (rf() * ROWS[row].n as f64).floor() as usize;
        let s = rf();
        let (q0, q1, _) = ROWS64[row];
        let q = lerp(q0, q1, (fi as f64 + 0.5) / ROWS[row].n as f64);
        let ts = T_DISS + (1.0 - q) * 0.2 + (1.0 - s) * 0.55;
        let p1 = pose64(ts);
        let f1 = feather_def64(&p1, ts, row, fi);
        let tmp = feather_pt64(&f1, s);
        let a1 = to_screen64(tmp[0] as f64, tmp[1] as f64, side, p1.by);
        let (x1, y1) = (a1[0] as f64, a1[1] as f64);
        let p2 = pose64(ts - 0.03);
        let f2 = feather_def64(&p2, ts - 0.03, row, fi);
        let tmp = feather_pt64(&f2, s);
        let a2 = to_screen64(tmp[0] as f64, tmp[1] as f64, side, p2.by);
        let vx = (x1 - a2[0] as f64) / 0.03 * 0.35;
        let vy = (y1 - a2[1] as f64) / 0.03 * 0.35;
        let life = 1.5 + rf() * 2.0;
        let vx = vx + (rf() - 0.5) * 50.0;
        let vy = vy + (rf() - 0.5) * 40.0 - 10.0;
        let g = 28.0 + rf() * 20.0;
        let sz = 2.5 + rf() * 5.0;
        let c = if row >= 2 { 0 } else if row == 1 { if rf() < 0.5 { 3 } else { 1 } } else if rf() < 0.5 { 1 } else { 2 };
        let sw = 12.0 + rf() * 22.0;
        let ph = rf() * TAU;
        p.add(ts, life, x1, y1, vx, vy, 1.6, g, sz, c, sw, ph, 0.55);
    }
    // lines 247-248: body dissolve
    for _ in 0..260 {
        let ts = T_DISS + 0.05 + rf() * 0.6;
        let by = body_y64(ts);
        let a = rf() * TAU;
        let rr = rf().sqrt();
        let x = CX + a.cos() * rr * 54.0;
        let y = by + 20.0 + a.sin() * rr * 80.0 - if rf() < 0.35 { 90.0 } else { 0.0 };
        let life = 1.5 + rf() * 1.6;
        let vx = (rf() - 0.5) * 50.0;
        let vy = (rf() - 0.5) * 30.0;
        let sz = 3.0 + rf() * 6.0;
        let c = if rf() < 0.5 { 1 } else { 3 };
        let sw = 10.0 + rf() * 20.0;
        let ph = rf() * TAU;
        p.add(ts, life, x, y, vx, vy, 1.6, 30.0, sz, c, sw, ph, 0.8);
    }
    // line 250: landing ping sparks (JS lands at 29,20; render may offset to Frame::land)
    for i in 0..12 {
        let a = i as f64 / 12.0 * TAU + rf() * 0.3;
        let sp = 70.0 + rf() * 70.0;
        let life = 0.45 + rf() * 0.3;
        let sz = 4.0 + rf() * 3.0;
        p.add(T_LAND + 0.02, life, 29.0, 20.0, a.cos() * sp, a.sin() * sp, 4.0, 0.0, sz, if i % 2 == 1 { 3 } else { 0 }, 0.0, 0.0, 1.0);
    }
    // line 252: title impact kick
    for _ in 0..110 {
        let x = 200.0 + rf() * 600.0;
        let y = 250.0 + (rf() - 0.5) * 90.0;
        let ts = T_TITLE + 0.08 + rf() * 0.06;
        let life = 0.8 + rf() * 0.8;
        let vx = (x - CX) * 0.6 * rf();
        let vy = (rf() - 0.5) * 90.0;
        let sz = 3.0 + rf() * 5.0;
        let c = if rf() < 0.5 { 0 } else { 3 };
        let ph = rf() * TAU;
        p.add(ts, life, x, y, vx, vy, 3.0, 20.0, sz, c, 6.0, ph, 0.5);
    }
    // line 253: inflow streaks
    for _ in 0..480 {
        sc.i_ts.push((2.35 + rf() * 0.8) as f32);
        sc.i_r.push((480.0 + rf() * 380.0) as f32);
        sc.i_a.push((rf() * TAU) as f32);
        sc.i_d.push((0.45 + rf() * 0.4) as f32);
        sc.i_c.push(if rf() < 0.4 { 1 } else if rf() < 0.5 { 3 } else { 2 });
    }
    // line 254: ambient snow
    for _ in 0..240 {
        sc.s_x.push((rf() * W) as f32);
        sc.s_y.push((rf() * (H + 40.0)) as f32);
        sc.s_v.push((18.0 + rf() * 46.0) as f32);
        sc.s_sz.push((2.0 + rf().powi(2) * 9.0) as f32);
        sc.s_w.push((0.4 + rf() * 1.2) as f32);
        sc.s_ph.push((rf() * TAU) as f32);
        sc.s_a.push((0.35 + rf() * 0.6) as f32);
    }
    // line 255: stars
    for _ in 0..170 {
        sc.st_x.push((rf() * W) as f32);
        sc.st_y.push((rf() * H * 0.8) as f32);
        sc.st_s.push(if rf() < 0.85 { 1.0 } else { 2.0 });
        sc.st_p.push((rf() * TAU) as f32);
    }
    // line 256: ignition comets
    const NC: usize = 14;
    for i in 0..NC {
        sc.cm_a.push((i as f64 / NC as f64 * TAU + rf() * 0.3) as f32);
        sc.cm_r.push((230.0 + rf() * 170.0) as f32);
        sc.cm_sw.push(((1.6 + rf() * 1.4) * if i % 2 == 1 { 1.0 } else { -1.0 }) as f32);
        sc.cm_t.push((T_IGNITE + rf() * 0.07) as f32);
    }
    // line 257: climax rays
    const NRAY: usize = 30;
    for i in 0..NRAY {
        sc.ry_a.push((i as f64 / NRAY as f64 * TAU + (rf() - 0.5) * 0.14) as f32);
        sc.ry_l.push((320.0 + rf() * 320.0) as f32);
        sc.ry_w.push((14.0 + rf() * 20.0) as f32);
    }
}

// ---- logo geometry (lines 278-283) ----
/// JS HEXPTS (43 points, the last repeats the first; HN = 42, top vertex index 3).
pub fn hex_pts() -> &'static [[f32; 2]] {
    static PTS: OnceLock<Vec<[f32; 2]>> = OnceLock::new();
    PTS.get_or_init(|| {
        let (r, cr) = (1.0f64, 0.22f64);
        let v: Vec<[f64; 2]> = (0..6).map(|k| { let a = -PI64 / 2.0 + k as f64 * PI64 / 3.0; [a.cos() * r, a.sin() * r] }).collect();
        let mut out = Vec::with_capacity(43);
        for k in 0..6 {
            let (p, c, n) = (v[(k + 5) % 6], v[k], v[(k + 1) % 6]);
            let a = [c[0] + (p[0] - c[0]) * cr, c[1] + (p[1] - c[1]) * cr];
            let b = [c[0] + (n[0] - c[0]) * cr, c[1] + (n[1] - c[1]) * cr];
            for i in 0..=6 {
                let s = i as f64 / 6.0;
                let u = 1.0 - s;
                out.push([(u * u * a[0] + 2.0 * u * s * c[0] + s * s * b[0]) as f32, (u * u * a[1] + 2.0 * u * s * c[1] + s * s * b[1]) as f32]);
            }
        }
        out.push(out[0]);
        out
    })
}
pub const APTS: [[f32; 2]; 8] = [[-0.15, -0.52], [0.15, -0.52], [0.5, 0.5], [0.24, 0.5], [0.165, 0.27], [-0.165, 0.27], [-0.24, 0.5], [-0.5, 0.5]];
pub const AHOLE: [[f32; 2]; 3] = [[0.0, -0.2], [0.095, 0.08], [-0.095, 0.08]];

#[cfg(test)]
mod tests {
    use super::*;

    /// 1e-3 relative (absolute 1e-3 near zero).
    fn close(a: f32, b: f64, what: &str) {
        let tol = 1e-3 * b.abs().max(1.0);
        assert!((a as f64 - b).abs() <= tol, "{what}: got {a}, JS {b}");
    }
    fn close_all(a: &[f32], b: &[f64], what: &str) {
        assert_eq!(a.len(), b.len(), "{what}");
        for (i, (x, y)) in a.iter().zip(b).enumerate() { close(*x, *y, &format!("{what}[{i}]")); }
    }
    fn particle(s: &Scene, i: usize) -> Vec<f32> {
        let p = &s.p;
        vec![p.ts[i], p.life[i], p.x[i], p.y[i], p.vx[i], p.vy[i], p.k[i], p.g[i], p.sz[i], p.c[i] as f32, p.sw[i], p.ph[i], p.a[i]]
    }

    // Reference values from node running the pure functions of design/anim-source.js (makeShards, buildParticles, ...).
    #[test]
    fn particles_match_js() {
        let s = Scene::build();
        assert_eq!(s.p.ts.len(), 3088, "np");
        close_all(&particle(&s, 0), &[0.950948477, 0.614462972, 343.548553, 672.791992, 1.18475223, -3.47719908, 2.0, 0.0, 8.21843338, 1.0, 0.0, 0.0, 0.9], "p0");
        close_all(&particle(&s, 500), &[4.84879875, 1.09475708, 897.578247, 166.385452, 33.306572, 12.8247919, 1.2, 30.0, 10.4736395, 2.0, 12.3272247, 0.725389302, 0.8], "p500");
        close_all(&particle(&s, 700), &[4.48656416, 1.04292655, 605.991882, 338.425476, 10.3641205, 6.42281055, 1.2, 30.0, 6.4412818, 1.0, 13.687499, 3.16930127, 0.8], "p700");
        close_all(&particle(&s, 1500), &[5.17404366, 2.14479041, 556.729248, 295.454712, 1144.67957, -383.322388, 2.6, 36.0, 2.59528971, 0.0, 23.8983917, 1.79827344, 0.55], "p1500");
        close_all(&particle(&s, 2500), &[5.780797, 1.8730737, 244.600204, 323.111145, 20.9342194, 0.0646633133, 1.6, 28.4986305, 3.06905603, 2.0, 29.8982944, 1.8439703, 0.55], "p2500");
        close_all(&particle(&s, 3087), &[6.50727797, 1.04696763, 311.935425, 289.750336, -33.0026855, 43.8112831, 3.0, 20.0, 3.6982758, 0.0, 6.0, 5.09316015, 0.5], "plast");
        close_all(&[s.i_ts[0], s.i_r[0], s.i_a[0], s.i_d[0], s.i_c[0] as f32, s.i_c[479] as f32],
            &[2.3842291831970215, 723.37109375, 5.903432846069336, 0.49605923891067505, 3.0, 1.0], "I");
        close_all(&[s.s_x[239], s.s_y[239], s.s_v[239], s.s_sz[239], s.s_w[239], s.s_ph[239], s.s_a[239]],
            &[683.9558715820312, 450.575927734375, 54.761695861816406, 6.973937511444092, 0.40480318665504456, 0.429669588804245, 0.36529621481895447], "S");
        close_all(&[s.st_x[169], s.st_y[169], s.st_s[169], s.st_p[169]], &[109.05973052978516, 293.6711730957031, 1.0, 3.871166229248047], "ST");
        close_all(&[s.cm_a[13], s.cm_r[13], s.cm_sw[13], s.cm_t[13]], &[5.93813419342041, 328.07708740234375, 2.602900505065918, 4.281907081604004], "CM");
        close_all(&[s.ry_a[29], s.ry_l[29], s.ry_w[29]], &[6.064006328582764, 352.3691711425781, 27.33136558532715], "RY");
        assert_eq!((s.i_ts.len(), s.s_x.len(), s.st_x.len(), s.cm_a.len(), s.ry_a.len()), (480, 240, 170, 14, 30));
    }

    #[test]
    fn edges_match_js() {
        let s = Scene::build();
        assert_eq!(s.edges.len(), 376);
        let kinds: Vec<usize> = (0..4).map(|k| s.edges.iter().filter(|e| e.kind == k).count()).collect();
        assert_eq!(kinds, [77, 24, 198, 77]);
        assert_eq!(s.edges.iter().filter(|e| e.v).count(), 74);
        let chk = |e: &Edge, v: [f64; 6], kind: u8, vv: bool, k: i32, what: &str| {
            close_all(&[e.x0, e.y0, e.x1, e.y1, e.d0, e.len], &v, what);
            assert_eq!((e.kind, e.v, e.k), (kind, vv, k), "{what}");
        };
        chk(&s.edges[0], [560.0, 272.0, 592.7619193554871, 272.52849204790823, 0.0, 32.76618170767141], 0, false, 0, "e0");
        chk(&s.edges[10], [921.8502563026408, 259.2528243724525, 984.9657646033879, 269.9545707939863, 362.07471393728446, 64.01636325606518], 2, false, 0, "e10");
        chk(&s.edges[100], [216.68928415853537, 397.0389687392352, 200.1723281697781, 372.6369150058821, 365.3724008664999, 29.4664226118475], 3, false, 6, "e100");
        chk(&s.edges[375], [1341.1533157595666, 3.3447123400459873, 1477.5395274739212, 369.60945321343274, 826.0606311341909, 390.83379991096206], 2, false, -1, "elast");
    }

    #[test]
    fn shards_match_js() {
        let s = Scene::build();
        assert_eq!(s.shards.len(), 143);
        let chk = |sh: &Shard, ox: f64, oy: f64, w: f64, h: f64, v: [f64; 14], what: &str| {
            close(sh.bx - sh.cx, ox, what);
            close(sh.by - sh.cy, oy, what);
            close_all(&[sh.bw, sh.bh], &[w, h], what);
            close_all(&[sh.cx, sh.cy, sh.rc, sh.px, sh.py, sh.pop, sh.rot, sh.spin, sh.f0, sh.swirl, sh.s0, sh.dur, sh.lift, sh.poly.len() as f32], &v, what);
        };
        chk(&s.shards[0], -24.260809718301516, -7.540445910161168, 39.0, 21.0, [582.2608097183015, 277.54044591016117, 88.43338434789084, 0.9703958953030924,
            0.24151978465316223, 10.731634524939588, -0.5348671832121908, -9.099903787176034, 0.6560559824574739, 2.0326154163107275, 2.2929382675078713,
            0.7291622012434527, 5.114110753685236, 3.0], "s0");
        chk(&s.shards[20], -38.90422978518836, -34.741302443468356, 73.0, 58.0, [505.90422978518836, 240.74130244346836, 69.5099066075004, -0.8658417512649599,
            -0.5003179606674415, 17.033006542039754, -0.4643469574395567, -4.637726347826355, -0.30397663339972497, 2.4658700050320475, 2.211088742140943,
            0.7873912793956697, 6.6688926562666895, 4.0], "s20");
        chk(&s.shards[142], 56.2549856857103, 177.84128151282866, 123.0, 79.0, [-58.2549856857103, -179.84128151282866, 742.6931466743737, -0.8073665110351146,
            -0.5900502663832853, 33.848584190011024, 0.5167189242318272, -3.709072576663543, 0.1565443504601717, 1.863928338419646, 2.5860159784555434,
            0.7139840215444564, -1.1124601207673548, 3.0], "slast");
    }

    #[test]
    fn kinematics_match_js() {
        let p = pose(4.0);
        close_all(&p.j, &[40.0, 40.0, 190.06591796875, 99.4153060913086, 370.17864990234375, 84.03752899169922, 556.26123046875, -0.6323403716087341], "J4");
        close_all(&p.a, &[0.3769911229610443, -0.08517206460237503, -0.4270143508911133], "A4");
        close_all(&p.l, &[161.39999389648438, 180.76800537109375, 204.44000244140625], "L4");
        close_all(&[p.tot, p.by, p.fv], &[546.6080000000001, 307.99988344045994, 0.0], "pose4");

        let p = pose(4.9);
        close_all(&p.j, &[40.0, 40.0, 131.14169311523438, 158.9558563232422, 265.350830078125, 258.8234558105469, 437.77508544921875, 334.73016357421875], "J49");
        close_all(&[p.tot, p.by, p.fv], &[505.5397443374502, 309.74661492206417, 73.71538545669824], "pose49");
        close_all(&chain_at(&p, 0.37), &[157.3495635986328, 182.90243530273438, 0.7109084129333496], "chain.37");
        close_all(&chain_at(&p, 0.0), &[40.0, 40.0, 0.9170196652412415], "chain0");
        close_all(&chain_at(&p, 1.0), &[437.77508544921875, 334.73016357421875, 0.414701372385025], "chain1");
        let f = feather_def(&p, 4.9, 1, 3);
        close_all(&[f.rx, f.ry, f.a, f.l, f.q, f.g, f.vis], &[125.02483367919922, 152.834228515625, -0.9499743042534947, 181.95448769211353, 0.28, 1.0, 1.0], "fd");
        close_all(&feather_pt(&f, 0.8), &[209.6997528076172, 34.43272399902344], "fpt");
        close_all(&to_screen(10.0, 20.0, -1.0, 300.0), &[493.79998779296875, 287.6000061035156], "toScreen");

        close(heart(0.9), 0.2773777230491294, "heart");
        close(vein_front(1.2), 205.55465815176564, "vein");
        close(frost_r(0.8, 1.0), 491.8702394899346, "frostR");
        close(body_y(5.3), 295.47361951767886, "bodyY");
        close_all(&[4.0, 4.8, 5.0, 5.5].map(flap_deg), &[0.0, 3.5440700496834445, 16.473437818033776, -24.721475180561296], "flap");
        let rows = [[58.66666666666666, 238.30246338083214, 125.33333333333331, 125.85821336296092],
            [78.03571428571429, 200.32142857142856, 87.85714285714286, 188.71428571428572],
            [70.18181818181817, 111.5, 88.0, 105.0], [75.92682926829268, 43.5, 89.95121951219512, 47.0]];
        for (r, v) in rows.iter().enumerate() {
            close_all(&[row_off(r, 0.75), row_len(r, 0.75), row_off(r, 0.5), row_len(r, 0.5)], v, "rows");
        }
    }

    #[test]
    fn hex_matches_js() {
        let h = hex_pts();
        assert_eq!(h.len(), 43);
        close_all(&h[0], &[-0.19052558883257645, -0.89], "h0");
        close_all(&h[3], &[0.0, -0.945], "h3");
        close_all(&h[24], &[0.0, 0.945], "h24");
        close_all(&h[41], &[-0.6754998149518621, -0.61], "h41");
        assert_eq!(h[42], h[0]);
    }

    #[test]
    fn build_is_fast_and_deterministic() {
        let t = std::time::Instant::now();
        let a = Scene::build();
        let el = t.elapsed();
        let b = Scene::build();
        assert_eq!(a.p.x, b.p.x);
        // Generous bound for debug builds; release is far below 20 ms.
        assert!(el.as_millis() < 500, "{el:?}");
    }
}
