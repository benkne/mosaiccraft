//! The tile list: every piece of the design grouped by colour and shape, so the builder can
//! buy, sort and pre-cut the tiles before laying them.
//!
//! The uncut stock tile of a row is its nominal piece (`params.length × params.width`). Each
//! tessera is reduced to its real corners (near-straight bends and tiny nips are ignored), then
//! sorted into a shape class: full tiles, rectangles cut shorter, pieces with one angled cut,
//! wedges, corner cuts, triangles, pointed row tips, polygons and small bits. For every group the
//! list estimates how many stock tiles must be cut, from how many of its pieces fit on one tile.

use crate::app::{MosaicApp, Selection};
use crate::geom::*;
use crate::model::{convex_hull, Document, Rgb, RowKind, RowParams};
use crate::theme::*;
use eframe::egui::{self, Color32, RichText, Sense, Stroke};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

// ----------------------------------------------------------------------------
// Classification

/// The shape classes of the list, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShapeClass {
    /// An uncut stock tile (rectangle at the nominal size, within tolerance).
    Full,
    /// A rectangle smaller than the stock tile: cut straight across.
    CutRect,
    /// Four sides, one end cut at an angle (two right angles left).
    AngledEnd,
    /// Four sides narrowing to one end: tapered rows, keystones on tight curves, slanted pieces.
    Wedge,
    /// A rectangle with one corner nipped off (five sides, three right angles).
    CornerCut,
    /// Three sides.
    Triangle,
    /// The pointed piece at a tapered row end, or a needle-like triangle.
    Pointed,
    /// Five or more sides of no simpler kind (mostly pieces cut to fill gaps).
    Polygon,
    /// Under a fifth of a stock tile, or a thin sliver: cut from offcuts.
    Small,
}

impl ShapeClass {
    pub const ALL: [ShapeClass; 9] = [
        ShapeClass::Full,
        ShapeClass::CutRect,
        ShapeClass::AngledEnd,
        ShapeClass::Wedge,
        ShapeClass::CornerCut,
        ShapeClass::Triangle,
        ShapeClass::Pointed,
        ShapeClass::Polygon,
        ShapeClass::Small,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ShapeClass::Full => "Full tile",
            ShapeClass::CutRect => "Cut rectangle",
            ShapeClass::AngledEnd => "Angled cut",
            ShapeClass::Wedge => "Wedge",
            ShapeClass::CornerCut => "Corner cut",
            ShapeClass::Triangle => "Triangle",
            ShapeClass::Pointed => "Pointed tip",
            ShapeClass::Polygon => "Polygon",
            ShapeClass::Small => "Small piece",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            ShapeClass::Full => "Uncut stock tiles (rectangles at the row's nominal size).",
            ShapeClass::CutRect => "Rectangles smaller than the stock tile: one or two straight cuts across.",
            ShapeClass::AngledEnd => "Four sides with one end cut at an angle (the cut where a row meets another).",
            ShapeClass::Wedge => "Four-sided pieces that narrow towards one end: tapering rows, keystones on tight curves.",
            ShapeClass::CornerCut => "A rectangle with one corner nipped off.",
            ShapeClass::Triangle => "Three-sided pieces, mostly cut to fill gaps.",
            ShapeClass::Pointed => "The pointed pieces at the ends of tapered rows (and other needle-like triangles).",
            ShapeClass::Polygon => "Pieces with five or more straight cuts, mostly cut to fill gaps.",
            ShapeClass::Small => "Small bits and slivers (under a fifth of a stock tile): cut them from offcuts.",
        }
    }

    fn is_cut(self) -> bool {
        self != ShapeClass::Full
    }
}

/// A stock tile size in tenths of a millimetre, the longer side first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Stock {
    pub l10: u32,
    pub w10: u32,
}

