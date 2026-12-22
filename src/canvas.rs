//! The drawing board: painting the mosaic and handling the pointer for each tool.

use crate::app::*;
use crate::geom::*;
use crate::model::*;
use crate::texture;
use crate::theme::*;
use eframe::egui::{self, Color32, CursorIcon, FontId, Key, Mesh, PointerButton, Pos2, Rect, Sense, Shape as EShape, Stroke};

#[derive(Clone, Copy)]
pub struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(&self, p: V2) -> Pos2 {
        Pos2::new(self.origin.x + p.x * self.zoom, self.origin.y + p.y * self.zoom)
    }
    pub fn to_doc(&self, p: Pos2) -> V2 {
        v2((p.x - self.origin.x) / self.zoom, (p.y - self.origin.y) / self.zoom)
    }
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Paint a (possibly concave) polygon.
fn fill_poly(painter: &egui::Painter, pts: Vec<Pos2>, doc_poly: &[V2], fill: Color32, stroke: Stroke) {
    if pts.len() < 3 {
        return;
    }
    if pts.len() <= 3 || is_convex(doc_poly) {
        painter.add(EShape::convex_polygon(pts, fill, stroke));
    } else {
        let mut mesh = Mesh::default();
        for p in &pts {
            mesh.colored_vertex(*p, fill);
        }
        for t in triangulate(doc_poly) {
            mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
        }
        painter.add(EShape::mesh(mesh));
        if stroke.width > 0.0 {
            painter.add(EShape::closed_line(pts, stroke));
        }
    }
}

/// The sheen of gold, silver and mirror: light at the top left, darker at the bottom right.
fn paint_sheen(painter: &egui::Painter, pts: &[Pos2], triangles: &[[usize; 3]], c: Rgb) {
    let along = |p: &Pos2| p.x + p.y;
    let lo = pts.iter().map(along).fold(f32::MAX, f32::min);
    let hi = pts.iter().map(along).fold(f32::MIN, f32::max);
    let mut mesh = Mesh::default();
    for p in pts {
        let t = (along(p) - lo) / (hi - lo).max(1e-3);
        mesh.colored_vertex(*p, c32(c.shade(0.65 - 0.95 * t)));
    }
    for t in triangles {
        mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
    }
    painter.add(EShape::mesh(mesh));
}

/// A filled colour swatch; gold, silver and mirror get their sheen.
pub fn paint_swatch(painter: &egui::Painter, r: Rect, radius: u8, c: Rgb) {
    paint_swatch_tex(painter, r, radius, c, None);
}

/// A colour swatch showing the pattern of its texture (marble veins, stone grain, …).
pub fn paint_swatch_tex(painter: &egui::Painter, r: Rect, radius: u8, c: Rgb, tex: Option<Material>) {
    painter.rect_filled(r, radius, c32(c));
    if c.finish().is_some() {
        let i = r.shrink(1.0 + radius as f32 * 0.25);
        paint_sheen(painter, &[i.left_top(), i.right_top(), i.right_bottom(), i.left_bottom()], &[[0, 1, 2], [0, 2, 3]], c);
    } else if let Some(m) = tex {
        // About 14 mm of the material across a small swatch, more on a big one.
        let i = r.shrink(radius as f32 * 0.3);
        let mm = (i.width() * 0.6).clamp(14.0, 40.0);
        // A part of the slab with a vein running through.
        let f = texture::Frame { ox: 0.2, oy: 0.18, cos: 1.0, sin: 0.0 };
        let set = texture_set(painter.ctx());
        let (dark, light) = texture::tones(c, m);
        let pts = [i.left_top(), i.right_top(), i.right_bottom(), i.left_bottom()];
        let doc = [v2(0.0, 0.0), v2(mm, 0.0), v2(mm, mm * i.height() / i.width().max(1.0)), v2(0.0, mm * i.height() / i.width().max(1.0))];
        for (layer, tone) in [(&set.dark, dark), (&set.light, light)] {
            let mut mesh = Mesh::with_texture(layer[m as usize].id());
            for (p, d) in pts.iter().zip(doc) {
                let (u, v) = f.uv(d.x, d.y);
                mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: Pos2::new(u, v), color: faded(tone, m) });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(EShape::mesh(mesh));
        }
    }
}

/// The tone of a pattern layer, as a premultiplied vertex colour at the Design view's strength.
fn faded(tone: Rgb, m: Material) -> Color32 {
    let a = texture::flat_strength(m);
    let k = |c: u8| (c as f32 * a).round() as u8;
    Color32::from_rgba_premultiplied(k(tone.0), k(tone.1), k(tone.2), (a * 255.0).round() as u8)
}

/// The detail maps of the materials as textures (white with the pattern in alpha), made once.
pub struct TextureSet {
    pub dark: Vec<egui::TextureHandle>,
    pub light: Vec<egui::TextureHandle>,
}

pub fn texture_set(ctx: &egui::Context) -> std::sync::Arc<TextureSet> {
    let id = egui::Id::unique("mosaic-texture-set");
    if let Some(t) = ctx.data(|d| d.get_temp::<std::sync::Arc<TextureSet>>(id)) {
        return t;
    }
    let opts = egui::TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: Some(egui::TextureFilter::Linear),
    };
    let load = |name: String, alpha: &[u8]| {
        let rgba: Vec<u8> = alpha.iter().flat_map(|a| [255, 255, 255, *a]).collect();
        ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([texture::MAP, texture::MAP], &rgba), opts)
    };
    let set = std::sync::Arc::new(TextureSet {
        dark: Material::ALL.iter().map(|m| load(format!("texture-dark-{m:?}"), &texture::detail(*m).dark)).collect(),
        light: Material::ALL.iter().map(|m| load(format!("texture-light-{m:?}"), &texture::detail(*m).light)).collect(),
    });
    ctx.data_mut(|d| d.insert_temp(id, set.clone()));
    set
}

/// The textures as a grid of small labelled swatches in colour `c`. `default` adds a first
/// choice "Default" (None) showing that texture. Returns the choice that was clicked.
pub fn texture_chips(ui: &mut egui::Ui, c: Rgb, selected: Option<Material>, default: Option<Material>) -> Option<Option<Material>> {
    let mut picked = None;
    let mut items: Vec<(Option<Material>, String, Material)> = Vec::new();
    if let Some(d) = default {
        items.push((None, "Default".into(), d));
    }
    items.extend(Material::ALL.iter().map(|m| (Some(*m), m.short().to_string(), *m)));
    // As many across as fit with the whole label.
    let avail = ui.available_width().min(340.0);
    let across = ((avail + 4.0) / 100.0).floor().clamp(2.0, 4.0) as usize;
    let w = ((avail - 4.0 * (across - 1) as f32) / across as f32).floor();
    let swatch_c = if c.finish().is_some() { Rgb(200, 196, 188) } else { c };
    egui::Grid::new(ui.next_auto_id()).spacing(egui::vec2(4.0, 4.0)).show(ui, |ui| {
        for (k, (choice, label, m)) in items.into_iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), Sense::click());
            let on = choice == selected;
            let edge = if on { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, if resp.hovered() { INK_MUTED } else { LINE_STRONG }) };
            ui.painter().rect(r, 5.0, if on { ACCENT_SOFT } else { PAPER_RAISED }, edge, egui::StrokeKind::Inside);
            let sw = Rect::from_min_size(r.min + egui::vec2(4.0, 4.0), egui::vec2(18.0, 18.0));
            paint_swatch_tex(ui.painter(), sw, 3, swatch_c, Some(m));
            ui.painter().rect_stroke(sw, 3.0, Stroke::new(1.0, Color32::from_black_alpha(40)), egui::StrokeKind::Inside);
            let font = FontId::proportional(if w < 70.0 { 11.0 } else { 12.0 });
            ui.painter().with_clip_rect(r.shrink(2.0)).text(Pos2::new(sw.right() + 4.0, r.center().y), egui::Align2::LEFT_CENTER, label, font, INK_DIM);
            let tip = match choice {
                None => format!("The default texture of this mosaic ({})", m.label()),
                Some(m) => format!("{}: {}", m.label(), m.hint()),
            };
            if resp.on_hover_text(tip).clicked() {
                picked = Some(choice);
            }
            if (k + 1) % across == 0 {
                ui.end_row();
            }
        }
    });
    picked
}

