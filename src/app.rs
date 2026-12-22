//! Application state, menus, toolbar and side panels.

use crate::export;
use crate::geom::*;
use crate::model::*;
use crate::theme::{self, *};
use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Key, Layout, Modifiers, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::Arc;

pub const APP_NAME: &str = "MosaicCraft";
const FILE_EXT: &str = "mosaic";

/// The tools of the Design stage (the floating dock at the bottom of the board).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Drag to lay a row of tiles along the stroke.
    Rows,
    /// Place single tiles.
    Tiles,
    GuideLines,
    /// Areas to fill and trim against (shapes).
    Areas,
    Fill,
    /// Rows that echo a selected row's curve (parallel rows).
    Echo,
    Select,
    Hand,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Rows => "Rows",
            Tool::Tiles => "Tiles",
            Tool::GuideLines => "Guide lines",
            Tool::Areas => "Areas",
            Tool::Fill => "Fill",
            Tool::Echo => "Echo rows",
            Tool::Select => "Select",
            Tool::Hand => "Hand",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Tool::Rows => "✎",
            Tool::Tiles => "◆",
            Tool::GuideLines => "〰",
            Tool::Areas => "⬟",
            Tool::Fill => "▦",
            Tool::Echo => "☰",
            Tool::Select => "↖",
            Tool::Hand => "✋",
        }
    }
    pub fn key(self) -> Key {
        match self {
            Tool::Rows => Key::R,
            Tool::Tiles => Key::T,
            Tool::GuideLines => Key::G,
            Tool::Areas => Key::A,
            Tool::Fill => Key::F,
            Tool::Echo => Key::E,
            Tool::Select => Key::S,
            Tool::Hand => Key::H,
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Rows => "Drag across the board to lay a row of tiles along your stroke. Hold Shift to place it exactly where you drag.",
            Tool::Tiles => "Click to place one tile; drag to set its direction. T switches between Rows and Tiles.",
            Tool::GuideLines => "Drag to draw a guide line (Shift: straight). Guide lines never become tiles; fills can follow them.",
            Tool::Areas => "Drag to draw an area to fill and trim against. For a polygon, click its corners and double-click to close.",
            Tool::Fill => "Click inside an area, or on the empty board, to fill it with rows.",
            Tool::Echo => "Click a row to pick it, then add rows that echo its curve on one or both sides.",
            Tool::Select => "Click to select, drag to move, drag the blue points to reshape a row.",
            Tool::Hand => "Drag to move around the board. The mouse wheel zooms.",
        }
    }
    /// Tools that lay new tiles: their colour comes from the Colour section.
    pub fn makes_tiles(self) -> bool {
        matches!(self, Tool::Rows | Tool::Tiles | Tool::Fill | Tool::Echo)
    }
}

pub const DOCK_TOOLS: [Tool; 8] = [Tool::Rows, Tool::Tiles, Tool::GuideLines, Tool::Areas, Tool::Fill, Tool::Echo, Tool::Select, Tool::Hand];

/// The workflow stages, as tabs in the header. The inspector on the left follows the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The reference picture: import, place, adjust.
    Picture,
    /// Laying the tiles.
    Design,
    /// The realistic, lit view.
    Preview,
    /// The tile list for preparing the pieces.
    Tiles,
}

impl Stage {
    pub const ALL: [Stage; 4] = [Stage::Picture, Stage::Design, Stage::Preview, Stage::Tiles];
    pub fn label(self) -> &'static str {
        match self {
            Stage::Picture => "Picture",
            Stage::Design => "Design",
            Stage::Preview => "Preview",
            Stage::Tiles => "Tiles",
        }
    }
    pub fn number(self) -> usize {
        Stage::ALL.iter().position(|s| *s == self).unwrap_or(0) + 1
    }
    pub fn tip(self) -> &'static str {
        match self {
            Stage::Picture => "Import a reference picture, place it on the board and adjust its colours",
            Stage::Design => "Lay rows and tiles, fill areas, select and edit",
            Stage::Preview => "How the finished mosaic will look in light (V)",
            Stage::Tiles => "Every piece grouped by colour and shape, to buy, sort and pre-cut (L)",
        }
    }
    pub fn intro(self) -> &'static str {
        match self {
            Stage::Picture => "Trace over a photo or drawing to keep the proportions of the original. Tiles can take their colours from it.",
            Stage::Design => "",
            Stage::Preview => "The mosaic in light: material, bevelled edges and grout depth. It renders in the background.",
            Stage::Tiles => "Every piece of the design, grouped by colour and shape. Click a shape to see its pieces on the board.",
        }
    }
}

/// How the board is shown: the flat design view or the lit, realistic render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Design,
    Realistic,
}

/// Brushes that work over any tool: drag across tesserae to remove or recolour them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    Erase,
    Paint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragSelect {
    Drag,
    Rectangle,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub rows: Vec<u64>,
    pub tiles: Vec<(u64, usize)>,
    pub shape: Option<u64>,
    pub guide: Option<u64>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.tiles.is_empty() && self.shape.is_none() && self.guide.is_none()
    }
}

/// The tile whose right-click menu is open.
#[derive(Clone, Debug)]
pub struct TileMenu {
    pub row: u64,
    pub tile: usize,
    /// The tiles the menu acts on (row id, tile): the whole selection when the clicked tile is in it.
    pub targets: Vec<(u64, usize)>,
    /// Length of the undo list after this menu's first change: all its colour changes are one step.
    pub undo_mark: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragKind {
    Draw,
    Rect,
    Move,
    Ctrl { row: u64, idx: usize },
    Pan,
}

pub struct NewDocDialog {
    pub name: String,
    pub width_cm: f32,
    pub height_cm: f32,
}

pub struct MosaicApp {
    pub doc: Document,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub autosave_pending: bool,
    pub undo: Vec<Document>,
    pub redo: Vec<Document>,

    pub tool: Tool,
    pub zoom: f32,
    pub pan: Vec2,
    pub need_fit: bool,

    pub params: RowParams,
    pub edit_params: RowParams,
    pub keep_inside_shape: bool,
    /// New rows settle one gap away from the rows beside them (Shift while drawing: off).
    pub hug: bool,
    pub draw_over: bool,
    pub tile_menu: Option<TileMenu>,
    /// Show the colour mixer in the tile menu.
    pub tile_menu_mix: bool,
    pub fill_replace: bool,
    pub color_mode: ColorMode,
    pub current_color: Rgb,
    pub mirror_x: bool,
    pub mirror_y: bool,
    pub shape_kind: ShapeKind,
    pub fill_mode: FillMode,
    pub fill_angle: f32,
    pub fill_rows: usize,
    /// Settings of the edges-first fill ("Follow the picture").
    pub art: crate::artfill::ArtOptions,
    pub gen_count: usize,
    pub gen_side: Side,
    pub select_tiles: bool,
    pub drag_select: DragSelect,
    pub selection: Selection,

    pub stroke: Vec<V2>,
    pub drag: Option<DragKind>,
    pub drag_origin: V2,
    pub drag_last: V2,
    pub poly_pts: Vec<V2>,
    pub last_angle: f32,
    pub rot_ui: f32,
    pub scale_ui: f32,
    pub hover_doc: Option<V2>,

    pub ref_tex: Option<(egui::TextureHandle, [usize; 2])>,
    pub ref_tex_path: String,
    /// The decoded reference picture, so adjusting it does not read the file again.
    pub ref_original: Option<crate::refimage::RefOriginal>,
    /// Pixels of the reference photo, for colours from the photo and the eyedropper.
    pub photo_px: Option<Arc<PhotoPixels>>,
    /// Photo colours snap to the nearest palette colour.
    pub photo_snap: bool,
    /// The next click on the board picks a colour (eyedropper).
    pub picking: bool,
    /// Eraser or paint brush, while active; its size in mm.
    pub brush: Option<Brush>,
    pub brush_mm: f32,
    /// A brush stroke is under way (one undo step for the whole stroke).
    pub brushing: bool,
    pub brush_count: usize,
    /// Dragging on the board moves / resizes the reference photo.
    pub adjust_ref: bool,
    /// While adjusting: (resizing, offset at start, width at start).
    pub ref_drag: Option<(bool, V2, f32)>,
    pub palette_from_photo_n: usize,

    /// The workflow stage shown in the header tabs.
    pub stage: Stage,
    /// Where L returns to from the Tiles stage.
    pub stage_before_tiles: Stage,
    pub show_inspector: bool,
    /// Open the Board section of the inspector on the next frame.
    pub open_board: bool,
    /// The window's size in the last frame, to refit the board when it changes.
    pub last_viewport: Option<Vec2>,
    /// Zoom and pan before the Tiles stage (its wide panel refits the board), restored after it.
    pub view_before_tiles: Option<(f32, Vec2)>,
    pub show_rulers: bool,
    pub show_outlines: bool,
    /// Draw the material patterns (veins, grain, …) on the tiles in the Design view.
    pub show_textures: bool,
    pub show_guides: bool,
    pub show_shapes: bool,
    pub status: Option<(String, f64)>,
    pub last_autosave: f64,
    pub new_dialog: Option<NewDocDialog>,
    pub about_open: bool,
    pub shortcuts_open: bool,
    pub canvas_rect: egui::Rect,
    /// Design view or realistic render.
    pub view_mode: ViewMode,
    /// Picture stage: hide the tiles to see the picture underneath.
    pub hide_tiles: bool,
    /// A new picture was imported: make the palette from its colours when its pixels are loaded.
    pub photo_palette_pending: bool,
    /// Realistic rendering: settings and the cached picture (see `render3d`).
    pub render: crate::render3d::RenderState,
    /// The tile list for preparing pieces (see `tilelist`).
    pub tile_list: crate::tilelist::TileListState,
}

pub fn autosave_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    let dir = PathBuf::from(base).join("MosaicCraft");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("autosave.mosaic"))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Autosave {
    doc: Document,
    file_path: Option<PathBuf>,
}

