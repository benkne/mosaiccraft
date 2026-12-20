//! The building guide: a PDF (A4 pages only) to lay the mosaic from.
//!
//! 1. Overview: the whole mosaic under a grid; every field carries the number of its page.
//! 2. Lists: the colours with their letters and tiles to prepare, then how many tiles of each
//!    colour every page needs.
//! 3. One page per field with the tiles at actual size (or half size), each with its colour letter.
//!
//! A tile on a grid line belongs to the page that holds its centre, so every tile is counted
//! once; the neighbouring page shows it pale.

use crate::app::MosaicApp;
use crate::geom::*;
use crate::model::*;
use crate::pdf::{Align, Face, Pdf, PAGE_H, PAGE_W};
use crate::tilelist::{classify_merged, merge_colours, thousands, TileList};
use std::collections::HashMap;

/// Largest field on one page (mm on paper), leaving room for the header, legend and bleed.
const FIELD_W: f32 = 180.0;
const FIELD_H: f32 = 228.0;
/// The strip around a field that shows the neighbouring tiles (mm on paper).
const BLEED: f32 = 7.0;
const MARGIN: f32 = 10.0;
const RIGHT: f32 = PAGE_W - MARGIN;

const INK: Rgb = Rgb(0x1e, 0x1d, 0x1b);
const DIM: Rgb = Rgb(0x6b, 0x66, 0x5e);
const RULE: Rgb = Rgb(0xc9, 0xc3, 0xb8);
const ACCENT: Rgb = Rgb(0x1f, 0x6f, 0x6b);
const SOFT: Rgb = Rgb(0xf1, 0xee, 0xe8);
const WHITE: Rgb = Rgb(255, 255, 255);

/// How the board is divided into pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub cols: usize,
    pub rows: usize,
    /// Size of one field on the board (mm).
    pub w: f32,
    pub h: f32,
    /// Board mm per paper mm: 1 = actual size, 2 = half size.
    pub reduce: f32,
}

impl Plan {
    pub fn new(doc: &Document, reduce: f32) -> Plan {
        let n = |len: f32, max: f32| ((len / (max * reduce) - 1e-3).ceil() as usize).max(1);
        let (cols, rows) = (n(doc.width_mm, FIELD_W), n(doc.height_mm, FIELD_H));
        Plan { cols, rows, w: doc.width_mm / cols as f32, h: doc.height_mm / rows as f32, reduce }
    }
    pub fn pages(&self) -> usize {
        self.cols * self.rows
    }
    /// The field that holds a point (points off the board go to the nearest field).
    fn field(&self, p: V2) -> usize {
        let i = |v: f32, n: usize| (v.max(0.0) as usize).min(n - 1);
        i(p.y / self.h, self.rows) * self.cols + i(p.x / self.w, self.cols)
    }
    fn origin(&self, i: usize) -> V2 {
        v2((i % self.cols) as f32 * self.w, (i / self.cols) as f32 * self.h)
    }
}

/// A, B … Z, AA, AB …
fn letters(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return s;
        }
        i = i / 26 - 1;
    }
}

struct Piece {
    poly: Vec<V2>,
    centre: V2,
    colour: usize,
    field: usize,
}

struct Colour {
    rgb: Rgb,
    code: String,
    name: String,
    pieces: usize,
    /// Stock tiles to prepare, one entry per tile size.
    stock: Vec<String>,
}

struct Guide {
    plan: Plan,
    pieces: Vec<Piece>,
    colours: Vec<Colour>,
    /// Tiles per field and colour.
    counts: Vec<Vec<usize>>,
    list: TileList,
}

fn ink_on(c: Rgb) -> Rgb {
    let l = 0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32;
    if l > 140.0 {
        INK
    } else {
        WHITE
    }
}

fn pale(c: Rgb) -> Rgb {
    let f = |v: u8| (255.0 - (255.0 - v as f32) * 0.22) as u8;
    Rgb(f(c.0), f(c.1), f(c.2))
}

fn cm(mm: f32) -> String {
    format!("{:.1}", mm / 10.0)
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", thousands(n), if n == 1 { "" } else { "s" })
}

