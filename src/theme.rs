//! Colours, fonts and widget styling: a light "paper and ink" look with a deep teal accent.
//!
//! The panels are warm off-white paper, text is near-black ink, lines are soft grey. One accent
//! colour (deep teal) marks what is active; terracotta marks warnings. The board sits on a
//! light neutral grey "table" so it reads as an object.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, TextStyle};
use std::sync::Arc;

// Surfaces.
/// Panels: warm off-white paper.
pub const PAPER: Color32 = Color32::from_rgb(0xf6, 0xf3, 0xed);
/// Cards, popups, floating bars: a lighter, raised sheet.
pub const PAPER_RAISED: Color32 = Color32::from_rgb(0xff, 0xfd, 0xf9);
/// Recessed areas: text fields, segmented tracks.
pub const PAPER_SUNK: Color32 = Color32::from_rgb(0xeb, 0xe7, 0xdf);
/// The header strip.
pub const PAPER_HEADER: Color32 = Color32::from_rgb(0xfb, 0xf9, 0xf5);
/// Buttons at rest.
pub const WIDGET: Color32 = Color32::from_rgb(0xec, 0xe8, 0xe0);
/// Buttons under the pointer.
pub const WIDGET_HOVER: Color32 = Color32::from_rgb(0xe0, 0xdb, 0xd1);
pub const LINE: Color32 = Color32::from_rgb(0xdf, 0xd9, 0xce);
pub const LINE_STRONG: Color32 = Color32::from_rgb(0xc2, 0xbb, 0xae);

// Ink.
pub const INK: Color32 = Color32::from_rgb(0x1e, 0x1d, 0x1b);
pub const INK_DIM: Color32 = Color32::from_rgb(0x48, 0x45, 0x3f);
pub const INK_MUTED: Color32 = Color32::from_rgb(0x78, 0x73, 0x6a);
/// Text on the accent colour.
pub const ON_ACCENT: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);

// Accent: deep teal.
pub const ACCENT: Color32 = Color32::from_rgb(0x1f, 0x6f, 0x6b);
/// A light tint of the accent: selected rows, switched-on toggles.
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xd6, 0xea, 0xe7);
/// Accent-coloured text on paper or on the soft tint.
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x15, 0x5c, 0x58);
/// A medium tint of the accent: the filled part of sliders, selected text.
pub const ACCENT_TINT: Color32 = Color32::from_rgb(0x9f, 0xcd, 0xc7);

// Secondary: terracotta, for warnings and highlights.
pub const TERRACOTTA: Color32 = Color32::from_rgb(0xb8, 0x4f, 0x30);
/// The "saved" dot.
pub const OK_GREEN: Color32 = Color32::from_rgb(0x3f, 0x8f, 0x5a);

/// The table the board lies on: a light neutral grey.
pub const TABLE: Color32 = Color32::from_rgb(0xd7, 0xd6, 0xd2);
/// Rulers.
pub const RULER: Color32 = Color32::from_rgb(0xee, 0xec, 0xe7);

// Overlays on the board. They must read on any tile colour, so most are drawn over a light halo.
/// Area (shape) outlines.
pub const SHAPE: Color32 = Color32::from_rgb(0x0f, 0x8a, 0x82);
/// Guide lines.
pub const GUIDE: Color32 = Color32::from_rgb(0x2b, 0x6c, 0xd6);
/// Control points of a row.
pub const HANDLE: Color32 = Color32::from_rgb(0x2b, 0x6c, 0xd6);
/// Selected pieces, rows, areas and guides.
pub const SELECT: Color32 = Color32::from_rgb(0xff, 0x6a, 0x2b);
/// The halo under overlay lines.
pub const HALO: Color32 = Color32::from_rgba_premultiplied(0xff, 0xff, 0xff, 0xb4);

pub const RADIUS: u8 = 6;

// ---- Typography tokens -------------------------------------------------------------------
// The fonts are defined once here; everything else uses these families and helpers.
//
// Headings (wordmark, panel titles, section headers, dialog titles): Marcellus, which has only
// a Regular weight. It is never made bold; hierarchy comes from size, letter-spacing and colour.
// All other text: DM Sans at 400 (body), 500 (buttons, labels) and 600 (sparing emphasis).
// Both are bundled from Google Fonts' official repository under the SIL OFL 1.1
// (assets/fonts/*/OFL.txt). Fallbacks: Marcellus → Georgia → Times New Roman → egui's sans;
// DM Sans → Segoe UI (the Windows system UI font) → egui's sans; then symbol fonts.

/// Marcellus Regular (the heading face).
pub const MARCELLUS: &[u8] = include_bytes!("../assets/fonts/Marcellus/Marcellus-Regular.ttf");
/// DM Sans, variable font (opsz 9–40, wght 100–1000); used at three fixed weights.
pub const DM_SANS: &[u8] = include_bytes!("../assets/fonts/DMSans/DMSans[opsz,wght].ttf");