impl MosaicApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let mut app = MosaicApp {
            doc: Document::default(),
            file_path: None,
            dirty: false,
            autosave_pending: false,
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Rows,
            zoom: 1.0,
            pan: Vec2::ZERO,
            need_fit: true,
            params: RowParams::default(),
            edit_params: RowParams::default(),
            keep_inside_shape: true,
            hug: true,
            draw_over: true,
            tile_menu: None,
            tile_menu_mix: false,
            fill_replace: false,
            color_mode: ColorMode::Manual,
            current_color: Rgb::hex("#3d6b55"),
            mirror_x: false,
            mirror_y: false,
            shape_kind: ShapeKind::Ellipse,
            fill_mode: FillMode::FollowPicture,
            fill_angle: 0.0,
            fill_rows: 0,
            art: Default::default(),
            gen_count: 2,
            gen_side: Side::Both,
            select_tiles: false,
            drag_select: DragSelect::Drag,
            selection: Selection::default(),
            stroke: Vec::new(),
            drag: None,
            drag_origin: V2::default(),
            drag_last: V2::default(),
            poly_pts: Vec::new(),
            last_angle: 0.0,
            rot_ui: 0.0,
            scale_ui: 100.0,
            hover_doc: None,
            ref_tex: None,
            ref_tex_path: String::new(),
            ref_original: None,
            photo_px: None,
            photo_snap: true,
            picking: false,
            brush: None,
            brush_mm: 12.0,
            brushing: false,
            brush_count: 0,
            adjust_ref: false,
            ref_drag: None,
            palette_from_photo_n: 12,
            stage: Stage::Design,
            stage_before_tiles: Stage::Design,
            show_inspector: true,
            open_board: false,
            last_viewport: None,
            view_before_tiles: None,
            show_rulers: true,
            show_outlines: true,
            show_textures: true,
            show_guides: true,
            show_shapes: true,
            status: None,
            last_autosave: 0.0,
            new_dialog: None,
            about_open: false,
            shortcuts_open: false,
            canvas_rect: egui::Rect::NOTHING,
            view_mode: ViewMode::Design,
            hide_tiles: false,
            photo_palette_pending: false,
            render: Default::default(),
            tile_list: Default::default(),
        };
        // Open a file given on the command line (double-click on a .mosaic file), else restore the last session.
        let arg = std::env::args().nth(1);
        let restored = autosave_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Autosave>(&t).ok());
        if arg.as_deref() == Some("--sample") {
            app.load_sample();
        } else if let Some(p) = arg.map(PathBuf::from).filter(|p| p.exists()) {
            app.open_path(p);
        } else if let Some(a) = restored {
            app.doc = a.doc;
            app.file_path = a.file_path;
            app.flash("Restored your last session");
        } else {
            // First start: show what the app can do.
            app.load_sample();
        }
        app.undo.clear();
        app.dirty = false;
        if let Some(c) = app.doc.palette.colors.get(28) {
            app.current_color = *c;
        }
        app
    }

    // ------------------------------------------------------------------
    // Document helpers

    pub fn flash(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), -1.0));
    }

    pub fn push_undo(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
        self.autosave_pending = true;
    }

    pub fn do_undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.doc, d));
            self.after_history();
        }
    }

    pub fn do_redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.doc, d));
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.selection = Selection::default();
        self.dirty = true;
        self.autosave_pending = true;
    }

    /// The topmost shape containing a point.
    pub fn shape_at(&self, p: V2) -> Option<u64> {
        self.doc.shapes.iter().rev().find(|s| point_in_polygon(p, &s.poly)).map(|s| s.id)
    }

    /// Mirror transforms that are active (identity first).
    pub fn mirror_maps(&self) -> Vec<Box<dyn Fn(V2) -> V2>> {
        let cx = self.doc.width_mm * 0.5;
        let cy = self.doc.height_mm * 0.5;
        let mut v: Vec<Box<dyn Fn(V2) -> V2>> = vec![Box::new(|p| p)];
        if self.mirror_x {
            v.push(Box::new(move |p| mirror_x(p, cx)));
        }
        if self.mirror_y {
            v.push(Box::new(move |p| mirror_y(p, cy)));
        }
        if self.mirror_x && self.mirror_y {
            v.push(Box::new(move |p| mirror_y(mirror_x(p, cx), cy)));
        }
        v
    }

    /// The reference photo's pixels and placement, when both are available.
    pub fn photo_pair(&self) -> Option<(Arc<PhotoPixels>, ReferenceImage)> {
        Some((self.doc.photo.clone()?, self.doc.reference.clone()?))
    }

    /// The colour of the photo (or of a tessera) at a board point, as the eyedropper sees it.
    pub fn pick_color_at(&mut self, p: V2, tol: f32, from_photo_only: bool) {
        if !from_photo_only {
            if let Some((ri, ti)) = self.hit_tile(p, tol) {
                let r = &self.doc.rows[ri];
                let c = r.color_of(&r.tesserae[ti]);
                self.current_color = c;
                self.flash(format!("Picked {} from a tessera", c.name()));
                return;
            }
        }
        let Some((px, r)) = self.photo_pair() else {
            self.flash("Nothing to pick here: click a tessera, or import a reference photo first");
            return;
        };
        match px.around(&r, p, (self.params.width * 0.35).max(1.0)) {
            Some(c) => {
                let c = c.plain();
                let snapped = if self.photo_snap && !self.doc.palette.colors.is_empty() { nearest_in_palette(c, &self.doc.palette.colors) } else { c };
                self.current_color = snapped;
                if snapped != c {
                    self.flash(format!("Photo colour {} → closest palette colour {}", c.to_hex(), snapped.name()));
                } else {
                    self.flash(format!("Picked {} from the photo", c.to_hex()));
                }
            }
            None => self.flash("That point is outside the reference photo"),
        }
    }

    /// Replace the palette with the main colours of the reference photo.
    pub fn palette_from_photo(&mut self) {
        self.set_palette_from_photo(self.palette_from_photo_n, true);
    }

    /// Make the palette from `n` main colours of the picture (`undo`: as its own undo step).
    pub fn set_palette_from_photo(&mut self, n: usize, undo: bool) {
        let Some((px, r)) = self.photo_pair() else {
            self.flash("Import a reference photo first");
            return;
        };
        let board = Bounds { min: v2(0.0, 0.0), max: v2(self.doc.width_mm, self.doc.height_mm) };
        let mut cols: Vec<Rgb> = px.main_colors(&r, board, n.clamp(2, 64)).into_iter().map(Rgb::plain).collect();
        if cols.is_empty() {
            self.flash("The photo does not cover the board");
            return;
        }
        if undo {
            self.push_undo();
        }
        // Where the picture looks like gold, silver or mirror, that tile joins the palette, next to
        // the real colour. Automatic filling leaves it out; it is there to be placed by hand.
        let special = finishes_like(&cols);
        let names: String = special.iter().map(|f| format!(" + {}", f.label())).collect();
        self.flash(format!("Palette made from the picture: {} colours{names}", cols.len()));
        self.current_color = cols[0];
        cols.extend(special.into_iter().map(Finish::color));
        self.doc.palette = Palette::new("From picture", cols);
    }

    /// Lay the reference photo over the whole board (keeping its proportions).
    pub fn fit_reference(&mut self) {
        let Some((w, h)) = self.doc.photo.as_ref().map(|p| (p.w, p.h)) else { return };
        let (dw, dh) = (self.doc.width_mm, self.doc.height_mm);
        if let Some(r) = &mut self.doc.reference {
            let aspect = h as f32 / w.max(1) as f32;
            let width_mm = if dw * aspect <= dh { dw } else { dh / aspect };
            r.width_mm = width_mm;
            r.offset = v2((dw - width_mm) * 0.5, (dh - width_mm * aspect) * 0.5);
        }
    }

    /// Make the board exactly the size of the reference picture as it lies now; everything on
    /// the board moves with it, so tiles, areas and guide lines stay over the same part of the picture.
    pub fn fit_board_to_reference(&mut self) {
        let Some((w, h)) = self.doc.photo.as_ref().map(|p| (p.w, p.h)) else {
            self.flash("The picture is still loading");
            return;
        };
        let Some((width_mm, offset)) = self.doc.reference.as_ref().map(|r| (r.width_mm, r.offset)) else { return };
        let (bw, bh) = (width_mm, width_mm * h as f32 / w.max(1) as f32);
        if bw < 10.0 || bh < 10.0 {
            self.flash("The picture is too small for a board");
            return;
        }
        self.push_undo();
        let d = v2(0.0, 0.0) - offset;
        let mv = |p: &mut V2| *p = *p + d;
        for row in &mut self.doc.rows {
            row.ctrl.iter_mut().for_each(mv);
            for t in &mut row.tesserae {
                t.poly.iter_mut().for_each(mv);
            }
        }
        for s in &mut self.doc.shapes {
            s.poly.iter_mut().for_each(mv);
        }
        for g in &mut self.doc.guides {
            g.pts.iter_mut().for_each(mv);
        }
        if let Some(r) = &mut self.doc.reference {
            r.offset = v2(0.0, 0.0);
        }
        self.doc.width_mm = bw;
        self.doc.height_mm = bh;
        self.dirty = true;
        self.need_fit = true;
        self.flash(format!("Board fitted to the picture: {:.1} × {:.1} cm", bw / 10.0, bh / 10.0));
    }

    /// Add a row (and its mirror images). Returns the ids that were created.
    pub fn add_row_mirrored(&mut self, kind: RowKind, ctrl: Vec<V2>, closed: bool, params: RowParams, clip_to_shape: bool, carve: bool) -> Vec<u64> {
        let maps = self.mirror_maps();
        let mut ids = Vec::new();
        let photo = self.photo_pair();
        for m in maps {
            let c: Vec<V2> = ctrl.iter().map(|p| m(*p)).collect();
            // A mirror image swaps left and right, so the straight edge changes side too.
            let (o, a, b) = (m(v2(0.0, 0.0)), m(v2(1.0, 0.0)), m(v2(0.0, 1.0)));
            let mut params = params.clone();
            if (a - o).cross(b - o) < 0.0 {
                params.anchor = -params.anchor;
            }
            let clip = if clip_to_shape && !c.is_empty() { self.shape_at(c[0]) } else { None };
            let palette = self.doc.palette.colors.clone();
            let src = ColorSource {
                mode: self.color_mode,
                base: self.current_color,
                palette: &palette,
                photo: photo.as_ref().map(|(p, r)| (&**p, r)),
                snap: self.photo_snap,
            };
            let id = self.doc.add_row(kind, c, closed, params.clone(), clip, &src);
            if id != 0 {
                if carve {
                    self.doc.carve_around(id);
                }
                ids.push(id);
            }
        }
        ids
    }

    pub fn fit_view(&mut self) {
        let r = self.canvas_rect;
        if !r.is_positive() {
            self.need_fit = true;
            return;
        }
        let z = ((r.width() - 60.0) / self.doc.width_mm).min((r.height() - 60.0) / self.doc.height_mm).max(0.01);
        self.zoom = z;
        self.pan = egui::vec2(
            (r.width() - self.doc.width_mm * z) * 0.5,
            (r.height() - self.doc.height_mm * z) * 0.5,
        );
        self.need_fit = false;
    }

    /// Zoom where 100 % shows the mosaic at real size on a 96 DPI screen.
    pub fn zoom_percent(&self) -> f32 {
        self.zoom / (96.0 / 25.4) * 100.0
    }

    pub fn zoom_about(&mut self, factor: f32, screen_pt: egui::Pos2) {
        let old = self.zoom;
        let new = (old * factor).clamp(0.05, 200.0);
        let origin = self.canvas_rect.min + self.pan;
        let doc_pt = (screen_pt - origin) / old;
        self.zoom = new;
        self.pan = screen_pt - self.canvas_rect.min - doc_pt * new;
    }

    // ------------------------------------------------------------------
    // Files

    pub fn new_document(&mut self, name: String, w_cm: f32, h_cm: f32) {
        self.push_undo();
        let palette = self.doc.palette.clone();
        self.doc = Document { name, width_mm: w_cm * 10.0, height_mm: h_cm * 10.0, palette, ..Default::default() };
        self.file_path = None;
        self.selection = Selection::default();
        self.ref_tex = None;
        self.ref_tex_path.clear();
        self.dirty = false;
        self.need_fit = true;
    }

    pub fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Mosaic", &[FILE_EXT]).set_title("Open mosaic").pick_file() {
            self.open_path(p);
        }
    }

    pub fn open_path(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Document>(&t).map_err(|e| e.to_string())) {
            Ok(d) => {
                if !self.doc.rows.is_empty() {
                    self.undo.push(self.doc.clone());
                }
                self.doc = d;
                self.file_path = Some(p.clone());
                self.dirty = false;
                self.selection = Selection::default();
                self.ref_tex = None;
                self.ref_tex_path.clear();
                self.need_fit = true;
                self.flash(format!("Opened {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
            }
            Err(e) => self.flash(format!("Could not open that file: {e}")),
        }
    }

    pub fn save(&mut self, save_as: bool) {
        let path = if save_as || self.file_path.is_none() {
            rfd::FileDialog::new()
                .add_filter("Mosaic", &[FILE_EXT])
                .set_file_name(format!("{}.{FILE_EXT}", self.doc.name))
                .set_title("Save mosaic")
                .save_file()
        } else {
            self.file_path.clone()
        };
        let Some(path) = path else { return };
        match serde_json::to_string(&self.doc).map_err(|e| e.to_string()).and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string())) {
            Ok(()) => {
                if let Some(stem) = path.file_stem() {
                    self.doc.name = stem.to_string_lossy().to_string();
                }
                self.file_path = Some(path);
                self.dirty = false;
                self.flash("Saved");
            }
            Err(e) => self.flash(format!("Could not save: {e}")),
        }
    }

    pub fn autosave(&mut self) {
        if let Some(p) = autosave_path() {
            let a = Autosave { doc: self.doc.clone(), file_path: self.file_path.clone() };
            if let Ok(s) = serde_json::to_string(&a) {
                let _ = std::fs::write(p, s);
            }
        }
        self.autosave_pending = false;
    }

    pub fn import_reference(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Pictures", &["png", "jpg", "jpeg"])
            .set_title("Import reference image")
            .pick_file()
        {
            match image::image_dimensions(&p) {
                Ok((w, h)) => {
                    self.push_undo();
                    let dw = self.doc.width_mm;
                    let dh = self.doc.height_mm;
                    let aspect = h as f32 / w.max(1) as f32;
                    let width_mm = if dw * aspect <= dh { dw } else { dh / aspect };
                    self.doc.reference = Some(ReferenceImage {
                        path: p.to_string_lossy().to_string(),
                        opacity: 0.5,
                        offset: v2((dw - width_mm) * 0.5, (dh - width_mm * aspect) * 0.5),
                        width_mm,
                        visible: true,
                        on_top: false,
                        adjust: Default::default(),
                    });
                    self.ref_tex = None;
                    self.ref_tex_path.clear();
                    // The file may have changed on disk since it was last read.
                    self.ref_original = None;
                    // Once the pixels are loaded, the palette becomes the picture's main colours.
                    self.photo_palette_pending = true;
                }
                Err(e) => self.flash(format!("Could not read that picture: {e}")),
            }
        }
    }

    pub fn ensure_ref_texture(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.doc.reference else {
            self.ref_tex = None;
            self.ref_tex_path.clear();
            self.photo_px = None;
            self.doc.photo = None;
            self.adjust_ref = false;
            return;
        };
        let key = crate::refimage::cache_key(r);
        let adjust = r.adjust.clone();
        // While a slider is held, a smaller copy is processed; the full picture follows on release.
        let pointer_down = ctx.input(|i| i.pointer.primary_down());
        let preview_key = format!("{key}#preview");
        if self.ref_tex_path == key || (pointer_down && self.ref_tex_path == preview_key) {
            // Undo/redo and opening files replace the document: hand it the pixels again.
            if self.doc.photo.is_none() {
                self.doc.photo = self.photo_px.clone();
            }
            return;
        }
        self.ref_tex_path = key;
        let mut path = PathBuf::from(&r.path);
        // The picture may have moved together with the .mosaic file: look next to it.
        if !path.exists() {
            if let (Some(dir), Some(name)) = (self.file_path.as_ref().and_then(|f| f.parent()), path.file_name()) {
                let near = dir.join(name);
                if near.exists() {
                    path = near;
                }
            }
        }
        let path_str = path.to_string_lossy().to_string();
        let cached = self.ref_original.as_ref().filter(|o| o.path == path_str).cloned();
        let preview = pointer_down && cached.is_some();
        let original = match cached {
            Some(o) => Ok(o),
            None => crate::refimage::RefOriginal::load(&path),
        };
        match original {
            Ok(orig) => {
                self.ref_original = Some(orig.clone());
                if preview {
                    self.ref_tex_path.push_str("#preview");
                }
                // The cached original is already at most 4096 px (the texture limit).
                let src = if preview { &orig.preview } else { &orig.full };
                let img = crate::refimage::process(src, &adjust);
                let size = [img.width() as usize, img.height() as usize];
                let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                match &mut self.ref_tex {
                    Some((tex, sz)) => {
                        tex.set(ci, egui::TextureOptions::LINEAR);
                        *sz = size;
                    }
                    None => self.ref_tex = Some((ctx.load_texture("reference", ci, egui::TextureOptions::LINEAR), size)),
                }
                // A smaller copy is plenty for reading tessera colours.
                let small = crate::refimage::downscale(img, 1600);
                let rgb: Vec<u8> = small.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
                let px = Arc::new(PhotoPixels { w: small.width(), h: small.height(), rgb });
                self.photo_px = Some(px.clone());
                self.doc.photo = Some(px);
                let found = path.to_string_lossy().to_string();
                if let Some(r) = &mut self.doc.reference {
                    if r.path != found {
                        r.path = found;
                        self.ref_tex_path = crate::refimage::cache_key(r);
                    }
                }
            }
            Err(_) => {
                self.ref_tex = None;
                self.photo_px = None;
                self.doc.photo = None;
                self.flash("The reference picture could not be loaded (was it moved?)");
            }
        }
    }

    pub fn export_png(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("PNG picture", &["png"]).set_file_name(format!("{}.png", self.doc.name)).save_file() else {
            return;
        };
        let img = export::render_png(&self.doc, self.doc.dpi, self.show_outlines);
        match img.save(&p) {
            Ok(()) => self.flash(format!("Exported {} × {} px", img.width(), img.height())),
            Err(e) => self.flash(format!("Export failed: {e}")),
        }
    }

    pub fn export_svg(&mut self, outlines_only: bool) {
        let name = if outlines_only { format!("{} cartoon.svg", self.doc.name) } else { format!("{}.svg", self.doc.name) };
        let Some(p) = rfd::FileDialog::new().add_filter("SVG drawing", &["svg"]).set_file_name(name).save_file() else {
            return;
        };
        match std::fs::write(&p, export::render_svg(&self.doc, outlines_only)) {
            Ok(()) => self.flash("Exported SVG"),
            Err(e) => self.flash(format!("Export failed: {e}")),
        }
    }

    // ------------------------------------------------------------------
    // Selection operations

    pub fn selection_bounds(&self) -> Option<Bounds> {
        let mut pts = Vec::new();
        for id in &self.selection.rows {
            if let Some(i) = self.doc.row_index(*id) {
                let b = self.doc.rows[i].bounds();
                pts.push(b.min);
                pts.push(b.max);
            }
        }
        for (id, ti) in &self.selection.tiles {
            if let Some(i) = self.doc.row_index(*id) {
                if let Some(t) = self.doc.rows[i].tesserae.get(*ti) {
                    pts.extend_from_slice(&t.poly);
                }
            }
        }
        if let Some(s) = self.selection.shape.and_then(|id| self.doc.shape(id)) {
            pts.extend_from_slice(&s.poly);
        }
        if let Some(g) = self.selection.guide.and_then(|id| self.doc.guides.iter().find(|g| g.id == id)) {
            pts.extend_from_slice(&g.pts);
        }
        if pts.is_empty() { None } else { Some(Bounds::of(&pts)) }
    }

    /// Apply a point transform to everything selected.
    /// Remove every tile from the board (one undo step); picture, areas and guides stay.
    pub fn reset_tiles(&mut self) {
        if self.doc.rows.is_empty() {
            return;
        }
        self.push_undo();
        let n = self.doc.tessera_count();
        self.doc.rows.clear();
        self.selection = Selection::default();
        self.dirty = true;
        self.autosave_pending = true;
        self.flash(format!("Removed {n} tiles · Ctrl+Z brings them back"));
    }

    /// After the selection was moved: no moved piece may overlap another one.
    pub fn settle_selection(&mut self) {
        for id in self.selection.rows.clone() {
            self.doc.settle_row(id, self.draw_over);
        }
        self.selection.rows.retain(|id| self.doc.row_index(*id).is_some());
        let tiles = self.selection.tiles.clone();
        if !tiles.is_empty() && !self.doc.settle_tiles(&tiles) {
            self.selection.tiles.clear();
        }
    }

    pub fn transform_selection(&mut self, f: &dyn Fn(V2) -> V2, scale: f32) {
        for id in self.selection.rows.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let r = &mut self.doc.rows[i];
                r.transform(f);
                if (scale - 1.0).abs() > 1e-6 {
                    r.params.length *= scale;
                    r.params.width *= scale;
                    r.params.gap *= scale;
                    r.params.length_min *= scale;
                    r.params.length_max *= scale;
                    r.params.width_min *= scale;
                    r.params.width_max *= scale;
                }
            }
        }
        for (id, ti) in self.selection.tiles.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let r = &mut self.doc.rows[i];
                if let Some(t) = r.tesserae.get_mut(ti) {
                    for p in &mut t.poly {
                        *p = f(*p);
                    }
                    r.baked = true;
                }
            }
        }
        if let Some(sid) = self.selection.shape {
            if let Some(s) = self.doc.shapes.iter_mut().find(|s| s.id == sid) {
                for p in &mut s.poly {
                    *p = f(*p);
                }
            }
        }
        if let Some(gid) = self.selection.guide {
            if let Some(g) = self.doc.guides.iter_mut().find(|g| g.id == gid) {
                for p in &mut g.pts {
                    *p = f(*p);
                }
            }
        }
    }

    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.push_undo();
        let rows = self.selection.rows.clone();
        self.doc.rows.retain(|r| !rows.contains(&r.id));
        let mut tiles = self.selection.tiles.clone();
        tiles.sort_by(|a, b| b.1.cmp(&a.1));
        for (id, ti) in tiles {
            if let Some(i) = self.doc.row_index(id) {
                let r = &mut self.doc.rows[i];
                if ti < r.tesserae.len() {
                    r.tesserae.remove(ti);
                    r.baked = true;
                }
            }
        }
        if let Some(sid) = self.selection.shape {
            self.doc.shapes.retain(|s| s.id != sid);
            for r in &mut self.doc.rows {
                if r.clip == Some(sid) {
                    r.clip = None;
                }
            }
        }
        if let Some(gid) = self.selection.guide {
            self.doc.guides.retain(|g| g.id != gid);
        }
        self.doc.rows.retain(|r| !r.tesserae.is_empty());
        self.selection = Selection::default();
    }

    pub fn duplicate_selection(&mut self) {
        if self.selection.rows.is_empty() && self.selection.tiles.is_empty() {
            return;
        }
        self.push_undo();
        let off = v2(10.0, 10.0);
        let mut new_rows = Vec::new();
        for id in self.selection.rows.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let mut r = self.doc.rows[i].clone();
                r.id = self.doc.new_id();
                r.transform(&|p| p + off);
                r.clip = None;
                r.baked = true;
                new_rows.push(r.id);
                self.doc.rows.push(r);
            }
        }
        // Single tesserae become their own one-piece rows.
        for (id, ti) in self.selection.tiles.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let src = &self.doc.rows[i];
                if let Some(t) = src.tesserae.get(ti) {
                    let color = src.color_of(t);
                    let poly: Vec<V2> = t.poly.iter().map(|p| *p + off).collect();
                    let c = centroid(&poly);
                    let params = src.params.clone();
                    let nid = self.doc.new_id();
                    self.doc.rows.push(Row {
                        id: nid,
                        kind: RowKind::Single,
                        ctrl: vec![c, c + v2(1.0, 0.0)],
                        closed: false,
                        params,
                        seed: nid,
                        colors: vec![color],
                        base_color: color,
                        tesserae: vec![Tessera { poly, slot: 0 }],
                        clip: None,
                        baked: true,
                        photo_snap: None,
                    });
                    new_rows.push(nid);
                }
            }
        }
        self.selection = Selection { rows: new_rows, ..Default::default() };
    }

    pub fn recolor_selection(&mut self, mode: ColorMode) {
        if self.selection.rows.is_empty() && self.selection.tiles.is_empty() {
            self.flash("Select tesserae or rows first");
            return;
        }
        if mode == ColorMode::Photo && self.photo_pair().is_none() {
            self.flash("Import a reference picture first (Picture stage)");
            return;
        }
        self.push_undo();
        let palette = self.doc.palette.colors.clone();
        let photo = self.photo_pair();
        let photo_ref = photo.as_ref().map(|(p, r)| (&**p, r));
        let snap = self.photo_snap;
        let mut rng = Rng::new(self.doc.next_id.wrapping_mul(31) ^ self.undo.len() as u64);
        for id in self.selection.rows.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let r = &mut self.doc.rows[i];
                if mode != ColorMode::Shades {
                    r.base_color = self.current_color;
                }
                r.photo_snap = if mode == ColorMode::Photo { Some(snap) } else { None };
                let max_slot = r.tesserae.iter().map(|t| t.slot + 1).max().unwrap_or(0);
                if r.colors.len() < max_slot {
                    let b = r.base_color;
                    r.colors.resize(max_slot, b);
                }
                for slot in 0..r.colors.len() {
                    let poly = r.tesserae.iter().find(|t| t.slot == slot).map(|t| t.poly.as_slice());
                    let base = if mode == ColorMode::Shades { r.colors[slot] } else { self.current_color };
                    let s2 = ColorSource { mode, base, palette: &palette, photo: photo_ref, snap };
                    r.colors[slot] = s2.pick_for(&mut rng, poly);
                }
            }
        }
        for (id, ti) in self.selection.tiles.clone() {
            if let Some(i) = self.doc.row_index(id) {
                let r = &mut self.doc.rows[i];
                if let Some((slot, poly)) = r.tesserae.get(ti).map(|t| (t.slot, t.poly.clone())) {
                    while r.colors.len() <= slot {
                        let b = r.base_color;
                        r.colors.push(b);
                    }
                    // A hand-picked colour must survive the row being laid again.
                    if mode != ColorMode::Photo {
                        r.photo_snap = None;
                    }
                    let base = if mode == ColorMode::Shades { r.colors[slot] } else { self.current_color };
                    let s2 = ColorSource { mode, base, palette: &palette, photo: photo_ref, snap };
                    r.colors[slot] = s2.pick_for(&mut rng, Some(&poly));
                }
            }
        }
    }

    pub fn select_all(&mut self) {
        self.selection = Selection { rows: self.doc.rows.iter().map(|r| r.id).collect(), ..Default::default() };
        self.select_tiles = false;
    }

    pub fn on_selection_changed(&mut self) {
        self.rot_ui = 0.0;
        self.scale_ui = 100.0;
        if let Some(r) = self.selection.rows.first().and_then(|id| self.doc.row_index(*id)) {
            self.edit_params = self.doc.rows[r].params.clone();
        } else if let Some(r) = self.selection.tiles.first().and_then(|(id, _)| self.doc.row_index(*id)) {
            self.edit_params = self.doc.rows[r].params.clone();
        }
    }

    pub fn apply_dims_to_selection(&mut self) {
        let ids: Vec<u64> = if !self.selection.rows.is_empty() {
            self.selection.rows.clone()
        } else {
            let mut v: Vec<u64> = self.selection.tiles.iter().map(|t| t.0).collect();
            v.dedup();
            v
        };
        if ids.is_empty() {
            return;
        }
        self.push_undo();
        for id in &ids {
            if let Some(i) = self.doc.row_index(*id) {
                let keep = (self.doc.rows[i].params.taper_start, self.doc.rows[i].params.taper_end);
                let mut p = self.edit_params.clone();
                p.taper_start = keep.0;
                p.taper_end = keep.1;
                self.doc.rows[i].params = p;
                self.doc.regenerate(i, None);
            }
        }
        for id in &ids {
            self.doc.settle_row(*id, self.draw_over);
        }
        self.doc.rows.retain(|r| !r.tesserae.is_empty());
        self.selection.tiles.clear();
        self.selection.rows = ids.into_iter().filter(|id| self.doc.row_index(*id).is_some()).collect();
    }

    pub fn reset_selection_tiles(&mut self) {
        let mut ids: Vec<u64> = self.selection.rows.clone();
        ids.extend(self.selection.tiles.iter().map(|t| t.0));
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        self.push_undo();
        for id in &ids {
            if let Some(i) = self.doc.row_index(*id) {
                self.doc.regenerate(i, None);
            }
        }
        for id in &ids {
            self.doc.settle_row(*id, self.draw_over);
        }
        self.selection.rows.retain(|id| self.doc.row_index(*id).is_some());
        self.selection.tiles.clear();
        self.rot_ui = 0.0;
        self.scale_ui = 100.0;
    }

    pub fn generate_parallel(&mut self) {
        let ids = self.selection.rows.clone();
        if ids.is_empty() {
            self.flash("Select a row first (click one with the Echo rows or Select tool)");
            return;
        }
        self.push_undo();
        let mut created = Vec::new();
        for id in ids {
            let Some(i) = self.doc.row_index(id) else { continue };
            let row = self.doc.rows[i].clone();
            if row.kind == RowKind::Cut {
                continue;
            }
            let path = row.path();
            let limit = row.clip.and_then(|c| self.doc.shape(c).map(|s| s.poly.clone()));
            let paths = parallel_paths(&path, row.closed, &row.params, self.gen_count, self.gen_side, limit.as_deref());
            let palette = self.doc.palette.colors.clone();
            let photo = self.photo_pair();
            for (p, closed) in paths {
                // Rows coloured from the photo keep doing so.
                let mode = if row.photo_snap.is_some() && photo.is_some() { ColorMode::Photo } else { self.color_mode };
                let base = if mode == ColorMode::Manual { row.base_color } else { self.current_color };
                let src = ColorSource {
                    mode,
                    base,
                    palette: &palette,
                    photo: photo.as_ref().map(|(p, r)| (&**p, r)),
                    snap: row.photo_snap.unwrap_or(self.photo_snap),
                };
                let mut params = row.params.clone();
                params.taper_start = false;
                params.taper_end = false;
                let nid = self.doc.add_row(RowKind::Polyline, p, closed, params, row.clip, &src);
                if nid != 0 {
                    created.push(nid);
                }
            }
        }
        self.flash(format!("Generated {} rows", created.len()));
        self.selection = Selection { rows: created, ..Default::default() };
    }

    pub fn fill_at(&mut self, p: V2) {
        let shape_id = self.shape_at(p);
        let (poly, clip) = match shape_id {
            Some(id) => (self.doc.shape(id).unwrap().poly.clone(), id),
            None => {
                if !(p.x >= 0.0 && p.y >= 0.0 && p.x <= self.doc.width_mm && p.y <= self.doc.height_mm) {
                    return;
                }
                (self.doc.board_poly(), u64::MAX)
            }
        };
        if self.fill_mode == FillMode::FollowPicture {
            self.art_fill_at(&poly, clip);
            return;
        }
        let max_rows = if self.fill_rows == 0 { 400 } else { self.fill_rows };
        let paths = match self.fill_mode {
            FillMode::FollowPicture => unreachable!(),
            FillMode::Contour => contour_paths(&poly, &self.params, max_rows),
            FillMode::Linear => linear_paths(&poly, &self.params, self.fill_angle),
            FillMode::FollowGuide => {
                let guide = self
                    .selection
                    .guide
                    .and_then(|g| self.doc.guides.iter().find(|x| x.id == g))
                    .or_else(|| {
                        // The guide closest to where the user clicked.
                        self.doc.guides.iter().min_by(|a, b| {
                            dist_point_polyline(p, &a.pts, false).partial_cmp(&dist_point_polyline(p, &b.pts, false)).unwrap()
                        })
                    })
                    .map(|g| g.pts.clone());
                match guide {
                    Some(g) => guide_paths(&poly, &g, &self.params),
                    None => {
                        self.flash("Draw a guide line first (Guide lines tool)");
                        return;
                    }
                }
            }
        };
        if paths.is_empty() {
            self.flash("That area is too small for these tesserae");
            return;
        }
        self.push_undo();
        if self.fill_replace {
            self.doc.clear_inside(&poly);
        }
        let palette = self.doc.palette.colors.clone();
        let photo = self.photo_pair();
        let src = ColorSource {
            mode: self.color_mode,
            base: self.current_color,
            palette: &palette,
            photo: photo.as_ref().map(|(p, r)| (&**p, r)),
            snap: self.photo_snap,
        };
        let mut params = self.params.clone();
        params.taper_start = false;
        params.taper_end = false;
        let mut n = 0;
        for (path, closed) in paths {
            if self.doc.add_row(RowKind::Polyline, path, closed, params.clone(), Some(clip), &src) != 0 {
                n += 1;
            }
        }
        self.flash(format!("Filled with {n} rows"));
    }

    /// The edges-first fill of an area from the reference photo.
    fn art_fill_at(&mut self, poly: &[V2], clip: u64) {
        let Some((px, reference)) = self.photo_pair() else {
            self.flash("Import a reference picture first (stage 1, Picture)");
            return;
        };
        self.push_undo();
        if self.fill_replace {
            self.doc.clear_inside(poly);
        }
        let palette = self.doc.palette.colors.clone();
        let src = ColorSource {
            mode: self.color_mode,
            base: self.current_color,
            palette: &palette,
            photo: Some((&*px, &reference)),
            snap: self.photo_snap,
        };
        let params = self.params.clone();
        let opts = self.art.clone();
        let rep = self.doc.art_fill(poly, clip, &params, &opts, &src, &px, &reference);
        if rep.tiles == 0 {
            self.flash("Nothing could be laid there with these tesserae");
            return;
        }
        self.flash(format!(
            "Laid {} tesserae in {} rows and {} cut pieces ({:.1} s)",
            rep.tiles - rep.cut_pieces,
            rep.rows,
            rep.cut_pieces,
            rep.millis as f32 / 1000.0
        ));
    }

    /// Fill the gaps between the tesserae on the board with pieces cut to fit.
    pub fn fill_gaps_board(&mut self) {
        let (poly, clip) = (self.doc.board_poly(), u64::MAX);
        self.push_undo();
        let palette = self.doc.palette.colors.clone();
        let photo = self.photo_pair();
        let src = ColorSource {
            mode: self.color_mode,
            base: self.current_color,
            palette: &palette,
            photo: photo.as_ref().map(|(p, r)| (&**p, r)),
            snap: self.photo_snap,
        };
        let params = self.params.clone();
        let n = self.doc.fill_gaps(&poly, Some(clip), &params, &src);
        if n == 0 {
            self.undo.pop();
        }
        self.flash(format!("Filled the gaps with {n} cut pieces"));
    }

    /// A small example: a leaf with a vein, filled along its outline, some curling tendrils and a background.
    pub fn load_sample(&mut self) {
        self.push_undo();
        let palette = palette_presets().remove(0);
        let mut doc = Document { name: "Sample leaf".into(), width_mm: 600.0, height_mm: 400.0, palette, ..Default::default() };
        let pal = doc.palette.colors.clone();
        let src = |mode: ColorMode, hex: &str| (mode, Rgb::hex(hex));

        // Leaf outline.
        let (cx, cy, len, wid) = (300.0f32, 200.0f32, 380.0f32, 170.0f32);
        let tilt = -0.18f32;
        let mut leaf = Vec::new();
        let n = 48;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = -len / 2.0 + t * len;
            let y = -(wid / 2.0) * (std::f32::consts::PI * t).sin() * (1.0 - 0.35 * t);
            leaf.push(v2(x, y));
        }
        for i in (1..n).rev() {
            let t = i as f32 / n as f32;
            let x = -len / 2.0 + t * len;
            let y = (wid / 2.0) * (std::f32::consts::PI * t).sin() * (1.0 - 0.15 * t) * 0.85;
            leaf.push(v2(x, y));
        }
        let leaf: Vec<V2> = leaf.iter().map(|p| v2(cx, cy) + p.rotate(tilt)).collect();
        let leaf_id = doc.new_id();
        doc.shapes.push(Shape { id: leaf_id, kind: ShapeKind::Freehand, poly: leaf.clone() });

        let base = RowParams { length: 14.0, width: 11.0, gap: 1.6, length_min: 10.0, length_max: 18.0, width_min: 8.0, width_max: 13.0, irregularity: 0.3, ..Default::default() };

        // Vein: a pointed row through the middle of the leaf.
        let vein: Vec<V2> = (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                let x = -len / 2.0 + 8.0 + t * (len - 30.0);
                let y = -10.0 * (std::f32::consts::PI * t).sin();
                v2(cx, cy) + v2(x, y).rotate(tilt)
            })
            .collect();
        let (m, c) = src(ColorMode::Shades, "#d4efe2");
        let vp = RowParams { width: 8.0, taper_start: true, taper_end: true, ..base.clone() };
        doc.add_row(RowKind::Stroke, vein.clone(), false, vp, Some(leaf_id), &ColorSource { mode: m, base: c, palette: &pal, ..Default::default() });

        // Leaf body: rows parallel to the outline, in green shades.
        let (m, c) = src(ColorMode::Shades, "#3e6b55");
        for (i, (path, closed)) in contour_paths(&leaf, &base, 12).into_iter().enumerate() {
            let shade = if i % 2 == 0 { c } else { Rgb::hex("#5f8f7e") };
            doc.add_row(RowKind::Polyline, path, closed, base.clone(), Some(leaf_id), &ColorSource { mode: m, base: shade, palette: &pal, ..Default::default() });
        }

        // Tendrils with pointed ends.
        let (m, c) = src(ColorMode::Shades, "#6b4033");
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
            doc.add_row(RowKind::Stroke, pts, false, tp.clone(), None, &ColorSource { mode: m, base: c, palette: &pal, ..Default::default() });
        }

        // A frame: rows in warm sand shades following the edge of the board.
        let (m, c) = src(ColorMode::Shades, "#d7bd8f");
        let bp = RowParams { length: 16.0, width: 14.0, length_min: 12.0, length_max: 20.0, width_min: 10.0, width_max: 16.0, ..base.clone() };
        let board = doc.board_poly();
        for (path, closed) in contour_paths(&board, &bp, 3) {
            doc.add_row(RowKind::Polyline, path, closed, bp.clone(), Some(u64::MAX), &ColorSource { mode: m, base: c, palette: &pal, ..Default::default() });
        }
        self.doc = doc;
        self.file_path = None;
        self.selection = Selection::default();
        self.ref_tex = None;
        self.ref_tex_path.clear();
        self.need_fit = true;
        self.flash(format!("Sample mosaic with {} tesserae", self.doc.tessera_count()));
    }

    // ------------------------------------------------------------------
    // UI

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let cmd = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let cmd_shift = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, k));
        if cmd_shift(Key::Z) || cmd(Key::Y) {
            self.do_redo();
        }
        if cmd(Key::Z) {
            self.do_undo();
        }
        if cmd_shift(Key::S) {
            self.save(true);
        }
        if cmd(Key::S) {
            self.save(false);
        }
        if cmd(Key::O) {
            self.open_dialog();
        }
        if cmd(Key::N) {
            self.new_doc_dialog();
        }
        if cmd(Key::D) {
            self.duplicate_selection();
        }
        if cmd(Key::E) {
            self.export_png();
        }
        if !typing && cmd(Key::A) {
            self.select_all();
            self.set_tool(Tool::Select);
        }
        if cmd(Key::Num0) {
            self.fit_view();
        }
        if typing {
            return;
        }
        let (del, esc, enter, plus, minus) = ctx.input(|i| {
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                i.key_pressed(Key::Minus),
            )
        });
        if del {
            self.delete_selection();
        }
        if esc {
            if self.picking || self.adjust_ref || self.brush.is_some() {
                self.brush = None;
                self.brushing = false;
                self.picking = false;
                self.adjust_ref = false;
                self.ref_drag = None;
            } else {
                self.poly_pts.clear();
                self.stroke.clear();
                self.drag = None;
                self.selection = Selection::default();
            }
        }
        if enter && self.poly_pts.len() >= 3 {
            self.finish_polygon();
        }
        let center = self.canvas_rect.center();
        if plus {
            self.zoom_about(1.25, center);
        }
        if minus {
            self.zoom_about(0.8, center);
        }
        let no_mods = ctx.input(|i| i.modifiers.is_none());
        if no_mods {
            let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
            for t in DOCK_TOOLS {
                if pressed(t.key()) {
                    // T switches between single tiles and rows.
                    if t == Tool::Tiles && self.tool == Tool::Tiles && self.stage == Stage::Design && self.brush.is_none() {
                        self.set_tool(Tool::Rows);
                    } else {
                        self.set_tool(t);
                    }
                }
            }
            // D still means "draw".
            if pressed(Key::D) {
                self.set_tool(Tool::Rows);
            }
            if pressed(Key::I) {
                self.picking = !self.picking;
            }
            if pressed(Key::V) {
                self.toggle_view_mode();
            }
            if pressed(Key::L) {
                self.toggle_tiles_stage();
            }
            if pressed(Key::X) {
                self.toggle_brush(Brush::Erase);
            }
            if pressed(Key::B) {
                self.toggle_brush(Brush::Paint);
            }
            // [ and ] change the brush size.
            let (bs, bl) = (pressed(Key::OpenBracket), pressed(Key::CloseBracket));
            if self.brush.is_some() && (bs || bl) {
                self.brush_mm = (self.brush_mm * if bl { 1.25 } else { 0.8 }).clamp(2.0, 300.0);
                self.flash(format!("Brush {:.0} mm", self.brush_mm));
            }
            if pressed(Key::P) {
                if let Some(r) = &mut self.doc.reference {
                    r.visible = !r.visible;
                }
            }
            // , and . make the tesserae of new rows smaller or larger (same place on every keyboard layout).
            let (smaller, larger) = (pressed(Key::Comma), pressed(Key::Period));
            if smaller || larger {
                let f = if larger { 1.1 } else { 1.0 / 1.1 };
                let p = &mut self.params;
                for v in [&mut p.length, &mut p.width, &mut p.length_min, &mut p.length_max, &mut p.width_min, &mut p.width_max] {
                    *v = (*v * f).clamp(1.0, 500.0);
                }
                p.clamp();
                let (l, w) = (p.length, p.width);
                self.flash(format!("New tesserae: {l:.1} × {w:.1} mm"));
            }
        }
        // Nudge the selection with the arrow keys.
        if self.active_tool() == Tool::Select && !self.selection.is_empty() {
            let step = if ctx.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
            let mut d = V2::default();
            ctx.input(|i| {
                if i.key_pressed(Key::ArrowLeft) {
                    d.x -= step;
                }
                if i.key_pressed(Key::ArrowRight) {
                    d.x += step;
                }
                if i.key_pressed(Key::ArrowUp) {
                    d.y -= step;
                }
                if i.key_pressed(Key::ArrowDown) {
                    d.y += step;
                }
            });
            if d != V2::default() {
                self.push_undo();
                self.transform_selection(&|p| p + d, 1.0);
            }
        }
    }

    /// Turn the eraser or paint brush on, or off when it is already on.
    pub fn toggle_brush(&mut self, b: Brush) {
        if self.brush == Some(b) {
            self.brush = None;
        } else {
            self.set_stage(Stage::Design);
            self.brush = Some(b);
            self.picking = false;
            self.adjust_ref = false;
            let what = if b == Brush::Erase { "Eraser" } else { "Paint brush" };
            self.flash(format!("{what}: drag across tesserae · [ and ] change the size · Esc to stop"));
        }
        self.brushing = false;
    }

    pub fn set_tool(&mut self, t: Tool) {
        self.set_stage(Stage::Design);
        // Choosing a tool puts the brushes away.
        self.brush = None;
        self.brushing = false;
        if self.tool != t {
            self.poly_pts.clear();
            self.stroke.clear();
            self.drag = None;
        }
        self.tool = t;
    }

    /// The tool the board responds to: the chosen tool while designing, else the hand.
    pub fn active_tool(&self) -> Tool {
        if self.stage == Stage::Design { self.tool } else { Tool::Hand }
    }

    /// Switch the workflow stage. Preview turns the realistic view on; the Picture stage
    /// lets the board move and resize the picture.
    pub fn set_stage(&mut self, s: Stage) {
        if self.stage == s {
            return;
        }
        if s != Stage::Design {
            self.brush = None;
            self.brushing = false;
            self.poly_pts.clear();
            self.stroke.clear();
            self.drag = None;
        }
        // The Tiles stage has a wide panel: fit the board into what is left, and go back to
        // the previous view afterwards.
        if s == Stage::Tiles {
            self.stage_before_tiles = self.stage;
            self.view_before_tiles = Some((self.zoom, self.pan));
            self.need_fit = true;
        } else if self.stage == Stage::Tiles {
            match self.view_before_tiles.take() {
                Some((z, p)) => {
                    self.zoom = z;
                    self.pan = p;
                }
                None => self.need_fit = true,
            }
        }
        self.adjust_ref = s == Stage::Picture && self.doc.reference.is_some();
        if self.adjust_ref {
            if let Some(r) = &mut self.doc.reference {
                r.visible = true;
            }
        }
        self.ref_drag = None;
        self.view_mode = if s == Stage::Preview { ViewMode::Realistic } else { ViewMode::Design };
        self.stage = s;
    }

    pub fn toggle_tiles_stage(&mut self) {
        if self.stage == Stage::Tiles {
            let back = if self.stage_before_tiles == Stage::Tiles { Stage::Design } else { self.stage_before_tiles };
            self.set_stage(back);
        } else {
            self.set_stage(Stage::Tiles);
        }
    }

    pub fn finish_polygon(&mut self) {
        if self.poly_pts.len() >= 3 {
            let pts = std::mem::take(&mut self.poly_pts);
            self.add_shape(ShapeKind::Polygon, pts);
        }
        self.poly_pts.clear();
    }

    pub fn add_shape(&mut self, kind: ShapeKind, poly: Vec<V2>) {
        if poly.len() < 3 || area(&poly) < 4.0 {
            return;
        }
        self.push_undo();
        for m in self.mirror_maps() {
            let id = self.doc.new_id();
            let p: Vec<V2> = poly.iter().map(|q| m(*q)).collect();
            self.doc.shapes.push(Shape { id, kind, poly: p });
        }
        let last = self.doc.shapes.last().map(|s| s.id);
        self.selection = Selection { shape: last, ..Default::default() };
    }

    fn new_doc_dialog(&mut self) {
        self.new_dialog = Some(NewDocDialog { name: "Untitled".into(), width_cm: self.doc.width_mm / 10.0, height_cm: self.doc.height_mm / 10.0 });
    }

    /// V: between the Design and the Preview stage.
    pub fn toggle_view_mode(&mut self) {
        self.set_stage(if self.stage == Stage::Preview { Stage::Design } else { Stage::Preview });
    }

    /// Show the Board section of the inspector (size, grout, export resolution, view).
    pub fn show_board_settings(&mut self) {
        self.set_stage(Stage::Design);
        self.show_inspector = true;
        self.open_board = true;
    }

    /// The header: logo and name, menus, the stage tabs in the middle, history, save state and Export.
    fn header(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let mut left_end = full.left();
        let mut right_start = full.right();
        ui.horizontal_centered(|ui| {
            ui.add_space(2.0);
            paint_logo(ui);
            ui.add_space(2.0);
            ui.label(theme::heading_text("Mosaic", 18.0).color(INK));
            ui.add_space(-ui.spacing().item_spacing.x);
            ui.label(theme::heading_text("Craft", 18.0).color(ACCENT));
            ui.add_space(10.0);
            egui::MenuBar::new().ui(ui, |ui| {
                self.menus(ui);
                left_end = ui.cursor().min.x;
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let btn = egui::Button::new(RichText::new("Export  ⏷").color(ON_ACCENT).font(FontId::new(13.0, theme::medium())))
                    .fill(ACCENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(15))
                    .min_size(egui::vec2(0.0, 30.0));
                egui::containers::menu::MenuButton::from_button(btn).ui(ui, |ui| self.export_items(ui));
                ui.add_space(8.0);
                self.save_chip(ui);
                ui.add_space(8.0);
                if Self::icon_button_enabled(ui, "⟳", "Redo (Ctrl+Y)", false, !self.redo.is_empty()).clicked() {
                    self.do_redo();
                }
                if Self::icon_button_enabled(ui, "⟲", "Undo (Ctrl+Z)", false, !self.undo.is_empty()).clicked() {
                    self.do_undo();
                }
                right_start = ui.min_rect().left();
            });
        });
        self.stage_tabs(ui, full, left_end, right_start);
    }

    /// The four stages as a stepper: "1 Picture › 2 Design › 3 Preview › 4 Tiles".
    fn stage_tabs(&mut self, ui: &mut egui::Ui, full: egui::Rect, left_end: f32, right_start: f32) {
        let font = FontId::new(13.5, theme::medium());
        let widths: Vec<f32> = Stage::ALL.iter().map(|s| ui.painter().layout_no_wrap(s.label().to_owned(), font.clone(), INK).size().x + 42.0).collect();
        let gap = 14.0;
        let total: f32 = widths.iter().sum::<f32>() + gap * 3.0;
        let mut x = (full.center().x - total * 0.5).min(right_start - 12.0 - total).max(left_end + 12.0);
        let h = 32.0;
        let y = full.center().y;
        let track = egui::Rect::from_min_size(egui::pos2(x, y - h * 0.5), egui::vec2(total, h)).expand(3.0);
        ui.painter().rect_filled(track, CornerRadius::same(19), PAPER_SUNK);
        for (i, s) in Stage::ALL.iter().enumerate() {
            let rect = egui::Rect::from_min_size(egui::pos2(x, y - h * 0.5), egui::vec2(widths[i], h));
            let resp = ui.interact(rect, ui.scope_id().with(("stage-tab", i)), Sense::click());
            let on = self.stage == *s;
            let p = ui.painter();
            if on {
                p.rect_filled(rect, CornerRadius::same(16), ACCENT);
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(16), WIDGET_HOVER);
            }
            let c = egui::pos2(rect.left() + 16.0, rect.center().y);
            if on {
                p.circle_filled(c, 9.5, ON_ACCENT);
            } else {
                p.circle_stroke(c, 9.0, Stroke::new(1.2, if resp.hovered() { INK_DIM } else { LINE_STRONG }));
            }
            p.text(c, egui::Align2::CENTER_CENTER, s.number().to_string(), FontId::new(11.5, theme::medium()), if on { ACCENT } else { INK_MUTED });
            p.text(
                egui::pos2(rect.left() + 31.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                s.label(),
                font.clone(),
                if on { ON_ACCENT } else if resp.hovered() { INK } else { INK_DIM },
            );
            let key = match s {
                Stage::Preview => "  (V)",
                Stage::Tiles => "  (L)",
                _ => "",
            };
            if resp.on_hover_text(format!("{}{}", s.tip(), key)).clicked() {
                self.set_stage(*s);
            }
            x += widths[i];
            if i + 1 < Stage::ALL.len() {
                p.text(egui::pos2(x + gap * 0.5, y), egui::Align2::CENTER_CENTER, "›", FontId::proportional(15.0), INK_MUTED);
                x += gap;
            }
        }
    }

    /// The document's name with its save state; a click saves.
    fn save_chip(&mut self, ui: &mut egui::Ui) {
        let name = if self.doc.name.chars().count() > 22 { self.doc.name.chars().take(21).collect::<String>() + "…" } else { self.doc.name.clone() };
        let (dot, state) = if self.dirty {
            (TERRACOTTA, if self.file_path.is_some() { "unsaved" } else { "not saved yet" })
        } else {
            (OK_GREEN, "saved")
        };
        let g1 = ui.painter().layout_no_wrap(name, FontId::new(13.0, theme::medium()), INK);
        // On narrow windows the dot alone tells the state.
        let narrow = ui.ctx().content_rect().width() < 1200.0;
        let g2 = ui.painter().layout_no_wrap(if narrow { String::new() } else { state.to_owned() }, FontId::proportional(12.0), INK_MUTED);
        let w = 12.0 + 8.0 + 8.0 + g1.size().x + 6.0 + g2.size().x + 12.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(15), if resp.hovered() { WIDGET_HOVER } else { PAPER_SUNK });
        let c = egui::pos2(rect.left() + 16.0, rect.center().y);
        p.circle_filled(c, 4.0, dot);
        let x = rect.left() + 28.0;
        let w1 = g1.size().x;
        p.galley(egui::pos2(x, rect.center().y - g1.size().y * 0.5), g1, INK);
        p.galley(egui::pos2(x + w1 + 6.0, rect.center().y - g2.size().y * 0.5 + 0.5), g2, INK_MUTED);
        let tip = match &self.file_path {
            Some(f) => format!("{} ({state})\nClick to save (Ctrl+S). Your work is also kept on this device automatically.", f.display()),
            None => "Not saved to a file yet: click to save (Ctrl+S).\nYour work is kept on this device automatically meanwhile.".to_string(),
        };
        if resp.on_hover_text(tip).clicked() {
            self.save(false);
        }
    }

    fn export_items(&mut self, ui: &mut egui::Ui) {
        let item = |ui: &mut egui::Ui, text: &str, keys: &str| ui.add(egui::Button::new(text).shortcut_text(RichText::new(keys).color(INK_MUTED)));
        if item(ui, "Picture (PNG)…", "Ctrl+E").clicked() {
            ui.close();
            self.export_png();
        }
        if item(ui, "Realistic picture (PNG)…", "").clicked() {
            ui.close();
            self.export_realistic_png();
        }
        if item(ui, "Drawing (SVG)…", "").clicked() {
            ui.close();
            self.export_svg(false);
        }
        if item(ui, "Cartoon outlines (SVG)…", "").clicked() {
            ui.close();
            self.export_svg(true);
        }
        ui.separator();
        if item(ui, "Building guide (PDF)…", "").clicked() {
            ui.close();
            self.export_guide();
        }
        if item(ui, "Tile list…", "L").clicked() {
            ui.close();
            self.set_stage(Stage::Tiles);
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        let item = |ui: &mut egui::Ui, text: &str, keys: &str| ui.add(egui::Button::new(text).shortcut_text(RichText::new(keys).color(INK_MUTED)));
        let item_on = |ui: &mut egui::Ui, on: bool, text: &str, keys: &str| {
            ui.add(egui::Button::selectable(on, text).shortcut_text(RichText::new(keys).color(INK_MUTED)))
        };
        ui.menu_button("File", |ui| {
            if item(ui, "New mosaic…", "Ctrl+N").clicked() {
                self.new_doc_dialog();
                ui.close();
            }
            if item(ui, "Open…", "Ctrl+O").clicked() {
                ui.close();
                self.open_dialog();
            }
            if item(ui, "Save", "Ctrl+S").clicked() {
                ui.close();
                self.save(false);
            }
            if item(ui, "Save as…", "Ctrl+Shift+S").clicked() {
                ui.close();
                self.save(true);
            }
            ui.separator();
            if item(ui, "Import reference picture…", "").clicked() {
                ui.close();
                self.set_stage(Stage::Picture);
                self.import_reference();
                self.adjust_ref = self.doc.reference.is_some();
            }
            if item(ui, "Import colours (JSON)…", "").on_hover_text("Replace the palette with the colours of your tiles from a JSON file").clicked() {
                ui.close();
                self.import_palette();
            }
            if item(ui, "Export colours (JSON)…", "").clicked() {
                ui.close();
                self.export_palette();
            }
            if item(ui, "Board settings…", "").clicked() {
                ui.close();
                self.show_board_settings();
            }
            ui.separator();
            ui.menu_button("Export", |ui| self.export_items(ui));
            ui.separator();
            if item(ui, "Exit", "").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.menu_button("Edit", |ui| {
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
                self.do_undo();
                ui.close();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
                self.do_redo();
                ui.close();
            }
            ui.separator();
            if item(ui, "Select all", "Ctrl+A").clicked() {
                self.select_all();
                self.set_tool(Tool::Select);
                ui.close();
            }
            if item(ui, "Deselect", "Esc").clicked() {
                self.selection = Selection::default();
                ui.close();
            }
            if item(ui, "Duplicate", "Ctrl+D").clicked() {
                self.duplicate_selection();
                ui.close();
            }
            if item(ui, "Delete", "Del").clicked() {
                self.delete_selection();
                ui.close();
            }
            ui.separator();
            ui.menu_button("Tool", |ui| {
                for t in DOCK_TOOLS {
                    if item_on(ui, self.tool == t && self.stage == Stage::Design, &format!("{}   {}", t.icon(), t.label()), t.key().name()).clicked() {
                        self.set_tool(t);
                        ui.close();
                    }
                }
                ui.separator();
                if item_on(ui, self.brush == Some(Brush::Erase), "⌫   Eraser", "X").clicked() {
                    self.toggle_brush(Brush::Erase);
                    ui.close();
                }
                if item_on(ui, self.brush == Some(Brush::Paint), "🖌   Paint brush", "B").clicked() {
                    self.toggle_brush(Brush::Paint);
                    ui.close();
                }
                if item_on(ui, self.picking, "💧   Eyedropper", "I").clicked() {
                    self.picking = !self.picking;
                    ui.close();
                }
            });
            ui.checkbox(&mut self.mirror_x, "Mirror left ↔ right");
            ui.checkbox(&mut self.mirror_y, "Mirror top ↕ bottom");
            ui.separator();
            if item(ui, "Reset tiles (remove all)", "").clicked() {
                self.reset_tiles();
                ui.close();
            }
            if item(ui, "Trim everything again", "").clicked() {
                self.push_undo();
                self.doc.regenerate_all();
                ui.close();
            }
            if item(ui, "Close the gaps with cut pieces", "").on_hover_text("Fill every empty spot between the tiles with pieces cut to fit").clicked() {
                self.fill_gaps_board();
                ui.close();
            }
            if item(ui, "Clear all guide lines", "").clicked() {
                self.push_undo();
                self.doc.guides.clear();
                ui.close();
            }
        });
        ui.menu_button("View", |ui| {
            for s in Stage::ALL {
                let key = match s {
                    Stage::Preview => "V",
                    Stage::Tiles => "L",
                    _ => "",
                };
                if item_on(ui, self.stage == s, &format!("{}  {}", s.number(), s.label()), key).clicked() {
                    self.set_stage(s);
                    ui.close();
                }
            }
            ui.separator();
            if item(ui, "Zoom in", "+").clicked() {
                self.zoom_about(1.25, self.canvas_rect.center());
            }
            if item(ui, "Zoom out", "−").clicked() {
                self.zoom_about(0.8, self.canvas_rect.center());
            }
            if item(ui, "Fit to window", "Ctrl+0").clicked() {
                self.fit_view();
                ui.close();
            }
            if item(ui, "Actual size (100 %)", "").clicked() {
                let c = self.canvas_rect.center();
                self.zoom_about((96.0 / 25.4) / self.zoom, c);
                ui.close();
            }
            ui.separator();
            ui.checkbox(&mut self.show_rulers, "Rulers");
            ui.checkbox(&mut self.show_outlines, "Tile outlines");
            ui.checkbox(&mut self.show_textures, "Tile textures");
            ui.checkbox(&mut self.show_guides, "Guide lines");
            ui.checkbox(&mut self.show_shapes, "Areas");
            if let Some(r) = &mut self.doc.reference {
                ui.checkbox(&mut r.visible, "Reference picture  (P)");
            }
            ui.separator();
            ui.checkbox(&mut self.show_inspector, "Inspector panel");
            if item(ui, "Board settings…", "").clicked() {
                ui.close();
                self.show_board_settings();
            }
        });
        ui.menu_button("Help", |ui| {
            if item(ui, "Open the sample mosaic", "").clicked() {
                self.load_sample();
                ui.close();
            }
            if item(ui, "Keyboard shortcuts", "").clicked() {
                self.shortcuts_open = true;
                ui.close();
            }
            if item(ui, "About", "").clicked() {
                self.about_open = true;
                ui.close();
            }
        });
    }

    fn icon_button_enabled(ui: &mut egui::Ui, icon: &str, tip: &str, active: bool, enabled: bool) -> egui::Response {
        let col = if !enabled {
            INK_MUTED.gamma_multiply(0.5)
        } else if active {
            ACCENT_TEXT
        } else {
            INK_DIM
        };
        let b = egui::Button::new(RichText::new(icon).size(16.0).color(col))
            .min_size(egui::vec2(30.0, 30.0))
            .fill(if active { ACCENT_SOFT } else { Color32::TRANSPARENT })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(15));
        ui.add_enabled(enabled, b).on_hover_text(tip).on_disabled_hover_text(tip)
    }

    // ------------------------------------------------------------------
    // Floating things over the board: the tool dock, the zoom pill, the toast.

    fn canvas_overlays(&mut self, ctx: &egui::Context) {
        let r = self.canvas_rect;
        if !r.is_positive() || r.width() < 120.0 {
            return;
        }
        // The dock: centred at the bottom while designing.
        let full_w = 8.0 * 58.0 + 3.0 * 42.0 + 60.0;
        let zoom_w = 250.0;
        let mut dock_h = 0.0;
        let mut zoom_lift = 0.0;
        if self.stage == Stage::Design {
            let compact = full_w > r.width() - 40.0;
            dock_h = if compact { 50.0 } else { 62.0 };
            let dock_w = if compact { 11.0 * 42.0 + 40.0 } else { full_w };
            // Lift the zoom pill above the dock when both don't fit side by side.
            if r.center().x + dock_w * 0.5 > r.right() - zoom_w - 12.0 {
                zoom_lift = dock_h + 10.0;
            }
            self.dock(ctx, r, compact);
        } else {
            // On a narrow board the note sits above the zoom pill.
            let lift = if r.width() < 760.0 { 48.0 } else { 0.0 };
            self.stage_note(ctx, r, lift);
        }
        let _ = dock_h;
        if matches!(self.stage, Stage::Design | Stage::Tiles) && r.width() > 360.0 {
            self.view_pill(ctx, r);
        }
        self.zoom_pill(ctx, r, zoom_lift);
        self.toast(ctx, r);
    }

    fn dock(&mut self, ctx: &egui::Context, r: egui::Rect, compact: bool) {
        egui::Area::new(egui::Id::unique("tool-dock"))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(r.center().x, r.bottom() - 14.0))
            .constrain(false)
            .show(ctx, |ui| {
                floating_frame(26).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let busy = self.brush.is_some() || self.picking;
                        let bh = if compact { 38.0 } else { 50.0 };
                        for t in DOCK_TOOLS {
                            let on = self.tool == t && !busy;
                            let w = if compact { 40.0 } else { 56.0 };
                            let tip = format!("{}  ({})\n{}", t.label(), t.key().name(), t.hint());
                            if dock_button(ui, t.icon(), if compact { "" } else { t.label() }, on, w, bh).on_hover_text(tip).clicked() {
                                self.set_tool(t);
                            }
                        }
                        let (sr, _) = ui.allocate_exact_size(egui::vec2(13.0, 34.0), Sense::hover());
                        ui.painter().vline(sr.center().x, sr.y_range(), Stroke::new(1.0, LINE));
                        let er = self.brush == Some(Brush::Erase);
                        if dock_button(ui, "⌫", "", er, 40.0, bh).on_hover_text("Eraser  (X)\nDrag across tiles to remove them. [ and ] change the size.").clicked() {
                            self.toggle_brush(Brush::Erase);
                        }
                        let pb = self.brush == Some(Brush::Paint);
                        if dock_button(ui, "🖌", "", pb, 40.0, bh).on_hover_text("Paint brush  (B)\nDrag across tiles to give them the current colour.").clicked() {
                            self.toggle_brush(Brush::Paint);
                        }
                        let pk = self.picking;
                        if dock_button(ui, "💧", "", pk, 40.0, bh)
                            .on_hover_text("Eyedropper  (I)\nClick the picture or a tile to take its colour. Alt+click does the same with any tool.")
                            .clicked()
                        {
                            self.picking = !pk;
                        }
                    });
                });
            });
    }

    /// Outside the Design stage: a short note on what the board does now.
    fn stage_note(&mut self, ctx: &egui::Context, r: egui::Rect, lift: f32) {
        let text = match self.stage {
            Stage::Picture if self.adjust_ref => "Drag the picture to move it · drag its corner to resize · Esc when done",
            Stage::Picture if self.doc.reference.is_some() => "Turn on “Move / resize” in the panel to place the picture",
            Stage::Picture => "No picture yet: import one in the panel on the left",
            Stage::Preview => "Light and material are in the panel · V: back to Design",
            Stage::Tiles => "Click a shape in the list to see its pieces · L: back",
            Stage::Design => return,
        };
        egui::Area::new(egui::Id::unique("stage-note"))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(r.left() + 14.0, r.bottom() - 14.0 - lift))
            .interactable(false)
            .constrain(false)
            .show(ctx, |ui| {
                floating_frame(16).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(INK_DIM)).extend());
                });
            });
    }

    /// Top left of the board while designing: what the board shows. The picture can be hidden so
    /// the tiles lie on the grout alone (P), the grout colour changed at once, and the textures
    /// turned off.
    fn view_pill(&mut self, ctx: &egui::Context, r: egui::Rect) {
        egui::Area::new(egui::Id::unique("view-pill"))
            .pivot(egui::Align2::LEFT_TOP)
            .fixed_pos(egui::pos2(r.left() + 14.0, r.top() + 14.0))
            .constrain(false)
            .show(ctx, |ui| {
                floating_frame(18).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let chip = |on: bool, t: &str| {
                            egui::Button::selectable(on, RichText::new(t).size(12.5).color(if on { ACCENT_TEXT } else { INK_DIM })).min_size(egui::vec2(0.0, 26.0)).corner_radius(13)
                        };
                        if let Some(p) = &mut self.doc.reference {
                            let on = p.visible;
                            let text = if on { "🖼 Picture" } else { "🖼 Picture hidden" };
                            if ui.add(chip(on, text)).on_hover_text("Show or hide the reference picture (P).\nHidden, the tiles lie on the grout alone: judge the design with its grout colour.").clicked() {
                                p.visible = !on;
                            }
                        }
                        // The grout colour: a swatch with the colour mixer and the usual grouts.
                        let g = self.doc.grout;
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(74.0, 26.0), Sense::click());
                        let hov = resp.hovered();
                        if hov {
                            ui.painter().rect_filled(rect, 13.0, PAPER_SUNK);
                        }
                        let sw = egui::Rect::from_center_size(egui::pos2(rect.left() + 15.0, rect.center().y), egui::vec2(16.0, 16.0));
                        ui.painter().rect(sw, 4.0, Color32::from_rgb(g.0, g.1, g.2), Stroke::new(1.0, Color32::from_black_alpha(70)), egui::StrokeKind::Inside);
                        ui.painter().text(egui::pos2(sw.right() + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, "Grout", egui::FontId::proportional(12.5), INK_DIM);
                        let resp = resp.on_hover_text("Grout colour: it changes how the whole mosaic reads");
                        egui::Popup::from_toggle_button_response(&resp).id(egui::Id::unique("view-pill-grout")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                            ui.label(RichText::new("Grout colour").size(12.0).color(INK_MUTED));
                            ui.horizontal(|ui| {
                                for (name, c) in GROUTS {
                                    let (rr, rs) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), Sense::click());
                                    let on = self.doc.grout == c;
                                    ui.painter().rect(rr.shrink(1.0), 5.0, Color32::from_rgb(c.0, c.1, c.2), if on { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, Color32::from_black_alpha(60)) }, egui::StrokeKind::Inside);
                                    if rs.on_hover_text(name).clicked() && !on {
                                        self.push_undo();
                                        self.doc.grout = c;
                                        self.dirty = true;
                                    }
                                }
                            });
                            let mut col = Color32::from_rgb(g.0, g.1, g.2);
                            if egui::color_picker::color_picker_color32(ui, &mut col, egui::color_picker::Alpha::Opaque) {
                                self.doc.grout = Rgb(col.r(), col.g(), col.b());
                                self.dirty = true;
                            }
                        });
                        let on = self.show_textures;
                        if ui.add(chip(on, "▦ Textures")).on_hover_text("Show the material of the tiles: marble veins, stone grain, glass flecks").clicked() {
                            self.show_textures = !on;
                        }
                    });
                });
            });
    }

    fn zoom_pill(&mut self, ctx: &egui::Context, r: egui::Rect, lift: f32) {
        egui::Area::new(egui::Id::unique("zoom-pill"))
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(egui::pos2(r.right() - 14.0, r.bottom() - 14.0 - lift))
            .constrain(false)
            .show(ctx, |ui| {
                floating_frame(18).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let small = |t: String, c: Color32| RichText::new(t).size(12.0).color(c);
                        if let Some(p) = self.hover_doc {
                            ui.label(small(format!("{:.1}, {:.1} cm", p.x / 10.0, p.y / 10.0), INK_MUTED));
                        } else {
                            ui.label(small(format!("{} tiles", self.doc.tessera_count()), INK_MUTED));
                        }
                        ui.add_space(6.0);
                        let flat = |t: &str| egui::Button::new(RichText::new(t).size(14.0).color(INK_DIM)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(egui::vec2(26.0, 26.0)).corner_radius(13);
                        let c = self.canvas_rect.center();
                        if ui.add(flat("−")).on_hover_text("Zoom out (−)").clicked() {
                            self.zoom_about(0.8, c);
                        }
                        let pct = egui::Button::new(small(format!("{:.0} %", self.zoom_percent()), INK)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(egui::vec2(48.0, 26.0)).corner_radius(13);
                        if ui.add(pct).on_hover_text("Actual size (100 %)").clicked() {
                            self.zoom_about((96.0 / 25.4) / self.zoom, c);
                        }
                        if ui.add(flat("+")).on_hover_text("Zoom in (+)").clicked() {
                            self.zoom_about(1.25, c);
                        }
                        if ui.add(flat("⛶")).on_hover_text("Fit to window (Ctrl+0)").clicked() {
                            self.fit_view();
                        }
                    });
                });
            });
    }

    /// The latest message, as a small dark toast at the top of the board.
    fn toast(&mut self, ctx: &egui::Context, r: egui::Rect) {
        let now = ctx.input(|i| i.time);
        let Some((msg, t)) = &mut self.status else { return };
        if *t < 0.0 {
            *t = now;
        }
        let age = now - *t;
        if age >= 4.0 {
            self.status = None;
            return;
        }
        let msg = msg.clone();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        // Fade out over the last half second.
        let alpha = ((4.0 - age) / 0.5).clamp(0.0, 1.0) as f32;
        egui::Area::new(egui::Id::unique("toast"))
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(egui::pos2(r.center().x, r.top() + 14.0))
            .interactable(false)
            .constrain(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                egui::Frame::new()
                    .fill(INK.gamma_multiply(0.92))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(40) })
                    .show(ui, |ui| {
                        ui.set_max_width((r.width() - 80.0).max(200.0));
                        ui.label(RichText::new(msg).size(13.0).color(Color32::from_rgb(0xf4, 0xf1, 0xea)));
                    });
            });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(d) = &mut self.new_dialog {
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("New mosaic")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::Grid::new("newdoc").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut d.name);
                        ui.end_row();
                        ui.label("Width");
                        ui.add(egui::DragValue::new(&mut d.width_cm).range(5.0..=2000.0).speed(1.0).suffix(" cm"));
                        ui.end_row();
                        ui.label("Height");
                        ui.add(egui::DragValue::new(&mut d.height_cm).range(5.0..=2000.0).speed(1.0).suffix(" cm"));
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for (w, h, n) in [(30.0, 30.0, "30×30"), (50.0, 40.0, "50×40"), (100.0, 80.0, "100×80"), (200.0, 150.0, "200×150")] {
                            if ui.small_button(n).clicked() {
                                d.width_cm = w;
                                d.height_cm = h;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Create", 90.0).clicked() {
                            create = true;
                        }
                        if theme::quiet_button(ui, "Cancel", 80.0).clicked() {
                            cancel = true;
                        }
                    });
                });
            if create {
                let NewDocDialog { name, width_cm, height_cm } = self.new_dialog.take().unwrap();
                self.new_document(name, width_cm, height_cm);
                // A new design starts with its picture.
                self.set_stage(Stage::Picture);
            } else if cancel {
                self.new_dialog = None;
            }
        }
        if self.about_open {
            egui::Window::new("About")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.about_open)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.horizontal(|ui| {
                        paint_logo(ui);
                        ui.label(theme::heading_text("Mosaic", 22.0).color(INK));
                        ui.add_space(-ui.spacing().item_spacing.x);
                        ui.label(theme::heading_text("Craft", 22.0).color(ACCENT));
                    });
                    ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(INK_MUTED));
                    ui.add_space(6.0);
                    ui.label("A workbench for designing artistic mosaics: from a reference picture to rows of hand-laid tiles, a realistic preview in light, the list of pieces to prepare and a printed building guide.");
                    ui.add_space(6.0);
                    ui.hyperlink_to("github.com/benkne/mosaiccraft", "https://github.com/benkne/mosaiccraft");
                    ui.label(RichText::new("MIT License. Fonts Marcellus and DM Sans: SIL Open Font License 1.1.").size(12.0).color(INK_MUTED));
                });
        }
        if self.shortcuts_open {
            let max_h = (ctx.content_rect().height() - 140.0).max(200.0);
            egui::Window::new("Keyboard shortcuts")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut self.shortcuts_open)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 5.0]).striped(true).show(ui, |ui| {
                        for (k, v) in [
                            ("R / T", "Rows / Tiles (T again: back to rows)"),
                            ("G / A / F", "Guide lines / Areas / Fill"),
                            ("E / S / H", "Echo rows / Select / Hand"),
                            ("V", "Design ↔ Preview (realistic view)"),
                            ("L", "Tiles stage (tile list) and back"),
                            ("I  (or Alt+click)", "Eyedropper: take a colour from the picture or a tile"),
                            ("P", "Show / hide the reference picture"),
                            ("X  /  B", "Eraser / paint brush: drag across tiles (Esc to stop)"),
                            ("[  /  ]", "Smaller / larger brush"),
                            ("Shift while drawing a row", "Place the row exactly where you draw (no laying against neighbours)"),
                            (",  /  .", "Smaller / larger tiles for new rows"),
                            ("Space + drag, middle mouse", "Move around"),
                            ("Mouse wheel, + / −", "Zoom"),
                            ("Ctrl+0", "Fit to window"),
                            ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
                            ("Ctrl+S / Ctrl+O / Ctrl+N", "Save / open / new"),
                            ("Ctrl+E", "Export picture (PNG)"),
                            ("Ctrl+D", "Duplicate selection"),
                            ("Ctrl+A", "Select all rows"),
                            ("Right-click", "Recolour or delete a tile"),
                            ("Del", "Delete selection"),
                            ("Arrows (Shift = 1 cm)", "Nudge selection by 1 mm"),
                            ("Shift + click", "Add to selection"),
                            ("Enter / double-click", "Close a polygon area"),
                            ("Esc", "Cancel / deselect"),
                        ] {
                            ui.label(RichText::new(k).font(FontId::new(13.0, theme::medium())).color(ACCENT_TEXT));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    });
                });
        }
    }
}

