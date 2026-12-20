//! "Follow the picture": an edges-first fill that works the way a mosaicist works from a cartoon.
//!
//! It follows the published work on digital mosaics:
//! - Hausner, "Simulating Decorative Mosaics" (SIGGRAPH 2001): tiles follow a direction field set
//!   by the feature edges of the picture.
//! - Elber & Wolberg, "Rendering Traditional Mosaics" (The Visual Computer, 2003): rows are offset
//!   curves of the feature curves, gaps are filled afterwards.
//! - Di Blasi & Gallo, "Artificial Mosaics" (The Visual Computer, 2005): edges, a distance
//!   transform, its level lines as chains of tiles, and tiles cut where the chains meet.
//! - Battiato, Di Blasi, Farinella & Gallo, "Digital Mosaic Frameworks – An Overview"
//!   (Computer Graphics Forum, 2007).
//!
//! Steps: read the photo on a fine grid, simplify it to a few colour areas, find the borders
//! between them (thin dark or light lines become one row laid along their middle), measure the
//! distance to the nearest border everywhere and take the level lines of that distance as rows:
//! the first rows hug each edge, the rest echo it outwards (or run straight). Gaps left where
//! rows meet are filled with pieces cut to fit: triangles, wedges and small polygons.

use crate::geom::*;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How the areas between the outlines are laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Background {
    /// Rows keep following the edges outwards (opus vermiculatum / musivum).
    Echo,
    /// Straight rows (opus regulatum), stopping at the outline rows.
    Straight,
}

