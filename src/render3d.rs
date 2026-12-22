//! Realistic rendering of the mosaic: tiles with material, relief and light from a set angle –
//! a preview of how the physical mosaic will look.
//!
//! The picture is rendered on the CPU (`engine`) in a background thread and shown as a texture
//! over the board. It is rebuilt when the document or the settings change (detected with a cheap
//! fingerprint, so no other code has to report changes), but not while the user drags.
//!
//! Dragging with the right mouse button tilts the board in the hands (`Tilt`) while the light
//! stays fixed in the room: the picture is drawn as a perspective mesh and re-shaded from a cached
//! geometry buffer (`GBuffer`) at a lower resolution while the mouse moves, sharp after release.

mod engine;

pub use engine::{build_gbuffer, doc_fingerprint, geometry_fingerprint, render_realistic, shade, GBuffer, LightPreset, Material, RenderSettings, Tilt};

use crate::app::{MosaicApp, ViewMode};
use crate::canvas::View;
use crate::geom::v2;
use crate::theme::*;
use eframe::egui;
use egui::{Color32, FontId, PointerButton, Pos2, Rect, Sense, Stroke};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// Longest side of the picture rendered for the view.
const BASE_LONG_SIDE: f32 = 2400.0;
/// Upper limit when zoomed in (texture size).
const MAX_LONG_SIDE: f32 = 4096.0;
/// Quick preview while light settings are being changed or the board is tilted.
const QUICK_LONG_SIDE: f32 = 1100.0;
/// Longest side of an exported picture.
const MAX_EXPORT_SIDE: f32 = 16000.0;
/// Largest geometry buffer kept in memory (pixels, ≈ 2560 × 1640, 20 bytes each).
const MAX_CACHED_PX: usize = 4_200_000;
/// Tilt per point of mouse movement (degrees).
const TILT_DEG_PER_POINT: f32 = 0.35;

struct Done {
    key: u64,
    px_per_mm: f32,
    img: image::RgbaImage,
    secs: f32,
}

#[allow(dead_code)]
struct Job {
    key: u64,
    px_per_mm: f32,
    rx: Receiver<Done>,
}

/// Geometry buffers kept between renders: slot 0 for the quick resolution, slot 1 for the sharp one.
#[derive(Default)]
struct GCache {
    slots: [Option<(u64, Arc<GBuffer>)>; 2],
}

impl GCache {
    fn get(&self, key: u64) -> Option<Arc<GBuffer>> {
        self.slots.iter().flatten().find(|(k, _)| *k == key).map(|(_, g)| g.clone())
    }
}

/// Settings and the cached picture of the realistic view.
pub struct RenderState {
    pub settings: RenderSettings,
    /// How the board is turned in the hands (right-drag on the board).
    pub tilt: Tilt,
    /// The board is being tilted with the mouse right now.
    tilting: bool,
    /// When a tilt slider was last dragged.
    tilt_slider_at: f64,
    /// Times of the pictures shown while tilting (for the frame rate).
    tilt_frames: VecDeque<f64>,
    tex: Option<egui::TextureHandle>,
    /// Fingerprint (document + settings + tilt) and resolution of the picture in `tex`.
    tex_key: u64,
    tex_px_per_mm: f32,
    tex_size: [usize; 2],
    job: Option<Job>,
    /// Last seen fingerprints and when they changed.
    doc_key: u64,
    doc_changed_at: f64,
    set_key: u64,
    set_changed_at: f64,
    /// The cached picture does not match the document any more.
    stale: bool,
    /// Resolution the view would like (pixels per mm on screen), noted while painting.
    wanted_px_per_mm: Cell<f32>,
    last_secs: f32,
    export_rx: Option<Receiver<String>>,
    gcache: Arc<Mutex<GCache>>,
}

impl Default for RenderState {
    fn default() -> Self {
        RenderState {
            settings: RenderSettings::default(),
            tilt: Tilt::default(),
            tilting: false,
            tilt_slider_at: f64::NEG_INFINITY,
            tilt_frames: VecDeque::new(),
            tex: None,
            tex_key: 0,
            tex_px_per_mm: 0.0,
            tex_size: [0, 0],
            job: None,
            doc_key: 0,
            doc_changed_at: 0.0,
            set_key: 0,
            set_changed_at: f64::NEG_INFINITY,
            stale: true,
            wanted_px_per_mm: Cell::new(0.0),
            last_secs: 0.0,
            export_rx: None,
            gcache: Arc::new(Mutex::new(GCache::default())),
        }
    }
}