/// The usual grout colours.
pub const GROUTS: [(&str, Rgb); 6] = [
    ("White", Rgb(236, 233, 226)),
    ("Ivory", Rgb(222, 212, 190)),
    ("Light grey", Rgb(186, 186, 180)),
    ("Grey", Rgb(150, 150, 146)),
    ("Anthracite", Rgb(64, 66, 70)),
    ("Black", Rgb(28, 28, 30)),
];

pub fn fmt_num(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{:.0}", v) } else { format!("{:.1}", v) }
}

/// The frame of floating bars over the board: a raised paper pill with a soft shadow.
fn floating_frame(radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(PAPER_RAISED)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(radius))
        .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(34) })
}

/// A button of the tool dock: an icon with a small label under it (or the icon alone).
fn dock_button(ui: &mut egui::Ui, icon: &str, label: &str, on: bool, width: f32, height: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let p = ui.painter();
    let cr = CornerRadius::same(18);
    if on {
        p.rect_filled(rect, cr, ACCENT);
    } else if resp.hovered() {
        p.rect_filled(rect, cr, WIDGET);
    }
    let (ic, tc) = if on { (ON_ACCENT, ON_ACCENT) } else if resp.hovered() { (INK, INK) } else { (INK_DIM, INK_MUTED) };
    if label.is_empty() {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, icon, FontId::proportional(17.0), ic);
    } else {
        p.text(rect.center() - egui::vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, icon, FontId::proportional(17.0), ic);
        p.text(rect.center() + egui::vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, label, FontId::new(10.5, if on { theme::medium() } else { egui::FontFamily::Proportional }), tc);
    }
    resp
}