impl Guide {
    fn new(doc: &Document, reduce: f32, tolerance: f32) -> Guide {
        // Tiles that lie wholly off the board are not part of the mosaic.
        let mut doc = doc.clone();
        let board = Bounds { min: v2(0.0, 0.0), max: v2(doc.width_mm, doc.height_mm) };
        for r in &mut doc.rows {
            r.tesserae.retain(|t| t.poly.len() > 2 && Bounds::of(&t.poly).overlaps(&board));
        }
        let plan = Plan::new(&doc, reduce);
        let list = classify_merged(&doc, tolerance);
        let merged = merge_colours(&doc, tolerance);
        let mut colours: Vec<Colour> = Vec::new();
        for c in &list.colours {
            let i = match colours.iter().position(|x| x.rgb == c.color) {
                Some(i) => i,
                None => {
                    let name = doc.palette.label(c.color).map(str::to_string).unwrap_or_else(|| c.color.to_hex());
                    colours.push(Colour { rgb: c.color, code: letters(colours.len()), name, pieces: 0, stock: Vec::new() });
                    colours.len() - 1
                }
            };
            colours[i].pieces += c.pieces;
            colours[i].stock.push(format!("{} of {}", thousands(c.stock_tiles), c.stock.label()));
        }
        let index: HashMap<Rgb, usize> = colours.iter().enumerate().map(|(i, c)| (c.rgb, i)).collect();
        let mut counts = vec![vec![0; colours.len()]; plan.pages()];
        let mut pieces = Vec::new();
        for r in &doc.rows {
            for t in &r.tesserae {
                let c = r.color_of(t);
                let colour = index[&merged.get(&c).copied().unwrap_or(c)];
                let centre = centroid(&t.poly);
                let field = plan.field(centre);
                counts[field][colour] += 1;
                pieces.push(Piece { poly: t.poly.clone(), centre, colour, field });
            }
        }
        Guide { plan, pieces, colours, counts, list }
    }

