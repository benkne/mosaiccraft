//! Surface patterns of the tile materials: marble veins, stone grain, travertine bands and pores,
//! bubbles in smalti, flecks in pressed glass.
//!
//! Each material has one square, seamlessly repeating detail map that covers `PERIOD_MM` of real
//! stone or glass. Every tile shows its own window of it (moved and turned by a number drawn from
//! the tile's identity, `Frame`), as if each piece were cut from a different part of a slab. The
//! same maps and the same windows are used by the Design view (as overlays) and by the realistic
//! renderer (as albedo and relief), so a piece looks alike in both.
//!
//! A map has three layers, each 0..1: `dark` (veins, specks, pores: the tile colour turns towards
//! a darker tone), `light` (clouds, flecks, bubbles: towards a lighter tone) and `relief` (height
//! of the face, 0.5 = level; pores and grain).

use crate::geom::V2;
use crate::model::{Material, Rgb};
use std::sync::OnceLock;

/// Pixels along one side of a detail map.
pub const MAP: usize = 512;
/// Size of the stone or glass one map covers (mm).
pub const PERIOD_MM: f32 = 48.0;

pub struct Detail {
    pub dark: Vec<u8>,
    pub light: Vec<u8>,
    pub relief: Vec<u8>,
}

/// The detail map of a material (made on first use, about 0.1 s for all of them).
pub fn detail(m: Material) -> &'static Detail {
    static MAPS: OnceLock<Vec<Detail>> = OnceLock::new();
    &MAPS.get_or_init(|| {
        std::thread::scope(|sc| {
            let jobs: Vec<_> = Material::ALL.into_iter().map(|m| sc.spawn(move || make(m))).collect();
            jobs.into_iter().map(|j| j.join().expect("texture thread")).collect()
        })
    })[m as usize]
}

// ----------------------------------------------------------------------------------------
// Where a tile lies on the slab

/// The window of the detail map a tile shows: an offset (in map units, 0..1) and a turn.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub ox: f32,
    pub oy: f32,
    pub cos: f32,
    pub sin: f32,
}

impl Frame {
    /// The frame of tile `index` in the row with id `row`: the same in every view and session.
    pub fn of(row: u64, index: usize) -> Frame {
        let mut z = row.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (index as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ 0x7e57_ab1e;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
        };
        let (ox, oy) = (next(), next());
        let (sin, cos) = (next() * std::f32::consts::TAU).sin_cos();
        Frame { ox, oy, cos, sin }
    }

    /// Map coordinates (in map units: 1 = one whole map) of the point `d` mm from the tile's centre.
    #[inline]
    pub fn uv(&self, dx: f32, dy: f32) -> (f32, f32) {
        let k = 1.0 / PERIOD_MM;
        (self.ox + (self.cos * dx - self.sin * dy) * k, self.oy + (self.sin * dx + self.cos * dy) * k)
    }

    /// The same for a point given relative to the tile centre `c`.
    #[inline]
    pub fn uv_at(&self, c: V2, p: V2) -> (f32, f32) {
        self.uv(p.x - c.x, p.y - c.y)
    }
}

/// One sample of a detail map: the layers and the slope of the relief (relief units per mm,
/// along the board's x and y).
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub dark: f32,
    pub light: f32,
    pub relief: f32,
    pub rx: f32,
    pub ry: f32,
}

#[inline]
fn bilinear(layer: &[u8], x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let m = MAP as i64;
    let ix = (fx as i64).rem_euclid(m) as usize;
    let iy = (fy as i64).rem_euclid(m) as usize;
    let (jx, jy) = ((ix + 1) % MAP, (iy + 1) % MAP);
    let a = layer[iy * MAP + ix] as f32;
    let b = layer[iy * MAP + jx] as f32;
    let c = layer[jy * MAP + ix] as f32;
    let d = layer[jy * MAP + jx] as f32;
    let top = a + (b - a) * tx;
    let bot = c + (d - c) * tx;
    (top + (bot - top) * ty) / 255.0
}

/// Average coverage of the dark and the light layer of a material's map.
pub fn means(m: Material) -> (f32, f32) {
    static MEANS: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    MEANS.get_or_init(|| {
        Material::ALL
            .into_iter()
            .map(|m| {
                let d = detail(m);
                let mean = |l: &[u8]| l.iter().map(|v| *v as f32).sum::<f32>() / l.len() as f32 / 255.0;
                (mean(&d.dark), mean(&d.light))
            })
            .collect()
    })[m as usize]
}

