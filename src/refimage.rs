//! Reference picture adjustments: mirror, rotate and colour enhancement.
//!
//! The decoded picture is cached by the app (`RefOriginal`); `process` turns it into the
//! picture shown on the board and sampled for photo colours. Colour work comes first
//! (per-channel lookup tables, then an optional saturation/vibrance pass and sharpening),
//! then mirroring and quarter turns. Every step is skipped when it is at its default.

use eframe::egui::{self, FontId, RichText, Stroke};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RefAdjust {
    pub flip_h: bool,
    pub flip_v: bool,
    /// Quarter turns clockwise (0..=3).
    pub quarter_turns: u8,
    /// Automatic levels per channel (percentile clipping) plus a little saturation.
    pub auto: bool,
    /// -100..=100, 0 = unchanged.
    pub brightness: f32,
    /// -100..=100, 0 = unchanged.
    pub contrast: f32,
    /// -100..=100 (−100 = grey), 0 = unchanged.
    pub saturation: f32,
    /// -100..=100: saturation that mostly affects dull colours.
    pub vibrance: f32,
    /// -100..=100: cooler (blue) ↔ warmer (orange).
    pub warmth: f32,
    /// -100..=100: green ↔ magenta.
    pub tint: f32,
    /// 0.3..=3.0, 1 = unchanged; above 1 brightens the mid-tones.
    pub gamma: f32,
    /// 0..=100.
    pub sharpen: f32,
}

impl Default for RefAdjust {
    fn default() -> Self {
        RefAdjust {
            flip_h: false,
            flip_v: false,
            quarter_turns: 0,
            auto: false,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            warmth: 0.0,
            tint: 0.0,
            gamma: 1.0,
            sharpen: 0.0,
        }
    }
}

impl RefAdjust {
    /// True when the colours are left as they are.
    pub fn colours_untouched(&self) -> bool {
        let d = RefAdjust::default();
        !self.auto
            && self.brightness == d.brightness
            && self.contrast == d.contrast
            && self.saturation == d.saturation
            && self.vibrance == d.vibrance
            && self.warmth == d.warmth
            && self.tint == d.tint
            && self.gamma == d.gamma
            && self.sharpen == d.sharpen
    }

    /// Reset the colour settings, keeping mirror and rotation.
    pub fn reset_colours(&mut self) {
        *self = RefAdjust { flip_h: self.flip_h, flip_v: self.flip_v, quarter_turns: self.quarter_turns, ..Default::default() };
    }

    /// Mirror the picture as it is seen on the board (left ↔ right).
    pub fn mirror_screen_h(&mut self) {
        // Flips are applied before the rotation: after an odd number of quarter turns a
        // horizontal mirror on screen is a vertical one on the source.
        if self.quarter_turns % 2 == 0 {
            self.flip_h = !self.flip_h;
        } else {
            self.flip_v = !self.flip_v;
        }
    }

    /// Mirror the picture as it is seen on the board (top ↔ bottom).
    pub fn mirror_screen_v(&mut self) {
        if self.quarter_turns % 2 == 0 {
            self.flip_v = !self.flip_v;
        } else {
            self.flip_h = !self.flip_h;
        }
    }

    /// Turn by `q` quarter turns clockwise (negative = counter-clockwise).
    pub fn rotate(&mut self, q: i32) {
        self.quarter_turns = ((self.quarter_turns as i32 + q).rem_euclid(4)) as u8;
    }
}

/// The decoded reference picture, cached so adjustments do not read the file again.
#[derive(Clone)]
pub struct RefOriginal {
    pub path: String,
    /// At most 4096 px on its longer side (the texture limit).
    pub full: Arc<RgbaImage>,
    /// At most 1024 px, processed while a slider is dragged.
    pub preview: Arc<RgbaImage>,
}

impl RefOriginal {
    pub fn load(path: &std::path::Path) -> Result<RefOriginal, String> {
        let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
        let full = downscale(img, 4096);
        let preview = downscale(full.clone(), 1024);
        Ok(RefOriginal { path: path.to_string_lossy().to_string(), full: Arc::new(full), preview: Arc::new(preview) })
    }
}