fn combine(doc: u64, set: u64) -> u64 {
    doc ^ set.rotate_left(17).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

impl RenderState {
    /// Resolution for the view: based on the board size, sharper when zoomed in.
    fn target_px_per_mm(&self, long_mm: f32) -> f32 {
        let long = long_mm.max(1.0);
        let base = (BASE_LONG_SIDE / long).min(6.0);
        let cap = (MAX_LONG_SIDE / long).min(14.0);
        base.max(self.wanted_px_per_mm.get().min(cap)).min(cap.max(base))
    }

    /// Pictures per second shown during the current (or last) tilt.
    fn tilt_fps(&self) -> f32 {
        match (self.tilt_frames.front(), self.tilt_frames.back()) {
            (Some(a), Some(b)) if self.tilt_frames.len() > 2 && b > a => (self.tilt_frames.len() - 1) as f32 / (b - a) as f32,
            _ => 0.0,
        }
    }
}

impl MosaicApp {
    /// Called once per frame: (re)build the realistic picture when needed.
    pub fn update_realistic(&mut self, ctx: &egui::Context) {
        // A finished export.
        if let Some(rx) = &self.render.export_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.render.export_rx = None;
                    self.flash(msg);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => {
                    self.render.export_rx = None;
                    self.flash("Export of the realistic picture failed");
                }
            }
        }
        let now = ctx.input(|i| i.time);
        // A finished render: upload it.
        if let Some(job) = &self.render.job {
            match job.rx.try_recv() {
                Ok(done) => {
                    let size = [done.img.width() as usize, done.img.height() as usize];
                    let ci = egui::ColorImage::from_rgba_unmultiplied(size, done.img.as_raw());
                    let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                    match &mut self.render.tex {
                        Some(t) => t.set(ci, opts),
                        None => self.render.tex = Some(ctx.load_texture("realistic-render", ci, opts)),
                    }
                    self.render.tex_key = done.key;
                    self.render.tex_px_per_mm = done.px_per_mm;
                    self.render.tex_size = size;
                    self.render.last_secs = done.secs;
                    self.render.job = None;
                    if self.render.tilting {
                        let f = &mut self.render.tilt_frames;
                        f.push_back(now);
                        while f.front().is_some_and(|t| now - t > 1.5) {
                            f.pop_front();
                        }
                    }
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(if self.render.tilting { 5 } else { 40 })),
                Err(TryRecvError::Disconnected) => self.render.job = None,
            }
        }
        if self.view_mode != ViewMode::Realistic {
            // Out of the preview: the geometry buffers are not needed (the picture is kept).
            if self.render.job.is_none() {
                if let Ok(mut c) = self.render.gcache.try_lock() {
                    c.slots = [None, None];
                }
            }
            self.render.tilting = false;
            return;
        }
        let dk = doc_fingerprint(&self.doc);
        let sk = self.render.settings.fingerprint();
        if dk != self.render.doc_key {
            self.render.doc_key = dk;
            self.render.doc_changed_at = now;
        }
        if sk != self.render.set_key {
            self.render.set_key = sk;
            self.render.set_changed_at = now;
        }
        let key = combine(dk, sk ^ self.render.tilt.fingerprint().rotate_left(29));
        self.render.stale = self.render.tex.is_none() || self.render.tex_key != key;
        if self.render.job.is_some() {
            return;
        }
        let long = self.doc.width_mm.max(self.doc.height_mm);
        let target = self.render.target_px_per_mm(long);
        let sharper = target > self.render.tex_px_per_mm * 1.2;
        if !self.render.stale && !sharper {
            return;
        }
        let have_tex = self.render.tex.is_some();
        // Wait while the user drags things on the board, and a moment after each edit.
        if have_tex && self.render.tex_key != key {
            if self.drag.is_some() {
                return;
            }
            let quiet = now - self.render.doc_changed_at;
            if quiet < 0.12 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(0.12 - quiet + 0.01));
                return;
            }
        }
        // While light settings are being changed or the board is tilted: quick small pictures,
        // the sharp one after.
        let busy_settings = now - self.render.set_changed_at < 0.5;
        let slider_tilt = now - self.render.tilt_slider_at < 0.25;
        let quick = have_tex && (busy_settings || slider_tilt || self.render.tilting);
        let ppm = if quick {
            if busy_settings || slider_tilt {
                ctx.request_repaint_after(std::time::Duration::from_millis(if busy_settings { 520 } else { 270 }));
            }
            (QUICK_LONG_SIDE / long).min(target)
        } else {
            target
        };
        if !self.render.stale && ppm <= self.render.tex_px_per_mm * 1.01 {
            return;
        }
        let settings = self.render.settings.clone();
        // The geometry buffer is reused when only the light, the grout colour or the tilt changed.
        let gkey = combine(combine(dk, geometry_fingerprint(&settings)), ppm.to_bits() as u64);
        let cached = self.render.gcache.lock().map(|c| c.get(gkey)).unwrap_or(None);
        let doc = if cached.is_none() { Some(self.doc.clone()) } else { None };
        let grout = settings.grout_color.unwrap_or(self.doc.grout);
        let tilt = self.render.tilt;
        let slot = if quick { 0 } else { 1 };
        let cache = self.render.gcache.clone();
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::Builder::new()
            .name("realistic-render".into())
            .spawn(move || {
                let t0 = std::time::Instant::now();
                let g = match (cached, doc) {
                    (Some(g), _) => g,
                    (None, Some(doc)) => {
                        let g = Arc::new(build_gbuffer(&doc, ppm, &settings));
                        if let Ok(mut c) = cache.lock() {
                            c.slots[slot] = if g.w * g.h <= MAX_CACHED_PX { Some((gkey, g.clone())) } else { None };
                        }
                        g
                    }
                    (None, None) => return,
                };
                let img = shade(&g, grout, &settings, tilt);
                let _ = tx.send(Done { key, px_per_mm: ppm, img, secs: t0.elapsed().as_secs_f32() });
                repaint.request_repaint();
            })
            .ok();
        self.render.job = Some(Job { key, px_per_mm: ppm, rx });
    }

    /// Right-drag on the board in the Preview stage: tilt the board (horizontal = turn about the
    /// vertical axis, vertical = about the horizontal axis); double right-click straightens it.
    pub fn realistic_tilt_input(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        let r = &mut self.render;
        if resp.double_clicked_by(PointerButton::Secondary) {
            r.tilt = Tilt::default();
            r.tilting = false;
            return;
        }
        if resp.dragged_by(PointerButton::Secondary) {
            if !r.tilting {
                r.tilting = true;
                r.tilt_frames.clear();
            }
            let d = resp.drag_delta();
            if d != egui::Vec2::ZERO {
                r.tilt = Tilt::new(r.tilt.pitch_deg + d.y * TILT_DEG_PER_POINT, r.tilt.yaw_deg + d.x * TILT_DEG_PER_POINT);
            }
            ui.ctx().request_repaint();
        } else {
            r.tilting = false;
        }
    }

    /// Paint the realistic picture over the board. Returns false when nothing was painted
    /// (the flat tiles are drawn instead).
    pub fn paint_realistic(&self, painter: &egui::Painter, view: View) -> bool {
        self.render.wanted_px_per_mm.set(view.zoom * painter.ctx().pixels_per_point());
        let board = Rect::from_min_max(view.to_screen(v2(0.0, 0.0)), view.to_screen(v2(self.doc.width_mm, self.doc.height_mm)));
        let busy = self.render.job.is_some() || self.render.stale;
        let note = |text: &str| {
            let p = painter.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("render3d-note"))).with_clip_rect(painter.clip_rect());
            let pos = Pos2::new(board.left().max(painter.clip_rect().left()) + 10.0, board.top().max(painter.clip_rect().top()) + 10.0);
            let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), ON_ACCENT);
            let r = Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(8.0, 4.0));
            p.rect_filled(r, 6.0, INK.gamma_multiply(0.85));
            p.galley(pos, galley, ON_ACCENT);
        };
        let Some(tex) = &self.render.tex else {
            note("Rendering realistic view…");
            return false;
        };
        // While tiles are dragged the old picture would hide the change: show the live flat tiles.
        if self.render.stale && self.drag.is_some() {
            return false;
        }
        if self.render.tilt.is_flat() {
            painter.image(tex.id(), board, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        } else {
            paint_tilted(painter, tex.id(), board, self.render.tilt);
        }
        if busy && self.render.stale && !self.render.tilting {
            note("Rendering…");
        }
        true
    }

    /// The grout colour of the design (the same setting as in Board settings), shown at the top
    /// of the Preview panel so it is always in view.
    pub fn grout_colour_row(&mut self, ui: &mut egui::Ui) {
        self.render.settings.grout_color = None;
        ui.horizontal(|ui| {
            ui.add_sized([84.0, 20.0], egui::Label::new(egui::RichText::new("Grout").color(ACCENT_TEXT).strong()));
            let g = self.doc.grout;
            let mut arr = [g.0, g.1, g.2];
            if ui.color_edit_button_srgb(&mut arr).on_hover_text("The colour of the grout between the tiles").changed() {
                self.doc.grout = crate::model::Rgb(arr[0], arr[1], arr[2]);
                self.dirty = true;
            }
            for (name, c) in [("White", (236, 233, 226)), ("Grey", (150, 150, 146)), ("Anthracite", (64, 66, 70))] {
                let col = egui::Color32::from_rgb(c.0, c.1, c.2);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                ui.painter().rect(rect, 4.0, col, egui::Stroke::new(1.0, egui::Color32::from_gray(150)), egui::StrokeKind::Inside);
                if resp.on_hover_text(name).clicked() {
                    self.push_undo();
                    self.doc.grout = crate::model::Rgb(c.0, c.1, c.2);
                    self.dirty = true;
                }
            }
        });
    }

    /// Light angle, material and other settings of the realistic view (shown in the side panel).
    pub fn realistic_settings_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.render.settings;
        ui.label(egui::RichText::new("Light").color(ACCENT_TEXT).strong());
        ui.horizontal_wrapped(|ui| {
            let current = s.preset();
            for p in LightPreset::ALL {
                if ui.selectable_label(current == Some(p), p.label()).on_hover_text(p.hint()).clicked() {
                    p.apply(s);
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            light_dial(ui, s);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(format!("From {} ", compass(s.azimuth_deg))).color(INK_DIM));
                ui.label(egui::RichText::new(format!("{:.0}° around, {:.0}° high", s.azimuth_deg, s.elevation_deg)).color(INK_MUTED).small());
                ui.label(egui::RichText::new("Drag the dial to turn the light.").color(INK_MUTED).small());
            });
        });
        ui.add_space(4.0);
        slider_row(ui, "Height", egui::Slider::new(&mut s.elevation_deg, 5.0..=90.0).suffix("°"));
        slider_row(ui, "Angle", egui::Slider::new(&mut s.azimuth_deg, 0.0..=359.0).suffix("°"));
        slider_row(ui, "Brightness", egui::Slider::new(&mut s.intensity, 0.3..=2.0));
        slider_row(ui, "Room light", egui::Slider::new(&mut s.ambient, 0.0..=1.0));
        slider_row(ui, "Soft shadows", egui::Slider::new(&mut s.softness, 0.0..=1.0));
        ui.add_space(6.0);
        // Tilt: the board turned in the hands, the light stays where it is.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Tilt").color(ACCENT_TEXT).strong());
            let flat = self.render.tilt.is_flat();
            ui.label(egui::RichText::new(tilt_text(self.render.tilt)).color(INK_DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!flat, egui::Button::new("Straighten").small()).on_hover_text("Lay the board flat again (or double right-click it)").clicked() {
                    self.render.tilt = Tilt::default();
                }
            });
        });
        let t = &mut self.render.tilt;
        let (mut pitch, mut yaw) = (t.pitch_deg, t.yaw_deg);
        let a = slider_row(ui, "Forward", egui::Slider::new(&mut pitch, -Tilt::MAX_DEG..=Tilt::MAX_DEG).suffix("°").custom_formatter(|v, _| format!("{v:.0}")))
            .on_hover_text("Turn the board about its horizontal axis: positive = top edge towards you");
        let b = slider_row(ui, "Sideways", egui::Slider::new(&mut yaw, -Tilt::MAX_DEG..=Tilt::MAX_DEG).suffix("°").custom_formatter(|v, _| format!("{v:.0}")))
            .on_hover_text("Turn the board about its vertical axis: positive = left edge towards you");
        // Only a change by the user (the right-drag on the board sets fractions of a degree).
        if (a.changed() || b.changed()) && ((pitch - t.pitch_deg).abs() > 1e-3 || (yaw - t.yaw_deg).abs() > 1e-3) {
            *t = Tilt::new(pitch, yaw);
        }
        if a.dragged() || b.dragged() {
            self.render.tilt_slider_at = ui.input(|i| i.time);
        }
        ui.label(egui::RichText::new("Right-drag the board to turn it in your hands; the light stays put.").color(INK_MUTED).small());
        ui.add_space(6.0);
        self.preview_textures_ui(ui);
        let s = &mut self.render.settings;
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Grout").color(ACCENT_TEXT).strong());
        slider_row(ui, "Tiles stand out", egui::Slider::new(&mut s.grout_depth_mm, 0.0..=4.0).suffix(" mm"));
        if ui.small_button("Reset look").on_hover_text("Default light and grout depth").clicked() {
            *s = RenderSettings::default();
        }
        ui.add_space(6.0);
        let exporting = self.render.export_rx.is_some();
        if ui.add_enabled(!exporting, egui::Button::new("Export realistic picture…")).on_hover_text(format!("PNG at {} dpi, lying flat", self.doc.dpi)).clicked() {
            self.export_realistic_png();
        }
        let info = if self.render.tilting && self.render.tilt_fps() > 0.0 {
            format!("Tilting: {} × {} px, {:.0} pictures/s", self.render.tex_size[0], self.render.tex_size[1], self.render.tilt_fps())
        } else if self.render.job.is_some() {
            "Rendering…".to_string()
        } else if self.render.tex.is_some() {
            format!("{} × {} px in {:.2} s", self.render.tex_size[0], self.render.tex_size[1], self.render.last_secs)
        } else {
            String::new()
        };
        ui.label(egui::RichText::new(info).color(INK_MUTED).small());
    }

    /// The textures of the tiles: the default for colours without their own, and which colours
    /// have which (set in Design › Colour, or by right-clicking a swatch or a tile).
    fn preview_textures_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Textures").color(ACCENT_TEXT).strong());
        // The colours on the board, by texture.
        let texture_of = self.doc.texture_of();
        let mut used: Vec<(Material, Vec<crate::model::Rgb>)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for r in &self.doc.rows {
            for t in &r.tesserae {
                let c = r.color_of(t);
                if c.finish().is_some() || !seen.insert(c) {
                    continue;
                }
                let m = texture_of.get(c);
                match used.iter_mut().find(|(k, _)| *k == m) {
                    Some((_, v)) => v.push(c),
                    None => used.push((m, vec![c])),
                }
            }
        }
        drop(texture_of);
        used.sort_by_key(|(m, _)| *m as u8);
        for (m, cols) in &used {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                crate::canvas::paint_swatch_tex(ui.painter(), r, 3, cols[0], Some(*m));
                ui.label(egui::RichText::new(m.label()).color(INK_DIM));
                let n = cols.len();
                ui.label(egui::RichText::new(if n == 1 { "1 colour".to_string() } else { format!("{n} colours") }).color(INK_MUTED).small());
            });
        }
        ui.add_space(2.0);
        ui.label(egui::RichText::new("Colours without a texture of their own:").color(INK_MUTED).small());
        let d = self.doc.texture;
        if let Some(Some(m)) = crate::canvas::texture_chips(ui, crate::model::Rgb(196, 190, 178), Some(d), None) {
            if m != d {
                self.push_undo();
                self.doc.texture = m;
                self.dirty = true;
            }
        }
        ui.label(egui::RichText::new(self.doc.texture.hint()).color(INK_MUTED).small());
        ui.label(egui::RichText::new("Each colour can have its own texture: Design › Colour, or right-click a swatch or a tile.").color(INK_MUTED).small());
    }

    /// Save the realistic render as a PNG picture (file dialog).
    pub fn export_realistic_png(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG picture", &["png"])
            .set_file_name(format!("{} (realistic).png", self.doc.name))
            .set_title("Export realistic picture")
            .save_file()
        else {
            return;
        };
        let long = self.doc.width_mm.max(self.doc.height_mm).max(1.0);
        let ppm = (self.doc.dpi.max(10) as f32 / 25.4).min(MAX_EXPORT_SIDE / long);
        let doc = self.doc.clone();
        let settings = self.render.settings.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let img = render_realistic(&doc, ppm, &settings);
            let msg = match img.save(&path) {
                Ok(()) => format!("Exported realistic picture {} × {} px", img.width(), img.height()),
                Err(e) => format!("Export failed: {e}"),
            };
            let _ = tx.send(msg);
        });
        self.render.export_rx = Some(rx);
        self.flash("Rendering the realistic picture…");
    }
}