impl Stock {
    pub fn of(p: &RowParams) -> Stock {
        let (a, b) = (p.length.max(p.width), p.length.min(p.width));
        // Round to half millimetres so tiny differences between rows do not split the list.
        let r = |x: f32| ((x * 2.0).round() * 5.0).max(5.0) as u32;
        Stock { l10: r(a), w10: r(b) }
    }
    pub fn len(self) -> f32 {
        self.l10 as f32 / 10.0
    }
    pub fn wid(self) -> f32 {
        self.w10 as f32 / 10.0
    }
    pub fn area(self) -> f32 {
        self.len() * self.wid()
    }
    pub fn label(self) -> String {
        format!("{}×{} mm", fmt_num(self.len()), fmt_num(self.wid()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroupKey {
    pub color: Rgb,
    pub stock: Stock,
    pub class: ShapeClass,
}

/// Minimum, median and maximum of a measure.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stat {
    pub min: f32,
    pub median: f32,
    pub max: f32,
}

impl Stat {
    fn of(v: &mut [f32]) -> Stat {
        if v.is_empty() {
            return Stat::default();
        }
        v.sort_by(|a, b| a.total_cmp(b));
        Stat { min: v[0], median: v[v.len() / 2], max: v[v.len() - 1] }
    }
}

/// One line of the list: the pieces of one colour, stock size and shape class.
#[derive(Clone, Debug)]
pub struct TileGroup {
    pub key: GroupKey,
    pub count: usize,
    /// Total area of the pieces (mm²).
    pub area: f32,
    /// Length and width of the pieces' bounding rectangles (mm).
    pub len: Stat,
    pub wid: Stat,
    /// Stock tiles to cut for these pieces (fractional: pieces of a tile can serve other groups).
    pub stock_tiles: f32,
    /// A typical piece, its long side along x and centred on the origin (mm).
    pub icon: Vec<V2>,
    /// The pieces: (row id, tessera index).
    pub members: Vec<(u64, usize)>,
}

impl TileGroup {
    pub fn stock_needed(&self) -> usize {
        (self.stock_tiles - 1e-3).ceil().max(0.0) as usize
    }
}

/// Tiles to buy of one colour and stock size.
#[derive(Clone, Debug)]
pub struct ColourTotal {
    pub color: Rgb,
    pub stock: Stock,
    pub pieces: usize,
    pub full: usize,
    pub cut: usize,
    /// Full tiles plus the tiles to cut the other pieces from.
    pub stock_tiles: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TileList {
    /// Sorted by colour (most pieces first), then stock size, then shape class.
    pub groups: Vec<TileGroup>,
    pub colours: Vec<ColourTotal>,
    pub pieces: usize,
    pub full: usize,
    pub cut: usize,
    /// Distinct shape classes among the cut pieces.
    pub cut_shapes: usize,
    pub colour_count: usize,
    pub stock_sizes: usize,
    pub area: f32,
}

impl TileList {
    pub fn stock_total(&self) -> usize {
        self.colours.iter().map(|c| c.stock_tiles).sum()
    }
    #[allow(dead_code)]
    pub fn count_of(&self, class: ShapeClass) -> usize {
        self.groups.iter().filter(|g| g.key.class == class).map(|g| g.count).sum()
    }
}

/// What one piece is: its class, size and simplified outline.
#[derive(Clone, Debug)]
pub struct Piece {
    pub class: ShapeClass,
    /// Bounding rectangle (smallest area), long side first (mm).
    pub len: f32,
    pub wid: f32,
    pub area: f32,
    /// Corners after simplifying, centred, long side along x.
    pub shape: Vec<V2>,
}

/// A rectangle must reach this share of the stock size in both directions to count as full.
const FULL_MIN: f32 = 0.85;
/// Corners within this many degrees of 90° are right angles.
const RIGHT_TOL: f32 = 10.0;

/// Classify one piece cut from stock of row parameters `p`. `tip`: the piece is the pointed
/// end of a tapered row.
pub fn analyse(poly: &[V2], p: &RowParams, tip: bool) -> Piece {
    let hull = convex_hull(poly);
    let a = area(&hull);
    let shape = simplify_corners(&hull);
    let (len, wid, dir) = min_rect(&shape);
    let stock = Stock::of(p);
    let (sl, sw) = (stock.len(), stock.wid());
    let n = shape.len();
    let angles = interior_angles(&shape);
    let right: Vec<bool> = angles.iter().map(|g| (g - 90.0).abs() <= RIGHT_TOL).collect();
    let nr = right.iter().filter(|r| **r).count();
    let class = if n < 3 || a < 0.2 * sl * sw || wid < 0.3 * sw {
        ShapeClass::Small
    } else {
        match n {
            3 => {
                if tip || is_needle(&shape, &angles) {
                    ShapeClass::Pointed
                } else {
                    ShapeClass::Triangle
                }
            }
            4 => {
                // Opposite sides of a rectangle are equal; a slight keystone (rows on gentle
                // curves) is taken up by the grout, a clear one is a wedge.
                let side = |i: usize| shape[i].dist(shape[(i + 1) % 4]);
                let even = (0..2).all(|i| {
                    let (a, b) = (side(i), side(i + 2));
                    (a - b).abs() <= (0.15 * a.max(b)).max(1.2)
                });
                if nr == 4 && even {
                    if len >= sl * FULL_MIN - 0.3 && wid >= sw * FULL_MIN - 0.3 {
                        ShapeClass::Full
                    } else {
                        ShapeClass::CutRect
                    }
                } else if nr < 4 && (0..4).any(|i| right[i] && right[(i + 1) % 4]) {
                    ShapeClass::AngledEnd
                } else if tip {
                    ShapeClass::Pointed
                } else {
                    ShapeClass::Wedge
                }
            }
            5 if nr >= 3 => ShapeClass::CornerCut,
            _ => ShapeClass::Polygon,
        }
    };
    // Normalise the outline for the icon: centred, long side along x.
    let c = Bounds::of(&shape.iter().map(|q| q.rotate(-dir)).collect::<Vec<_>>()).center();
    let shape = shape.iter().map(|q| q.rotate(-dir) - c).collect();
    Piece { class, len, wid, area: a, shape }
}

/// A long thin isosceles triangle (like the point of a tapered row).
fn is_needle(tri: &[V2], angles: &[f32]) -> bool {
    let Some((i, min)) = angles.iter().copied().enumerate().min_by(|a, b| a.1.total_cmp(&b.1)) else { return false };
    let n = tri.len();
    let a = tri[i].dist(tri[(i + n - 1) % n]);
    let b = tri[i].dist(tri[(i + 1) % n]);
    min < 32.0 && a.min(b) / a.max(b).max(1e-6) > 0.75
}

fn tri_area(a: V2, b: V2, c: V2) -> f32 {
    ((b - a).cross(c - a)).abs() * 0.5
}

/// Turn (exterior angle) at `b` in degrees.
fn turn_deg(a: V2, b: V2, c: V2) -> f32 {
    let (u, v) = ((b - a).norm(), (c - b).norm());
    u.cross(v).atan2(u.dot(v)).abs().to_degrees()
}

/// Interior angle at every corner (degrees).
fn interior_angles(p: &[V2]) -> Vec<f32> {
    let n = p.len();
    (0..n).map(|i| 180.0 - turn_deg(p[(i + n - 1) % n], p[i], p[(i + 1) % n])).collect()
}

/// Where the line through a→b meets the line through d→c.
fn line_meet(a: V2, b: V2, d: V2, c: V2) -> Option<V2> {
    let (r, s) = (b - a, c - d);
    let den = r.cross(s);
    if den.abs() < 1e-6 * r.len() * s.len() {
        return None;
    }
    let t = (d - a).cross(s) / den;
    Some(a + r * t)
}

/// The corners a builder would cut: drop points on nearly straight edges, and treat a tiny nip
/// (a short edge between two corners) as one corner. Works on a convex outline.
pub fn simplify_corners(hull: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = Vec::with_capacity(hull.len());
    for q in hull {
        if p.last().map(|l: &V2| l.dist(*q) > 0.05).unwrap_or(true) {
            p.push(*q);
        }
    }
    while p.len() > 1 && p[0].dist(p[p.len() - 1]) <= 0.05 {
        p.pop();
    }
    let a0 = area(&p).max(1e-6);
    let mut spent = 0.0;
    enum Op {
        Remove(usize),
        Collapse(usize, V2),
    }
    loop {
        let n = p.len();
        if n <= 3 {
            break;
        }
        let mut best: Option<(f32, Op)> = None;
        let mut consider = |cost: f32, ok: bool, op: Op| {
            if ok && best.as_ref().map(|b| cost < b.0).unwrap_or(true) {
                best = Some((cost, op));
            }
        };
        for i in 0..n {
            let (a, b, c, d) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
            // Drop a point on a nearly straight side (the middle points of long pieces on curves).
            let loss = tri_area(a, b, c);
            let ok = (turn_deg(a, b, c) < 15.0 && loss <= 0.05 * a0) || loss <= 0.015 * a0;
            consider(loss, ok, Op::Remove(i));
            // Extend the neighbouring sides over a short edge b–c (a nipped corner).
            if let Some(x) = line_meet(a, b, d, c) {
                if (x - b).dot(b - a) > 0.0 && (x - c).dot(c - d) > 0.0 {
                    let gain = tri_area(b, x, c);
                    consider(gain, gain <= 0.015 * a0, Op::Collapse(i, x));
                }
            }
        }
        let Some((cost, op)) = best else { break };
        if spent + cost > 0.08 * a0 {
            break;
        }
        spent += cost;
        match op {
            Op::Remove(i) => {
                p.remove(i);
            }
            Op::Collapse(i, x) => {
                let j = (i + 1) % n;
                p[i] = x;
                p.remove(j);
            }
        }
    }
    p
}

/// The smallest-area bounding rectangle of a convex outline: (long side, short side, direction of
/// the long side in radians).
pub fn min_rect(p: &[V2]) -> (f32, f32, f32) {
    let n = p.len();
    if n < 2 {
        return (0.0, 0.0, 0.0);
    }
    let mut best = (f32::MAX, 0.0, 0.0, 0.0);
    for i in 0..n {
        let d = p[(i + 1) % n] - p[i];
        if d.len() < 1e-5 {
            continue;
        }
        let u = d.norm();
        let v = u.perp();
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in p {
            let (a, b) = (q.dot(u), q.dot(v));
            u0 = u0.min(a);
            u1 = u1.max(a);
            v0 = v0.min(b);
            v1 = v1.max(b);
        }
        let (eu, ev) = (u1 - u0, v1 - v0);
        if eu * ev < best.0 {
            best = if eu >= ev { (eu * ev, eu, ev, u.angle()) } else { (eu * ev, ev, eu, v.angle()) };
        }
    }
    if best.0 == f32::MAX {
        return (0.0, 0.0, 0.0);
    }
    (best.1, best.2, best.3)
}

/// How much of a stock tile one piece uses, from how many of its bounding rectangles fit on a tile
/// (two triangles share a rectangle).
pub fn stock_share(piece: &Piece, stock: Stock) -> f32 {
    if piece.class == ShapeClass::Full {
        return 1.0;
    }
    let (sl, sw) = (stock.len() * 1.05, stock.wid() * 1.05);
    let (l, w) = (piece.len.max(0.5), piece.wid.max(0.5));
    let fit = |a: f32, b: f32| ((sl / a).floor() * (sw / b).floor()).max(0.0);
    let mut per = fit(l, w).max(fit(w, l));
    if per >= 1.0 && matches!(piece.class, ShapeClass::Triangle | ShapeClass::Pointed) {
        per *= 2.0;
    }
    if per >= 1.0 {
        return 1.0 / per;
    }
    // Rows may vary their pieces a little beyond the stock size (like the full tiles do):
    // such a piece still comes from one tile.
    let near = |a: f32, b: f32| a <= stock.len() * 1.25 && b <= stock.wid() * 1.25;
    if near(l, w) || near(w, l) {
        return 1.0;
    }
    // Much bigger than a stock tile: pieced from several tiles.
    (piece.area / stock.area() * 1.3).max(1.0)
}

/// Group every tessera of the design by colour, stock size and shape class.
#[allow(dead_code)]
pub fn classify(doc: &Document) -> TileList {
    classify_merged(doc, 0.0)
}

/// Default colour tolerance (CIE Lab distance) under which colours count as the same tile colour.
pub const DEFAULT_TOLERANCE: f32 = 8.0;

/// Map every tile colour to a representative colour: colours closer than `tol` (ΔE in Lab)
/// to a more frequent colour are merged into it, so slight shade variations become one tile colour.
pub fn merge_colours(doc: &Document, tol: f32) -> HashMap<Rgb, Rgb> {
    let mut counts: HashMap<Rgb, usize> = HashMap::new();
    for r in &doc.rows {
        for t in &r.tesserae {
            *counts.entry(r.color_of(t)).or_default() += 1;
        }
    }
    let mut cols: Vec<(Rgb, usize)> = counts.into_iter().collect();
    cols.sort_by(|a, b| b.1.cmp(&a.1).then((a.0 .0, a.0 .1, a.0 .2).cmp(&(b.0 .0, b.0 .1, b.0 .2))));
    let mut map = HashMap::new();
    // Gold, silver and mirror are materials of their own: never merged with a similar colour.
    cols.retain(|(c, _)| {
        let special = c.finish().is_some();
        if special {
            map.insert(*c, *c);
        }
        !special
    });
    if tol <= 0.0 {
        for (c, _) in cols {
            map.insert(c, c);
        }
        return map;
    }
    // Clusters: (lab sum weighted, weight, members); the centre follows the weighted mean.
    struct Cl {
        sum: [f32; 3],
        rgb: [f32; 3],
        n: f32,
        members: Vec<Rgb>,
    }
    let mut cls: Vec<Cl> = Vec::new();
    let tol2 = tol * tol;
    for (c, n) in cols {
        let l = crate::model::to_lab(c);
        let best = cls
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let m = [k.sum[0] / k.n, k.sum[1] / k.n, k.sum[2] / k.n];
                (i, (0..3).map(|j| (m[j] - l[j]).powi(2)).sum::<f32>())
            })
            .filter(|(_, d)| *d <= tol2)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let n = n as f32;
        match best {
            Some((i, _)) => {
                let k = &mut cls[i];
                for j in 0..3 {
                    k.sum[j] += l[j] * n;
                }
                k.rgb[0] += c.0 as f32 * n;
                k.rgb[1] += c.1 as f32 * n;
                k.rgb[2] += c.2 as f32 * n;
                k.n += n;
                k.members.push(c);
            }
            None => cls.push(Cl { sum: [l[0] * n, l[1] * n, l[2] * n], rgb: [c.0 as f32 * n, c.1 as f32 * n, c.2 as f32 * n], n, members: vec![c] }),
        }
    }
    for k in cls {
        let rep = Rgb((k.rgb[0] / k.n).round() as u8, (k.rgb[1] / k.n).round() as u8, (k.rgb[2] / k.n).round() as u8).plain();
        for m in k.members {
            map.insert(m, rep);
        }
    }
    map
}

/// Like `classify`, with similar colours merged (see `merge_colours`; `tol` 0 = exact colours).
pub fn classify_merged(doc: &Document, tol: f32) -> TileList {
    let merged = merge_colours(doc, tol);
    struct Acc {
        count: usize,
        area: f32,
        lens: Vec<f32>,
        wids: Vec<f32>,
        stock: f32,
        shapes: Vec<(f32, f32, Vec<V2>)>,
        members: Vec<(u64, usize)>,
    }
    let mut acc: HashMap<GroupKey, Acc> = HashMap::new();
    for r in &doc.rows {
        let stock = Stock::of(&r.params);
        let tapered = matches!(r.kind, RowKind::Stroke | RowKind::Polyline) && !r.closed;
        let first = r.tesserae.iter().map(|t| t.slot).min().unwrap_or(0);
        let last = r.tesserae.iter().map(|t| t.slot).max().unwrap_or(0);
        for (ti, t) in r.tesserae.iter().enumerate() {
            let tip = tapered && ((r.params.taper_start && t.slot == first && first == 0) || (r.params.taper_end && t.slot == last));
            let piece = analyse(&t.poly, &r.params, tip);
            let c = r.color_of(t);
            let key = GroupKey { color: merged.get(&c).copied().unwrap_or(c), stock, class: piece.class };
            let share = stock_share(&piece, stock);
            let e = acc.entry(key).or_insert_with(|| Acc { count: 0, area: 0.0, lens: Vec::new(), wids: Vec::new(), stock: 0.0, shapes: Vec::new(), members: Vec::new() });
            e.count += 1;
            e.area += piece.area;
            e.lens.push(piece.len);
            e.wids.push(piece.wid);
            e.stock += share;
            if e.shapes.len() < 64 {
                e.shapes.push((piece.len, piece.wid, piece.shape));
            }
            e.members.push((r.id, ti));
        }
    }

    let mut groups: Vec<TileGroup> = acc
        .into_iter()
        .map(|(key, mut a)| {
            let len = Stat::of(&mut a.lens);
            let wid = Stat::of(&mut a.wids);
            // The icon: the sampled piece closest to the median size.
            let icon = a
                .shapes
                .into_iter()
                .min_by(|x, y| {
                    let d = |s: &(f32, f32, Vec<V2>)| (s.0 - len.median).abs() + (s.1 - wid.median).abs();
                    d(x).total_cmp(&d(y))
                })
                .map(|s| s.2)
                .unwrap_or_default();
            TileGroup { key, count: a.count, area: a.area, len, wid, stock_tiles: a.stock, icon, members: a.members }
        })
        .collect();

    // Colours with the most pieces first.
    let mut per_colour: HashMap<Rgb, usize> = HashMap::new();
    for g in &groups {
        *per_colour.entry(g.key.color).or_default() += g.count;
    }
    let colour_rank = |c: Rgb| (std::cmp::Reverse(per_colour[&c]), c.0, c.1, c.2);
    groups.sort_by(|a, b| colour_rank(a.key.color).cmp(&colour_rank(b.key.color)).then(b.key.stock.cmp(&a.key.stock)).then(a.key.class.cmp(&b.key.class)));

    let mut colours: Vec<ColourTotal> = Vec::new();
    let mut cut_share: Vec<f32> = Vec::new();
    for g in &groups {
        let i = match colours.iter().position(|c| c.color == g.key.color && c.stock == g.key.stock) {
            Some(i) => i,
            None => {
                colours.push(ColourTotal { color: g.key.color, stock: g.key.stock, pieces: 0, full: 0, cut: 0, stock_tiles: 0 });
                cut_share.push(0.0);
                colours.len() - 1
            }
        };
        let c = &mut colours[i];
        c.pieces += g.count;
        if g.key.class.is_cut() {
            c.cut += g.count;
            cut_share[i] += g.stock_tiles;
        } else {
            c.full += g.count;
        }
    }
    for (c, s) in colours.iter_mut().zip(cut_share) {
        c.stock_tiles = c.full + (s - 1e-3).ceil().max(0.0) as usize;
    }

    let full: usize = groups.iter().filter(|g| !g.key.class.is_cut()).map(|g| g.count).sum();
    let pieces: usize = groups.iter().map(|g| g.count).sum();
    let cut_shapes = ShapeClass::ALL.iter().filter(|c| c.is_cut() && groups.iter().any(|g| g.key.class == **c)).count();
    let stock_sizes = groups.iter().map(|g| g.key.stock).collect::<HashSet<_>>().len();
    TileList {
        colour_count: per_colour.len(),
        area: groups.iter().map(|g| g.area).sum(),
        groups,
        colours,
        pieces,
        full,
        cut: pieces - full,
        cut_shapes,
        stock_sizes,
    }
}

/// A cheap fingerprint of what the tile list depends on (rows, pieces, colours, sizes).
pub fn fingerprint(doc: &Document) -> u64 {
    struct Fnv(u64);
    impl Fnv {
        fn u(&mut self, x: u64) {
            self.0 = (self.0 ^ x).wrapping_mul(0x0100_0000_01b3).rotate_left(5);
        }
        fn f(&mut self, x: f32) {
            self.u(x.to_bits() as u64);
        }
    }
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.u(doc.rows.len() as u64);
    for r in &doc.rows {
        h.u(r.id);
        h.u(r.tesserae.len() as u64);
        h.f(r.params.length);
        h.f(r.params.width);
        h.u(r.params.taper_start as u64 | (r.params.taper_end as u64) << 1);
        let c = |c: Rgb| (c.0 as u64) << 16 | (c.1 as u64) << 8 | c.2 as u64;
        h.u(c(r.base_color));
        for col in &r.colors {
            h.u(c(*col));
        }
        for t in &r.tesserae {
            h.u(t.slot as u64 | (t.poly.len() as u64) << 32);
            if let (Some(a), Some(b)) = (t.poly.first(), t.poly.get(t.poly.len() / 2)) {
                h.f(a.x);
                h.f(a.y);
                h.f(b.x - a.x);
                h.f(b.y - a.y);
            }
        }
    }
    h.0
}

// ----------------------------------------------------------------------------
// Text output: table, CSV, printable sheet

fn fmt_num(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 {
        format!("{:.0}", x)
    } else {
        format!("{:.1}", x)
    }
}

fn fmt_mm(x: f32) -> String {
    if x >= 9.95 {
        format!("{:.0}", x)
    } else {
        format!("{:.1}", x)
    }
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn tiles(n: usize) -> String {
    format!("{} tile{}", thousands(n), if n == 1 { "" } else { "s" })
}

/// The list as rows of text fields, header first.
fn table_rows(tl: &TileList, prepared: &HashSet<GroupKey>) -> Vec<Vec<String>> {
    let mut rows = vec![[
        "colour", "stock tile", "shape", "pieces", "length mm", "width mm", "length min", "length max", "width min", "width max", "area cm2", "stock tiles", "prepared",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect::<Vec<_>>()];
    for g in &tl.groups {
        rows.push(vec![
            g.key.color.name(),
            g.key.stock.label().replace(" mm", ""),
            g.key.class.label().to_string(),
            g.count.to_string(),
            format!("{:.1}", g.len.median),
            format!("{:.1}", g.wid.median),
            format!("{:.1}", g.len.min),
            format!("{:.1}", g.len.max),
            format!("{:.1}", g.wid.min),
            format!("{:.1}", g.wid.max),
            format!("{:.1}", g.area / 100.0),
            format!("{:.1}", g.stock_tiles),
            if prepared.contains(&g.key) { "yes".into() } else { String::new() },
        ]);
    }
    rows
}

pub fn to_tsv(tl: &TileList, prepared: &HashSet<GroupKey>) -> String {
    let mut s = String::new();
    for r in table_rows(tl, prepared) {
        s.push_str(&r.join("\t"));
        s.push('\n');
    }
    s
}

pub fn to_csv(tl: &TileList, prepared: &HashSet<GroupKey>) -> String {
    let mut s = String::new();
    for r in table_rows(tl, prepared) {
        let f: Vec<String> = r.iter().map(|x| if x.contains([',', '"', ' ']) { format!("\"{}\"", x.replace('"', "\"\"")) } else { x.clone() }).collect();
        s.push_str(&f.join(","));
        s.push_str("\r\n");
    }
    s
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32
}

/// A printable sheet: per colour a swatch and its shapes with icons, counts, sizes and a box to tick.
pub fn to_svg(tl: &TileList, title: &str) -> String {
    let w = 794.0f32; // A4 width at 96 dpi
    let line_h = 34.0f32;
    let mut body = String::new();
    let mut y = 40.0f32;
    let txt = |x: f32, y: f32, size: f32, weight: &str, fill: &str, s: &str| {
        format!("<text x=\"{x:.1}\" y=\"{y:.1}\" font-size=\"{size}\" font-weight=\"{weight}\" fill=\"{fill}\">{}</text>\n", xml(s))
    };
    // The title is a heading: Marcellus, regular weight, a little letter-spacing.
    body += &format!(
        "<text x=\"40\" y=\"{y:.1}\" font-family=\"{}\" font-size=\"24\" font-weight=\"400\" letter-spacing=\"0.03em\" fill=\"#222\">{}</text>\n",
        CSS_FONT_HEADING,
        xml(&format!("Tile list – {title}"))
    );
    y += 26.0;
    body += &txt(
        40.0,
        y,
        13.0,
        "400",
        "#555",
        &format!(
            "{} pieces · {} full tiles · {} cut in {} shapes · {} colours · {} stock tiles to prepare",
            thousands(tl.pieces),
            thousands(tl.full),
            thousands(tl.cut),
            tl.cut_shapes,
            tl.colour_count,
            thousands(tl.stock_total())
        ),
    );
    y += 22.0;
    let mut i = 0;
    while i < tl.groups.len() {
        let c = tl.groups[i].key.color;
        let s = tl.groups[i].key.stock;
        let end = tl.groups[i..].iter().position(|g| g.key.color != c || g.key.stock != s).map(|k| i + k).unwrap_or(tl.groups.len());
        let total = tl.colours.iter().find(|t| t.color == c && t.stock == s);
        y += 14.0;
        body += &format!("<line x1=\"40\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#ccc\"/>\n", y - 8.0, w - 40.0, y - 8.0);
        body += &format!("<rect x=\"40\" y=\"{:.1}\" width=\"26\" height=\"26\" rx=\"4\" fill=\"{}\" stroke=\"#888\"/>\n", y, c.to_hex());
        let head = match total {
            Some(t) => format!("{}  ·  {} pieces  ·  buy {} of {}", c.name(), thousands(t.pieces), tiles(t.stock_tiles), s.label()),
            None => c.name(),
        };
        body += &txt(76.0, y + 18.0, 15.0, "600", "#222", &head);
        y += 34.0;
        for g in &tl.groups[i..end] {
            // Tick box, icon, class, count, size, stock.
            body += &format!("<rect x=\"52\" y=\"{:.1}\" width=\"14\" height=\"14\" fill=\"none\" stroke=\"#666\"/>\n", y + 7.0);
            let (ix, iy, iw, ih) = (80.0f32, y + 2.0, 40.0f32, 24.0f32);
            let ref_l = s.len().max(g.len.max.min(s.len() * 3.0));
            let ref_w = s.wid().max(g.wid.median);
            let k = (iw / ref_l).min(ih / ref_w);
            let (cx, cy) = (ix + iw / 2.0, iy + ih / 2.0);
            body += &format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"#bbb\" stroke-dasharray=\"2 2\"/>\n",
                cx - s.len() * k / 2.0,
                cy - s.wid() * k / 2.0,
                s.len() * k,
                s.wid() * k
            );
            let pts: Vec<String> = g.icon.iter().map(|q| format!("{:.1},{:.1}", cx + q.x * k, cy + q.y * k)).collect();
            let stroke = if luminance(c) > 200.0 { "#777" } else { "#333" };
            body += &format!("<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"0.8\"/>\n", pts.join(" "), c.to_hex(), stroke);
            body += &txt(134.0, y + 19.0, 13.0, "600", "#222", g.key.class.label());
            body += &txt(270.0, y + 19.0, 13.0, "600", "#222", &format!("{} ×", thousands(g.count)));
            body += &txt(350.0, y + 19.0, 12.0, "400", "#444", &format!("≈ {} × {} mm", fmt_mm(g.len.median), fmt_mm(g.wid.median)));
            body += &txt(
                480.0,
                y + 19.0,
                11.0,
                "400",
                "#777",
                &format!("({}–{} × {}–{})", fmt_mm(g.len.min), fmt_mm(g.len.max), fmt_mm(g.wid.min), fmt_mm(g.wid.max)),
            );
            let stock = if g.key.class == ShapeClass::Full { tiles(g.count) } else { format!("from ≈ {}", tiles(g.stock_needed())) };
            body += &txt(620.0, y + 19.0, 12.0, "400", "#444", &stock);
            y += line_h;
        }
        i = end;
    }
    y += 30.0;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{y:.0}\" viewBox=\"0 0 {w:.0} {y:.0}\" font-family=\"{font}\">\n<rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n{body}</svg>\n", font = CSS_FONT_BODY
    )
}

// ----------------------------------------------------------------------------
// UI

pub struct TileListState {
    pub open: bool,
    /// Group by shape first (else by colour first).
    pub by_shape: bool,
    /// Groups the builder ticked off as prepared (kept while the group exists).
    pub prepared: HashSet<GroupKey>,
    /// The group whose pieces are selected on the canvas.
    pub highlighted: Option<GroupKey>,
    /// Merge similar colours (ΔE in Lab); 0 lists every exact colour.
    pub tolerance: f32,
    /// Layout pages of the building guide at half size instead of actual size.
    pub guide_half: bool,
    cache: Option<(u64, Arc<TileList>)>,
}

impl Default for TileListState {
    fn default() -> Self {
        TileListState { open: false, by_shape: false, prepared: HashSet::new(), highlighted: None, tolerance: DEFAULT_TOLERANCE, guide_half: false, cache: None }
    }
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Draw a piece outline inside `rect`, on the dashed outline of its stock tile at the same scale.
fn paint_icon(painter: &egui::Painter, rect: egui::Rect, g: &TileGroup) {
    let s = g.key.stock;
    let ref_l = s.len().max(g.len.median);
    let ref_w = s.wid().max(g.wid.median);
    let k = ((rect.width() - 2.0) / ref_l).min((rect.height() - 2.0) / ref_w);
    let c = rect.center();
    let stock = egui::Rect::from_center_size(c, egui::vec2(s.len() * k, s.wid() * k));
    painter.rect_stroke(stock, 1.0, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Middle);
    if g.icon.len() >= 3 {
        let pts: Vec<egui::Pos2> = g.icon.iter().map(|q| c + egui::vec2(q.x * k, q.y * k)).collect();
        let col = g.key.color;
        let edge = if luminance(col) < 60.0 { Color32::from_black_alpha(90) } else { Color32::from_black_alpha(150) };
        painter.add(egui::Shape::convex_polygon(pts, c32(col), Stroke::new(1.0, edge)));
    }
}

/// A cell of fixed width in a horizontal row.
fn cell<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(egui::vec2(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(w);
        add(ui)
    })
    .inner
}

enum Action {
    Select(GroupKey),
    Toggle(GroupKey),
}

impl MosaicApp {
    /// The classification of the current design, recomputed only when the design changed.
    pub fn tile_list_data(&mut self) -> Arc<TileList> {
        let fp = fingerprint(&self.doc) ^ (self.tile_list.tolerance.to_bits() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        if let Some((f, tl)) = &self.tile_list.cache {
            if *f == fp {
                return tl.clone();
            }
        }
        let tl = Arc::new(classify_merged(&self.doc, self.tile_list.tolerance));
        // Ticks of groups that no longer exist are dropped.
        let keys: HashSet<GroupKey> = tl.groups.iter().map(|g| g.key).collect();
        self.tile_list.prepared.retain(|k| keys.contains(k));
        if self.tile_list.highlighted.map(|k| !keys.contains(&k)).unwrap_or(false) {
            self.tile_list.highlighted = None;
        }
        self.tile_list.cache = Some((fp, tl.clone()));
        tl
    }

    /// The tile list: totals, stock per colour and every group of pieces (the Tiles stage).
    pub fn tile_list_ui(&mut self, ui: &mut egui::Ui) {
        let tl = self.tile_list_data();
        let mut action: Option<Action> = None;
        {
            let ui = &mut *ui;
            (|ui: &mut egui::Ui| {
                if tl.pieces == 0 {
                    ui.label(RichText::new("No tesserae yet. Draw some rows and the list of tiles to prepare appears here.").color(INK_MUTED));
                    return;
                }
                // Totals.
                ui.label(
                    RichText::new(format!("{} pieces · {} colours · {} stock tiles to prepare", thousands(tl.pieces), tl.colour_count, thousands(tl.stock_total())))
                        .font(egui::FontId::new(17.0, semibold()))
                        .color(INK),
                );
                ui.label(
                    RichText::new(format!(
                        "{} full tiles · {} cut pieces in {} shapes · {:.0} cm² of material{}",
                        thousands(tl.full),
                        thousands(tl.cut),
                        tl.cut_shapes,
                        tl.area / 100.0,
                        if tl.stock_sizes > 1 { format!(" · {} stock sizes", tl.stock_sizes) } else { String::new() }
                    ))
                    .color(INK_DIM),
                );
                egui::CollapsingHeader::new(RichText::new("Stock tiles to buy per colour").color(ACCENT_TEXT)).default_open(false).show(ui, |ui| {
                    ui.label(RichText::new("Full tiles plus the tiles the cut pieces are cut from (estimated by how many pieces fit on one tile). Add a few spare tiles for breakage.").size(12.0).color(INK_MUTED));
                    egui::ScrollArea::vertical().id_salt("tile-stock").max_height(160.0).show(ui, |ui| {
                        egui::Grid::new("tile-stock-grid").num_columns(4).spacing([10.0, 3.0]).show(ui, |ui| {
                            for c in &tl.colours {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                                crate::canvas::paint_swatch(ui.painter(), r, 3, c.color);
                                ui.painter().rect_stroke(r, 3, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Inside);
                                ui.label(RichText::new(c.color.name()).size(12.5).color(INK_DIM));
                                ui.label(RichText::new(format!("{} × {}", thousands(c.stock_tiles), c.stock.label())).strong());
                                ui.label(RichText::new(format!("{} full + {} cut pieces", thousands(c.full), thousands(c.cut))).size(12.0).color(INK_MUTED));
                                ui.end_row();
                            }
                        });
                    });
                });
                ui.add_space(2.0);
                // Controls.
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.tile_list.by_shape, false, "By colour → shape");
                    ui.selectable_value(&mut self.tile_list.by_shape, true, "By shape → colour");
                    ui.separator();
                    ui.label("Merge similar colours");
                    ui.add(egui::Slider::new(&mut self.tile_list.tolerance, 0.0..=25.0).step_by(1.0).custom_formatter(|v, _| if v == 0.0 { "off".into() } else { format!("ΔE {v:.0}") }))
                        .on_hover_text("Tiles whose colours differ by less than this count as one tile colour (slight shade variations of the same tile).\nOff: every exact colour is listed separately.");
                    ui.separator();
                    if ui.button("📋 Copy as table").on_hover_text("Copy the list tab-separated, to paste into a spreadsheet").clicked() {
                        ui.ctx().copy_text(to_tsv(&tl, &self.tile_list.prepared));
                        self.flash("Tile list copied");
                    }
                    if ui.button("Export CSV…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("CSV table", &["csv"]).set_file_name(format!("{} tiles.csv", self.doc.name)).save_file() {
                            match std::fs::write(&p, to_csv(&tl, &self.tile_list.prepared)) {
                                Ok(()) => self.flash(format!("Tile list saved to {}", p.display())),
                                Err(e) => self.flash(format!("Could not save the tile list: {e}")),
                            }
                        }
                    }
                    if ui.button("Printable sheet (SVG)…").on_hover_text("A sheet with swatches, shape drawings, counts and boxes to tick, to print from a browser").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("SVG drawing", &["svg"]).set_file_name(format!("{} tiles.svg", self.doc.name)).save_file() {
                            match std::fs::write(&p, to_svg(&tl, &self.doc.name)) {
                                Ok(()) => self.flash(format!("Tile sheet saved to {}", p.display())),
                                Err(e) => self.flash(format!("Could not save the sheet: {e}")),
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, "Building guide (PDF)…", 190.0)
                        .on_hover_text("An A4 document to lay the mosaic from: an overview with numbered pages, the tiles of each colour for every page, then the pages with every tile")
                        .clicked()
                    {
                        self.export_guide();
                    }
                    let half = &mut self.tile_list.guide_half;
                    ui.selectable_value(half, false, "Actual size").on_hover_text("1:1 – lay the tiles straight on the printed pages");
                    ui.selectable_value(half, true, "Half size").on_hover_text("1:2 – about a quarter of the pages, to look at beside the board");
                    let n = crate::guide::Plan::new(&self.doc, if *half { 2.0 } else { 1.0 }).pages();
                    ui.label(RichText::new(format!("{n} layout page{}", if n == 1 { "" } else { "s" })).size(12.0).color(INK_MUTED));
                });
                let done = tl.groups.iter().filter(|g| self.tile_list.prepared.contains(&g.key)).count();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{done} of {} groups prepared", tl.groups.len())).size(12.0).color(INK_MUTED));
                    if done > 0 && ui.small_button("Clear ticks").clicked() {
                        self.tile_list.prepared.clear();
                    }
                    ui.label(RichText::new("· click a shape to select its pieces on the board").size(12.0).color(INK_MUTED));
                });
                ui.separator();

                // The order of the lines.
                let mut order: Vec<&TileGroup> = tl.groups.iter().collect();
                if self.tile_list.by_shape {
                    let pos = |g: &TileGroup| tl.colours.iter().position(|c| c.color == g.key.color).unwrap_or(0);
                    order.sort_by_key(|g| (g.key.class, std::cmp::Reverse(g.key.stock), pos(g)));
                }
                let multi_stock = tl.stock_sizes > 1;
                let widths = [24.0, 22.0, 70.0, 40.0, 150.0, 56.0, 130.0, 110.0];
                egui::ScrollArea::vertical().id_salt("tile-list").auto_shrink([false, false]).show(ui, |ui| {
                    // Column heads.
                    ui.horizontal(|ui| {
                        let heads = ["", "", "Colour", "", "Shape", "Pieces", "Size (median)", "Stock tiles"];
                        for (h, w) in heads.iter().zip(widths) {
                            cell(ui, w, |ui| ui.label(RichText::new(*h).size(12.0).color(INK_MUTED)));
                        }
                    });
                    let mut last_section: Option<(Rgb, Stock, ShapeClass)> = None;
                    for g in order {
                        // Section heads.
                        let section = if self.tile_list.by_shape { (Rgb(0, 0, 0), g.key.stock, g.key.class) } else { (g.key.color, g.key.stock, ShapeClass::Full) };
                        if last_section != Some(section) {
                            last_section = Some(section);
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if self.tile_list.by_shape {
                                    let n: usize = tl.groups.iter().filter(|x| x.key.class == g.key.class && x.key.stock == g.key.stock).map(|x| x.count).sum();
                                    let st: f32 = tl.groups.iter().filter(|x| x.key.class == g.key.class && x.key.stock == g.key.stock).map(|x| x.stock_tiles).sum();
                                    ui.label(heading_text(g.key.class.label(), 16.0).color(ACCENT_TEXT)).on_hover_text(g.key.class.hint());
                                    let mut info = format!("{} pieces", thousands(n));
                                    if multi_stock {
                                        info += &format!(" · stock {}", g.key.stock.label());
                                    }
                                    if g.key.class.is_cut() {
                                        info += &format!(" · from ≈ {}", tiles((st - 1e-3).ceil().max(0.0) as usize));
                                    }
                                    ui.label(RichText::new(info).size(12.5).color(INK_DIM));
                                } else {
                                    let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::hover());
                                    crate::canvas::paint_swatch(ui.painter(), r, 4, g.key.color);
                                    ui.painter().rect_stroke(r, 4, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Inside);
                                    ui.label(RichText::new(g.key.color.name()).font(egui::FontId::new(15.0, semibold())).color(ACCENT_TEXT));
                                    if let Some(t) = tl.colours.iter().find(|c| c.color == g.key.color && c.stock == g.key.stock) {
                                        ui.label(
                                            RichText::new(format!("{} pieces · buy {} of {}", thousands(t.pieces), tiles(t.stock_tiles), t.stock.label()))
                                                .size(12.5)
                                                .color(INK_DIM),
                                        );
                                    }
                                }
                            });
                        }
                        let done = self.tile_list.prepared.contains(&g.key);
                        let selected = self.tile_list.highlighted == Some(g.key);
                        let dim = |c: Color32| if done { c.gamma_multiply(0.45) } else { c };
                        ui.horizontal(|ui| {
                            cell(ui, widths[0], |ui| {
                                let mut d = done;
                                if ui.checkbox(&mut d, "").on_hover_text("Prepared (bought, sorted, cut)").changed() {
                                    action = Some(Action::Toggle(g.key));
                                }
                            });
                            cell(ui, widths[1], |ui| {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                                crate::canvas::paint_swatch(ui.painter(), r, 3, g.key.color);
                                ui.painter().rect_stroke(r, 3, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Inside);
                            });
                            cell(ui, widths[2], |ui| ui.label(RichText::new(g.key.color.name()).size(12.5).color(dim(INK_DIM))));
                            cell(ui, widths[3], |ui| {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(36.0, 24.0), Sense::hover());
                                paint_icon(ui.painter(), r, g);
                            });
                            cell(ui, widths[4], |ui| {
                                let mut t = RichText::new(g.key.class.label()).color(dim(INK));
                                if done {
                                    t = t.strikethrough();
                                }
                                let mut resp = ui.selectable_label(selected, t).on_hover_text(format!("{}\nClick to select these pieces on the board.", g.key.class.hint()));
                                if multi_stock && !self.tile_list.by_shape {
                                    resp = resp.on_hover_text(format!("Stock tile {}", g.key.stock.label()));
                                }
                                if resp.clicked() {
                                    action = Some(Action::Select(g.key));
                                }
                            });
                            cell(ui, widths[5], |ui| ui.label(RichText::new(thousands(g.count)).strong().color(dim(INK))));
                            cell(ui, widths[6], |ui| {
                                ui.label(RichText::new(format!("{} × {} mm", fmt_mm(g.len.median), fmt_mm(g.wid.median))).color(dim(INK_DIM))).on_hover_text(format!(
                                    "Length {}–{} mm, width {}–{} mm\n{:.1} cm² in all",
                                    fmt_mm(g.len.min),
                                    fmt_mm(g.len.max),
                                    fmt_mm(g.wid.min),
                                    fmt_mm(g.wid.max),
                                    g.area / 100.0
                                ));
                            });
                            cell(ui, widths[7], |ui| {
                                let (text, hover) = if g.key.class == ShapeClass::Full {
                                    (format!("{}", thousands(g.count)), format!("Uncut tiles of {}", g.key.stock.label()))
                                } else {
                                    let per = g.count as f32 / g.stock_tiles.max(1e-3);
                                    (
                                        format!("≈ {}", thousands(g.stock_needed())),
                                        format!("Cut from about {:.1} tiles of {} (≈ {:.1} pieces per tile)", g.stock_tiles, g.key.stock.label(), per),
                                    )
                                };
                                ui.label(RichText::new(text).color(dim(INK_DIM))).on_hover_text(hover);
                            });
                        });
                    }
                });
            })(ui);
        }
        match action {
            Some(Action::Toggle(k)) => {
                if !self.tile_list.prepared.remove(&k) {
                    self.tile_list.prepared.insert(k);
                }
            }
            Some(Action::Select(k)) => {
                if self.tile_list.highlighted == Some(k) {
                    self.tile_list.highlighted = None;
                    self.selection = Selection::default();
                } else if let Some(g) = tl.groups.iter().find(|g| g.key == k) {
                    self.tile_list.highlighted = Some(k);
                    self.selection = Selection { tiles: g.members.clone(), ..Default::default() };
                    self.on_selection_changed();
                    self.flash(format!("{} {} pieces in {} selected", thousands(g.count), g.key.class.label().to_lowercase(), g.key.color.name()));
                }
            }
            None => {}
        }
    }

    /// A short summary (counts of full tiles and cut pieces) with a button that opens the list.
    pub fn tile_list_summary_ui(&mut self, ui: &mut egui::Ui) {
        let tl = self.tile_list_data();
        if tl.pieces == 0 {
            ui.label(RichText::new("No tesserae yet.").size(12.0).color(INK_MUTED));
        } else {
            ui.label(
                RichText::new(format!(
                    "{} pieces · {} full tiles · {} cut in {} shape{} · {} colour{}",
                    thousands(tl.pieces),
                    thousands(tl.full),
                    thousands(tl.cut),
                    tl.cut_shapes,
                    if tl.cut_shapes == 1 { "" } else { "s" },
                    tl.colour_count,
                    if tl.colour_count == 1 { "" } else { "s" }
                ))
                .size(12.5)
                .color(INK_DIM),
            );
            ui.label(RichText::new(format!("≈ {} stock tiles to prepare", thousands(tl.stock_total()))).size(12.0).color(INK_MUTED));
        }
        if ui.button("▦ Open tile list").on_hover_text("All pieces sorted by colour and shape, to buy, sort and pre-cut the tiles").clicked() {
            self.tile_list.open = true;
        }
    }
}

