//! Drawing scenarios that copy how a person traces a picture by hand.
//! `cargo test scenario -- --ignored` writes pictures of the results to
//! the folder in MOSAIC_SHOTS (or the temp folder) to look at.

use crate::export::render_png;
use crate::geom::*;
use crate::model::*;

pub fn shots_dir() -> std::path::PathBuf {
    let d = std::env::var_os("MOSAIC_SHOTS").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("mosaic-scenarios"));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Mouse samples along a curve as a hand gives them: a point every few screen pixels, a little tremor.
pub fn hand_stroke(curve: impl Fn(f32) -> V2, zoom: f32, rng: &mut Rng) -> Vec<V2> {
    let dense: Vec<V2> = (0..=400).map(|i| curve(i as f32 / 400.0)).collect();
    let step = 3.0 / zoom;
    let mut pts = resample(&dense, step);
    let mut drift = v2(0.0, 0.0);
    for p in &mut pts {
        drift = drift * 0.8 + v2(rng.sym(), rng.sym()) * (0.25 / zoom.max(0.5) * 4.0);
        *p = *p + drift;
    }
    pts
}

pub fn draw(d: &mut Document, raw: &[V2], zoom: f32, params: &RowParams, carve: bool, color: Rgb) -> u64 {
    draw_ext(d, raw, zoom, params, carve, false, color)
}

pub fn draw_ext(d: &mut Document, raw: &[V2], zoom: f32, params: &RowParams, carve: bool, hug: bool, color: Rgb) -> u64 {
    let mut ctrl = stroke_ctrl(raw, zoom);
    let mut p = params.clone();
    if hug {
        if let Some((c, side)) = d.hug_stroke(&ctrl, &p) {
            DEBUG_LINES.with(|l| {
                l.borrow_mut().push((catmull_rom(&ctrl, 8), [255, 255, 255]));
                l.borrow_mut().push((catmull_rom(&c, 8), [255, 60, 60]));
            });
            eprintln!("  hug side {side}");
            ctrl = c;
            p.anchor = side;
        }
    }
    if carve {
        p.auto_trim = false;
    }
    let src = ColorSource { mode: ColorMode::Manual, base: color, ..Default::default() };
    let id = d.add_row(RowKind::Stroke, ctrl, false, p, None, &src);
    if carve && id != 0 {
        d.carve_around(id);
    }
    id
}

