//! Export the mosaic as a PNG picture or an SVG drawing (for printing cartoons).

use crate::geom::*;
use crate::model::*;
use std::fmt::Write as _;

/// Rasterise the document at the given DPI.
pub fn render_png(doc: &Document, dpi: u32, outlines: bool) -> image::RgbaImage {
    let px_per_mm = dpi as f32 / 25.4;
    let w = (doc.width_mm * px_per_mm).round().max(1.0) as u32;
    let h = (doc.height_mm * px_per_mm).round().max(1.0) as u32;
    let g = doc.grout;
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([g.0, g.1, g.2, 255]));
    for row in &doc.rows {
        for t in &row.tesserae {
            let c = row.color_of(t);
            let pts: Vec<V2> = t.poly.iter().map(|p| *p * px_per_mm).collect();
            fill_polygon(&mut img, &pts, [c.0, c.1, c.2]);
            if outlines {
                let dark = c.shade(-0.35);
                stroke_polygon(&mut img, &pts, [dark.0, dark.1, dark.2]);
            }
        }
    }
    img
}

/// Even-odd scanline fill, sampled at pixel centres.
fn fill_polygon(img: &mut image::RgbaImage, pts: &[V2], c: [u8; 3]) {
    if pts.len() < 3 {
        return;
    }
    let b = Bounds::of(pts);
    let y0 = b.min.y.floor().max(0.0) as i64;
    let y1 = (b.max.y.ceil() as i64).min(img.height() as i64 - 1);
    let n = pts.len();
    let mut xs: Vec<f32> = Vec::with_capacity(8);
    for y in y0..=y1 {
        let sy = y as f32 + 0.5;
        xs.clear();
        for i in 0..n {
            let a = pts[i];
            let bb = pts[(i + 1) % n];
            if (a.y <= sy && bb.y > sy) || (bb.y <= sy && a.y > sy) {
                xs.push(a.x + (sy - a.y) / (bb.y - a.y) * (bb.x - a.x));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let xa = (pair[0] - 0.5).ceil().max(0.0) as i64;
            let xb = ((pair[1] - 0.5).floor() as i64).min(img.width() as i64 - 1);
            for x in xa..=xb {
                img.put_pixel(x as u32, y as u32, image::Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
}

fn stroke_polygon(img: &mut image::RgbaImage, pts: &[V2], c: [u8; 3]) {
    let n = pts.len();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let steps = (a.dist(b).ceil() as usize).max(1);
        for s in 0..=steps {
            let p = a.lerp(b, s as f32 / steps as f32);
            let (x, y) = (p.x as i64, p.y as i64);
            if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                img.put_pixel(x as u32, y as u32, image::Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
}

/// SVG in millimetres: one polygon per tessera.
pub fn render_svg(doc: &Document, outlines_only: bool) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">"#,
        w = doc.width_mm,
        h = doc.height_mm
    );
    if !outlines_only {
        let _ = writeln!(s, r#"<rect width="100%" height="100%" fill="{}"/>"#, doc.grout.to_hex());
    }
    for row in &doc.rows {
        let _ = writeln!(s, r#"<g id="row-{}">"#, row.id);
        for t in &row.tesserae {
            let pts: Vec<String> = t.poly.iter().map(|p| format!("{:.2},{:.2}", p.x, p.y)).collect();
            if outlines_only {
                let _ = writeln!(s, r#"<polygon points="{}" fill="none" stroke="black" stroke-width="0.2"/>"#, pts.join(" "));
            } else {
                let _ = writeln!(s, r#"<polygon points="{}" fill="{}"/>"#, pts.join(" "), row.color_of(t).to_hex());
            }
        }
        let _ = writeln!(s, "</g>");
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_has_tessera_pixels() {
        let mut d = Document { width_mm: 100.0, height_mm: 50.0, ..Default::default() };
        let src = ColorSource { mode: ColorMode::Manual, base: Rgb(200, 10, 10), ..Default::default() };
        d.add_row(RowKind::Polyline, vec![v2(5.0, 25.0), v2(95.0, 25.0)], false, RowParams::default(), None, &src);
        let img = render_png(&d, 50, false);
        assert_eq!(img.width(), 197);
        let px = img.get_pixel(img.width() / 2 + 3, img.height() / 2);
        assert!(px[0] == 200 || px[0] == d.grout.0);
        let reds = img.pixels().filter(|p| p[0] == 200 && p[1] == 10).count();
        assert!(reds > 1000);
        let svg = render_svg(&d, false);
        assert!(svg.contains("<polygon"));
    }
}
