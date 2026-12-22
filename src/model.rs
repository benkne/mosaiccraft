//! The mosaic document and the engine that lays tesserae along rows.

use crate::geom::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(s: &str) -> Rgb {
        let s = s.trim_start_matches('#');
        let v = u32::from_str_radix(s, 16).unwrap_or(0);
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    pub fn shade(self, f: f32) -> Rgb {
        let m = |c: u8| -> u8 {
            let c = c as f32;
            let r = if f >= 0.0 { c + (255.0 - c) * f } else { c * (1.0 + f) };
            r.round().clamp(0.0, 255.0) as u8
        };
        Rgb(m(self.0), m(self.1), m(self.2))
    }
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
    /// The special tile this colour stands for, if any (see `Finish`).
    pub fn finish(self) -> Option<Finish> {
        Finish::ALL.into_iter().find(|f| f.color() == self)
    }
    /// "Gold", or the hex code of an ordinary colour.
    pub fn name(self) -> String {
        self.finish().map(|f| f.label().to_string()).unwrap_or_else(|| self.to_hex())
    }
    /// For computed colours (from a picture, or averaged): never a special tile by accident.
    pub fn plain(self) -> Rgb {
        if self.finish().is_some() { Rgb(self.0, self.1, self.2 ^ 1) } else { self }
    }
}

/// Special tiles that reflect. Each is kept as one reserved colour value, so designs, palettes
/// and all the colour tools handle them like any other colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Gold,
    Silver,
    Mirror,
}

impl Finish {
    pub const ALL: [Finish; 3] = [Finish::Gold, Finish::Silver, Finish::Mirror];
    pub fn color(self) -> Rgb {
        match self {
            Finish::Gold => Rgb(0xd1, 0xa1, 0x35),
            Finish::Silver => Rgb(0xb7, 0xba, 0xbf),
            Finish::Mirror => Rgb(0xd5, 0xe3, 0xe9),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Finish::Gold => "Gold",
            Finish::Silver => "Silver",
            Finish::Mirror => "Mirror",
        }
    }
}

/// What a tile is made of: decides its surface pattern (veins, grain, bubbles), gloss, edges and
/// colour variation, in the Design view and in the realistic Preview. Each colour of the palette
/// can have its own; colours without one use the document's default (`Document::texture`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    GlassSmalti,
    VitreousGlass,
    GlazedCeramic,
    MatteStone,
    Marble,
    Travertine,
}

impl Material {
    pub const ALL: [Material; 6] = [Material::GlassSmalti, Material::VitreousGlass, Material::GlazedCeramic, Material::MatteStone, Material::Marble, Material::Travertine];

    pub fn label(self) -> &'static str {
        match self {
            Material::GlassSmalti => "Glass smalti",
            Material::VitreousGlass => "Vitreous glass",
            Material::GlazedCeramic => "Glazed ceramic",
            Material::MatteStone => "Stone",
            Material::Marble => "Marble",
            Material::Travertine => "Travertine",
        }
    }

    /// Short name for small buttons.
    pub fn short(self) -> &'static str {
        match self {
            Material::GlassSmalti => "Smalti",
            Material::VitreousGlass => "Glass",
            Material::GlazedCeramic => "Ceramic",
            Material::MatteStone => "Stone",
            Material::Marble => "Marble",
            Material::Travertine => "Travertine",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Material::GlassSmalti => "Hand-cut enamel glass: uneven, pitted, glossy faces with small bubbles, every piece set at its own angle",
            Material::VitreousGlass => "Pressed glass tiles: flat glossy tops with bevelled edges and fine sparkling flecks",
            Material::GlazedCeramic => "Ceramic with a glaze: smooth, satin to glossy, rounded edges",
            Material::MatteStone => "Natural stone or unglazed ceramic: matte, grainy and speckled, more colour variation",
            Material::Marble => "Honed marble: veins and soft clouds running through each piece, a gentle sheen",
            Material::Travertine => "Travertine: layered bands and small open pores, matte",
        }
    }

    /// Name in palette files.
    pub fn key(self) -> &'static str {
        match self {
            Material::GlassSmalti => "smalti",
            Material::VitreousGlass => "vitreous_glass",
            Material::GlazedCeramic => "ceramic",
            Material::MatteStone => "stone",
            Material::Marble => "marble",
            Material::Travertine => "travertine",
        }
    }

    /// Read a palette file's texture name (also the labels and a few common words).
    pub fn from_key(s: &str) -> Option<Material> {
        let k = s.trim().to_lowercase().replace([' ', '-'], "_");
        Material::ALL.into_iter().find(|m| m.key() == k || m.label().to_lowercase().replace(' ', "_") == k).or(match k.as_str() {
            "glass" | "vitreous" => Some(Material::VitreousGlass),
            "glass_smalti" | "enamel" => Some(Material::GlassSmalti),
            "glazed_ceramic" | "porcelain" => Some(Material::GlazedCeramic),
            "matte_stone" | "natural_stone" | "limestone" | "granite" => Some(Material::MatteStone),
            _ => None,
        })
    }
}

impl Default for Material {
    fn default() -> Self {
        Material::GlassSmalti
    }
}

/// Which texture each tile colour has: its own (exact, or that of the palette colour it is a
/// shade of) or the document's default.
pub struct TextureOf<'a> {
    textures: &'a std::collections::BTreeMap<String, Material>,
    palette: Vec<(Rgb, [f32; 3])>,
    default: Material,
    cache: std::cell::RefCell<std::collections::HashMap<Rgb, Material>>,
}

impl TextureOf<'_> {
    /// Colours this close (ΔE) to a palette colour count as a shade of it.
    const SHADE_DE: f32 = 12.0;

    pub fn get(&self, c: Rgb) -> Material {
        if let Some(m) = self.cache.borrow().get(&c) {
            return *m;
        }
        let m = self.textures.get(&c.to_hex()).copied().unwrap_or_else(|| {
            let l = to_lab(c);
            let near = self.palette.iter().map(|(p, pl)| (*p, lab_dist2(l, *pl))).min_by(|a, b| a.1.total_cmp(&b.1));
            match near {
                Some((p, d2)) if d2 <= Self::SHADE_DE * Self::SHADE_DE => self.textures.get(&p.to_hex()).copied().unwrap_or(self.default),
                _ => self.default,
            }
        });
        self.cache.borrow_mut().insert(c, m);
        m
    }
}

/// Tiny deterministic random generator (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Uniform in [-1, 1).
    pub fn sym(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    Manual,
    Random,
    Shades,
    /// Each tessera takes the colour of the reference photo underneath it.
    Photo,
}

impl ColorMode {
    pub const ALL: [ColorMode; 4] = [ColorMode::Manual, ColorMode::Photo, ColorMode::Random, ColorMode::Shades];
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Manual => "Manual",
            ColorMode::Random => "Random",
            ColorMode::Shades => "Shades",
            ColorMode::Photo => "From photo",
        }
    }
}

/// Approximate CIE L*a*b* (D65) for perceptual colour distances.
pub fn to_lab(c: Rgb) -> [f32; 3] {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(c.0), lin(c.1), lin(c.2));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The palette colour that looks closest to `c`.
/// The closest ordinary colour; gold, silver and mirror are only ever chosen by hand.
pub fn nearest_in_palette(c: Rgb, palette: &[Rgb]) -> Rgb {
    let l = to_lab(c);
    palette
        .iter()
        .copied()
        .filter(|p| p.finish().is_none())
        .min_by(|a, b| lab_dist2(to_lab(*a), l).partial_cmp(&lab_dist2(to_lab(*b), l)).unwrap())
        .unwrap_or(c)
}

/// The special tiles that look like one of these colours (within the tolerance of the tile list).
pub fn finishes_like(colors: &[Rgb]) -> Vec<Finish> {
    let near = |f: &Finish| colors.iter().any(|c| lab_dist2(to_lab(*c), to_lab(f.color())) <= 8.0 * 8.0);
    Finish::ALL.into_iter().filter(near).collect()
}

/// The pixels of the reference photo, kept for reading colours.
#[derive(Clone, Debug)]
pub struct PhotoPixels {
    pub w: u32,
    pub h: u32,
    /// RGB, row by row.
    pub rgb: Vec<u8>,
}

impl PhotoPixels {
    fn px(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.w + x) * 3) as usize;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    /// The photo pixel under a board point, if the point is on the photo.
    pub fn at(&self, r: &ReferenceImage, p: V2) -> Option<[u8; 3]> {
        if self.w == 0 || self.h == 0 || r.width_mm <= 0.0 {
            return None;
        }
        let h_mm = r.width_mm * self.h as f32 / self.w as f32;
        let u = (p.x - r.offset.x) / r.width_mm;
        let v = (p.y - r.offset.y) / h_mm;
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        Some(self.px((u * self.w as f32) as u32, (v * self.h as f32) as u32))
    }

    /// Average photo colour over a polygon (sampled on a small grid inside it).
    pub fn average(&self, r: &ReferenceImage, poly: &[V2]) -> Option<Rgb> {
        if poly.is_empty() {
            return None;
        }
        let b = Bounds::of(poly);
        let n = 7;
        let mut acc = [0.0f32; 3];
        let mut count = 0.0;
        for iy in 0..n {
            for ix in 0..n {
                let p = v2(
                    b.min.x + (b.max.x - b.min.x) * (ix as f32 + 0.5) / n as f32,
                    b.min.y + (b.max.y - b.min.y) * (iy as f32 + 0.5) / n as f32,
                );
                if poly.len() >= 3 && !point_in_polygon(p, poly) {
                    continue;
                }
                if let Some(c) = self.at(r, p) {
                    // Average in linear light so dark and bright details mix like paint.
                    for k in 0..3 {
                        let v = c[k] as f32 / 255.0;
                        acc[k] += v * v;
                    }
                    count += 1.0;
                }
            }
        }
        if count == 0.0 {
            // Very thin pieces: fall back to the centre.
            let c = self.at(r, centroid(poly))?;
            return Some(Rgb(c[0], c[1], c[2]));
        }
        let m = |k: usize| ((acc[k] / count).sqrt() * 255.0).round().clamp(0.0, 255.0) as u8;
        Some(Rgb(m(0), m(1), m(2)))
    }

    /// Average colour in a small circle around a point (the eyedropper).
    pub fn around(&self, r: &ReferenceImage, c: V2, radius: f32) -> Option<Rgb> {
        let poly = ellipse(c, radius.max(0.2), radius.max(0.2), 12);
        self.average(r, &poly)
    }

    /// The main colours of the part of the photo that lies on the board (k-means in Lab).
    pub fn main_colors(&self, r: &ReferenceImage, board: Bounds, k: usize) -> Vec<Rgb> {
        let mut samples: Vec<Rgb> = Vec::new();
        let step = ((self.w as f32 * self.h as f32 / 6000.0).sqrt()).max(1.0);
        let h_mm = r.width_mm * self.h as f32 / self.w.max(1) as f32;
        let mut y = 0.0f32;
        while y < self.h as f32 {
            let mut x = 0.0f32;
            while x < self.w as f32 {
                let p = v2(r.offset.x + x / self.w as f32 * r.width_mm, r.offset.y + y / self.h as f32 * h_mm);
                if board.contains(p) {
                    let c = self.px(x as u32, y as u32);
                    samples.push(Rgb(c[0], c[1], c[2]));
                }
                x += step;
            }
            y += step;
        }
        kmeans_colors(&samples, k)
    }
}

