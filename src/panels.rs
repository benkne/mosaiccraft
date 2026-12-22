//! The inspector on the left: its content follows the workflow stage and, while designing,
//! the active tool. Each part shows the essentials; the rest sits in a collapsed "More options".

use crate::app::*;
use crate::model::*;
use crate::theme::{self, *};
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Sense, Stroke};

fn section(ui: &mut egui::Ui, title: &str) {
    theme::section_header(ui, title);
}

fn muted(ui: &mut egui::Ui, text: &str) {
    theme::hint(ui, text);
}

/// "More options": collapsed by default; egui remembers whether it was opened.
fn more_options(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(12.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE));
    ui.add_space(4.0);
    egui::CollapsingHeader::new(RichText::new("More options").font(FontId::new(12.5, theme::medium())).color(INK_DIM))
        .id_salt(("more", id))
        .default_open(false)
        .show(ui, |ui| {
            ui.add_space(2.0);
            add(ui);
        });
}

/// A smaller sub-heading inside "More options".
fn sub(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(theme::heading_text(title, 14.0).color(INK_DIM));
}

fn toggle(ui: &mut egui::Ui, on: bool, text: &str, width: f32) -> egui::Response {
    let b = egui::Button::new(RichText::new(text).color(if on { ACCENT_TEXT } else { INK }).size(12.5))
        .min_size(egui::vec2(width, 28.0))
        .fill(if on { ACCENT_SOFT } else { PAPER_RAISED })
        .stroke(Stroke::new(1.0, if on { ACCENT } else { LINE_STRONG }));
    ui.add(b)
}

fn primary(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    theme::primary_button(ui, text, width)
}

fn value_badge(ui: &mut egui::Ui, text: String) {
    let galley = ui.painter().layout_no_wrap(text, FontId::new(12.0, theme::medium()), ACCENT_TEXT);
    let (rect, _) = ui.allocate_exact_size(galley.size() + egui::vec2(12.0, 4.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 10, ACCENT_SOFT);
    ui.painter().galley(rect.min + egui::vec2(6.0, 2.0), galley, ACCENT_TEXT);
}

/// A label with a value badge on the right and a full-width slider underneath.
fn labelled_slider(ui: &mut egui::Ui, label: &str, badge: String, add: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| value_badge(ui, badge));
    });
    let w = ui.available_width();
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = (w - 4.0).max(60.0);
        add(ui)
    })
    .inner
}

/// The fill patterns as the inspector names them.
fn fill_name(m: FillMode) -> &'static str {
    match m {
        FillMode::FollowGuide => "Follow a guide line",
        _ => m.label(),
    }
}

/// The nominal tile size: one length and one width. Changing them scales the
/// minimum and maximum with them, so the variation stays the same.
pub fn size_editor(ui: &mut egui::Ui, p: &mut RowParams) -> bool {
    let mut changed = false;
    for (label, is_len) in [("Length", true), ("Width", false)] {
        let old = if is_len { p.length } else { p.width };
        let mut val = old;
        let r = labelled_slider(ui, label, format!("{:.1} mm", val), |ui| {
            ui.add(egui::Slider::new(&mut val, 2.0..=80.0).logarithmic(true).show_value(false))
        });
        if r.changed() && (val - old).abs() > 1e-4 {
            let f = val / old.max(0.01);
            if is_len {
                p.length = val;
                p.length_min = (p.length_min * f).clamp(1.0, 500.0);
            } else {
                p.width = val;
                p.width_min = (p.width_min * f).clamp(1.0, 500.0);
            }
            p.clamp();
            changed = true;
        }
    }
    changed
}

/// Variation of the tiles: min/max, irregularity and gap.
pub fn variation_editor(ui: &mut egui::Ui, p: &mut RowParams, id: &str) -> bool {
    let mut changed = false;
    egui::Grid::new(format!("dims-{id}")).num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label("");
        ui.label(RichText::new("Smallest").size(12.0).color(INK_MUTED));
        ui.label(RichText::new("Largest").size(12.0).color(INK_MUTED));
        ui.end_row();
        ui.label("Length");
        changed |= ui.add(egui::DragValue::new(&mut p.length_min).range(1.0..=p.length).speed(0.2).max_decimals(1).suffix(" mm")).changed();
        ui.label(RichText::new(format!("{:.1} mm", p.length)).color(INK_MUTED)).on_hover_text("The tile size: no piece is larger");
        ui.end_row();
        ui.label("Width");
        changed |= ui.add(egui::DragValue::new(&mut p.width_min).range(1.0..=p.width).speed(0.2).max_decimals(1).suffix(" mm")).changed();
        ui.label(RichText::new(format!("{:.1} mm", p.width)).color(INK_MUTED)).on_hover_text("The tile size: no piece is larger");
        ui.end_row();
        ui.label("Gap");
        changed |= ui.add(egui::DragValue::new(&mut p.gap).range(0.0..=50.0).speed(0.05).max_decimals(2).suffix(" mm")).changed();
        ui.end_row();
    });
    if changed {
        p.clamp();
    }
    ui.add_space(4.0);
    changed |= labelled_slider(ui, "Irregularity", format!("{:.0} %", p.irregularity * 100.0), |ui| {
        ui.add(egui::Slider::new(&mut p.irregularity, 0.0..=1.0).show_value(false))
            .on_hover_text("How much each tile may vary between the minimum and maximum")
    })
    .changed();
    changed
}

/// Full editor (size + variation), used for the selection.
pub fn dimensions_editor(ui: &mut egui::Ui, p: &mut RowParams, id: &str) -> bool {
    let a = size_editor(ui, p);
    ui.add_space(4.0);
    let b = variation_editor(ui, p, id);
    a || b
}

