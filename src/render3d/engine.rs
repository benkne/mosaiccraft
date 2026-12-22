//! CPU renderer for the realistic view: a relief (height map) of tiles standing above the grout,
//! shaded with one directional light, soft cast shadows, ambient occlusion in the joints and
//! material dependent highlights. Everything is computed in linear light and converted to sRGB
//! at the end, normalised so that a flat tile facing the viewer shows its design colour.
//!
//! Two stages: `build_gbuffer` computes the surface (heights, slopes, albedo, occlusion) once per
//! design, material and resolution; `shade` lights it, also with the board turned (`Tilt`) while
//! the light stays fixed in the room. Shading alone is fast enough to follow the mouse.

use crate::model::*;
use std::sync::Mutex;

// ----------------------------------------------------------------------------------------
// Settings

pub use crate::model::Material;

/// The numbers of each kind of tesserae: gloss, surface texture, edge shape and colour variation.
impl Material {
    pub fn params(self) -> MaterialParams {
        match self {
            Material::GlassSmalti => MaterialParams {
                spec_sharp: 0.9,
                shin_sharp: 90.0,
                spec_broad: 0.06,
                shin_broad: 20.0,
                env: 0.9,
                noise_amp: 0.16,
                noise_scale: 2.6,
                fine_amp: 0.012,
                fine_scale: 0.45,
                pits: 0.08,
                bevel: 0.45,
                tilt_deg: 3.5,
                height_var: 0.22,
                color_var: 0.05,
                in_tile_var: 0.05,
            },
            Material::VitreousGlass => MaterialParams {
                spec_sharp: 1.2,
                shin_sharp: 420.0,
                spec_broad: 0.05,
                shin_broad: 30.0,
                env: 1.0,
                noise_amp: 0.012,
                noise_scale: 4.0,
                fine_amp: 0.003,
                fine_scale: 0.6,
                pits: 0.0,
                bevel: 0.9,
                tilt_deg: 1.4,
                height_var: 0.08,
                color_var: 0.03,
                in_tile_var: 0.015,
            },
            Material::GlazedCeramic => MaterialParams {
                spec_sharp: 0.7,
                shin_sharp: 150.0,
                spec_broad: 0.07,
                shin_broad: 16.0,
                env: 0.6,
                noise_amp: 0.025,
                noise_scale: 3.0,
                fine_amp: 0.005,
                fine_scale: 0.5,
                pits: 0.0,
                bevel: 1.1,
                tilt_deg: 1.2,
                height_var: 0.08,
                color_var: 0.04,
                in_tile_var: 0.03,
            },
            Material::MatteStone => MaterialParams {
                spec_sharp: 0.0,
                shin_sharp: 1.0,
                spec_broad: 0.02,
                shin_broad: 4.0,
                env: 0.0,
                noise_amp: 0.05,
                noise_scale: 1.8,
                fine_amp: 0.025,
                fine_scale: 0.3,
                pits: 0.03,
                bevel: 0.5,
                tilt_deg: 2.5,
                height_var: 0.18,
                color_var: 0.07,
                in_tile_var: 0.05,
            },
            // Honed marble: a soft satin sheen, slightly rounded (tumbled) edges.
            Material::Marble => MaterialParams {
                spec_sharp: 0.22,
                shin_sharp: 110.0,
                spec_broad: 0.07,
                shin_broad: 12.0,
                env: 0.25,
                noise_amp: 0.03,
                noise_scale: 3.5,
                fine_amp: 0.004,
                fine_scale: 0.5,
                pits: 0.0,
                bevel: 0.7,
                tilt_deg: 1.6,
                height_var: 0.12,
                color_var: 0.06,
                in_tile_var: 0.02,
            },
            // Travertine: matte, slightly rough, open pores (from the detail map).
            Material::Travertine => MaterialParams {
                spec_sharp: 0.0,
                shin_sharp: 1.0,
                spec_broad: 0.015,
                shin_broad: 5.0,
                env: 0.0,
                noise_amp: 0.04,
                noise_scale: 2.2,
                fine_amp: 0.015,
                fine_scale: 0.35,
                pits: 0.0,
                bevel: 0.6,
                tilt_deg: 2.0,
                height_var: 0.15,
                color_var: 0.06,
                in_tile_var: 0.03,
            },
        }
    }
}

/// Numbers that describe a material.
#[derive(Clone, Copy, Debug)]
pub struct MaterialParams {
    /// Strength and exponent of the sharp (glint) highlight.
    pub spec_sharp: f32,
    pub shin_sharp: f32,
    /// Strength and exponent of the broad sheen.
    pub spec_broad: f32,
    pub shin_broad: f32,
    /// Reflection of the room on steep faces (Fresnel), 0 for matte surfaces.
    pub env: f32,
    /// Low frequency waviness of the top face: height (mm) and size (mm).
    pub noise_amp: f32,
    pub noise_scale: f32,
    /// Fine grain of the surface.
    pub fine_amp: f32,
    pub fine_scale: f32,
    /// Depth of small pits / air bubbles (mm), 0 = none.
    pub pits: f32,
    /// Width of the rounded edge (mm).
    pub bevel: f32,
    /// Largest tilt of a hand-set piece (degrees).
    pub tilt_deg: f32,
    /// Height differences between pieces (mm).
    pub height_var: f32,
    /// Brightness/hue variation between pieces (fraction).
    pub color_var: f32,
    /// Mottling inside one piece (fraction).
    pub in_tile_var: f32,
}

/// Gold, silver and mirror tiles: smooth glass over metal, whatever the other tiles are made of.
fn finish_params(f: Finish, base: &MaterialParams) -> MaterialParams {
    let mirror = f == Finish::Mirror;
    MaterialParams {
        noise_amp: if mirror { 0.015 } else { 0.11 },
        noise_scale: 4.0,
        fine_amp: 0.0,
        fine_scale: 1.0,
        pits: 0.0,
        bevel: base.bevel.min(0.5),
        // Set at slightly different angles, so some pieces always catch the light.
        tilt_deg: base.tilt_deg.max(5.0),
        color_var: 0.02,
        in_tile_var: 0.0,
        ..*base
    }
}

/// Surface parameters of a tile of material `m` with special finish `metal` (0 = none, else 1 + `Finish`).
fn surface_params(m: Material, metal: u8) -> MaterialParams {
    let base = m.params();
    match metal {
        0 => base,
        k => finish_params(Finish::ALL[(k - 1) as usize], &base),
    }
}

/// How domed the faces are (slope per mm from the middle): the reflection runs across each piece.
const DOME: [f32; 4] = [0.0, 0.016, 0.016, 0.008];

/// Preset light situations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightPreset {
    MorningWindow,
    Overhead,
    LowRaking,
    Gallery,
}