/// Shrink a picture so its longer side is at most `max` pixels.
pub fn downscale(img: RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    if w.max(h) <= max {
        return img;
    }
    let s = max as f32 / w.max(h) as f32;
    image::imageops::resize(&img, ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1), image::imageops::FilterType::Triangle)
}

/// A key that changes whenever the processed picture would change.
pub fn cache_key(r: &crate::model::ReferenceImage) -> String {
    format!("{}|{}", r.path, serde_json::to_string(&r.adjust).unwrap_or_default())
}

/// Apply the adjustments to the decoded picture.
pub fn process(img: &RgbaImage, a: &RefAdjust) -> RgbaImage {
    let mut out = img.clone();
    if !a.colours_untouched() {
        enhance(&mut out, a);
    }
    if a.flip_h {
        image::imageops::flip_horizontal_in_place(&mut out);
    }
    if a.flip_v {
        image::imageops::flip_vertical_in_place(&mut out);
    }
    match a.quarter_turns % 4 {
        1 => image::imageops::rotate90(&out),
        2 => {
            image::imageops::rotate180_in_place(&mut out);
            out
        }
        3 => image::imageops::rotate270(&out),
        _ => out,
    }
}

/// Run `f(chunk)` on bands of whole rows in parallel.
fn par_rows(buf: &mut [u8], row_len: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    if buf.is_empty() || row_len == 0 {
        return;
    }
    let rows = buf.len() / row_len;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let per = rows.div_ceil(threads).max(16);
    std::thread::scope(|s| {
        for (i, chunk) in buf.chunks_mut(per * row_len).enumerate() {
            let f = &f;
            s.spawn(move || f(i * per, chunk));
        }
    });
}

/// Percentile black and white points per channel (0..=255), for auto levels.
fn auto_levels(img: &RgbaImage) -> [(f32, f32); 3] {
    let mut hist = [[0u32; 256]; 3];
    // Every pixel of a big picture is not needed for a histogram.
    let n = img.width() as usize * img.height() as usize;
    let step = (n / 400_000).max(1);
    let raw = img.as_raw();
    let mut count = 0u32;
    for p in raw.chunks_exact(4).step_by(step) {
        if p[3] < 8 {
            continue;
        }
        hist[0][p[0] as usize] += 1;
        hist[1][p[1] as usize] += 1;
        hist[2][p[2] as usize] += 1;
        count += 1;
    }
    let mut res = [(0.0, 255.0); 3];
    if count == 0 {
        return res;
    }
    let clip = (count as f32 * 0.005).max(1.0) as u32;
    for c in 0..3 {
        let (mut acc, mut lo) = (0u32, 0usize);
        while lo < 255 && acc + hist[c][lo] <= clip {
            acc += hist[c][lo];
            lo += 1;
        }
        let (mut acc, mut hi) = (0u32, 255usize);
        while hi > 0 && acc + hist[c][hi] <= clip {
            acc += hist[c][hi];
            hi -= 1;
        }
        let (mut lo, mut hi) = (lo as f32, hi as f32);
        // Do not blow up flat or noisy pictures: limit the stretch to 4×.
        if hi - lo < 64.0 {
            let mid = (lo + hi) * 0.5;
            lo = (mid - 32.0).max(0.0);
            hi = (lo + 64.0).min(255.0);
        }
        res[c] = (lo, hi);
    }
    res
}