    fn scale_text(&self) -> &'static str {
        if self.plan.reduce > 1.0 {
            "half size (1:2)"
        } else {
            "actual size (1:1)"
        }
    }

    fn footer(&self, pdf: &mut Pdf, doc: &Document) {
        let n = pdf.page_count();
        let name = pdf.fit_text(Face::Body, 8.0, &doc.name, 60.0);
        pdf.text(Face::Body, 8.0, MARGIN, PAGE_H - 7.0, Align::Left, DIM, &name);
        pdf.text(Face::Body, 8.0, RIGHT, PAGE_H - 7.0, Align::Right, DIM, &format!("Page {n}"));
    }

    /// Page 1: the whole mosaic with the numbered grid. `first` = page number of the first field.
    fn overview(&self, pdf: &mut Pdf, doc: &Document, first: usize) {
        pdf.add_page();
        let title = pdf.fit_text(Face::Heading, 24.0, &doc.name, RIGHT - MARGIN);
        pdf.text(Face::Heading, 24.0, MARGIN, 20.0, Align::Left, INK, &title);
        let info = format!(
            "{} × {} cm  ·  {}  ·  {}  ·  {}",
            cm(doc.width_mm),
            cm(doc.height_mm),
            plural(self.pieces.len(), "tile"),
            plural(self.colours.len(), "colour"),
            plural(self.plan.pages(), "layout page")
        );
        pdf.text(Face::Body, 10.5, MARGIN, 27.0, Align::Left, DIM, &info);

        let (aw, ah, top) = (RIGHT - MARGIN, 224.0, 34.0);
        let k = (aw / doc.width_mm).min(ah / doc.height_mm);
        let (w, h) = (doc.width_mm * k, doc.height_mm * k);
        let o = v2((PAGE_W - w) * 0.5, top);
        pdf.rect(o.x, o.y, w, h, Some(doc.grout), None);
        pdf.clip(o.x, o.y, w, h);
        for p in &self.pieces {
            let pts: Vec<V2> = p.poly.iter().map(|q| o + *q * k).collect();
            pdf.polygon(&pts, Some(self.colours[p.colour].rgb), None);
        }
        pdf.unclip();
        // Grid: a white line under a dark one reads on any colour.
        for (c, lw) in [(WHITE, 0.9), (INK, 0.35)] {
            for i in 0..=self.plan.cols {
                let x = o.x + i as f32 * self.plan.w * k;
                pdf.line(v2(x, o.y), v2(x, o.y + h), c, lw);
            }
            for i in 0..=self.plan.rows {
                let y = o.y + i as f32 * self.plan.h * k;
                pdf.line(v2(o.x, y), v2(o.x + w, y), c, lw);
            }
        }
        let (fw, fh) = (self.plan.w * k, self.plan.h * k);
        let size = (fw.min(fh) * 0.9).clamp(6.0, 22.0);
        let cap = pdf.cap_height(Face::Body, size);
        for i in 0..self.plan.pages() {
            let c = o + (self.plan.origin(i) + v2(self.plan.w, self.plan.h) * 0.5) * k;
            let t = (first + i).to_string();
            let bw = pdf.text_width(Face::Body, size, &t).max(cap) + cap * 0.9;
            let bh = cap * 1.9;
            pdf.rect(c.x - bw * 0.5, c.y - bh * 0.5, bw, bh, Some(WHITE), Some((INK, 0.25)));
            pdf.text(Face::Body, size, c.x, c.y + cap * 0.5, Align::Center, INK, &t);
            pdf.link(c.x - fw * 0.5, c.y - fh * 0.5, fw, fh, first + i - 1);
        }
        let notes = [
            format!("The number in each field is the page that shows its tiles at {}. Each page covers {} × {} cm.", self.scale_text(), cm(self.plan.w), cm(self.plan.h)),
            "The colours and the number of tiles for every page are listed from page 2.".to_string(),
            "Print on A4 at 100 % (“actual size”), not “fit to page”. The 5 cm bar on each layout page shows whether the size is right.".to_string(),
        ];
        for (i, t) in notes.iter().enumerate() {
            pdf.text(Face::Body, 9.0, MARGIN, o.y + h + 8.0 + i as f32 * 5.0, Align::Left, INK, t);
        }
        self.footer(pdf, doc);
    }

    /// The colours, then the tiles of each colour for every page.
    fn lists(&self, pdf: &mut Pdf, doc: &Document, first: usize) {
        const BOTTOM: f32 = PAGE_H - 16.0;
        pdf.add_page();
        pdf.text(Face::Heading, 20.0, MARGIN, 19.0, Align::Left, INK, "Colours");
        let info = format!("{}, cut from about {}. Add a few spare tiles for breakage.", plural(self.pieces.len(), "piece"), plural(self.list.stock_total(), "stock tile"));
        pdf.text(Face::Body, 9.5, MARGIN, 25.5, Align::Left, DIM, &info);
        let xs = [MARGIN, MARGIN + 14.0, MARGIN + 28.0, MARGIN + 112.0, MARGIN + 124.0];
        let heads = |pdf: &mut Pdf, y: f32| {
            for (x, a, t) in [(xs[0], Align::Left, "Letter"), (xs[2], Align::Left, "Colour"), (xs[3], Align::Right, "Pieces"), (xs[4], Align::Left, "Stock tiles to prepare")] {
                pdf.text(Face::Body, 8.5, x, y, a, DIM, t);
            }
            pdf.line(v2(MARGIN, y + 2.0), v2(RIGHT, y + 2.0), RULE, 0.25);
        };
        let mut y = 34.0;
        heads(pdf, y);
        y += 2.0;
        for c in &self.colours {
            let h = (c.stock.len() as f32 * 4.6 + 2.6).max(7.2);
            if y + h > BOTTOM {
                self.footer(pdf, doc);
                pdf.add_page();
                y = 18.0;
                heads(pdf, y);
                y += 2.0;
            }
            let b = y + 4.9;
            pdf.text(Face::Body, 11.0, xs[0], b, Align::Left, INK, &c.code);
            pdf.rect(xs[1], y + 1.1, 10.0, 5.0, Some(c.rgb), Some((RULE, 0.2)));
            let name = pdf.fit_text(Face::Body, 10.0, &c.name, 64.0);
            pdf.text(Face::Body, 10.0, xs[2], b, Align::Left, INK, &name);
            pdf.text(Face::Body, 10.0, xs[3], b, Align::Right, INK, &thousands(c.pieces));
            for (i, s) in c.stock.iter().enumerate() {
                pdf.text(Face::Body, 10.0, xs[4], b + i as f32 * 4.6, Align::Left, INK, s);
            }
            y += h;
            pdf.line(v2(MARGIN, y), v2(RIGHT, y), RULE, 0.12);
        }

        // Tiles per page: one line per field, at most 12 colours side by side.
        const PER_BLOCK: usize = 12;
        const ROW: f32 = 6.0;
        let idx: Vec<usize> = (0..self.colours.len()).collect();
        let blocks: Vec<&[usize]> = idx.chunks(PER_BLOCK).collect();
        for (bi, block) in blocks.iter().enumerate() {
            // A table that fits on one page is kept together; a longer one starts on a new page.
            y += 14.0;
            if y + 15.0 + ROW * (self.plan.pages() + 1) as f32 > BOTTOM {
                self.footer(pdf, doc);
                pdf.add_page();
                y = 19.0;
            }
            let part = if blocks.len() > 1 { format!(" ({} of {})", bi + 1, blocks.len()) } else { String::new() };
            pdf.text(Face::Heading, 16.0, MARGIN, y, Align::Left, INK, &format!("Tiles for each page{part}"));
            y += 5.0;
            let cx = |i: usize| MARGIN + 20.0 + 12.5 * (i as f32 + 1.0);
            let total_x = RIGHT - 1.5;
            let head = |pdf: &mut Pdf, y: f32| {
                pdf.text(Face::Body, 8.5, MARGIN + 1.5, y + 7.5, Align::Left, DIM, "Page");
                for (i, ci) in block.iter().enumerate() {
                    let c = &self.colours[*ci];
                    pdf.rect(cx(i) - 9.0, y, 9.0, 3.6, Some(c.rgb), Some((RULE, 0.2)));
                    pdf.text(Face::Body, 9.5, cx(i), y + 7.8, Align::Right, INK, &c.code);
                }
                pdf.text(Face::Body, 8.5, total_x, y + 7.5, Align::Right, DIM, if blocks.len() > 1 { "All colours" } else { "Total" });
                pdf.line(v2(MARGIN, y + 9.6), v2(RIGHT, y + 9.6), RULE, 0.3);
            };
            head(pdf, y);
            y += 9.8;
            for f in 0..=self.plan.pages() {
                if y + ROW > BOTTOM {
                    self.footer(pdf, doc);
                    pdf.add_page();
                    y = 14.0;
                    head(pdf, y);
                    y += 9.8;
                }
                let last = f == self.plan.pages();
                if last {
                    pdf.line(v2(MARGIN, y), v2(RIGHT, y), INK, 0.3);
                } else if f % 2 == 1 {
                    pdf.rect(MARGIN, y, RIGHT - MARGIN, ROW, Some(SOFT), None);
                }
                let b = y + 4.2;
                let label = if last { "Total".to_string() } else { (first + f).to_string() };
                pdf.text(Face::Body, 9.5, MARGIN + 1.5, b, Align::Left, INK, &label);
                let mut cell = |x: f32, n: usize| match n {
                    0 => pdf.text(Face::Body, 9.0, x, b, Align::Right, RULE, "–"),
                    _ => pdf.text(Face::Body, 9.0, x, b, Align::Right, INK, &thousands(n)),
                };
                for (i, ci) in block.iter().enumerate() {
                    cell(cx(i), if last { self.colours[*ci].pieces } else { self.counts[f][*ci] });
                }
                cell(total_x, if last { self.pieces.len() } else { self.counts[f].iter().sum() });
                if !last {
                    pdf.link(MARGIN, y, RIGHT - MARGIN, ROW, first + f - 1);
                }
                y += ROW;
            }
        }
        self.footer(pdf, doc);
    }

    /// The layout page of one field; `near` = the pieces on it and in the strip around it.
    fn field_page(&self, pdf: &mut Pdf, doc: &Document, f: usize, first: usize, near: &[&Piece]) {
        pdf.add_page();
        let pl = &self.plan;
        let k = 1.0 / pl.reduce;
        let (w, h) = (pl.w * k, pl.h * k);
        let org = pl.origin(f);
        let o = v2((PAGE_W - w) * 0.5, 25.0 + BLEED);
        let (col, row) = (f % pl.cols, f / pl.cols);

        pdf.text(Face::Heading, 18.0, MARGIN, 16.0, Align::Left, INK, &format!("Page {}", first + f));
        let pos = format!(
            "{} – {} cm from the left, {} – {} cm from the top  ·  {}  ·  {}",
            cm(org.x),
            cm(org.x + pl.w),
            cm(org.y),
            cm(org.y + pl.h),
            plural(self.counts[f].iter().sum(), "tile"),
            self.scale_text()
        );
        pdf.text(Face::Body, 8.5, MARGIN, 21.5, Align::Left, DIM, &pos);

        // Where this field lies on the board.
        let mk = (34.0 / doc.width_mm).min(14.0 / doc.height_mm);
        let mo = v2(RIGHT - doc.width_mm * mk, 7.5);
        pdf.rect(mo.x + org.x * mk, mo.y + org.y * mk, pl.w * mk, pl.h * mk, Some(ACCENT), None);
        for c in 0..=pl.cols {
            let x = mo.x + c as f32 * pl.w * mk;
            pdf.line(v2(x, mo.y), v2(x, mo.y + doc.height_mm * mk), DIM, 0.12);
        }
        for r in 0..=pl.rows {
            let y = mo.y + r as f32 * pl.h * mk;
            pdf.line(v2(mo.x, y), v2(mo.x + doc.width_mm * mk, y), DIM, 0.12);
        }

        // The tiles: neighbours pale, then the tiles of this page with their letters.
        let to = |p: V2| o + (p - org) * k;
        pdf.clip(o.x - BLEED, o.y - BLEED, w + 2.0 * BLEED, h + 2.0 * BLEED);
        for p in near.iter().filter(|p| p.field != f) {
            let pts: Vec<V2> = p.poly.iter().map(|q| to(*q)).collect();
            pdf.polygon(&pts, Some(pale(self.colours[p.colour].rgb)), Some((RULE, 0.1)));
        }
        let own = || near.iter().filter(|p| p.field == f);
        for p in own() {
            let pts: Vec<V2> = p.poly.iter().map(|q| to(*q)).collect();
            pdf.polygon(&pts, Some(self.colours[p.colour].rgb), Some((INK, 0.12)));
        }
        pdf.unclip();

        // The field: dashed towards other pages, solid at the edge of the board.
        let corner = [o, v2(o.x + w, o.y), v2(o.x + w, o.y + h), v2(o.x, o.y + h)];
        let next = [
            (row > 0).then(|| f - pl.cols),
            (col + 1 < pl.cols).then_some(f + 1),
            (row + 1 < pl.rows).then_some(f + pl.cols),
            (col > 0).then(|| f - 1),
        ];
        let out = [v2(0.0, -1.0), v2(1.0, 0.0), v2(0.0, 1.0), v2(-1.0, 0.0)];
        for i in 0..4 {
            let (a, b) = (corner[i], corner[(i + 1) % 4]);
            match next[i] {
                Some(n) => {
                    pdf.line(a, b, WHITE, 0.7);
                    pdf.dash(2.0);
                    pdf.line(a, b, ACCENT, 0.35);
                    pdf.dash(0.0);
                    // The neighbouring page, in the strip outside the field.
                    let t = format!("p. {}", first + n);
                    let m = a.lerp(b, 0.5) + out[i] * (BLEED * 0.5);
                    let tw = pdf.text_width(Face::Body, 7.0, &t) + 1.0;
                    pdf.rect(m.x - tw * 0.5, m.y - 1.7, tw, 3.4, Some(WHITE), None);
                    pdf.text(Face::Body, 7.0, m.x, m.y + 0.9, Align::Center, ACCENT, &t);
                    pdf.link(m.x - 4.0, m.y - 3.0, 8.0, 6.0, first + n - 1);
                }
                None => pdf.line(a, b, INK, 0.5),
            }
        }

        // The letters: the largest that fit in the circle around the centre of each tile.
        for p in own() {
            let c = &self.colours[p.colour];
            let pts: Vec<V2> = p.poly.iter().map(|q| to(*q)).collect();
            let m = to(p.centre);
            let r = if point_in_polygon(m, &pts) { dist_point_polyline(m, &pts, true) } else { 0.0 };
            let (tw, th) = (pdf.text_width(Face::Body, 10.0, &c.code), pdf.cap_height(Face::Body, 10.0));
            let size = (10.0 * r * 0.92 / (0.5 * (tw * tw + th * th).sqrt())).min(9.0);
            if size >= 3.0 {
                let y = m.y + pdf.cap_height(Face::Body, size) * 0.5;
                pdf.text(Face::Body, size, m.x, y, Align::Center, ink_on(c.rgb), &c.code);
            }
        }

        // Legend: the colours of this page with their counts.
        const ACROSS: usize = 10;
        let used: Vec<usize> = (0..self.colours.len()).filter(|c| self.counts[f][*c] > 0).collect();
        let room = if used.len() > 3 * ACROSS { 3 * ACROSS - 1 } else { used.len() };
        let place = |i: usize| (MARGIN + (i % ACROSS) as f32 * 19.0, 270.5 + (i / ACROSS) as f32 * 5.6);
        for (i, ci) in used.iter().take(room).enumerate() {
            let (c, (x, y)) = (&self.colours[*ci], place(i));
            pdf.rect(x, y, 6.2, 4.2, Some(c.rgb), Some((RULE, 0.15)));
            pdf.text(Face::Body, 8.0, x + 3.1, y + 3.1, Align::Center, ink_on(c.rgb), &c.code);
            pdf.text(Face::Body, 8.5, x + 7.4, y + 3.2, Align::Left, INK, &thousands(self.counts[f][*ci]));
        }
        if room < used.len() {
            let (x, y) = place(room);
            pdf.text(Face::Body, 8.0, x, y + 3.2, Align::Left, DIM, &format!("+{} more", used.len() - room));
        }

        // The bar to check the print size.
        let (x, y) = (PAGE_W * 0.5 + 12.0, PAGE_H - 8.0);
        pdf.line(v2(x, y), v2(x + 50.0, y), INK, 0.25);
        for t in [0.0, 50.0] {
            pdf.line(v2(x + t, y - 1.2), v2(x + t, y + 1.2), INK, 0.25);
        }
        pdf.text(Face::Body, 7.0, x - 1.5, y + 0.9, Align::Right, DIM, "5 cm when printed at 100 %");
        self.footer(pdf, doc);
    }
}