impl LightPreset {
    pub const ALL: [LightPreset; 4] = [LightPreset::MorningWindow, LightPreset::Overhead, LightPreset::LowRaking, LightPreset::Gallery];

    pub fn label(self) -> &'static str {
        match self {
            LightPreset::MorningWindow => "Window",
            LightPreset::Overhead => "Overhead",
            LightPreset::LowRaking => "Raking",
            LightPreset::Gallery => "Gallery",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            LightPreset::MorningWindow => "Morning window light from the upper left",
            LightPreset::Overhead => "Ceiling light almost straight above: true colours, few shadows",
            LightPreset::LowRaking => "Low light grazing from the left: shows every edge and tilt",
            LightPreset::Gallery => "Spotlight from above right, as on a gallery wall",
        }
    }

    /// (azimuth, elevation, intensity, ambient)
    pub fn values(self) -> (f32, f32, f32, f32) {
        match self {
            LightPreset::MorningWindow => (305.0, 32.0, 1.0, 0.32),
            LightPreset::Overhead => (340.0, 72.0, 1.0, 0.40),
            LightPreset::LowRaking => (272.0, 13.0, 1.1, 0.22),
            LightPreset::Gallery => (35.0, 50.0, 1.05, 0.28),
        }
    }

    pub fn apply(self, s: &mut RenderSettings) {
        let (a, e, i, amb) = self.values();
        s.azimuth_deg = a;
        s.elevation_deg = e;
        s.intensity = i;
        s.ambient = amb;
    }
}

/// Everything that decides how the realistic picture looks.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSettings {
    /// Direction the light comes from, as on a compass over the picture: 0° = from the top,
    /// 90° = from the right, 315° = from the top left.
    pub azimuth_deg: f32,
    /// Height of the light above the board: 90° = straight above, 10° = grazing.
    pub elevation_deg: f32,
    /// Strength of the direct light (1 = normal exposure).
    pub intensity: f32,
    /// Light from the room (fills the shadows).
    pub ambient: f32,
    /// Grout colour; None = the document's grout colour.
    pub grout_color: Option<Rgb>,
    /// How far the tile faces stand above the grout (mm).
    pub grout_depth_mm: f32,
    /// Size of the light source: 0 = hard shadows, 1 = very soft.
    pub softness: f32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        let mut s = RenderSettings {
            azimuth_deg: 315.0,
            elevation_deg: 35.0,
            intensity: 1.0,
            ambient: 0.32,
            grout_color: None,
            grout_depth_mm: 1.2,
            softness: 0.35,
        };
        LightPreset::MorningWindow.apply(&mut s);
        s.azimuth_deg = 315.0;
        s.elevation_deg = 35.0;
        s
    }
}

impl RenderSettings {
    /// The preset these settings match, if any.
    pub fn preset(&self) -> Option<LightPreset> {
        LightPreset::ALL.into_iter().find(|p| {
            let (a, e, _, _) = p.values();
            (self.azimuth_deg - a).abs() < 0.5 && (self.elevation_deg - e).abs() < 0.5
        })
    }

    /// Cheap fingerprint of the settings.
    pub fn fingerprint(&self) -> u64 {
        let mut h = Fnv::new();
        for f in [self.azimuth_deg, self.elevation_deg, self.intensity, self.ambient, self.grout_depth_mm, self.softness] {
            h.u32(f.to_bits());
        }
        match self.grout_color {
            Some(c) => h.u32(0x0100_0000 | (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32),
            None => h.u32(7),
        }
        h.0
    }

    /// Unit vector towards the light (x right, y down, z towards the viewer).
    pub fn light_dir(&self) -> [f32; 3] {
        let az = self.azimuth_deg.to_radians();
        let el = self.elevation_deg.clamp(1.0, 90.0).to_radians();
        [el.cos() * az.sin(), -el.cos() * az.cos(), el.sin()]
    }
}

// ----------------------------------------------------------------------------------------
// Fingerprint of a document (what the picture depends on).

pub struct Fnv(pub u64);
impl Fnv {
    pub fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    #[inline]
    pub fn u32(&mut self, v: u32) {
        // FNV-1a over whole words with an extra mix: fast and good enough for change detection.
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x0000_0100_0000_01B3);
        self.0 ^= self.0 >> 29;
    }
}

/// Hash of everything in the document that changes the realistic picture.
pub fn doc_fingerprint(doc: &Document) -> u64 {
    let mut h = Fnv::new();
    h.u32(doc.width_mm.to_bits());
    h.u32(doc.height_mm.to_bits());
    h.u32(rgb_u32(doc.grout));
    // Textures: the default, the palette (shades take the texture of their palette colour).
    h.u32(doc.texture as u32);
    for c in &doc.palette.colors {
        h.u32(rgb_u32(*c));
    }
    for (k, m) in &doc.palette.textures {
        for b in k.bytes() {
            h.u32(b as u32);
        }
        h.u32(*m as u32 | 0x100);
    }
    h.u32(doc.rows.len() as u32);
    for r in &doc.rows {
        h.u32(r.id as u32);
        h.u32((r.id >> 32) as u32);
        h.u32(r.tesserae.len() as u32);
        h.u32(rgb_u32(r.base_color));
        for c in &r.colors {
            h.u32(rgb_u32(*c));
        }
        for t in &r.tesserae {
            h.u32(t.slot as u32);
            for p in &t.poly {
                h.u32(p.x.to_bits());
                h.u32(p.y.to_bits());
            }
        }
    }
    h.0
}

fn rgb_u32(c: Rgb) -> u32 {
    (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32
}

// ----------------------------------------------------------------------------------------
// Small maths helpers

#[inline]
fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline]
fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

/// Value noise in [-1, 1] with its derivatives (quintic interpolation).
#[inline]
fn vnoise(x: f32, y: f32, seed: u32) -> (f32, f32, f32) {
    let fx0 = x.floor();
    let fy0 = y.floor();
    let (ix, iy) = (fx0 as i32, fy0 as i32);
    let (fx, fy) = (x - fx0, y - fy0);
    let u = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let v = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let du = 30.0 * fx * fx * (fx * (fx - 2.0) + 1.0);
    let dv = 30.0 * fy * fy * (fy * (fy - 2.0) + 1.0);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    let k = a - b - c + d;
    (a + (b - a) * u + (c - a) * v + k * u * v, du * ((b - a) + k * v), dv * ((c - a) + k * u))
}