/// Per-channel lookup tables for levels, white balance, gamma, brightness and contrast.
fn colour_luts(a: &RefAdjust, levels: [(f32, f32); 3]) -> [[u8; 256]; 3] {
    let w = (a.warmth / 100.0).clamp(-1.0, 1.0);
    let t = (a.tint / 100.0).clamp(-1.0, 1.0);
    let gains = [1.0 + 0.2 * w, 1.0 - 0.15 * t, 1.0 - 0.2 * w];
    let inv_gamma = 1.0 / a.gamma.clamp(0.1, 10.0);
    let bright = (a.brightness / 100.0).clamp(-1.0, 1.0) * 0.5;
    let k = 2f32.powf((a.contrast / 50.0).clamp(-2.0, 2.0));
    let mut luts = [[0u8; 256]; 3];
    for c in 0..3 {
        let (lo, hi) = levels[c];
        for v in 0..256 {
            let mut x = ((v as f32 - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
            x *= gains[c];
            if inv_gamma != 1.0 {
                x = x.clamp(0.0, 1.0).powf(inv_gamma);
            }
            x += bright;
            x = (x - 0.5) * k + 0.5;
            luts[c][v] = (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    luts
}

fn enhance(img: &mut RgbaImage, a: &RefAdjust) {
    let levels = if a.auto { auto_levels(img) } else { [(0.0, 255.0); 3] };
    let luts = colour_luts(a, levels);
    let sat = (1.0 + a.saturation / 100.0).max(0.0) * if a.auto { 1.12 } else { 1.0 };
    let vib = (a.vibrance / 100.0).clamp(-1.0, 1.0);
    let do_sat = sat != 1.0 || vib != 0.0;
    let row_len = img.width() as usize * 4;
    par_rows(img, row_len, |_, chunk| {
        for p in chunk.chunks_exact_mut(4) {
            let (r, g, b) = (luts[0][p[0] as usize], luts[1][p[1] as usize], luts[2][p[2] as usize]);
            if !do_sat {
                p[0] = r;
                p[1] = g;
                p[2] = b;
                continue;
            }
            let (r, g, b) = (r as f32, g as f32, b as f32);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let cur = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
            let f = (sat * (1.0 + vib * (1.0 - cur))).max(0.0);
            let l = 0.299 * r + 0.587 * g + 0.114 * b;
            p[0] = (l + (r - l) * f).clamp(0.0, 255.0).round() as u8;
            p[1] = (l + (g - l) * f).clamp(0.0, 255.0).round() as u8;
            p[2] = (l + (b - l) * f).clamp(0.0, 255.0).round() as u8;
        }
    });
    if a.sharpen > 0.0 {
        sharpen(img, (a.sharpen / 100.0).clamp(0.0, 1.0) * 1.5);
    }
}

/// Unsharp mask with a 3×3 box blur.
fn sharpen(img: &mut RgbaImage, amount: f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 3 || h < 3 {
        return;
    }
    let src = img.as_raw().clone();
    let row_len = w * 4;
    par_rows(img, row_len, |y0, chunk| {
        for (dy, row) in chunk.chunks_exact_mut(row_len).enumerate() {
            let y = y0 + dy;
            let ys = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
            for x in 0..w {
                let xs = [x.saturating_sub(1), x, (x + 1).min(w - 1)];
                for c in 0..3 {
                    let mut sum = 0u32;
                    for &yy in &ys {
                        let base = yy * row_len;
                        for &xx in &xs {
                            sum += src[base + xx * 4 + c] as u32;
                        }
                    }
                    let v = src[y * row_len + x * 4 + c] as f32;
                    let blur = sum as f32 / 9.0;
                    row[x * 4 + c] = (v + (v - blur) * amount).clamp(0.0, 255.0).round() as u8;
                }
            }
        }
    });
}

fn small_button(ui: &mut egui::Ui, text: &str, width: f32, on: bool) -> egui::Response {
    use crate::theme::*;
    ui.add(
        egui::Button::new(RichText::new(text).color(if on { ACCENT_TEXT } else { INK }).font(FontId::new(12.5, medium())))
            .min_size(egui::vec2(width, 28.0))
            .fill(if on { ACCENT_SOFT } else { PAPER_RAISED })
            .stroke(Stroke::new(1.0, if on { ACCENT } else { LINE_STRONG })),
    )
}

impl crate::app::MosaicApp {
    /// Controls for mirroring, rotating and enhancing the reference picture (shown in the picture panel).
    pub fn reference_adjust_ui(&mut self, ui: &mut egui::Ui) {
        use crate::theme::*;
        let Some(r) = self.doc.reference.as_ref() else { return };
        let old = r.adjust.clone();
        let mut a = old.clone();
        let mut turn = 0;
        // One undo step per slider gesture: remember whether this press already pushed one.
        let gesture_id = egui::Id::unique("ref_adjust_undo_pushed");
        if !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.insert_temp(gesture_id, false));
        }

        let gap = ui.spacing().item_spacing.x;
        let half = ((ui.available_width() - gap) / 2.0).max(60.0);
        ui.horizontal(|ui| {
            if small_button(ui, "Mirror ↔", half, false).on_hover_text("Mirror left and right").clicked() {
                a.mirror_screen_h();
            }
            if small_button(ui, "Mirror ↕", half, false).on_hover_text("Mirror top and bottom").clicked() {
                a.mirror_screen_v();
            }
        });
        ui.horizontal(|ui| {
            if small_button(ui, "Rotate ↺ 90°", half, false).on_hover_text("Turn a quarter counter-clockwise").clicked() {
                turn = -1;
            }
            if small_button(ui, "Rotate ↻ 90°", half, false).on_hover_text("Turn a quarter clockwise").clicked() {
                turn = 1;
            }
        });
        a.rotate(turn);

        ui.add_space(4.0);
        let mut open = ui.data(|d| d.get_temp::<bool>(egui::Id::unique("ref_enhance_open"))).unwrap_or(!old.colours_untouched());
        let header = ui.horizontal(|ui| {
            let arrow = if open { "⏷" } else { "⏵" };
            let resp = ui.add(egui::Label::new(RichText::new(format!("{arrow} Enhance colours")).font(FontId::new(13.5, medium())).color(ACCENT_TEXT)).sense(egui::Sense::click()));
            if !a.colours_untouched() {
                ui.label(RichText::new("●").size(10.0).color(TERRACOTTA));
            }
            resp
        });
        if header.inner.clicked() {
            open = !open;
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("ref_enhance_open"), open));

        let mut slider_changed = false;
        if open {
            let third = ((ui.available_width() - 2.0 * gap) / 3.0).max(50.0);
            ui.horizontal(|ui| {
                if small_button(ui, "✨ Auto", third, a.auto).on_hover_text("Stretch each colour channel to the full range and add a little saturation").clicked() {
                    a.auto = !a.auto;
                }
                if small_button(ui, "Reset", third, false).on_hover_text("Undo all colour changes (keeps mirror and rotation)").clicked() {
                    a.reset_colours();
                }
                if small_button(ui, "Reset all", third, false).on_hover_text("Also undo mirroring and rotation").clicked() {
                    a = RefAdjust::default();
                }
            });
            let label_w = 78.0;
            let mut row = |ui: &mut egui::Ui, name: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, def: f32, log: bool| {
                ui.horizontal(|ui| {
                    let col = if *v != def { INK } else { INK_DIM };
                    let l = ui.add_sized([label_w, 20.0], egui::Label::new(RichText::new(name).size(12.5).color(col)).sense(egui::Sense::click()));
                    if l.on_hover_text("Double-click to reset").double_clicked() {
                        *v = def;
                        slider_changed = true;
                    }
                    ui.spacing_mut().slider_width = (ui.available_width() - 56.0).max(40.0);
                    let mut s = egui::Slider::new(v, range).logarithmic(log);
                    s = if log { s.fixed_decimals(2) } else { s.fixed_decimals(0) };
                    if ui.add(s).changed() {
                        slider_changed = true;
                    }
                });
            };
            row(ui, "Brightness", &mut a.brightness, -100.0..=100.0, 0.0, false);
            row(ui, "Contrast", &mut a.contrast, -100.0..=100.0, 0.0, false);
            row(ui, "Gamma", &mut a.gamma, 0.3..=3.0, 1.0, true);
            row(ui, "Saturation", &mut a.saturation, -100.0..=100.0, 0.0, false);
            row(ui, "Vibrance", &mut a.vibrance, -100.0..=100.0, 0.0, false);
            row(ui, "Warmth", &mut a.warmth, -100.0..=100.0, 0.0, false);
            row(ui, "Tint", &mut a.tint, -100.0..=100.0, 0.0, false);
            row(ui, "Sharpen", &mut a.sharpen, 0.0..=100.0, 0.0, false);
        }

        if a == old {
            return;
        }
        let pushed = ui.data(|d| d.get_temp::<bool>(gesture_id)).unwrap_or(false);
        if !(slider_changed && pushed) {
            self.push_undo();
        }
        if slider_changed && ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.insert_temp(gesture_id, true));
        }
        if turn % 2 != 0 {
            // A quarter turn swaps width and height: keep the picture's centre and size.
            if let Some((tl, br)) = self.reference_rect() {
                let c = (tl + br) * 0.5;
                let new_w = br.y - tl.y;
                let new_h = br.x - tl.x;
                if let Some(r) = &mut self.doc.reference {
                    r.width_mm = new_w.max(1.0);
                    r.offset = crate::geom::v2(c.x - new_w * 0.5, c.y - new_h * 0.5);
                }
            }
        }
        if let Some(r) = &mut self.doc.reference {
            r.adjust = a;
        }
        self.dirty = true;
        self.autosave_pending = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn test_img() -> RgbaImage {
        // 3 wide, 2 high, every pixel different.
        RgbaImage::from_fn(3, 2, |x, y| Rgba([(x * 40 + 10) as u8, (y * 100 + 20) as u8, 50, 255]))
    }

    #[test]
    fn defaults_change_nothing() {
        let img = RgbaImage::from_fn(17, 9, |x, y| Rgba([(x * 15) as u8, (y * 28) as u8, ((x + y) * 9) as u8, 255]));
        assert_eq!(process(&img, &RefAdjust::default()), img);
        let luts = colour_luts(&RefAdjust::default(), [(0.0, 255.0); 3]);
        for c in 0..3 {
            for v in 0..256 {
                assert_eq!(luts[c][v] as usize, v);
            }
        }
    }

    #[test]
    fn old_files_load() {
        let a: RefAdjust = serde_json::from_str("{\"flip_h\":true}").unwrap();
        assert!(a.flip_h && a.gamma == 1.0 && a.colours_untouched());
        let r: crate::model::ReferenceImage =
            serde_json::from_str("{\"path\":\"x.png\",\"opacity\":0.5,\"offset\":{\"x\":0.0,\"y\":0.0},\"width_mm\":100.0,\"visible\":true,\"on_top\":false}")
                .unwrap();
        assert_eq!(r.adjust, RefAdjust::default());
    }

    #[test]
    fn flips() {
        let img = test_img();
        let h = process(&img, &RefAdjust { flip_h: true, ..Default::default() });
        assert_eq!(h.get_pixel(0, 0), img.get_pixel(2, 0));
        assert_eq!(h.get_pixel(2, 1), img.get_pixel(0, 1));
        let v = process(&img, &RefAdjust { flip_v: true, ..Default::default() });
        assert_eq!(v.get_pixel(1, 0), img.get_pixel(1, 1));
    }

    #[test]
    fn rotations() {
        let img = test_img();
        let r1 = process(&img, &RefAdjust { quarter_turns: 1, ..Default::default() });
        assert_eq!(r1.dimensions(), (2, 3));
        // Clockwise: (x, y) → (h-1-y, x).
        for y in 0..2 {
            for x in 0..3 {
                assert_eq!(r1.get_pixel(1 - y, x), img.get_pixel(x, y));
            }
        }
        let r2 = process(&img, &RefAdjust { quarter_turns: 2, ..Default::default() });
        assert_eq!(r2.dimensions(), (3, 2));
        assert_eq!(r2.get_pixel(0, 0), img.get_pixel(2, 1));
        let r3 = process(&img, &RefAdjust { quarter_turns: 3, ..Default::default() });
        assert_eq!(r3.dimensions(), (2, 3));
        assert_eq!(r3.get_pixel(0, 2), img.get_pixel(0, 0));
        // Four turns, or turning back, gives the original.
        let mut a = RefAdjust::default();
        a.rotate(-1);
        assert_eq!(a.quarter_turns, 3);
        a.rotate(1);
        assert_eq!(process(&img, &a), img);
    }

    #[test]
    fn screen_mirror_after_turn() {
        let img = test_img();
        let turned = RefAdjust { quarter_turns: 1, ..Default::default() };
        let mut a = turned.clone();
        a.mirror_screen_h();
        let shown = process(&img, &turned);
        let mirrored = process(&img, &a);
        let mut expect = shown.clone();
        image::imageops::flip_horizontal_in_place(&mut expect);
        assert_eq!(mirrored, expect);
    }

    #[test]
    fn auto_stretches_range() {
        let img = RgbaImage::from_fn(64, 64, |x, y| {
            let v = (60 + (x + y) * 120 / 126) as u8;
            Rgba([v, v, v, 255])
        });
        let out = process(&img, &RefAdjust { auto: true, ..Default::default() });
        let (mut lo, mut hi) = (255u8, 0u8);
        for p in out.pixels() {
            lo = lo.min(p[0]);
            hi = hi.max(p[0]);
        }
        assert!(lo <= 5 && hi >= 250, "range {lo}..{hi}");
    }

    #[test]
    fn brightness_and_contrast_move_values() {
        let img = RgbaImage::from_fn(4, 1, |x, _| Rgba([(x * 60 + 40) as u8, 128, 100, 255]));
        let b = process(&img, &RefAdjust { brightness: 40.0, ..Default::default() });
        assert!(b.pixels().zip(img.pixels()).all(|(o, i)| o[1] > i[1]));
        let c = process(&img, &RefAdjust { contrast: 50.0, ..Default::default() });
        assert!(c.get_pixel(0, 0)[0] < img.get_pixel(0, 0)[0]);
        assert!(c.get_pixel(3, 0)[0] > img.get_pixel(3, 0)[0]);
        let g = process(&img, &RefAdjust { saturation: -100.0, ..Default::default() });
        let p = g.get_pixel(0, 0);
        assert!(p[0] == p[1] && p[1] == p[2]);
    }

    /// Writes before/after pictures to MOSAIC_SHOTS (or the current folder) for a visual check.
    #[test]
    #[ignore]
    fn ref_shots() {
        let dir = std::env::var("MOSAIC_SHOTS").unwrap_or_else(|_| ".".into());
        let _ = std::fs::create_dir_all(&dir);
        let src = std::env::var("REF_PICTURE").ok();
        let img = match src {
            Some(p) => RefOriginal::load(std::path::Path::new(&p)).unwrap().full.as_ref().clone(),
            None => RgbaImage::from_fn(600, 400, |x, y| Rgba([(80 + x / 8) as u8, (70 + y / 6) as u8, 110, 255])),
        };
        let img = downscale(img, 900);
        let cases: Vec<(&str, RefAdjust)> = vec![
            ("orig", RefAdjust::default()),
            ("auto", RefAdjust { auto: true, ..Default::default() }),
            ("rot1_fliph", RefAdjust { quarter_turns: 1, flip_h: true, ..Default::default() }),
            ("warm_vib", RefAdjust { warmth: 50.0, vibrance: 60.0, ..Default::default() }),
            ("contrast_sharp", RefAdjust { contrast: 40.0, gamma: 1.3, sharpen: 80.0, ..Default::default() }),
        ];
        for (name, a) in cases {
            let t = std::time::Instant::now();
            let out = process(&img, &a);
            eprintln!("{name}: {:?}", t.elapsed());
            out.save(format!("{dir}/{name}.png")).unwrap();
        }
        // Timing on a big picture.
        let big = image::imageops::resize(&img, 4096, 2730, image::imageops::FilterType::Nearest);
        let t = std::time::Instant::now();
        let _ = process(&big, &RefAdjust { auto: true, vibrance: 30.0, sharpen: 50.0, quarter_turns: 1, ..Default::default() });
        eprintln!("4096 px, everything: {:?}", t.elapsed());
    }
}
