//! Import and export of colour palettes as JSON, so the colours of real tiles (for example a
//! supplier's range) can be loaded instead of picked by hand.
//!
//! Format (`.json`):
//!
//! ```json
//! {
//!   "format": "mosaiccraft-palette",
//!   "version": 1,
//!   "name": "My glass tiles",
//!   "colors": [
//!     { "hex": "#3d6b55", "name": "Jade", "code": "G-112", "texture": "smalti" },
//!     { "rgb": [200, 120, 40], "name": "Amber" },
//!     "#f4efe6"
//!   ],
//!   "texture": "marble"
//! }
//! ```
//!
//! - `colors` is required; every entry is either a hex string (`"#rrggbb"`, `"rrggbb"` or `"#rgb"`)
//!   or an object with `hex` or `rgb` (three numbers 0–255) and optional `name`, `code` and
//!   `texture`.
//! - `texture` (of a colour, or of the whole file for the colours without one) is one of
//!   `smalti`, `vitreous_glass`, `ceramic`, `stone`, `marble`, `travertine`.
//! - `format`, `version` and `name` are optional when importing; a plain JSON array of colours
//!   is accepted as well. Duplicate colours are listed once.

use crate::app::MosaicApp;
use crate::model::{Material, Palette, Rgb};
use serde_json::{json, Value};

pub const FORMAT: &str = "mosaiccraft-palette";

/// Read one colour value: "#rrggbb", "rrggbb" or "#rgb".
fn parse_hex(s: &str) -> Result<Rgb, String> {
    let h = s.trim().trim_start_matches('#');
    let full = match h.len() {
        6 => h.to_string(),
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        _ => return Err(format!("“{s}” is not a colour (use #rrggbb)")),
    };
    let v = u32::from_str_radix(&full, 16).map_err(|_| format!("“{s}” is not a colour (use #rrggbb)"))?;
    Ok(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Parse a palette from JSON text (see the module documentation for the format).
pub fn parse(text: &str, fallback_name: &str) -> Result<Palette, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("Not valid JSON: {e}"))?;
    let texture_in = |o: &serde_json::Map<String, Value>, what: &str| -> Result<Option<Material>, String> {
        match o.get("texture").or_else(|| o.get("material")).and_then(|t| t.as_str()) {
            None => Ok(None),
            Some(t) => Material::from_key(t).map(Some).ok_or_else(|| format!("{what}: unknown texture “{t}” (use smalti, vitreous_glass, ceramic, stone, marble or travertine)")),
        }
    };
    let mut all_texture = None;
    let (name, list) = match &v {
        Value::Array(a) => (fallback_name.to_string(), a.clone()),
        Value::Object(o) => {
            if let Some(f) = o.get("format").and_then(|f| f.as_str()) {
                if f != FORMAT {
                    return Err(format!("Unknown format “{f}” (expected “{FORMAT}”)"));
                }
            }
            let list = o.get("colors").or_else(|| o.get("colours")).and_then(|c| c.as_array()).ok_or("The file has no “colors” list")?;
            let name = o.get("name").and_then(|n| n.as_str()).unwrap_or(fallback_name).to_string();
            all_texture = texture_in(o, "The palette")?;
            (name, list.clone())
        }
        _ => return Err("Expected an object with a “colors” list".into()),
    };
    let mut pal = Palette::new(name, Vec::new());
    for (i, e) in list.iter().enumerate() {
        let mut texture = None;
        let (c, label) = match e {
            Value::String(s) => (parse_hex(s)?, None),
            Value::Object(o) => {
                let c = if let Some(h) = o.get("hex").and_then(|h| h.as_str()) {
                    parse_hex(h)?
                } else if let Some(a) = o.get("rgb").and_then(|a| a.as_array()) {
                    let ch: Vec<u8> = a.iter().filter_map(|x| x.as_f64()).map(|x| x.round().clamp(0.0, 255.0) as u8).collect();
                    if ch.len() != 3 {
                        return Err(format!("Colour {}: “rgb” needs three numbers", i + 1));
                    }
                    Rgb(ch[0], ch[1], ch[2])
                } else {
                    return Err(format!("Colour {}: needs “hex” or “rgb”", i + 1));
                };
                let name = o.get("name").and_then(|n| n.as_str()).map(str::trim).filter(|s| !s.is_empty());
                let code = o.get("code").and_then(|n| n.as_str()).map(str::trim).filter(|s| !s.is_empty());
                let label = match (name, code) {
                    (Some(n), Some(c)) => Some(format!("{n} · {c}")),
                    (Some(n), None) => Some(n.to_string()),
                    (None, Some(c)) => Some(c.to_string()),
                    (None, None) => None,
                };
                texture = texture_in(o, &format!("Colour {}", i + 1))?;
                (c, label)
            }
            _ => return Err(format!("Colour {}: expected a hex string or an object", i + 1)),
        };
        if !pal.colors.contains(&c) {
            pal.colors.push(c);
        }
        if let Some(l) = label {
            pal.labels.insert(c.to_hex(), l);
        }
        if let Some(m) = texture.or(all_texture) {
            pal.textures.insert(c.to_hex(), m);
        }
    }
    if pal.colors.is_empty() {
        return Err("The file contains no colours".into());
    }
    Ok(pal)
}