/// Two octaves of value noise: (value, d/dx, d/dy) for coordinates in noise cells.
#[inline]
fn fbm2(x: f32, y: f32, seed: u32) -> (f32, f32, f32) {
    let (a, ax, ay) = vnoise(x, y, seed);
    // Rotated second octave hides the grid.
    let (rx, ry) = (0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y);
    let (b, bx, by) = vnoise(rx * 2.03 + 17.1, ry * 2.03 - 3.7, seed ^ 0x5bd1);
    let (bx, by) = (0.8 * bx + 0.6 * by, -0.6 * bx + 0.8 * by);
    (a * 0.67 + b * 0.33, ax * 0.67 + bx * 2.03 * 0.33, ay * 0.67 + by * 2.03 * 0.33)
}

/// Round pits (air bubbles, pores): one at most per noise cell. Returns how deep in the pit the
/// point is (0..1) and the slope of the surface (height per cell) for a pit of depth 1.
#[inline]
fn pit(x: f32, y: f32, seed: u32) -> (f32, f32, f32) {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let r0 = hash2(ix, iy, seed);
    if r0 < 0.2 {
        return (0.0, 0.0, 0.0);
    }
    let r1 = hash2(ix, iy, seed ^ 0x51) * 0.5 + 0.5;
    let r2 = hash2(ix, iy, seed ^ 0xa3) * 0.5 + 0.5;
    let rad = 0.1 + 0.22 * (r0 - 0.2) / 0.8;
    let cx = fx + rad + (1.0 - 2.0 * rad) * r1;
    let cy = fy + rad + (1.0 - 2.0 * rad) * r2;
    let (dx, dy) = (x - cx, y - cy);
    let q2 = (dx * dx + dy * dy) / (rad * rad);
    if q2 >= 1.0 {
        return (0.0, 0.0, 0.0);
    }
    let a = 1.0 - q2;
    // height = -a², slope = 4 a / rad² · (dx, dy)
    let k = 4.0 * a / (rad * rad) * 0.25;
    (a * a, k * dx, k * dy)
}

#[allow(dead_code)]
#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> (f32, f32) {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    let d = if t > 0.0 && t < 1.0 { 6.0 * t * (1.0 - t) / (e1 - e0) } else { 0.0 };
    (t * t * (3.0 - 2.0 * t), d)
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

const LUT_N: usize = 4096;

/// Linear [0, 1] → sRGB byte, with a soft shoulder so highlights roll off instead of clipping.
struct ToSrgb(Vec<u8>);
impl ToSrgb {
    fn new() -> ToSrgb {
        ToSrgb((0..LUT_N).map(|i| (linear_to_srgb(i as f32 / (LUT_N - 1) as f32) * 255.0 + 0.5).clamp(0.0, 255.0) as u8).collect())
    }
    #[inline]
    fn get(&self, x: f32) -> u8 {
        // Shoulder above 0.8: keeps every design colour (≤ 1 after normalisation mostly) intact.
        let x = if x > 0.8 { 0.8 + 0.2 * (1.0 - (-(x - 0.8) / 0.2).exp()) } else { x };
        self.0[((x.max(0.0) * (LUT_N - 1) as f32) as usize).min(LUT_N - 1)]
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 32)
}

/// Run `f(first_row, band)` over bands of rows of `buf` on all cores.
fn par_bands<T: Send>(buf: &mut [T], row_len: usize, band_rows: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let chunks = Mutex::new(buf.chunks_mut(row_len * band_rows).enumerate());
    std::thread::scope(|sc| {
        for _ in 0..threads() {
            sc.spawn(|| loop {
                let next = chunks.lock().unwrap().next();
                match next {
                    Some((i, c)) => f(i * band_rows, c),
                    None => break,
                }
            });
        }
    });
}

fn par_bands2<A: Send, B: Send>(a: &mut [A], b: &mut [B], row_len: usize, band_rows: usize, f: impl Fn(usize, &mut [A], &mut [B]) + Sync) {
    let chunks = Mutex::new(a.chunks_mut(row_len * band_rows).zip(b.chunks_mut(row_len * band_rows)).enumerate());
    std::thread::scope(|sc| {
        for _ in 0..threads() {
            sc.spawn(|| loop {
                let next = chunks.lock().unwrap().next();
                match next {
                    Some((i, (ca, cb))) => f(i * band_rows, ca, cb),
                    None => break,
                }
            });
        }
    });
}

/// Box blur (two passes ≈ a soft tent) of a u8 map with radius r pixels.
fn blur_u8(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let r = r.max(1);
    let mut a = src.to_vec();
    let mut b = vec![0u8; w * h];
    for _ in 0..2 {
        // Horizontal: a → b.
        {
            let a = &a;
            par_bands(&mut b, w, 32, |y0, band| {
                for (ry, out) in band.chunks_mut(w).enumerate() {
                    let row = &a[(y0 + ry) * w..(y0 + ry + 1) * w];
                    let mut sum: u32 = 0;
                    let at = |x: isize| row[x.clamp(0, w as isize - 1) as usize] as u32;
                    for x in -(r as isize)..=(r as isize) {
                        sum += at(x);
                    }
                    let n = (2 * r + 1) as u32;
                    for x in 0..w {
                        out[x] = ((sum + n / 2) / n) as u8;
                        sum += at(x as isize + r as isize + 1);
                        sum -= at(x as isize - r as isize);
                    }
                }
            });
        }
        // Vertical: b → a.
        {
            let b = &b;
            par_bands(&mut a, w, 32, |y0, band| {
                let rows = band.len() / w;
                let n = (2 * r + 1) as u32;
                let mut sums = vec![0u32; w];
                let row_of = |y: isize| &b[(y.clamp(0, h as isize - 1) as usize) * w..][..w];
                for y in (y0 as isize - r as isize)..=(y0 as isize + r as isize) {
                    for (s, v) in sums.iter_mut().zip(row_of(y)) {
                        *s += *v as u32;
                    }
                }
                for ry in 0..rows {
                    let y = (y0 + ry) as isize;
                    let out = &mut band[ry * w..(ry + 1) * w];
                    for x in 0..w {
                        out[x] = ((sums[x] + n / 2) / n) as u8;
                    }
                    let add = row_of(y + r as isize + 1);
                    let sub = row_of(y - r as isize);
                    for x in 0..w {
                        sums[x] = sums[x] + add[x] as u32 - sub[x] as u32;
                    }
                }
            });
        }
    }
    a
}

// ----------------------------------------------------------------------------------------
// Tiles

struct Tile {
    /// Polygon in pixels.
    pts: Vec<(f32, f32)>,
    /// Edges: start, direction, 1/|direction|².
    edges: Vec<(f32, f32, f32, f32, f32)>,
    /// Linear albedo.
    col: [f32; 3],
    /// 0 = ordinary tile, else 1 + `Finish` (gold, silver, mirror).
    metal: u8,
    /// Its material (texture), as `Material as u8`.
    mat: u8,
    /// Where the tile lies on the slab of its material, and the tones of its pattern (linear).
    frame: crate::texture::Frame,
    dark: [f32; 3],
    light: [f32; 3],
    /// Height of the face at the centroid (mm) and its slope (mm per mm).
    h0: f32,
    gx: f32,
    gy: f32,
    cx: f32,
    cy: f32,
    /// Noise offset and seed, so each piece has its own surface.
    ox: f32,
    oy: f32,
    seed: u32,
    /// Bevel width for this piece (mm), smaller on tiny pieces.
    bevel: f32,
    y0: i32,
    y1: i32,
}