thread_local! {
    /// Lines drawn over the next saved picture (the drawn and the hugged path).
    pub static DEBUG_LINES: std::cell::RefCell<Vec<(Vec<V2>, [u8; 3])>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn save(d: &Document, name: &str, px_per_mm: f32) {
    let dpi = (px_per_mm * 25.4) as u32;
    let mut img = render_png(d, dpi, false);
    let s = dpi as f32 / 25.4;
    DEBUG_LINES.with(|l| {
        for (line, c) in l.borrow_mut().drain(..) {
            for w in line.windows(2) {
                let (a, b) = (w[0] * s, w[1] * s);
                let steps = (a.dist(b).ceil() as usize).max(1);
                for k in 0..=steps {
                    let q = a.lerp(b, k as f32 / steps as f32);
                    if q.x >= 0.0 && q.y >= 0.0 && (q.x as u32) < img.width() && (q.y as u32) < img.height() {
                        img.put_pixel(q.x as u32, q.y as u32, image::Rgba([c[0], c[1], c[2], 255]));
                    }
                }
            }
        }
    });
    img.save(shots_dir().join(format!("{name}.png"))).unwrap();
}

pub struct Report {
    pub tiles: usize,
    pub slivers: usize,
    pub overlaps: usize,
    pub min_gap_violations: usize,
}

/// Count problems a mosaicist would notice: tiny slivers, overlapping pieces, pieces jammed together.
pub fn inspect(d: &Document) -> Report {
    let all: Vec<(&RowParams, Vec<V2>, Bounds)> = d.rows.iter().flat_map(|r| r.tesserae.iter().map(move |t| (&r.params, convex_hull(&t.poly), Bounds::of(&t.poly)))).collect();
    let mut slivers = 0;
    let mut overlaps = 0;
    let mut jammed = 0;
    for (i, (p, h, b)) in all.iter().enumerate() {
        let a = area(h);
        let nominal = p.length * p.width;
        // A sliver: under a fifth of a nominal piece, or thinner than a third of the width.
        let thin = min_width(h);
        if a < nominal * 0.2 || thin < p.width_min.min(p.width) * 0.35 {
            slivers += 1;
        }
        for (_, h2, b2) in all.iter().skip(i + 1) {
            if !b.overlaps(b2) {
                continue;
            }
            let inter = clip_by_convex(h, h2);
            if inter.len() >= 3 && area(&inter) > 0.3 {
                overlaps += 1;
            } else if h.iter().any(|q| dist_point_polyline(*q, h2, true) < p.gap * 0.3) {
                jammed += 1;
            }
        }
    }
    Report { tiles: all.len(), slivers, overlaps, min_gap_violations: jammed }
}

/// Narrowest width of a convex polygon (rotating calipers, simple version).
pub fn min_width(h: &[V2]) -> f32 {
    let n = h.len();
    if n < 3 {
        return 0.0;
    }
    let mut best = f32::MAX;
    for i in 0..n {
        let a = h[i];
        let b = h[(i + 1) % n];
        let dir = (b - a).norm();
        let nrm = dir.perp();
        let far = h.iter().map(|q| (*q - a).dot(nrm).abs()).fold(0.0, f32::max);
        best = best.min(far);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hair_params() -> RowParams {
        RowParams { length: 10.0, width: 8.0, length_min: 7.0, length_max: 13.0, width_min: 6.0, width_max: 10.0, gap: 1.2, irregularity: 0.3, taper_start: true, taper_end: true, auto_trim: true, anchor: 0.0 }
    }

    #[test]
    #[ignore]
    fn scenario_hair_hug() {
        let d = hair_ext(true, true);
        save(&d, "hair-hug", 10.0);
        let r = inspect(&d);
        eprintln!("hair hug: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    /// A curl with hugging on, then a row that crosses it: the crossing row must stay straight.
    #[test]
    #[ignore]
    fn scenario_curl_hug() {
        let mut d = Document { width_mm: 140.0, height_mm: 140.0, ..Default::default() };
        let p = hair_params();
        let mut rng = Rng::new(7);
        let zoom = 8.6;
        // Three rings drawn one after another, each a little off.
        for k in 0..3 {
            let rr = 50.0 - k as f32 * (p.spacing() + 1.5);
            let ring = move |t: f32| {
                let a = t * 0.92 * std::f32::consts::TAU;
                v2(70.0 + rr * a.cos(), 70.0 + rr * a.sin())
            };
            let raw = hand_stroke(ring, zoom, &mut rng);
            draw_ext(&mut d, &raw, zoom, &p, true, true, Rgb::hex("#2b1810"));
        }
        let cross = |t: f32| v2(10.0 + 120.0 * t, 20.0 + 100.0 * t);
        let raw = hand_stroke(cross, zoom, &mut rng);
        let ctrl = stroke_ctrl(&raw, zoom);
        let hugged = d.hug_stroke(&ctrl, &p);
        if let Some((c, _)) = &hugged {
            let path = catmull_rom(c, 8);
            let worst = path.iter().map(|q| dist_point_segment(*q, v2(10.0, 20.0), v2(130.0, 120.0))).fold(0.0, f32::max);
            eprintln!("crossing row moved by up to {worst:.2} mm");
        }
        draw_ext(&mut d, &raw, zoom, &p, true, true, Rgb::hex("#d9a33a"));
        save(&d, "curl-hug", 10.0);
    }

    /// Drawing on a full 60 × 88 cm board must stay quick: the preview hugs on every frame.
    #[test]
    #[ignore]
    fn scenario_speed_big_board() {
        let mut d = Document { width_mm: 600.0, height_mm: 880.0, ..Default::default() };
        let p = RowParams { length: 9.0, width: 8.0, length_min: 6.0, length_max: 12.0, width_min: 6.0, width_max: 10.0, ..Default::default() };
        let src = ColorSource { mode: ColorMode::Manual, base: Rgb(90, 60, 40), ..Default::default() };
        for (path, closed) in contour_paths(&d.board_poly(), &p, 400) {
            d.add_row(RowKind::Polyline, path, closed, p.clone(), Some(u64::MAX), &src);
        }
        let mut rng = Rng::new(5);
        let curve = |t: f32| v2(60.0 + 480.0 * t, 300.0 + 80.0 * (t * 4.0).sin());
        let raw = hand_stroke(curve, 3.0, &mut rng);
        let ctrl = stroke_ctrl(&raw, 3.0);
        let t0 = std::time::Instant::now();
        let mut out = None;
        for _ in 0..10 {
            out = d.hug_stroke(&ctrl, &p);
        }
        let per = t0.elapsed() / 10;
        eprintln!("big board: {} tiles, hug of a 50 cm stroke {:?}, ctrl points {}", d.tessera_count(), per, out.map(|o| o.0.len()).unwrap_or(0));
        let t1 = std::time::Instant::now();
        let id = draw_ext(&mut d, &raw, 3.0, &p, true, true, Rgb(200, 30, 30));
        eprintln!("commit with carve {:?} (row {id})", t1.elapsed());
    }

    /// The second row starts next to the first and drifts away from it: it must leave smoothly.
    #[test]
    #[ignore]
    fn scenario_diverge() {
        let mut d = Document { width_mm: 200.0, height_mm: 120.0, ..Default::default() };
        let p = RowParams::default();
        let mut rng = Rng::new(11);
        let zoom = 3.0;
        let a = |t: f32| v2(20.0 + 160.0 * t, 70.0 - 40.0 * (4.0 * t * (1.0 - t)));
        let raw = hand_stroke(a, zoom, &mut rng);
        draw_ext(&mut d, &raw, zoom, &p, true, true, Rgb::hex("#2b1810"));
        let b = |t: f32| v2(22.0 + 160.0 * t, 70.0 + 14.0 + 12.0 * t * t - 40.0 * (4.0 * t * (1.0 - t)));
        let raw = hand_stroke(b, zoom, &mut rng);
        draw_ext(&mut d, &raw, zoom, &p, true, true, Rgb::hex("#8a2b1d"));
        save(&d, "diverge", 10.0);
        let r = inspect(&d);
        eprintln!("diverge: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    fn hair(carve: bool) -> Document {
        hair_ext(carve, false)
    }

    /// Strands of hair: S-curves next to each other, each drawn by hand, a little too close or too far.
    fn hair_ext(carve: bool, hug: bool) -> Document {
        let mut d = Document { width_mm: 200.0, height_mm: 140.0, ..Default::default() };
        let p = hair_params();
        let mut rng = Rng::new(42);
        let zoom = 8.6;
        let cols = [Rgb::hex("#2b1810"), Rgb::hex("#3a2216"), Rgb::hex("#2b1810"), Rgb::hex("#4a2c1c"), Rgb::hex("#2b1810"), Rgb::hex("#3a2216")];
        let mut off = 0.0;
        for k in 0..6 {
            let o = off;
            let curve = move |t: f32| v2(20.0 + 160.0 * t, 40.0 + o + 22.0 * (t * 5.5).sin() + 6.0 * t);
            let raw = hand_stroke(curve, zoom, &mut rng);
            draw_ext(&mut d, &raw, zoom, &p, carve, hug, cols[k]);
            off += p.spacing() + rng.sym() * 2.0;
        }
        d
    }

    #[test]
    #[ignore]
    fn scenario_hair_make_room() {
        let d = hair(true);
        save(&d, "hair-make-room", 10.0);
        let r = inspect(&d);
        eprintln!("hair make room: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    #[test]
    #[ignore]
    fn scenario_hair_fit_around() {
        let d = hair(false);
        save(&d, "hair-fit-around", 10.0);
        let r = inspect(&d);
        eprintln!("hair fit around: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    /// A curl drawn as a spiral, then a row that crosses it.
    #[test]
    #[ignore]
    fn scenario_curl() {
        let mut d = Document { width_mm: 140.0, height_mm: 140.0, ..Default::default() };
        let p = hair_params();
        let mut rng = Rng::new(7);
        let zoom = 8.6;
        let spiral = |t: f32| {
            let a = t * 3.2 * std::f32::consts::TAU;
            let r = 55.0 - 45.0 * t;
            v2(70.0 + r * a.cos(), 70.0 + r * a.sin())
        };
        let raw = hand_stroke(spiral, zoom, &mut rng);
        draw(&mut d, &raw, zoom, &p, true, Rgb::hex("#2b1810"));
        let cross = |t: f32| v2(10.0 + 120.0 * t, 20.0 + 100.0 * t);
        let raw = hand_stroke(cross, zoom, &mut rng);
        draw(&mut d, &raw, zoom, &p, true, Rgb::hex("#d9a33a"));
        save(&d, "curl", 10.0);
        let r = inspect(&d);
        eprintln!("curl: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    /// An eye: rows around an ellipse, drawn as separate strokes that meet.
    #[test]
    #[ignore]
    fn scenario_eye() {
        let mut d = Document { width_mm: 160.0, height_mm: 110.0, ..Default::default() };
        let p = RowParams { length: 7.0, width: 6.0, length_min: 5.0, length_max: 9.0, width_min: 4.5, width_max: 7.5, gap: 1.0, irregularity: 0.25, taper_start: false, taper_end: false, auto_trim: true, anchor: 0.0 };
        let mut rng = Rng::new(3);
        let zoom = 8.6;
        for k in 0..4 {
            let s = k as f32 * p.spacing();
            let upper = move |t: f32| {
                let a = std::f32::consts::PI * (1.0 + t);
                v2(80.0 + (40.0 + s) * a.cos(), 55.0 + (18.0 + s) * a.sin())
            };
            let lower = move |t: f32| {
                let a = std::f32::consts::PI * t;
                v2(80.0 + (40.0 + s) * a.cos(), 55.0 + (18.0 + s) * a.sin())
            };
            let raw = hand_stroke(upper, zoom, &mut rng);
            draw(&mut d, &raw, zoom, &p, true, Rgb::hex("#5d7f63"));
            let raw = hand_stroke(lower, zoom, &mut rng);
            draw(&mut d, &raw, zoom, &p, true, Rgb::hex("#e8c4a8"));
        }
        save(&d, "eye", 10.0);
        let r = inspect(&d);
        eprintln!("eye: {} tiles, {} slivers, {} overlaps, {} jammed", r.tiles, r.slivers, r.overlaps, r.min_gap_violations);
    }

    /// Run the edges-first fill on a photo laid over the whole board and save the result.
    fn art_run(name: &str, px: PhotoPixels, board: (f32, f32), p: &RowParams, o: &crate::artfill::ArtOptions, full_check: bool) {
        let mut d = Document { width_mm: board.0, height_mm: board.1, ..Default::default() };
        d.palette = palette_presets().remove(1);
        let reference = ReferenceImage { path: String::new(), opacity: 1.0, offset: v2(0.0, 0.0), width_mm: board.0, visible: false, on_top: false, adjust: Default::default() };
        d.reference = Some(reference.clone());
        d.photo = Some(std::sync::Arc::new(px.clone()));
        let pal = d.palette.colors.clone();
        let src = ColorSource { mode: ColorMode::Photo, base: Rgb(128, 128, 128), palette: &pal, photo: Some((&px, &reference)), snap: false };
        let poly = d.board_poly();
        let rep = d.art_fill(&poly, u64::MAX, p, o, &src, &px, &reference);
        eprintln!("{name}: {} rows, {} tiles, {} cut pieces in {} ms", rep.rows, rep.tiles, rep.cut_pieces, rep.millis);
        save(&d, name, 3.0);
        if full_check {
            let r = inspect(&d);
            eprintln!("{name}: {} slivers, {} overlaps, {} jammed", r.slivers, r.overlaps, r.min_gap_violations);
        }
        // How much of the board is covered by tesserae (the rest is grout).
        let cover: f32 = d.rows.iter().flat_map(|r| r.tesserae.iter()).map(|t| area(&t.poly)).sum();
        eprintln!("{name}: {:.0}% of the board covered", cover / (board.0 * board.1) * 100.0);
    }

    fn load_photo(path: &std::path::Path) -> PhotoPixels {
        let img = image::open(path).unwrap().to_rgb8();
        PhotoPixels { w: img.width(), h: img.height(), rgb: img.into_raw() }
    }

    #[test]
    #[ignore]
    fn scenario_art_shapes() {
        // A dark ring with a thin dark line through a light-to-mid background.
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
        let p = RowParams::default();
        art_run("art_shapes", px.clone(), (400.0, 300.0), &p, &Default::default(), true);
        let o = crate::artfill::ArtOptions { background: crate::artfill::Background::Straight, ..Default::default() };
        art_run("art_shapes_straight", px, (400.0, 300.0), &p, &o, false);
    }

    #[test]
    #[ignore]
    fn scenario_art_portrait() {
        let path = std::env::var_os("MOSAIC_PHOTO")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../references/Screenshot 2026-12-19 183954.png"));
        let px = load_photo(&path);
        let board_w: f32 = std::env::var("MOSAIC_BOARD_W").ok().and_then(|v| v.parse().ok()).unwrap_or(600.0);
        let board_h = board_w * px.h as f32 / px.w as f32;
        art_run("art_portrait", px, (board_w, board_h), &RowParams::default(), &Default::default(), false);
    }
}

#[cfg(test)]
mod overlap_tests {
    use super::*;

    /// Many random strokes drawn like a person does: crossing, alongside, tight curls.
    fn random_strokes(seed: u64, n: usize) -> Vec<Vec<V2>> {
        let mut rng = Rng::new(seed);
        let mut out = Vec::new();
        for _ in 0..n {
            let c = v2(40.0 + rng.f() * 220.0, 40.0 + rng.f() * 140.0);
            let kind = rng.f();
            let a0 = rng.f() * 6.28;
            let len = 40.0 + rng.f() * 160.0;
            let curl = if kind < 0.3 { 6.0 + rng.f() * 8.0 } else { rng.sym() * 2.0 };
            let r = 15.0 + rng.f() * 40.0;
            let pts = hand_stroke(
                |t| {
                    if kind < 0.3 {
                        // A curl / spiral.
                        let a = a0 + t * curl;
                        c + v2(a.cos(), a.sin()) * (r * (1.0 - 0.6 * t))
                    } else {
                        let a = a0 + curl * (t - 0.5);
                        c + v2(a0.cos(), a0.sin()) * (len * (t - 0.5)) + v2(a.sin(), a.cos()) * (10.0 * (t * 6.0).sin())
                    }
                },
                1.5,
                &mut rng,
            );
            out.push(pts);
        }
        out
    }

    fn run(carve: bool, hug: bool, seed: u64) -> Report {
        let mut d = Document::default();
        d.rows.clear();
        d.width_mm = 300.0;
        d.height_mm = 220.0;
        let mut p = RowParams::default();
        p.auto_trim = !carve;
        for s in random_strokes(seed, 25) {
            draw_ext(&mut d, &s, 1.5, &p, carve, hug, Rgb(200, 100, 50));
        }
        let rep = inspect(&d);
        // Where do the overlaps come from?
        let all: Vec<(usize, Vec<V2>)> = d.rows.iter().enumerate().flat_map(|(ri, r)| r.tesserae.iter().map(move |t| (ri, t.poly.clone()))).collect();
        let (mut same, mut other, mut concave) = (0, 0, 0);
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                let (h1, h2) = (convex_hull(&all[i].1), convex_hull(&all[j].1));
                let inter = clip_by_convex(&h1, &h2);
                if inter.len() >= 3 && area(&inter) > 0.3 {
                    if !is_convex(&all[i].1) || !is_convex(&all[j].1) { concave += 1; }
                    if all[i].0 == all[j].0 { same += 1 } else { other += 1 }
                }
            }
        }
        eprintln!("   same-row {same}, between rows {other}, involving concave {concave}");
        save(&d, &format!("overlap-{}-{}-{}", if carve { "carve" } else { "fit" }, if hug { "hug" } else { "free" }, seed), 4.0);
        rep
    }

    /// Regression: drawn rows (crossing themselves, curling, laid against neighbours) never overlap.
    #[test]
    fn drawn_rows_never_overlap() {
        for (carve, hug) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut d = Document::default();
            d.rows.clear();
            let mut p = RowParams::default();
            p.auto_trim = !carve;
            for s in random_strokes(7, 12) {
                draw_ext(&mut d, &s, 1.5, &p, carve, hug, Rgb(200, 100, 50));
            }
            // Single tiles dropped on top of the rows.
            let mut rng = Rng::new(3);
            for _ in 0..15 {
                let c = v2(40.0 + rng.f() * 220.0, 40.0 + rng.f() * 140.0);
                let src = ColorSource { mode: ColorMode::Manual, base: Rgb(1, 2, 3), ..Default::default() };
                let id = d.add_row(RowKind::Single, vec![c, c + v2(1.0, 0.3)], false, p.clone(), None, &src);
                if carve && id != 0 {
                    d.carve_around(id);
                }
            }
            let r = inspect(&d);
            assert_eq!(r.overlaps, 0, "carve {carve} hug {hug}: {} overlapping pairs", r.overlaps);
            // No piece is larger than the tile size, also on tight curves.
            for row in &d.rows {
                for t in &row.tesserae {
                    assert!(fits_tile(&t.poly, p.length, p.width, 0.05), "a piece is larger than {}×{} mm: {:?}", p.length, p.width, t.poly);
                }
            }
        }
    }

    /// Regression: reshaping or moving a row onto other rows leaves no overlapping pieces.
    #[test]
    fn edited_rows_never_overlap() {
        for make_room in [true, false] {
            let mut d = Document::default();
            d.rows.clear();
            let mut p = RowParams::default();
            p.auto_trim = !make_room;
            let src = ColorSource { mode: ColorMode::Manual, base: Rgb(9, 9, 9), ..Default::default() };
            for y in [40.0, 60.0, 80.0] {
                let id = d.add_row(RowKind::Stroke, vec![v2(10.0, y), v2(200.0, y)], false, p.clone(), None, &src);
                if make_room {
                    d.carve_around(id);
                }
            }
            // Bend the first row right across the others, as dragging its points does.
            let id = d.rows[0].id;
            d.rows[0].ctrl = vec![v2(10.0, 20.0), v2(100.0, 100.0), v2(200.0, 20.0)];
            d.regenerate(0, None);
            d.settle_row(id, make_room);
            assert_eq!(inspect(&d).overlaps, 0, "reshape, make_room {make_room}");
            // Move a whole row onto another one.
            let i = d.rows.len() - 1;
            let id = d.rows[i].id;
            d.rows[i].transform(&|q| q + v2(3.0, -12.0));
            d.settle_row(id, make_room);
            assert_eq!(inspect(&d).overlaps, 0, "move, make_room {make_room}");
        }
    }

    #[test]
    #[ignore]
    fn scenario_overlaps() {
        for seed in 1..4 {
            for (carve, hug) in [(true, true), (true, false), (false, true), (false, false)] {
                let r = run(carve, hug, seed);
                eprintln!("seed {seed} carve {carve} hug {hug}: {} tiles, {} overlaps, {} jammed, {} slivers", r.tiles, r.overlaps, r.min_gap_violations, r.slivers);
            }
        }
    }
}

/// How even a drawn row is: hand tremor must not show in the tiles.
#[cfg(test)]
mod stroke_tests {
    use super::{draw_ext, save};
    use crate::geom::*;
    use crate::model::*;

    /// A stroke as the mouse gives it: whole pixels, with a slow wobble of `px` pixels.
    fn shaky(line: &dyn Fn(f32) -> V2, len: f32, zoom: f32, px: f32, seed: f32) -> Vec<V2> {
        let n = (len * zoom / 5.0) as usize;
        (0..=n)
            .map(|i| {
                let s = i as f32 * 5.0; // pixels along the stroke
                let w = |a: f32, b: f32| ((s / a + seed).sin() * 0.6 + (s / b + seed * 2.3).sin() * 0.4) * px;
                let q = line(i as f32 / n as f32) * zoom + v2(w(11.0, 23.0) * 0.3, w(9.0, 17.0));
                v2(q.x.round(), q.y.round()) * (1.0 / zoom)
            })
            .collect()
    }

    /// (largest turn between neighbouring tiles in degrees, largest distance from the line in mm).
    fn crooked(ctrl: &[V2], line: &[V2]) -> (f32, f32) {
        let t = lay_along(&catmull_rom(ctrl, 8), false, &RowParams::default(), &mut Rng::new(7));
        let c: Vec<V2> = t.iter().map(|t| centroid(&t.poly)).collect();
        let turn = c.windows(3).map(|w| (w[1] - w[0]).norm().cross((w[2] - w[1]).norm()).asin().to_degrees().abs()).fold(0.0, f32::max);
        let off = c.iter().map(|p| dist_point_polyline(*p, line, false)).fold(0.0, f32::max);
        (turn, off)
    }

    /// A board already covered with straight rows.
    fn covered() -> Document {
        let mut d = Document { width_mm: 420.0, height_mm: 300.0, ..Default::default() };
        let p = RowParams::default();
        for i in 0..26 {
            let y = 6.0 + i as f32 * p.spacing();
            d.add_row(RowKind::Polyline, vec![v2(0.0, y), v2(420.0, y)], false, p.clone(), None, &ColorSource::default());
        }
        d
    }

    /// The control points of a drawn row as the Rows tool makes them.
    fn drawn(d: &Document, raw: &[V2], zoom: f32) -> Vec<V2> {
        let p = RowParams::default();
        let c = stroke_ctrl(raw, zoom);
        d.hug_stroke(&c, &p).map(|h| h.0).unwrap_or(c)
    }

    #[test]
    fn straight_strokes_stay_straight_on_tiles() {
        let (full, empty) = (covered(), Document::default());
        for zoom in [1.0, 2.0, 4.0] {
            for rise in [0.0, 10.0, 40.0, 120.0, 180.0] {
                let l = |t: f32| v2(20.0 + 380.0 * t, 52.0 + rise * t);
                let raw = shaky(&l, 385.0, zoom, 1.5, 1.0);
                for d in [&empty, &full] {
                    let (turn, off) = crooked(&drawn(d, &raw, zoom), &[l(0.0), l(1.0)]);
                    assert!(turn < 0.5 && off < 1.6, "zoom {zoom} rise {rise}: turn {turn} off {off}");
                }
            }
        }
    }

    #[test]
    fn curves_on_tiles_follow_the_stroke() {
        let full = covered();
        for zoom in [1.0, 2.0, 4.0] {
            for r in [25.0, 60.0, 130.0, 1000.0] {
                let sweep = (300.0f32 / r).min(4.5);
                let l = |t: f32| v2(200.0, 150.0) + (v2(r, 0.0).rotate(sweep * (t - 0.5)) - v2(r.max(130.0) - 130.0, 0.0));
                let raw = shaky(&l, r * sweep, zoom, 1.0, 1.0);
                let line: Vec<V2> = (0..=200).map(|i| l(i as f32 / 200.0)).collect();
                let path = catmull_rom(&drawn(&full, &raw, zoom), 8);
                let off = line.iter().map(|p| dist_point_polyline(*p, &path, false)).fold(0.0, f32::max);
                assert!(off < 2.0, "zoom {zoom} radius {r}: off {off}");
            }
        }
    }

    #[test]
    fn a_row_drawn_beside_another_still_lies_against_it() {
        let mut d = Document { width_mm: 420.0, height_mm: 300.0, ..Default::default() };
        let p = RowParams::default();
        d.add_row(RowKind::Polyline, vec![v2(0.0, 100.0), v2(420.0, 100.0)], false, p.clone(), None, &ColorSource::default());
        let l = |t: f32| v2(20.0 + 380.0 * t, 114.0);
        let c = drawn(&d, &shaky(&l, 380.0, 2.0, 1.5, 1.0), 2.0);
        let (turn, off) = crooked(&c, &[v2(0.0, 100.0 + p.spacing()), v2(420.0, 100.0 + p.spacing())]);
        assert!(turn < 2.0 && off < 0.7, "turn {turn} off {off}");
    }

    /// Picture of straight strokes and a curve laid over a covered board.
    #[test]
    #[ignore]
    fn scenario_on_tiles() {
        let mut d = covered();
        let p = RowParams::default();
        for (k, rise) in [5.0f32, 45.0, 150.0].into_iter().enumerate() {
            let l = move |t: f32| v2(20.0 + 380.0 * t, 25.0 + 45.0 * k as f32 + rise * t);
            draw_ext(&mut d, &shaky(&l, 385.0, 2.0, 1.5, 1.0), 2.0, &p, true, true, Rgb(200, 60, 40));
        }
        save(&d, "on-tiles", 3.0);
    }
}