// ----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn rect(x: f32, y: f32, l: f32, w: f32) -> Vec<V2> {
        vec![v2(x, y), v2(x + l, y), v2(x + l, y + w), v2(x, y + w)]
    }

    #[test]
    fn gold_is_not_merged_with_a_similar_colour() {
        let gold = Finish::Gold.color();
        let near = gold.plain();
        let mut d = Document::default();
        for (y, c) in [(50.0, gold), (80.0, near)] {
            d.add_row(RowKind::Polyline, vec![v2(0.0, y), v2(100.0, y)], false, RowParams::default(), None, &ColorSource { base: c, ..Default::default() });
        }
        let m = merge_colours(&d, 20.0);
        assert_eq!(m[&gold], gold);
        assert_eq!(m[&near].finish(), None);
    }

    #[test]
    fn similar_colours_merge() {
        let mut d = Document::default();
        d.rows.clear();
        let p = RowParams::default();
        let src = ColorSource { mode: ColorMode::Manual, base: Rgb(100, 120, 140), ..Default::default() };
        d.add_row(RowKind::Stroke, vec![v2(10.0, 20.0), v2(150.0, 20.0)], false, p.clone(), None, &src);
        let n = d.rows[0].tesserae.len();
        for (i, c) in d.rows[0].colors.iter_mut().enumerate() {
            *c = if i % 2 == 0 { Rgb(100, 120, 140) } else { Rgb(103, 121, 138) };
        }
        let exact = classify_merged(&d, 0.0);
        let merged = classify_merged(&d, DEFAULT_TOLERANCE);
        assert_eq!(exact.colour_count, 2);
        assert_eq!(merged.colour_count, 1);
        assert_eq!(merged.pieces, n);
    }

    #[test]
    fn straight_row_is_all_full_tiles() {
        for irr in [0.0, 0.25] {
            let mut d = Document::default();
            let p = RowParams { irregularity: irr, ..Default::default() };
            d.add_row(RowKind::Polyline, vec![v2(10.0, 30.0), v2(400.0, 30.0)], false, p, None, &ColorSource::default());
            let tl = classify(&d);
            assert!(tl.pieces > 20);
            assert_eq!(tl.pieces, d.tessera_count());
            assert_eq!(tl.full, tl.pieces, "irregularity {irr}: {:?}", tl.groups.iter().map(|g| (g.key.class, g.count)).collect::<Vec<_>>());
            assert_eq!(tl.stock_total(), tl.pieces);
        }
    }

    #[test]
    fn hand_made_pieces_get_their_classes() {
        let mut d = Document::default();
        let p = RowParams { length: 12.0, width: 10.0, length_min: 8.0, length_max: 12.0, ..Default::default() }; // stock 12 × 10
        let pieces = vec![
            rect(0.0, 0.0, 12.0, 10.0),                                              // full
            rect(20.0, 0.0, 6.0, 10.0),                                              // cut rectangle
            vec![v2(40.0, 0.0), v2(52.0, 0.0), v2(47.0, 10.0), v2(40.0, 10.0)],      // angled cut
            vec![v2(60.0, 0.0), v2(72.0, 1.5), v2(72.0, 8.5), v2(60.0, 10.0)],       // wedge
            vec![v2(80.0, 0.0), v2(92.0, 0.0), v2(92.0, 6.0), v2(88.0, 10.0), v2(80.0, 10.0)], // corner cut
            vec![v2(100.0, 0.0), v2(112.0, 0.0), v2(104.0, 10.0)],                   // triangle
            vec![v2(120.0, 0.0), v2(120.0, 6.0), v2(134.0, 3.0)],                    // needle
            vec![v2(140.0, 2.0), v2(146.0, 0.0), v2(152.0, 3.0), v2(151.0, 9.0), v2(144.0, 10.0), v2(140.0, 7.0)], // polygon
            rect(160.0, 0.0, 4.0, 3.0),                                              // small
            // Full tile on a curve: a middle point and a 1 mm nip at one corner.
            vec![v2(180.0, 0.0), v2(186.0, 0.3), v2(192.0, 0.0), v2(192.0, 9.0), v2(191.0, 10.0), v2(180.0, 10.0)],
        ];
        d.add_cut_row(pieces, p, None, &ColorSource::default());
        let want = [
            ShapeClass::Full,
            ShapeClass::CutRect,
            ShapeClass::AngledEnd,
            ShapeClass::Wedge,
            ShapeClass::CornerCut,
            ShapeClass::Triangle,
            ShapeClass::Pointed,
            ShapeClass::Polygon,
            ShapeClass::Small,
            ShapeClass::Full,
        ];
        let r = &d.rows[0];
        for (t, w) in r.tesserae.iter().zip(want) {
            let got = analyse(&t.poly, &r.params, false);
            assert_eq!(got.class, w, "piece {:?} → {:?}", t.poly, got);
        }
        let tl = classify(&d);
        assert_eq!(tl.pieces, d.tessera_count());
        assert_eq!(tl.full, 2);
        assert_eq!(tl.cut_shapes, 8);
        // Two half tiles come from one stock tile.
        let cut = tl.groups.iter().find(|g| g.key.class == ShapeClass::CutRect).unwrap();
        assert!((cut.stock_tiles - 0.5).abs() < 1e-4, "{}", cut.stock_tiles);
    }

    #[test]
    fn tapered_rows_have_pointed_tips() {
        let mut d = Document::default();
        let p = RowParams { taper_start: true, taper_end: true, ..Default::default() };
        d.add_row(RowKind::Polyline, vec![v2(10.0, 30.0), v2(200.0, 30.0)], false, p, None, &ColorSource::default());
        let tl = classify(&d);
        assert_eq!(tl.count_of(ShapeClass::Pointed), 2, "{:?}", tl.groups.iter().map(|g| (g.key.class, g.count)).collect::<Vec<_>>());
        assert!(tl.count_of(ShapeClass::Wedge) >= 2);
        assert_eq!(tl.pieces, d.tessera_count());
    }

    #[test]
    fn trimmed_and_gap_pieces_are_cut_shapes() {
        // Two rows with a wide gap between them, filled with pieces cut to fit, and a row laid
        // across at an angle that gets trimmed against the first.
        let mut d = Document { width_mm: 200.0, height_mm: 60.0, ..Default::default() };
        let p = RowParams::default();
        let src = ColorSource::default();
        d.add_row(RowKind::Polyline, vec![v2(0.0, 5.75), v2(200.0, 5.75)], false, p.clone(), Some(u64::MAX), &src);
        d.add_row(RowKind::Polyline, vec![v2(0.0, 54.25), v2(200.0, 54.25)], false, p.clone(), Some(u64::MAX), &src);
        let poly = d.board_poly();
        d.fill_gaps(&poly, Some(u64::MAX), &p, &src);
        let cut_ids: Vec<u64> = d.rows.iter().filter(|r| r.kind == RowKind::Cut).map(|r| r.id).collect();
        assert!(!cut_ids.is_empty());
        d.add_row(RowKind::Polyline, vec![v2(20.0, -20.0), v2(60.0, 80.0)], false, p.clone(), Some(u64::MAX), &src);
        let tl = classify(&d);
        assert_eq!(tl.pieces, d.tessera_count());
        let in_cut: usize = tl.groups.iter().map(|g| g.members.iter().filter(|m| cut_ids.contains(&m.0)).count()).sum();
        let cut_full: usize = tl.groups.iter().filter(|g| g.key.class == ShapeClass::Full).map(|g| g.members.iter().filter(|m| cut_ids.contains(&m.0)).count()).sum();
        assert!(cut_full * 2 < in_cut, "gap pieces mostly cut shapes: {cut_full} of {in_cut} full");
        assert!(tl.cut_shapes >= 3, "{:?}", tl.groups.iter().map(|g| (g.key.class, g.count)).collect::<Vec<_>>());
        // Stock covers at least the area of the pieces.
        let stock_area: f32 = tl.colours.iter().map(|c| c.stock_tiles as f32 * c.stock.area()).sum();
        assert!(stock_area >= tl.area);
        // The cache key changes with the design.
        let f0 = fingerprint(&d);
        d.rows[0].colors[0] = Rgb(1, 2, 3);
        assert_ne!(f0, fingerprint(&d));
    }

    fn print(tl: &TileList, name: &str) {
        eprintln!("== {name}: {} pieces, {} full, {} cut in {} shapes, {} colours, {} stock tiles", tl.pieces, tl.full, tl.cut, tl.cut_shapes, tl.colour_count, tl.stock_total());
        for c in ShapeClass::ALL {
            let n = tl.count_of(c);
            if n > 0 {
                eprintln!("   {:<14} {:>6}  {:>5.1}%", c.label(), n, n as f32 * 100.0 / tl.pieces as f32);
            }
        }
        for g in tl.groups.iter().take(14) {
            eprintln!(
                "   {} {:<9} {:<14} {:>5}  {:>5.1}×{:<5.1} ({:.1}-{:.1} × {:.1}-{:.1})  stock {:.1}",
                g.key.color.to_hex(),
                g.key.stock.label(),
                g.key.class.label(),
                g.count,
                g.len.median,
                g.wid.median,
                g.len.min,
                g.len.max,
                g.wid.min,
                g.wid.max,
                g.stock_tiles
            );
        }
    }

    fn shots() -> std::path::PathBuf {
        let d = std::env::var_os("TILES_SHOTS").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("mosaic-tiles"));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    /// Like the app's sample leaf: contour rows in a leaf, a tapered vein, tendrils and a frame.
    fn sample_leaf() -> Document {
        let mut doc = Document { name: "Sample leaf".into(), width_mm: 600.0, height_mm: 400.0, palette: palette_presets().remove(0), ..Default::default() };
        let (cx, cy, len, wid) = (300.0f32, 200.0f32, 380.0f32, 170.0f32);
        let tilt = -0.18f32;
        let n = 48;
        let mut leaf = Vec::new();
        for i in 0..=n {
            let t = i as f32 / n as f32;
            leaf.push(v2(-len / 2.0 + t * len, -(wid / 2.0) * (std::f32::consts::PI * t).sin() * (1.0 - 0.35 * t)));
        }
        for i in (1..n).rev() {
            let t = i as f32 / n as f32;
            leaf.push(v2(-len / 2.0 + t * len, (wid / 2.0) * (std::f32::consts::PI * t).sin() * (1.0 - 0.15 * t) * 0.85));
        }
        let leaf: Vec<V2> = leaf.iter().map(|p| v2(cx, cy) + p.rotate(tilt)).collect();
        let leaf_id = doc.new_id();
        doc.shapes.push(Shape { id: leaf_id, kind: ShapeKind::Freehand, poly: leaf.clone() });
        let base = RowParams { length: 14.0, width: 11.0, gap: 1.6, length_min: 10.0, length_max: 18.0, width_min: 8.0, width_max: 13.0, irregularity: 0.3, ..Default::default() };
        let src = |hex: &str| ColorSource { mode: ColorMode::Shades, base: Rgb::hex(hex), ..Default::default() };
        let vein: Vec<V2> = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            v2(cx, cy) + v2(-len / 2.0 + 8.0 + t * (len - 30.0), -10.0 * (std::f32::consts::PI * t).sin()).rotate(tilt)
        }).collect();
        doc.add_row(RowKind::Stroke, vein, false, RowParams { width: 8.0, taper_start: true, taper_end: true, ..base.clone() }, Some(leaf_id), &src("#d4efe2"));
        for (i, (path, closed)) in contour_paths(&leaf, &base, 12).into_iter().enumerate() {
            doc.add_row(RowKind::Polyline, path, closed, base.clone(), Some(leaf_id), &src(if i % 2 == 0 { "#3e6b55" } else { "#5f8f7e" }));
        }
        let tp = RowParams { width: 9.0, length: 12.0, taper_start: true, taper_end: true, ..base.clone() };
        for (dx, dy, s) in [(70.0f32, 70.0f32, 1.0f32), (520.0, 330.0, -1.0)] {
            let pts: Vec<V2> = (0..=10).map(|i| {
                let t = i as f32 / 10.0;
                let a = t * 4.2;
                let r = 70.0 * (1.0 - t * 0.7);
                v2(dx + s * (t * 90.0 + r * a.cos() * 0.6), dy + s * (r * a.sin() * 0.6))
            }).collect();
            doc.add_row(RowKind::Stroke, pts, false, tp.clone(), None, &src("#6b4033"));
        }
        let bp = RowParams { length: 16.0, width: 14.0, length_min: 12.0, length_max: 20.0, width_min: 10.0, width_max: 16.0, ..base.clone() };
        let board = doc.board_poly();
        for (path, closed) in contour_paths(&board, &bp, 3) {
            doc.add_row(RowKind::Polyline, path, closed, bp.clone(), Some(u64::MAX), &src("#d7bd8f"));
        }
        doc
    }

    /// No piece of the edges-first fill is larger than the tile size set for it.
    #[test]
    fn art_fill_pieces_fit_on_one_tile() {
        let d = art_doc();
        let p = RowParams::default();
        let mut bad = 0;
        let mut n = 0;
        for r in &d.rows {
            for t in &r.tesserae {
                n += 1;
                if !crate::model::fits_tile(&t.poly, p.length, p.width, 0.05) {
                    bad += 1;
                }
            }
        }
        assert!(n > 100);
        assert_eq!(bad, 0, "{bad} of {n} pieces are larger than a {}×{} mm tile", p.length, p.width);
    }

    fn art_doc() -> Document {
        let (w, h) = (400u32, 300u32);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32, y as f32);
                let r = ((fx - 150.0).powi(2) + (fy - 150.0).powi(2)).sqrt();
                let line = (fy - (60.0 + fx * 0.45)).abs() < 3.0 && fx > 230.0;
                let c: [u8; 3] = if (60.0..100.0).contains(&r) {
                    [150, 40, 30]
                } else if r < 60.0 {
                    [235, 205, 120]
                } else if line {
                    [30, 25, 20]
                } else {
                    let t = fx / w as f32;
                    [(200.0 - 60.0 * t) as u8, (215.0 - 50.0 * t) as u8, (230.0 - 20.0 * t) as u8]
                };
                rgb.extend_from_slice(&c);
            }
        }
        let px = PhotoPixels { w, h, rgb };
        let mut d = Document { name: "Art shapes".into(), width_mm: 400.0, height_mm: 300.0, ..Default::default() };
        d.palette = palette_presets().remove(1);
        let reference = ReferenceImage { path: String::new(), opacity: 1.0, offset: v2(0.0, 0.0), width_mm: 400.0, visible: false, on_top: false, adjust: Default::default() };
        d.reference = Some(reference.clone());
        d.photo = Some(Arc::new(px.clone()));
        let pal = d.palette.colors.clone();
        let src = ColorSource { mode: ColorMode::Photo, base: Rgb(128, 128, 128), palette: &pal, photo: Some((&px, &reference)), snap: true };
        let poly = d.board_poly();
        d.art_fill(&poly, u64::MAX, &RowParams::default(), &Default::default(), &src, &px, &reference);
        d
    }

    #[test]
    #[ignore]
    fn scenario_tile_list() {
        for (name, d) in [("sample_leaf", sample_leaf()), ("art_shapes", art_doc())] {
            let t0 = std::time::Instant::now();
            let tl = classify(&d);
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            print(&tl, name);
            eprintln!("   classified in {ms:.1} ms");
            assert_eq!(tl.pieces, d.tessera_count());
            assert!(tl.full > 0 && tl.cut > 0);
            for c in ShapeClass::ALL {
                assert!(tl.count_of(c) * 10 < tl.pieces * 9, "{name}: almost everything is {:?}", c);
            }
            std::fs::write(shots().join(format!("tiles_{name}.svg")), to_svg(&tl, &d.name)).unwrap();
            std::fs::write(shots().join(format!("tiles_{name}.csv")), to_csv(&tl, &HashSet::new())).unwrap();
            // The board coloured by shape class, to check the classes by eye.
            let mut by_class = d.clone();
            let pal = [[230, 230, 230], [120, 180, 255], [255, 170, 60], [250, 90, 90], [170, 120, 250], [60, 200, 120], [255, 240, 80], [40, 120, 60], [20, 20, 20]];
            for g in &tl.groups {
                let k = ShapeClass::ALL.iter().position(|c| *c == g.key.class).unwrap();
                for &(id, ti) in &g.members {
                    let r = &mut by_class.rows[d.row_index(id).unwrap()];
                    let slot = r.tesserae[ti].slot;
                    if r.colors.len() <= slot {
                        r.colors.resize(slot + 1, r.base_color);
                    }
                    r.colors[slot] = Rgb(pal[k][0], pal[k][1], pal[k][2]);
                }
            }
            crate::scenarios::save(&by_class, &format!("tiles_{name}_classes"), 2.0);
        }
    }
}