/// Group colours into `k` clusters and return the cluster colours, light to dark.
pub fn kmeans_colors(samples: &[Rgb], k: usize) -> Vec<Rgb> {
    if samples.is_empty() || k == 0 {
        return Vec::new();
    }
    let labs: Vec<[f32; 3]> = samples.iter().map(|c| to_lab(*c)).collect();
    // Start from spread-out samples (farthest-point seeding).
    let mut centers: Vec<[f32; 3]> = vec![labs[labs.len() / 2]];
    while centers.len() < k.min(labs.len()) {
        let far = labs
            .iter()
            .max_by(|a, b| {
                let da = centers.iter().map(|c| lab_dist2(**a, *c)).fold(f32::MAX, f32::min);
                let db = centers.iter().map(|c| lab_dist2(**b, *c)).fold(f32::MAX, f32::min);
                da.partial_cmp(&db).unwrap()
            })
            .copied()
            .unwrap();
        if centers.iter().any(|c| lab_dist2(*c, far) < 1e-3) {
            break;
        }
        centers.push(far);
    }
    let mut assign = vec![0usize; labs.len()];
    for _ in 0..12 {
        for (i, l) in labs.iter().enumerate() {
            assign[i] = (0..centers.len()).min_by(|a, b| lab_dist2(*l, centers[*a]).partial_cmp(&lab_dist2(*l, centers[*b])).unwrap()).unwrap();
        }
        for (ci, c) in centers.iter_mut().enumerate() {
            let mut s = [0.0f32; 3];
            let mut n = 0.0;
            for (i, l) in labs.iter().enumerate() {
                if assign[i] == ci {
                    for k in 0..3 {
                        s[k] += l[k];
                    }
                    n += 1.0;
                }
            }
            if n > 0.0 {
                *c = [s[0] / n, s[1] / n, s[2] / n];
            }
        }
    }
    // Report the real sample nearest to each centre, so colours exist in the photo.
    let mut out: Vec<Rgb> = Vec::new();
    for (ci, c) in centers.iter().enumerate() {
        if !assign.contains(&ci) {
            continue;
        }
        let best = (0..labs.len()).filter(|i| assign[*i] == ci).min_by(|a, b| lab_dist2(labs[*a], *c).partial_cmp(&lab_dist2(labs[*b], *c)).unwrap());
        if let Some(i) = best {
            if !out.contains(&samples[i]) {
                out.push(samples[i]);
            }
        }
    }
    out.sort_by(|a, b| to_lab(*b)[0].partial_cmp(&to_lab(*a)[0]).unwrap());
    out
}

/// How tesserae are cut and laid along a row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowParams {
    /// Nominal tessera length along the row (mm).
    pub length: f32,
    /// Nominal tessera width across the row (mm).
    pub width: f32,
    /// Gap (grout) between neighbouring tesserae (mm).
    pub gap: f32,
    pub length_min: f32,
    pub length_max: f32,
    pub width_min: f32,
    pub width_max: f32,
    /// 0..1 â€“ how much each piece may vary inside [min, max].
    pub irregularity: f32,
    pub taper_start: bool,
    pub taper_end: bool,
    pub auto_trim: bool,
    /// Side whose edge stays straight when piece widths vary: +1 left, -1 right, 0 centred.
    /// Rows laid against a neighbour keep the edge that faces it straight, as a mosaicist does.
    #[serde(default)]
    pub anchor: f32,
}

impl Default for RowParams {
    fn default() -> Self {
        RowParams {
            length: 10.0,
            width: 10.0,
            gap: 1.5,
            length_min: 7.0,
            length_max: 10.0,
            width_min: 7.0,
            width_max: 10.0,
            irregularity: 0.25,
            taper_start: false,
            taper_end: false,
            auto_trim: true,
            anchor: 0.0,
        }
    }
}