/// The title block of the inspector: a small "step" line, a serif title and an intro.
fn title_block(ui: &mut egui::Ui, eyebrow: &str, icon: &str, title: &str, key: Option<&str>, intro: &str) {
    ui.label(RichText::new(eyebrow.to_uppercase()).font(FontId::new(10.5, theme::semibold())).color(INK_MUTED).extra_letter_spacing(1.0));
    ui.horizontal(|ui| {
        if !icon.is_empty() {
            ui.label(RichText::new(icon).size(18.0).color(ACCENT));
        }
        ui.label(theme::heading_text(title, 22.0).color(INK));
        if let Some(k) = key {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                theme::key_chip(ui, k).on_hover_text("Keyboard shortcut");
            });
        }
    });
    if !intro.is_empty() {
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            muted(ui, intro);
        });
    }
    ui.add_space(2.0);
}

impl MosaicApp {
    pub fn inspector(&mut self, ui: &mut egui::Ui) {
        let stage = self.stage;
        let eyebrow = format!("Step {} of 4", stage.number());
        match stage {
            Stage::Tiles => {
                title_block(ui, &eyebrow, "", "Tiles", Some("L"), stage.intro());
                ui.add_space(4.0);
                self.tile_list_ui(ui);
            }
            Stage::Design => {
                let t = self.tool;
                let key = t.key().name();
                title_block(ui, &format!("{eyebrow} · Design"), t.icon(), t.label(), Some(key), t.hint());
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    self.design_inspector(ui);
                    ui.add_space(24.0);
                });
            }
            Stage::Picture => {
                title_block(ui, &eyebrow, "", "Picture", None, stage.intro());
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    self.panel_picture(ui);
                    ui.add_space(24.0);
                });
            }
            Stage::Preview => {
                title_block(ui, &eyebrow, "", "Preview", Some("V"), stage.intro());
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 8.0);
                    self.panel_preview(ui);
                    ui.add_space(24.0);
                });
            }
        }
    }

    fn design_inspector(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let third = (ui.available_width() - 16.0) / 3.0;
            let b = |t: &str| egui::Button::new(RichText::new(t).color(INK)).min_size(egui::vec2(third, 28.0));
            if ui.add_enabled(!self.undo.is_empty(), b("↶  Undo")).on_hover_text("Undo the last change (Ctrl+Z)").clicked() {
                self.do_undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), b("↷  Redo")).on_hover_text("Redo (Ctrl+Y)").clicked() {
                self.do_redo();
            }
            if ui
                .add_enabled(self.doc.tessera_count() > 0, b("⟲  Reset"))
                .on_hover_text("Remove all tiles from the board and start again (the picture, areas and guide lines stay). Ctrl+Z brings them back.")
                .clicked()
            {
                self.reset_tiles();
            }
        });
        if let Some(b) = self.brush {
            self.brush_card(ui, b);
        } else if self.picking {
            ui.add_space(6.0);
            theme::card().stroke(Stroke::new(1.5, ACCENT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("💧  Eyedropper").font(FontId::new(13.5, theme::medium())).color(ACCENT_TEXT));
                muted(ui, "Click the picture or a tile to take its colour. Shift reads the picture even under tiles.");
                if theme::quiet_button(ui, "Cancel  (Esc)", 0.0).clicked() {
                    self.picking = false;
                }
            });
        }
        match self.tool {
            Tool::Rows => self.panel_rows(ui),
            Tool::Tiles => self.panel_tiles(ui),
            Tool::GuideLines => self.panel_guides(ui),
            Tool::Areas => self.panel_areas(ui),
            Tool::Fill => self.panel_fill(ui),
            Tool::Echo => self.panel_echo(ui),
            Tool::Select => self.panel_select(ui),
            Tool::Hand => self.panel_hand(ui),
        }
        let colour = self.tool.makes_tiles() || self.tool == Tool::Select || self.brush == Some(Brush::Paint);
        if colour {
            self.colour_section(ui, self.tool.makes_tiles());
        }
        ui.add_space(14.0);
        self.board_section(ui, self.tool == Tool::Hand);
    }

    /// Eraser or paint brush: size and how to stop.
    fn brush_card(&mut self, ui: &mut egui::Ui, b: Brush) {
        ui.add_space(6.0);
        theme::card().stroke(Stroke::new(1.5, ACCENT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (icon, name, what) = match b {
                Brush::Erase => ("⌫", "Eraser", "Drag across tiles to remove them."),
                Brush::Paint => ("🖌", "Paint brush", "Drag across tiles to give them the current colour."),
            };
            ui.label(RichText::new(format!("{icon}  {name}")).font(FontId::new(13.5, theme::medium())).color(ACCENT_TEXT));
            muted(ui, what);
            let mm = self.brush_mm;
            labelled_slider(ui, "Size  ( [ and ] )", format!("{mm:.0} mm"), |ui| ui.add(egui::Slider::new(&mut self.brush_mm, 2.0..=300.0).logarithmic(true).show_value(false)));
            if theme::quiet_button(ui, "Put the brush away  (Esc)", 0.0).clicked() {
                self.brush = None;
                self.brushing = false;
            }
        });
    }

    fn panel_rows(&mut self, ui: &mut egui::Ui) {
        section(ui, "Tile size");
        size_editor(ui, &mut self.params);
        muted(ui, "The largest piece: tiles are never bigger, only cut smaller. The , and . keys change it.");
        more_options(ui, "rows", |ui| {
            self.mirror_quick(ui);
            sub(ui, "Row ends");
            let half = (ui.available_width() - 8.0) / 2.0;
            ui.horizontal(|ui| {
                if toggle(ui, self.params.taper_start, "◀ Pointed start", half).on_hover_text("The first tile of new rows ends in a point").clicked() {
                    self.params.taper_start = !self.params.taper_start;
                }
                if toggle(ui, self.params.taper_end, "Pointed end ▶", half).on_hover_text("The last tile of new rows ends in a point").clicked() {
                    self.params.taper_end = !self.params.taper_end;
                }
            });
            sub(ui, "Placement");
            ui.checkbox(&mut self.hug, "Lay new rows against their neighbours")
                .on_hover_text("Where you draw along a row that is already laid, the new row settles one gap away from it,\nso the rows lie snug and even. Rows that cross others are left as drawn.\nHold Shift while drawing to place a row exactly where you draw it.");
            ui.checkbox(&mut self.keep_inside_shape, "Keep rows inside the area they start in");
            self.crossing_options(ui);
            sub(ui, "Variation");
            variation_editor(ui, &mut self.params, "rows");
        });
    }

    fn panel_tiles(&mut self, ui: &mut egui::Ui) {
        section(ui, "Tile size");
        size_editor(ui, &mut self.params);
        muted(ui, "Drag while placing to turn the tile; the next one keeps that direction.");
        more_options(ui, "tiles", |ui| {
            self.mirror_quick(ui);
            sub(ui, "Placement");
            ui.checkbox(&mut self.keep_inside_shape, "Keep tiles inside the area they start in");
            self.crossing_options(ui);
            sub(ui, "Variation");
            variation_editor(ui, &mut self.params, "tiles");
        });
    }

    fn crossing_options(&mut self, ui: &mut egui::Ui) {
        sub(ui, "Where new tiles cross others");
        ui.radio_value(&mut self.draw_over, true, "Existing tiles make room");
        ui.radio_value(&mut self.draw_over, false, "The new tiles fit around them");
        if !self.draw_over {
            ui.checkbox(&mut self.params.auto_trim, "Trim the new tiles (off = let pieces overlap)");
        }
    }

    /// Mirror left/right and top/bottom as two compact toggles.
    fn mirror_quick(&mut self, ui: &mut egui::Ui) {
        sub(ui, "Mirror");
        let half = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            if toggle(ui, self.mirror_x, "⇹  Left ↔ right", half).on_hover_text("Everything you draw is repeated across the vertical centre line").clicked() {
                self.mirror_x = !self.mirror_x;
            }
            if toggle(ui, self.mirror_y, "⇳  Top ↕ bottom", half).on_hover_text("Everything you draw is repeated across the horizontal centre line").clicked() {
                self.mirror_y = !self.mirror_y;
            }
        });
    }

    /// The colour: current colour, eyedropper, colour source for new tiles and the palette.
    fn colour_section(&mut self, ui: &mut egui::Ui, show_source: bool) {
        section(ui, "Colour");
        let c = self.current_color;
        ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, 46.0), Sense::click());
            let p = ui.painter();
            crate::canvas::paint_swatch_tex(p, rect, 10, c, Some(self.doc.texture_of().get(c)));
            p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, if resp.hovered() { INK_DIM } else { Color32::from_black_alpha(50) }), egui::StrokeKind::Inside);
            let resp = resp.on_hover_text("Click to mix a colour");
            egui::Popup::from_toggle_button_response(&resp).id(ui.scope_id().with("current-colour-popup")).show(|ui| {
                let mut col = Color32::from_rgb(c.0, c.1, c.2);
                if egui::color_picker::color_picker_color32(ui, &mut col, egui::color_picker::Alpha::Opaque) {
                    self.current_color = Rgb(col.r(), col.g(), col.b());
                }
                if let Some(c) = crate::canvas::special_colours(ui, c) {
                    self.current_color = c;
                }
            });
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.label(RichText::new(c.name()).font(FontId::new(14.0, theme::semibold())).color(INK));
                ui.label(RichText::new("current colour").size(12.0).color(INK_MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if toggle(ui, self.picking, "💧 Pick", 70.0)
                    .on_hover_text("Eyedropper (I): click the picture or a tile to take its colour.\nAlt+click does the same with any tool.")
                    .clicked()
                {
                    self.picking = !self.picking;
                }
            });
        });
        if c.finish().is_none() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Texture of this colour").size(12.0).color(INK_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(self.doc.texture_of().get(c).label()).size(12.0).color(INK_DIM));
                });
            });
            let own = self.doc.palette.texture(c);
            if let Some(choice) = crate::canvas::texture_chips(ui, c, own, Some(self.doc.texture)) {
                if choice != own {
                    self.push_undo();
                    self.doc.palette.set_texture(c, choice);
                    self.dirty = true;
                }
            }
        }
        if show_source {
            ui.add_space(4.0);
            ui.label(RichText::new("New tiles get").size(12.0).color(INK_MUTED));
            // One colour, palette mix, shades, from picture.
            let mut modes = ColorMode::ALL;
            modes.sort_by_key(|m| [ColorMode::Manual, ColorMode::Random, ColorMode::Shades, ColorMode::Photo].iter().position(|x| x == m));
            let items: Vec<(&str, &str)> = modes.iter().map(|m| (color_mode_name(*m), color_mode_tip(*m))).collect();
            let sel = modes.iter().position(|m| *m == self.color_mode).unwrap_or(0);
            if let Some(i) = theme::choice_grid(ui, &items, sel, 2, 28.0) {
                self.color_mode = modes[i];
            }
            if self.color_mode == ColorMode::Photo {
                if self.doc.photo.is_none() {
                    theme::warning(ui, "Import a reference picture first (stage 1). Until then new tiles get the current colour.");
                }
                ui.checkbox(&mut self.photo_snap, "Use the closest palette colour")
                    .on_hover_text("On: only colours from your palette, like the tiles you actually have.\nOff: the exact colour of the picture.");
            }
        }
        self.palette_grid(ui);
    }

    /// The palette as a wrapping grid of swatches, with its menu.
    fn palette_grid(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let name = if self.doc.palette.name.is_empty() { "Palette".to_string() } else { self.doc.palette.name.clone() };
            ui.label(RichText::new(name).font(FontId::new(12.5, theme::medium())).color(INK_DIM));
            ui.label(RichText::new(format!("{} colours", self.doc.palette.colors.len())).size(12.0).color(INK_MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new(RichText::new("⋯").size(15.0).color(INK_DIM)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(egui::vec2(28.0, 22.0));
                egui::containers::menu::MenuButton::from_button(btn).ui(ui, |ui| self.palette_menu(ui)).0.on_hover_text("Palettes and palette tools");
            });
        });
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            ui.horizontal_wrapped(|ui| {
                let mut remove: Option<usize> = None;
                let mut edit: Option<(usize, Rgb)> = None;
                let mut retexture: Option<(Rgb, Option<Material>)> = None;
                let s = 24.0;
                let texture_of = self.doc.texture_of();
                for (i, c) in self.doc.palette.colors.iter().enumerate() {
                    let tex = Some(texture_of.get(*c));
                    let selected = *c == self.current_color;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(s, s), Sense::click());
                    let p = ui.painter();
                    if selected {
                        p.rect_stroke(rect.expand(1.0), CornerRadius::same(7), Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
                        crate::canvas::paint_swatch_tex(p, rect.shrink(3.5), 4, *c, tex);
                    } else {
                        let rr = rect.shrink(if resp.hovered() { 0.0 } else { 1.0 });
                        crate::canvas::paint_swatch_tex(p, rr, 5, *c, tex);
                        p.rect_stroke(rr, CornerRadius::same(5), Stroke::new(1.0, Color32::from_black_alpha(if resp.hovered() { 110 } else { 45 })), egui::StrokeKind::Inside);
                    }
                    if resp.clicked() {
                        self.current_color = *c;
                    }
                    let what = match (c.finish(), tex) {
                        (Some(_), _) | (_, None) => String::new(),
                        (None, Some(m)) => format!(" · {}", m.label()),
                    };
                    let tip = match self.doc.palette.label(*c) {
                        Some(l) => format!("{l}\n{}{what}  (right-click to edit)", c.to_hex()),
                        None => format!("{}{what}  (right-click to edit)", c.to_hex()),
                    };
                    let resp = resp.on_hover_text(tip);
                    resp.context_menu(|ui| {
                        let mut col = Color32::from_rgb(c.0, c.1, c.2);
                        if egui::color_picker::color_picker_color32(ui, &mut col, egui::color_picker::Alpha::Opaque) {
                            edit = Some((i, Rgb(col.r(), col.g(), col.b())));
                        }
                        if let Some(c) = crate::canvas::special_colours(ui, *c) {
                            edit = Some((i, c));
                            ui.close();
                        }
                        if c.finish().is_none() {
                            ui.label(RichText::new("Texture").size(12.0).color(INK_MUTED));
                            if let Some(choice) = crate::canvas::texture_chips(ui, *c, self.doc.palette.texture(*c), Some(self.doc.texture)) {
                                retexture = Some((*c, choice));
                            }
                        }
                        if ui.button("Remove from palette").clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    });
                }
                drop(texture_of);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(s, s), Sense::click());
                let hov = resp.hovered();
                ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(5), Stroke::new(1.0, if hov { ACCENT } else { LINE_STRONG }), egui::StrokeKind::Inside);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "+", FontId::proportional(16.0), if hov { ACCENT } else { INK_MUTED });
                if resp.on_hover_text("Add the current colour to the palette").clicked() {
                    self.doc.palette.colors.push(self.current_color);
                    self.dirty = true;
                }
                if let Some((c, m)) = retexture {
                    if self.doc.palette.texture(c) != m {
                        self.push_undo();
                        self.doc.palette.set_texture(c, m);
                        self.dirty = true;
                    }
                }
                if let Some((i, c)) = edit {
                    let old = self.doc.palette.colors[i];
                    self.doc.palette.colors[i] = c;
                    // The colour keeps its texture.
                    if let Some(m) = self.doc.palette.textures.remove(&old.to_hex()) {
                        self.doc.palette.textures.insert(c.to_hex(), m);
                    }
                    if self.current_color == old {
                        self.current_color = c;
                    }
                    self.dirty = true;
                }
                if let Some(i) = remove {
                    self.push_undo();
                    self.doc.palette.colors.remove(i);
                }
            });
        });
    }

    fn palette_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Palettes").font(FontId::new(12.5, theme::medium())).color(INK_MUTED));
        for p in palette_presets() {
            if ui.button(&p.name).clicked() {
                self.push_undo();
                self.doc.palette = p.clone();
                ui.close();
            }
        }
        ui.separator();
        ui.add_enabled_ui(self.doc.photo.is_some(), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Make from the reference picture").on_hover_text("The main colours of the picture on the board").clicked() {
                    self.palette_from_photo();
                    ui.close();
                }
                ui.add(egui::DragValue::new(&mut self.palette_from_photo_n).range(2..=64).suffix(" colours"));
            });
        });
        ui.horizontal(|ui| {
            if ui.button("Import colours (JSON)…").on_hover_text("Load the colours of your tiles, e.g. a supplier's range").clicked() {
                ui.close();
                self.import_palette();
            }
            if ui.button("Export…").on_hover_text("Save this palette as a JSON file").clicked() {
                ui.close();
                self.export_palette();
            }
        });
        if ui.button("Add the current colour").clicked() {
            self.push_undo();
            self.doc.palette.colors.push(self.current_color);
            ui.close();
        }
        if ui.button("Add colours from the selection").clicked() {
            self.push_undo();
            let mut found = Vec::new();
            for id in &self.selection.rows {
                if let Some(i) = self.doc.row_index(*id) {
                    found.extend(self.doc.rows[i].colors.iter().copied());
                }
            }
            for c in found {
                if !self.doc.palette.colors.contains(&c) {
                    self.doc.palette.colors.push(c);
                }
            }
            ui.close();
        }
        ui.menu_button("Texture of all colours", |ui| {
            ui.set_min_width(260.0);
            muted(ui, "Give every colour of the palette the same texture.");
            let shared = {
                let mut it = self.doc.palette.colors.iter().filter(|c| c.finish().is_none()).map(|c| self.doc.palette.texture(*c));
                let first = it.next().flatten();
                if it.all(|m| m == first) { first } else { None }
            };
            if let Some(choice) = crate::canvas::texture_chips(ui, Rgb(196, 190, 178), shared, Some(self.doc.texture)) {
                self.push_undo();
                let cols = self.doc.palette.colors.clone();
                for c in cols {
                    self.doc.palette.set_texture(c, choice);
                }
                self.dirty = true;
                ui.close();
            }
        });
        if ui.button("Sort by brightness").clicked() {
            self.push_undo();
            self.doc.palette.colors.sort_by_key(|c| c.0 as u32 * 299 + c.1 as u32 * 587 + c.2 as u32 * 114);
            self.doc.palette.colors.reverse();
            ui.close();
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.doc.palette.name);
        });
    }

    fn panel_guides(&mut self, ui: &mut egui::Ui) {
        section(ui, "Guide lines");
        muted(ui, "Plan the flow of the rows with guide lines; Fill › Follow a guide line lays rows along them.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.show_guides, "Show guide lines");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} on the board", self.doc.guides.len())).size(12.0).color(INK_MUTED));
            });
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(self.selection.guide.is_some(), egui::Button::new("Delete selected")).clicked() {
                self.delete_selection();
            }
            if ui.add_enabled(!self.doc.guides.is_empty(), egui::Button::new("Clear all")).clicked() {
                self.push_undo();
                self.doc.guides.clear();
            }
        });
        more_options(ui, "guides", |ui| self.mirror_quick(ui));
    }

    fn panel_areas(&mut self, ui: &mut egui::Ui) {
        section(ui, "Kind of area");
        let items = [("▭  Rectangle", "Drag a rectangle (Shift: square)"), ("◯  Ellipse", "Drag an ellipse (Shift: circle)"), ("⬟  Polygon", "Click the corners, double-click to close"), ("✏  Freehand", "Drag around the area")];
        let kinds = [ShapeKind::Rectangle, ShapeKind::Ellipse, ShapeKind::Polygon, ShapeKind::Freehand];
        let sel = kinds.iter().position(|k| *k == self.shape_kind).unwrap_or(0);
        if let Some(i) = theme::choice_grid(ui, &items, sel, 2, 30.0) {
            self.shape_kind = kinds[i];
            self.poly_pts.clear();
        }
        if self.shape_kind == ShapeKind::Polygon {
            muted(ui, "Click the corners, then double-click or press Enter to close.");
        }
        muted(ui, "Areas are regions to fill and edges for the rows to trim against.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.show_shapes, "Show areas");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} on the board", self.doc.shapes.len())).size(12.0).color(INK_MUTED));
            });
        });
        if self.selection.shape.is_some() && ui.button("🗑  Delete selected area").clicked() {
            self.delete_selection();
        }
        more_options(ui, "areas", |ui| self.mirror_quick(ui));
    }

    fn panel_fill(&mut self, ui: &mut egui::Ui) {
        section(ui, "Pattern");
        egui::ComboBox::from_id_salt("fillmode")
            .width(ui.available_width())
            .selected_text(fill_name(self.fill_mode))
            .show_ui(ui, |ui| {
                for m in FillMode::ALL {
                    ui.selectable_value(&mut self.fill_mode, m, fill_name(m));
                }
            });
        ui.add_space(2.0);
        match self.fill_mode {
            FillMode::FollowPicture => {
                muted(ui, "Finds the edges in the reference picture, lays rows along them, fills the areas around and cuts pieces to fit the gaps.");
                if self.doc.photo.is_none() {
                    theme::warning(ui, "Import a reference picture first (stage 1, Picture).");
                }
                ui.horizontal(|ui| {
                    ui.label("Rows along each edge");
                    ui.add(egui::DragValue::new(&mut self.art.outline_rows).range(0..=8));
                })
                .response
                .on_hover_text("How many rows follow each edge of the picture before the areas around are filled.");
                let n = self.art.colors;
                labelled_slider(ui, "Detail", format!("{n} colours"), |ui| ui.add(egui::Slider::new(&mut self.art.colors, 3..=24).show_value(false)))
                    .on_hover_text("The picture is simplified to this many colours to find its edges. More colours: more edges and finer detail.");
            }
            FillMode::Contour => {
                muted(ui, "Rows run parallel to the outline, working inwards.");
                ui.horizontal(|ui| {
                    ui.label("Rows");
                    ui.add(egui::DragValue::new(&mut self.fill_rows).range(0..=400).custom_formatter(|v, _| if v == 0.0 { "all".into() } else { format!("{v:.0}") }))
                        .on_hover_text("0 = fill completely");
                });
            }
            FillMode::Linear => {
                ui.horizontal(|ui| {
                    ui.label("Angle");
                    ui.add(egui::DragValue::new(&mut self.fill_angle).range(-180.0..=180.0).speed(1.0).suffix("°"));
                    for a in [0.0, 45.0, 90.0] {
                        if ui.small_button(format!("{a:.0}°")).clicked() {
                            self.fill_angle = a;
                        }
                    }
                });
            }
            FillMode::FollowGuide => {
                muted(
                    ui,
                    if self.selection.guide.is_some() { "Rows follow the selected guide line." } else { "Rows follow the guide line nearest to where you click." },
                );
            }
        }
        section(ui, "Tile size");
        size_editor(ui, &mut self.params);

        more_options(ui, "fill", |ui| {
            if self.fill_mode == FillMode::FollowPicture {
                sub(ui, "Follow the picture");
                ui.horizontal(|ui| {
                    ui.label("Border rows");
                    ui.add(egui::DragValue::new(&mut self.art.frame_rows).range(0..=6));
                });
                ui.horizontal(|ui| {
                    ui.label("Areas around");
                    egui::ComboBox::from_id_salt("artbg").selected_text(self.art.background.label()).show_ui(ui, |ui| {
                        for b in crate::artfill::Background::ALL {
                            ui.selectable_value(&mut self.art.background, b, b.label());
                        }
                    });
                });
                if self.art.background == crate::artfill::Background::Straight {
                    ui.horizontal(|ui| {
                        ui.label("Angle");
                        ui.add(egui::DragValue::new(&mut self.art.angle).range(-180.0..=180.0).speed(1.0).suffix("°"));
                    });
                }
                ui.checkbox(&mut self.art.cut_pieces, "Fill the gaps with pieces cut to fit")
                    .on_hover_text("Where rows meet, small triangles and polygons are cut to close the gaps, as a mosaicist does.");
            }
            sub(ui, "Existing tiles");
            ui.checkbox(&mut self.fill_replace, "Replace the tiles already inside");
            ui.checkbox(&mut self.params.auto_trim, "Trim against the tiles around it");
            if theme::quiet_button(ui, "Close the gaps on the board with cut pieces", 0.0)
                .on_hover_text("Fills every empty spot between the tiles with pieces cut to fit (triangles, wedges, small polygons).")
                .clicked()
            {
                self.fill_gaps_board();
            }
            sub(ui, "Variation");
            variation_editor(ui, &mut self.params, "fill");
        });
    }

    fn panel_echo(&mut self, ui: &mut egui::Ui) {
        section(ui, "Echo the selected row");
        muted(ui, "New rows follow the picked row's curve, keeping its tile size and spacing.");
        ui.horizontal(|ui| {
            ui.label("How many");
            ui.add(egui::DragValue::new(&mut self.gen_count).range(1..=100));
        });
        let w = ui.available_width();
        ui.label(RichText::new("On which side").size(12.0).color(INK_MUTED));
        let sel = match self.gen_side {
            Side::Left => 0,
            Side::Both => 1,
            Side::Right => 2,
        };
        if let Some(i) = theme::segmented(ui, &[("Left", ""), ("Both", ""), ("Right", "")], sel, w, 30.0) {
            self.gen_side = [Side::Left, Side::Both, Side::Right][i];
        }
        ui.add_space(8.0);
        let n = self.selection.rows.len();
        ui.add_enabled_ui(n > 0, |ui| {
            let label = if n == 0 { "Pick a row on the board first".to_string() } else { format!("Add echo rows  ({n} picked)") };
            if primary(ui, &label, w).clicked() {
                self.generate_parallel();
            }
        });
    }

    fn panel_select(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        ui.add_space(6.0);
        let sel = if self.select_tiles { 1 } else { 0 };
        if let Some(i) = theme::segmented(ui, &[("Whole rows", "Clicks select whole rows"), ("Single tiles", "Clicks select single tiles")], sel, w, 30.0) {
            self.select_tiles = i == 1;
        }
        ui.add_space(4.0);
        let sel = if self.drag_select == DragSelect::Drag { 0 } else { 1 };
        if let Some(i) = theme::segmented(
            ui,
            &[("Drag moves", "Dragging moves what is under the pointer"), ("Drag frames", "Dragging draws a selection rectangle")],
            sel,
            w,
            30.0,
        ) {
            self.drag_select = if i == 0 { DragSelect::Drag } else { DragSelect::Rectangle };
        }

        let what = if self.selection.tiles.len() == 1 {
            "1 tile selected".to_string()
        } else if !self.selection.tiles.is_empty() {
            format!("{} tiles selected", self.selection.tiles.len())
        } else if self.selection.rows.len() == 1 {
            "1 row selected".to_string()
        } else if !self.selection.rows.is_empty() {
            format!("{} rows selected", self.selection.rows.len())
        } else if self.selection.shape.is_some() {
            "Area selected".to_string()
        } else if self.selection.guide.is_some() {
            "Guide line selected".to_string()
        } else {
            "Nothing selected".to_string()
        };
        section(ui, &what);
        let has = !self.selection.is_empty();
        if !has {
            muted(ui, "Click a row or tile to select it. Shift+click adds to the selection.");
        }
        ui.add_enabled_ui(has, |ui| {
            let third = (w - 16.0) / 3.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 4.0;
                if toggle(ui, false, "⧉ Duplicate", third).on_hover_text("Duplicate (Ctrl+D)").clicked() {
                    self.duplicate_selection();
                }
                if toggle(ui, false, "↶ Lay again", third).on_hover_text("Lay the selected rows again from their path and settings").clicked() {
                    self.reset_selection_tiles();
                }
                let del = egui::Button::new(RichText::new("🗑 Delete").size(12.5).color(TERRACOTTA))
                    .min_size(egui::vec2(third, 28.0))
                    .fill(PAPER_RAISED)
                    .stroke(Stroke::new(1.0, LINE_STRONG));
                if ui.add(del).on_hover_text("Delete (Del)").clicked() {
                    self.delete_selection();
                }
            });
            // Rotation and scale of the selection.
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let old_r = self.rot_ui;
                let old_s = self.scale_ui;
                let mut snapshot = false;
                ui.label(RichText::new("Turn").color(INK_DIM));
                if ui.add(egui::Button::new("−").min_size(egui::vec2(24.0, 24.0))).on_hover_text("Turn 5° anticlockwise").clicked() {
                    self.rot_ui -= 5.0;
                    snapshot = true;
                }
                let r1 = ui.add(egui::DragValue::new(&mut self.rot_ui).speed(0.5).range(-360.0..=360.0).suffix("°")).on_hover_text("Rotation");
                if ui.add(egui::Button::new("+").min_size(egui::vec2(24.0, 24.0))).on_hover_text("Turn 5° clockwise").clicked() {
                    self.rot_ui += 5.0;
                    snapshot = true;
                }
                ui.label(RichText::new("Size").color(INK_DIM));
                let r2 = ui.add(egui::DragValue::new(&mut self.scale_ui).speed(0.5).range(10.0..=500.0).suffix(" %")).on_hover_text("Size");
                for r in [&r1, &r2] {
                    if r.drag_started() || (r.changed() && !r.dragged()) {
                        snapshot = true;
                    }
                }
                if snapshot {
                    self.push_undo();
                }
                if (self.rot_ui - old_r).abs() > 1e-4 || (self.scale_ui - old_s).abs() > 1e-4 {
                    if let Some(b) = self.selection_bounds() {
                        let c = b.center();
                        let da = (self.rot_ui - old_r).to_radians();
                        let ds = self.scale_ui / old_s;
                        self.dirty = true;
                        self.autosave_pending = true;
                        self.transform_selection(&|p| c + (p - c).rotate(da) * ds, ds);
                    }
                }
            });
        });

        // Recolour the selection (the colour generators).
        let tiles = !self.selection.rows.is_empty() || !self.selection.tiles.is_empty();
        section(ui, "Recolour");
        ui.add_enabled_ui(tiles, |ui| {
            let half = (w - 8.0) / 2.0;
            ui.horizontal(|ui| {
                if toggle(ui, false, "Current colour", half).on_hover_text("Give the selection the current colour").clicked() {
                    self.recolor_selection(ColorMode::Manual);
                }
                if toggle(ui, false, "Palette mix", half).on_hover_text("Random colours from the palette").clicked() {
                    self.recolor_selection(ColorMode::Random);
                }
            });
            ui.horizontal(|ui| {
                if toggle(ui, false, "Shades", half).on_hover_text("Slightly lighter and darker shades of each tile's colour").clicked() {
                    self.recolor_selection(ColorMode::Shades);
                }
                if toggle(ui, false, "From picture", half).on_hover_text("Each selected tile takes the colour of the picture underneath it").clicked() {
                    self.recolor_selection(ColorMode::Photo);
                }
            });
        });
        if !tiles {
            muted(ui, "Select rows or tiles to recolour them.");
        }

        if tiles {
            if let Some(i) = self.selection.rows.first().and_then(|id| self.doc.row_index(*id)) {
                if self.doc.rows[i].baked {
                    muted(ui, "Some tiles of this row were moved by hand; Apply or Lay again lays the row again.");
                }
            }
            more_options(ui, "select", |ui| {
                sub(ui, "Tile size of the selection");
                dimensions_editor(ui, &mut self.edit_params, "select");
                ui.add_space(6.0);
                let half = (ui.available_width() - 8.0) / 2.0;
                ui.horizontal(|ui| {
                    if primary(ui, "Apply", half).clicked() {
                        self.apply_dims_to_selection();
                    }
                    if toggle(ui, false, "↶ Reset", half).on_hover_text("Back to the selected row's current settings").clicked() {
                        self.on_selection_changed();
                    }
                });
            });
        }
        ui.add_space(8.0);
        muted(ui, "Drag the blue points of a selected row to reshape it; its tiles are laid again as you drag. Arrow keys nudge.");
    }

    fn panel_hand(&mut self, ui: &mut egui::Ui) {
        section(ui, "Navigate");
        muted(ui, "Hold Space or the middle mouse button to move around with any tool.");
        ui.add_space(4.0);
        let half = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            if toggle(ui, false, "⛶  Fit to window", half).clicked() {
                self.fit_view();
            }
            if toggle(ui, false, "100 %", half).clicked() {
                let c = self.canvas_rect.center();
                self.zoom_about((96.0 / 25.4) / self.zoom, c);
            }
        });
    }

    /// The board (document): size, grout, export resolution, view and tiles.
    fn board_section(&mut self, ui: &mut egui::Ui, default_open: bool) {
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE));
        ui.add_space(4.0);
        let title = format!("Board  ·  {} × {} cm", fmt_num(self.doc.width_mm / 10.0), fmt_num(self.doc.height_mm / 10.0));
        let mut h = egui::CollapsingHeader::new(theme::heading_text(title, 14.5).color(INK_DIM)).id_salt(("board-section", default_open)).default_open(default_open);
        let forced = self.open_board;
        if forced {
            h = h.open(Some(true));
            self.open_board = false;
        }
        let resp = h.show(ui, |ui| {
            egui::Grid::new("docgrid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.doc.name).desired_width(ui.available_width()));
                ui.end_row();
                ui.label("Width");
                let mut w = self.doc.width_mm / 10.0;
                if ui.add(egui::DragValue::new(&mut w).range(5.0..=2000.0).speed(0.5).suffix(" cm")).changed() {
                    self.doc.width_mm = w * 10.0;
                    self.dirty = true;
                }
                ui.end_row();
                ui.label("Height");
                let mut h = self.doc.height_mm / 10.0;
                if ui.add(egui::DragValue::new(&mut h).range(5.0..=2000.0).speed(0.5).suffix(" cm")).changed() {
                    self.doc.height_mm = h * 10.0;
                    self.dirty = true;
                }
                ui.end_row();
                ui.label("Grout");
                let g = self.doc.grout;
                let mut c = Color32::from_rgb(g.0, g.1, g.2);
                if ui.color_edit_button_srgba(&mut c).changed() {
                    self.doc.grout = Rgb(c.r(), c.g(), c.b());
                    self.dirty = true;
                }
                ui.end_row();
                ui.label("Export");
                ui.add(egui::DragValue::new(&mut self.doc.dpi).range(10..=600).suffix(" DPI"));
                ui.end_row();
            });
            sub(ui, "Show");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.show_rulers, "Rulers");
                ui.checkbox(&mut self.show_outlines, "Tile outlines");
                ui.checkbox(&mut self.show_guides, "Guide lines");
                ui.checkbox(&mut self.show_shapes, "Areas");
            });
            sub(ui, "Tiles");
            self.tile_list_summary_ui(ui);
            ui.add_space(4.0);
            if ui.button("Trim everything again").on_hover_text("Lay every row again in order so trims match the current layout").clicked() {
                self.push_undo();
                self.doc.regenerate_all();
            }
            muted(ui, "Your work is also kept automatically on this device and restored the next time you start the app.");
        });
        if forced {
            resp.header_response.scroll_to_me(Some(egui::Align::TOP));
        }
    }

    /// The Preview stage: light, material and grout of the realistic view.
    fn panel_preview(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.grout_colour_row(ui);
        });
        ui.add_space(8.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Keep the other module's sliders inside the panel's width.
            ui.spacing_mut().slider_width = (ui.available_width() - 230.0).max(60.0);
            self.realistic_settings_ui(ui);
        });
        ui.add_space(8.0);
        if theme::quiet_button(ui, "← Back to Design  (V)", ui.available_width()).clicked() {
            self.set_stage(Stage::Design);
        }
    }

    /// The Picture stage: import, show, place and adjust the reference picture.
    fn panel_picture(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        if self.doc.reference.is_none() {
            ui.add_space(10.0);
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("🖼").size(34.0).color(INK_MUTED));
                    ui.label(theme::heading_text("No picture yet", 16.0).color(INK));
                    muted(ui, "PNG or JPEG. It is laid over the whole board; you can move, resize and adjust it afterwards.");
                    ui.add_space(6.0);
                    if primary(ui, "Import picture…", ui.available_width()).clicked() {
                        self.import_reference();
                        self.adjust_ref = self.doc.reference.is_some();
                    }
                    ui.add_space(4.0);
                });
            });
            ui.add_space(8.0);
            muted(ui, "No picture? Go straight to stage 2, Design, and draw freely.");
            return;
        }
        section(ui, "Picture");
        let mut remove = false;
        let mut replace = false;
        if let Some(r) = &mut self.doc.reference {
            let name = std::path::Path::new(&r.path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Replace…").clicked() {
                        replace = true;
                    }
                    // Long file names are cut short, so the panel keeps its width.
                    ui.add(egui::Label::new(RichText::new(name).size(12.5).color(INK_DIM)).truncate()).on_hover_text(r.path.clone());
                });
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut r.visible, "Visible  (P)");
                ui.checkbox(&mut r.on_top, "Above the tiles");
            });
        }
        {
            let half = (w - 8.0) / 2.0;
            let hidden = self.hide_tiles;
            if toggle(ui, hidden, if hidden { "▣  Show tiles" } else { "▢  Hide tiles" }, half * 2.0 + 8.0)
                .on_hover_text("Hide the tiles while you work on the picture (only on this page)")
                .clicked()
            {
                self.hide_tiles = !hidden;
            }
        }
        if let Some(r) = &mut self.doc.reference {
            let pct = r.opacity * 100.0;
            labelled_slider(ui, "Opacity", format!("{pct:.0} %"), |ui| ui.add(egui::Slider::new(&mut r.opacity, 0.0..=1.0).show_value(false)));
        }
        section(ui, "Place");
        let half = (w - 8.0) / 2.0;
        ui.horizontal(|ui| {
            let adj = self.adjust_ref;
            if toggle(ui, adj, "✥  Move / resize", half).on_hover_text("Drag the picture on the board; drag its corner to resize (Esc when done)").clicked() {
                self.adjust_ref = !adj;
                if !adj {
                    if let Some(r) = &mut self.doc.reference {
                        r.visible = true;
                    }
                }
            }
            if toggle(ui, false, "Fit to board", half).on_hover_text("Scale the picture to fit inside the board").clicked() {
                self.push_undo();
                self.fit_reference();
            }
        });
        ui.add_space(4.0);
        if toggle(ui, false, "▭  Fit board to picture", w - 4.0)
            .on_hover_text("Make the board exactly the size of the picture as it lies now")
            .clicked()
        {
            self.fit_board_to_reference();
        }

        // Mirror, rotate and colour enhancement (refimage.rs).
        section(ui, "Adjust");
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 150.0).max(80.0);
            self.reference_adjust_ui(ui);
        });

        more_options(ui, "picture", |ui| {
            if let Some(r) = &mut self.doc.reference {
                sub(ui, "Exact position");
                egui::Grid::new("refgrid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Width");
                    let mut w = r.width_mm / 10.0;
                    if ui.add(egui::DragValue::new(&mut w).range(1.0..=5000.0).speed(0.2).suffix(" cm")).changed() {
                        r.width_mm = w * 10.0;
                    }
                    ui.end_row();
                    ui.label("Left");
                    let mut x = r.offset.x / 10.0;
                    if ui.add(egui::DragValue::new(&mut x).speed(0.2).suffix(" cm")).changed() {
                        r.offset.x = x * 10.0;
                    }
                    ui.end_row();
                    ui.label("Top");
                    let mut y = r.offset.y / 10.0;
                    if ui.add(egui::DragValue::new(&mut y).speed(0.2).suffix(" cm")).changed() {
                        r.offset.y = y * 10.0;
                    }
                    ui.end_row();
                });
            }
            if let Some((pw, ph)) = self.doc.photo.as_ref().map(|p| (p.w, p.h)) {
                sub(ui, "Board and palette");
                if ui
                    .button("Board to the picture's proportions")
                    .on_hover_text("Keep the board width and change its height to match the picture, then fit the picture")
                    .clicked()
                {
                    self.push_undo();
                    self.doc.height_mm = (self.doc.width_mm * ph as f32 / pw.max(1) as f32).round();
                    self.fit_reference();
                    self.need_fit = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("Palette from picture").on_hover_text("Replace the palette with the main colours of the picture").clicked() {
                        self.palette_from_photo();
                    }
                    ui.add(egui::DragValue::new(&mut self.palette_from_photo_n).range(2..=64).suffix(" colours"));
                });
            }
            ui.add_space(6.0);
            if ui.button(RichText::new("Remove the picture").color(TERRACOTTA)).clicked() {
                remove = true;
            }
        });
        if replace {
            self.import_reference();
        }
        if remove {
            self.push_undo();
            self.doc.reference = None;
            self.adjust_ref = false;
        }
    }
}