/// The app's mark: four tesserae set as a diamond.
fn paint_logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), Sense::hover());
    let c = rect.center();
    let cols = [ACCENT, TERRACOTTA, Color32::from_rgb(0xd9, 0xb7, 0x7e), Color32::from_rgb(0x2d, 0x3e, 0x50)];
    let s = 5.2;
    for (i, col) in cols.iter().enumerate() {
        let (dx, dy) = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)][i];
        let m = c + egui::vec2(dx, dy) * 6.2;
        let pts = vec![m + egui::vec2(0.0, -s), m + egui::vec2(s, 0.0), m + egui::vec2(0.0, s), m + egui::vec2(-s, 0.0)];
        ui.painter().add(egui::Shape::convex_polygon(pts, *col, Stroke::NONE));
    }
}

pub fn color_mode_tip(m: ColorMode) -> &'static str {
    match m {
        ColorMode::Manual => "Every new tile gets the current colour",
        ColorMode::Random => "Every new tile gets a random colour from the palette",
        ColorMode::Shades => "Slightly lighter and darker shades of the current colour",
        ColorMode::Photo => "Every new tile takes the colour of the reference picture underneath it",
    }
}

/// The names of the colour sources as the inspector shows them.
pub fn color_mode_name(m: ColorMode) -> &'static str {
    match m {
        ColorMode::Manual => "One colour",
        ColorMode::Random => "Palette mix",
        ColorMode::Photo => "From picture",
        _ => m.label(),
    }
}