impl RowParams {
    pub fn spacing(&self) -> f32 {
        self.width + self.gap
    }
    /// The tile size (`length` × `width`) is the stock tile: no piece is larger. Pieces vary
    /// between the minimum and that size; `length_max` / `width_max` always equal it.
    pub fn clamp(&mut self) {
        self.length = self.length.clamp(1.0, 500.0);
        self.width = self.width.clamp(1.0, 500.0);
        self.length_min = self.length_min.clamp(1.0, self.length);
        self.width_min = self.width_min.clamp(1.0, self.width);
        self.length_max = self.length;
        self.width_max = self.width;
        self.gap = self.gap.clamp(0.0, 50.0);
        self.irregularity = self.irregularity.clamp(0.0, 1.0);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tessera {
    pub poly: Vec<V2>,
    /// Index into the row's colour list (stable across regeneration).
    pub slot: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowKind {
    /// A freehand row: the control points are smoothed with a spline.
    Stroke,
    /// A row generated by a fill or generator: the control points are a polyline.
    Polyline,
    /// A single tessera: ctrl = [centre, point along its length direction].
    Single,
    /// Pieces cut to fit a gap (filler pieces): their shapes are kept as they are and only
    /// their colours follow the photo again.
    Cut,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub kind: RowKind,
    pub ctrl: Vec<V2>,
    pub closed: bool,
    pub params: RowParams,
    pub seed: u64,
    pub colors: Vec<Rgb>,
    pub base_color: Rgb,
    pub tesserae: Vec<Tessera>,
    /// Shape this row is trimmed to.
    pub clip: Option<u64>,
    /// True once single tesserae were moved by hand: regeneration would lose that work.
    pub baked: bool,
    /// Colours come from the reference photo (Some(match to palette)); re-read when the row is laid again.
    #[serde(default)]
    pub photo_snap: Option<bool>,
}

impl Row {
    pub fn path(&self) -> Vec<V2> {
        match self.kind {
            RowKind::Stroke => {
                if self.closed && self.ctrl.len() > 2 {
                    let mut c = self.ctrl.clone();
                    c.push(self.ctrl[0]);
                    catmull_rom(&c, 8)
                } else {
                    catmull_rom(&self.ctrl, 8)
                }
            }
            RowKind::Polyline | RowKind::Single | RowKind::Cut => {
                let mut c = self.ctrl.clone();
                if self.closed && c.len() > 2 {
                    c.push(c[0]);
                }
                c
            }
        }
    }

    pub fn bounds(&self) -> Bounds {
        let mut pts: Vec<V2> = Vec::new();
        for t in &self.tesserae {
            pts.extend_from_slice(&t.poly);
        }
        if pts.is_empty() {
            pts = self.ctrl.clone();
        }
        Bounds::of(&pts)
    }

    pub fn color_of(&self, t: &Tessera) -> Rgb {
        self.colors.get(t.slot).copied().unwrap_or(self.base_color)
    }

    pub fn transform(&mut self, f: &dyn Fn(V2) -> V2) {
        for p in &mut self.ctrl {
            *p = f(*p);
        }
        for t in &mut self.tesserae {
            for p in &mut t.poly {
                *p = f(*p);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Polygon,
    Freehand,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Shape {
    pub id: u64,
    pub kind: ShapeKind,
    pub poly: Vec<V2>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Guide {
    pub id: u64,
    pub pts: Vec<V2>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<Rgb>,
    /// Optional names / supplier codes of the colours, by hex ("#3d6b55" → "Jade · G-112").
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,
    /// Textures of the colours that have their own, by hex ("#f4f1ea" → Marble).
    #[serde(default)]
    pub textures: std::collections::BTreeMap<String, Material>,
}

impl Palette {
    pub fn new(name: impl Into<String>, colors: Vec<Rgb>) -> Palette {
        Palette { name: name.into(), colors, labels: Default::default(), textures: Default::default() }
    }
    /// The same palette with one texture for every colour.
    pub fn with_texture(mut self, m: Material) -> Palette {
        for c in &self.colors {
            self.textures.insert(c.to_hex(), m);
        }
        self
    }
    /// The texture a colour was given, if any.
    pub fn texture(&self, c: Rgb) -> Option<Material> {
        self.textures.get(&c.to_hex()).copied()
    }
    pub fn set_texture(&mut self, c: Rgb, m: Option<Material>) {
        match m {
            Some(m) => self.textures.insert(c.to_hex(), m),
            None => self.textures.remove(&c.to_hex()),
        };
    }
    /// The name of a colour, if the palette has one.
    pub fn label(&self, c: Rgb) -> Option<&str> {
        self.labels.get(&c.to_hex()).map(|s| s.as_str()).or(c.finish().map(Finish::label))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReferenceImage {
    pub path: String,
    pub opacity: f32,
    /// Top-left position in mm.
    pub offset: V2,
    /// Width in mm (height follows the picture's proportions).
    pub width_mm: f32,
    pub visible: bool,
    pub on_top: bool,
    /// Mirror / rotate / colour enhancement of the picture (see `refimage`).
    #[serde(default)]
    pub adjust: crate::refimage::RefAdjust,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub name: String,
    pub width_mm: f32,
    pub height_mm: f32,
    pub grout: Rgb,
    pub board: Rgb,
    pub rows: Vec<Row>,
    pub shapes: Vec<Shape>,
    pub guides: Vec<Guide>,
    pub palette: Palette,
    pub reference: Option<ReferenceImage>,
    pub next_id: u64,
    #[serde(default = "default_dpi")]
    pub dpi: u32,
    /// Texture of the tiles whose colour has none of its own (see `Palette::textures`).
    #[serde(default)]
    pub texture: Material,
    /// Pixels of the reference photo (loaded by the app, not saved in the file).
    #[serde(skip)]
    pub photo: Option<std::sync::Arc<PhotoPixels>>,
}

fn default_dpi() -> u32 {
    150
}

pub fn palette_presets() -> Vec<Palette> {
    let p = |name: &str, hexes: &[&str]| Palette::new(name, hexes.iter().map(|h| Rgb::hex(h)).collect());
    let mut v = vec![
        p(
            "Atelier",
            &[
                "#f6ead2", "#e6d9bb", "#d7bd8f", "#c79a52", "#9b6a3e", "#f1c6a2", "#e9a37b", "#c46f55",
                "#a24c3a", "#6b4033", "#f2d3d1", "#d59a9b", "#d86c6c", "#ad4552", "#7a3a48", "#e6dcef",
                "#c8b2d9", "#a585bd", "#7c5c94", "#5b4570", "#d6ecf0", "#a9cde0", "#7aa2c4", "#3f6aa0",
                "#2f4b72", "#d4efe2", "#9fc9b8", "#5f8f7e", "#3e6b55", "#2a3f33",
            ],
        ),
        p(
            "Byzantine",
            &[
                "#2b1810", "#120f0d", "#8a2b1d", "#ece4da", "#d9a33a", "#b8862b", "#f3d27a", "#5d7f63",
                "#2f5a4a", "#7aa9b3", "#244a6b", "#c9b7a0", "#9c8670", "#6d5847", "#e8c4a8",
            ],
        ),
        p(
            "Marble",
            &[
                "#f4f1ea", "#e3ddd2", "#cfc5b4", "#b7a891", "#9a8a72", "#7a6a55", "#d8c7b0", "#c9a98a",
                "#a97d62", "#8b5a45", "#5f4134", "#3b2d26", "#b9b9b3", "#8e9290", "#5a605e",
            ],
        ),
        p(
            "Venetian glass",
            &[
                "#ffffff", "#ffd84a", "#ff9f1c", "#e63946", "#b5179e", "#7209b7", "#3a0ca3", "#4361ee",
                "#4cc9f0", "#2a9d8f", "#52b788", "#1b4332", "#000000", "#c0c0c0", "#d4af37",
            ],
        ),
    ];
    // Real ranges come in one material: the presets carry it as the texture of their colours.
    for pal in &mut v {
        let m = match pal.name.as_str() {
            "Byzantine" => Some(Material::GlassSmalti),
            "Marble" => Some(Material::Marble),
            "Venetian glass" => Some(Material::VitreousGlass),
            _ => None,
        };
        if let Some(m) = m {
            *pal = std::mem::replace(pal, Palette::new("", Vec::new())).with_texture(m);
        }
    }
    // Natural stone: travertine in the warm light tones, matte stone for the rest.
    let mut stone = p(
        "Stone & travertine",
        &[
            "#efe6d6", "#e4d5bc", "#d6c09f", "#c8ab85", "#b79470", "#9c7b5c", "#7d6650", "#a3a49c", "#7f837d", "#5c615e",
            "#3f4442", "#b46f4c", "#8e4f3a", "#c9b27c", "#6f7a5a",
        ],
    )
    .with_texture(Material::MatteStone);
    for h in ["#efe6d6", "#e4d5bc", "#d6c09f", "#c8ab85", "#b79470"] {
        stone.textures.insert(h.to_string(), Material::Travertine);
    }
    v.push(stone);
    v
}

impl Default for Document {
    fn default() -> Self {
        Document {
            name: "Untitled".to_string(),
            width_mm: 1000.0,
            height_mm: 800.0,
            grout: Rgb::hex("#4b5355"),
            board: Rgb::hex("#495152"),
            rows: Vec::new(),
            shapes: Vec::new(),
            guides: Vec::new(),
            palette: palette_presets().remove(0),
            reference: None,
            next_id: 1,
            dpi: 150,
            texture: Material::GlassSmalti,
            photo: None,
        }
    }
}

pub struct ColorSource<'a> {
    pub mode: ColorMode,
    pub base: Rgb,
    pub palette: &'a [Rgb],
    /// The reference photo and where it lies, for `ColorMode::Photo`.
    pub photo: Option<(&'a PhotoPixels, &'a ReferenceImage)>,
    /// Photo colours are replaced by the closest palette colour (the tesserae you own).
    pub snap: bool,
}

impl Default for ColorSource<'_> {
    fn default() -> Self {
        ColorSource { mode: ColorMode::Manual, base: Rgb(0, 0, 0), palette: &[], photo: None, snap: false }
    }
}

impl ColorSource<'_> {
    /// Colour for one tessera; `poly` is its outline (needed for photo colours).
    pub fn pick_for(&self, rng: &mut Rng, poly: Option<&[V2]>) -> Rgb {
        match self.mode {
            ColorMode::Manual => self.base,
            ColorMode::Random => {
                // Gold, silver and mirror are placed by hand, not scattered.
                let real: Vec<Rgb> = self.palette.iter().copied().filter(|c| c.finish().is_none()).collect();
                if real.is_empty() {
                    self.base
                } else {
                    real[(rng.next_u64() % real.len() as u64) as usize]
                }
            }
            // Gold, silver and mirror have no shades.
            ColorMode::Shades if self.base.finish().is_some() => self.base,
            ColorMode::Shades => self.base.shade(rng.sym() * 0.12).plain(),
            ColorMode::Photo => {
                let c = match (self.photo, poly) {
                    (Some((px, r)), Some(poly)) => px.average(r, poly).map(Rgb::plain).unwrap_or(self.base),
                    _ => self.base,
                };
                if self.snap && !self.palette.is_empty() {
                    nearest_in_palette(c, self.palette)
                } else {
                    c
                }
            }
        }
    }
}

impl Document {
    /// Looks up the texture of tile colours (see `TextureOf`).
    pub fn texture_of(&self) -> TextureOf<'_> {
        TextureOf {
            textures: &self.palette.textures,
            palette: self.palette.colors.iter().filter(|c| c.finish().is_none()).map(|c| (*c, to_lab(*c))).collect(),
            default: self.texture,
            cache: Default::default(),
        }
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn tessera_count(&self) -> usize {
        self.rows.iter().map(|r| r.tesserae.len()).sum()
    }

    pub fn row_index(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }

    pub fn shape(&self, id: u64) -> Option<&Shape> {
        self.shapes.iter().find(|s| s.id == id)
    }

    pub fn board_poly(&self) -> Vec<V2> {
        vec![v2(0.0, 0.0), v2(self.width_mm, 0.0), v2(self.width_mm, self.height_mm), v2(0.0, self.height_mm)]
    }

    /// Add a row, generate its tesserae and colour them.
    pub fn add_row(&mut self, kind: RowKind, ctrl: Vec<V2>, closed: bool, params: RowParams, clip: Option<u64>, colors: &ColorSource) -> u64 {
        let id = self.new_id();
        let seed = id.wrapping_mul(7919) ^ 0xA5A5;
        let row = Row {
            id,
            kind,
            ctrl,
            closed,
            params,
            seed,
            colors: Vec::new(),
            base_color: colors.base,
            tesserae: Vec::new(),
            clip,
            baked: false,
            photo_snap: if colors.mode == ColorMode::Photo { Some(colors.snap) } else { None },
        };
        self.rows.push(row);
        let idx = self.rows.len() - 1;
        self.regenerate(idx, Some(colors));
        if self.rows[idx].tesserae.is_empty() {
            self.rows.remove(idx);
            return 0;
        }
        id
    }

    /// Cut the existing tesserae that a new row lies on, so the new row shows in full
    /// (like nipping the old pieces back to make room).
    pub fn carve_around(&mut self, new_id: u64) {
        let Some(idx) = self.row_index(new_id) else { return };
        let gap = self.rows[idx].params.gap;
        let hulls: Vec<(Bounds, Vec<V2>)> = self.rows[idx].tesserae.iter().map(|t| (Bounds::of(&t.poly), convex_hull(&t.poly))).collect();
        let nb = self.rows[idx].bounds();
        let grown = Bounds { min: nb.min - v2(gap, gap), max: nb.max + v2(gap, gap) };
        for j in 0..self.rows.len() {
            if j == idx || !self.rows[j].bounds().overlaps(&grown) {
                continue;
            }
            let mut changed = false;
            let tiles = std::mem::take(&mut self.rows[j].tesserae);
            self.rows[j].tesserae = tiles
                .into_iter()
                .filter_map(|t| {
                    let orig = t.poly.clone();
                    let r = trim_against(t, &hulls, gap);
                    if r.as_ref().map(|x| x.poly != orig).unwrap_or(true) {
                        changed = true;
                    }
                    r
                })
                .collect();
            if changed {
                self.rows[j].baked = true;
            }
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
    }

    /// Add a group of pieces cut to fit (see `RowKind::Cut`); their colours come from `colors`.
    pub fn add_cut_row(&mut self, pieces: Vec<Vec<V2>>, params: RowParams, clip: Option<u64>, colors: &ColorSource) -> u64 {
        if pieces.is_empty() {
            return 0;
        }
        let id = self.new_id();
        // No cut piece is larger than the tiles it is cut from.
        let tesserae: Vec<Tessera> = pieces
            .into_iter()
            .map(|poly| fit_in_tile(poly, params.length, params.width))
            .filter(|poly| poly.len() >= 3 && area(poly) > 0.3)
            .enumerate()
            .map(|(slot, poly)| Tessera { poly, slot })
            .collect();
        self.rows.push(Row {
            id,
            kind: RowKind::Cut,
            ctrl: Vec::new(),
            closed: false,
            params,
            seed: id.wrapping_mul(7919) ^ 0xA5A5,
            colors: Vec::new(),
            base_color: colors.base,
            tesserae,
            clip,
            baked: false,
            photo_snap: if colors.mode == ColorMode::Photo { Some(colors.snap) } else { None },
        });
        let idx = self.rows.len() - 1;
        self.regenerate(idx, Some(colors));
        id
    }

    /// Remove (`color` None) or recolour the tesserae under a round brush at `p`.
    /// Returns how many pieces changed.
    pub fn brush_at(&mut self, p: V2, radius: f32, color: Option<Rgb>) -> usize {
        let reach = Bounds { min: p - v2(radius, radius), max: p + v2(radius, radius) };
        let mut changed = 0;
        for r in &mut self.rows {
            let rb = r.bounds();
            if !rb.overlaps(&reach) {
                continue;
            }
            let hit = |t: &Tessera| centroid(&t.poly).dist(p) <= radius || point_in_polygon(p, &t.poly);
            match color {
                None => {
                    let before = r.tesserae.len();
                    r.tesserae.retain(|t| !hit(t));
                    if r.tesserae.len() != before {
                        changed += before - r.tesserae.len();
                        r.baked = true;
                    }
                }
                Some(c) => {
                    let slots: Vec<usize> = r.tesserae.iter().filter(|t| hit(t)).map(|t| t.slot).collect();
                    for s in slots {
                        if r.colors.len() <= s {
                            let b = r.base_color;
                            r.colors.resize(s + 1, b);
                        }
                        if r.colors[s] != c {
                            r.colors[s] = c;
                            changed += 1;
                            // Painted by hand: keep these colours when the row is laid again.
                            r.photo_snap = None;
                        }
                    }
                }
            }
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
        changed
    }

    /// Remove the tesserae whose centre lies inside a polygon.
    pub fn clear_inside(&mut self, poly: &[V2]) -> usize {
        let mut removed = 0;
        for r in &mut self.rows {
            let before = r.tesserae.len();
            r.tesserae.retain(|t| !point_in_polygon(centroid(&t.poly), poly));
            if r.tesserae.len() != before {
                removed += before - r.tesserae.len();
                r.baked = true;
            }
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
        removed
    }

    /// Re-lay the tesserae of one row from its path and parameters,
    /// then trim them to its shape and against the rows laid before it.
    pub fn regenerate(&mut self, idx: usize, colors: Option<&ColorSource>) {
        let row = &self.rows[idx];
        let path = row.path();
        let mut rng = Rng::new(row.seed);
        let cut = row.kind == RowKind::Cut;
        let mut tiles: Vec<Tessera> = match row.kind {
            RowKind::Single => single_tessera(&row.ctrl, &row.params),
            // Pieces cut to fit keep their shapes; only their colours are read again.
            RowKind::Cut => row.tesserae.clone(),
            _ => lay_along(&path, row.closed, &row.params, &mut rng),
        };

        // Trim to the shape the row belongs to.
        if let (Some(clip_id), false) = (row.clip, cut) {
            let shape_poly = if clip_id == u64::MAX {
                Some(self.board_poly())
            } else {
                self.shape(clip_id).map(|s| s.poly.clone())
            };
            if let Some(sp) = shape_poly {
                tiles = tiles
                    .into_iter()
                    .filter_map(|t| {
                        let a0 = area(&t.poly);
                        let cut = clip_by_convex(&sp, &t.poly);
                        if cut.len() >= 3 && area(&cut) > a0 * 0.2 {
                            Some(Tessera { poly: cut, slot: t.slot })
                        } else {
                            None
                        }
                    })
                    .collect();
            }
        }

        // A row never overlaps itself: where its path loops over itself or curls tightly,
        // later pieces are trimmed against the earlier pieces of the same row.
        if !cut && row.kind != RowKind::Single && tiles.len() > 1 {
            tiles = trim_self(tiles, row.params.gap);
        }

        // Automatic trim against earlier rows.
        if row.params.auto_trim && !cut && !tiles.is_empty() {
            let gap = row.params.gap;
            // Only the pieces near the new ones can touch them.
            let mut pts: Vec<V2> = Vec::new();
            for t in &tiles {
                pts.extend_from_slice(&t.poly);
            }
            let nb = Bounds::of(&pts);
            let m = gap + 0.5;
            let grown = Bounds { min: nb.min - v2(m, m), max: nb.max + v2(m, m) };
            let earlier: Vec<(Bounds, Vec<V2>)> = self.rows[..idx]
                .iter()
                .filter(|r| r.bounds().overlaps(&grown))
                .flat_map(|r| r.tesserae.iter())
                .filter_map(|t| {
                    let b = Bounds::of(&t.poly);
                    b.overlaps(&grown).then(|| (b, convex_hull(&t.poly)))
                })
                .collect();
            tiles = tiles
                .into_iter()
                .filter_map(|t| trim_against(t, &earlier, gap))
                .collect();
        }

        // Colours: keep what each slot had, add new ones as needed.
        let max_slot = tiles.iter().map(|t| t.slot + 1).max().unwrap_or(0);
        let photo = match (self.rows[idx].photo_snap, &self.photo, &self.reference) {
            (Some(snap), Some(px), Some(r)) => Some((snap, px.clone(), r.clone(), self.palette.colors.clone())),
            _ => None,
        };
        let row = &mut self.rows[idx];
        if let Some((snap, px, r, pal)) = photo {
            // Photo rows read their colours again wherever the pieces now lie.
            if row.colors.len() < max_slot {
                let b = row.base_color;
                row.colors.resize(max_slot, b);
            }
            for t in &tiles {
                let c = px.average(&r, &t.poly).unwrap_or(row.base_color);
                row.colors[t.slot] = if snap && !pal.is_empty() { nearest_in_palette(c, &pal) } else { c.plain() };
            }
        } else if row.colors.len() < max_slot {
            let mut crng = Rng::new(row.seed ^ 0xC0105);
            for _ in 0..row.colors.len() {
                crng.next_u64();
            }
            let fallback = ColorSource { mode: ColorMode::Manual, base: row.base_color, ..Default::default() };
            let src = colors.unwrap_or(&fallback);
            while row.colors.len() < max_slot {
                let slot = row.colors.len();
                let poly = tiles.iter().find(|t| t.slot == slot).map(|t| t.poly.as_slice());
                row.colors.push(src.pick_for(&mut crng, poly));
            }
        }
        row.tesserae = tiles;
        row.baked = false;
    }

    /// Regenerate every row in order (used after big edits and by the "Trim" command).
    pub fn regenerate_all(&mut self) {
        for i in 0..self.rows.len() {
            if !self.rows[i].baked {
                self.regenerate(i, None);
            }
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
    }

    /// After row `id` was edited (reshaped, resized, laid again, moved): make sure none of its
    /// pieces overlaps another piece. `make_room`: the other pieces are nipped back (as when the
    /// row was drawn over them); otherwise later auto-trim rows are laid again and the edited row
    /// gives way to every piece that is still in its way.
    pub fn settle_row(&mut self, id: u64, make_room: bool) {
        let Some(idx) = self.row_index(id) else { return };
        if make_room {
            self.carve_around(id);
            return;
        }
        self.regenerate_after(idx);
        let Some(idx) = self.row_index(id) else { return };
        let gap = self.rows[idx].params.gap;
        let nb = self.rows[idx].bounds();
        let grown = Bounds { min: nb.min - v2(gap + 0.5, gap + 0.5), max: nb.max + v2(gap + 0.5, gap + 0.5) };
        let others: Vec<(Bounds, Vec<V2>)> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(j, r)| *j != idx && r.bounds().overlaps(&grown))
            .flat_map(|(_, r)| r.tesserae.iter())
            .filter_map(|t| {
                let b = Bounds::of(&t.poly);
                b.overlaps(&grown).then(|| (b, convex_hull(&t.poly)))
            })
            .collect();
        if others.is_empty() {
            return;
        }
        let tiles = std::mem::take(&mut self.rows[idx].tesserae);
        let before: Vec<Vec<V2>> = tiles.iter().map(|t| t.poly.clone()).collect();
        let after: Vec<Tessera> = tiles.into_iter().filter_map(|t| trim_against(t, &others, gap)).collect();
        let changed = after.len() != before.len() || after.iter().zip(&before).any(|(a, b)| a.poly != *b);
        self.rows[idx].tesserae = after;
        if changed {
            self.rows[idx].baked = true;
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
    }

    /// After single pieces were moved by hand: they give way to the pieces around them.
    /// Returns false when a piece had to be removed (tile indices of its row changed).
    pub fn settle_tiles(&mut self, tiles: &[(u64, usize)]) -> bool {
        let mut stable = true;
        let mut remove: Vec<(usize, usize)> = Vec::new();
        for &(id, ti) in tiles {
            let Some(i) = self.row_index(id) else { continue };
            let Some(t) = self.rows[i].tesserae.get(ti).cloned() else { continue };
            let gap = self.rows[i].params.gap;
            let tb = Bounds::of(&t.poly);
            let grown = Bounds { min: tb.min - v2(gap + 0.5, gap + 0.5), max: tb.max + v2(gap + 0.5, gap + 0.5) };
            let others: Vec<(Bounds, Vec<V2>)> = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.bounds().overlaps(&grown))
                .flat_map(|(j, r)| r.tesserae.iter().enumerate().map(move |(k, t)| (j, k, t)))
                .filter(|(j, k, _)| !(*j == i && *k == ti))
                .filter_map(|(_, _, o)| {
                    let b = Bounds::of(&o.poly);
                    b.overlaps(&grown).then(|| (b, convex_hull(&o.poly)))
                })
                .collect();
            match trim_against(t.clone(), &others, gap) {
                Some(n) => {
                    if n.poly != t.poly {
                        self.rows[i].tesserae[ti] = n;
                        self.rows[i].baked = true;
                    }
                }
                None => remove.push((i, ti)),
            }
        }
        remove.sort_unstable_by(|a, b| b.cmp(a));
        for (i, ti) in remove {
            self.rows[i].tesserae.remove(ti);
            self.rows[i].baked = true;
            stable = false;
        }
        self.rows.retain(|r| !r.tesserae.is_empty());
        stable
    }

    /// Regenerate the rows laid after `idx` that overlap it, so their trims follow the edit.
    pub fn regenerate_after(&mut self, idx: usize) {
        if idx >= self.rows.len() {
            return;
        }
        let b = self.rows[idx].bounds();
        for j in idx + 1..self.rows.len() {
            if !self.rows[j].baked && self.rows[j].params.auto_trim && self.rows[j].bounds().overlaps(&b) {
                self.regenerate(j, None);
            }
        }
    }
}

/// Tesserae outlines in a coarse grid, for quick "is this point on a piece?" questions.
pub struct TileGrid {
    cell: f32,
    hulls: Vec<(Bounds, Vec<V2>)>,
    cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

impl TileGrid {
    pub fn new(hulls: Vec<(Bounds, Vec<V2>)>, cell: f32) -> TileGrid {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> = std::collections::HashMap::new();
        for (i, (b, _)) in hulls.iter().enumerate() {
            let (x0, y0) = ((b.min.x / cell).floor() as i32, (b.min.y / cell).floor() as i32);
            let (x1, y1) = ((b.max.x / cell).floor() as i32, (b.max.y / cell).floor() as i32);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    cells.entry((x, y)).or_default().push(i);
                }
            }
        }
        TileGrid { cell, hulls, cells }
    }
    pub fn inside(&self, q: V2) -> bool {
        let key = ((q.x / self.cell).floor() as i32, (q.y / self.cell).floor() as i32);
        self.cells.get(&key).map(|v| v.iter().any(|&i| self.hulls[i].0.contains(q) && point_in_polygon(q, &self.hulls[i].1))).unwrap_or(false)
    }
}

/// How a new row was laid against its neighbours.
#[derive(Clone, Debug, PartialEq)]
pub struct Hug {
    pub path: Vec<V2>,
    /// +1 when the neighbour is on the left of the row, -1 on the right, 0 none or both.
    pub side: f32,
    /// Share of the row (0..1) that follows a neighbour.
    pub share: f32,
}

/// Move a freshly drawn row so it lies one gap away from the rows beside it, the way a mosaicist
/// sets each row tight against the last. Only parts that run roughly alongside a neighbour move:
/// where the row crosses other rows or runs free it stays where it was drawn.
/// The centre line of a row already laid, with how far its pieces reach on each side.
pub struct RowLine {
    pub pts: Vec<V2>,
    pub tans: Vec<V2>,
    pub half_left: f32,
    pub half_right: f32,
    /// How wide the row is at each point compared with its middle (pointed ends narrow).
    pub widths: Vec<f32>,
}

impl RowLine {
    pub fn of(r: &Row) -> Option<RowLine> {
        if r.kind == RowKind::Single || r.tesserae.is_empty() {
            return None;
        }
        let pts = resample(&r.path(), 1.0);
        if pts.len() < 2 {
            return None;
        }
        let tans = tangents(&pts, false);
        let p = &r.params;
        let half = p.width * 0.5;
        // The free side of an anchored row varies; on average it reaches a little further.
        let free = half;
        let (half_left, half_right) = if p.anchor > 0.0 {
            (half, free)
        } else if p.anchor < 0.0 {
            (free, half)
        } else {
            (half, half)
        };
        // Same narrowing as `lay_along`, by distance from a pointed end in piece lengths.
        let piece = p.length + p.gap;
        let profile = |s: f32| -> f32 {
            let k = s / piece.max(0.5);
            let stops = [(0.0, 0.0), (1.0, 0.62), (2.0, 0.8), (3.0, 0.93), (4.0, 1.0)];
            for w in stops.windows(2) {
                if k <= w[1].0 {
                    let t = (k - w[0].0) / (w[1].0 - w[0].0);
                    return w[0].1 + (w[1].1 - w[0].1) * t;
                }
            }
            1.0
        };
        let total = polyline_length(&pts);
        let mut s = 0.0;
        let mut widths = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            if i > 0 {
                s += pts[i].dist(pts[i - 1]);
            }
            let mut f: f32 = 1.0;
            if p.taper_start && !r.closed {
                f = f.min(profile(s));
            }
            if p.taper_end && !r.closed {
                f = f.min(profile(total - s));
            }
            widths.push(f);
        }
        Some(RowLine { pts, tans, half_left, half_right, widths })
    }
}

/// Move a freshly drawn row so it lies one gap away from the rows beside it, the way a mosaicist
/// sets each row tight against the last. Only parts that run roughly alongside a neighbour move:
/// where the row crosses other rows or runs free it stays where it was drawn.
/// The neighbour is followed along its smooth centre line, not piece by piece, so the new row
/// stays smooth; `grid` tells where the neighbour's pieces really are.
pub fn hug_path(path: &[V2], p: &RowParams, lines: &[RowLine], grid: &TileGrid) -> Hug {
    let none = Hug { path: path.to_vec(), side: 0.0, share: 0.0 };
    if lines.is_empty() || path.len() < 2 {
        return none;
    }
    let pts = resample(path, 1.0);
    let n = pts.len();
    if n < 4 {
        return none;
    }
    // Drawn over a tiled area rather than beside a row: the rows underneath must not pull the
    // new one about, it goes where it was drawn.
    let covered = pts.iter().filter(|q| grid.inside(**q)).count();
    if covered as f32 > n as f32 * 0.4 {
        return none;
    }
    // Normals from a smoothed copy so hand tremor does not swing them.
    let tans = tangents(&smooth(&pts, 4, false), false);
    let norms: Vec<V2> = tans.iter().map(|t| t.perp()).collect();
    let want = p.width * 0.5 + p.gap;
    let reach = want + p.width * 0.9;
    let max_half = lines.iter().map(|l| l.half_left.max(l.half_right)).fold(0.0, f32::max);
    let look = reach + max_half + 1.0;

    // Bucket the neighbours' centre-line points.
    let cell = look.max(4.0);
    let key = |q: V2| ((q.x / cell).floor() as i32, (q.y / cell).floor() as i32);
    let mut buckets: std::collections::HashMap<(i32, i32), Vec<(usize, usize)>> = std::collections::HashMap::new();
    for (li, l) in lines.iter().enumerate() {
        for (k, q) in l.pts.iter().enumerate() {
            buckets.entry(key(*q)).or_default().push((li, k));
        }
    }
    // For each point of the new row: the nearest point of each neighbour running alongside it.
    // (point index, line, nearest index, signed distance from the line's centre)
    let mut near: Vec<(usize, usize, usize, f32)> = Vec::new();
    let mut best: Vec<(f32, usize)> = vec![(f32::MAX, 0); lines.len()];
    for i in 0..n {
        let q = pts[i];
        let (cx, cy) = key(q);
        for b in best.iter_mut() {
            *b = (f32::MAX, 0);
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = buckets.get(&(cx + dx, cy + dy)) {
                    for &(li, k) in v {
                        let d = lines[li].pts[k].dist(q);
                        if d < best[li].0 {
                            best[li] = (d, k);
                        }
                    }
                }
            }
        }
        for (li, &(d, k)) in best.iter().enumerate() {
            if d > look {
                continue;
            }
            let l = &lines[li];
            // Only a neighbour running alongside (within about 30°) is followed; crossed rows are not.
            if l.tans[k].dot(tans[i]).abs() < 0.86 {
                continue;
            }
            let lateral = (q - l.pts[k]).dot(l.tans[k].perp());
            near.push((i, li, k, lateral));
        }
    }
    // Which side of each neighbour the new row is on, by majority, so a stretch drawn
    // on top of the neighbour still moves out the right way.
    let mut votes = vec![0.0f32; lines.len()];
    // A row that the stroke runs across, from one side to the other, is not followed either.
    let mut beyond = vec![[false; 2]; lines.len()];
    for &(_, li, _, lat) in &near {
        votes[li] += lat.clamp(-3.0, 3.0);
        if lat > lines[li].half_left {
            beyond[li][0] = true;
        } else if lat < -lines[li].half_right {
            beyond[li][1] = true;
        }
    }
    near.retain(|&(_, li, _, _)| beyond[li] != [true; 2]);
    // Signed distance to the neighbour's facing edge on each side (negative: overlapping it).
    let mut dist: [Vec<Option<f32>>; 2] = [vec![None; n], vec![None; n]];
    for &(i, li, k, lat) in &near {
        let l = &lines[li];
        let m = if votes[li] >= 0.0 { 1.0 } else { -1.0 };
        // Along a neighbour's pointed end its edge turns in fast; the new row keeps its course there.
        if l.widths[k] < 0.97 {
            continue;
        }
        let half = if m > 0.0 { l.half_left } else { l.half_right };
        let d = m * lat - half;
        if d > reach || d < -(half + p.width * 0.5) {
            continue;
        }
        let ln = l.tans[k].perp();
        // Are the neighbour's pieces really there (not cut away or removed)?
        let probe = l.pts[k] + ln * (m * half * 0.5);
        let t = l.tans[k];
        if ![0.0, 1.6, -1.6, 3.2, -3.2].iter().any(|s| grid.inside(probe + t * *s)) {
            continue;
        }
        // The neighbour lies towards -m·ln from the new row.
        let side = if (ln * -m).dot(norms[i]) > 0.0 { 0 } else { 1 };
        if dist[side][i].map(|old| d < old).unwrap_or(true) {
            dist[side][i] = Some(d);
        }
    }
    // A neighbour that runs alongside changes its distance slowly; one that is crossed changes fast.
    for d in dist.iter_mut() {
        let orig = d.clone();
        for i in 0..n {
            let Some(v) = orig[i] else { continue };
            let mut steep = false;
            for j in [i.wrapping_sub(2), i + 2] {
                if let Some(Some(w)) = orig.get(j) {
                    if (w - v).abs() > 1.1 {
                        steep = true;
                    }
                }
            }
            if steep {
                d[i] = None;
            }
        }
        // Short touches (the corner of a single piece) do not count.
        let mut i = 0;
        while i < n {
            if d[i].is_none() {
                i += 1;
                continue;
            }
            let s = i;
            while i < n && d[i].is_some() {
                i += 1;
            }
            if i - s < 5 {
                for k in s..i {
                    d[k] = None;
                }
            }
        }
    }
    // Offset along the left normal for each point. The pull fades out towards the edge of the
    // reach, so a row drawn gradually away from its neighbour leaves it gradually.
    let full = want + p.width * 0.4;
    let pull = |d: f32| (d - want) * ((reach - d) / (reach - full)).clamp(0.0, 1.0);
    let mut off = vec![0.0f32; n];
    let mut hit = vec![false; n];
    let (mut left, mut right) = (0usize, 0usize);
    for i in 0..n {
        let o = match (dist[0][i], dist[1][i]) {
            (Some(l), Some(r)) if l + r < 2.0 * want + p.width * 0.5 => Some((l - r) * 0.5),
            (Some(l), Some(r)) => {
                if l <= r {
                    left += 1;
                    Some(pull(l))
                } else {
                    right += 1;
                    Some(-pull(r))
                }
            }
            (Some(l), None) => {
                left += 1;
                Some(pull(l))
            }
            (None, Some(r)) => {
                right += 1;
                Some(-pull(r))
            }
            (None, None) => None,
        };
        if let Some(o) = o {
            off[i] = o.clamp(-p.width * 1.3, p.width * 1.3);
            hit[i] = true;
        }
    }
    let hits = hit.iter().filter(|h| **h).count();
    if hits == 0 {
        return none;
    }
    // A single odd reading (a gap between the neighbour's pieces) must not bend the row: median of five.
    {
        let orig = off.clone();
        for i in 0..n {
            if !hit[i] {
                continue;
            }
            let mut w: Vec<f32> = (i.saturating_sub(2)..(i + 3).min(n)).filter(|&j| hit[j]).map(|j| orig[j]).collect();
            w.sort_by(|a, b| a.partial_cmp(b).unwrap());
            off[i] = w[w.len() / 2];
        }
    }
    // Even out small steps along the hugging parts.
    for _ in 0..4 {
        let prev = off.clone();
        for i in 1..n - 1 {
            if hit[i] && hit[i - 1] && hit[i + 1] {
                off[i] = prev[i] * 0.5 + (prev[i - 1] + prev[i + 1]) * 0.25;
            }
        }
    }
    // Bridge the stretches between hugging parts smoothly; before the first and after the last
    // the row keeps the shape it was drawn with, moved along with the hugging part.
    let mut prev_hit: Vec<Option<usize>> = vec![None; n];
    let mut next_hit: Vec<Option<usize>> = vec![None; n];
    for i in 0..n {
        prev_hit[i] = if hit[i] { Some(i) } else if i > 0 { prev_hit[i - 1] } else { None };
    }
    for i in (0..n).rev() {
        next_hit[i] = if hit[i] { Some(i) } else if i + 1 < n { next_hit[i + 1] } else { None };
    }
    let smoothstep = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let hugged = off.clone();
    for i in 0..n {
        if hit[i] {
            continue;
        }
        off[i] = match (prev_hit[i], next_hit[i]) {
            (Some(a), Some(b)) => {
                let t = smoothstep((i - a) as f32 / (b - a) as f32);
                hugged[a] * (1.0 - t) + hugged[b] * t
            }
            (Some(a), None) => hugged[a],
            (None, Some(b)) => hugged[b],
            (None, None) => 0.0,
        };
    }
    let moved: Vec<V2> = (0..n).map(|i| pts[i] + norms[i] * off[i]).collect();
    let side = if left > right * 3 {
        1.0
    } else if right > left * 3 {
        -1.0
    } else {
        0.0
    };
    Hug { path: moved, side, share: hits as f32 / n as f32 }
}

impl Document {
    /// Give one tile a colour of its own. Returns false when there is no such tile.
    pub fn set_tile_color(&mut self, row: u64, tile: usize, c: Rgb) -> bool {
        let Some(i) = self.row_index(row) else { return false };
        let r = &mut self.rows[i];
        let Some(slot) = r.tesserae.get(tile).map(|t| t.slot) else { return false };
        if r.colors.len() <= slot {
            let b = r.base_color;
            r.colors.resize(slot + 1, b);
        }
        r.colors[slot] = c;
        // A hand-picked colour must survive the row being laid again.
        r.photo_snap = None;
        true
    }

    /// Remove one tile (and its row when it was the last). Returns false when there is no such tile.
    pub fn remove_tile(&mut self, row: u64, tile: usize) -> bool {
        let Some(i) = self.row_index(row) else { return false };
        let r = &mut self.rows[i];
        if tile >= r.tesserae.len() {
            return false;
        }
        r.tesserae.remove(tile);
        r.baked = true;
        if r.tesserae.is_empty() {
            self.rows.remove(i);
        }
        true
    }

    /// Outlines of the tesserae near an area, for hugging and trimming.
    pub fn tile_grid_near(&self, area: Bounds, margin: f32) -> TileGrid {
        let grown = Bounds { min: area.min - v2(margin, margin), max: area.max + v2(margin, margin) };
        let hulls: Vec<(Bounds, Vec<V2>)> = self
            .rows
            .iter()
            .filter(|r| r.bounds().overlaps(&grown))
            .flat_map(|r| r.tesserae.iter())
            .filter_map(|t| {
                let b = Bounds::of(&t.poly);
                b.overlaps(&grown).then(|| (b, convex_hull(&t.poly)))
            })
            .collect();
        TileGrid::new(hulls, 12.0)
    }

    /// A drawn row's control points after hugging its neighbours (see `hug_path`).
    pub fn hug_stroke(&self, ctrl: &[V2], p: &RowParams) -> Option<(Vec<V2>, f32)> {
        let path = catmull_rom(ctrl, 8);
        let area = Bounds::of(&path);
        let margin = p.width * 2.5 + p.gap + 10.0;
        let grown = Bounds { min: area.min - v2(margin, margin), max: area.max + v2(margin, margin) };
        let lines: Vec<RowLine> = self.rows.iter().filter(|r| r.bounds().overlaps(&grown)).filter_map(RowLine::of).collect();
        if lines.is_empty() {
            return None;
        }
        let grid = self.tile_grid_near(area, margin);
        let h = hug_path(&path, p, &lines, &grid);
        if h.share <= 0.0 {
            return None;
        }
        // Enough control points to keep the snug fit, few enough to reshape by hand.
        let mut ctrl = simplify(&h.path, (p.gap * 0.2).clamp(0.08, 0.3));
        if ctrl.len() < 2 {
            ctrl = h.path.clone();
        }
        Some((ctrl, h.side))
    }
}

/// Control points for a drawn stroke. `zoom` is screen pixels per mm: when zoomed in,
/// the stroke keeps finer detail (small curls of hair, eyelids…).
pub fn stroke_ctrl(raw: &[V2], zoom: f32) -> Vec<V2> {
    // Few control points keep reshaping easy; the spline through them stays close to the stroke.
    let mm_per_px = 1.0 / zoom.max(0.01);
    let spacing = (mm_per_px * 2.0).clamp(0.2, 1.0);
    let eps = (mm_per_px * 1.5).clamp(0.2, 1.5);
    let pts = smooth(&resample(raw, spacing), 6, false);
    // A stroke that leaves the straight line between its ends by no more than a hand's tremor
    // is meant to be straight. Short strokes are judged more strictly, so small curls stay.
    if let (Some(&a), Some(&b)) = (pts.first(), pts.last()) {
        let tremor = (mm_per_px * 3.5).min(3.0).min(a.dist(b) * 0.02);
        if pts.iter().all(|q| dist_point_segment(*q, a, b) <= tremor) {
            return vec![a, a.lerp(b, 0.5), b];
        }
    }
    let mut ctrl = simplify(&pts, eps);
    if ctrl.len() == 2 && pts.len() > 8 {
        ctrl.insert(1, pts[pts.len() / 2]);
    }
    ctrl
}

/// One rectangle of the given length and width.
fn single_tessera(ctrl: &[V2], p: &RowParams) -> Vec<Tessera> {
    if ctrl.is_empty() {
        return Vec::new();
    }
    let c = ctrl[0];
    let dir = if ctrl.len() > 1 { (ctrl[1] - ctrl[0]).norm() } else { v2(1.0, 0.0) };
    let n = dir.perp();
    let hl = p.length * 0.5;
    let hw = p.width * 0.5;
    vec![Tessera {
        poly: vec![c - dir * hl - n * hw, c + dir * hl - n * hw, c + dir * hl + n * hw, c - dir * hl + n * hw],
        slot: 0,
    }]
}

/// Arc-length parametrised polyline.
struct Arc {
    pts: Vec<V2>,
    s: Vec<f32>,
}

impl Arc {
    fn new(pts: Vec<V2>) -> Arc {
        let mut s = Vec::with_capacity(pts.len());
        let mut acc = 0.0;
        for i in 0..pts.len() {
            if i > 0 {
                acc += pts[i].dist(pts[i - 1]);
            }
            s.push(acc);
        }
        Arc { pts, s }
    }
    fn total(&self) -> f32 {
        *self.s.last().unwrap_or(&0.0)
    }
    fn at(&self, s: f32) -> V2 {
        let n = self.pts.len();
        if n == 0 {
            return V2::default();
        }
        if s <= 0.0 {
            return self.pts[0];
        }
        if s >= self.total() {
            return self.pts[n - 1];
        }
        let i = match self.s.binary_search_by(|v| v.partial_cmp(&s).unwrap()) {
            Ok(i) => return self.pts[i],
            Err(i) => i,
        };
        let (s0, s1) = (self.s[i - 1], self.s[i]);
        let t = if s1 > s0 { (s - s0) / (s1 - s0) } else { 0.0 };
        self.pts[i - 1].lerp(self.pts[i], t)
    }
    /// Tangent averaged over a small window so cuts are perpendicular to the flow.
    fn tangent(&self, s: f32, closed: bool) -> V2 {
        let h = 1.5;
        let total = self.total();
        let (a, b) = if closed {
            let wrap = |x: f32| x.rem_euclid(total);
            (self.at(wrap(s - h)), self.at(wrap(s + h)))
        } else {
            (self.at((s - h).max(0.0)), self.at((s + h).min(total)))
        };
        (b - a).norm()
    }
}

/// Lay tesserae along a path: the core of freehand andamento.
pub fn lay_along(path: &[V2], closed: bool, p: &RowParams, rng: &mut Rng) -> Vec<Tessera> {
    if path.len() < 2 {
        return Vec::new();
    }
    let dense = resample(path, 0.5);
    let arc = Arc::new(dense);
    let total = arc.total();
    if total < p.length_min.min(p.length) * 0.5 {
        return Vec::new();
    }

    // Choose piece lengths, then stretch them so the row ends exactly at the path's end.
    let mut lens: Vec<f32> = Vec::new();
    let mut acc = 0.0;
    loop {
        // Pieces vary between the minimum and the tile size, never above it.
        let jit = rng.sym().abs() * p.irregularity;
        let lo = p.length_min.min(p.length);
        let l = p.length - (p.length - lo) * jit;
        let l = l.max(1.0) + p.gap;
        if acc + l > total + l * 0.5 {
            break;
        }
        lens.push(l);
        acc += l;
        if lens.len() > 20000 {
            break;
        }
    }
    let target = if closed { total } else { total + p.gap };
    if lens.is_empty() {
        lens.push(target);
        acc = lens[0];
    }
    // The pieces are stretched or squeezed so the row ends exactly at the path's end.
    // Stretching must not make any piece longer than the tile size: add a piece instead.
    let mut longest = lens.iter().fold(0.0f32, |m, l| m.max(*l));
    while longest * target / acc - p.gap > p.length + 1e-3 && lens.len() < 20000 {
        let jit = rng.sym().abs() * p.irregularity;
        let l = (p.length - (p.length - p.length_min.min(p.length)) * jit).max(1.0) + p.gap;
        lens.push(l);
        acc += l;
        longest = longest.max(l);
    }
    let scale = target / acc;

    let mut out = Vec::with_capacity(lens.len());
    let mut s = 0.0;
    let count = lens.len();
    for (i, l) in lens.iter().enumerate() {
        let l = l * scale;
        let a = s;
        let b = s + l - p.gap;
        s += l;
        let jw = rng.sym().abs() * p.irregularity;
        let w = p.width - (p.width - p.width_min.min(p.width)) * jw * 0.5;
        let first = i == 0 && !closed;
        let last = i == count - 1 && !closed;
        // Rows with pointed ends narrow towards the point, like a strand of hair.
        // `j` counts the joints between pieces (0 = start of the row, count = its end).
        let narrow = |j: usize| -> f32 {
            let from_start = if p.taper_start && !closed { j } else { usize::MAX };
            let from_end = if p.taper_end && !closed { count - j } else { usize::MAX };
            match from_start.min(from_end) {
                0 | 1 => 0.62,
                2 => 0.8,
                3 => 0.93,
                _ => 1.0,
            }
        };
        // Half widths on the left (+n) and right (-n) of the path, at the start (a) and end (b) of the piece.
        let halves = |f: f32| -> (f32, f32) {
            let w = (w * f).max(0.5);
            if p.anchor > 0.0 {
                let l = (p.width * f * 0.5).min(w * 0.9);
                (l, w - l)
            } else if p.anchor < 0.0 {
                let r = (p.width * f * 0.5).min(w * 0.9);
                (w - r, r)
            } else {
                (w * 0.5, w * 0.5)
            }
        };
        let (la, ra) = halves(narrow(i));
        let (lb, rb) = halves(narrow(i + 1));
        let pa = arc.at(a);
        let pb = arc.at(b.min(total));
        let ta = arc.tangent(a, closed);
        let tb = arc.tangent(b.min(total), closed);
        let na = ta.perp();
        let nb = tb.perp();
        let mut poly = Vec::with_capacity(6);
        if first && p.taper_start {
            poly.push(pa);
        } else {
            poly.push(pa - na * ra);
        }
        // A middle point keeps long tesserae on tight curves from cutting the corner.
        let mid_s = (a + b) * 0.5;
        let pm = arc.at(mid_s);
        let nm = arc.tangent(mid_s, closed).perp();
        let bend = (pm - (pa + pb) * 0.5).len();
        let use_mid = bend > 0.08 * w;
        let (lm, rm) = ((la + lb) * 0.5, (ra + rb) * 0.5);
        if use_mid {
            poly.push(pm - nm * rm);
        }
        if last && p.taper_end {
            poly.push(pb);
        } else {
            poly.push(pb - nb * rb);
            poly.push(pb + nb * lb);
        }
        if use_mid {
            poly.push(pm + nm * lm);
        }
        if !(first && p.taper_start) {
            poly.push(pa + na * la);
        }
        // Real tesserae are cut with straight edges: use the hull to stay convex.
        // On curves the outer edge grows: the piece must still fit on one tile.
        let poly = fit_in_tile(convex_hull(&poly), p.length, p.width);
        if poly.len() >= 3 && area(&poly) > 0.5 {
            out.push(Tessera { poly, slot: i });
        }
    }
    out
}

/// Smallest part of a piece worth keeping after trimming.
const MIN_KEEP: f32 = 0.12;

/// Cut a new tessera so it does not overlap earlier ones (like nipping a piece to fit).
/// Keep the part of `poly` where `q · d <= k` (Sutherland–Hodgman against one half-plane).
fn keep_below(poly: &[V2], d: V2, k: f32) -> Vec<V2> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let (da, db) = (a.dot(d) - k, b.dot(d) - k);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// The orientation in which a convex piece needs the least cutting to fit on an `l` × `w` tile:
/// (direction, extent along, extent across, min along, min across, limit along, limit across, excess).
/// Hull edge directions and evenly spaced angles are tried.
fn best_fit(hull: &[V2], l: f32, w: f32) -> Option<(V2, f32, f32, f32, f32, f32, f32, f32)> {
    let n = hull.len();
    if n < 3 {
        return None;
    }
    let (big, small) = (l.max(w), l.min(w));
    let mut dirs: Vec<V2> = (0..n).map(|i| hull[(i + 1) % n] - hull[i]).filter(|e| e.len() > 1e-6).map(|e| e.norm()).collect();
    dirs.extend((0..90).map(|k| {
        let a = k as f32 * std::f32::consts::PI / 90.0;
        v2(a.cos(), a.sin())
    }));
    let mut best: Option<(V2, f32, f32, f32, f32, f32, f32, f32)> = None;
    for d in dirs {
        let m = d.perp();
        let (mut a0, mut a1, mut b0, mut b1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in hull {
            let (x, y) = (q.dot(d), q.dot(m));
            a0 = a0.min(x);
            a1 = a1.max(x);
            b0 = b0.min(y);
            b1 = b1.max(y);
        }
        let (ea, eb) = (a1 - a0, b1 - b0);
        // The longer extent goes along the tile's longer side.
        let (la, lb) = if ea >= eb { (big, small) } else { (small, big) };
        let excess = (ea - la).max(0.0) * eb + (eb - lb).max(0.0) * ea;
        if best.map(|b| excess < b.7).unwrap_or(true) {
            best = Some((d, ea, eb, a0, b0, la, lb, excess));
            if excess == 0.0 {
                break;
            }
        }
    }
    best
}

/// Does a piece fit on one stock tile of `l` × `w` (turned any way)?
#[cfg_attr(not(test), allow(dead_code))]
pub fn fits_tile(poly: &[V2], l: f32, w: f32, tol: f32) -> bool {
    match best_fit(&convex_hull(poly), l + tol, w + tol) {
        Some(b) => b.7 <= 0.0,
        None => true,
    }
}

/// Cut a piece down so it fits on one stock tile of `l` × `w`: no piece may be larger than
/// the tiles it is cut from. The excess is nipped off evenly at both ends, in the orientation
/// that needs the least cutting.
pub fn fit_in_tile(poly: Vec<V2>, l: f32, w: f32) -> Vec<V2> {
    let hull = convex_hull(&poly);
    let Some((d, ea, eb, a0, b0, la, lb, excess)) = best_fit(&hull, l + 0.01, w + 0.01) else { return poly };
    if excess <= 0.0 {
        return poly;
    }
    let m = d.perp();
    let mut p = poly;
    for (dir, ext, lo, lim) in [(d, ea, a0, la - 0.01), (m, eb, b0, lb - 0.01)] {
        if ext > lim {
            let c = lo + ext * 0.5;
            p = keep_below(&p, dir, c + lim * 0.5);
            p = keep_below(&p, dir * -1.0, -(c - lim * 0.5));
        }
    }
    p
}

/// Trim the pieces of one row against the pieces laid before them in the same row,
/// so a row that crosses itself or curls tightly has no overlapping pieces.
pub(crate) fn trim_self(tiles: Vec<Tessera>, gap: f32) -> Vec<Tessera> {
    let mut kept: Vec<Tessera> = Vec::with_capacity(tiles.len());
    let mut hulls: Vec<(Bounds, Vec<V2>)> = Vec::with_capacity(tiles.len());
    for t in tiles {
        let tb = Bounds::of(&t.poly);
        let m = gap + 0.5;
        let near: Vec<(Bounds, Vec<V2>)> = hulls
            .iter()
            .filter(|(b, _)| b.overlaps(&Bounds { min: tb.min - v2(m, m), max: tb.max + v2(m, m) }))
            .filter(|(_, h)| {
                // Only pieces that really overlap this one; neighbours one gap away are left alone.
                let inter = crate::geom::clip_by_convex(&t.poly, h);
                inter.len() >= 3 && area(&inter) > 0.05
            })
            .cloned()
            .collect();
        let t = if near.is_empty() { Some(t) } else { trim_against(t, &near, gap) };
        if let Some(t) = t {
            hulls.push((Bounds::of(&t.poly), convex_hull(&t.poly)));
            kept.push(t);
        }
    }
    kept
}

pub(crate) fn trim_against(t: Tessera, earlier: &[(Bounds, Vec<V2>)], gap: f32) -> Option<Tessera> {
    let a0 = area(&t.poly);
    let mut poly = t.poly;
    for (b, hull) in earlier {
        let tb = Bounds::of(&poly);
        let grown = Bounds { min: b.min - v2(gap, gap), max: b.max + v2(gap, gap) };
        if !tb.overlaps(&grown) {
            continue;
        }
        let inter = clip_by_convex(&poly, hull);
        let ov = if inter.len() >= 3 { area(&inter) } else { 0.0 };
        // Also treat pieces that sit closer than the gap as touching.
        let touching = ov > 0.01 || poly.iter().any(|p| point_in_polygon(*p, hull) || dist_point_polyline(*p, hull, true) < gap * 0.5);
        if !touching {
            continue;
        }
        // Pick the cut (along one of the earlier piece's edges) that keeps the most material.
        let n = hull.len();
        let ccw = signed_area(hull) > 0.0;
        let mut best: Option<Vec<V2>> = None;
        let mut best_area = -1.0;
        for i in 0..n {
            let e0 = hull[i];
            let e1 = hull[(i + 1) % n];
            let dir = (e1 - e0).norm();
            // Outward normal of the hull edge.
            let out_n = if ccw { -dir.perp() } else { dir.perp() };
            let a = e0 + out_n * gap;
            let bpt = e1 + out_n * gap;
            // Keep the side away from the hull.
            let keep_left = (bpt - a).cross(out_n) > 0.0;
            let cut = clip_half_plane(&poly, a, bpt, keep_left);
            let ar = if cut.len() >= 3 { area(&cut) } else { 0.0 };
            if ar > best_area {
                best_area = ar;
                best = Some(cut);
            }
        }
        match best {
            Some(c) if c.len() >= 3 => poly = c,
            _ => return None,
        }
        if area(&poly) < a0 * MIN_KEEP {
            return None;
        }
    }
    if poly.len() >= 3 && area(&poly) >= a0 * MIN_KEEP {
        Some(Tessera { poly, slot: t.slot })
    } else {
        None
    }
}

pub fn convex_hull(pts: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = pts.to_vec();
    if p.len() < 3 {
        return p;
    }
    p.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap().then(a.y.partial_cmp(&b.y).unwrap()));
    let mut lower: Vec<V2> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && (lower[lower.len() - 1] - lower[lower.len() - 2]).cross(q - lower[lower.len() - 2]) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<V2> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && (upper[upper.len() - 1] - upper[upper.len() - 2]).cross(q - upper[upper.len() - 2]) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

// ----------------------------------------------------------------------------
// Fills and generators: they compute row paths, the document lays the tesserae.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillMode {
    Contour,
    Linear,
    FollowGuide,
    /// Edges of the photo first, then the areas around them (see `artfill`).
    FollowPicture,
}

impl FillMode {
    pub const ALL: [FillMode; 4] = [FillMode::FollowPicture, FillMode::Contour, FillMode::Linear, FillMode::FollowGuide];
    pub fn label(self) -> &'static str {
        match self {
            FillMode::FollowPicture => "Follow the picture (edges first)",
            FillMode::Contour => "Follow the outline",
            FillMode::Linear => "Straight rows",
            FillMode::FollowGuide => "Follow a guide curve",
        }
    }
}

fn inward_sign(boundary: &[V2]) -> f32 {
    let t = tangents(boundary, true);
    let mut votes = 0i32;
    for i in (0..boundary.len()).step_by((boundary.len() / 12).max(1)) {
        let probe = boundary[i] + t[i].perp() * 0.5;
        if point_in_polygon(probe, boundary) {
            votes += 1;
        } else {
            votes -= 1;
        }
    }
    if votes >= 0 { 1.0 } else { -1.0 }
}

/// Rows that follow the outline of a shape inwards (opus vermiculatum style).
pub fn contour_paths(shape: &[V2], p: &RowParams, max_rows: usize) -> Vec<(Vec<V2>, bool)> {
    let mut closed_shape = shape.to_vec();
    closed_shape.push(shape[0]);
    let boundary = resample(&closed_shape, 1.0);
    let mut boundary = boundary;
    boundary.pop();
    let sign = inward_sign(&boundary);
    let mut out = Vec::new();
    for k in 0..max_rows.min(400) {
        let d = p.width * 0.5 + p.gap * 0.5 + k as f32 * p.spacing();
        let off = offset_polyline(&boundary, d * sign, true);
        let runs = split_runs(
            &off,
            |q| point_in_polygon(q, shape) && dist_point_polyline(q, shape, true) >= d * 0.92,
            true,
        );
        let mut any = false;
        let closed_all = runs.len() == 1 && off.iter().all(|q| point_in_polygon(*q, shape) && dist_point_polyline(*q, shape, true) >= d * 0.92);
        for run in runs {
            if run.len() < 3 || polyline_length(&run) < p.length.max(2.0) {
                continue;
            }
            let sm = smooth(&run, 4, false);
            any = true;
            if closed_all {
                let mut r = sm;
                r.pop();
                out.push((simplify(&r, 0.15), true));
            } else {
                out.push((simplify(&sm, 0.15), false));
            }
        }
        if !any {
            break;
        }
    }
    out
}

/// Straight parallel rows across a shape at an angle (opus regulatum style).
pub fn linear_paths(shape: &[V2], p: &RowParams, angle_deg: f32) -> Vec<(Vec<V2>, bool)> {
    let b = Bounds::of(shape);
    let c = b.center();
    let r = b.min.dist(b.max) * 0.5 + p.spacing();
    let dir = v2(1.0, 0.0).rotate(angle_deg.to_radians());
    let n = dir.perp();
    let mut out = Vec::new();
    let mut d = -r + p.width * 0.5;
    while d <= r {
        let a = c + n * d - dir * r;
        let bb = c + n * d + dir * r;
        let line = resample(&[a, bb], 1.0);
        for run in split_runs(&line, |q| point_in_polygon(q, shape), false) {
            if run.len() >= 2 {
                out.push((vec![run[0] - dir * p.length, *run.last().unwrap() + dir * p.length], false));
            }
        }
        d += p.spacing();
    }
    out
}

/// Rows parallel to a guide curve, filling a shape (curve-based filling).
pub fn guide_paths(shape: &[V2], guide: &[V2], p: &RowParams) -> Vec<(Vec<V2>, bool)> {
    if guide.len() < 2 {
        return Vec::new();
    }
    let b = Bounds::of(shape);
    let diag = b.min.dist(b.max) + p.spacing() * 2.0;
    // Extend the guide straight at both ends so offsets cover the whole shape.
    let g0 = guide[0];
    let g1 = guide[1];
    let gn = guide[guide.len() - 1];
    let gm = guide[guide.len() - 2];
    let mut ext = vec![g0 - (g1 - g0).norm() * diag];
    ext.extend_from_slice(guide);
    ext.push(gn + (gn - gm).norm() * diag);
    let base = smooth(&resample(&ext, 1.0), 3, false);
    let mut out = Vec::new();
    for side in [1.0f32, -1.0] {
        let start = if side > 0.0 { 0 } else { 1 };
        for k in start..400 {
            let d = k as f32 * p.spacing() * side;
            let off = if k == 0 { base.clone() } else { offset_polyline(&base, d, false) };
            let lim = d.abs() * 0.92;
            let runs = split_runs(
                &off,
                |q| point_in_polygon(q, shape) && (k == 0 || dist_point_polyline(q, &base, false) >= lim),
                false,
            );
            let mut any_inside = off.iter().any(|q| point_in_polygon(*q, shape));
            if k == 0 {
                any_inside = true;
            }
            for run in runs {
                if run.len() >= 3 && polyline_length(&run) >= p.length.max(2.0) {
                    let sm = smooth(&run, 3, false);
                    out.push((simplify(&sm, 0.15), false));
                }
            }
            if !any_inside || d.abs() > diag {
                break;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Both,
}

/// Parallel rows next to an existing row (parallel row generation).
pub fn parallel_paths(path: &[V2], closed: bool, p: &RowParams, count: usize, side: Side, limit: Option<&[V2]>) -> Vec<(Vec<V2>, bool)> {
    let base = resample(path, 1.0);
    let mut base = base;
    if closed && base.len() > 2 && base[0].dist(*base.last().unwrap()) < 1.0 {
        base.pop();
    }
    let mut out = Vec::new();
    let sides: Vec<f32> = match side {
        Side::Left => vec![1.0],
        Side::Right => vec![-1.0],
        Side::Both => vec![1.0, -1.0],
    };
    for s in sides {
        for k in 1..=count {
            let d = k as f32 * p.spacing() * s;
            let off = offset_polyline(&base, d, closed);
            let lim = d.abs() * 0.92;
            let runs = split_runs(
                &off,
                |q| dist_point_polyline(q, &base, closed) >= lim && limit.map(|l| point_in_polygon(q, l)).unwrap_or(true),
                closed,
            );
            let whole = runs.len() == 1 && runs[0].len() > off.len();
            for run in runs {
                if run.len() >= 3 && polyline_length(&run) >= p.length.max(2.0) {
                    let sm = smooth(&run, 3, false);
                    if whole {
                        let mut r = sm;
                        r.pop();
                        out.push((simplify(&r, 0.15), true));
                    } else {
                        out.push((simplify(&sm, 0.15), false));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src() -> ColorSource<'static> {
        ColorSource { mode: ColorMode::Manual, base: Rgb(10, 20, 30), ..Default::default() }
    }

    /// A 100 × 50 px photo: left half red, right half blue.
    fn two_tone() -> PhotoPixels {
        let (w, h) = (100u32, 50u32);
        let mut rgb = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                rgb.extend_from_slice(if x < 50 { &[200, 30, 30] } else { &[30, 40, 190] });
            }
        }
        PhotoPixels { w, h, rgb }
    }

    fn photo_ref() -> ReferenceImage {
        ReferenceImage { path: String::new(), opacity: 0.5, offset: v2(0.0, 0.0), width_mm: 200.0, visible: true, on_top: false, adjust: Default::default() }
    }

    #[test]
    fn photo_colours_follow_the_picture() {
        let mut d = Document { width_mm: 200.0, height_mm: 100.0, ..Default::default() };
        d.reference = Some(photo_ref());
        d.photo = Some(std::sync::Arc::new(two_tone()));
        let photo = d.photo.clone().unwrap();
        let r = d.reference.clone().unwrap();
        let pal = vec![Rgb(255, 0, 0), Rgb(0, 0, 255), Rgb(255, 255, 255)];
        d.palette.colors = pal.clone();
        let src = ColorSource { mode: ColorMode::Photo, base: Rgb(0, 0, 0), palette: &pal, photo: Some((&photo, &r)), snap: true };
        let p = RowParams { irregularity: 0.0, auto_trim: false, ..Default::default() };
        let id = d.add_row(RowKind::Polyline, vec![v2(5.0, 50.0), v2(195.0, 50.0)], false, p, None, &src);
        let row = &d.rows[d.row_index(id).unwrap()];
        let first = row.color_of(&row.tesserae[0]);
        let last = row.color_of(row.tesserae.last().unwrap());
        assert_eq!(first, Rgb(255, 0, 0));
        assert_eq!(last, Rgb(0, 0, 255));
        // Moving the row onto the other half and laying it again re-reads the photo.
        let i = d.row_index(id).unwrap();
        d.rows[i].ctrl = vec![v2(120.0, 50.0), v2(190.0, 50.0)];
        d.regenerate(i, None);
        let row = &d.rows[i];
        assert!(row.tesserae.iter().all(|t| row.color_of(t) == Rgb(0, 0, 255)));
    }

    #[test]
    fn palette_from_photo_finds_both_colours() {
        let px = two_tone();
        let r = photo_ref();
        let b = Bounds { min: v2(0.0, 0.0), max: v2(200.0, 100.0) };
        let cols = px.main_colors(&r, b, 4);
        assert!(cols.contains(&Rgb(200, 30, 30)) && cols.contains(&Rgb(30, 40, 190)), "{cols:?}");
        assert_eq!(nearest_in_palette(Rgb(190, 50, 40), &cols), Rgb(200, 30, 30));
    }

    #[test]
    fn straight_row_has_expected_count() {
        let mut d = Document::default();
        let p = RowParams { irregularity: 0.0, auto_trim: false, ..Default::default() };
        let id = d.add_row(RowKind::Polyline, vec![v2(0.0, 0.0), v2(135.0, 0.0)], false, p, None, &src());
        let r = &d.rows[d.row_index(id).unwrap()];
        // 135 mm + gap 1.5 = 136.5 / 11.5 per piece ≈ 12 pieces (never longer than the 10 mm tile).
        assert_eq!(r.tesserae.len(), 12);
        for t in &r.tesserae {
            assert!((area(&t.poly) - 95.0).abs() < 10.0, "area {}", area(&t.poly));
        }
    }

    #[test]
    fn crossing_rows_are_trimmed() {
        let mut d = Document::default();
        let p = RowParams { irregularity: 0.0, ..Default::default() };
        d.add_row(RowKind::Polyline, vec![v2(0.0, 50.0), v2(200.0, 50.0)], false, p.clone(), None, &src());
        let id2 = d.add_row(RowKind::Polyline, vec![v2(100.0, 0.0), v2(100.0, 200.0)], false, p, None, &src());
        let first: Vec<Vec<V2>> = d.rows[0].tesserae.iter().map(|t| convex_hull(&t.poly)).collect();
        let second = &d.rows[d.row_index(id2).unwrap()];
        for t in &second.tesserae {
            for h in &first {
                let inter = clip_by_convex(&t.poly, h);
                assert!(inter.len() < 3 || area(&inter) < 0.5, "overlap {}", area(&inter));
            }
        }
    }

    #[test]
    fn new_row_carves_existing_ones() {
        let mut d = Document::default();
        let p = RowParams { irregularity: 0.0, auto_trim: false, ..Default::default() };
        d.add_row(RowKind::Polyline, vec![v2(0.0, 50.0), v2(200.0, 50.0)], false, p.clone(), None, &src());
        let before = d.rows[0].tesserae.len();
        let id2 = d.add_row(RowKind::Polyline, vec![v2(100.0, 0.0), v2(100.0, 200.0)], false, p, None, &src());
        d.carve_around(id2);
        let second = &d.rows[d.row_index(id2).unwrap()];
        assert_eq!(second.tesserae.len(), 18, "new row stays whole");
        assert!(d.rows[0].baked && d.rows[0].tesserae.len() <= before);
        for t in &d.rows[0].tesserae {
            for s in &second.tesserae {
                let inter = clip_by_convex(&t.poly, &convex_hull(&s.poly));
                assert!(inter.len() < 3 || area(&inter) < 0.5);
            }
        }
    }

    #[test]
    fn contour_fill_stays_inside() {
        let shape = ellipse(v2(100.0, 100.0), 60.0, 40.0, 96);
        let p = RowParams::default();
        let paths = contour_paths(&shape, &p, 50);
        assert!(paths.len() >= 2);
        let mut d = Document::default();
        d.shapes.push(Shape { id: 999, kind: ShapeKind::Ellipse, poly: shape.clone() });
        for (path, closed) in paths {
            d.add_row(RowKind::Polyline, path, closed, p.clone(), Some(999), &src());
        }
        assert!(d.tessera_count() > 20);
        for r in &d.rows {
            for t in &r.tesserae {
                let c = centroid(&t.poly);
                assert!(point_in_polygon(c, &shape));
            }
        }
    }

    #[test]
    fn parallel_rows_generated() {
        let path = vec![v2(0.0, 0.0), v2(50.0, 20.0), v2(100.0, 0.0)];
        let p = RowParams::default();
        let rows = parallel_paths(&catmull_rom(&path, 8), false, &p, 3, Side::Both, None);
        assert_eq!(rows.len(), 6);
    }

    #[test]
    fn taper_makes_triangle() {
        let p = RowParams { taper_start: true, irregularity: 0.0, ..Default::default() };
        let mut rng = Rng::new(1);
        let t = lay_along(&[v2(0.0, 0.0), v2(100.0, 0.0)], false, &p, &mut rng);
        assert_eq!(t[0].poly.len(), 3);
    }

    #[test]
    #[ignore]
    fn stress_timing() {
        let mut d = Document { width_mm: 600.0, height_mm: 880.0, ..Default::default() };
        let p = RowParams { length: 9.0, width: 8.0, length_min: 6.0, length_max: 12.0, width_min: 6.0, width_max: 10.0, ..Default::default() };
        let t0 = std::time::Instant::now();
        let paths = contour_paths(&d.board_poly(), &p, 400);
        let t1 = t0.elapsed();
        for (path, closed) in paths {
            d.add_row(RowKind::Polyline, path, closed, p.clone(), Some(u64::MAX), &src());
        }
        let t2 = t0.elapsed();
        eprintln!("paths {:?} fill {:?} tiles {}", t1, t2, d.tessera_count());
        let t3 = std::time::Instant::now();
        for k in 0..30 {
            let y = 100.0 + k as f32 * 20.0;
            let ctrl = vec![v2(50.0, y), v2(300.0, y + 40.0), v2(550.0, y)];
            let id = d.add_row(RowKind::Stroke, ctrl, false, RowParams { auto_trim: false, ..p.clone() }, None, &src());
            d.carve_around(id);
        }
        eprintln!("30 carved strokes {:?} tiles {}", t3.elapsed(), d.tessera_count());
        let t4 = std::time::Instant::now();
        for _ in 0..20 {
            let _c = d.clone();
        }
        eprintln!("20 clones {:?}", t4.elapsed());
        let t5 = std::time::Instant::now();
        let s = serde_json::to_string(&d).unwrap();
        eprintln!("json {:?} {} KB", t5.elapsed(), s.len() / 1024);
    }

    #[test]
    fn new_row_settles_one_gap_from_its_neighbour() {
        let mut d = Document::default();
        let p = RowParams { irregularity: 0.0, ..Default::default() };
        d.add_row(RowKind::Stroke, vec![v2(0.0, 100.0), v2(100.0, 100.0), v2(200.0, 100.0)], false, p.clone(), None, &src());
        // Drawn 4 mm too far away (and 3 mm too close in another try).
        for drawn in [p.width + p.gap + 4.0, p.width + p.gap - 3.0] {
            let ctrl = vec![v2(5.0, 100.0 + drawn), v2(100.0, 100.0 + drawn), v2(195.0, 100.0 + drawn)];
            let (c, side) = d.hug_stroke(&ctrl, &p).expect("the neighbour is found");
            assert!(side != 0.0);
            let path = catmull_rom(&c, 8);
            let mid: Vec<&V2> = path.iter().filter(|q| q.x > 40.0 && q.x < 160.0).collect();
            for q in mid {
                assert!((q.y - 100.0 - (p.width + p.gap)).abs() < 0.35, "drawn {drawn}: y {}", q.y);
            }
        }
    }

    #[test]
    fn automatic_colours_are_never_special() {
        let real = [Rgb(200, 30, 30), Rgb(30, 30, 200)];
        let mut pal = real.to_vec();
        pal.extend(Finish::ALL.map(Finish::color));
        let mut rng = Rng::new(5);
        let mix = ColorSource { mode: ColorMode::Random, palette: &pal, ..Default::default() };
        for _ in 0..200 {
            assert!(real.contains(&mix.pick_for(&mut rng, None)));
        }
        for f in Finish::ALL {
            assert!(real.contains(&nearest_in_palette(f.color(), &pal)));
        }
        assert_eq!(finishes_like(&[Rgb(0xd0, 0x9f, 0x38), Rgb(200, 30, 30)]), [Finish::Gold]);
        assert!(finishes_like(&real).is_empty());
    }

    #[test]
    fn special_colours_are_kept_apart() {
        for f in Finish::ALL {
            let c = f.color();
            assert_eq!((c.finish(), c.name()), (Some(f), f.label().to_string()));
            assert_eq!(Rgb::hex(&c.to_hex()), c);
            assert_eq!(c.plain().finish(), None);
            let s = ColorSource { mode: ColorMode::Shades, base: c, ..Default::default() };
            assert_eq!(s.pick_for(&mut Rng::new(1), None), c);
        }
        assert_eq!(Rgb(1, 2, 3).finish(), None);
        assert_eq!(Rgb(1, 2, 3).plain(), Rgb(1, 2, 3));
    }

    #[test]
    fn one_tile_is_recoloured_or_removed() {
        let mut d = Document::default();
        let id = d.add_row(RowKind::Stroke, vec![v2(0.0, 100.0), v2(100.0, 100.0)], false, RowParams::default(), None, &src());
        let before: Vec<Rgb> = d.rows[0].tesserae.iter().map(|t| d.rows[0].color_of(t)).collect();
        assert!(d.set_tile_color(id, 2, Rgb(1, 2, 3)));
        for (k, t) in d.rows[0].tesserae.iter().enumerate() {
            assert_eq!(d.rows[0].color_of(t), if k == 2 { Rgb(1, 2, 3) } else { before[k] });
        }
        assert!(d.remove_tile(id, 2));
        assert_eq!(d.rows[0].tesserae.len(), before.len() - 1);
        assert!(d.rows[0].tesserae.iter().all(|t| d.rows[0].color_of(t) != Rgb(1, 2, 3)));
        assert!(!d.remove_tile(id, 999) && !d.set_tile_color(id, 999, Rgb(0, 0, 0)));
        while !d.rows.is_empty() {
            assert!(d.remove_tile(id, 0));
        }
    }

    #[test]
    fn crossing_row_is_not_bent() {
        let mut d = Document::default();
        let p = RowParams::default();
        d.add_row(RowKind::Stroke, vec![v2(0.0, 100.0), v2(100.0, 100.0), v2(200.0, 100.0)], false, p.clone(), None, &src());
        let ctrl = vec![v2(60.0, 20.0), v2(100.0, 100.0), v2(140.0, 180.0)];
        if let Some((c, _)) = d.hug_stroke(&ctrl, &p) {
            let path = catmull_rom(&c, 8);
            let worst = path.iter().map(|q| dist_point_segment(*q, v2(60.0, 20.0), v2(140.0, 180.0))).fold(0.0, f32::max);
            assert!(worst < 0.5, "moved by {worst}");
        }
    }

    #[test]
    fn anchored_row_keeps_one_edge_straight() {
        let p = RowParams { irregularity: 1.0, anchor: 1.0, ..Default::default() };
        let mut rng = Rng::new(3);
        let tiles = lay_along(&[v2(0.0, 0.0), v2(200.0, 0.0)], false, &p, &mut rng);
        // +n is the left normal; with y down the anchored edge is at y = -width/2 for every piece.
        let n = v2(1.0, 0.0).perp();
        for t in &tiles {
            let edge = t.poly.iter().map(|q| q.dot(n)).fold(f32::MIN, f32::max);
            assert!((edge - p.width * 0.5).abs() < 0.01, "edge {edge}");
        }
    }

    #[test]
    fn eraser_and_paint_brush() {
        let mut d = Document::default();
        let p = RowParams { irregularity: 0.0, auto_trim: false, ..Default::default() };
        let id = d.add_row(RowKind::Polyline, vec![v2(0.0, 50.0), v2(135.0, 50.0)], false, p, None, &src());
        let n0 = d.tessera_count();
        let painted = d.brush_at(v2(20.0, 50.0), 4.0, Some(Rgb(1, 2, 3)));
        assert_eq!(painted, 1);
        let r = &d.rows[d.row_index(id).unwrap()];
        assert_eq!(r.tesserae.iter().filter(|t| r.color_of(t) == Rgb(1, 2, 3)).count(), 1);
        let erased = d.brush_at(v2(60.0, 50.0), 10.0, None);
        assert!(erased >= 1);
        assert_eq!(d.tessera_count(), n0 - erased);
        assert!(d.rows[d.row_index(id).unwrap()].baked, "erased rows are not laid again");
    }

    #[test]
    fn document_roundtrip_json() {
        let mut d = Document::default();
        d.add_row(RowKind::Stroke, vec![v2(0.0, 0.0), v2(40.0, 30.0), v2(90.0, 10.0)], false, RowParams::default(), None, &src());
        let s = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&s).unwrap();
        assert_eq!(back.tessera_count(), d.tessera_count());
    }
}