impl Tile {
    /// Distance (px) from p to the outline and the nearest outline point.
    #[inline]
    fn nearest(&self, px: f32, py: f32) -> (f32, f32, f32) {
        let mut best = f32::MAX;
        let (mut qx, mut qy) = (px, py);
        for &(ax, ay, dx, dy, inv) in &self.edges {
            let t = (((px - ax) * dx + (py - ay) * dy) * inv).clamp(0.0, 1.0);
            let (x, y) = (ax + dx * t, ay + dy * t);
            let d2 = (px - x) * (px - x) + (py - y) * (py - y);
            if d2 < best {
                best = d2;
                qx = x;
                qy = y;
            }
        }
        (best.sqrt(), qx, qy)
    }
}

/// Rounded edge: (drop in height, slope) at distance d (mm) from the outline.
#[inline]
fn bevel_profile(d: f32, b: f32) -> (f32, f32) {
    if d >= b || b <= 0.0 {
        return (0.0, 0.0);
    }
    let depth = b * 0.75;
    let u = 1.0 - d / b;
    let s = (1.0 - u * u).max(0.0025).sqrt();
    (depth * (1.0 - s), (depth * u / (b * s)).min(4.0))
}

fn build_tiles(doc: &Document, s: f32, depth: f32) -> Vec<Tile> {
    let mut out = Vec::with_capacity(doc.tessera_count());
    let texture_of = doc.texture_of();
    for row in &doc.rows {
        for (i, t) in row.tesserae.iter().enumerate() {
            if t.poly.len() < 3 {
                continue;
            }
            let base = row.color_of(t);
            let metal = base.finish().map_or(0, |f| f as u8 + 1);
            let mat = texture_of.get(base);
            let m = &surface_params(mat, metal);
            let (dark, light) = crate::texture::tones(base, mat);
            let lin = |c: Rgb| [srgb_to_linear(c.0), srgb_to_linear(c.1), srgb_to_linear(c.2)];
            let tilt = m.tilt_deg.to_radians().tan();
            let seed = mix64(row.id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (i as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ 0x1234_5678);
            let mut rng = Rng::new(seed);
            let pts: Vec<(f32, f32)> = t.poly.iter().map(|p| (p.x * s, p.y * s)).collect();
            let n = pts.len();
            let mut edges = Vec::with_capacity(n);
            for k in 0..n {
                let (ax, ay) = pts[k];
                let (bx, by) = pts[(k + 1) % n];
                let (dx, dy) = (bx - ax, by - ay);
                let l2 = dx * dx + dy * dy;
                edges.push((ax, ay, dx, dy, if l2 > 1e-12 { 1.0 / l2 } else { 0.0 }));
            }
            let c = crate::geom::centroid(&t.poly);
            let area = crate::geom::area(&t.poly).max(0.01);
            // Small pieces get a narrower edge rounding.
            let bevel = m.bevel.min(area.sqrt() * 0.22);
            // Colour: the design colour with a slight per-piece variation of brightness and warmth.
            let mut col = [srgb_to_linear(base.0), srgb_to_linear(base.1), srgb_to_linear(base.2)];
            let bright = 1.0 + m.color_var * rng.sym();
            let warm = m.color_var * 0.35 * rng.sym();
            col[0] *= bright * (1.0 + warm);
            col[1] *= bright;
            col[2] *= bright * (1.0 - warm);
            // The pattern darkens and lightens parts of the face: the ground between is set so the
            // whole piece still averages its design colour.
            if metal == 0 {
                let (md, ml) = crate::texture::means(mat);
                let (dl, ll) = (lin(dark), lin(light));
                for c in 0..3 {
                    // After `alb += (dark - alb)·d` then `alb += (light - alb)·l` on average.
                    let rest = (1.0 - md) * (1.0 - ml);
                    col[c] = ((col[c] - dl[c] * md * (1.0 - ml) - ll[c] * ml) / rest.max(0.5)).max(0.0);
                }
            }
            // Hand-set: each piece a little tilted and higher or lower.
            let ang = rng.f() * std::f32::consts::TAU;
            let mag = tilt * rng.f().sqrt();
            let ys: Vec<f32> = pts.iter().map(|p| p.1).collect();
            let y0 = ys.iter().cloned().fold(f32::MAX, f32::min).floor() as i32;
            let y1 = ys.iter().cloned().fold(f32::MIN, f32::max).ceil() as i32;
            out.push(Tile {
                pts,
                edges,
                col,
                metal,
                mat: mat as u8,
                frame: crate::texture::Frame::of(row.id, i),
                dark: lin(dark),
                light: lin(light),
                h0: depth + m.height_var * 0.5 * rng.sym(),
                gx: mag * ang.cos(),
                gy: mag * ang.sin(),
                cx: c.x * s,
                cy: c.y * s,
                ox: rng.f() * 1000.0,
                oy: rng.f() * 1000.0,
                seed: (seed >> 32) as u32,
                bevel,
                y0,
                y1,
            });
        }
    }
    out
}

// ----------------------------------------------------------------------------------------
// Tilt: the board turned in the hands while the light stays where it is in the room.

/// Orientation of the board in the room. Pitch turns it about its horizontal axis (positive =
/// the face turns downwards: the top edge comes towards the viewer), yaw about its vertical axis
/// (positive = the face turns to the right: the left edge comes towards the viewer).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tilt {
    pub pitch_deg: f32,
    pub yaw_deg: f32,
}

impl Tilt {
    /// Largest tilt either way (degrees).
    pub const MAX_DEG: f32 = 55.0;

    pub fn new(pitch_deg: f32, yaw_deg: f32) -> Tilt {
        Tilt { pitch_deg: pitch_deg.clamp(-Self::MAX_DEG, Self::MAX_DEG), yaw_deg: yaw_deg.clamp(-Self::MAX_DEG, Self::MAX_DEG) }
    }

    pub fn is_flat(&self) -> bool {
        self.pitch_deg.abs() < 0.01 && self.yaw_deg.abs() < 0.01
    }

    pub fn fingerprint(&self) -> u64 {
        let mut h = Fnv::new();
        h.u32(self.pitch_deg.to_bits());
        h.u32(self.yaw_deg.to_bits());
        h.0
    }

