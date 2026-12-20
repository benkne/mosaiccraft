//! Frozen copy of the renderer before the tilt / G-buffer restructuring (2026-12-20), used only
//! by the tests as the reference that the flat (untilted) picture must still match.

#![allow(dead_code)]
use super::engine::{MaterialParams, RenderSettings};
use crate::model::*;
use std::sync::Mutex;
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

fn build_tiles(doc: &Document, s: f32, m: &MaterialParams, depth: f32) -> Vec<Tile> {
    let mut out = Vec::with_capacity(doc.tessera_count());
    let tilt = m.tilt_deg.to_radians().tan();
    for row in &doc.rows {
        for (i, t) in row.tesserae.iter().enumerate() {
            if t.poly.len() < 3 {
                continue;
            }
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
            let base = row.color_of(t);
            let mut col = [srgb_to_linear(base.0), srgb_to_linear(base.1), srgb_to_linear(base.2)];
            let bright = 1.0 + m.color_var * rng.sym();
            let warm = m.color_var * 0.35 * rng.sym();
            col[0] *= bright * (1.0 + warm);
            col[1] *= bright;
            col[2] *= bright * (1.0 - warm);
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
// The renderer

/// Render the document as a lit relief: `px_per_mm` pixels per millimetre.
pub fn render_realistic(doc: &Document, px_per_mm: f32, st: &RenderSettings) -> image::RgbaImage {
    let s = px_per_mm.max(0.05);
    let w = (doc.width_mm * s).round().max(1.0) as usize;
    let h = (doc.height_mm * s).round().max(1.0) as usize;
    let m = st.material.params();
    let depth = st.grout_depth_mm.max(0.0);
    let tiles = build_tiles(doc, s, &m, depth);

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

    // Lighting constants.
    let l = st.light_dir();
    let tan_el = l[2] / (l[0] * l[0] + l[1] * l[1]).sqrt().max(1e-4);
    let (ldx, ldy) = {
        let n = (l[0] * l[0] + l[1] * l[1]).sqrt();
        if n > 1e-5 {
            (l[0] / n, l[1] / n)
        } else {
            (0.0, 0.0)
        }
    };
    let hv = {
        let v = [l[0], l[1], l[2] + 1.0];
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let inten = st.intensity.max(0.0);
    let amb = st.ambient.max(0.0);
    // Exposure: a flat face under the normal light keeps its design colour.
    let k = 1.0 / (amb + l[2].max(0.05)).max(0.05);
    let beta = 0.02 + 0.18 * st.softness.clamp(0.0, 1.0);
    let step = (s * 0.2).max(1.0);
    let g = st.grout_color.unwrap_or(doc.grout);
    let grout = [srgb_to_linear(g.0), srgb_to_linear(g.1), srgb_to_linear(g.2)];
    let lut = ToSrgb::new();
    // Surface details smaller than ~1.5 px only flicker: keep them at least that big.
    let noise_scale = m.noise_scale.max(2.0 / s);
    let fine_scale = m.fine_scale.max(1.6 / s);
    let fine_amp = m.fine_amp * (m.fine_scale / fine_scale).min(1.0).max(0.4);
    let sand_scale = 0.25f32.max(2.0 / s);
    let hm = &hm;
    let ids = &ids;

    // Soft shadow by marching the height map towards the light.
    let shadow = |x: f32, y: f32, h0: f32| -> f32 {
        if l[2] > 0.999 {
            return 1.0;
        }
        let mut sh = 1.0f32;
        let mut t = step;
        loop {
            let tm = t / s;
            let ray = h0 + tm * tan_el;
            if ray - beta * tm * 0.5 > hmax {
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
            t += step;
        }
        sh
    };

    // Shade a surface point with normal from the slope (gx, gy) in mm per mm.
    let light = |gx: f32, gy: f32, sh: f32, ao: f32, gloss: bool| -> ([f32; 2], f32) {
        let inv = 1.0 / (gx * gx + gy * gy + 1.0).sqrt();
        let n = [-gx * inv, -gy * inv, inv];
        let ndl = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).max(0.0);
        let diffuse = (amb * (0.7 + 0.3 * n[2]) * ao + inten * ndl * sh) * k;
        if !gloss {
            return ([diffuse, 0.0], n[2]);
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
            let f = (1.0 - n[2]).powi(5) * 0.96 + (1.0 - n[2]) * 0.1;
            let r = [2.0 * n[2] * n[0], 2.0 * n[2] * n[1], 2.0 * n[2] * n[2] - 1.0];
            let rl = (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).max(0.0);
            spec += m.env * f * (amb * 0.8 + inten * 0.9 * rl * rl * rl * sh) * k;
        }
        ([diffuse, spec], n[2])
    };

    let mut out = vec![0u8; w * h * 4];
    par_bands(&mut out, w * 4, BAND, |y0, band| {
        let rows = band.len() / (w * 4);
        for ry in 0..rows {
            let y = y0 + ry;
            let py = y as f32 + 0.5;
            for x in 0..w {
                let i = y * w + x;
                let px = x as f32 + 0.5;
                let (mx, my) = (px / s, py / s);
                // Grout shading (also needed for the anti-aliased tile border).
                let grout_px = |with_shadow: bool| -> [f32; 3] {
                    let gl = |xx: usize, yy: usize| near[yy.min(h - 1) * w + xx.min(w - 1)] as f32 / 255.0;
                    let dx = (gl(x + 1, y) - gl(x.saturating_sub(1), y)) * 0.5 * s * men;
                    let dy = (gl(x, y + 1) - gl(x, y.saturating_sub(1))) * 0.5 * s * men;
                    let (nv, nx, ny) = fbm2(mx / sand_scale + 31.0, my / sand_scale - 7.0, 99);
                    let gx = dx + nx * 0.012 / sand_scale;
                    let gy = dy + ny * 0.012 / sand_scale;
                    let c = wide[i] as f32 / 255.0;
                    let ao = (1.0 - 0.75 * c * c.sqrt()).max(0.15);
                    let sh = if with_shadow { shadow(px, py, hm[i]) } else { 0.6 };
                    let (lt, _) = light(gx, gy, sh * (0.55 + 0.45 * ao), ao, false);
                    let a = 1.0 + 0.09 * nv;
                    [grout[0] * a * lt[0], grout[1] * a * lt[0], grout[2] * a * lt[0]]
                };
                let id = ids[i];
                let rgb = if id == 0 {
                    grout_px(true)
                } else {
                    let t = &tiles[(id - 1) as usize];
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
                    let sh = shadow(px, py, hm[i]);
                    // Edge pixels see a bit less of the room.
                    let ao = 1.0 - 0.25 * (1.0 - (dmm / t.bevel.max(0.05)).min(1.0));
                    let (lt, _) = light(gx, gy, sh, ao, m.spec_broad > 0.0 || m.spec_sharp > 0.0);
                    let mut c = [
                        alb[0] * lt[0] * dirt + lt[1] * dirt,
                        alb[1] * lt[0] * dirt + lt[1] * dirt,
                        alb[2] * lt[0] * dirt + lt[1] * dirt,
                    ];
                    // Anti-aliased outline: blend with the grout over the last pixel.
                    if d < 1.0 {
                        let a = (d + 0.5).min(1.0);
                        let gp = grout_px(false);
                        for ch in 0..3 {
                            c[ch] = c[ch] * a + gp[ch] * (1.0 - a);
                        }
                    }
                    c
                };
                let o = &mut band[(ry * w + x) * 4..(ry * w + x) * 4 + 4];
                o[0] = lut.get(rgb[0]);
                o[1] = lut.get(rgb[1]);
                o[2] = lut.get(rgb[2]);
                o[3] = 255;
            }
        }
    });
    image::RgbaImage::from_raw(w as u32, h as u32, out).expect("buffer size")
}