impl Background {
    pub const ALL: [Background; 2] = [Background::Echo, Background::Straight];
    pub fn label(self) -> &'static str {
        match self {
            Background::Echo => "Keep following the edges",
            Background::Straight => "Straight rows",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArtOptions {
    /// Rows laid along each edge before the areas around them.
    pub outline_rows: usize,
    /// How many colours the photo is simplified to for finding edges (more = more detail).
    pub colors: usize,
    pub background: Background,
    /// Direction of straight background rows (degrees).
    pub angle: f32,
    /// Rows along the border of the area.
    pub frame_rows: usize,
    /// Fill the gaps left between rows with pieces cut to fit.
    pub cut_pieces: bool,
}

impl Default for ArtOptions {
    fn default() -> Self {
        ArtOptions { outline_rows: 2, colors: 8, background: Background::Echo, angle: 0.0, frame_rows: 1, cut_pieces: true }
    }
}

/// The rows of an edges-first fill, in the order they are laid.
pub struct ArtPlan {
    pub rows: Vec<(Vec<V2>, bool)>,
    /// Piece width of each row (rows along thin lines use narrower pieces).
    pub widths: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct ArtReport {
    pub rows: usize,
    pub tiles: usize,
    pub cut_pieces: usize,
    pub millis: u128,
}

/// A regular grid over an area; cell centres are the sample points.
struct Grid {
    w: usize,
    h: usize,
    r: f32,
    o: V2,
}

impl Grid {
    fn over(b: Bounds, r0: f32, max_cells: f32) -> Grid {
        let (bw, bh) = ((b.max.x - b.min.x).max(r0), (b.max.y - b.min.y).max(r0));
        let mut r = r0;
        while (bw / r) * (bh / r) > max_cells {
            r *= 1.15;
        }
        Grid { w: (bw / r).ceil() as usize + 1, h: (bh / r).ceil() as usize + 1, r, o: b.min }
    }
    fn n(&self) -> usize {
        self.w * self.h
    }
    fn pos(&self, k: usize) -> V2 {
        let (i, j) = (k % self.w, k / self.w);
        v2(self.o.x + (i as f32 + 0.5) * self.r, self.o.y + (j as f32 + 0.5) * self.r)
    }
    /// Position of a (fractional) cell coordinate.
    fn at(&self, x: f32, y: f32) -> V2 {
        v2(self.o.x + (x + 0.5) * self.r, self.o.y + (y + 0.5) * self.r)
    }
    fn cell(&self, p: V2) -> Option<usize> {
        let i = ((p.x - self.o.x) / self.r).floor();
        let j = ((p.y - self.o.y) / self.r).floor();
        if i < 0.0 || j < 0.0 || i >= self.w as f32 || j >= self.h as f32 {
            None
        } else {
            Some(j as usize * self.w + i as usize)
        }
    }
    fn n4(&self, k: usize) -> impl Iterator<Item = usize> {
        let (w, h) = (self.w, self.h);
        let (i, j) = (k % w, k / w);
        [
            (i > 0).then(|| k - 1),
            (i + 1 < w).then(|| k + 1),
            (j > 0).then(|| k - w),
            (j + 1 < h).then(|| k + w),
        ]
        .into_iter()
        .flatten()
    }
    fn n8(&self, k: usize) -> impl Iterator<Item = usize> {
        let (w, h) = (self.w as i64, self.h as i64);
        let (i, j) = ((k % self.w) as i64, (k / self.w) as i64);
        // 4-neighbours first, so traced lines do not cut corners.
        [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)]
            .into_iter()
            .filter_map(move |(dx, dy)| {
                let (x, y) = (i + dx, j + dy);
                (x >= 0 && y >= 0 && x < w && y < h).then(|| (y * w + x) as usize)
            })
    }
}

const NONE: u16 = u16::MAX;
const FAR: f32 = 1.0e9;

/// Exact Euclidean distance (in cells) from every cell to the nearest seed
/// (Felzenszwalb & Huttenlocher, "Distance Transforms of Sampled Functions", 2012).
fn edt(seeds: &[bool], w: usize, h: usize) -> Vec<f32> {
    edt_nearest(seeds, w, h).0
}

/// Like `edt`, also giving the nearest seed of every cell.
fn edt_nearest(seeds: &[bool], w: usize, h: usize) -> (Vec<f32>, Vec<u32>) {
    const INF: f64 = 1e20;
    let mut f: Vec<f64> = seeds.iter().map(|&s| if s { 0.0 } else { INF }).collect();
    let m = w.max(h);
    let (mut line, mut out, mut v, mut z) = (vec![0.0f64; m], vec![0.0f64; m], vec![0usize; m], vec![0.0f64; m + 1]);
    let mut arg = vec![0usize; m];
    // Row of the nearest seed in each column, found by the first pass.
    let mut src_y = vec![0u32; w * h];
    let mut nearest = vec![0u32; w * h];
    let mut dt1 = |line: &[f64], out: &mut [f64], arg: &mut [usize], n: usize| {
        let mut k = 0usize;
        v[0] = 0;
        z[0] = -INF;
        z[1] = INF;
        for q in 1..n {
            let mut s;
            loop {
                let p = v[k];
                s = ((line[q] + (q * q) as f64) - (line[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
                if s <= z[k] && k > 0 {
                    k -= 1;
                } else {
                    break;
                }
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = INF;
        }
        k = 0;
        for q in 0..n {
            while z[k + 1] < q as f64 {
                k += 1;
            }
            let p = v[k];
            out[q] = (q as f64 - p as f64).powi(2) + line[p];
            arg[q] = p;
        }
    };
    for x in 0..w {
        for y in 0..h {
            line[y] = f[y * w + x];
        }
        dt1(&line[..h], &mut out[..h], &mut arg[..h], h);
        for y in 0..h {
            f[y * w + x] = out[y];
            src_y[y * w + x] = arg[y] as u32;
        }
    }
    for y in 0..h {
        line[..w].copy_from_slice(&f[y * w..(y + 1) * w]);
        dt1(&line[..w], &mut out[..w], &mut arg[..w], w);
        f[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
        for x in 0..w {
            let px = arg[x];
            nearest[y * w + x] = src_y[y * w + px] * w as u32 + px as u32;
        }
    }
    let d = f.into_iter().map(|d| if d >= INF * 0.5 { FAR } else { d.sqrt() as f32 }).collect();
    (d, nearest)
}

/// Blur a field over the cells that have a value (NaN and FAR cells are left out and kept).
fn blur_field(g: &Grid, f: &[f32], rad: usize) -> Vec<f32> {
    if rad == 0 {
        return f.to_vec();
    }
    let ok = |v: f32| !v.is_nan() && v < FAR;
    let (w, h) = (g.w, g.h);
    let mut val: Vec<f32> = f.iter().map(|v| if ok(*v) { *v } else { 0.0 }).collect();
    let mut wt: Vec<f32> = f.iter().map(|v| if ok(*v) { 1.0 } else { 0.0 }).collect();
    for pass in 0..2 {
        let (len, count, step) = if pass == 0 { (w, h, 1) } else { (h, w, w) };
        let (mut nv, mut nw) = (vec![0.0f32; w * h], vec![0.0f32; w * h]);
        for line in 0..count {
            let base = if pass == 0 { line * w } else { line };
            let (mut sv, mut sw) = (0.0f32, 0.0f32);
            for i in 0..rad.min(len) {
                sv += val[base + i * step];
                sw += wt[base + i * step];
            }
            for i in 0..len {
                if i + rad < len {
                    sv += val[base + (i + rad) * step];
                    sw += wt[base + (i + rad) * step];
                }
                if i > rad {
                    sv -= val[base + (i - rad - 1) * step];
                    sw -= wt[base + (i - rad - 1) * step];
                }
                nv[base + i * step] = sv;
                nw[base + i * step] = sw;
            }
        }
        val = nv;
        wt = nw;
    }
    (0..w * h).map(|k| if ok(f[k]) && wt[k] > 1e-3 { val[k] / wt[k] } else { f[k] }).collect()
}

/// Connected areas of equal label (4-neighbourhood). Returns the area of each cell and,
/// per area, its label and cells.
fn components(g: &Grid, lbl: &[u16]) -> (Vec<u32>, Vec<(u16, Vec<u32>)>) {
    let mut comp = vec![u32::MAX; g.n()];
    let mut out: Vec<(u16, Vec<u32>)> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for s in 0..g.n() {
        if lbl[s] == NONE || comp[s] != u32::MAX {
            continue;
        }
        let id = out.len() as u32;
        let l = lbl[s];
        let mut cells = Vec::new();
        comp[s] = id;
        stack.push(s);
        while let Some(k) = stack.pop() {
            cells.push(k as u32);
            for nb in g.n4(k) {
                if comp[nb] == u32::MAX && lbl[nb] == l {
                    comp[nb] = id;
                    stack.push(nb);
                }
            }
        }
        out.push((l, cells));
    }
    (comp, out)
}

fn lab_d2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// k-means in Lab, seeded with spread-out samples.
fn kmeans(samples: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut centres = vec![samples[samples.len() / 2]];
    let mut near: Vec<f32> = samples.iter().map(|s| lab_d2(*s, centres[0])).collect();
    while centres.len() < k {
        let (i, d) = near.iter().enumerate().fold((0, -1.0f32), |b, (i, d)| if *d > b.1 { (i, *d) } else { b });
        if d < 4.0 {
            break;
        }
        centres.push(samples[i]);
        for (j, s) in samples.iter().enumerate() {
            near[j] = near[j].min(lab_d2(*s, samples[i]));
        }
    }
    for _ in 0..10 {
        let mut acc = vec![[0.0f32; 4]; centres.len()];
        for s in samples {
            let c = nearest(&centres, *s);
            for q in 0..3 {
                acc[c][q] += s[q];
            }
            acc[c][3] += 1.0;
        }
        for (c, a) in centres.iter_mut().zip(&acc) {
            if a[3] > 0.0 {
                *c = [a[0] / a[3], a[1] / a[3], a[2] / a[3]];
            }
        }
    }
    centres
}

fn nearest(centres: &[[f32; 3]], s: [f32; 3]) -> usize {
    let mut best = (0, f32::MAX);
    for (i, c) in centres.iter().enumerate() {
        let d = lab_d2(*c, s);
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

/// Thin a binary image to one-cell-wide lines (Zhang & Suen, 1984).
fn thin(g: &Grid, img: &mut [bool]) {
    let w = g.w;
    loop {
        let mut changed = false;
        for step in 0..2 {
            let mut del = Vec::new();
            for y in 1..g.h.saturating_sub(1) {
                for x in 1..w - 1 {
                    let k = y * w + x;
                    if !img[k] {
                        continue;
                    }
                    let p = [img[k - w], img[k - w + 1], img[k + 1], img[k + w + 1], img[k + w], img[k + w - 1], img[k - 1], img[k - w - 1]];
                    let b = p.iter().filter(|v| **v).count();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let a = (0..8).filter(|&i| !p[i] && p[(i + 1) % 8]).count();
                    if a != 1 {
                        continue;
                    }
                    let keep = if step == 0 { (p[0] && p[2] && p[4]) || (p[2] && p[4] && p[6]) } else { (p[0] && p[2] && p[6]) || (p[0] && p[4] && p[6]) };
                    if !keep {
                        del.push(k);
                    }
                }
            }
            changed |= !del.is_empty();
            for k in del {
                img[k] = false;
            }
        }
        if !changed {
            break;
        }
    }
}

/// Follow one-cell-wide lines into chains of cells.
fn trace(g: &Grid, img: &[bool]) -> Vec<(Vec<usize>, bool)> {
    let mut seen = vec![false; g.n()];
    let deg = |k: usize| g.n8(k).filter(|&q| img[q]).count();
    let mut out = Vec::new();
    let walk = |start: usize, seen: &mut Vec<bool>| -> Vec<usize> {
        let mut chain = vec![start];
        let mut cur = start;
        loop {
            let Some(nx) = g.n8(cur).find(|&q| img[q] && !seen[q]) else { break };
            seen[nx] = true;
            chain.push(nx);
            cur = nx;
        }
        chain
    };
    let mut starts: Vec<usize> = (0..g.n()).filter(|&k| img[k] && deg(k) == 1).collect();
    starts.extend((0..g.n()).filter(|&k| img[k]));
    for s in starts {
        if seen[s] {
            continue;
        }
        seen[s] = true;
        let mut a = walk(s, &mut seen);
        let b = walk(s, &mut seen);
        if b.len() > 1 {
            let mut c: Vec<usize> = b.into_iter().skip(1).collect();
            c.reverse();
            c.extend(a);
            a = c;
        }
        let closed = a.len() > 8 && g.n8(a[0]).any(|q| q == *a.last().unwrap());
        out.push((a, closed));
    }
    out
}

/// Level lines `f == c` (marching squares between cell centres). NaN marks cells outside the area.
fn iso_lines(g: &Grid, f: &[f32], c: f32) -> Vec<(Vec<V2>, bool)> {
    let w = g.w;
    let mut pts: HashMap<u32, V2> = HashMap::new();
    let mut adj: HashMap<u32, [u32; 2]> = HashMap::new();
    let link = |adj: &mut HashMap<u32, [u32; 2]>, a: u32, b: u32| {
        for (x, y) in [(a, b), (b, a)] {
            let e = adj.entry(x).or_insert([u32::MAX; 2]);
            if e[0] == u32::MAX {
                e[0] = y;
            } else if e[1] == u32::MAX && e[0] != y {
                e[1] = y;
            }
        }
    };
    for j in 0..g.h - 1 {
        for i in 0..w - 1 {
            let k = j * w + i;
            let (a, b, cc, d) = (f[k], f[k + 1], f[k + w + 1], f[k + w]);
            if a.is_nan() || b.is_nan() || cc.is_nan() || d.is_nan() {
                continue;
            }
            let (ia, ib, ic, id) = (a > c, b > c, cc > c, d > c);
            if ia == ib && ib == ic && ic == id {
                continue;
            }
            // Edges: top (a-b), right (b-cc), bottom (d-cc), left (a-d).
            let top = (k * 2) as u32;
            let left = (k * 2 + 1) as u32;
            let bottom = ((k + w) * 2) as u32;
            let right = ((k + 1) * 2 + 1) as u32;
            let t = |p: f32, q: f32| ((c - p) / (q - p)).clamp(0.0, 1.0);
            let (x, y) = (i as f32, j as f32);
            let mut cross: Vec<u32> = Vec::with_capacity(4);
            if ia != ib {
                pts.entry(top).or_insert_with(|| g.at(x + t(a, b), y));
                cross.push(top);
            }
            if ib != ic {
                pts.entry(right).or_insert_with(|| g.at(x + 1.0, y + t(b, cc)));
                cross.push(right);
            }
            if id != ic {
                pts.entry(bottom).or_insert_with(|| g.at(x + t(d, cc), y + 1.0));
                cross.push(bottom);
            }
            if ia != id {
                pts.entry(left).or_insert_with(|| g.at(x, y + t(a, d)));
                cross.push(left);
            }
            if cross.len() == 2 {
                link(&mut adj, cross[0], cross[1]);
            } else if cross.len() == 4 {
                let m = (a + b + cc + d) * 0.25;
                if (m > c) == ia {
                    link(&mut adj, top, right);
                    link(&mut adj, bottom, left);
                } else {
                    link(&mut adj, left, top);
                    link(&mut adj, right, bottom);
                }
            }
        }
    }
    // Join the segments into chains: open ones from their ends first, then the loops.
    let mut used: HashMap<u32, bool> = HashMap::new();
    let mut out = Vec::new();
    let mut keys: Vec<u32> = adj.keys().copied().collect();
    keys.sort_unstable();
    let ends: Vec<u32> = keys.iter().copied().filter(|k| adj[k][1] == u32::MAX).collect();
    for s in ends.into_iter().chain(keys.iter().copied()) {
        if used.contains_key(&s) {
            continue;
        }
        let mut chain = vec![pts[&s]];
        used.insert(s, true);
        let mut cur = s;
        let closed;
        loop {
            let nb = adj[&cur];
            let next = nb.iter().copied().find(|q| *q != u32::MAX && !used.contains_key(q));
            match next {
                Some(q) => {
                    used.insert(q, true);
                    chain.push(pts[&q]);
                    cur = q;
                }
                None => {
                    closed = chain.len() > 3 && nb.contains(&s);
                    break;
                }
            }
        }
        out.push((chain, closed));
    }
    out
}

/// Split a line where it turns sharply: a mosaicist starts a new row at a corner.
fn split_corners(line: &[V2], closed: bool, window: f32, max_turn: f32) -> Vec<(Vec<V2>, bool)> {
    let pts = line.to_vec();
    let n = pts.len();
    let h = (window.round() as usize).max(2);
    if n < 2 * h + 3 {
        return vec![(pts, closed)];
    }
    let get = |i: isize| -> Option<V2> {
        if closed {
            Some(pts[i.rem_euclid(n as isize) as usize])
        } else if i >= 0 && (i as usize) < n {
            Some(pts[i as usize])
        } else {
            None
        }
    };
    let turn: Vec<f32> = (0..n as isize)
        .map(|i| match (get(i - h as isize), get(i), get(i + h as isize)) {
            (Some(a), Some(b), Some(c)) => {
                let (u, v) = ((b - a).norm(), (c - b).norm());
                u.dot(v).clamp(-1.0, 1.0).acos()
            }
            _ => 0.0,
        })
        .collect();
    let mut corners: Vec<usize> = Vec::new();
    for i in 0..n {
        if turn[i] < max_turn {
            continue;
        }
        let is_max = (1..=h as isize).all(|d| {
            let l = get(i as isize - d).map(|_| turn[(i as isize - d).rem_euclid(n as isize) as usize]).unwrap_or(0.0);
            let r = get(i as isize + d).map(|_| turn[(i as isize + d).rem_euclid(n as isize) as usize]).unwrap_or(0.0);
            turn[i] >= l && turn[i] > r
        });
        if is_max {
            corners.push(i);
        }
    }
    if corners.is_empty() {
        return vec![(pts, closed)];
    }
    let mut out = Vec::new();
    if closed {
        for c in 0..corners.len() {
            let a = corners[c];
            let b = if c + 1 < corners.len() { corners[c + 1] } else { corners[0] + n };
            let piece: Vec<V2> = (a..=b).map(|i| pts[i % n]).collect();
            out.push((piece, false));
        }
    } else {
        let mut last = 0;
        for &c in &corners {
            out.push((pts[last..=c].to_vec(), false));
            last = c;
        }
        out.push((pts[last..].to_vec(), false));
    }
    out
}

/// Smooth a traced line, break it at corners and keep the parts long enough for a row.
fn finish(lines: Vec<(Vec<V2>, bool)>, p: &RowParams, out: &mut Vec<(Vec<V2>, bool)>) {
    let mut level: Vec<(Vec<V2>, bool)> = Vec::new();
    for (line, closed) in lines {
        let mut l = line;
        if closed {
            l.push(l[0]);
        }
        let mut l = resample(&l, 1.0);
        if closed && l.len() > 2 {
            l.pop();
        }
        if l.len() < 3 {
            continue;
        }
        let l = smooth(&l, 4, closed);
        for (part, c) in split_corners(&l, closed, (p.length * 0.45).max(3.0), 0.9) {
            let len = polyline_length(&part) + if c { part[0].dist(*part.last().unwrap()) } else { 0.0 };
            let min = if c { p.length * 2.5 } else { (p.length * 0.8).max(p.width) };
            if len < min {
                continue;
            }
            level.push((simplify(&part, 0.15), c));
        }
    }
    // Long rows first: they keep their pieces whole, short ones are trimmed against them.
    level.sort_by(|a, b| polyline_length(&b.0).partial_cmp(&polyline_length(&a.0)).unwrap());
    out.extend(level);
}

/// Plan the rows of an edges-first fill of `poly` from the photo.
pub fn plan(photo: &PhotoPixels, reference: &ReferenceImage, poly: &[V2], p: &RowParams, o: &ArtOptions) -> ArtPlan {
    let g = Grid::over(Bounds::of(poly), (p.width / 5.0).clamp(0.4, 3.0), 1_200_000.0);
    let n = g.n();
    let r = g.r;
    let pitch = p.width + p.gap;
    let mask: Vec<bool> = (0..n).map(|k| point_in_polygon(g.pos(k), poly)).collect();

    // 1. Colours of the photo, a few samples per cell.
    let mut lab: Vec<Option<[f32; 3]>> = vec![None; n];
    for k in 0..n {
        if !mask[k] {
            continue;
        }
        let c = g.pos(k);
        let mut acc = [0.0f32; 3];
        let mut m = 0.0;
        for dy in [-1.0f32, 0.0, 1.0] {
            for dx in [-1.0f32, 0.0, 1.0] {
                if let Some(px) = photo.at(reference, c + v2(dx, dy) * (r * 0.33)) {
                    for q in 0..3 {
                        acc[q] += px[q] as f32;
                    }
                    m += 1.0;
                }
            }
        }
        if m > 0.0 {
            let rgb = Rgb((acc[0] / m).round() as u8, (acc[1] / m).round() as u8, (acc[2] / m).round() as u8);
            lab[k] = Some(to_lab(rgb));
        }
    }

    // 2. Simplify the picture to a few colour areas.
    let valid: Vec<[f32; 3]> = lab.iter().flatten().copied().collect();
    let stride = (valid.len() / 30000).max(1);
    let samples: Vec<[f32; 3]> = valid.iter().step_by(stride).copied().collect();
    let centres = kmeans(&samples, o.colors.clamp(2, 32));
    let no_photo = centres.len() as u16;
    let mut lbl: Vec<u16> = (0..n)
        .map(|k| match (mask[k], lab[k]) {
            (false, _) => NONE,
            (true, None) => no_photo,
            (true, Some(l)) => nearest(&centres, l) as u16,
        })
        .collect();
    // Majority filter: removes speckles and rough borders.
    for _ in 0..2 {
        let prev = lbl.clone();
        for k in 0..n {
            if prev[k] == NONE {
                continue;
            }
            let mut counts: [(u16, u8); 9] = [(NONE, 0); 9];
            for q in g.n8(k).chain(std::iter::once(k)) {
                let l = prev[q];
                if l == NONE {
                    continue;
                }
                if let Some(e) = counts.iter_mut().find(|e| e.0 == l || e.1 == 0) {
                    e.0 = l;
                    e.1 += 1;
                }
            }
            let own = counts.iter().find(|e| e.0 == prev[k]).map(|e| e.1).unwrap_or(0);
            let best = counts.iter().max_by_key(|e| e.1).unwrap();
            if best.1 > own {
                lbl[k] = best.0;
            }
        }
    }
    // Areas smaller than a tessera cannot be shown: give them to their neighbours.
    let min_cells = ((p.length * p.width * 0.8) / (r * r)).max(4.0) as usize;
    for _ in 0..5 {
        let (comp, comps) = components(&g, &lbl);
        let mut changed = false;
        for (ci, (l, cells)) in comps.iter().enumerate() {
            if cells.len() >= min_cells {
                continue;
            }
            let mut votes: Vec<(u16, u32)> = Vec::new();
            for &k in cells {
                for nb in g.n4(k as usize) {
                    if lbl[nb] != NONE && comp[nb] != ci as u32 && lbl[nb] != *l {
                        match votes.iter_mut().find(|v| v.0 == lbl[nb]) {
                            Some(v) => v.1 += 1,
                            None => votes.push((lbl[nb], 1)),
                        }
                    }
                }
            }
            if let Some(best) = votes.iter().max_by_key(|v| v.1) {
                for &k in cells {
                    lbl[k as usize] = best.0;
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // 3. Thin lines (narrower than about one row and darker or lighter than everything around them)
    //    are laid as one row along their middle, like the dark outlines of a face.
    let (comp, comps) = components(&g, &lbl);
    let boundary: Vec<bool> = (0..n).map(|k| lbl[k] != NONE && g.n4(k).any(|q| lbl[q] != NONE && lbl[q] != lbl[k])).collect();
    let d_all = edt(&boundary, g.w, g.h);
    let light = |l: u16| centres.get(l as usize).map(|c| c[0]);
    let mut is_line = vec![false; comps.len()];
    let mut thick_of = vec![0.0f32; comps.len()];
    for (ci, (l, cells)) in comps.iter().enumerate() {
        let Some(own) = light(*l) else { continue };
        let thick = 2.0 * cells.iter().map(|&k| d_all[k as usize]).fold(0.0f32, f32::max) * r + r;
        thick_of[ci] = thick;
        let length = cells.len() as f32 * r * r / thick.max(r);
        if thick > pitch * 1.3 || thick < p.width_min * 0.3 || length < p.length * 2.0 {
            continue;
        }
        let (mut darker, mut lighter, mut any) = (true, true, false);
        for &k in cells {
            for nb in g.n4(k as usize) {
                if comp[nb] != u32::MAX && comp[nb] != ci as u32 {
                    if let Some(other) = light(lbl[nb]) {
                        any = true;
                        darker &= own < other - 4.0;
                        lighter &= own > other + 4.0;
                    }
                }
            }
        }
        is_line[ci] = any && (darker || lighter);
    }
    let mut skel: Vec<bool> = (0..n).map(|k| comp[k] != u32::MAX && is_line[comp[k] as usize]).collect();
    for k in 0..n {
        let (i, j) = (k % g.w, k / g.w);
        if i == 0 || j == 0 || i + 1 == g.w || j + 1 == g.h {
            skel[k] = false;
        }
    }
    thin(&g, &mut skel);
    // A line is laid with pieces about as wide as the line (halved tesserae for fine lines).
    let min_lw = (p.width_min * 0.5).max(2.5).min(p.width);
    let line_width = |ci: usize| thick_of[ci].clamp(min_lw, p.width);
    let mut rows: Vec<(Vec<V2>, bool)> = Vec::new();
    let mut widths: Vec<f32> = Vec::new();
    let mut skel_seed = vec![false; n];
    // How far the rows beside a line stay from its middle, beyond the usual half row.
    let mut seed_off = vec![0.0f32; n];
    let mut has_row = vec![false; comps.len()];
    for (cells, closed) in trace(&g, &skel) {
        let pts: Vec<V2> = cells.iter().map(|&k| g.pos(k)).collect();
        let len = polyline_length(&pts);
        if len < (p.length * 1.5).max(p.width * 2.0) {
            continue;
        }
        let ci = comp[cells[0]] as usize;
        let wl = line_width(ci);
        for &k in &cells {
            skel_seed[k] = true;
            seed_off[k] = wl * 0.5 + p.gap * 0.5;
            has_row[comp[k] as usize] = true;
        }
        finish(vec![(pts, closed)], p, &mut rows);
        widths.resize(rows.len(), wl);
    }

    // 4. Distance to the nearest edge; a line counts as half a row wider, so the rows beside it
    //    sit one row away from its middle.
    let thin_area = |k: usize| comp[k] != u32::MAX && is_line[comp[k] as usize] && has_row[comp[k] as usize];
    let edge_seed: Vec<bool> = (0..n).map(|k| boundary[k] && !thin_area(k) && g.n4(k).any(|q| lbl[q] != NONE && lbl[q] != lbl[k] && !thin_area(q))).collect();
    let de = edt(&edge_seed, g.w, g.h);
    let (ds, ds_near) = edt_nearest(&skel_seed, g.w, g.h);
    let mut dist: Vec<f32> = (0..n)
        .map(|k| {
            if !mask[k] {
                return f32::NAN;
            }
            let e = if de[k] >= FAR { FAR } else { (de[k] + 0.5) * r };
            let s = if ds[k] >= FAR { FAR } else { ds[k] * r - seed_off[ds_near[k] as usize] };
            e.min(s).max(0.0)
        })
        .collect();
    // A light blur rounds off the steps of the grid.
    let prev = dist.clone();
    for k in 0..n {
        if prev[k].is_nan() || prev[k] >= FAR {
            continue;
        }
        let (mut s, mut m) = (prev[k] * 2.0, 2.0);
        for q in g.n8(k) {
            if !prev[q].is_nan() && prev[q] < FAR {
                s += prev[q];
                m += 1.0;
            }
        }
        dist[k] = s / m;
    }
    let max_d = dist.iter().copied().filter(|d| !d.is_nan() && *d < FAR).fold(0.0f32, f32::max);

    // 5. Rows hugging the edges: level lines half a row, one and a half rows… from each edge.
    for k in 0..o.outline_rows {
        let c = (k as f32 + 0.5) * pitch;
        if c > max_d {
            break;
        }
        finish(iso_lines(&g, &dist, c), p, &mut rows);
    }
    widths.resize(rows.len(), p.width);

    // 6. A frame along the border of the area, then the areas around the outlines.
    let mut out: Vec<(Vec<V2>, bool)> = Vec::new();
    if o.frame_rows > 0 {
        out.extend(contour_paths(poly, p, o.frame_rows));
    }
    let mut out_w = vec![p.width; out.len()];
    out.extend(rows);
    out_w.extend(widths);
    match o.background {
        Background::Echo => {
            let mut k = o.outline_rows;
            loop {
                let c = (k as f32 + 0.5) * pitch;
                if c > max_d || k > 2000 {
                    break;
                }
                // Further from the edges the rows calm down instead of copying every wiggle.
                let step = (k + 1 - o.outline_rows) as f32;
                let rad = ((step * 0.3 * pitch / r).round()).min(2.5 * pitch / r) as usize;
                let field = blur_field(&g, &dist, rad);
                finish(iso_lines(&g, &field, c), p, &mut out);
                k += 1;
            }
        }
        Background::Straight => {
            let thr = (o.outline_rows as f32 + 0.5) * pitch - 0.3 * p.width;
            let far_enough = |q: V2| g.cell(q).map(|k| !dist[k].is_nan() && dist[k] >= thr).unwrap_or(false);
            let mut runs: Vec<(Vec<V2>, bool)> = Vec::new();
            for (path, _) in linear_paths(poly, p, o.angle) {
                for run in split_runs(&resample(&path, 1.0), far_enough, false) {
                    if polyline_length(&run) >= (p.length * 0.8).max(p.width) {
                        runs.push((simplify(&run, 0.15), false));
                    }
                }
            }
            out.extend(runs);
        }
    }
    out_w.resize(out.len(), p.width);
    ArtPlan { rows: out, widths: out_w }
}

/// Width of a convex polygon (its narrowest extent).
pub fn convex_width(poly: &[V2]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut best = f32::MAX;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if a.dist(b) < 1e-4 {
            continue;
        }
        let nrm = (b - a).norm().perp();
        let m = poly.iter().map(|q| (*q - a).dot(nrm).abs()).fold(0.0f32, f32::max);
        best = best.min(m);
    }
    best
}

/// Shrink a convex polygon by `d` on every side.
fn inset_convex(poly: &[V2], d: f32) -> Vec<V2> {
    let ccw = signed_area(poly) > 0.0;
    let mut out = poly.to_vec();
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if a.dist(b) < 1e-4 {
            continue;
        }
        let nin = if ccw { (b - a).norm().perp() } else { -(b - a).norm().perp() };
        out = clip_half_plane(&out, a + nin * d, b + nin * d, ccw);
        if out.len() < 3 {
            return Vec::new();
        }
    }
    out
}

/// Cut the corners of a convex polygon that matter least, down to a few straight cuts
/// (a real piece has 3 to 6 sides). Wedge-shaped gaps become triangles.
fn few_sides(poly: Vec<V2>, max_loss: f32, max_n: usize) -> Vec<V2> {
    let mut p = poly;
    let a0 = area(&p);
    loop {
        let n = p.len();
        if n <= 3 {
            break;
        }
        let (mut bi, mut bl) = (0, f32::MAX);
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let loss = ((b - a).cross(c - a)).abs() * 0.5;
            if loss < bl {
                bl = loss;
                bi = i;
            }
        }
        let lost = a0 - area(&p);
        if n > max_n || lost + bl <= a0 * max_loss {
            p.remove(bi);
        } else {
            break;
        }
    }
    p
}

/// Outlines of pieces kept in buckets, for quick "what lies near here?" questions.
struct Near {
    cell: f32,
    hulls: Vec<(Bounds, Vec<V2>)>,
    buckets: HashMap<(i32, i32), Vec<usize>>,
}

impl Near {
    fn new(cell: f32) -> Near {
        Near { cell, hulls: Vec::new(), buckets: HashMap::new() }
    }
    fn keys(&self, b: &Bounds) -> impl Iterator<Item = (i32, i32)> {
        let (x0, y0) = ((b.min.x / self.cell).floor() as i32, (b.min.y / self.cell).floor() as i32);
        let (x1, y1) = ((b.max.x / self.cell).floor() as i32, (b.max.y / self.cell).floor() as i32);
        (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
    }
    fn add(&mut self, poly: Vec<V2>) {
        let b = Bounds::of(&poly);
        let i = self.hulls.len();
        for key in self.keys(&b).collect::<Vec<_>>() {
            self.buckets.entry(key).or_default().push(i);
        }
        self.hulls.push((b, poly));
    }
    fn around(&self, b: &Bounds, m: f32) -> Vec<(Bounds, Vec<V2>)> {
        let g = Bounds { min: b.min - v2(m, m), max: b.max + v2(m, m) };
        let mut ids: Vec<usize> = self.keys(&g).filter_map(|k| self.buckets.get(&k)).flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().filter(|&i| self.hulls[i].0.overlaps(&g)).map(|i| self.hulls[i].clone()).collect()
    }
}

impl Document {
    /// Fill the gaps between the tesserae inside `poly` with pieces cut to fit, the way a
    /// mosaicist closes the spots where rows meet. Returns how many pieces were added.
    pub fn fill_gaps(&mut self, poly: &[V2], clip: Option<u64>, p: &RowParams, src: &ColorSource) -> usize {
        let area_b = Bounds::of(poly);
        let g = Grid::over(area_b, (p.width / 10.0).clamp(0.3, 1.0), 3_000_000.0);
        let q = g.r;
        let n = g.n();
        let thr = p.gap * 0.5 + q * 0.5;
        let mut free: Vec<bool> = (0..n).map(|k| point_in_polygon(g.pos(k), poly)).collect();
        let grown = Bounds { min: area_b.min - v2(thr, thr), max: area_b.max + v2(thr, thr) };
        let mut near = Near::new((p.length * 1.5).max(8.0));
        for r in &self.rows {
            if !r.bounds().overlaps(&grown) {
                continue;
            }
            for t in &r.tesserae {
                let tb = Bounds::of(&t.poly);
                if !tb.overlaps(&grown) {
                    continue;
                }
                let hull = convex_hull(&t.poly);
                let i0 = (((tb.min.x - thr - g.o.x) / q).floor().max(0.0)) as usize;
                let j0 = (((tb.min.y - thr - g.o.y) / q).floor().max(0.0)) as usize;
                let i1 = ((((tb.max.x + thr - g.o.x) / q).ceil()) as usize).min(g.w - 1);
                let j1 = ((((tb.max.y + thr - g.o.y) / q).ceil()) as usize).min(g.h - 1);
                for j in j0..=j1 {
                    for i in i0..=i1 {
                        let k = j * g.w + i;
                        if free[k] {
                            let c = g.pos(k);
                            if point_in_polygon(c, &hull) || dist_point_polyline(c, &hull, true) < thr {
                                free[k] = false;
                            }
                        }
                    }
                }
                near.add(hull);
            }
        }
        let lbl: Vec<u16> = free.iter().map(|f| if *f { 0 } else { NONE }).collect();
        let inner = edt(&free.iter().map(|f| !f).collect::<Vec<_>>(), g.w, g.h);
        let (_, comps) = components(&g, &lbl);
        let target = p.length * p.width * 0.75;
        let min_area = p.length * p.width * 0.06;
        let min_w = (p.width_min * 0.28).max(1.2);
        let mut rng = Rng::new(0x5EED ^ self.next_id);
        let mut added = 0;
        for (_, cells) in comps {
            let a = cells.len() as f32 * q * q;
            let thick = 2.0 * cells.iter().map(|&k| inner[k as usize]).fold(0.0f32, f32::max) * q;
            if a < min_area || thick < min_w {
                continue;
            }
            let pts: Vec<V2> = cells.iter().map(|&k| g.pos(k as usize)).collect();
            let groups = voronoi_groups(&pts, ((a / target).round() as usize).clamp(1, pts.len()), target, &mut rng);
            let mut pieces: Vec<Vec<V2>> = Vec::new();
            for group in groups {
                if group.is_empty() {
                    continue;
                }
                let mut corners = Vec::with_capacity(group.len() * 4);
                for &i in &group {
                    let c = pts[i];
                    let h = q * 0.5;
                    corners.extend_from_slice(&[c + v2(-h, -h), c + v2(h, -h), c + v2(h, h), c + v2(-h, h)]);
                }
                let hull = convex_hull(&corners);
                let piece = inset_convex(&hull, p.gap * 0.5);
                if piece.len() < 3 {
                    continue;
                }
                let piece = few_sides(piece, 0.07, 6);
                let pb = Bounds::of(&piece);
                let around = near.around(&pb, p.gap + 1.0);
                let Some(t) = trim_against(Tessera { poly: piece, slot: 0 }, &around, p.gap) else { continue };
                if area(&t.poly) < min_area || convex_width(&t.poly) < min_w {
                    continue;
                }
                near.add(t.poly.clone());
                pieces.push(t.poly);
            }
            added += pieces.len();
            self.add_cut_row(pieces, p.clone(), clip, src);
        }
        added
    }

    /// The edges-first fill: rows along the edges of the photo, the areas around them, then
    /// pieces cut to fit the gaps (see the module notes).
    pub fn art_fill(&mut self, poly: &[V2], clip: u64, p: &RowParams, o: &ArtOptions, src: &ColorSource, photo: &PhotoPixels, reference: &ReferenceImage) -> ArtReport {
        let t0 = std::time::Instant::now();
        let plan = plan(photo, reference, poly, p, o);
        let mut params = p.clone();
        params.taper_start = false;
        params.taper_end = false;
        params.anchor = 0.0;
        params.auto_trim = true;
        let first = self.rows.len();
        let tiles_before = self.tessera_count();
        let mut rows = 0;
        for ((path, closed), w) in plan.rows.into_iter().zip(plan.widths) {
            let mut rp = params.clone();
            if w < p.width - 0.01 {
                // A fine line: narrow pieces of even width.
                rp.width = w;
                rp.width_min = w;
                rp.width_max = w;
                rp.clamp();
            }
            if self.add_row(RowKind::Polyline, path, closed, rp, Some(clip), src) != 0 {
                rows += 1;
            }
        }
        // Pieces trimmed to slivers are taken out again; the cut pieces fill their place.
        let min_w = (p.width_min * 0.3).max(1.0);
        for r in &mut self.rows[first..] {
            let before = r.tesserae.len();
            let small = r.params.length * r.params.width * 0.22;
            let min_w = min_w.min(r.params.width * 0.6);
            r.tesserae.retain(|t| convex_width(&t.poly) >= min_w && area(&t.poly) >= small);
            if r.tesserae.len() != before {
                r.baked = true;
            }
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
        let cut = if o.cut_pieces { self.fill_gaps(poly, Some(clip), &params, src) } else { 0 };
        ArtReport { rows, tiles: self.tessera_count() - tiles_before, cut_pieces: cut, millis: t0.elapsed().as_millis() }
    }
}

/// Split points into `count` compact groups (Lloyd's relaxation of a Voronoi partition).
fn voronoi_groups(pts: &[V2], count: usize, target: f32, rng: &mut Rng) -> Vec<Vec<usize>> {
    if count <= 1 || pts.len() < 2 {
        return vec![(0..pts.len()).collect()];
    }
    let mut seeds: Vec<V2> = Vec::with_capacity(count);
    for _ in 0..count {
        seeds.push(pts[(rng.next_u64() % pts.len() as u64) as usize]);
    }
    let cell = target.sqrt() * 1.5;
    let key = |p: V2| ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
    let mut assign = vec![0usize; pts.len()];
    for _ in 0..8 {
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, s) in seeds.iter().enumerate() {
            buckets.entry(key(*s)).or_default().push(i);
        }
        for (i, p) in pts.iter().enumerate() {
            let (kx, ky) = key(*p);
            let mut best = (usize::MAX, f32::MAX);
            for ring in 1..4 {
                for x in kx - ring..=kx + ring {
                    for y in ky - ring..=ky + ring {
                        if let Some(v) = buckets.get(&(x, y)) {
                            for &s in v {
                                let d = seeds[s].dist(*p);
                                if d < best.1 {
                                    best = (s, d);
                                }
                            }
                        }
                    }
                }
                if best.0 != usize::MAX {
                    break;
                }
            }
            if best.0 == usize::MAX {
                best.0 = (0..seeds.len()).min_by(|a, b| seeds[*a].dist(*p).partial_cmp(&seeds[*b].dist(*p)).unwrap()).unwrap();
            }
            assign[i] = best.0;
        }
        let mut acc = vec![(V2::default(), 0.0f32); seeds.len()];
        for (i, p) in pts.iter().enumerate() {
            acc[assign[i]].0 = acc[assign[i]].0 + *p;
            acc[assign[i]].1 += 1.0;
        }
        for (s, (sum, m)) in seeds.iter_mut().zip(acc) {
            if m > 0.0 {
                *s = sum * (1.0 / m);
            }
        }
    }
    let mut groups = vec![Vec::new(); seeds.len()];
    for (i, a) in assign.iter().enumerate() {
        groups[*a].push(i);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_transform_is_euclidean() {
        let (w, h) = (9, 7);
        let mut seeds = vec![false; w * h];
        seeds[3 * w + 4] = true;
        let d = edt(&seeds, w, h);
        assert!((d[3 * w + 4]).abs() < 1e-6);
        assert!((d[3 * w + 7] - 3.0).abs() < 1e-5);
        assert!((d[0] - (16.0f32 + 9.0).sqrt()).abs() < 1e-4);
    }

    #[test]
    fn level_line_of_a_cone_is_a_closed_circle() {
        let g = Grid { w: 41, h: 41, r: 1.0, o: v2(0.0, 0.0) };
        let c = g.pos(20 * 41 + 20);
        let f: Vec<f32> = (0..g.n()).map(|k| g.pos(k).dist(c)).collect();
        let lines = iso_lines(&g, &f, 10.0);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].1, "the circle should be closed");
        for q in &lines[0].0 {
            assert!((q.dist(c) - 10.0).abs() < 0.3);
        }
    }

    #[test]
    fn corners_split_a_square_outline() {
        let sq = vec![v2(0.0, 0.0), v2(60.0, 0.0), v2(60.0, 60.0), v2(0.0, 60.0), v2(0.0, 0.0)];
        let mut l = resample(&sq, 1.0);
        l.pop();
        let parts = split_corners(&l, true, 5.0, 0.9);
        assert_eq!(parts.len(), 4);
    }

    #[test]
    fn cut_pieces_close_a_gap() {
        // Two rows with a wide gap between them: the gap gets pieces of varied shape.
        let mut d = Document { width_mm: 200.0, height_mm: 60.0, ..Default::default() };
        let p = RowParams::default();
        let src = ColorSource::default();
        d.add_row(RowKind::Polyline, vec![v2(0.0, 5.75), v2(200.0, 5.75)], false, p.clone(), Some(u64::MAX), &src);
        d.add_row(RowKind::Polyline, vec![v2(0.0, 54.25), v2(200.0, 54.25)], false, p.clone(), Some(u64::MAX), &src);
        let poly = d.board_poly();
        let added = d.fill_gaps(&poly, Some(u64::MAX), &p, &src);
        assert!(added >= 8, "only {added} pieces");
        let cut: Vec<&Tessera> = d.rows.iter().filter(|r| r.kind == RowKind::Cut).flat_map(|r| r.tesserae.iter()).collect();
        // No piece overlaps another.
        let all: Vec<Vec<V2>> = d.rows.iter().flat_map(|r| r.tesserae.iter().map(|t| t.poly.clone())).collect();
        for (i, a) in all.iter().enumerate() {
            for b in all.iter().skip(i + 1) {
                let inter = clip_by_convex(a, &convex_hull(b));
                assert!(inter.len() < 3 || area(&inter) < 0.5, "pieces overlap");
            }
        }
        assert!(cut.iter().all(|t| t.poly.len() >= 3 && t.poly.len() <= 10));
        // No cut piece is larger than the tile it is cut from.
        assert!(cut.iter().all(|t| crate::model::fits_tile(&t.poly, p.length, p.width, 0.05)));
    }
}