    fn sin_cos(&self) -> (f32, f32, f32, f32) {
        let (sp, cp) = self.pitch_deg.to_radians().sin_cos();
        let (sy, cy) = self.yaw_deg.to_radians().sin_cos();
        (sp, cp, sy, cy)
    }

    /// A vector on the board (x right, y down, z out of the face) → the room (x right, y down,
    /// z towards the viewer).
    pub fn to_world(&self, v: [f32; 3]) -> [f32; 3] {
        let (sp, cp, sy, cy) = self.sin_cos();
        // Pitch about x: (0, 0, 1) → (0, sin, cos).
        let (x, y, z) = (v[0], v[1] * cp + v[2] * sp, -v[1] * sp + v[2] * cp);
        // Yaw about y: (0, 0, 1) → (sin, 0, cos).
        [x * cy + z * sy, y, -x * sy + z * cy]
    }

    /// A vector in the room → on the board (inverse of `to_world`).
    pub fn to_local(&self, v: [f32; 3]) -> [f32; 3] {
        let (sp, cp, sy, cy) = self.sin_cos();
        let (x, y, z) = (v[0] * cy - v[2] * sy, v[1], v[0] * sy + v[2] * cy);
        [x, y * cp - z * sp, y * sp + z * cp]
    }
}

// ----------------------------------------------------------------------------------------
// Geometry buffer: everything about the surface that does not depend on the light.

/// Slopes are stored as i16 in 1/2048 (range ±16), linear albedo as u16 in 1/32768 (range 0..2).
const SLOPE_Q: f32 = 2048.0;
const ALB_Q: f32 = 32768.0;

#[inline]
fn q_slope(v: f32) -> i16 {
    (v * SLOPE_Q).round().clamp(-32767.0, 32767.0) as i16
}

