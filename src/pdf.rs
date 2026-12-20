//! A small PDF writer: A4 portrait pages with vector shapes and text in the app's own fonts
//! (embedded). Coordinates are millimetres from the top left corner of the page.

use crate::geom::{v2, V2};
use crate::model::Rgb;
use flate2::{write::ZlibEncoder, Compression};
use skrifa::{
    instance::{LocationRef, Size},
    FontRef, MetadataProvider,
};
use std::fmt::Write as _;
use std::io::Write as _;

pub const PAGE_W: f32 = 210.0;
pub const PAGE_H: f32 = 297.0;
/// Points per millimetre.
const K: f32 = 72.0 / 25.4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    Heading,
    Body,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One embedded font with the advance widths of the WinAnsi characters (1/1000 em).
struct Font {
    data: &'static [u8],
    name: &'static str,
    widths: [f32; 256],
    ascent: f32,
    descent: f32,
    cap: f32,
    bbox: [f32; 4],
}

/// Characters of the WinAnsi code page outside Latin-1.
const SPECIAL: [(char, u8); 14] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('„', 0x84),
    ('…', 0x85),
    ('Š', 0x8a),
    ('Ž', 0x8e),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('š', 0x9a),
];

fn encode(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c as u32 {
            0x20..=0x7e | 0xa0..=0xff => c as u32 as u8,
            _ => SPECIAL.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or(b'?'),
        })
        .collect()
}

fn decode(b: u8) -> Option<char> {
    match b {
        0x20..=0x7e | 0xa0..=0xff => Some(b as char),
        _ => SPECIAL.iter().find(|x| x.1 == b).map(|x| x.0),
    }
}

impl Font {
    fn new(data: &'static [u8], name: &'static str) -> Font {
        let f = FontRef::new(data).expect("bundled font");
        let m = f.metrics(Size::unscaled(), LocationRef::default());
        let k = 1000.0 / m.units_per_em as f32;
        let (map, gm) = (f.charmap(), f.glyph_metrics(Size::unscaled(), LocationRef::default()));
        let mut widths = [0.0; 256];
        for b in 0..=255u8 {
            if let Some(g) = decode(b).and_then(|c| map.map(c)) {
                widths[b as usize] = gm.advance_width(g).unwrap_or(0.0) * k;
            }
        }
        let bb = m.bounds.unwrap_or_default();
        Font {
            data,
            name,
            widths,
            ascent: m.ascent * k,
            descent: m.descent * k,
            cap: m.cap_height.unwrap_or(m.ascent * 0.7) * k,
            bbox: [bb.x_min * k, bb.y_min * k, bb.x_max * k, bb.y_max * k],
        }
    }
}

#[derive(Default)]
struct Page {
    body: String,
    /// Clickable areas (x, y, w, h in mm) that jump to a page (index from 0).
    links: Vec<([f32; 4], usize)>,
}

pub struct Pdf {
    fonts: [Font; 2],
    pages: Vec<Page>,
    title: String,
}

impl Pdf {
    pub fn new(title: &str) -> Pdf {
        Pdf {
            fonts: [Font::new(crate::theme::MARCELLUS, "Marcellus-Regular"), Font::new(crate::theme::DM_SANS, "DMSans-Regular")],
            pages: Vec::new(),
            title: title.to_string(),
        }
    }

    pub fn add_page(&mut self) {
        self.pages.push(Page::default());
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Drop all pages.
    pub fn clear(&mut self) {
        self.pages.clear();
    }

    fn out(&mut self) -> &mut String {
        &mut self.pages.last_mut().expect("a page").body
    }

    fn rgb(c: Rgb) -> String {
        format!("{:.3} {:.3} {:.3}", c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0)
    }

    /// A filled and / or outlined polygon (line width in mm).
    pub fn polygon(&mut self, pts: &[V2], fill: Option<Rgb>, stroke: Option<(Rgb, f32)>) {
        if pts.len() < 2 || (fill.is_none() && stroke.is_none()) {
            return;
        }
        let o = self.out();
        if let Some(c) = fill {
            let _ = write!(o, "{} rg ", Self::rgb(c));
        }
        if let Some((c, w)) = stroke {
            let _ = write!(o, "{} RG {:.3} w ", Self::rgb(c), w * K);
        }
        for (i, p) in pts.iter().enumerate() {
            let _ = write!(o, "{:.2} {:.2} {} ", p.x * K, (PAGE_H - p.y) * K, if i == 0 { "m" } else { "l" });
        }
        let op = match (fill.is_some(), stroke.is_some()) {
            (true, true) => "b",
            (true, false) => "f",
            _ => "s",
        };
        let _ = writeln!(o, "{op}");
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Option<Rgb>, stroke: Option<(Rgb, f32)>) {
        self.polygon(&[v2(x, y), v2(x + w, y), v2(x + w, y + h), v2(x, y + h)], fill, stroke);
    }

    pub fn line(&mut self, a: V2, b: V2, c: Rgb, w: f32) {
        let (ay, by) = ((PAGE_H - a.y) * K, (PAGE_H - b.y) * K);
        let _ = writeln!(self.out(), "{} RG {:.3} w {:.2} {:.2} m {:.2} {:.2} l S", Self::rgb(c), w * K, a.x * K, ay, b.x * K, by);
    }

    /// Dashes for the following lines (mm); 0 = solid.
    pub fn dash(&mut self, mm: f32) {
        let o = self.out();
        let _ = if mm > 0.0 { writeln!(o, "[{:.2}] 0 d", mm * K) } else { writeln!(o, "[] 0 d") };
    }

    /// Draw only inside the rectangle until `unclip`.
    pub fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let _ = writeln!(self.out(), "q {:.2} {:.2} {:.2} {:.2} re W n", x * K, (PAGE_H - y - h) * K, w * K, h * K);
    }