/// "lying flat", or how far the board is turned (the sliders below give both angles).
fn tilt_text(t: Tilt) -> String {
    if t.is_flat() {
        "lying flat".into()
    } else {
        format!("turned {:.0}°", t.to_world([0.0, 0.0, 1.0])[2].clamp(-1.0, 1.0).acos().to_degrees())
    }
}

/// Draw the rendered board turned by `tilt` in perspective around its centre: a fine grid mesh
/// (so the texture follows the perspective), with a soft shadow on the table under it.
fn paint_tilted(painter: &egui::Painter, tex: egui::TextureId, board: Rect, tilt: Tilt) {
    let c = board.center();
    let (hw, hh) = (board.width() * 0.5, board.height() * 0.5);
    // A mild perspective: the eye at 2.2 board diagonals.
    let dist = 4.4 * (hw * hw + hh * hh).sqrt();
    let project = |u: f32, v: f32| -> Pos2 {
        let p = tilt.to_world([u * hw, v * hh, 0.0]);
        let f = dist / (dist - p[2]).max(dist * 0.2);
        Pos2::new(c.x + p[0] * f, c.y + p[1] * f)
    };
    // Cover the flat board and its shadow, drawn under the picture.
    painter.rect_filled(board.expand(48.0), 0.0, TABLE);
    // The board is held above the table: a soft shadow, larger and further away the more the
    // board is turned.
    let corners = [project(-1.0, -1.0), project(1.0, -1.0), project(1.0, 1.0), project(-1.0, 1.0)];
    let cen = Pos2::new(corners.iter().map(|q| q.x).sum::<f32>() / 4.0, corners.iter().map(|q| q.y).sum::<f32>() / 4.0);
    let amount = (tilt.pitch_deg.abs().max(tilt.yaw_deg.abs()) / Tilt::MAX_DEG).clamp(0.0, 1.0);
    let off = egui::vec2(0.0, 10.0 + 14.0 * amount);
    let layers = 9;
    for i in (0..layers).rev() {
        let grow = 2.0 + i as f32 * (3.0 + 2.0 * amount);
        let pts: Vec<Pos2> = corners.iter().map(|q| *q + (*q - cen).normalized() * grow + off).collect();
        painter.add(egui::Shape::convex_polygon(pts, Color32::from_black_alpha(8), Stroke::NONE));
    }
    const N: u32 = 32;
    let mut mesh = egui::Mesh::with_texture(tex);
    for j in 0..=N {
        for i in 0..=N {
            let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
            mesh.vertices.push(egui::epaint::Vertex { pos: project(u * 2.0 - 1.0, v * 2.0 - 1.0), uv: Pos2::new(u, v), color: Color32::WHITE });
        }
    }
    for j in 0..N {
        for i in 0..N {
            let a = j * (N + 1) + i;
            let b = a + N + 1;
            mesh.add_triangle(a, a + 1, b + 1);
            mesh.add_triangle(a, b + 1, b);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    // A fine dark edge: the side of the panel.
    painter.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(60))));
}