#[inline]
fn q_u8(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// One pixel of the geometry buffer (20 bytes): the tile face and, where needed (grout and the
/// anti-aliased tile border), the grout under it.
#[derive(Clone, Copy, Default)]
struct GPix {
    /// Tile face: slope (mm per mm), linear albedo (with the dirt in pits), ambient occlusion,
    /// dirt (dims the highlight too) and coverage (0 = grout, 255 = all tile).
    tgx: i16,
    tgy: i16,
    alb: [u16; 3],
    tao: u8,
    dirt: u8,
    alpha: u8,
    /// Grout: slope, sand noise (−127..127) and ambient occlusion of the joint.
    gnv: i8,
    ggx: i16,
    ggy: i16,
    gao: u8,
    /// See `Tile::metal` and `Tile::mat`.
    metal: u8,
    mat: u8,
}

/// The surface of the rendered board, computed once per design / material / resolution; the
/// light (and the tilt of the board) is applied by `shade`, which is much faster.
pub struct GBuffer {
    pub w: usize,
    pub h: usize,
    pub px_per_mm: f32,
    /// Height map (mm, grout = 0) for the cast shadows.
    hm: Vec<f32>,
    hmax: f32,
    px: Vec<GPix>,
}

/// Fingerprint of the settings the geometry buffer depends on (the grout depth; the materials
/// belong to the document).
pub fn geometry_fingerprint(st: &RenderSettings) -> u64 {
    let mut h = Fnv::new();
    h.u32(st.grout_depth_mm.to_bits());
    h.0
}

/// Build the geometry of the board: `px_per_mm` pixels per millimetre.
pub fn build_gbuffer(doc: &Document, px_per_mm: f32, st: &RenderSettings) -> GBuffer {
    let s = px_per_mm.max(0.05);
    let w = (doc.width_mm * s).round().max(1.0) as usize;
    let h = (doc.height_mm * s).round().max(1.0) as usize;
    let depth = st.grout_depth_mm.max(0.0);
    let tiles = build_tiles(doc, s, depth);

    // Bucket the tiles by band of rows.
    const BAND: usize = 16;
    let nb = h.div_ceil(BAND);
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); nb];
    for (i, t) in tiles.iter().enumerate() {
        let b0 = (t.y0.max(0) as usize / BAND).min(nb - 1);
        let b1 = (t.y1.max(0) as usize / BAND).min(nb - 1);
        for b in &mut buckets[b0..=b1] {
            b.push(i as u32);
        }
    }

    // Pass 1: tile id map and height map (mm). Grout is at height 0.
    let mut ids = vec![0u32; w * h];
    let mut hm = vec![0f32; w * h];
    par_bands2(&mut ids, &mut hm, w, BAND, |y0, ids, hm| {
        let rows = ids.len() / w;
        let mut xs: Vec<f32> = Vec::with_capacity(16);
        for &ti in &buckets[y0 / BAND] {
            let t = &tiles[ti as usize];
            let ya = (t.y0.max(y0 as i32)) as usize;
            let yb = (t.y1.min((y0 + rows) as i32 - 1)).max(-1);
            if yb < ya as i32 {
                continue;
            }
            let n = t.pts.len();
            for y in ya..=yb as usize {
                let sy = y as f32 + 0.5;
                xs.clear();
                for k in 0..n {
                    let a = t.pts[k];
                    let b = t.pts[(k + 1) % n];
                    if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                        xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                for pair in xs.chunks(2) {
                    if pair.len() < 2 {
                        break;
                    }
                    let xa = (pair[0] - 0.5).ceil().max(0.0) as i64;
                    let xb = ((pair[1] - 0.5).floor() as i64).min(w as i64 - 1);
                    for x in xa..=xb {
                        let px = x as f32 + 0.5;
                        let (d, _, _) = t.nearest(px, sy);
                        let (drop, _) = bevel_profile(d / s, t.bevel);
                        let i = (y - y0) * w + x as usize;
                        ids[i] = ti + 1;
                        hm[i] = t.h0 + (t.gx * (px - t.cx) + t.gy * (sy - t.cy)) / s - drop;
                    }
                }
            }
        }
    });

    // Coverage of tiles, blurred: a small blur shapes the grout meniscus, a wide one gives the
    // ambient occlusion of the joints (narrow, deep joints get less light).
    let cov: Vec<u8> = ids.iter().map(|&i| if i != 0 { 255 } else { 0 }).collect();
    let near = blur_u8(&cov, w, h, ((0.35 * s).round() as usize).max(1));
    let wide = blur_u8(&cov, w, h, ((depth.max(0.4) * 1.1 * s).round() as usize).max(1));
    drop(cov);
    let men = 0.3 * depth;
    for (i, hv) in hm.iter_mut().enumerate() {
        if ids[i] == 0 {
            *hv = men * (near[i] as f32 / 255.0);
        }
    }
    let hmax = hm.iter().cloned().fold(0.0f32, f32::max);

    // Surface details smaller than ~1.5 px only flicker: keep them at least that big.
    let surface = |m: MaterialParams| {
        let noise_scale = m.noise_scale.max(2.0 / s);
        let fine_scale = m.fine_scale.max(1.6 / s);
        let fine_amp = m.fine_amp * (m.fine_scale / fine_scale).min(1.0).max(0.4);
        (m, noise_scale, fine_scale, fine_amp)
    };
    // By material and finish: index mat * 4 + metal.
    let surfaces: Vec<_> = Material::ALL.into_iter().flat_map(|mat| (0..4u8).map(move |k| surface(surface_params(mat, k)))).collect();
    let relief_depth: Vec<f32> = Material::ALL.into_iter().map(crate::texture::relief_depth_mm).collect();
    let sand_scale = 0.25f32.max(2.0 / s);
    let ids = &ids;

    // Pass 2: slopes, albedo and occlusion of every pixel.
    let mut px = vec![GPix::default(); w * h];
    par_bands(&mut px, w, BAND, |y0, band| {
        let rows = band.len() / w;
        for ry in 0..rows {
            let y = y0 + ry;
            let py = y as f32 + 0.5;
            for x in 0..w {
                let i = y * w + x;
                let px = x as f32 + 0.5;
                let (mx, my) = (px / s, py / s);
                let o = &mut band[ry * w + x];
                // The grout (also needed under the anti-aliased tile border).
                let grout = |o: &mut GPix| {
                    let gl = |xx: usize, yy: usize| near[yy.min(h - 1) * w + xx.min(w - 1)] as f32 / 255.0;
                    let dx = (gl(x + 1, y) - gl(x.saturating_sub(1), y)) * 0.5 * s * men;
                    let dy = (gl(x, y + 1) - gl(x, y.saturating_sub(1))) * 0.5 * s * men;
                    let (nv, nx, ny) = fbm2(mx / sand_scale + 31.0, my / sand_scale - 7.0, 99);
                    o.ggx = q_slope(dx + nx * 0.012 / sand_scale);
                    o.ggy = q_slope(dy + ny * 0.012 / sand_scale);
                    o.gnv = (nv * 127.0).round().clamp(-127.0, 127.0) as i8;
                    let c = wide[i] as f32 / 255.0;
                    o.gao = q_u8((1.0 - 0.75 * c * c.sqrt()).max(0.15));
                };
                let id = ids[i];
                if id == 0 {
                    grout(o);
                    continue;
                }
                let t = &tiles[(id - 1) as usize];
                let (m, noise_scale, fine_scale, fine_amp) = surfaces[t.mat as usize * 4 + t.metal as usize];
                o.metal = t.metal;
                o.mat = t.mat;
                let (d, qx, qy) = t.nearest(px, py);
                let dmm = d / s;
                let (_, slope) = bevel_profile(dmm, t.bevel);
                let (mut ux, mut uy) = (px - qx, py - qy);
                let ul = (ux * ux + uy * uy).sqrt();
                if ul > 1e-4 {
                    ux /= ul;
                    uy /= ul;
                } else {
                    let (cx, cy) = (t.cx - px, t.cy - py);
                    let cl = (cx * cx + cy * cy).sqrt().max(1e-4);
                    ux = cx / cl;
                    uy = cy / cl;
                }
                let mut gx = t.gx + slope * ux;
                let mut gy = t.gy + slope * uy;
                if t.metal > 0 {
                    let dome = DOME[t.metal as usize];
                    gx += dome * (px - t.cx) / s;
                    gy += dome * (py - t.cy) / s;
                }
                // Waviness and grain of the face.
                let (_, nx, ny) = fbm2(mx / noise_scale + t.ox, my / noise_scale + t.oy, t.seed);
                gx += nx * m.noise_amp / noise_scale;
                gy += ny * m.noise_amp / noise_scale;
                let (fv, fx, fy) = vnoise(mx / fine_scale + t.oy, my / fine_scale + t.ox, t.seed ^ 0x77);
                gx += fx * fine_amp / fine_scale;
                gy += fy * fine_amp / fine_scale;
                let mut alb = t.col;
                let mut dirt = 1.0;
                if m.pits > 0.0 {
                    let ps = 1.4f32.max(7.0 / s);
                    let (pit, dx, dy) = pit(mx / ps + t.ox, my / ps + t.oy, t.seed ^ 0x3c3);
                    if pit > 0.0 {
                        // A pit: the surface dips in (normals point inwards) and holds a little dirt.
                        gx += m.pits * dx / ps;
                        gy += m.pits * dy / ps;
                        dirt = 1.0 - 0.3 * pit;
                    }
                }
                // Mottling inside the piece.
                if m.in_tile_var > 0.0 {
                    let (mv, _, _) = vnoise(mx / 3.5 + t.ox * 0.5, my / 3.5 + t.oy * 0.5, t.seed ^ 0x1f);
                    let f = 1.0 + m.in_tile_var * (mv + 0.4 * fv);
                    alb = [alb[0] * f, alb[1] * f, alb[2] * f];
                }
                // The pattern of the material: veins, grain, bands and pores, bubbles, flecks.
                if t.metal == 0 {
                    let mat = Material::ALL[t.mat as usize];
                    let depth = relief_depth[t.mat as usize];
                    let d = crate::texture::sample(mat, &t.frame, (px - t.cx) / s, (py - t.cy) / s, depth > 0.0);
                    for c in 0..3 {
                        alb[c] += (t.dark[c] - alb[c]) * d.dark;
                        alb[c] += (t.light[c] - alb[c]) * d.light;
                    }
                    if depth > 0.0 {
                        gx += d.rx * depth;
                        gy += d.ry * depth;
                        // Deep pores hold shadow and a little dust.
                        if d.relief < 0.4 {
                            dirt *= 1.0 - (0.4 - d.relief) * 0.9;
                        }
                    }
                }
                o.tgx = q_slope(gx);
                o.tgy = q_slope(gy);
                for c in 0..3 {
                    o.alb[c] = (alb[c] * dirt * ALB_Q).round().clamp(0.0, 65535.0) as u16;
                }
                // Edge pixels see a bit less of the room.
                o.tao = q_u8(1.0 - 0.25 * (1.0 - (dmm / t.bevel.max(0.05)).min(1.0)));
                o.dirt = q_u8(dirt);
                // Anti-aliased outline: blend with the grout over the last pixel.
                let a = if d < 1.0 { (d + 0.5).min(1.0) } else { 1.0 };
                o.alpha = q_u8(a).max(1);
                if a < 1.0 {
                    grout(o);
                }
            }
        }
    });
    GBuffer { w, h, px_per_mm: s, hm, hmax, px }
}

// ----------------------------------------------------------------------------------------
// Shading