/// Write a palette as JSON in the same format.
pub fn to_json(p: &Palette) -> String {
    let colors: Vec<Value> = p
        .colors
        .iter()
        .map(|c| {
            let mut e = json!({ "hex": c.to_hex() });
            if let Some(l) = p.label(*c) {
                let mut parts = l.splitn(2, " · ");
                e["name"] = json!(parts.next().unwrap_or(""));
                if let Some(code) = parts.next() {
                    e["code"] = json!(code);
                }
            }
            if let Some(m) = p.texture(*c) {
                e["texture"] = json!(m.key());
            }
            e
        })
        .collect();
    let v = json!({ "format": FORMAT, "version": 1, "name": p.name, "colors": colors });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

impl MosaicApp {
    /// Replace the palette with colours from a JSON file (one undo step).
    pub fn import_palette(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Colour palette (JSON)", &["json"]).set_title("Import colours").pick_file() else {
            return;
        };
        let fallback = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into());
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.flash(format!("Could not read the file: {e}"));
                return;
            }
        };
        match parse(&text, &fallback) {
            Ok(p) => {
                self.push_undo();
                let n = p.colors.len();
                self.current_color = p.colors[0];
                self.flash(format!("Imported {n} colours: {}", p.name));
                self.doc.palette = p;
            }
            Err(e) => self.flash(format!("Could not import the colours: {e}")),
        }
    }

    /// Save the palette as a JSON file.
    pub fn export_palette(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Colour palette (JSON)", &["json"])
            .set_file_name(format!("{}.json", self.doc.palette.name))
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, to_json(&self.doc.palette)) {
            Ok(()) => self.flash(format!("Palette saved: {}", path.display())),
            Err(e) => self.flash(format!("Could not save the palette: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_documented_format() {
        let t = r##"{ "format": "mosaiccraft-palette", "version": 1, "name": "Glass",
            "colors": [ { "hex": "#3d6b55", "name": "Jade", "code": "G-112" }, { "rgb": [200, 120, 40], "name": "Amber" }, "#fff", "#3D6B55" ] }"##;
        let p = parse(t, "x").unwrap();
        assert_eq!(p.name, "Glass");
        assert_eq!(p.colors, vec![Rgb(0x3d, 0x6b, 0x55), Rgb(200, 120, 40), Rgb(255, 255, 255)]);
        assert_eq!(p.label(Rgb(0x3d, 0x6b, 0x55)), Some("Jade · G-112"));
        assert_eq!(p.label(Rgb(200, 120, 40)), Some("Amber"));
    }

    #[test]
    fn plain_array_and_round_trip() {
        let p = parse(r##"["#102030", "405060"]"##, "Tiles").unwrap();
        assert_eq!(p.name, "Tiles");
        assert_eq!(p.colors.len(), 2);
        let mut q = p.clone();
        q.labels.insert("#102030".into(), "Night · N1".into());
        let back = parse(&to_json(&q), "y").unwrap();
        assert_eq!(back.colors, q.colors);
        assert_eq!(back.labels, q.labels);
    }

    #[test]
    fn textures_are_read_and_written() {
        let t = r##"{ "texture": "marble", "colors": [ { "hex": "#ffffff", "texture": "Vitreous glass" }, "#000000" ] }"##;
        let p = parse(t, "x").unwrap();
        assert_eq!(p.texture(Rgb(255, 255, 255)), Some(Material::VitreousGlass));
        assert_eq!(p.texture(Rgb(0, 0, 0)), Some(Material::Marble));
        let back = parse(&to_json(&p), "y").unwrap();
        assert_eq!(back.textures, p.textures);
        assert!(parse(r##"{ "colors": [ { "hex": "#fff", "texture": "cheese" } ] }"##, "x").unwrap_err().contains("texture"));
    }

    #[test]
    fn bad_files_explain_why() {
        assert!(parse("{", "x").unwrap_err().contains("JSON"));
        assert!(parse(r#"{"colors": []}"#, "x").unwrap_err().contains("no colours"));
        assert!(parse(r##"{"colors": ["#12"]}"##, "x").is_err());
        assert!(parse(r##"{"format": "other", "colors": ["#123456"]}"##, "x").unwrap_err().contains("Unknown format"));
    }
}