/// Body weight (400) is egui's default proportional family.
pub const BODY_WEIGHT: f32 = 400.0;
pub const MEDIUM_WEIGHT: f32 = 500.0;
pub const SEMIBOLD_WEIGHT: f32 = 600.0;
/// Letter-spacing of headings, as a fraction of the font size (0.03 em).
pub const HEADING_TRACKING: f32 = 0.03;

/// The same stacks for exported SVG/HTML (single quotes, so they fit in an XML attribute).
pub const CSS_FONT_HEADING: &str = "Marcellus, Georgia, 'Times New Roman', serif";
pub const CSS_FONT_BODY: &str = "'DM Sans', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";

/// The heading family (Marcellus).
pub fn heading_font() -> FontFamily {
    FontFamily::Name("heading".into())
}

/// DM Sans Medium (500): buttons, labels, tabs, key chips.
pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

/// DM Sans SemiBold (600): sparing emphasis such as counts and the step line.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Heading text at `size` points: Marcellus with its letter-spacing (no bold).
pub fn heading_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, heading_font())).extra_letter_spacing(size * HEADING_TRACKING)
}

pub fn install(ctx: &egui::Context) {
    use egui::epaint::text::{FontTweak, VariationCoords};
    let mut fonts = FontDefinitions::default();
    let dm_sans = |w: f32| {
        Arc::new(FontData::from_static(DM_SANS).tweak(FontTweak { coords: VariationCoords::new([(b"wght", w), (b"opsz", 14.0)]), ..Default::default() }))
    };
    fonts.font_data.insert("dm-sans".into(), dm_sans(BODY_WEIGHT));
    fonts.font_data.insert("dm-sans-medium".into(), dm_sans(MEDIUM_WEIGHT));
    fonts.font_data.insert("dm-sans-semibold".into(), dm_sans(SEMIBOLD_WEIGHT));
    fonts.font_data.insert("marcellus".into(), Arc::new(FontData::from_static(MARCELLUS)));

    // System fallbacks, read from the Windows font folder when present.
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut system = |key: &str, file: &str| -> Option<String> {
        let b = std::fs::read(format!("{windir}\\Fonts\\{file}")).ok()?;
        fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(b)));
        Some(key.to_string())
    };
    let segoe: Vec<String> = system("segoe-ui", "segoeui.ttf").into_iter().collect();
    let serif: Vec<String> = [system("georgia", "georgia.ttf"), system("times", "times.ttf")].into_iter().flatten().collect();
    let symbols: Vec<String> = system("segoe-symbol", "seguisym.ttf").into_iter().collect();

    // egui's own fonts (sans + emoji) stay last in every chain.
    let egui_sans = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |first: &str, rest: &[&Vec<String>]| -> Vec<String> {
        let mut v = vec![first.to_string()];
        for r in rest {
            v.extend(r.iter().cloned());
        }
        v.extend(egui_sans.iter().cloned());
        v.extend(symbols.iter().cloned());
        v
    };
    let body = chain("dm-sans", &[&segoe]);
    let medium_chain = chain("dm-sans-medium", &[&segoe]);
    let semibold_chain = chain("dm-sans-semibold", &[&segoe]);
    let heading_chain = chain("marcellus", &[&serif]);
    fonts.families.insert(FontFamily::Proportional, body);
    fonts.families.insert(medium(), medium_chain);
    fonts.families.insert(semibold(), semibold_chain);
    fonts.families.insert(heading_font(), heading_chain);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::light();
    v.panel_fill = PAPER;
    v.window_fill = PAPER_RAISED;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(38) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(34) };
    v.extreme_bg_color = PAPER_RAISED;
    v.text_edit_bg_color = Some(PAPER_RAISED);
    v.faint_bg_color = PAPER_SUNK;
    v.weak_text_color = Some(INK_MUTED);
    v.override_text_color = None;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = TERRACOTTA;
    v.error_fg_color = TERRACOTTA;
    v.selection.bg_fill = ACCENT_TINT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.slider_trailing_fill = true;
    let r = CornerRadius::same(RADIUS);
    v.widgets.noninteractive.bg_fill = PAPER;
    v.widgets.noninteractive.weak_bg_fill = PAPER;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK_DIM);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.bg_fill = WIDGET;
    v.widgets.inactive.weak_bg_fill = WIDGET;
    // A hairline keeps buttons and check boxes visible on the paper.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.bg_fill = WIDGET_HOVER;
    v.widgets.hovered.weak_bg_fill = WIDGET_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, INK);
    v.widgets.hovered.corner_radius = r;
    v.widgets.hovered.expansion = 0.0;
    v.widgets.active.bg_fill = ACCENT_SOFT;
    v.widgets.active.weak_bg_fill = ACCENT_SOFT;
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5, INK);
    v.widgets.active.corner_radius = r;
    v.widgets.active.expansion = 0.0;
    v.widgets.open = v.widgets.hovered;
    ctx.set_visuals(v);

    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
        s.text_styles.insert(TextStyle::Heading, FontId::new(17.0, heading_font()));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.slider_width = 170.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.indent = 14.0;
    });
}