/// Sample the map of `m` for a tile with frame `f` at `(dx, dy)` mm from its centre.
#[inline]
pub fn sample(m: Material, f: &Frame, dx: f32, dy: f32, want_relief: bool) -> Sample {
    let d = detail(m);
    let (u, v) = f.uv(dx, dy);
    let (x, y) = (u * MAP as f32 - 0.5, v * MAP as f32 - 0.5);
    let mut s = Sample { dark: bilinear(&d.dark, x, y), light: bilinear(&d.light, x, y), relief: 0.5, rx: 0.0, ry: 0.0 };
    if want_relief {
        s.relief = bilinear(&d.relief, x, y);
        // Slope in map pixels, then turned back onto the board (per mm).
        let gu = (bilinear(&d.relief, x + 1.0, y) - bilinear(&d.relief, x - 1.0, y)) * 0.5;
        let gv = (bilinear(&d.relief, x, y + 1.0) - bilinear(&d.relief, x, y - 1.0)) * 0.5;
        let k = MAP as f32 / PERIOD_MM;
        s.rx = (f.cos * gu + f.sin * gv) * k;
        s.ry = (-f.sin * gu + f.cos * gv) * k;
    }
    s
}

/// The two tones a tile of colour `c` turns towards: (where `dark` is set, where `light` is set).
/// Dark marble gets white veins, as real black and green marbles have.
pub fn tones(c: Rgb, m: Material) -> (Rgb, Rgb) {
    let lum = (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32) / 255.0;
    let k = 0.4 + 0.6 * lum.sqrt();
    match m {
        // Black and deep green marble: white veins, and the clouds go deeper instead of paler.
        Material::Marble if lum < 0.3 => (mix(c, Rgb(214, 210, 204), 0.6), c.shade(-0.45)),
        Material::Marble => (mix(c.shade(-0.45), Rgb(88, 86, 84), 0.35), mix(c.shade(0.55), Rgb(250, 248, 243), 0.4)),
        // Light flecks on a dark tile would lift its colour: they are paler there.
        // Pores hold a warm shadow, always darker than the stone.
        Material::Travertine => {
            let d = c.shade(-0.45);
            (mix(d, Rgb(d.0.saturating_add(6), d.1, d.2.saturating_sub(8)), 0.8), c.shade(0.4 * k))
        }
        Material::MatteStone => (c.shade(-0.6), c.shade(0.5 * k)),
        Material::GlassSmalti => (c.shade(-0.45), c.shade(0.45 * k)),
        Material::VitreousGlass => (c.shade(-0.4), c.shade(0.6 * k)),
        Material::GlazedCeramic => (c.shade(-0.35), c.shade(0.35 * k)),
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// How strongly the flat Design view shows a pattern (the realistic view shows it in full; a
/// flat drawing without light makes fine detail look harsher).
pub fn flat_strength(m: Material) -> f32 {
    match m {
        Material::Travertine => 0.5,
        Material::MatteStone => 0.7,
        Material::Marble => 0.75,
        _ => 0.85,
    }
}

/// How deep the relief of a material is (mm from 0 to 1 in the relief layer).
pub fn relief_depth_mm(m: Material) -> f32 {
    match m {
        Material::Travertine => 0.35,
        Material::MatteStone => 0.06,
        Material::Marble => 0.015,
        Material::GlassSmalti => 0.0,
        Material::VitreousGlass => 0.0,
        Material::GlazedCeramic => 0.01,
    }
}

// ----------------------------------------------------------------------------------------
// Repeating noise (everything wraps at the edge of the map)

#[inline]
fn hash(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Value noise in [-1, 1] at (u, v) in map units, with `p` cells across the map.
fn noise(u: f32, v: f32, p: i32, seed: u32) -> f32 {
    let (x, y) = (u * p as f32, v * p as f32);
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let (sx, sy) = (tx * tx * tx * (tx * (tx * 6.0 - 15.0) + 10.0), ty * ty * ty * (ty * (ty * 6.0 - 15.0) + 10.0));
    let (ix, iy) = ((fx as i32).rem_euclid(p), (fy as i32).rem_euclid(p));
    let (jx, jy) = ((ix + 1) % p, (iy + 1) % p);
    let a = hash(ix, iy, seed);
    let b = hash(jx, iy, seed);
    let c = hash(ix, jy, seed);
    let d = hash(jx, jy, seed);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    (top + (bot - top) * sy) * 2.0 - 1.0
}

/// Fractal noise in about [-1, 1]: `oct` octaves starting at `p` cells across.
fn fbm(u: f32, v: f32, p: i32, oct: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut cells) = (0.0, 1.0, 0.0, p);
    for o in 0..oct {
        sum += amp * noise(u + 0.37 * o as f32, v + 0.61 * o as f32, cells, seed.wrapping_add(o * 977));
        norm += amp;
        amp *= 0.5;
        cells *= 2;
    }
    sum / norm
}

/// Round spots: one at most per cell of a `px` × `py` grid, present with probability `prob`.
/// Returns (how far inside the nearest spot, 0..1, at its centre 1; the spot's random value).
fn spots(u: f32, v: f32, px: i32, py: i32, prob: f32, rmin: f32, rmax: f32, seed: u32) -> (f32, f32) {
    let (x, y) = (u * px as f32, v * py as f32);
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut best = (0.0f32, 0.0f32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let (wx, wy) = (gx.rem_euclid(px), gy.rem_euclid(py));
            let r0 = hash(wx, wy, seed);
            if r0 >= prob {
                continue;
            }
            let sx = gx as f32 + hash(wx, wy, seed ^ 0x51);
            let sy = gy as f32 + hash(wx, wy, seed ^ 0xa3);
            let rad = rmin + (rmax - rmin) * hash(wx, wy, seed ^ 0x77);
            let d = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() / rad;
            if d < 1.0 {
                let inside = 1.0 - d;
                if inside > best.0 {
                    best = (inside, hash(wx, wy, seed ^ 0x3f));
                }
            }
        }
    }
    best
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A thin line where `s` crosses zero: 1 on the line, falling off over `w`.
fn line(s: f32, w: f32) -> f32 {
    (-(s / w).powi(2)).exp()
}

// ----------------------------------------------------------------------------------------
// The patterns

/// (dark, light, relief) at (u, v) in map units.
fn pattern(m: Material, u: f32, v: f32) -> (f32, f32, f32) {
    use std::f32::consts::TAU;
    match m {
        Material::Marble => {
            // Main veins: a turbulent wave across the slab; they fade in and out along their way.
            // The warp stays gentle against the wave, so veins wander but never close into rings.
            let warp = 1.5 * fbm(u, v, 2, 3, 11) + 0.12 * fbm(u, v, 12, 3, 14);
            let s = (TAU * (u + v) + warp).sin();
            let strength = smooth(-0.35, 0.45, fbm(u, v, 2, 3, 12));
            let main = line(s, 0.07 + 0.05 * (fbm(u, v, 6, 2, 13) * 0.5 + 0.5)) * (0.25 + 0.75 * strength);
            // A web of fine cracks branching off.
            let warp2 = 2.2 * fbm(u + 0.3, v - 0.2, 3, 3, 21) + 0.1 * fbm(u, v, 16, 2, 23);
            let s2 = (TAU * (3.0 * u - 2.0 * v) + warp2).sin();
            let fine = line(s2, 0.03) * smooth(0.05, 0.6, fbm(u, v, 3, 3, 22)) * 0.4;
            // A ghostly wide shadow along the veins, and pale clouds between them.
            let halo = line(s, 0.35) * 0.18 * strength;
            let cloud = fbm(u, v, 4, 5, 31);
            let dark = (main * 0.9 + fine + halo + (-cloud).max(0.0) * 0.12).min(1.0);
            let light = (cloud.max(0.0) * 0.42 + (fbm(u, v, 16, 3, 32) * 0.5 + 0.5).powi(4) * 0.15).min(1.0);
            (dark, light, 0.5 - 0.5 * main)
        }
        Material::MatteStone => {
            // Mineral grains: dark and light specks of different sizes on a mottled ground.
            let (g1, r1) = spots(u, v, 150, 150, 0.55, 0.25, 0.6, 41);
            let (g2, _) = spots(u, v, 60, 60, 0.18, 0.2, 0.45, 42);
            let mottle = fbm(u, v, 5, 5, 43);
            let grain = fbm(u, v, 128, 2, 44);
            let speck = smooth(0.0, 0.5, g1);
            let dark = (if r1 < 0.45 { speck * 0.4 } else { 0.0 } + smooth(0.0, 0.6, g2) * 0.3 + (-mottle).max(0.0) * 0.3).min(1.0);
            let light = (if r1 >= 0.7 { speck * 0.5 } else { 0.0 } + mottle.max(0.0) * 0.28 + grain.max(0.0) * 0.08).min(1.0);
            (dark, light, 0.5 + 0.35 * grain - 0.25 * smooth(0.0, 0.6, g2))
        }
        Material::Travertine => {
            // Layers laid down in water: wavy bands, open pores stretched along them.
            let warp = fbm(u, v, 3, 5, 51);
            let s = (TAU * 7.0 * v + 3.0 * warp).sin();
            let s2 = (TAU * 19.0 * v + 2.0 * warp + 1.3).sin();
            // Ragged edges: the spot is read through a little noise.
            let rag = 0.005 * fbm(u, v, 48, 2, 56);
            let (pore, _) = spots(u + rag, v - rag, 12, 32, 0.16, 0.22, 0.48, 52);
            let (pin, _) = spots(u, v, 48, 96, 0.05, 0.25, 0.45, 53);
            let pore = smooth(0.0, 0.35, pore).max(smooth(0.0, 0.4, pin) * 0.6);
            let dark = (s.max(0.0).powi(3) * 0.16 + s2.max(0.0).powi(6) * 0.07 + pore * 0.38).min(1.0);
            let light = ((-s).max(0.0).powi(2) * 0.18 + fbm(u, v, 24, 2, 54).max(0.0) * 0.08).min(1.0);
            (dark, light, 0.5 - 0.5 * pore + 0.04 * fbm(u, v, 96, 2, 55))
        }
        Material::GlassSmalti => {
            // Cloudy enamel and small bubbles, light inside with a darker rim.
            let cloud = fbm(u, v, 6, 4, 61);
            let (b, _) = spots(u, v, 48, 48, 0.3, 0.15, 0.35, 62);
            let ring = if b > 0.0 { (1.0 - (b - 0.25).abs() / 0.25).max(0.0) } else { 0.0 };
            let dark = ((-cloud).max(0.0) * 0.32 + ring * 0.3).min(1.0);
            let light = (cloud.max(0.0) * 0.3 + smooth(0.3, 0.8, b) * 0.4).min(1.0);
            (dark, light, 0.5)
        }
        Material::VitreousGlass => {
            // Pressed glass with fine sparkling flecks ("sugar") and a faint cloud.
            let (f, r) = spots(u, v, 140, 140, 0.16, 0.2, 0.45, 71);
            let fleck = smooth(0.1, 0.6, f);
            let cloud = fbm(u, v, 5, 3, 72);
            let dark = ((-cloud).max(0.0) * 0.12 + if r < 0.3 { fleck * 0.25 } else { 0.0 }).min(1.0);
            let light = (cloud.max(0.0) * 0.12 + if r >= 0.3 { fleck * 0.35 } else { 0.0 }).min(1.0);
            (dark, light, 0.5)
        }
        Material::GlazedCeramic => {
            // An even glaze: a faint wash and a few pinholes.
            let wash = fbm(u, v, 4, 3, 81);
            let (pin, _) = spots(u, v, 40, 40, 0.06, 0.15, 0.3, 82);
            let pin = smooth(0.2, 0.7, pin);
            ((-wash).max(0.0) * 0.1 + pin * 0.4, wash.max(0.0) * 0.1, 0.5 - 0.3 * pin)
        }
    }
}

fn make(m: Material) -> Detail {
    let n = MAP * MAP;
    let mut d = Detail { dark: vec![0; n], light: vec![0; n], relief: vec![128; n] };
    let q = |x: f32| (x * 255.0).round().clamp(0.0, 255.0) as u8;
    for y in 0..MAP {
        for x in 0..MAP {
            let (u, v) = ((x as f32 + 0.5) / MAP as f32, (y as f32 + 0.5) / MAP as f32);
            let (a, b, r) = pattern(m, u, v);
            let i = y * MAP + x;
            d.dark[i] = q(a);
            d.light[i] = q(b);
            d.relief[i] = q(r);
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_repeat_without_a_seam() {
        for m in Material::ALL {
            let d = detail(m);
            // The last column runs on into the first as smoothly as neighbouring columns do.
            let step = |a: usize, b: usize| (0..MAP).map(|y| (d.dark[y * MAP + a] as f32 - d.dark[y * MAP + b] as f32).abs()).sum::<f32>() / MAP as f32;
            let seam = step(MAP - 1, 0);
            let inner = step(MAP / 2, MAP / 2 + 1);
            assert!(seam < inner * 3.0 + 4.0, "{m:?}: seam {seam}, inside {inner}");
        }
    }

    #[test]
    fn every_material_has_a_pattern() {
        for m in Material::ALL {
            let d = detail(m);
            let mean = |l: &[u8]| l.iter().map(|v| *v as f32).sum::<f32>() / l.len() as f32;
            let (dk, lt) = (mean(&d.dark), mean(&d.light));
            assert!(dk + lt > 3.0, "{m:?}: empty map");
            // Patterns, not a veil: most of the face keeps the tile's colour.
            assert!(dk < 90.0 && lt < 90.0, "{m:?}: dark {dk}, light {lt}");
        }
    }

    #[test]
    fn frames_differ_per_tile_and_stay_put() {
        let a = Frame::of(7, 0);
        let b = Frame::of(7, 1);
        assert!((a.ox - b.ox).abs() + (a.oy - b.oy).abs() > 1e-3);
        let c = Frame::of(7, 0);
        assert_eq!((a.ox, a.oy, a.cos), (c.ox, c.oy, c.cos));
    }
}
