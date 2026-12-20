//! Small 2D geometry toolkit used by the mosaic engine.
//! All document coordinates are in millimetres.

use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: V2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l < 1e-9 {
            v2(1.0, 0.0)
        } else {
            v2(self.x / l, self.y / l)
        }
    }
    /// Left-hand perpendicular (rotated +90°).
    pub fn perp(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn dist(self, o: V2) -> f32 {
        (self - o).len()
    }
    pub fn lerp(self, o: V2, t: f32) -> V2 {
        self + (o - self) * t
    }
    pub fn rotate(self, angle: f32) -> V2 {
        let (s, c) = angle.sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, s: f32) -> V2 {
        v2(self.x * s, self.y * s)
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: V2,
    pub max: V2,
}

impl Bounds {
    pub fn of(pts: &[V2]) -> Bounds {
        let mut b = Bounds {
            min: v2(f32::MAX, f32::MAX),
            max: v2(f32::MIN, f32::MIN),
        };
        for p in pts {
            b.min.x = b.min.x.min(p.x);
            b.min.y = b.min.y.min(p.y);
            b.max.x = b.max.x.max(p.x);
            b.max.y = b.max.y.max(p.y);
        }
        b
    }
    pub fn overlaps(&self, o: &Bounds) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
    pub fn center(&self) -> V2 {
        (self.min + self.max) * 0.5
    }
    pub fn from_two(a: V2, b: V2) -> Bounds {
        Bounds {
            min: v2(a.x.min(b.x), a.y.min(b.y)),
            max: v2(a.x.max(b.x), a.y.max(b.y)),
        }
    }
    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

/// Signed area (positive = counter-clockwise in a y-up frame).
pub fn signed_area(poly: &[V2]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..n {
        let p = poly[i];
        let q = poly[(i + 1) % n];
        a += p.cross(q);
    }
    a * 0.5
}

pub fn area(poly: &[V2]) -> f32 {
    signed_area(poly).abs()
}

pub fn centroid(poly: &[V2]) -> V2 {
    let n = poly.len();
    if n == 0 {
        return V2::default();
    }
    let a = signed_area(poly);
    if a.abs() < 1e-6 {
        let mut s = V2::default();
        for p in poly {
            s = s + *p;
        }
        return s * (1.0 / n as f32);
    }
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let p = poly[i];
        let q = poly[(i + 1) % n];
        let c = p.cross(q);
        cx += (p.x + q.x) * c;
        cy += (p.y + q.y) * c;
    }
    v2(cx / (6.0 * a), cy / (6.0 * a))
}

pub fn point_in_polygon(p: V2, poly: &[V2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if (a.y > p.y) != (b.y > p.y) {
            let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

pub fn dist_point_segment(p: V2, a: V2, b: V2) -> f32 {
    let ab = b - a;
    let l2 = ab.dot(ab);
    if l2 < 1e-12 {
        return p.dist(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.dist(a + ab * t)
}

pub fn dist_point_polyline(p: V2, line: &[V2], closed: bool) -> f32 {
    if line.is_empty() {
        return f32::MAX;
    }
    if line.len() == 1 {
        return p.dist(line[0]);
    }
    let mut best = f32::MAX;
    for i in 0..line.len() - 1 {
        best = best.min(dist_point_segment(p, line[i], line[i + 1]));
    }
    if closed {
        best = best.min(dist_point_segment(p, line[line.len() - 1], line[0]));
    }
    best
}

pub fn polyline_length(line: &[V2]) -> f32 {
    line.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// Resample a polyline at an even spacing.
pub fn resample(line: &[V2], spacing: f32) -> Vec<V2> {
    if line.len() < 2 {
        return line.to_vec();
    }
    let mut out = vec![line[0]];
    let mut carry = 0.0f32;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let seg = a.dist(b);
        if seg < 1e-9 {
            continue;
        }
        let mut t = spacing - carry;
        while t <= seg {
            out.push(a.lerp(b, t / seg));
            t += spacing;
        }
        carry = seg - (t - spacing);
    }
    let last = *line.last().unwrap();
    if out.last().unwrap().dist(last) > spacing * 0.25 {
        out.push(last);
    } else {
        *out.last_mut().unwrap() = last;
    }
    out
}

/// Laplacian smoothing that keeps the end points fixed.
pub fn smooth(line: &[V2], passes: usize, closed: bool) -> Vec<V2> {
    let mut pts = line.to_vec();
    let n = pts.len();
    if n < 3 {
        return pts;
    }
    for _ in 0..passes {
        let prev = pts.clone();
        for i in 0..n {
            if !closed && (i == 0 || i == n - 1) {
                continue;
            }
            let a = prev[(i + n - 1) % n];
            let b = prev[(i + 1) % n];
            pts[i] = prev[i] * 0.5 + (a + b) * 0.25;
        }
    }
    pts
}

/// Ramer–Douglas–Peucker simplification.
pub fn simplify(line: &[V2], eps: f32) -> Vec<V2> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0usize, line.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        let mut best = 0.0;
        let mut idx = 0;
        for i in s + 1..e {
            let d = dist_point_segment(line[i], line[s], line[e]);
            if d > best {
                best = d;
                idx = i;
            }
        }
        if best > eps && idx > 0 {
            keep[idx] = true;
            stack.push((s, idx));
            stack.push((idx, e));
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Centripetal-ish Catmull–Rom spline through control points.
pub fn catmull_rom(ctrl: &[V2], steps_per_seg: usize) -> Vec<V2> {
    if ctrl.len() < 3 {
        return ctrl.to_vec();
    }
    let n = ctrl.len();
    let mut out = Vec::with_capacity(n * steps_per_seg);
    for i in 0..n - 1 {
        let p0 = if i == 0 { ctrl[0] * 2.0 - ctrl[1] } else { ctrl[i - 1] };
        let p1 = ctrl[i];
        let p2 = ctrl[i + 1];
        let p3 = if i + 2 < n { ctrl[i + 2] } else { ctrl[n - 1] * 2.0 - ctrl[n - 2] };
        for s in 0..steps_per_seg {
            let t = s as f32 / steps_per_seg as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let p = (p1 * 2.0
                + (p2 - p0) * t
                + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                + (p3 - p0 + p1 * 3.0 - p2 * 3.0) * t3)
                * 0.5;
            out.push(p);
        }
    }
    out.push(ctrl[n - 1]);
    out
}

/// Unit tangents for each point of a polyline.
pub fn tangents(line: &[V2], closed: bool) -> Vec<V2> {
    let n = line.len();
    (0..n)
        .map(|i| {
            let a = if i == 0 {
                if closed { line[n - 1] } else { line[0] }
            } else {
                line[i - 1]
            };
            let b = if i == n - 1 {
                if closed { line[0] } else { line[n - 1] }
            } else {
                line[i + 1]
            };
            (b - a).norm()
        })
        .collect()
}

/// Offset a polyline along its left normal by `d` (negative = right side).
pub fn offset_polyline(line: &[V2], d: f32, closed: bool) -> Vec<V2> {
    let t = tangents(line, closed);
    line.iter().zip(t).map(|(p, t)| *p + t.perp() * d).collect()
}

/// Clip a polygon (any shape) against a convex polygon using Sutherland–Hodgman.
/// Returns the intersection.
pub fn clip_by_convex(subject: &[V2], convex: &[V2]) -> Vec<V2> {
    let mut out = subject.to_vec();
    let n = convex.len();
    if n < 3 {
        return Vec::new();
    }
    let ccw = signed_area(convex) > 0.0;
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let a = convex[i];
        let b = convex[(i + 1) % n];
        let inside = |p: V2| {
            let c = (b - a).cross(p - a);
            if ccw { c >= 0.0 } else { c <= 0.0 }
        };
        out = clip_half_plane_fn(&out, a, b, &inside);
    }
    out
}

fn clip_half_plane_fn(poly: &[V2], a: V2, b: V2, inside: &dyn Fn(V2) -> bool) -> Vec<V2> {
    let mut res = Vec::with_capacity(poly.len() + 2);
    let m = poly.len();
    for j in 0..m {
        let cur = poly[j];
        let prev = poly[(j + m - 1) % m];
        let ci = inside(cur);
        let pi = inside(prev);
        if ci {
            if !pi {
                if let Some(x) = line_intersection(prev, cur, a, b) {
                    res.push(x);
                }
            }
            res.push(cur);
        } else if pi {
            if let Some(x) = line_intersection(prev, cur, a, b) {
                res.push(x);
            }
        }
    }
    res
}

/// Keep the part of `poly` on the side of line a→b where `keep_side` lies.
pub fn clip_half_plane(poly: &[V2], a: V2, b: V2, keep_left: bool) -> Vec<V2> {
    let inside = |p: V2| {
        let c = (b - a).cross(p - a);
        if keep_left { c >= 0.0 } else { c <= 0.0 }
    };
    clip_half_plane_fn(poly, a, b, &inside)
}

fn line_intersection(p: V2, q: V2, a: V2, b: V2) -> Option<V2> {
    let r = q - p;
    let s = b - a;
    let denom = r.cross(s);
    if denom.abs() < 1e-12 {
        return None;
    }
    let t = (a - p).cross(s) / denom;
    Some(p + r * t)
}

pub fn is_convex(poly: &[V2]) -> bool {
    let n = poly.len();
    if n < 4 {
        return true;
    }
    let mut sign = 0.0f32;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let c = poly[(i + 2) % n];
        let cr = (b - a).cross(c - b);
        if cr.abs() < 1e-7 {
            continue;
        }
        if sign == 0.0 {
            sign = cr.signum();
        } else if cr.signum() != sign {
            return false;
        }
    }
    true
}

/// Ear-clipping triangulation. Returns index triples.
pub fn triangulate(poly: &[V2]) -> Vec<[usize; 3]> {
    let n = poly.len();
    let mut tris = Vec::new();
    if n < 3 {
        return tris;
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if signed_area(poly) < 0.0 {
        idx.reverse();
    }
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let ia = idx[(i + m - 1) % m];
            let ib = idx[i];
            let ic = idx[(i + 1) % m];
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if (b - a).cross(c - b) <= 0.0 {
                continue;
            }
            let tri = [a, b, c];
            let mut ok = true;
            for &k in &idx {
                if k == ia || k == ib || k == ic {
                    continue;
                }
                if point_in_triangle(poly[k], &tri) {
                    ok = false;
                    break;
                }
            }
            if ok {
                tris.push([ia, ib, ic]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    } else if idx.len() > 3 {
        // Degenerate input: fall back to a fan for the rest.
        for i in 1..idx.len() - 1 {
            tris.push([idx[0], idx[i], idx[i + 1]]);
        }
    }
    tris
}

fn point_in_triangle(p: V2, t: &[V2; 3]) -> bool {
    let d1 = (t[1] - t[0]).cross(p - t[0]);
    let d2 = (t[2] - t[1]).cross(p - t[1]);
    let d3 = (t[0] - t[2]).cross(p - t[2]);
    // Points on an edge count as inside, so reflex vertices touching an ear block it.
    let on_vertex = t.iter().any(|v| v.dist(p) < 1e-6);
    !on_vertex && d1 >= -1e-9 && d2 >= -1e-9 && d3 >= -1e-9
}

/// Split a polyline into the runs whose points satisfy `keep`.
pub fn split_runs(line: &[V2], keep: impl Fn(V2) -> bool, closed: bool) -> Vec<Vec<V2>> {
    let flags: Vec<bool> = line.iter().map(|p| keep(*p)).collect();
    if flags.iter().all(|f| *f) {
        let mut l = line.to_vec();
        if closed && !l.is_empty() {
            l.push(l[0]);
        }
        return vec![l];
    }
    let n = line.len();
    // For closed loops, rotate so we start at a dropped point.
    let start = if closed { flags.iter().position(|f| !f).unwrap_or(0) } else { 0 };
    let mut runs = Vec::new();
    let mut cur: Vec<V2> = Vec::new();
    for k in 0..n {
        let i = (start + k) % n;
        if flags[i] {
            cur.push(line[i]);
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

/// Ellipse polygon.
pub fn ellipse(center: V2, rx: f32, ry: f32, segments: usize) -> Vec<V2> {
    (0..segments)
        .map(|i| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            center + v2(a.cos() * rx, a.sin() * ry)
        })
        .collect()
}

/// Mirror a point across the vertical line x = cx.
pub fn mirror_x(p: V2, cx: f32) -> V2 {
    v2(2.0 * cx - p.x, p.y)
}
pub fn mirror_y(p: V2, cy: f32) -> V2 {
    v2(p.x, 2.0 * cy - p.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_area_and_centroid() {
        let sq = vec![v2(0.0, 0.0), v2(2.0, 0.0), v2(2.0, 2.0), v2(0.0, 2.0)];
        assert!((area(&sq) - 4.0).abs() < 1e-5);
        let c = centroid(&sq);
        assert!((c.x - 1.0).abs() < 1e-5 && (c.y - 1.0).abs() < 1e-5);
        assert!(point_in_polygon(v2(1.0, 1.0), &sq));
        assert!(!point_in_polygon(v2(3.0, 1.0), &sq));
    }

    #[test]
    fn clipping_two_squares() {
        let a = vec![v2(0.0, 0.0), v2(2.0, 0.0), v2(2.0, 2.0), v2(0.0, 2.0)];
        let b = vec![v2(1.0, 1.0), v2(3.0, 1.0), v2(3.0, 3.0), v2(1.0, 3.0)];
        let r = clip_by_convex(&a, &b);
        assert!((area(&r) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn triangulate_concave() {
        let l = vec![v2(0.0, 0.0), v2(2.0, 0.0), v2(2.0, 1.0), v2(1.0, 1.0), v2(1.0, 2.0), v2(0.0, 2.0)];
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        let total: f32 = t.iter().map(|t| area(&[l[t[0]], l[t[1]], l[t[2]]])).sum();
        assert!((total - 3.0).abs() < 1e-4);
    }

    #[test]
    fn resample_spacing() {
        let l = vec![v2(0.0, 0.0), v2(10.0, 0.0)];
        let r = resample(&l, 1.0);
        assert_eq!(r.len(), 11);
    }
}