/// The grout: no highlight.
const MATTE: MaterialParams = MaterialParams {
    spec_sharp: 0.0,
    shin_sharp: 1.0,
    spec_broad: 0.0,
    shin_broad: 1.0,
    env: 0.0,
    noise_amp: 0.0,
    noise_scale: 1.0,
    fine_amp: 0.0,
    fine_scale: 1.0,
    pits: 0.0,
    bevel: 0.0,
    tilt_deg: 0.0,
    height_var: 0.0,
    color_var: 0.0,
    in_tile_var: 0.0,
};

/// Light the geometry: the light from `st` stays fixed in the room, the board is turned by
/// `tilt` (seen from straight in front, so a flat board is lit exactly as before).
pub fn shade(g: &GBuffer, grout_rgb: Rgb, st: &RenderSettings, tilt: Tilt) -> image::RgbaImage {
    let (w, h, s) = (g.w, g.h, g.px_per_mm);
    let mats: Vec<MaterialParams> = Material::ALL.into_iter().map(Material::params).collect();
    let tilted = !tilt.is_flat();
    // Light and viewer in the coordinates of the (turned) board.
    let lw = st.light_dir();
    let l = tilt.to_local(lw);
    let v = tilt.to_local([0.0, 0.0, 1.0]);
    let lxy = (l[0] * l[0] + l[1] * l[1]).sqrt();
    let tan_el = l[2] / lxy.max(1e-4);
    let (ldx, ldy) = if lxy > 1e-5 { (l[0] / lxy, l[1] / lxy) } else { (0.0, 0.0) };
    let hv = {
        let hh = [l[0] + v[0], l[1] + v[1], l[2] + v[2]];
        let n = (hh[0] * hh[0] + hh[1] * hh[1] + hh[2] * hh[2]).sqrt().max(1e-6);
        [hh[0] / n, hh[1] / n, hh[2] / n]
    };
    let inten = st.intensity.max(0.0);
    let amb = st.ambient.max(0.0);
    // Exposure (fixed by the light in the room, not by the tilt): a flat face under the normal
    // light keeps its design colour, so turning the board towards the light makes it brighter.
    let k = 1.0 / (amb + lw[2].max(0.05)).max(0.05);
    let beta = 0.02 + 0.18 * st.softness.clamp(0.0, 1.0);
    let step = (s * 0.2).max(1.0);
    let grout = [srgb_to_linear(grout_rgb.0), srgb_to_linear(grout_rgb.1), srgb_to_linear(grout_rgb.2)];
    let lut = ToSrgb::new();
    let hm = &g.hm;
    let hmax = g.hmax;
    // Longest shadow followed (mm): only reached when the board is turned almost edge-on to the light.
    const MAX_MARCH_MM: f32 = 24.0;

    // Soft shadow by marching the height map towards the light.
    let shadow = |x: f32, y: f32, h0: f32| -> f32 {
        if l[2] > 0.999 {
            return 1.0;
        }
        if l[2] <= 0.0 {
            // The light is behind the face.
            return 0.0;
        }
        let mut sh = 1.0f32;
        let mut t = step;
        loop {
            let tm = t / s;
            let ray = h0 + tm * tan_el;
            // Above everything (with the penumbra), or so far that the light grazes the board.
            if ray - beta * tm * 0.5 > hmax || tm > MAX_MARCH_MM {
                break;
            }
            let sx = x + ldx * t;
            let sy = y + ldy * t;
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                break;
            }
            let hs = hm[sy as usize * w + sx as usize];
            let v = 0.5 - (hs - ray) / (beta * tm + 0.04);
            if v < sh {
                sh = v.max(0.0);
                if sh <= 0.0 {
                    return 0.0;
                }
            }
            // Far out the penumbra is wide: samples half its width apart are enough.
            t += step.max(0.5 * beta * t);
        }
        sh
    };

    // Shade a surface point with normal from the slope (gx, gy) in mm per mm.
    let light = |gx: f32, gy: f32, sh: f32, ao: f32, m: &MaterialParams| -> [f32; 2] {
        let gloss = m.spec_broad > 0.0 || m.spec_sharp > 0.0;
        let inv = 1.0 / (gx * gx + gy * gy + 1.0).sqrt();
        let n = [-gx * inv, -gy * inv, inv];
        let ndl = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).max(0.0);
        let diffuse = (amb * (0.7 + 0.3 * n[2]) * ao + inten * ndl * sh) * k;
        if !gloss {
            return [diffuse, 0.0];
        }
        let ndh = (n[0] * hv[0] + n[1] * hv[1] + n[2] * hv[2]).max(0.0);
        let mut spec = 0.0;
        if m.spec_sharp > 0.0 {
            spec += m.spec_sharp * ndh.powf(m.shin_sharp) * (m.shin_sharp + 8.0) / 64.0;
        }
        spec += m.spec_broad * ndh.powf(m.shin_broad);
        spec *= inten * sh * k * ndl.min(0.3) / 0.3;
        // Room reflection on steep faces (Fresnel, without the head-on part so flat faces keep
        // their colour).
        if m.env > 0.0 {
            let ndv = (n[0] * v[0] + n[1] * v[1] + n[2] * v[2]).clamp(0.0, 1.0);
            let f = (1.0 - ndv).powi(5) * 0.96 + (1.0 - ndv) * 0.1;
            let r = [2.0 * ndv * n[0] - v[0], 2.0 * ndv * n[1] - v[1], 2.0 * ndv * n[2] - v[2]];
            let rl = (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).max(0.0);
            spec += m.env * f * (amb * 0.8 + inten * 0.9 * rl * rl * rl * sh) * k;
        }
        [diffuse, spec]
    };

    // Gold, silver and mirror reflect a room: bright on the side of the light, dark on the other,
    // with two lamps near the viewer, so that some pieces flash even on a flat board.
    let (ax, ay) = {
        let d = (lw[0] * lw[0] + lw[1] * lw[1]).sqrt();
        if d > 1e-3 { (lw[0] / d, lw[1] / d) } else { (0.0, -1.0) }
    };
    let eye = 2.4 * ((w * w + h * h) as f32).sqrt();
    let smooth = |e0: f32, e1: f32, x: f32| {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let metal = |gx: f32, gy: f32, sh: f32, ao: f32, kind: u8, px: f32, py: f32| -> f32 {
        let inv = 1.0 / (gx * gx + gy * gy + 1.0).sqrt();
        let n = [-gx * inv, -gy * inv, inv];
        // The eye is at a finite distance, so the reflection changes across the board.
        let e = [v[0] + (w as f32 * 0.5 - px) / eye, v[1] + (h as f32 * 0.5 - py) / eye, v[2]];
        let el = 1.0 / (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
        let e = [e[0] * el, e[1] * el, e[2] * el];
        let nde = n[0] * e[0] + n[1] * e[1] + n[2] * e[2];
        let r = tilt.to_world([2.0 * nde * n[0] - e[0], 2.0 * nde * n[1] - e[1], 2.0 * nde * n[2] - e[2]]);
        // Towards the light, and across it.
        let (u, c) = (r[0] * ax + r[1] * ay, -r[0] * ay + r[1] * ax);
        let mirror = kind == 3;
        let edge = if mirror { 0.02 } else { 0.07 };
        // A lamp with a soft rim: position, half size, brightness.
        let lamp = |u0: f32, c0: f32, hu: f32, hc: f32, b: f32| {
            let f = |x: f32, half: f32| 1.0 - smooth(half - edge, half + edge, x.abs());
            b * f(u - u0, hu) * f(c - c0, hc)
        };
        let room = if mirror { 0.22 + 0.9 * smooth(-0.22, 0.26, u) } else { 0.38 + 0.85 * smooth(-0.3, 0.3, u) };
        let rl = (r[0] * lw[0] + r[1] * lw[1] + r[2] * lw[2]).max(0.0);
        let lamps = lamp(0.22, 0.05, 0.085, 0.16, 2.6) + lamp(-0.16, -0.2, 0.05, 0.09, 1.5) + 4.0 * rl.powi(40)
            // Further lamps and windows around the room, met when the board is turned.
            + lamp(-0.42, 0.12, 0.06, 0.13, 1.8) + lamp(-0.72, -0.15, 0.06, 0.2, 1.6) + lamp(0.1, 0.5, 0.12, 0.05, 1.8) + lamp(0.05, -0.55, 0.12, 0.06, 1.8);
        let level = (amb + inten * lw[2].max(0.05)) * k;
        level * (0.7 + 0.3 * ao) * (room + lamps) * (0.45 + 0.55 * sh)
    };

    const BAND: usize = 16;
    let mut out = vec![[0u8; 4]; w * h];
    // How far the highlights of the special tiles are brighter than the screen can show.
    let mut glow = vec![0u8; w * h];
    par_bands2(&mut out, &mut glow, w, BAND, |y0, band, glow| {
        let rows = band.len() / w;
        for ry in 0..rows {
            let y = y0 + ry;
            let py = y as f32 + 0.5;
            for x in 0..w {
                let i = y * w + x;
                let px = x as f32 + 0.5;
                let p = &g.px[i];
                let grout_px = |with_shadow: bool| -> [f32; 3] {
                    let ao = p.gao as f32 / 255.0;
                    let sh = if with_shadow { shadow(px, py, hm[i]) } else { 0.6 };
                    let lt = light(p.ggx as f32 / SLOPE_Q, p.ggy as f32 / SLOPE_Q, sh * (0.55 + 0.45 * ao), ao, &MATTE);
                    let a = (1.0 + 0.09 * (p.gnv as f32 / 127.0)) * lt[0];
                    [grout[0] * a, grout[1] * a, grout[2] * a]
                };
                let rgb = if p.alpha == 0 {
                    grout_px(true)
                } else {
                    let sh = shadow(px, py, hm[i]);
                    let lt = if p.metal > 0 {
                        [metal(p.tgx as f32 / SLOPE_Q, p.tgy as f32 / SLOPE_Q, sh, p.tao as f32 / 255.0, p.metal, px, py), 0.0]
                    } else {
                        light(p.tgx as f32 / SLOPE_Q, p.tgy as f32 / SLOPE_Q, sh, p.tao as f32 / 255.0, &mats[p.mat as usize])
                    };
                    let sp = lt[1] * (p.dirt as f32 / 255.0);
                    // Tilted towards the mirror angle, every flat top reflects the light at once.
                    // A soft knee holds that flash back so the tiles keep their colour; faint
                    // sheens stay as they are and the flat picture is unchanged.
                    const KNEE: f32 = 0.12;
                    let sp = if tilted && sp > KNEE { KNEE + (sp - KNEE) / (1.0 + (sp - KNEE) * 8.0) } else { sp };
                    let mut c = [
                        p.alb[0] as f32 / ALB_Q * lt[0] + sp,
                        p.alb[1] as f32 / ALB_Q * lt[0] + sp,
                        p.alb[2] as f32 / ALB_Q * lt[0] + sp,
                    ];
                    if p.metal > 0 {
                        // Too bright for the screen: the highlight turns white and glows.
                        let over = (c[0].max(c[1]).max(c[2]) - 0.9).max(0.0);
                        for ch in &mut c {
                            *ch += over * 0.55;
                        }
                        glow[ry * w + x] = q_u8(over * 0.5);
                    }
                    if p.alpha < 255 {
                        let a = p.alpha as f32 / 255.0;
                        let gp = grout_px(false);
                        for ch in 0..3 {
                            c[ch] = c[ch] * a + gp[ch] * (1.0 - a);
                        }
                    }
                    c
                };
                let o = &mut band[ry * w + x];
                o[0] = lut.get(rgb[0]);
                o[1] = lut.get(rgb[1]);
                o[2] = lut.get(rgb[2]);
                o[3] = 255;
            }
        }
    });
    if glow.iter().any(|g| *g > 0) {
        let near = blur_u8(&glow, w, h, ((0.5 * s).round() as usize).max(1));
        let wide = blur_u8(&glow, w, h, ((1.8 * s).round() as usize).max(2));
        let (near, wide) = (&near, &wide);
        par_bands(&mut out, w, BAND, |y0, band| {
            for (i, o) in band.iter_mut().enumerate() {
                let j = y0 * w + i;
                let g = near[j] as f32 * 0.35 + wide[j] as f32 * 0.6;
                if g >= 0.5 {
                    // Slightly warm, like lamp light.
                    for (ch, tint) in [1.0, 0.95, 0.85].into_iter().enumerate() {
                        o[ch] = (255.0 - (255.0 - o[ch] as f32) * (1.0 - g * tint / 255.0).max(0.0)).round() as u8;
                    }
                }
            }
        });
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out.into_flattened()).expect("buffer size")
}

/// Render the document as a lit relief, lying flat: `px_per_mm` pixels per millimetre.
pub fn render_realistic(doc: &Document, px_per_mm: f32, st: &RenderSettings) -> image::RgbaImage {
    render_realistic_tilted(doc, px_per_mm, st, Tilt::default())
}

/// Render the document turned by `tilt` (the picture stays the board's own rectangle; the
/// perspective is applied when it is drawn).
pub fn render_realistic_tilted(doc: &Document, px_per_mm: f32, st: &RenderSettings, tilt: Tilt) -> image::RgbaImage {
    let g = build_gbuffer(doc, px_per_mm, st);
    shade(&g, st.grout_color.unwrap_or(doc.grout), st, tilt)
}