/// The building guide of a design as a PDF file. `reduce`: 1 = actual size, 2 = half size.
pub fn building_guide(doc: &Document, reduce: f32, tolerance: f32) -> Vec<u8> {
    let g = Guide::new(doc, reduce, tolerance);
    let mut pdf = Pdf::new(&format!("{} – building guide", doc.name));
    // The length of the lists decides the page numbers, so they are laid out once to count them.
    g.lists(&mut pdf, doc, 1);
    let first = 2 + pdf.page_count();
    pdf.clear();
    g.overview(&mut pdf, doc, first);
    g.lists(&mut pdf, doc, first);
    // Which pieces each page shows: its own and those in the strip around it.
    let mut near: Vec<Vec<&Piece>> = vec![Vec::new(); g.plan.pages()];
    let b = v2(BLEED, BLEED) * reduce;
    let cols = g.plan.cols;
    for p in &g.pieces {
        let bb = Bounds::of(&p.poly);
        let (a, z) = (g.plan.field(bb.min - b), g.plan.field(bb.max + b));
        for row in a / cols..=z / cols {
            for col in a % cols..=z % cols {
                near[row * cols + col].push(p);
            }
        }
    }
    for (f, n) in near.iter().enumerate() {
        g.field_page(&mut pdf, doc, f, first, n);
    }
    pdf.finish()
}