impl eframe::App for MosaicApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Refit the board when the window changes size (not when panels open or close).
        let size = ctx.content_rect().size();
        if let Some(last) = self.last_viewport {
            if (last - size).length() > 0.5 {
                self.need_fit = true;
                self.view_before_tiles = None;
            }
        }
        self.last_viewport = Some(size);
        // "Open tile list" buttons ask for the Tiles stage.
        if self.tile_list.open {
            self.tile_list.open = false;
            self.set_stage(Stage::Tiles);
        }
        self.shortcuts(&ctx);
        self.ensure_ref_texture(&ctx);
        if self.photo_palette_pending && self.doc.photo.is_some() {
            self.photo_palette_pending = false;
            self.set_palette_from_photo(12, false);
            // New tiles take the picture's colours, matched to those 12 palette colours.
            self.color_mode = ColorMode::Photo;
            self.photo_snap = true;
        }
        self.update_realistic(&ctx);

        // Window title follows the document.
        let title = format!("{}{} – {}", self.doc.name, if self.dirty { " •" } else { "" }, APP_NAME);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(PAPER_HEADER).inner_margin(egui::Margin::symmetric(12, 0)))
            .exact_size(54.0)
            .show(ui, |ui| self.header(ui));
        if self.show_inspector {
            let wide = self.stage == Stage::Tiles;
            egui::Panel::left(if wide { "inspector-wide" } else { "inspector" })
                .frame(egui::Frame::new().fill(PAPER).inner_margin(egui::Margin { left: 18, right: 10, top: 14, bottom: 6 }))
                .default_size(if wide { 660.0 } else { 300.0 })
                .size_range(if wide { 460.0..=1100.0 } else { 270.0..=460.0 })
                .resizable(true)
                .show(ui, |ui| self.inspector(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui));
        self.canvas_overlays(&ctx);
        self.dialogs(&ctx);

        // Autosave a few seconds after changes, so nothing is lost.
        let now = ctx.input(|i| i.time);
        if self.autosave_pending && now - self.last_autosave > 20.0 && self.drag.is_none() {
            self.autosave();
            self.last_autosave = now;
        }
        if self.autosave_pending {
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.autosave();
    }
}