    pub fn unclip(&mut self) {
        let _ = writeln!(self.out(), "Q");
    }

    /// Width in mm of a text at `size` points.
    pub fn text_width(&self, face: Face, size: f32, s: &str) -> f32 {
        let f = &self.fonts[face as usize];
        encode(s).iter().map(|b| f.widths[*b as usize]).sum::<f32>() / 1000.0 * size / K
    }

    /// Height in mm of a capital letter at `size` points.
    pub fn cap_height(&self, face: Face, size: f32) -> f32 {
        self.fonts[face as usize].cap / 1000.0 * size / K
    }

    /// Text at `size` points with its baseline at `y`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, face: Face, size: f32, x: f32, y: f32, align: Align, c: Rgb, s: &str) {
        let w = self.text_width(face, size, s);
        let x = match align {
            Align::Left => x,
            Align::Center => x - w * 0.5,
            Align::Right => x - w,
        };
        let hex: String = encode(s).iter().map(|b| format!("{b:02x}")).collect();
        let _ = writeln!(self.out(), "{} rg BT /F{} {:.2} Tf {:.2} {:.2} Td <{}> Tj ET", Self::rgb(c), face as usize, size, x * K, (PAGE_H - y) * K, hex);
    }

    /// The text cut to `max` mm, with "…" when it is too long.
    pub fn fit_text(&self, face: Face, size: f32, s: &str, max: f32) -> String {
        if self.text_width(face, size, s) <= max {
            return s.to_string();
        }
        let mut t = s.to_string();
        while t.pop().is_some() {
            let c = format!("{}…", t.trim_end());
            if self.text_width(face, size, &c) <= max {
                return c;
            }
        }
        String::new()
    }

    /// A clickable area that jumps to page index `page`.
    pub fn link(&mut self, x: f32, y: f32, w: f32, h: f32, page: usize) {
        self.pages.last_mut().expect("a page").links.push(([x, y, w, h], page));
    }

    /// The finished file.
    pub fn finish(self) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offs: Vec<usize> = Vec::new();
        let mut obj = |out: &mut Vec<u8>, dict: String, stream: Option<&[u8]>| {
            offs.push(out.len());
            let _ = writeln!(out, "{} 0 obj", offs.len());
            match stream {
                Some(d) => {
                    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
                    let _ = e.write_all(d);
                    let z = e.finish().unwrap_or_default();
                    let _ = write!(out, "<< {dict} /Filter /FlateDecode /Length {} >>\nstream\n", z.len());
                    out.extend_from_slice(&z);
                    out.extend_from_slice(b"\nendstream");
                }
                None => out.extend_from_slice(dict.as_bytes()),
            }
            out.extend_from_slice(b"\nendobj\n");
        };
        // 1 catalog, 2 page tree, 3 info, 4–9 fonts (file, descriptor, font), then content + page.
        let page_id = |i: usize| 11 + 2 * i;
        // PrintScaling None: viewers print at 100 % unless told otherwise.
        obj(&mut out, "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None /DisplayDocTitle true >> >>".into(), None);
        let kids: Vec<String> = (0..self.pages.len()).map(|i| format!("{} 0 R", page_id(i))).collect();
        obj(&mut out, format!("<< /Type /Pages /Count {} /Kids [{}] >>", self.pages.len(), kids.join(" ")), None);
        let title: String = std::iter::once(0xfeffu16).chain(self.title.encode_utf16()).map(|u| format!("{u:04x}")).collect();
        obj(&mut out, format!("<< /Title <{title}> /Creator (MosaicCraft) >>"), None);
        for (i, f) in self.fonts.iter().enumerate() {
            let base = 4 + 3 * i;
            obj(&mut out, format!("/Length1 {}", f.data.len()), Some(f.data));
            let b = f.bbox;
            obj(
                &mut out,
                format!(
                    "<< /Type /FontDescriptor /FontName /{} /Flags 32 /FontBBox [{:.0} {:.0} {:.0} {:.0}] /ItalicAngle 0 /Ascent {:.0} /Descent {:.0} /CapHeight {:.0} /StemV 80 /FontFile2 {base} 0 R >>",
                    f.name, b[0], b[1], b[2], b[3], f.ascent, f.descent, f.cap
                ),
                None,
            );
            let widths: Vec<String> = f.widths[32..].iter().map(|w| format!("{w:.0}")).collect();
            obj(
                &mut out,
                format!(
                    "<< /Type /Font /Subtype /TrueType /BaseFont /{} /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {} 0 R >>",
                    f.name,
                    widths.join(" "),
                    base + 1
                ),
                None,
            );
        }
        for (i, p) in self.pages.iter().enumerate() {
            obj(&mut out, String::new(), Some(p.body.as_bytes()));
            let mut annots = String::new();
            for ([x, y, w, h], t) in p.links.iter().filter(|l| l.1 < self.pages.len()) {
                let (x0, y0, x1, y1) = (x * K, (PAGE_H - y - h) * K, (x + w) * K, (PAGE_H - y) * K);
                let _ = write!(annots, "<< /Type /Annot /Subtype /Link /Border [0 0 0] /Rect [{x0:.1} {y0:.1} {x1:.1} {y1:.1}] /Dest [{} 0 R /Fit] >> ", page_id(*t));
            }
            obj(
                &mut out,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F0 6 0 R /F1 9 0 R >> >> /Contents {} 0 R /Annots [{annots}] >>",
                    PAGE_W * K,
                    PAGE_H * K,
                    page_id(i) - 1
                ),
                None,
            );
        }
        let xref = out.len();
        let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1);
        for o in &offs {
            let _ = write!(out, "{o:010} 00000 n \n");
        }
        let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", offs.len() + 1);
        out
    }
}