// ----------------------------------------------------------------------
// Shared widgets, so every panel looks the same.

/// A section title: Marcellus in ink with a short accent mark in front.
pub fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), ACCENT);
        ui.add_space(-2.0);
        ui.label(heading_text(title, 15.5).color(INK));
    });
    ui.add_space(2.0);
}

/// A segmented control: one row of equally wide buttons, one of them selected.
/// Returns the index that was clicked.
pub fn segmented(ui: &mut egui::Ui, items: &[(&str, &str)], selected: usize, width: f32, height: f32) -> Option<usize> {
    let n = items.len().max(1);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(RADIUS + 2), PAPER_SUNK);
    let w = (rect.width() - 4.0) / n as f32;
    let mut clicked = None;
    for (i, (label, tip)) in items.iter().enumerate() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(2.0 + w * i as f32, 2.0), egui::vec2(w, rect.height() - 4.0));
        let id = ui.scope_id().with(("seg", label, i, rect.min.x as i32, rect.min.y as i32));
        let resp = ui.interact(r, id, egui::Sense::click());
        let on = i == selected;
        if on {
            // The selected item is a raised white chip.
            p.rect_filled(r.translate(egui::vec2(0.0, 1.0)), CornerRadius::same(RADIUS), Color32::from_black_alpha(18));
            p.rect_filled(r, CornerRadius::same(RADIUS), PAPER_RAISED);
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(RADIUS), WIDGET_HOVER);
        }
        let col = if on { ACCENT_TEXT } else if resp.hovered() { INK } else { INK_DIM };
        p.text(r.center(), egui::Align2::CENTER_CENTER, *label, FontId::new(12.5, if on { medium() } else { FontFamily::Proportional }), col);
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(*tip) };
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A grid of choice chips (`cols` per line), one of them selected. Returns the index clicked.
pub fn choice_grid(ui: &mut egui::Ui, items: &[(&str, &str)], selected: usize, cols: usize, height: f32) -> Option<usize> {
    let cols = cols.max(1);
    let gap = 6.0;
    let width = ui.available_width();
    let w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut clicked = None;
    for (line, chunk) in items.chunks(cols).enumerate() {
        let (row, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        for (j, (label, tip)) in chunk.iter().enumerate() {
            let i = line * cols + j;
            let r = egui::Rect::from_min_size(row.min + egui::vec2((w + gap) * j as f32, 0.0), egui::vec2(w, height));
            let resp = ui.interact(r, ui.scope_id().with(("chip", i, row.min.y as i32)), egui::Sense::click());
            let on = i == selected;
            let p = ui.painter();
            let (fill, stroke, text) = if on {
                (ACCENT_SOFT, Stroke::new(1.5, ACCENT), ACCENT_TEXT)
            } else if resp.hovered() {
                (PAPER_RAISED, Stroke::new(1.0, LINE_STRONG), INK)
            } else {
                (PAPER_RAISED, Stroke::new(1.0, LINE), INK_DIM)
            };
            p.rect_filled(r, CornerRadius::same(RADIUS), fill);
            p.rect_stroke(r, CornerRadius::same(RADIUS), stroke, egui::StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, *label, FontId::new(12.5, if on { medium() } else { FontFamily::Proportional }), text);
            let resp = if tip.is_empty() { resp } else { resp.on_hover_text(*tip) };
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
    clicked
}

/// A filled call-to-action button in the accent colour.
pub fn primary_button(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    // In a horizontal layout the text sits in the middle of the button.
    ui.horizontal(|ui| ui.add(
        egui::Button::new(RichText::new(text).color(ON_ACCENT).font(FontId::new(13.0, medium())))
            .min_size(egui::vec2(width, 30.0))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(RADIUS)),
    ))
    .inner
}

/// A quiet outlined button on paper.
pub fn quiet_button(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    ui.horizontal(|ui| ui.add(
        egui::Button::new(RichText::new(text).color(INK).size(12.5))
            .min_size(egui::vec2(width, 28.0))
            .fill(PAPER_RAISED)
            .stroke(Stroke::new(1.0, LINE_STRONG))
            .corner_radius(CornerRadius::same(RADIUS)),
    ))
    .inner
}

/// A quiet hint line under a control.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(INK_MUTED));
}

/// A warning line in terracotta.
pub fn warning(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(TERRACOTTA));
}

/// A card: a raised white sheet with a hairline border.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PAPER_RAISED)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(RADIUS + 2))
        .inner_margin(egui::Margin::same(10))
}

/// A small keyboard-key chip, e.g. for shortcuts.
pub fn key_chip(ui: &mut egui::Ui, key: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(key.to_owned(), FontId::new(11.0, medium()), INK_DIM);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + egui::vec2(10.0, 4.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), PAPER_RAISED);
    ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + egui::vec2(5.0, 2.0), galley, INK_DIM);
    resp
}