/// Gold, silver and mirror as three labelled buttons in a row; returns the one that was clicked.
pub fn special_colours(ui: &mut egui::Ui, current: Rgb) -> Option<Rgb> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let w = (ui.available_width().min(264.0) - 8.0) / 3.0;
        for f in Finish::ALL {
            let c = f.color();
            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), Sense::click());
            let on = c == current;
            let edge = if on { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, if resp.hovered() { INK_MUTED } else { LINE_STRONG }) };
            ui.painter().rect(r, 5.0, if on { ACCENT_SOFT } else { PAPER_RAISED }, edge, egui::StrokeKind::Inside);
            let sw = Rect::from_min_size(r.min + egui::vec2(5.0, 5.0), egui::vec2(16.0, 16.0));
            paint_swatch(ui.painter(), sw, 3, c);
            ui.painter().text(Pos2::new(sw.right() + 5.0, r.center().y), egui::Align2::LEFT_CENTER, f.label(), FontId::proportional(12.0), INK_DIM);
            if resp.on_hover_text(format!("{} tiles: they reflect the light in the Preview", f.label())).clicked() {
                picked = Some(c);
            }
        }
    });
    picked
}

impl MosaicApp {
    fn view(&self) -> View {
        View { origin: self.canvas_rect.min + self.pan, zoom: self.zoom }
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let full = ui.available_rect_before_wrap();
        let ruler = if self.show_rulers { 22.0 } else { 0.0 };
        let rect = Rect::from_min_max(full.min + egui::vec2(ruler, ruler), full.max);
        self.canvas_rect = rect;
        if self.need_fit {
            self.fit_view();
        }
        let resp = ui.interact(rect, egui::Id::unique("mosaic-canvas"), Sense::click_and_drag());

        let panning = self.view_input(ui, &resp);
        // Preview: right-drag tilts the board in the light (see render3d).
        if self.view_mode == ViewMode::Realistic {
            self.realistic_tilt_input(ui, &resp);
        }
        let view = self.view();
        self.hover_doc = resp.hover_pos().map(|p| view.to_doc(p));
        self.open_tile_menu(&resp, view);
        // While the menu is open a click on the board only closes it.
        if !panning && self.tile_menu.is_none() {
            self.tool_input(ui, &resp, view);
        }
        let view = self.view();

        let painter = ui.painter_at(rect);
        self.paint(&painter, view, rect, ui);
        self.tile_menu_ui(&painter, &resp, view);
        if self.show_rulers {
            self.paint_rulers(ui.painter(), full, rect, view);
        }

        if resp.hovered() {
            let space = ui.input(|i| i.key_down(Key::Space)) && !ui.ctx().egui_wants_keyboard_input();
            let alt = ui.input(|i| i.modifiers.alt);
            let near_corner = self.adjust_ref
                && match (self.reference_rect(), resp.hover_pos()) {
                    (Some((_, br)), Some(h)) => h.distance(self.view().to_screen(br)) <= 20.0,
                    _ => false,
                };
            let icon = if panning || self.drag == Some(DragKind::Pan) {
                CursorIcon::Grabbing
            } else if (self.picking || alt) && !self.adjust_ref {
                CursorIcon::Cell
            } else if self.brush.is_some() && !self.adjust_ref {
                CursorIcon::Crosshair
            } else if near_corner || matches!(self.ref_drag, Some((true, _, _))) {
                CursorIcon::ResizeNwSe
            } else if self.adjust_ref {
                CursorIcon::Move
            } else if self.active_tool() == Tool::Hand || space {
                CursorIcon::Grab
            } else if self.drag == Some(DragKind::Move) {
                CursorIcon::Move
            } else {
                match self.active_tool() {
                    Tool::Rows | Tool::Tiles | Tool::GuideLines | Tool::Areas => CursorIcon::Crosshair,
                    Tool::Fill => CursorIcon::PointingHand,
                    _ => CursorIcon::Default,
                }
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    // ------------------------------------------------------------------
    // Right-click menu of a tile

    fn open_tile_menu(&mut self, resp: &egui::Response, view: View) {
        if resp.drag_started() {
            self.tile_menu = None;
        }
        if !resp.secondary_clicked() {
            return;
        }
        // In the preview the right button tilts the board.
        let hidden = self.hide_tiles && self.stage == Stage::Picture;
        let usable = self.view_mode != ViewMode::Realistic && !hidden && !self.adjust_ref && self.drag.is_none();
        self.tile_menu = resp
            .interact_pointer_pos()
            .filter(|_| usable)
            .and_then(|q| self.hit_tile(view.to_doc(q), 2.0 / view.zoom))
            .map(|(ri, ti)| {
                let row = self.doc.rows[ri].id;
                TileMenu { row, tile: ti, targets: self.menu_targets(row, ti), undo_mark: None }
            });
    }

    /// The clicked tile, or every selected tile when it belongs to the selection.
    fn menu_targets(&self, row: u64, tile: usize) -> Vec<(u64, usize)> {
        let sel = &self.selection;
        if !sel.rows.contains(&row) && !sel.tiles.contains(&(row, tile)) {
            return vec![(row, tile)];
        }
        let mut all = sel.tiles.clone();
        for r in self.doc.rows.iter().filter(|r| sel.rows.contains(&r.id)) {
            all.extend((0..r.tesserae.len()).map(|t| (r.id, t)));
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    fn tile_menu_ui(&mut self, painter: &egui::Painter, resp: &egui::Response, view: View) {
        let Some(menu) = self.tile_menu.clone() else { return };
        let found = self.doc.row_index(menu.row).and_then(|i| {
            let r = &self.doc.rows[i];
            r.tesserae.get(menu.tile).map(|t| (r.color_of(t), t.poly.clone()))
        });
        let Some((color, poly)) = found else {
            self.tile_menu = None;
            return;
        };
        let pts: Vec<Pos2> = poly.iter().map(|p| view.to_screen(*p)).collect();
        painter.add(EShape::closed_line(pts.clone(), Stroke::new(5.0, HALO)));
        painter.add(EShape::closed_line(pts, Stroke::new(2.5, SELECT)));

        let palette = self.doc.palette.colors.clone();
        let n = menu.targets.len();
        let mut pick: Option<Rgb> = None;
        let mut delete = false;
        // The colours among the tiles the menu acts on, most frequent first.
        let mut groups: Vec<(Rgb, usize)> = Vec::new();
        for (row, tile) in &menu.targets {
            let Some(c) = self.doc.row_index(*row).and_then(|i| self.doc.rows[i].tesserae.get(*tile).map(|t| self.doc.rows[i].color_of(t))) else { continue };
            match groups.iter_mut().find(|g| g.0 == c) {
                Some(g) => g.1 += 1,
                None => groups.push((c, 1)),
            }
        }
        groups.sort_by(|a, b| b.1.cmp(&a.1));
        let mut only: Option<Rgb> = None;
        let mut retexture: Option<Option<Material>> = None;
        let tex_now = self.doc.palette.texture(color);
        let tex_default = self.doc.texture;
        let labels = self.doc.palette.clone();
        let shown = egui::Popup::context_menu(resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            const CELL: f32 = 26.0;
            const ACROSS: usize = 8;
            ui.set_width(CELL * ACROSS as f32);
            ui.spacing_mut().item_spacing.y = 6.0;
            if n > 1 {
                // Narrow the selection down to the tiles of one colour.
                ui.menu_button(format!("Selection  ·  {n} tiles"), |ui| {
                    ui.set_min_width(220.0);
                    ui.label(egui::RichText::new("Keep only the tiles of one colour").size(12.0).color(INK_MUTED));
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (c, k) in &groups {
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 4.0, ACCENT_SOFT);
                            }
                            let sw = Rect::from_min_size(r.min + egui::vec2(4.0, 4.0), egui::vec2(18.0, 18.0));
                            paint_swatch(ui.painter(), sw, 4, *c);
                            ui.painter().rect_stroke(sw, 4.0, Stroke::new(1.0, Color32::from_black_alpha(50)), egui::StrokeKind::Inside);
                            let name = labels.label(*c).map(|l| format!("{l}  {}", c.to_hex())).unwrap_or_else(|| c.name());
                            ui.painter().text(Pos2::new(sw.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, format!("Only {name}"), FontId::proportional(12.5), INK);
                            ui.painter().text(Pos2::new(r.right() - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{k}"), FontId::proportional(12.0), INK_MUTED);
                            if resp.clicked() {
                                only = Some(*c);
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
            }
            let title = if n > 1 { format!("Colour of {n} selected tiles") } else { "Tile colour".into() };
            ui.label(egui::RichText::new(title).size(12.0).color(INK_MUTED));
            egui::ScrollArea::vertical().max_height(CELL * 5.0).show(ui, |ui| {
                let lines = palette.len().div_ceil(ACROSS);
                let (area, _) = ui.allocate_exact_size(egui::vec2(CELL * ACROSS as f32, CELL * lines as f32), Sense::hover());
                for (i, c) in palette.iter().enumerate() {
                    let at = area.min + egui::vec2((i % ACROSS) as f32, (i / ACROSS) as f32) * CELL;
                    let r = Rect::from_min_size(at, egui::vec2(CELL, CELL));
                    let sw = ui.interact(r, ui.scope_id().with(("tile-colour", i)), Sense::click());
                    let inner = r.shrink(if sw.hovered() { 1.5 } else { 2.5 });
                    paint_swatch(ui.painter(), inner, 5, *c);
                    let edge = if *c == color { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, Color32::from_black_alpha(50)) };
                    ui.painter().rect_stroke(inner, 5.0, edge, egui::StrokeKind::Outside);
                    let tip = self.doc.palette.label(*c).map(|l| format!("{l}\n{}", c.to_hex())).unwrap_or_else(|| c.to_hex());
                    if sw.on_hover_text(tip).clicked() {
                        pick = Some(*c);
                        ui.close();
                    }
                }
            });
            let wide = egui::vec2(ui.available_width(), 28.0);
            if ui.add(egui::Button::selectable(self.tile_menu_mix, "Other colour…").min_size(wide)).clicked() {
                self.tile_menu_mix = !self.tile_menu_mix;
            }
            if self.tile_menu_mix {
                let mut col = c32(color);
                if egui::color_picker::color_picker_color32(ui, &mut col, egui::color_picker::Alpha::Opaque) {
                    pick = Some(Rgb(col.r(), col.g(), col.b()));
                }
                if let Some(c) = special_colours(ui, color) {
                    pick = Some(c);
                    ui.close();
                }
            }
            if color.finish().is_none() {
                let title = if groups.len() > 1 { format!("Texture of these {} colours", groups.len()) } else { "Texture of this colour".to_string() };
                ui.menu_button(title, |ui| {
                    ui.set_min_width(280.0);
                    ui.label(egui::RichText::new("For every tile of the colour, here and elsewhere").size(12.0).color(INK_MUTED));
                    if let Some(choice) = texture_chips(ui, color, tex_now, Some(tex_default)) {
                        retexture = Some(choice);
                        ui.close();
                    }
                });
            }
            ui.separator();
            let what = if n > 1 { format!("Delete {n} tiles") } else { "Delete tile".into() };
            if ui.add(egui::Button::new(egui::RichText::new(what).color(TERRACOTTA)).min_size(wide)).clicked() {
                delete = true;
                ui.close();
            }
        });
        if let Some(c) = pick.filter(|c| n > 1 || *c != color) {
            if menu.undo_mark != Some(self.undo.len()) {
                self.push_undo();
                if let Some(m) = &mut self.tile_menu {
                    m.undo_mark = Some(self.undo.len());
                }
            }
            for (row, tile) in &menu.targets {
                self.doc.set_tile_color(*row, *tile, c);
            }
        }
        if delete {
            self.push_undo();
            // From the back, so the numbers of the tiles still to go stay right.
            for (row, tile) in menu.targets.iter().rev() {
                self.doc.remove_tile(*row, *tile);
            }
            // Tile numbers in the row have shifted.
            self.selection = Selection::default();
        }
        if let Some(m) = retexture {
            self.push_undo();
            for (c, _) in &groups {
                if c.finish().is_none() {
                    self.doc.palette.set_texture(*c, m);
                }
            }
            self.dirty = true;
        }
        if let Some(c) = only {
            let keep: Vec<(u64, usize)> = menu
                .targets
                .iter()
                .copied()
                .filter(|(row, tile)| self.doc.row_index(*row).and_then(|i| self.doc.rows[i].tesserae.get(*tile).map(|t| self.doc.rows[i].color_of(t))) == Some(c))
                .collect();
            let k = keep.len();
            self.selection = Selection { tiles: keep, ..Default::default() };
            self.on_selection_changed();
            self.flash(format!("{k} tiles of {} selected", c.name()));
        }
        if delete || only.is_some() || retexture.is_some() || shown.is_none_or(|s| s.response.should_close()) {
            self.tile_menu = None;
        }
    }

    /// Zoom and pan. Returns true while the board is being panned.
    fn view_input(&mut self, ui: &egui::Ui, resp: &egui::Response) -> bool {
        if resp.hovered() {
            let (scroll, zoom, ptr) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            if let Some(ptr) = ptr {
                if zoom != 1.0 {
                    self.zoom_about(zoom, ptr);
                } else if scroll.y != 0.0 {
                    self.zoom_about((scroll.y / 300.0).exp(), ptr);
                }
                if scroll.x != 0.0 {
                    self.pan.x += scroll.x;
                }
            }
        }
        let space = ui.input(|i| i.key_down(Key::Space)) && !ui.ctx().egui_wants_keyboard_input();
        let pan_drag = resp.dragged_by(PointerButton::Middle)
            || (resp.dragged_by(PointerButton::Primary) && (space || (self.active_tool() == Tool::Hand && self.brush.is_none() && !self.adjust_ref)) && matches!(self.drag, None | Some(DragKind::Pan)));
        if pan_drag {
            self.pan += resp.drag_delta();
            if resp.dragged_by(PointerButton::Primary) {
                self.drag = Some(DragKind::Pan);
            }
            return true;
        }
        if self.drag == Some(DragKind::Pan) {
            if resp.drag_stopped() || !resp.dragged() {
                self.drag = None;
            }
            return true;
        }
        false
    }

    // ------------------------------------------------------------------
    // Hit testing

    pub fn hit_tile(&self, p: V2, tol: f32) -> Option<(usize, usize)> {
        for pass in 0..2 {
            for (ri, r) in self.doc.rows.iter().enumerate().rev() {
                for (ti, t) in r.tesserae.iter().enumerate().rev() {
                    let b = Bounds::of(&t.poly);
                    let grown = Bounds { min: b.min - v2(tol, tol), max: b.max + v2(tol, tol) };
                    if !grown.contains(p) {
                        continue;
                    }
                    let hit = if pass == 0 { point_in_polygon(p, &t.poly) } else { dist_point_polyline(p, &t.poly, true) <= tol };
                    if hit {
                        return Some((ri, ti));
                    }
                }
            }
        }
        None
    }

    fn hit_shape_or_guide(&self, p: V2, tol: f32) -> (Option<u64>, Option<u64>) {
        if self.show_guides {
            for g in self.doc.guides.iter().rev() {
                if dist_point_polyline(p, &g.pts, false) <= tol {
                    return (None, Some(g.id));
                }
            }
        }
        if self.show_shapes {
            for s in self.doc.shapes.iter().rev() {
                if dist_point_polyline(p, &s.poly, true) <= tol {
                    return (Some(s.id), None);
                }
            }
        }
        (None, None)
    }

    fn select_at(&mut self, p: V2, tol: f32, add: bool, tiles: bool) {
        let mut sel = if add { self.selection.clone() } else { Selection::default() };
        if let Some((ri, ti)) = self.hit_tile(p, tol) {
            let id = self.doc.rows[ri].id;
            sel.shape = None;
            sel.guide = None;
            if tiles {
                sel.rows.clear();
                let key = (id, ti);
                if let Some(pos) = sel.tiles.iter().position(|k| *k == key) {
                    sel.tiles.remove(pos);
                } else {
                    sel.tiles.push(key);
                }
            } else {
                sel.tiles.clear();
                if let Some(pos) = sel.rows.iter().position(|k| *k == id) {
                    if add {
                        sel.rows.remove(pos);
                    }
                } else {
                    sel.rows.push(id);
                }
            }
        } else {
            let (s, g) = self.hit_shape_or_guide(p, tol * 2.0);
            if s.is_some() || g.is_some() {
                sel = Selection { shape: s, guide: g, ..Default::default() };
            } else if !add {
                sel = Selection::default();
            }
        }
        if sel != self.selection {
            self.selection = sel;
            self.on_selection_changed();
        }
    }

    fn selection_contains_point(&self, p: V2, tol: f32) -> bool {
        if let Some((ri, ti)) = self.hit_tile(p, tol) {
            let id = self.doc.rows[ri].id;
            return self.selection.rows.contains(&id) || self.selection.tiles.contains(&(id, ti));
        }
        if let Some(s) = self.selection.shape.and_then(|id| self.doc.shape(id)) {
            if point_in_polygon(p, &s.poly) || dist_point_polyline(p, &s.poly, true) <= tol * 2.0 {
                return true;
            }
        }
        if let Some(g) = self.selection.guide.and_then(|id| self.doc.guides.iter().find(|g| g.id == id)) {
            if dist_point_polyline(p, &g.pts, false) <= tol * 2.0 {
                return true;
            }
        }
        false
    }

    /// The control point of the single selected row under the pointer.
    fn ctrl_hit(&self, p: V2, tol: f32) -> Option<(u64, usize)> {
        if self.selection.rows.len() != 1 {
            return None;
        }
        let id = self.selection.rows[0];
        let r = &self.doc.rows[self.doc.row_index(id)?];
        if r.kind == RowKind::Single || r.ctrl.len() > 400 {
            return None;
        }
        r.ctrl.iter().enumerate().filter(|(_, c)| c.dist(p) <= tol).min_by(|a, b| a.1.dist(p).partial_cmp(&b.1.dist(p)).unwrap()).map(|(i, _)| (id, i))
    }

    // ------------------------------------------------------------------
    // Tools

    fn tool_input(&mut self, ui: &egui::Ui, resp: &egui::Response, view: View) {
        let tol = 5.0 / view.zoom;
        let shift = ui.input(|i| i.modifiers.shift);
        let ptr = resp.interact_pointer_pos().or(resp.hover_pos());
        let p = ptr.map(|q| view.to_doc(q));
        let origin = ui.input(|i| i.pointer.press_origin()).map(|q| view.to_doc(q));
        let started = resp.drag_started_by(PointerButton::Primary);
        let dragging = resp.dragged_by(PointerButton::Primary);
        let stopped = resp.drag_stopped() && self.drag.is_some();
        let clicked = resp.clicked();

        // Eyedropper: the pick mode, or Alt+click with any tool.
        let alt = ui.input(|i| i.modifiers.alt);
        if (self.picking || alt) && self.drag.is_none() && !self.adjust_ref {
            if clicked {
                if let Some(p) = p {
                    self.pick_color_at(p, tol, shift);
                    self.picking = false;
                }
            }
            return;
        }

        // Eraser and paint brush: drag across tesserae (a click works on one spot).
        if let (Some(brush), false) = (self.brush, self.adjust_ref) {
            let radius = self.brush_mm * 0.5;
            let color = match brush {
                Brush::Erase => None,
                Brush::Paint => Some(self.current_color),
            };
            if started || clicked {
                self.push_undo();
                self.brushing = true;
                self.brush_count = 0;
                self.drag_last = origin.or(p).unwrap_or_default();
                self.brush_count += self.doc.brush_at(self.drag_last, radius, color);
            }
            if self.brushing && (dragging || clicked) {
                if let Some(p) = p {
                    // Fill in between pointer samples so a quick stroke leaves no holes.
                    let from = self.drag_last;
                    let steps = ((p.dist(from) / (radius * 0.5).max(0.5)).ceil() as usize).max(1);
                    for k in 1..=steps {
                        let q = from.lerp(p, k as f32 / steps as f32);
                        self.brush_count += self.doc.brush_at(q, radius, color);
                    }
                    self.drag_last = p;
                }
            }
            if self.brushing && (resp.drag_stopped() || clicked || !resp.is_pointer_button_down_on()) {
                self.brushing = false;
                if self.brush_count == 0 {
                    self.undo.pop();
                } else {
                    let what = if brush == Brush::Erase { "Removed" } else { "Recoloured" };
                    self.flash(format!("{what} {} tesserae", self.brush_count));
                    self.selection = Selection::default();
                }
            }
            return;
        }

        // Moving and resizing the reference photo.
        if self.adjust_ref {
            self.adjust_reference_input(resp, p, origin, view);
            return;
        }

        match self.active_tool() {
            Tool::Rows => {
                    if started {
                        self.drag = Some(DragKind::Draw);
                        self.stroke = origin.into_iter().collect();
                    }
                    if dragging && self.drag == Some(DragKind::Draw) {
                        if let Some(p) = p {
                            let min = (2.0 / view.zoom).max(0.3);
                            if self.stroke.last().map(|l| l.dist(p) >= min).unwrap_or(true) {
                                self.stroke.push(p);
                            }
                        }
                    }
                    if stopped && self.drag == Some(DragKind::Draw) {
                        self.drag = None;
                        self.commit_stroke(self.hug && !shift);
                    }
            }
            Tool::Tiles => {
                    if started {
                        self.drag = Some(DragKind::Draw);
                        self.drag_origin = origin.or(p).unwrap_or_default();
                        self.drag_last = self.drag_origin;
                    }
                    if dragging && self.drag == Some(DragKind::Draw) {
                        if let Some(p) = p {
                            self.drag_last = p;
                        }
                    }
                    if stopped && self.drag == Some(DragKind::Draw) {
                        self.drag = None;
                        let d = self.drag_last - self.drag_origin;
                        if d.len() > 1.0 {
                            self.last_angle = d.angle();
                        }
                        let o = self.drag_origin;
                        self.place_tessera(o);
                    } else if clicked {
                        if let Some(p) = p {
                            self.place_tessera(p);
                        }
                    }
            }
            Tool::GuideLines => {
                if started {
                    self.drag = Some(DragKind::Draw);
                    self.stroke = origin.into_iter().collect();
                }
                if dragging && self.drag == Some(DragKind::Draw) {
                    if let Some(p) = p {
                        if shift && !self.stroke.is_empty() {
                            self.stroke.truncate(1);
                            self.stroke.push(p);
                        } else if self.stroke.last().map(|l| l.dist(p) >= (2.0 / view.zoom).max(0.3)).unwrap_or(true) {
                            self.stroke.push(p);
                        }
                    }
                }
                if stopped && self.drag == Some(DragKind::Draw) {
                    self.drag = None;
                    self.commit_guide();
                }
            }
            Tool::Areas => match self.shape_kind {
                ShapeKind::Rectangle | ShapeKind::Ellipse => {
                    if started {
                        self.drag = Some(DragKind::Draw);
                        self.drag_origin = origin.or(p).unwrap_or_default();
                        self.drag_last = self.drag_origin;
                    }
                    if dragging && self.drag == Some(DragKind::Draw) {
                        if let Some(p) = p {
                            self.drag_last = p;
                        }
                    }
                    if stopped && self.drag == Some(DragKind::Draw) {
                        self.drag = None;
                        let poly = self.rect_or_ellipse(shift);
                        let kind = self.shape_kind;
                        self.add_shape(kind, poly);
                    }
                }
                ShapeKind::Freehand => {
                    if started {
                        self.drag = Some(DragKind::Draw);
                        self.stroke = origin.into_iter().collect();
                    }
                    if dragging && self.drag == Some(DragKind::Draw) {
                        if let Some(p) = p {
                            if self.stroke.last().map(|l| l.dist(p) >= (2.0 / view.zoom).max(0.3)).unwrap_or(true) {
                                self.stroke.push(p);
                            }
                        }
                    }
                    if stopped && self.drag == Some(DragKind::Draw) {
                        self.drag = None;
                        let raw = std::mem::take(&mut self.stroke);
                        if raw.len() > 3 {
                            let mut closed = raw.clone();
                            closed.push(raw[0]);
                            let pts = smooth(&resample(&closed, 1.0), 3, true);
                            let poly = simplify(&pts, 0.4);
                            self.add_shape(ShapeKind::Freehand, poly);
                        }
                    }
                }
                ShapeKind::Polygon => {
                    if resp.double_clicked() {
                        self.finish_polygon();
                    } else if clicked {
                        if let Some(p) = p {
                            if self.poly_pts.len() >= 3 && self.poly_pts[0].dist(p) <= tol * 2.0 {
                                self.finish_polygon();
                            } else if self.poly_pts.last().map(|l| l.dist(p) > tol * 0.5).unwrap_or(true) {
                                self.poly_pts.push(p);
                            }
                        }
                    }
                }
            },
            Tool::Fill => {
                if clicked {
                    if let Some(p) = p {
                        self.fill_at(p);
                    }
                }
            }
            Tool::Echo => {
                if clicked {
                    if let Some(p) = p {
                        self.select_at(p, tol, shift, false);
                    }
                }
            }
            Tool::Select => self.edit_input(resp, p, origin, tol, shift),
            Tool::Hand => {}
        }
    }

    /// The photo's rectangle on the board (top-left, bottom-right).
    pub fn reference_rect(&self) -> Option<(V2, V2)> {
        let r = self.doc.reference.as_ref()?;
        let (w, h) = self.doc.photo.as_ref().map(|p| (p.w, p.h)).or(self.ref_tex.as_ref().map(|t| (t.1[0] as u32, t.1[1] as u32)))?;
        let h_mm = r.width_mm * h as f32 / w.max(1) as f32;
        Some((r.offset, r.offset + v2(r.width_mm, h_mm)))
    }

    fn adjust_reference_input(&mut self, resp: &egui::Response, p: Option<V2>, origin: Option<V2>, view: View) {
        let Some((_, br)) = self.reference_rect() else {
            self.adjust_ref = false;
            return;
        };
        if resp.drag_started_by(PointerButton::Primary) {
            let o = origin.or(p).unwrap_or_default();
            let near_corner = view.to_screen(o).distance(view.to_screen(br)) <= 20.0;
            let r = self.doc.reference.as_ref().unwrap();
            let start = (near_corner, r.offset, r.width_mm);
            self.push_undo();
            self.ref_drag = Some(start);
            self.drag_origin = o;
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let (Some((resize, off0, w0)), Some(p)) = (self.ref_drag, p) {
                let o = self.drag_origin;
                if let Some(r) = &mut self.doc.reference {
                    if resize {
                        // Scale about the top-left corner, keeping the proportions.
                        let diag0 = (o - off0).len().max(1.0);
                        let s = ((p - off0).len() / diag0).max(0.02);
                        r.width_mm = (w0 * s).max(5.0);
                    } else {
                        r.offset = off0 + (p - o);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.ref_drag = None;
            // Rows coloured from the photo follow it.
            if self.doc.rows.iter().any(|r| r.photo_snap.is_some()) {
                self.flash("Tip: select rows and choose Recolour › From picture to read the colours again");
            }
        }
    }

    fn edit_input(&mut self, resp: &egui::Response, p: Option<V2>, origin: Option<V2>, tol: f32, shift: bool) {
        let started = resp.drag_started_by(PointerButton::Primary);
        let dragging = resp.dragged_by(PointerButton::Primary);
        let stopped = resp.drag_stopped();
        if resp.clicked() {
            if let Some(p) = p {
                let tiles = self.select_tiles;
                self.select_at(p, tol, shift, tiles);
            }
            return;
        }
        if started {
            let o = origin.or(p).unwrap_or_default();
            self.drag_origin = o;
            self.drag_last = o;
            if let Some((row, idx)) = self.ctrl_hit(o, tol * 1.6) {
                self.push_undo();
                self.drag = Some(DragKind::Ctrl { row, idx });
            } else if self.drag_select == DragSelect::Drag && self.selection_contains_point(o, tol) {
                self.push_undo();
                self.drag = Some(DragKind::Move);
            } else if self.drag_select == DragSelect::Drag && (self.hit_tile(o, tol).is_some() || self.hit_shape_or_guide(o, tol * 2.0) != (None, None)) {
                let tiles = self.select_tiles;
                self.select_at(o, tol, shift, tiles);
                self.push_undo();
                self.drag = Some(DragKind::Move);
            } else {
                self.drag = Some(DragKind::Rect);
            }
        }
        if dragging {
            if let Some(p) = p {
                match self.drag {
                    Some(DragKind::Move) => {
                        let d = p - self.drag_last;
                        self.transform_selection(&|q| q + d, 1.0);
                        self.drag_last = p;
                    }
                    Some(DragKind::Ctrl { row, idx }) => {
                        if let Some(i) = self.doc.row_index(row) {
                            if let Some(c) = self.doc.rows[i].ctrl.get_mut(idx) {
                                *c = p;
                            }
                            self.doc.regenerate(i, None);
                        }
                        self.drag_last = p;
                    }
                    Some(DragKind::Rect) => self.drag_last = p,
                    _ => {}
                }
            }
        }
        if stopped {
            match self.drag {
                Some(DragKind::Ctrl { row, .. }) => {
                    if let Some(i) = self.doc.row_index(row) {
                        if self.doc.rows[i].tesserae.is_empty() {
                            self.doc.rows.remove(i);
                            self.selection = Selection::default();
                        } else {
                            // The reshaped row may now lie on other pieces: settle them.
                            self.doc.settle_row(row, self.draw_over);
                            if self.doc.row_index(row).is_none() {
                                self.selection = Selection::default();
                            }
                        }
                    }
                }
                Some(DragKind::Move) => self.settle_selection(),
                Some(DragKind::Rect) => {
                    let b = Bounds::from_two(self.drag_origin, self.drag_last);
                    let mut sel = if shift { self.selection.clone() } else { Selection::default() };
                    for r in &self.doc.rows {
                        if self.select_tiles {
                            for (ti, t) in r.tesserae.iter().enumerate() {
                                if b.contains(centroid(&t.poly)) && !sel.tiles.contains(&(r.id, ti)) {
                                    sel.tiles.push((r.id, ti));
                                }
                            }
                        } else if r.tesserae.iter().any(|t| b.contains(centroid(&t.poly))) && !sel.rows.contains(&r.id) {
                            sel.rows.push(r.id);
                        }
                    }
                    self.selection = sel;
                    self.on_selection_changed();
                }
                _ => {}
            }
            self.drag = None;
        }
    }

    fn rect_or_ellipse(&self, square: bool) -> Vec<V2> {
        let a = self.drag_origin;
        let mut b = self.drag_last;
        if square {
            let d = b - a;
            let s = d.x.abs().max(d.y.abs());
            b = a + v2(s * d.x.signum(), s * d.y.signum());
        }
        let bb = Bounds::from_two(a, b);
        match self.shape_kind {
            ShapeKind::Ellipse => {
                let c = bb.center();
                let rx = (bb.max.x - bb.min.x) * 0.5;
                let ry = (bb.max.y - bb.min.y) * 0.5;
                let seg = ((rx + ry) * 0.5).clamp(24.0, 160.0) as usize;
                ellipse(c, rx, ry, seg)
            }
            _ => vec![bb.min, v2(bb.max.x, bb.min.y), bb.max, v2(bb.min.x, bb.max.y)],
        }
    }

    fn stroke_ctrl(raw: &[V2], zoom: f32) -> Vec<V2> {
        stroke_ctrl(raw, zoom)
    }

    /// The row a stroke becomes: its control points and how it is laid (after hugging its neighbours).
    pub fn stroke_row(&self, raw: &[V2], zoom: f32, hug: bool) -> (Vec<V2>, RowParams) {
        let mut ctrl = Self::stroke_ctrl(raw, zoom);
        let mut params = self.params.clone();
        params.anchor = 0.0;
        if hug {
            if let Some((c, side)) = self.doc.hug_stroke(&ctrl, &params) {
                ctrl = c;
                params.anchor = side;
            }
        }
        (ctrl, params)
    }

    fn commit_stroke(&mut self, hug: bool) {
        let raw = std::mem::take(&mut self.stroke);
        if raw.len() < 2 || polyline_length(&raw) < self.params.length_min.min(self.params.length) * 0.6 {
            return;
        }
        let (ctrl, mut params) = self.stroke_row(&raw, self.zoom, hug);
        self.push_undo();
        if self.draw_over {
            params.auto_trim = false;
        }
        let keep = self.keep_inside_shape;
        let over = self.draw_over;
        let ids = self.add_row_mirrored(RowKind::Stroke, ctrl, false, params, keep, over);
        if ids.is_empty() {
            self.undo.pop();
            self.flash("That stroke was too short for these tesserae");
        }
    }

    fn place_tessera(&mut self, c: V2) {
        let dir = v2(1.0, 0.0).rotate(self.last_angle);
        self.push_undo();
        let params = self.params.clone();
        let keep = self.keep_inside_shape;
        let over = self.draw_over;
        let ids = self.add_row_mirrored(RowKind::Single, vec![c, c + dir], false, params, keep, over);
        if ids.is_empty() {
            self.undo.pop();
        }
    }

    fn commit_guide(&mut self) {
        let raw = std::mem::take(&mut self.stroke);
        if raw.len() < 2 || polyline_length(&raw) < 3.0 {
            return;
        }
        let pts = if raw.len() == 2 { resample(&raw, 2.0) } else { simplify(&smooth(&resample(&raw, 1.0), 4, false), 0.3) };
        self.push_undo();
        let mut last = None;
        for m in self.mirror_maps() {
            let id = self.doc.new_id();
            self.doc.guides.push(Guide { id, pts: pts.iter().map(|p| m(*p)).collect() });
            last = Some(id);
        }
        self.selection = Selection { guide: last, ..Default::default() };
    }

    // ------------------------------------------------------------------
    // Painting

    fn paint(&self, painter: &egui::Painter, view: View, rect: Rect, ui: &egui::Ui) {
        painter.rect_filled(rect, 0.0, TABLE);
        let board = Rect::from_min_max(view.to_screen(v2(0.0, 0.0)), view.to_screen(v2(self.doc.width_mm, self.doc.height_mm)));
        // The board lies on the table: a soft shadow under it.
        painter.add(egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(55) }.as_shape(board, egui::CornerRadius::ZERO));
        painter.add(egui::epaint::Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(45) }.as_shape(board, egui::CornerRadius::ZERO));
        painter.rect_filled(board, 0.0, c32(self.doc.grout));

        let paint_ref = |on_top: bool| {
            if let (Some(r), Some((tex, size))) = (&self.doc.reference, &self.ref_tex) {
                if r.visible && r.on_top == on_top {
                    let h = r.width_mm * size[1] as f32 / size[0].max(1) as f32;
                    let rr = Rect::from_min_max(view.to_screen(r.offset), view.to_screen(r.offset + v2(r.width_mm, h)));
                    let a = (r.opacity.clamp(0.0, 1.0) * 255.0) as u8;
                    painter.image(tex.id(), rr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(a));
                }
            }
        };
        paint_ref(false);

        // Tesserae: the realistic render replaces the flat drawing when it is ready.
        let realistic = self.view_mode == ViewMode::Realistic && self.paint_realistic(painter, view);
        let hidden = self.hide_tiles && self.stage == Stage::Picture;
        let visible = if realistic || hidden { Rect::NOTHING } else { rect.expand(4.0) };
        let detail = view.zoom * self.params.width.max(4.0) > 14.0;
        // The material patterns: one mesh per material and layer over all tiles.
        let textured = self.show_textures && view.zoom * self.params.width.max(4.0) > 5.0;
        let texture_of = self.doc.texture_of();
        let set = if textured { Some(texture_set(ui.ctx())) } else { None };
        let mut layers: Vec<Mesh> = match &set {
            Some(s) => s.dark.iter().chain(&s.light).map(|t| Mesh::with_texture(t.id())).collect(),
            None => Vec::new(),
        };
        let nmat = Material::ALL.len();
        for r in &self.doc.rows {
            for (ti, t) in r.tesserae.iter().enumerate() {
                let b = Bounds::of(&t.poly);
                let sr = Rect::from_min_max(view.to_screen(b.min), view.to_screen(b.max));
                if !visible.intersects(sr) {
                    continue;
                }
                let col = r.color_of(t);
                let pts: Vec<Pos2> = t.poly.iter().map(|p| view.to_screen(*p)).collect();
                let stroke = if self.show_outlines {
                    Stroke::new((view.zoom * 0.25).clamp(0.5, 1.2), c32(col.shade(-0.38)))
                } else {
                    Stroke::NONE
                };
                if col.finish().is_some() {
                    paint_sheen(painter, &pts, &triangulate(&t.poly), col);
                    fill_poly(painter, pts, &t.poly, Color32::TRANSPARENT, stroke);
                } else {
                    fill_poly(painter, pts, &t.poly, c32(col), stroke);
                }
                if detail && col.finish().is_none() && sr.width().min(sr.height()) > 10.0 {
                    // A soft glaze in the middle makes each piece read like cut stone or glass.
                    let c = centroid(&t.poly);
                    let inner: Vec<V2> = t.poly.iter().map(|p| c + (*p - c) * 0.72).collect();
                    let ip: Vec<Pos2> = inner.iter().map(|p| view.to_screen(*p)).collect();
                    let glaze = col.shade(0.07);
                    fill_poly(painter, ip, &inner, Color32::from_rgba_unmultiplied(glaze.0, glaze.1, glaze.2, 150), Stroke::NONE);
                }
                if textured && col.finish().is_none() && t.poly.len() >= 3 {
                    let m = texture_of.get(col);
                    let f = texture::Frame::of(r.id, ti);
                    let c = centroid(&t.poly);
                    let (dark, light) = texture::tones(col, m);
                    let tris = if is_convex(&t.poly) { (1..t.poly.len() - 1).map(|k| [0, k, k + 1]).collect() } else { triangulate(&t.poly) };
                    for (layer, tone) in [(m as usize, dark), (nmat + m as usize, light)] {
                        let mesh = &mut layers[layer];
                        let base = mesh.vertices.len() as u32;
                        for p in &t.poly {
                            let (u, v) = f.uv_at(c, *p);
                            mesh.vertices.push(egui::epaint::Vertex { pos: view.to_screen(*p), uv: Pos2::new(u, v), color: faded(tone, m) });
                        }
                        for tr in &tris {
                            mesh.add_triangle(base + tr[0] as u32, base + tr[1] as u32, base + tr[2] as u32);
                        }
                    }
                }
            }
        }
        for mesh in layers {
            if !mesh.is_empty() {
                painter.add(EShape::mesh(mesh));
            }
        }
        paint_ref(true);

        // The photo's frame and resize handle while it is being adjusted.
        if self.adjust_ref {
            if let Some((tl, br)) = self.reference_rect() {
                let rr = Rect::from_min_max(view.to_screen(tl), view.to_screen(br));
                painter.rect_stroke(rr, 0.0, Stroke::new(3.5, HALO), egui::StrokeKind::Middle);
                painter.rect_stroke(rr, 0.0, Stroke::new(1.5, SELECT), egui::StrokeKind::Middle);
                let handle = Rect::from_center_size(rr.max, egui::vec2(14.0, 14.0));
                painter.rect_filled(handle, 3.0, Color32::WHITE);
                painter.rect_stroke(handle, 3.0, Stroke::new(2.0, SELECT), egui::StrokeKind::Inside);
            }
        }

        // Shapes and guides (not in the realistic view: it shows the finished mosaic).
        let realistic_view = self.view_mode == ViewMode::Realistic;
        if self.show_shapes && !realistic_view {
            for s in &self.doc.shapes {
                let sel = self.selection.shape == Some(s.id);
                let pts: Vec<Pos2> = s.poly.iter().map(|p| view.to_screen(*p)).collect();
                let w = if sel { 2.2 } else { 1.6 };
                painter.add(EShape::closed_line(pts.clone(), Stroke::new(w + 2.5, HALO)));
                painter.add(EShape::closed_line(pts, Stroke::new(w, if sel { SELECT } else { SHAPE })));
            }
        }
        if self.show_guides && !realistic_view {
            for g in &self.doc.guides {
                let sel = self.selection.guide == Some(g.id);
                let pts: Vec<Pos2> = g.pts.iter().map(|p| view.to_screen(*p)).collect();
                let w = if sel { 2.2 } else { 1.6 };
                painter.add(EShape::line(pts.clone(), Stroke::new(w + 2.5, HALO)));
                painter.extend(EShape::dashed_line(&pts, Stroke::new(w, if sel { SELECT } else { GUIDE }), 7.0, 5.0));
            }
        }

        // Mirror axes.
        let axis = Stroke::new(1.5, ACCENT);
        let halo = Stroke::new(4.0, HALO);
        if self.mirror_x {
            let x = self.doc.width_mm * 0.5;
            let l = [view.to_screen(v2(x, 0.0)), view.to_screen(v2(x, self.doc.height_mm))];
            painter.line_segment(l, halo);
            painter.extend(EShape::dashed_line(&l, axis, 10.0, 6.0));
        }
        if self.mirror_y {
            let y = self.doc.height_mm * 0.5;
            let l = [view.to_screen(v2(0.0, y)), view.to_screen(v2(self.doc.width_mm, y))];
            painter.line_segment(l, halo);
            painter.extend(EShape::dashed_line(&l, axis, 10.0, 6.0));
        }

        if !realistic_view {
            self.paint_selection(painter, view);
        }
        self.paint_preview(painter, view, ui);
    }

    fn paint_selection(&self, painter: &egui::Painter, view: View) {
        let sel_stroke = Stroke::new(1.8, SELECT);
        let sel_halo = Stroke::new(4.0, HALO);
        let outline = |poly: &[V2]| {
            let pts: Vec<Pos2> = poly.iter().map(|p| view.to_screen(*p)).collect();
            painter.add(EShape::closed_line(pts.clone(), sel_halo));
            painter.add(EShape::closed_line(pts, sel_stroke));
        };
        for (id, ti) in &self.selection.tiles {
            if let Some(i) = self.doc.row_index(*id) {
                if let Some(t) = self.doc.rows[i].tesserae.get(*ti) {
                    outline(&t.poly);
                }
            }
        }
        let tool = self.active_tool();
        let show_handles = self.selection.rows.len() == 1 && matches!(tool, Tool::Select | Tool::Echo);
        for id in &self.selection.rows {
            let Some(i) = self.doc.row_index(*id) else { continue };
            let r = &self.doc.rows[i];
            for t in &r.tesserae {
                outline(&t.poly);
            }
            if show_handles && r.kind != RowKind::Single && r.kind != RowKind::Cut {
                let path: Vec<Pos2> = r.path().iter().map(|p| view.to_screen(*p)).collect();
                painter.add(EShape::line(path.clone(), Stroke::new(3.5, HALO)));
                painter.extend(EShape::dashed_line(&path, Stroke::new(1.5, HANDLE), 5.0, 4.0));
                if r.ctrl.len() <= 400 && tool == Tool::Select {
                    for c in &r.ctrl {
                        painter.circle(view.to_screen(*c), 5.5, Color32::WHITE, Stroke::new(2.2, HANDLE));
                    }
                }
            }
        }
        if let Some(b) = self.selection_bounds() {
            if !self.selection.is_empty() && tool == Tool::Select {
                let rr = Rect::from_min_max(view.to_screen(b.min), view.to_screen(b.max)).expand(6.0);
                let frame = [rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()];
                painter.add(EShape::line(frame.to_vec(), Stroke::new(3.0, HALO)));
                painter.extend(EShape::dashed_line(&frame, Stroke::new(1.2, ACCENT), 4.0, 4.0));
            }
        }
        if self.drag == Some(DragKind::Rect) {
            let rr = Rect::from_two_pos(view.to_screen(self.drag_origin), view.to_screen(self.drag_last));
            painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(0x1f, 0x6f, 0x6b, 36));
            painter.rect_stroke(rr, 0.0, Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
        }
    }

    fn paint_preview(&self, painter: &egui::Painter, view: View, ui: &egui::Ui) {
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| self.canvas_rect.contains(*p));
        let col = self.current_color;
        let ghost = Color32::from_rgba_unmultiplied(col.0, col.1, col.2, 170);
        let maps = self.mirror_maps();
        if let (Some(brush), false) = (self.brush, self.adjust_ref) {
            if let Some(h) = hover {
                let r = (self.brush_mm * 0.5 * view.zoom).max(2.0);
                let (fill, line) = match brush {
                    Brush::Erase => (Color32::from_rgba_unmultiplied(255, 255, 255, 40), TERRACOTTA),
                    Brush::Paint => (Color32::from_rgba_unmultiplied(col.0, col.1, col.2, 110), ACCENT),
                };
                painter.circle(h, r, fill, Stroke::new(4.0, HALO));
                painter.circle_stroke(h, r, Stroke::new(1.8, line));
                // Show which pieces the brush is over.
                let p = view.to_doc(h);
                for row in &self.doc.rows {
                    for t in &row.tesserae {
                        if centroid(&t.poly).dist(p) <= self.brush_mm * 0.5 || point_in_polygon(p, &t.poly) {
                            painter.add(EShape::closed_line(t.poly.iter().map(|q| view.to_screen(*q)).collect(), Stroke::new(1.5, line)));
                        }
                    }
                }
            }
            return;
        }
        match self.active_tool() {
            Tool::Rows => {
                if self.drag == Some(DragKind::Draw) && self.stroke.len() >= 2 {
                    let free = ui.input(|i| i.modifiers.shift);
                    let (ctrl, params) = self.stroke_row(&self.stroke, view.zoom, self.hug && !free);
                    let path = catmull_rom(&ctrl, 8);
                    let mut rng = Rng::new(7);
                    let tiles = lay_along(&path, false, &params, &mut rng);
                    // In photo mode, show the colours the pieces will really get.
                    let photo = if self.color_mode == ColorMode::Photo { self.photo_pair() } else { None };
                    let palette = &self.doc.palette.colors;
                    for m in &maps {
                        for t in &tiles {
                            let poly: Vec<V2> = t.poly.iter().map(|p| m(*p)).collect();
                            let fill = match &photo {
                                Some((px, r)) => match px.average(r, &poly) {
                                    Some(c) => {
                                        let c = if self.photo_snap && !palette.is_empty() { nearest_in_palette(c, palette) } else { c };
                                        Color32::from_rgba_unmultiplied(c.0, c.1, c.2, 220)
                                    }
                                    None => ghost,
                                },
                                None => ghost,
                            };
                            let pts: Vec<Pos2> = poly.iter().map(|p| view.to_screen(*p)).collect();
                            fill_poly(painter, pts, &poly, fill, Stroke::new(1.0, ACCENT.gamma_multiply(0.7)));
                        }
                    }
                    let pts: Vec<Pos2> = self.stroke.iter().map(|p| view.to_screen(*p)).collect();
                    painter.add(EShape::line(pts, Stroke::new(1.0, Color32::from_white_alpha(120))));
                }
                if let Some(h) = hover {
                    let r = (self.params.width * 0.5 * view.zoom).max(3.0);
                    painter.circle(h, r, Color32::from_white_alpha(40), Stroke::new(3.0, HALO));
                    painter.circle_stroke(h, r, Stroke::new(1.2, INK.gamma_multiply(0.7)));
                }
            }
            Tool::Tiles => {
                let (center, angle) = if self.drag == Some(DragKind::Draw) {
                    let d = self.drag_last - self.drag_origin;
                    (Some(self.drag_origin), if d.len() > 1.0 { d.angle() } else { self.last_angle })
                } else {
                    (hover.map(|h| view.to_doc(h)), self.last_angle)
                };
                if let Some(c) = center {
                    let dir = v2(1.0, 0.0).rotate(angle);
                    let n = dir.perp();
                    let hl = self.params.length * 0.5;
                    let hw = self.params.width * 0.5;
                    let poly = [c - dir * hl - n * hw, c + dir * hl - n * hw, c + dir * hl + n * hw, c - dir * hl + n * hw];
                    for m in &maps {
                        let pts: Vec<Pos2> = poly.iter().map(|p| view.to_screen(m(*p))).collect();
                        painter.add(EShape::convex_polygon(pts, ghost, Stroke::new(1.0, SELECT)));
                    }
                    if self.drag == Some(DragKind::Draw) {
                        painter.line_segment([view.to_screen(self.drag_origin), view.to_screen(self.drag_last)], Stroke::new(1.0, HANDLE));
                    }
                }
            }
            Tool::GuideLines => {
                if self.drag == Some(DragKind::Draw) && self.stroke.len() >= 2 {
                    for m in &maps {
                        let pts: Vec<Pos2> = self.stroke.iter().map(|p| view.to_screen(m(*p))).collect();
                        painter.extend(EShape::dashed_line(&pts, Stroke::new(1.5, GUIDE), 7.0, 5.0));
                    }
                }
            }
            Tool::Areas => {
                let stroke = Stroke::new(1.8, SELECT);
                match self.shape_kind {
                    ShapeKind::Rectangle | ShapeKind::Ellipse => {
                        if self.drag == Some(DragKind::Draw) {
                            let shift = ui.input(|i| i.modifiers.shift);
                            let poly = self.rect_or_ellipse(shift);
                            for m in &maps {
                                painter.add(EShape::closed_line(poly.iter().map(|p| view.to_screen(m(*p))).collect(), stroke));
                            }
                        }
                    }
                    ShapeKind::Freehand => {
                        if self.stroke.len() >= 2 {
                            painter.add(EShape::closed_line(self.stroke.iter().map(|p| view.to_screen(*p)).collect(), stroke));
                        }
                    }
                    ShapeKind::Polygon => {
                        if !self.poly_pts.is_empty() {
                            let mut pts: Vec<Pos2> = self.poly_pts.iter().map(|p| view.to_screen(*p)).collect();
                            if let Some(h) = hover {
                                pts.push(h);
                            }
                            painter.add(EShape::line(pts, stroke));
                            for (i, p) in self.poly_pts.iter().enumerate() {
                                painter.circle(view.to_screen(*p), if i == 0 { 6.0 } else { 4.0 }, if i == 0 { SELECT } else { HANDLE }, Stroke::new(1.5, Color32::WHITE));
                            }
                        }
                    }
                }
            }
            Tool::Fill => {
                if let Some(h) = hover {
                    let p = view.to_doc(h);
                    if let Some(s) = self.shape_at(p).and_then(|id| self.doc.shape(id)) {
                        let pts: Vec<Pos2> = s.poly.iter().map(|q| view.to_screen(*q)).collect();
                        fill_poly(painter, pts.clone(), &s.poly, Color32::from_rgba_unmultiplied(col.0, col.1, col.2, 60), Stroke::new(2.0, SELECT));
                    }
                }
            }
            _ => {}
        }
    }

    fn paint_rulers(&self, painter: &egui::Painter, full: Rect, rect: Rect, view: View) {
        let top = Rect::from_min_max(Pos2::new(rect.min.x, full.min.y), Pos2::new(full.max.x, rect.min.y));
        let left = Rect::from_min_max(Pos2::new(full.min.x, rect.min.y), Pos2::new(rect.min.x, full.max.y));
        let corner = Rect::from_min_max(full.min, rect.min);
        let bg = RULER;
        painter.rect_filled(top, 0.0, bg);
        painter.rect_filled(left, 0.0, bg);
        painter.rect_filled(corner, 0.0, bg);
        painter.text(corner.center(), egui::Align2::CENTER_CENTER, "cm", FontId::proportional(10.0), INK_MUTED);
        let tick = Stroke::new(1.0, INK_MUTED);
        let font = FontId::proportional(10.5);

        let mut major = 10.0f32;
        for s in [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0] {
            major = s;
            if s * view.zoom >= 56.0 {
                break;
            }
        }
        let minor = if major / 10.0 * view.zoom >= 5.0 { major / 10.0 } else { major / 5.0 };

        // Top ruler.
        let x0 = view.to_doc(Pos2::new(top.min.x, 0.0)).x;
        let x1 = view.to_doc(Pos2::new(top.max.x, 0.0)).x;
        let mut v = (x0 / minor).floor() * minor;
        let clip_top = painter.with_clip_rect(top);
        while v <= x1 {
            let sx = view.to_screen(v2(v, 0.0)).x;
            let is_major = (v / major).round() * major - v == 0.0 || ((v / major) - (v / major).round()).abs() < 1e-3;
            let is_half = ((v / (major / 2.0)) - (v / (major / 2.0)).round()).abs() < 1e-3;
            let h = if is_major { 10.0 } else if is_half { 6.0 } else { 3.5 };
            clip_top.line_segment([Pos2::new(sx, top.max.y - h), Pos2::new(sx, top.max.y)], tick);
            if is_major {
                clip_top.text(Pos2::new(sx + 3.0, top.min.y + 2.0), egui::Align2::LEFT_TOP, fmt_num(v / 10.0), font.clone(), INK_DIM);
            }
            v += minor;
        }
        // Left ruler.
        let y0 = view.to_doc(Pos2::new(0.0, left.min.y)).y;
        let y1 = view.to_doc(Pos2::new(0.0, left.max.y)).y;
        let mut v = (y0 / minor).floor() * minor;
        let clip_left = painter.with_clip_rect(left);
        while v <= y1 {
            let sy = view.to_screen(v2(0.0, v)).y;
            let is_major = ((v / major) - (v / major).round()).abs() < 1e-3;
            let is_half = ((v / (major / 2.0)) - (v / (major / 2.0)).round()).abs() < 1e-3;
            let w = if is_major { 10.0 } else if is_half { 6.0 } else { 3.5 };
            clip_left.line_segment([Pos2::new(left.max.x - w, sy), Pos2::new(left.max.x, sy)], tick);
            if is_major {
                clip_left.text(Pos2::new(left.min.x + 2.0, sy + 3.0), egui::Align2::LEFT_TOP, fmt_num(v / 10.0), font.clone(), INK_DIM);
            }
            v += minor;
        }
        // Pointer markers.
        if let Some(h) = self.hover_doc {
            let s = view.to_screen(h);
            clip_top.line_segment([Pos2::new(s.x, top.min.y), Pos2::new(s.x, top.max.y)], Stroke::new(1.5, ACCENT));
            clip_left.line_segment([Pos2::new(left.min.x, s.y), Pos2::new(left.max.x, s.y)], Stroke::new(1.5, ACCENT));
        }
        painter.line_segment([top.left_bottom(), top.right_bottom()], Stroke::new(1.0, LINE_STRONG));
        painter.line_segment([left.right_top(), left.right_bottom()], Stroke::new(1.0, LINE_STRONG));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers};

    /// The board drawn off-screen, with a pointer to click on it.
    struct Bench {
        ctx: egui::Context,
        app: MosaicApp,
        time: f64,
        texts: Vec<(String, Rect)>,
    }

    impl Bench {
        fn new() -> Bench {
            let ctx = egui::Context::default();
            let mut app = MosaicApp::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
            app.load_sample();
            app.undo.clear();
            app.stage = Stage::Design;
            app.view_mode = ViewMode::Design;
            app.need_fit = true;
            let mut b = Bench { ctx, app, time: 0.0, texts: Vec::new() };
            for _ in 0..3 {
                b.frame(vec![]);
            }
            b
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let out = self.ctx.run_ui(input, |ui| app.canvas(ui));
            self.texts.clear();
            for s in &out.shapes {
                if let EShape::Text(t) = &s.shape {
                    self.texts.push((t.galley.text().to_string(), t.visual_bounding_rect()));
                }
            }
        }

        fn click(&mut self, pos: Pos2, button: PointerButton) {
            let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(pos)]);
            self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            self.frame(vec![]);
            self.frame(vec![]);
        }

        fn text(&self, what: &str) -> Option<Rect> {
            self.texts.iter().find(|t| t.0 == what).map(|t| t.1)
        }

        fn click_text(&mut self, what: &str) {
            let r = self.text(what).unwrap_or_else(|| panic!("no {what:?} in {:?}", self.texts));
            self.click(r.center(), PointerButton::Primary);
        }

        /// Right-click the middle tile of a row.
        fn menu_on(&mut self, row: usize) {
            let r = &self.app.doc.rows[row];
            let c = centroid(&r.tesserae[r.tesserae.len() / 2].poly);
            let p = self.app.view().to_screen(c);
            self.click(p, PointerButton::Secondary);
        }

        fn colours(&self, row: usize) -> Vec<Rgb> {
            let r = &self.app.doc.rows[row];
            r.tesserae.iter().map(|t| r.color_of(t)).collect()
        }
    }

    #[test]
    fn the_tile_menu_acts_on_the_whole_selection() {
        let mut b = Bench::new();
        let (id, n) = (b.app.doc.rows[0].id, b.app.doc.rows[0].tesserae.len());
        assert!(n > 2);
        let (before, other) = (b.colours(0), b.colours(1));
        b.app.selection.rows = vec![id];
        b.menu_on(0);
        assert!(b.text(&format!("Colour of {n} selected tiles")).is_some(), "{:?}", b.texts);
        if !b.app.tile_menu_mix {
            b.click_text("Other colour…");
        }
        // Two clicks in the colour field, which lies above the buttons that follow it.
        let below = b.text(&format!("Delete {n} tiles")).expect("menu still open");
        let mut seen = Vec::new();
        for dx in [20.0, 60.0] {
            b.click(Pos2::new(below.left() + dx, below.top() - 135.0), PointerButton::Primary);
            let now = b.colours(0);
            assert!(now.iter().all(|c| *c == now[0]), "one colour for all: {now:?}");
            assert_ne!(now, before);
            seen.push(now[0]);
        }
        assert_ne!(seen[0], seen[1]);
        assert_eq!(b.colours(1), other, "rows that are not selected stay as they are");
        assert_eq!(b.app.undo.len(), 1, "one undo step for the whole menu");
        b.app.do_undo();
        assert_eq!(b.colours(0), before);
    }

    #[test]
    fn the_selection_can_be_narrowed_to_one_colour() {
        let mut b = Bench::new();
        // Two rows of different colours.
        let (c0, c1) = (Rgb(250, 250, 250), Rgb(10, 10, 10));
        for (i, c) in [(0, c0), (1, c1)] {
            let r = &mut b.app.doc.rows[i];
            r.colors = vec![c; r.colors.len().max(1)];
            r.base_color = c;
        }
        let (n0, n1) = (b.app.doc.rows[0].tesserae.len(), b.app.doc.rows[1].tesserae.len());
        b.app.selection.rows = vec![b.app.doc.rows[0].id, b.app.doc.rows[1].id];
        b.menu_on(0);
        b.click_text(&format!("Selection  ·  {} tiles", n0 + n1));
        b.click_text(&format!("Only {}", c1.to_hex()));
        let sel = &b.app.selection;
        assert!(sel.rows.is_empty());
        assert_eq!(sel.tiles.len(), n1, "only the dark tiles");
        assert!(sel.tiles.iter().all(|(id, _)| *id == b.app.doc.rows[1].id));
        assert!(b.app.tile_menu.is_none(), "the menu closes");
        assert_eq!(b.app.doc.rows[0].tesserae.len(), n0, "nothing was changed");
    }

    #[test]
    fn the_tile_menu_on_an_unselected_tile_changes_only_that_tile() {
        let mut b = Bench::new();
        b.app.selection.rows = vec![b.app.doc.rows[1].id];
        let before = b.app.doc.tessera_count();
        b.menu_on(0);
        assert!(b.text("Gold").is_none(), "only in the colour mixer");
        b.click_text("Other colour…");
        b.click_text("Gold");
        let gold = Finish::Gold.color();
        assert_eq!(b.colours(0).iter().filter(|c| **c == gold).count(), 1);
        assert!(!b.colours(1).contains(&gold));
        b.menu_on(0);
        b.click_text("Delete tile");
        assert_eq!(b.app.doc.tessera_count(), before - 1);
        // Delete a whole selected row.
        let n = b.app.doc.rows[1].tesserae.len();
        b.app.selection.rows = vec![b.app.doc.rows[1].id];
        b.menu_on(1);
        b.click_text(&format!("Delete {n} tiles"));
        assert_eq!(b.app.doc.tessera_count(), before - 1 - n);
    }
}