impl MosaicApp {
    /// Ask for a file and write the building guide (PDF).
    pub fn export_guide(&mut self) {
        if self.doc.tessera_count() == 0 {
            self.flash("No tiles yet: lay some first");
            return;
        }
        let Some(path) = rfd::FileDialog::new().add_filter("PDF document", &["pdf"]).set_file_name(format!("{} building guide.pdf", self.doc.name)).save_file() else {
            return;
        };
        let reduce = if self.tile_list.guide_half { 2.0 } else { 1.0 };
        match std::fs::write(&path, building_guide(&self.doc, reduce, self.tile_list.tolerance)) {
            Ok(()) => self.flash(format!("Building guide saved to {}", path.display())),
            Err(e) => self.flash(format!("Could not save the building guide: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        let mut d = Document { name: "Würfel & Meer".into(), width_mm: 400.0, height_mm: 300.0, ..Default::default() };
        for i in 0..20 {
            let y = 10.0 + i as f32 * 14.0;
            let base = if i % 3 == 0 { Rgb(20, 60, 160) } else { Rgb(240, 225, 190) };
            let src = ColorSource { mode: ColorMode::Manual, base, ..Default::default() };
            d.add_row(RowKind::Polyline, vec![v2(2.0, y), v2(398.0, y)], false, RowParams::default(), None, &src);
        }
        d
    }

    #[test]
    fn codes() {
        let c: Vec<String> = [0, 25, 26, 51, 52, 701, 702].iter().map(|i| letters(*i)).collect();
        assert_eq!(c, ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }

    #[test]
    fn fields_fit_on_a4() {
        for (w, h) in [(180.0, 228.0), (800.0, 800.0), (181.0, 50.0), (2000.0, 1234.0)] {
            for reduce in [1.0, 2.0] {
                let p = Plan::new(&Document { width_mm: w, height_mm: h, ..Default::default() }, reduce);
                assert!(p.w / reduce <= FIELD_W + 0.2 && p.h / reduce <= FIELD_H + 0.3, "{p:?}");
                assert!((p.w * p.cols as f32 - w).abs() < 0.01 && (p.h * p.rows as f32 - h).abs() < 0.01);
            }
        }
        assert_eq!(Plan::new(&Document { width_mm: 180.0, height_mm: 228.0, ..Default::default() }, 1.0).pages(), 1);
    }

    #[test]
    fn every_tile_is_counted_once() {
        let mut d = doc();
        let n = d.tessera_count();
        let g = Guide::new(&d, 1.0, 8.0);
        assert_eq!(g.pieces.len(), n);
        assert_eq!(g.counts.iter().flatten().sum::<usize>(), n);
        for (i, c) in g.colours.iter().enumerate() {
            assert_eq!(g.counts.iter().map(|f| f[i]).sum::<usize>(), c.pieces);
        }
        assert_eq!(g.colours.len(), 2);
        // Tiles off the board are left out.
        d.add_row(RowKind::Polyline, vec![v2(2.0, 400.0), v2(398.0, 400.0)], false, RowParams::default(), None, &ColorSource::default());
        assert!(d.tessera_count() > n);
        assert_eq!(Guide::new(&d, 1.0, 8.0).pieces.len(), n);
    }

    #[test]
    fn pdf_is_well_formed() {
        let b = building_guide(&doc(), 1.0, 8.0);
        let s = String::from_utf8_lossy(&b);
        assert!(s.starts_with("%PDF-1.5") && s.ends_with("%%EOF\n"));
        // Overview, one list page, 3 × 2 fields; all A4.
        assert!(s.contains("/Count 8 "));
        assert_eq!(s.matches("/MediaBox [0 0 595.28 841.89]").count(), 8);
        // The cross-reference table points at the objects.
        let find = |pat: &[u8]| b.windows(pat.len()).rposition(|w| w == pat).unwrap();
        let start = find(b"startxref\n") + 10;
        let xref: usize = std::str::from_utf8(&b[start..]).unwrap().lines().next().unwrap().parse().unwrap();
        assert_eq!(&b[xref..xref + 4], b"xref");
        let table = std::str::from_utf8(&b[xref..find(b"trailer")]).unwrap();
        for (i, l) in table.lines().skip(3).enumerate() {
            let off: usize = l[..10].parse().unwrap();
            assert!(b[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
        }
    }

    /// Writes guides to look at: MOSAIC_DOC (a .mosaic or autosave file) or a simple design.
    #[test]
    #[ignore]
    fn scenario_guide() {
        let d = match std::env::var_os("MOSAIC_DOC") {
            Some(p) => {
                let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
                if v.get("doc").is_some() {
                    v = v["doc"].take();
                }
                serde_json::from_value(v).unwrap()
            }
            None => doc(),
        };
        let out = std::env::var_os("MOSAIC_SHOTS").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        for (n, r) in [("guide-full.pdf", 1.0), ("guide-half.pdf", 2.0)] {
            let t = std::time::Instant::now();
            let b = building_guide(&d, r, 8.0);
            println!("{n}: {} KB in {:.2} s, {:?}", b.len() / 1024, t.elapsed().as_secs_f32(), Plan::new(&d, r));
            std::fs::write(out.join(n), b).unwrap();
        }
    }
}