fn compass(az: f32) -> &'static str {
    const NAMES: [&str; 8] = ["the top", "the top right", "the right", "the bottom right", "the bottom", "the bottom left", "the left", "the top left"];
    NAMES[(((az.rem_euclid(360.0) + 22.5) / 45.0) as usize) % 8]
}

/// A round dial: the board seen from above with the light as a sun. Drag the sun to set the
/// direction; nearer the middle = higher light.
fn light_dial(ui: &mut egui::Ui, s: &mut RenderSettings) {
    let size = 92.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click_and_drag());
    let c = rect.center();
    let r = size * 0.5 - 6.0;
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() {
            let d = p - c;
            if d.length() > 2.0 {
                s.azimuth_deg = d.x.atan2(-d.y).to_degrees().rem_euclid(360.0).round();
                let k = (d.length() / r).clamp(0.0, 1.0);
                s.elevation_deg = (90.0 * (1.0 - k)).clamp(5.0, 90.0).round();
            }
        }
    }
    let p = ui.painter_at(rect.expand(2.0));
    p.circle_filled(c, r + 4.0, PAPER_SUNK);
    p.circle_stroke(c, r + 4.0, Stroke::new(1.0, LINE));
    p.circle_stroke(c, r, Stroke::new(1.0, LINE_STRONG));
    p.circle_stroke(c, r * 0.5, Stroke::new(1.0, LINE_STRONG.gamma_multiply(0.6)));
    // The board in the middle.
    let board = Rect::from_center_size(c, egui::vec2(r * 0.55, r * 0.42));
    p.rect_filled(board, 2.0, PAPER_RAISED);
    p.rect_stroke(board, 2.0, Stroke::new(1.0, INK_DIM), egui::StrokeKind::Inside);
    let az = s.azimuth_deg.to_radians();
    let k = 1.0 - s.elevation_deg.clamp(0.0, 90.0) / 90.0;
    let sun = c + egui::vec2(az.sin(), -az.cos()) * (r * k);
    // Shadow side of the little board.
    let off = egui::vec2(-az.sin(), az.cos()) * (2.0 + 4.0 * k);
    p.rect_stroke(board.translate(off), 2.0, Stroke::new(1.5, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
    p.line_segment([c, sun], Stroke::new(1.0, INK_MUTED));
    // The sun in warm terracotta, darker under the pointer.
    let col = if resp.hovered() || resp.dragged() { Color32::from_rgb(0x96, 0x3c, 0x22) } else { TERRACOTTA };
    p.circle_filled(sun, 6.0, col);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let dir = egui::vec2(a.cos(), a.sin());
        p.line_segment([sun + dir * 8.0, sun + dir * 10.5], Stroke::new(1.2, col));
    }
    resp.on_hover_text("Drag the sun: direction of the light; nearer the middle = higher");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::*;
    use crate::model::*;

    fn single_tile_doc(color: Rgb) -> Document {
        let mut d = Document { width_mm: 40.0, height_mm: 40.0, grout: Rgb(200, 200, 195), ..Default::default() };
        let id = d.new_id();
        let poly = vec![v2(10.0, 10.0), v2(30.0, 10.0), v2(30.0, 30.0), v2(10.0, 30.0)];
        d.rows.push(Row {
            id,
            kind: RowKind::Cut,
            ctrl: vec![v2(20.0, 20.0)],
            closed: false,
            params: RowParams::default(),
            seed: 1,
            colors: vec![color],
            base_color: color,
            tesserae: vec![Tessera { poly, slot: 0 }],
            clip: None,
            baked: true,
            photo_snap: None,
        });
        d
    }

    fn avg(img: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> [f32; 3] {
        let mut s = [0f32; 3];
        let mut n = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = img.get_pixel(x, y);
                for c in 0..3 {
                    s[c] += p[c] as f32;
                }
                n += 1.0;
            }
        }
        [s[0] / n, s[1] / n, s[2] / n]
    }

    #[test]
    fn flat_tile_keeps_its_colour() {
        for mat in Material::ALL {
            for col in [Rgb(180, 40, 40), Rgb(40, 90, 160), Rgb(230, 220, 200), Rgb(30, 30, 30)] {
                // Each piece shows another part of the slab (a vein, a cloud): on average over a
                // few pieces the middle of the tile keeps the design colour.
                let mut c = [0f32; 3];
                for id in 1..=6u64 {
                    let mut d = single_tile_doc(col);
                    d.texture = mat;
                    d.rows[0].id = id * 104_729;
                    let img = render_realistic(&d, 4.0, &RenderSettings::default());
                    assert_eq!(img.width(), 160);
                    let a = avg(&img, 60, 60, 100, 100);
                    for k in 0..3 {
                        c[k] += a[k] / 6.0;
                    }
                }
                let dist = ((c[0] - col.0 as f32).powi(2) + (c[1] - col.1 as f32).powi(2) + (c[2] - col.2 as f32).powi(2)).sqrt();
                assert!(dist < 30.0, "{mat:?} {col:?} rendered as {c:?} (distance {dist})");
            }
        }
    }

    #[test]
    fn grout_shadow_side_is_darker() {
        let d = single_tile_doc(Rgb(120, 120, 120));
        let st = RenderSettings { azimuth_deg: 270.0, elevation_deg: 30.0, grout_depth_mm: 2.0, ..Default::default() };
        // Light from the left: the shadow falls on the grout right of the tile.
        let img = render_realistic(&d, 4.0, &st);
        let lit = avg(&img, 4 * 6, 4 * 15, 4 * 9, 4 * 25);
        let dark = avg(&img, 4 * 31, 4 * 15, 4 * 34, 4 * 25);
        assert!(dark[0] + 20.0 < lit[0], "shadow {dark:?} vs lit {lit:?}");
    }

    #[test]
    fn fingerprint_follows_changes() {
        let mut d = single_tile_doc(Rgb(10, 20, 30));
        let a = doc_fingerprint(&d);
        assert_eq!(a, doc_fingerprint(&d.clone()));
        d.rows[0].tesserae[0].poly[1].x += 0.5;
        let b = doc_fingerprint(&d);
        assert_ne!(a, b);
        d.rows[0].colors[0] = Rgb(11, 20, 30);
        assert_ne!(b, doc_fingerprint(&d));
        let s = RenderSettings::default();
        let s2 = RenderSettings { elevation_deg: 36.0, ..Default::default() };
        assert_ne!(s.fingerprint(), s2.fingerprint());
    }

    /// (largest channel difference, mean difference) of two pictures of the same size.
    fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> (u8, f32) {
        assert_eq!(a.dimensions(), b.dimensions());
        let mut max = 0u8;
        let mut sum = 0u64;
        for (p, q) in a.as_raw().iter().zip(b.as_raw()) {
            let d = p.abs_diff(*q);
            max = max.max(d);
            sum += d as u64;
        }
        (max, sum as f32 / a.as_raw().len() as f32)
    }

    /// Spread (standard deviation of the brightness) in a square of the picture.
    fn spread(img: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> f32 {
        let lum: Vec<f32> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y, x))).map(|(y, x)| {
            let p = img.get_pixel(x, y);
            (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0
        }).collect();
        let mean = lum.iter().sum::<f32>() / lum.len() as f32;
        (lum.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / lum.len() as f32).sqrt()
    }

    #[test]
    fn each_colour_renders_with_its_own_texture() {
        let col = Rgb(0xe3, 0xdd, 0xd2);
        let mut d = single_tile_doc(col);
        d.palette = Palette::new("t", vec![col]);
        let st = RenderSettings { elevation_deg: 70.0, ..Default::default() };
        d.texture = Material::GlazedCeramic;
        let plain = render_realistic(&d, 4.0, &st);
        let key = doc_fingerprint(&d);
        d.palette.set_texture(col, Some(Material::Marble));
        assert_ne!(key, doc_fingerprint(&d), "the texture must start a new render");
        let marble = render_realistic(&d, 4.0, &st);
        let (_, mean) = diff(&plain, &marble);
        assert!(mean > 0.3, "marble looks like ceramic (mean difference {mean})");
        // Veins and clouds: much more going on inside the pieces than in an even glaze (each
        // piece shows another part of the slab, so look at several).
        let mut spreads = Vec::new();
        for id in 1..9u64 {
            let mut e = d.clone();
            e.rows[0].id = id * 7919;
            let mut f = e.clone();
            f.palette.set_texture(col, None);
            let (a, b) = (spread(&render_realistic(&f, 4.0, &st), 50, 50, 110, 110), spread(&render_realistic(&e, 4.0, &st), 50, 50, 110, 110));
            spreads.push((a, b));
        }
        let ceramic = spreads.iter().map(|s| s.0).sum::<f32>() / 8.0;
        let marble_mean = spreads.iter().map(|s| s.1).sum::<f32>() / 8.0;
        assert!(marble_mean > ceramic * 1.3, "marble spread {marble_mean}, ceramic {ceramic}");
        // Still the colour of the design on the whole.
        let c = avg(&marble, 50, 50, 110, 110);
        let dist = ((c[0] - col.0 as f32).powi(2) + (c[1] - col.1 as f32).powi(2) + (c[2] - col.2 as f32).powi(2)).sqrt();
        assert!(dist < 30.0, "marble tile rendered as {c:?}");
        // A shade of the palette colour takes its texture too.
        assert_eq!(d.texture_of().get(col.shade(-0.08)), Material::Marble);
        assert_eq!(d.texture_of().get(Rgb(20, 90, 200)), Material::GlazedCeramic);
    }

    #[test]
    fn tilt_rotations_are_inverse() {
        let t = Tilt::new(23.0, -41.0);
        let v = [0.3, -0.5, 0.81];
        let w = t.to_local(t.to_world(v));
        for c in 0..3 {
            assert!((w[c] - v[c]).abs() < 1e-5);
        }
        // Positive pitch: the face turns downwards; positive yaw: to the right.
        let n = Tilt::new(30.0, 0.0).to_world([0.0, 0.0, 1.0]);
        assert!(n[1] > 0.4 && n[0].abs() < 1e-6);
        let n = Tilt::new(0.0, 30.0).to_world([0.0, 0.0, 1.0]);
        assert!(n[0] > 0.4 && n[1].abs() < 1e-6);
        assert_eq!(Tilt::new(80.0, -90.0), Tilt::new(Tilt::MAX_DEG, -Tilt::MAX_DEG));
    }

    #[test]
    fn tilting_towards_the_light_brightens_a_tile() {
        for mat in Material::ALL {
            let mut d = single_tile_doc(Rgb(150, 150, 150));
            d.texture = mat;
            // Light from the left, fairly low.
            let st = RenderSettings { azimuth_deg: 270.0, elevation_deg: 30.0, ..Default::default() };
            let g = build_gbuffer(&d, 4.0, &st);
            let mid = |tilt: Tilt| {
                let img = shade(&g, d.grout, &st, tilt);
                let c = avg(&img, 60, 60, 100, 100);
                (c[0] + c[1] + c[2]) / 3.0
            };
            let flat = mid(Tilt::default());
            // Negative yaw turns the face to the left, towards the light.
            let towards = mid(Tilt::new(0.0, -30.0));
            let away = mid(Tilt::new(0.0, 30.0));
            assert!(towards > flat + 8.0 && flat > away + 8.0, "{mat:?}: towards {towards}, flat {flat}, away {away}");
            // Tilting about the other axis (across the light) changes little.
            let across = mid(Tilt::new(30.0, 0.0));
            assert!(across < flat + 4.0 && across > away, "{mat:?}: across {across}, flat {flat}");
        }
    }

    #[test]
    fn glint_follows_the_tilt() {
        // Light from the top, 45° high: a glossy flat face shows the light's mirror highlight when
        // it is turned half way towards it (normal half-way between light and eye).
        let mut d = single_tile_doc(Rgb(40, 60, 120));
        d.texture = Material::VitreousGlass;
        let st = RenderSettings { azimuth_deg: 0.0, elevation_deg: 45.0, ..Default::default() };
        let g = build_gbuffer(&d, 4.0, &st);
        let mid = |tilt: Tilt| avg(&shade(&g, d.grout, &st, tilt), 60, 60, 100, 100)[2];
        // Face turned upwards (towards the light at the top) by 22.5°: mirror angle.
        let glint = mid(Tilt::new(-22.5, 0.0));
        let off = mid(Tilt::new(-22.5, 25.0));
        assert!(glint > off + 30.0, "glint {glint} vs off {off}");
    }

    // ------------------------------------------------------------------------------------
    // Visual check: `cargo test --release render_shots -- --ignored --nocapture`

    #[test]
    #[ignore]
    fn tilt_shots() {
        let dir = shots().join("tilt");
        let _ = std::fs::create_dir_all(&dir);
        let doc = sample_leaf();
        let st = RenderSettings::default();
        let grout = doc.grout;
        // Timing: geometry once, shading per tilt, at the quick (dragging) and the sharp resolution.
        for (name, long) in [("quick", QUICK_LONG_SIDE), ("sharp", BASE_LONG_SIDE)] {
            let ppm = long / doc.width_mm.max(doc.height_mm);
            let t0 = std::time::Instant::now();
            let g = build_gbuffer(&doc, ppm, &st);
            let tg = t0.elapsed().as_secs_f32();
            let n = 20;
            let t0 = std::time::Instant::now();
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let _ = shade(&g, grout, &st, Tilt::new(30.0 * a.sin(), 40.0 * a.cos()));
            }
            let ts = t0.elapsed().as_secs_f32() / n as f32;
            eprintln!("{name}: {} x {} px, geometry {:.3} s, shading {:.1} ms ({:.0} per s)", g.w, g.h, tg, ts * 1000.0, 1.0 / ts);
            for (p, y) in [(0.0, 0.0), (0.0, 40.0), (0.0, -40.0), (40.0, 0.0), (-40.0, 0.0)] {
                let t0 = std::time::Instant::now();
                let _ = shade(&g, grout, &st, Tilt::new(p, y));
                eprintln!("  tilt {p} {y}: {:.1} ms", t0.elapsed().as_secs_f32() * 1000.0);
            }
        }
        let g = build_gbuffer(&doc, 3.0, &st);
        for (pitch, yaw) in [(0.0, 0.0), (0.0, -40.0), (0.0, 40.0), (-35.0, 0.0), (35.0, 0.0), (-25.0, -30.0), (40.0, 45.0)] {
            let img = shade(&g, grout, &st, Tilt::new(pitch, yaw));
            img.save(dir.join(format!("leaf-p{pitch:+.0}-y{yaw:+.0}.png"))).unwrap();
        }
        // Close-ups of the glass with the glint moving across.
        let mut sun = sun_scene();
        sun.texture = Material::VitreousGlass;
        let st = RenderSettings::default();
        let g = build_gbuffer(&sun, 6.0, &st);
        for (pitch, yaw) in [(0.0, 0.0), (-20.0, -20.0), (20.0, 20.0)] {
            let img = shade(&g, sun.grout, &st, Tilt::new(pitch, yaw));
            crop(&img, 0, 0, 900, 700).save(dir.join(format!("glass-p{pitch:+.0}-y{yaw:+.0}.png"))).unwrap();
        }
    }

    fn shots() -> std::path::PathBuf {
        let d = std::env::var_os("RENDER_SHOTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("mosaic-render-shots"));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    /// The sample leaf of the app (same construction as `MosaicApp::load_sample`).
    pub fn sample_leaf() -> Document {
        let palette = palette_presets().remove(0);
        let mut doc = Document { name: "Sample leaf".into(), width_mm: 600.0, height_mm: 400.0, palette, ..Default::default() };
        let pal = doc.palette.colors.clone();
        let (cx, cy, len, wid) = (300.0f32, 200.0f32, 380.0f32, 170.0f32);
        let tilt = -0.18f32;
        let mut leaf = Vec::new();
        let n = 48;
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
        let vein: Vec<V2> = (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                v2(cx, cy) + v2(-len / 2.0 + 8.0 + t * (len - 30.0), -10.0 * (std::f32::consts::PI * t).sin()).rotate(tilt)
            })
            .collect();
        let vp = RowParams { width: 8.0, taper_start: true, taper_end: true, ..base.clone() };
        doc.add_row(RowKind::Stroke, vein, false, vp, Some(leaf_id), &ColorSource { mode: ColorMode::Shades, base: Rgb::hex("#d4efe2"), palette: &pal, ..Default::default() });
        for (i, (path, closed)) in contour_paths(&leaf, &base, 12).into_iter().enumerate() {
            let shade = if i % 2 == 0 { Rgb::hex("#3e6b55") } else { Rgb::hex("#5f8f7e") };
            doc.add_row(RowKind::Polyline, path, closed, base.clone(), Some(leaf_id), &ColorSource { mode: ColorMode::Shades, base: shade, palette: &pal, ..Default::default() });
        }
        let tp = RowParams { width: 9.0, length: 12.0, taper_start: true, taper_end: true, ..base.clone() };
        for (dx, dy, s) in [(70.0f32, 70.0f32, 1.0f32), (520.0, 330.0, -1.0)] {
            let pts: Vec<V2> = (0..=10)
                .map(|i| {
                    let t = i as f32 / 10.0;
                    let a = t * 4.2;
                    let r = 70.0 * (1.0 - t * 0.7);
                    v2(dx + s * (t * 90.0 + r * a.cos() * 0.6), dy + s * (r * a.sin() * 0.6))
                })
                .collect();
            doc.add_row(RowKind::Stroke, pts, false, tp.clone(), None, &ColorSource { mode: ColorMode::Shades, base: Rgb::hex("#6b4033"), palette: &pal, ..Default::default() });
        }
        let bp = RowParams { length: 16.0, width: 14.0, length_min: 12.0, length_max: 20.0, width_min: 10.0, width_max: 16.0, ..base.clone() };
        let board = doc.board_poly();
        for (path, closed) in contour_paths(&board, &bp, 3) {
            doc.add_row(RowKind::Polyline, path, closed, bp.clone(), Some(u64::MAX), &ColorSource { mode: ColorMode::Shades, base: Rgb::hex("#d7bd8f"), palette: &pal, ..Default::default() });
        }
        doc
    }

    fn crop(img: &image::RgbaImage, x: u32, y: u32, w: u32, h: u32) -> image::RgbaImage {
        image::imageops::crop_imm(img, x, y, w, h).to_image()
    }

    /// A fully tiled board: a sun of concentric rows on a sky of horizontal rows, a red wave,
    /// a white and a black band (colour fidelity at both ends).
    pub fn sun_scene() -> Document {
        let mut d = Document { name: "Sun".into(), width_mm: 300.0, height_mm: 200.0, grout: Rgb(0x8a, 0x86, 0x7e), ..Default::default() };
        let pal: Vec<Rgb> = Vec::new();
        let p = RowParams { length: 12.0, width: 10.0, gap: 1.6, length_min: 8.0, length_max: 16.0, width_min: 8.0, width_max: 12.0, irregularity: 0.3, ..Default::default() };
        let src = |c: &str| ColorSource { mode: ColorMode::Shades, base: Rgb::hex(c), palette: &pal, ..Default::default() };
        let board = d.board_poly();
        for (i, (path, closed)) in linear_paths(&board, &p, 0.0).into_iter().enumerate() {
            let y = path[0].y;
            let c = if y > 170.0 { "#f4f1ea" } else if y > 155.0 { "#1c1c1e" } else if i % 2 == 0 { "#2f5f9a" } else { "#4a7fb8" };
            d.add_row(RowKind::Polyline, path, closed, p.clone(), Some(u64::MAX), &src(c));
        }
        let circle = ellipse(v2(105.0, 85.0), 58.0, 58.0, 96);
        // Make room for the sun: drop the sky pieces that reach into it.
        for r in &mut d.rows {
            r.tesserae.retain(|t| t.poly.iter().all(|q| q.dist(v2(105.0, 85.0)) > 58.0 + 1.0));
        }
        d.rows.retain(|r| !r.tesserae.is_empty());
        let sid = d.new_id();
        d.shapes.push(Shape { id: sid, kind: ShapeKind::Ellipse, poly: circle.clone() });
        let sp = RowParams { length: 10.0, width: 9.0, length_min: 7.0, length_max: 13.0, width_min: 7.0, width_max: 11.0, ..p.clone() };
        for (i, (path, closed)) in contour_paths(&circle, &sp, 20).into_iter().enumerate() {
            let c = ["#c8361f", "#e0702a", "#f0a030", "#f6c94a"][i.min(3)];
            d.add_row(RowKind::Polyline, path, closed, sp.clone(), Some(sid), &src(c));
        }
        let wave: Vec<V2> = (0..=12).map(|i| v2(170.0 + i as f32 * 10.0, 60.0 + 18.0 * (i as f32 * 0.7).sin())).collect();
        let wp = RowParams { auto_trim: false, ..p.clone() };
        let id = d.add_row(RowKind::Stroke, wave, false, wp, None, &src("#b02a3a"));
        d.carve_around(id);
        d
    }

    /// Gold, silver and mirror show strong highlights, stay near their colour on the whole, and
    /// change a lot when the board is turned.
    #[test]
    fn special_tiles_reflect() {
        for mat in Material::ALL {
            for f in Finish::ALL {
                let mut d = Document { width_mm: 180.0, height_mm: 130.0, texture: mat, ..Default::default() };
                let p = RowParams::default();
                let src = ColorSource { base: f.color(), ..Default::default() };
                for i in 0..11 {
                    let y = 6.0 + i as f32 * p.spacing();
                    d.add_row(RowKind::Polyline, vec![v2(0.0, y), v2(180.0, y)], false, p.clone(), None, &src);
                }
                let st = RenderSettings::default();
                let g = build_gbuffer(&d, 3.0, &st);
                let at = |t: Tilt| {
                    let img = shade(&g, d.grout, &st, t);
                    let mut lum: Vec<f32> = d.rows.iter().flat_map(|r| &r.tesserae).map(|t| {
                        let c = centroid(&t.poly) * 3.0;
                        let (x, y) = (c.x as u32, c.y as u32);
                        let a = avg(&img, x.saturating_sub(6), y.saturating_sub(6), (x + 6).min(img.width()), (y + 6).min(img.height()));
                        (a[0] + a[1] + a[2]) / 3.0
                    }).collect();
                    lum.sort_by(f32::total_cmp);
                    lum
                };
                let flat = at(Tilt::default());
                let design = (f.color().0 as f32 + f.color().1 as f32 + f.color().2 as f32) / 3.0;
                let mid = flat[flat.len() / 2];
                assert!((mid - design).abs() < 55.0, "{mat:?} {f:?}: typical tile {mid}, design {design}");
                let (dim, bright) = (flat[flat.len() / 20], flat[flat.len() * 19 / 20]);
                assert!(bright > dim * 1.35, "{mat:?} {f:?}: tiles look alike, {dim}..{bright}");
                let (to, away) = (at(Tilt::new(-20.0, -20.0)), at(Tilt::new(20.0, 20.0)));
                let m = flat.len() / 2;
                assert!(to[m] > away[m] * 1.4, "{mat:?} {f:?}: towards {} away {}", to[m], away[m]);
            }
        }
    }

    /// Every texture in light, mid and dark colours: `cargo test --release texture_shots -- --ignored`.
    #[test]
    #[ignore]
    fn texture_shots() {
        let dir = shots();
        let cols = ["#f4f1ea", "#c9a98a", "#7aa2c4", "#8a2b1d", "#3e6b55", "#1c1c1e"];
        let n = Material::ALL.len();
        let p = RowParams { length: 18.0, width: 18.0, gap: 2.0, length_min: 16.0, length_max: 20.0, width_min: 16.0, width_max: 20.0, irregularity: 0.15, ..Default::default() };
        let mut d = Document { width_mm: 20.0 + cols.len() as f32 * 60.0, height_mm: 10.0 + n as f32 * 44.0, grout: Rgb(0xb0, 0xab, 0xa2), ..Default::default() };
        d.palette = Palette::new("all", Vec::new());
        for (mi, m) in Material::ALL.into_iter().enumerate() {
            for (ci, c) in cols.iter().enumerate() {
                // A tint per material, so each material has colours of its own in the palette.
                let c = Rgb::hex(c).shade(0.01 * mi as f32);
                d.palette.colors.push(c);
                d.palette.set_texture(c, Some(m));
                for k in 0..2 {
                    let y = 14.0 + mi as f32 * 44.0 + k as f32 * 20.0;
                    let x = 10.0 + ci as f32 * 60.0;
                    d.add_row(RowKind::Polyline, vec![v2(x, y), v2(x + 58.0, y)], false, p.clone(), None, &ColorSource { base: c, ..Default::default() });
                }
            }
        }
        let st = RenderSettings::default();
        render_realistic(&d, 8.0, &st).save(dir.join("textures.png")).unwrap();
        crate::texture::detail(Material::Marble);
        for m in Material::ALL {
            let t = crate::texture::detail(m);
            let img = image::GrayImage::from_raw(crate::texture::MAP as u32, crate::texture::MAP as u32, t.dark.iter().zip(&t.light).map(|(a, b)| (128.0 - *a as f32 * 0.5 + *b as f32 * 0.5) as u8).collect()).unwrap();
            img.save(dir.join(format!("map-{m:?}.png"))).unwrap();
        }
    }

    /// The sample leaf in marble and stone colours, saved as a file: `MOSAIC_DEMO=<path>`.
    #[test]
    #[ignore]
    fn texture_demo_file() {
        let mut d = sample_leaf();
        let presets = palette_presets();
        let marble = presets.iter().find(|p| p.name == "Marble").unwrap().clone();
        let stone = presets.iter().find(|p| p.name.starts_with("Stone")).unwrap().clone();
        // The leaf in marble, the border in travertine and stone.
        let mut pal = marble.clone();
        for c in &stone.colors {
            pal.colors.push(*c);
            pal.textures.insert(c.to_hex(), stone.texture(*c).unwrap());
        }
        for c in ["#3e6b55", "#5f8f7e", "#d4efe2", "#2a3f33"] {
            pal.colors.push(Rgb::hex(c));
            pal.textures.insert(c.to_string(), Material::Marble);
        }
        d.palette = pal.clone();
        d.palette.name = "Marble and stone".into();
        for r in &mut d.rows {
            let border = r.clip == Some(u64::MAX);
            let choose: Vec<Rgb> = if border { stone.colors.clone() } else { pal.colors.clone() };
            for c in &mut r.colors {
                *c = nearest_in_palette(*c, &choose);
            }
            r.base_color = nearest_in_palette(r.base_color, &choose);
        }
        d.grout = Rgb(0xd8, 0xd2, 0xc6);
        let path = std::env::var("MOSAIC_DEMO").unwrap_or_else(|_| std::env::temp_dir().join("texture-demo.mosaic").to_string_lossy().into_owned());
        std::fs::write(&path, serde_json::to_string(&d).unwrap()).unwrap();
        render_realistic(&d, 3.0, &RenderSettings::default()).save(shots().join("demo-realistic.png")).unwrap();
    }

    #[test]
    #[ignore]
    fn special_shots() {
        let dir = shots();
        let mut d = Document { width_mm: 180.0, height_mm: 130.0, ..Default::default() };
        let p = RowParams::default();
        let cols = [Finish::Gold.color(), Finish::Silver.color(), Finish::Mirror.color(), Rgb::hex("#c79a52")];
        for i in 0..11 {
            let y = 6.0 + i as f32 * p.spacing();
            let src = ColorSource { base: cols[(i / 3).min(3)], ..Default::default() };
            d.add_row(RowKind::Polyline, vec![v2(0.0, y), v2(180.0, y)], false, p.clone(), None, &src);
        }
        let st = RenderSettings::default();
        let g = build_gbuffer(&d, 5.0, &st);
        for (n, t) in [("flat", Tilt::default()), ("to", Tilt::new(-6.0, -6.0)), ("away", Tilt::new(10.0, 10.0))] {
            shade(&g, d.grout, &st, t).save(dir.join(format!("special-{n}.png"))).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn render_shots() {
        let dir = shots();
        let doc = sample_leaf();
        eprintln!("sample: {} tiles", doc.tessera_count());
        // Speed: the 60 × 40 cm board at 4 px/mm (2400 × 1600).
        let st = RenderSettings::default();
        let t0 = std::time::Instant::now();
        let img = render_realistic(&doc, 4.0, &st);
        eprintln!("leaf default 4 px/mm: {} x {} in {:.3} s", img.width(), img.height(), t0.elapsed().as_secs_f32());
        img.save(dir.join("leaf-default.png")).unwrap();
        let sun = sun_scene();
        eprintln!("sun: {} tiles", sun.tessera_count());
        // A full 50 × 40 cm board at 4 px/mm: the sun scene scaled up.
        let mut big = sun.clone();
        for r in &mut big.rows {
            r.transform(&|q: V2| v2(q.x * 500.0 / 300.0, q.y * 2.0));
        }
        big.width_mm = 500.0;
        big.height_mm = 400.0;
        let t0 = std::time::Instant::now();
        let _ = render_realistic(&big, 4.0, &st);
        eprintln!("50x40 cm at 4 px/mm (2000x1600, {} tiles): {:.3} s", big.tessera_count(), t0.elapsed().as_secs_f32());
        let t0 = std::time::Instant::now();
        let img = render_realistic(&sun, 4.0, &st);
        eprintln!("sun 4 px/mm: {:.3} s", t0.elapsed().as_secs_f32());
        img.save(dir.join("sun-default.png")).unwrap();
        let flat = crate::export::render_png(&sun, (4.0 * 25.4) as u32, false);
        flat.save(dir.join("sun-flat.png")).unwrap();
        // Close-ups at high resolution for each material.
        for mat in Material::ALL {
            let st = RenderSettings::default();
            let mut sun = sun.clone();
            sun.texture = mat;
            let t0 = std::time::Instant::now();
            let img = render_realistic(&sun, 12.0, &st);
            eprintln!("{mat:?} 12 px/mm: {:.3} s", t0.elapsed().as_secs_f32());
            crop(&img, 1500, 300, 900, 700).save(dir.join(format!("mat-{:?}.png", mat))).unwrap();
        }
        for p in LightPreset::ALL {
            let mut st = RenderSettings::default();
            p.apply(&mut st);
            let img = render_realistic(&sun, 4.0, &st);
            crop(&img, 0, 0, 700, 500).save(dir.join(format!("light-{:?}.png", p))).unwrap();
        }
        let final_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs").join("screenshots");
        if final_dir.is_dir() || std::fs::create_dir_all(&final_dir).is_ok() {
            let img = render_realistic(&sun, 5.0, &RenderSettings::default());
            img.save(final_dir.join("realistic-render.png")).unwrap();
        }
    }
}

/// A label on the left and a slider (with its value) filling the rest of the row.
fn slider_row(ui: &mut egui::Ui, label: &str, slider: egui::Slider) -> egui::Response {
    let total = ui.available_width();
    ui.horizontal(|ui| {
        let lw = 84.0;
        ui.allocate_ui_with_layout(egui::vec2(lw, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(lw);
            ui.label(egui::RichText::new(label).color(INK_DIM));
        });
        // Room for the label, the value field and spacing; never wider than the panel.
        ui.spacing_mut().slider_width = (total - lw - 84.0).max(60.0);
        ui.add(slider)
    })
    .inner
}
