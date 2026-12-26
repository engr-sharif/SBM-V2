//! A concept cap over the Northwest Pit, as ONE design file says it.
//!
//! The file is the single source of truth: what the layers are called and how
//! they are drawn, the numbers with their labels, the notes round the edge and
//! the surface itself are all read from it, and nothing about a design is
//! written down anywhere else. (js/capdesign.js is the current app's reader;
//! this one accepts what it accepts and refuses what it refuses, in the same
//! words.)
//!
//! A design becomes ordinary layers (`Design::layers`): one for each layer of
//! the file, then the surface, then how deep the fill under it is. The pack
//! declares the layers of the designs it carries in its catalog, so their rows
//! are there before the file is (`catalog::DesignDecl`); the file itself is a
//! chunk of its own (`d/cap_r8`), fetched the first time one of them is
//! switched on. A file someone opens goes through the same reader and becomes
//! the same layers.
//!
//! A file is read WHOLE before anything is made of it: its shape, every
//! coordinate, the raster's header and the raster itself.

use crate::catalog::{Class, LayerDecl, Naming, Stroke, Symbol};
use crate::layer::{col, st, Layer, J};
use crate::rig;
use crate::surface::Surface;
use crate::work::own::level_text;
use crate::glam::DVec3;
use serde_json::{json, Value};

/// What every layer of a design begins with.
pub const PREFIX: &str = "framework/cap_";
/// The surface, and the fill under it. (A file's own layers have keys that
/// begin with a letter, so neither can be one of them.)
pub const SURFACE: &str = "framework/cap_3d_surface";
pub const DEPTH: &str = "framework/cap_3d_depth";
/// Their heading in the layer tree.
pub const SUB: &str = "Northwest Pit cap";
/// The name of the analysis that fills the depth layer.
pub const DEPTH_JOB: &str = "capdepth";

const MAX_SIDE: f64 = 2048.0;
const MAX_CELLS: f64 = 2_000_000.0;
const MAX_POINTS: usize = 400_000;
/// Feet beyond the survey a design's coordinates may lie.
const BEYOND: f64 = 1000.0;

/// A number of the design, or words where a number would not do.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub label: String,
    pub value: J,
    pub unit: String,
    /// Decimals to say it with, where the file says.
    pub dp: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Poly,
    Line,
    Point,
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feat {
    /// Its points; one for a point or a note.
    pub pts: Vec<[f64; 2]>,
    pub closed: bool,
    pub props: Vec<(String, J)>,
}

impl Feat {
    fn prop(&self, k: &str) -> Option<&J> {
        self.props.iter().find(|p| p.0 == k).map(|p| &p.1)
    }
    fn number(&self, k: &str) -> Option<f64> {
        self.prop(k).and_then(J::f)
    }
    /// The words of an attribute, a number written as one.
    fn words(&self, k: &str) -> Option<String> {
        match self.prop(k)? {
            J::Str(s) if !s.is_empty() => Some(s.clone()),
            J::Num(n) => Some(crate::layer::js_num(n.as_f64()?)),
            _ => None,
        }
    }
}

/// One layer as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub struct FileLayer {
    pub key: String,
    pub name: String,
    pub kind: FileKind,
    pub color: String,
    /// The colour it takes in 3D, where the file gives one.
    pub color3d: Option<String>,
    pub weight: f64,
    pub dash: Option<[f32; 2]>,
    pub fill: f64,
    /// On when the design's layers are shown together.
    pub on: bool,
    /// Drawn at each feature's `elev_ft` and not on the ground: the cap's contours.
    pub level: bool,
    pub features: Vec<Feat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    pub schema: u8,
    pub id: String,
    pub rev: String,
    pub date: String,
    pub title: String,
    pub status: String,
    pub author: String,
    pub crs: String,
    pub basis: String,
    pub numbers: Vec<Entry>,
    pub params: Vec<Entry>,
    pub surface_name: String,
    pub surface_color: String,
    pub surface_opacity: f32,
    pub surface_on: bool,
    pub layers: Vec<FileLayer>,
    /// The top of the cap: a step a node, as the file's raster holds it.
    pub top: Surface,
    /// How many of its nodes have a height, and the lowest and highest of them.
    pub nodes: usize,
    pub lo: f64,
    pub hi: f64,
}

// ------------------------------------------------------------ reading

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
/// Words, cut to length: a number is written as one, anything else is nothing.
fn words(j: &J, n: usize) -> String {
    match j {
        J::Str(s) => cut(s, n),
        J::Num(v) => cut(&crate::layer::js_num(v.as_f64().unwrap_or(0.0)), n),
        J::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}
fn colour6(j: &J) -> Option<String> {
    j.s().filter(|s| s.len() == 7 && crate::catalog::colour(s).is_some()).map(String::from)
}
fn dash_of(j: &J) -> Option<[f32; 2]> {
    let s = j.s()?;
    if s.len() > 24 || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ' ') {
        return None;
    }
    let v: Vec<f32> = s.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    let (a, b) = (*v.first()?, *v.get(1).unwrap_or(v.first()?));
    (a > 0.0 && b > 0.0).then_some([a, b])
}

/// `[{key, label, value, unit, dp}]`, or — in the first export — `{key: value}`.
fn entries(j: &J, what: &str) -> Result<Vec<Entry>, String> {
    let list: Vec<J> = match j {
        J::Null => Vec::new(),
        J::Arr(a) => a.clone(),
        J::Obj(o) => o.iter().map(|(k, v)| J::Obj(vec![("key".into(), J::Str(k.clone())), ("value".into(), v.clone())])).collect(),
        _ => return Err(format!("\"{what}\" is not a list")),
    };
    if list.len() > 60 {
        return Err(format!("\"{what}\" has more than 60 entries"));
    }
    let mut out: Vec<Entry> = Vec::new();
    for (i, e) in list.iter().enumerate() {
        if !matches!(e, J::Obj(_)) {
            return Err(format!("\"{what}\" entry {} is not an object", i + 1));
        }
        let key = words(e.get("key"), 40);
        if key.is_empty() || out.iter().any(|o| o.key == key) {
            return Err(format!("\"{what}\" entry {} has no key of its own", i + 1));
        }
        let value = match e.get("value") {
            J::Num(n) => J::Num(n.clone()),
            v => J::Str(words(v, 80)),
        };
        let label = words(e.get("label"), 80);
        out.push(Entry {
            label: if label.is_empty() { key.replace('_', " ") } else { label },
            key,
            value,
            unit: words(e.get("unit"), 20),
            dp: e.get("dp").f().map(|d| d.round().clamp(0.0, 6.0) as u8),
        });
    }
    Ok(out)
}

/// A feature's attributes: numbers, words and yes or no; sixteen at most.
fn props(j: &J) -> Vec<(String, J)> {
    let J::Obj(o) = j else { return Vec::new() };
    let mut out: Vec<(String, J)> = Vec::new();
    for (k, v) in o {
        if out.len() >= 16 {
            break;
        }
        let v = match v {
            J::Num(_) | J::Bool(_) => v.clone(),
            J::Str(s) => J::Str(cut(s, 600)),
            _ => continue,
        };
        out.push((cut(k, 30), v));
    }
    out
}

/// Is this text meant as a cap design? Asked of a file opened anywhere in the
/// app before it is read as a session, so a design is read as one — and one
/// that is wrong is refused as one, with the reason.
pub fn looks_like(text: &str) -> bool {
    if !["\"schema\"", "\"raster\"", "\"layers\"", "\"rev\""].iter().all(|k| text.contains(k)) {
        return false;
    }
    serde_json::from_str::<J>(text).is_ok_and(|j| j.get("schema").f().is_some() && !matches!(j.get("rev"), J::Null) && matches!(j.get("raster"), J::Obj(_)) && matches!(j.get("layers"), J::Arr(_)))
}

/// A design file, read and checked whole. `site` is the box of the survey
/// (`[x0, y0, x1, y1]`, world feet), which every coordinate must lie near.
/// The refusal says in words what is wrong.
pub fn read(text: &str, site: Option<[f64; 4]>) -> Result<Design, String> {
    let raw: J = serde_json::from_str(text).map_err(|_| "it is not a JSON file".to_string())?;
    if !matches!(raw, J::Obj(_)) {
        return Err("the file is not a cap design (no design object in it)".into());
    }
    let schema = match raw.get("schema").f() {
        Some(v) if v == 1.0 => 1u8,
        Some(v) if v == 2.0 => 2,
        _ => return Err("the file is not a cap design (schema 1 or 2 expected)".into()),
    };
    let rev = words(raw.get("rev"), 40).trim().to_string();
    if rev.is_empty() {
        return Err("the design has no revision id (rev)".into());
    }
    let mut src: Vec<J> = raw.get("layers").arr().to_vec();
    if src.is_empty() {
        return Err("the design has no layers".into());
    }
    if src.len() > 60 {
        return Err("the design has more than 60 layers".into());
    }
    let near = site.map(|b| [b[0] - BEYOND, b[1] - BEYOND, b[2] + BEYOND, b[3] + BEYOND]);
    let mut count = 0usize;
    let mut place = |x: Option<f64>, y: Option<f64>, what: &str| -> Result<[f64; 2], String> {
        let (Some(x), Some(y)) = (x, y) else { return Err(format!("a coordinate in {what} is not a number")) };
        if near.is_some_and(|b| x < b[0] || y < b[1] || x > b[2] || y > b[3]) {
            return Err(format!("a coordinate in {what} is off the site (E {x:.0}, N {y:.0}). State Plane feet expected"));
        }
        count += 1;
        if count > MAX_POINTS {
            return Err(format!("the design has more than {MAX_POINTS} points"));
        }
        Ok([x, y])
    };
    if schema == 1 {
        // the first export carried these three beside the layers
        let has = |k: &str, src: &[J]| src.iter().any(|l| l.get("key").s() == Some(k));
        let o = |v: Vec<(&str, J)>| crate::layer::obj(v);
        let pt = |p: &J| J::Arr(vec![p.get("x").clone(), p.get("y").clone()]);
        if let (J::Arr(a), false) = (raw.get("points"), has("points", &src)) {
            src.push(o(vec![("key", st("points")), ("name", st("Rim low points and survey")), ("kind", st("point")), ("color", st("#FFD400")), ("features", J::Arr(a.iter().map(|p| o(vec![("pt", pt(p)), ("props", p.clone())])).collect()))]));
        }
        if let (J::Arr(a), false) = (raw.get("segments"), has("segments", &src)) {
            let f = a.iter().map(|s| o(vec![("pt", pt(s)), ("props", o(vec![("id", s.get("n").clone()), ("name", s.get("name").clone()), ("edge_ft", s.get("edge_ft").clone()), ("note", s.get("text").clone())]))])).collect();
            src.push(o(vec![("key", st("segments")), ("name", st("Perimeter segment notes")), ("kind", st("note")), ("color", st("#FFFFFF")), ("features", J::Arr(f))]));
        }
        if let (J::Arr(a), false) = (raw.get("sections"), has("sections", &src)) {
            let f = a.iter().map(|s| o(vec![("pts", s.get("pts").clone()), ("closed", J::Bool(false)), ("props", o(vec![("name", st(&format!("Section {}", words(s.get("name"), 20)))), ("label", s.get("name").clone())]))])).collect();
            src.push(o(vec![("key", st("sections")), ("name", st("Section lines")), ("kind", st("line")), ("color", st("#00E5FF")), ("dash", st("8 6")), ("on", J::Bool(false)), ("features", J::Arr(f))]));
        }
    }
    let mut layers: Vec<FileLayer> = Vec::new();
    for (i, l) in src.iter().enumerate() {
        if !matches!(l, J::Obj(_)) {
            return Err(format!("layer {} is not an object", i + 1));
        }
        let key = words(l.get("key"), 24);
        if !key.starts_with(|c: char| c.is_ascii_lowercase()) || !key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return Err(format!("layer {} has no usable key (lower case letters, digits, underscore)", i + 1));
        }
        if layers.iter().any(|o| o.key == key) {
            return Err(format!("two layers share the key \"{key}\""));
        }
        let kind = match l.get("kind").s() {
            Some("poly") => FileKind::Poly,
            Some("line") => FileKind::Line,
            Some("point") => FileKind::Point,
            Some("note") => FileKind::Note,
            _ => return Err(format!("layer \"{key}\" has the kind \"{}\" (poly, line, point or note expected)", words(l.get("kind"), 20))),
        };
        let J::Arr(feats) = l.get("features") else { return Err(format!("layer \"{key}\" has no features list")) };
        if feats.len() > 20_000 {
            return Err(format!("layer \"{key}\" has more than 20,000 features"));
        }
        let marks = matches!(kind, FileKind::Point | FileKind::Note);
        let mut features = Vec::with_capacity(feats.len());
        for (k, f) in feats.iter().enumerate() {
            let what = format!("layer \"{key}\", feature {}", k + 1);
            if !matches!(f, J::Obj(_)) {
                return Err(format!("{what} is not an object"));
            }
            let own = props(f.get("props"));
            if marks {
                let p = f.get("pt");
                features.push(Feat { pts: vec![place(p.at(0).f(), p.at(1).f(), &what)?], closed: false, props: own });
                continue;
            }
            let pts = f.get("pts").arr();
            if pts.len() < if kind == FileKind::Poly { 3 } else { 2 } {
                return Err(format!("{what} has too few points"));
            }
            let pts = pts.iter().map(|q| place(q.at(0).f(), q.at(1).f(), &what)).collect::<Result<Vec<_>, _>>()?;
            features.push(Feat { pts, closed: kind == FileKind::Poly || f.get("closed") == &J::Bool(true), props: own });
        }
        let level = l.get("three").s() == Some("level");
        if level && marks {
            return Err(format!("layer \"{key}\" is a {} layer and cannot be drawn as \"level\" in 3D", l.get("kind").s().unwrap_or("point")));
        }
        if level && !features.iter().any(|f| f.number("elev_ft").is_some()) {
            return Err(format!("layer \"{key}\" is marked \"level\" for 3D but none of its features has an elev_ft"));
        }
        let name = words(l.get("name"), 80);
        layers.push(FileLayer {
            name: if name.is_empty() { key.clone() } else { name },
            key,
            kind,
            color: colour6(l.get("color")).unwrap_or("#D40000".into()),
            color3d: colour6(l.get("color3d")),
            weight: l.get("weight").f().map_or(1.5, |w| w.clamp(0.3, 8.0)),
            dash: dash_of(l.get("dash")),
            fill: l.get("fill").f().map_or(0.1, |v| v.clamp(0.0, 1.0)),
            on: l.get("on") != &J::Bool(false),
            level,
            features,
        });
    }

    // the raster: its header first, so that nothing is unpacked that could not be used
    let r = raw.get("raster");
    if !matches!(r, J::Obj(_)) {
        return Err("the design has no cap surface raster".into());
    }
    let Some(png) = r.get("png").s().and_then(|s| s.strip_prefix("data:image/png;base64,")) else { return Err("the cap surface raster is not a PNG data URL".into()) };
    let whole = |k: &str| r.get(k).f().filter(|v| v.fract() == 0.0 && *v >= 2.0);
    let (Some(w), Some(h)) = (whole("w"), whole("h")) else { return Err("the cap surface raster has no usable size (w, h)".into()) };
    if w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_CELLS {
        return Err(format!("the cap surface raster is {w} x {h} cells. The most this viewer takes is {MAX_SIDE} on a side and {MAX_CELLS} in all"));
    }
    let Some(cell) = r.get("cell").f().filter(|c| *c > 0.0 && *c <= 200.0) else { return Err("the cap surface raster has no usable cell size (ft)".into()) };
    let (Some(x0), Some(y0)) = (r.get("x0").f(), r.get("y0").f()) else { return Err("the cap surface raster has no origin (x0, y0)".into()) };
    place(Some(x0), Some(y0), "the cap surface raster origin")?;
    place(Some(x0 + (w - 1.0) * cell), Some(y0 + (h - 1.0) * cell), "the cap surface raster far corner")?;
    let (Some(zmin), Some(zstep)) = (r.get("zmin").f(), r.get("step").f().filter(|s| *s > 0.0 && *s <= 10.0)) else { return Err("the cap surface raster has no usable zmin and step".into()) };
    if zmin < -1500.0 || zmin + 65535.0 * zstep > 40000.0 {
        return Err("the cap surface raster elevations are out of range (ft)".into());
    }
    let bytes = from_base64(png).ok_or("the cap surface raster is not valid base64")?;
    let v = png_steps(&bytes, w as usize, h as usize)?;
    let top = Surface { x0, y0, cell, w: w as usize, h: h as usize, zmin, zstep, v };
    let (mut nodes, mut lo, mut hi) = (0usize, f64::INFINITY, f64::NEG_INFINITY);
    for s in top.v.iter().filter(|s| **s != 0) {
        let z = zmin + (*s as f64 - 1.0) * zstep;
        nodes += 1;
        lo = lo.min(z);
        hi = hi.max(z);
    }
    if nodes == 0 {
        return Err("the cap surface raster has no cap elevations in it".into());
    }

    let s = raw.get("surface");
    let or = |v: String, d: &str| if v.is_empty() { d.to_string() } else { v };
    Ok(Design {
        schema,
        id: words(raw.get("id"), 40),
        rev,
        date: words(raw.get("date"), 20),
        title: or(words(raw.get("title"), 120), "Cap design"),
        status: words(raw.get("status"), 300),
        author: words(raw.get("author"), 80),
        crs: words(raw.get("crs"), 120),
        basis: words(raw.get("basis"), 200),
        numbers: entries(raw.get("numbers"), "numbers")?,
        params: entries(raw.get("params"), "params")?,
        surface_name: or(words(s.get("name"), 60), "Cap surface in 3D"),
        surface_color: colour6(s.get("color")).unwrap_or("#3B82F6".into()),
        surface_opacity: s.get("opacity").f().map_or(0.62, |v| v.clamp(0.05, 1.0)) as f32,
        surface_on: s.get("on") != &J::Bool(false),
        layers,
        top,
        nodes,
        lo,
        hi,
    })
}

/// The four bytes a design file begins with in a pack.
pub const MAGIC: &[u8; 4] = b"SBD1";

/// A design file as a pack carries it: its text as it is, deflated.
pub fn pack(text: &str) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9));
    out
}

/// The text again.
pub fn unpack(bytes: &[u8]) -> Result<String, String> {
    let head = bytes.get(..8).filter(|h| &h[..4] == MAGIC).ok_or("not a cap design as a pack carries one")?;
    let n = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let text = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], n.min(64 << 20)).map_err(|_| "a cap design that does not inflate")?;
    if text.len() != n {
        return Err("a cap design that is cut short".into());
    }
    String::from_utf8(text).map_err(|_| "a cap design that is not text".into())
}

fn from_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let s = s.trim_end_matches('=');
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// The steps of a terrain-RGB picture (`R * 256 + G`; 0 is nothing), the north
/// row first. The picture's own header must agree with the size the file gives
/// before a pixel is read. Eight bits a channel, RGB or RGBA, not interlaced:
/// what every export of a design writes.
fn png_steps(b: &[u8], w: usize, h: usize) -> Result<Vec<u16>, String> {
    if b.len() < 33 || &b[..8] != b"\x89PNG\r\n\x1a\n" || &b[12..16] != b"IHDR" {
        return Err("the cap surface raster is not a PNG image".into());
    }
    let be = |k: usize| u32::from_be_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]) as usize;
    let (pw, ph) = (be(16), be(20));
    if (pw, ph) != (w, h) {
        return Err(format!("the cap surface raster says {w} x {h} cells but its image is {pw} x {ph}"));
    }
    let bpp = match (b[24], b[25], b[28]) {
        (8, 2, 0) => 3,
        (8, 6, 0) => 4,
        _ => return Err("the cap surface raster image could not be read (an 8-bit RGB picture expected)".into()),
    };
    let bad = || "the cap surface raster image could not be read".to_string();
    let (mut at, mut idat) = (8usize, Vec::new());
    while at + 8 <= b.len() {
        let n = be(at);
        let body = b.get(at + 8..(at + 8).checked_add(n).ok_or_else(bad)?).ok_or_else(bad)?;
        match &b[at + 4..at + 8] {
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + n;
    }
    let line = w * bpp;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, (line + 1) * h).map_err(|_| bad())?;
    if raw.len() != (line + 1) * h {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(w * h);
    let mut before = vec![0u8; line];
    for row in raw.chunks_exact(line + 1) {
        let mut cur = row[1..].to_vec();
        for i in 0..line {
            let left = if i >= bpp { cur[i - bpp] } else { 0 } as i32;
            let up = before[i] as i32;
            let corner = if i >= bpp { before[i - bpp] } else { 0 } as i32;
            let add = match row[0] {
                0 => 0,
                1 => left,
                2 => up,
                3 => (left + up) / 2,
                4 => {
                    let p = left + up - corner;
                    let (a, b, c) = ((p - left).abs(), (p - up).abs(), (p - corner).abs());
                    if a <= b && a <= c { left } else if b <= c { up } else { corner }
                }
                _ => return Err(bad()),
            };
            cur[i] = cur[i].wrapping_add(add as u8);
        }
        out.extend(cur.chunks_exact(bpp).map(|p| (p[0] as u16) << 8 | p[1] as u16));
        before = cur;
    }
    Ok(out)
}

// ------------------------------------------------------------ the surface

impl Design {
    /// The top of the cap at a point: between its four nodes. None off the cap
    /// — which is where the NEAREST node has no height: read between the nodes
    /// across the cap's edge, a value would be made up.
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        let t = &self.top;
        let (fx, fy) = ((x - t.x0) / t.cell, (y - t.y0) / t.cell);
        if !(fx >= 0.0 && fy >= 0.0) {
            return None;
        }
        let (i, j) = (fx.floor() as usize, fy.floor() as usize);
        if i + 1 >= t.w || j + 1 >= t.h || t.z((fx + 0.5) as usize, (fy + 0.5) as usize).is_nan() {
            return None;
        }
        let c = [t.z(i, j), t.z(i + 1, j), t.z(i, j + 1), t.z(i + 1, j + 1)].map(f64::from);
        if c.iter().any(|v| v.is_nan()) {
            return c.into_iter().find(|v| !v.is_nan());
        }
        let (u, v) = (fx - i as f64, fy - j as f64);
        Some(c[0] * (1.0 - u) * (1.0 - v) + c[1] * u * (1.0 - v) + c[2] * (1.0 - u) * v + c[3] * u * v)
    }

    /// Where a ray meets the top of the cap from above, in a world whose heights are `z_scale` times what they are.
    pub fn raycast(&self, o: DVec3, d: DVec3, z_scale: f64) -> Option<DVec3> {
        struct Top<'a>(&'a Design, f64);
        impl rig::Surface for Top<'_> {
            fn height(&self, x: f64, y: f64) -> Option<f64> {
                self.0.at(x, y).map(|z| z * self.1)
            }
        }
        // from where the ray comes over the raster: the march is then short, and cannot step across it
        let b = self.extent();
        let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
        for (p, v, lo, hi) in [(o.x, d.x, b[0], b[2]), (o.y, d.y, b[1], b[3])] {
            if v.abs() < 1e-12 {
                if p < lo || p > hi {
                    return None;
                }
                continue;
            }
            let (a, c) = ((lo - p) / v, (hi - p) / v);
            t0 = t0.max(a.min(c));
            t1 = t1.min(a.max(c));
        }
        // and from no higher than just over its crown
        if d.z < 0.0 {
            t0 = t0.max(((self.hi + 2.0) * z_scale - o.z) / d.z);
        }
        if t0 >= t1 {
            return None;
        }
        use rig::Surface as _;
        Top(self, z_scale).raycast(o + d * t0, d)
    }

    /// The box the raster's nodes lie in: `[x0, y0, x1, y1]`.
    pub fn extent(&self) -> [f64; 4] {
        let t = &self.top;
        [t.x0, t.y0, t.x0 + (t.w - 1) as f64 * t.cell, t.y0 + (t.h - 1) as f64 * t.cell]
    }

    /// The outline the cap is built within: its limit (`caplimit`), or in the
    /// first export the limit of its fill. None where the file has neither as
    /// a polygon: the raster is then all there is to go by.
    pub fn limit(&self) -> Option<&[[f64; 2]]> {
        ["caplimit", "fill"].iter().find_map(|k| self.layers.iter().find(|l| l.key == *k && l.kind == FileKind::Poly)).and_then(|l| l.features.first()).map(|f| &f.pts[..])
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.numbers.iter().chain(&self.params).find(|e| e.key == key).and_then(|e| e.value.f())
    }

    /// Where a design comes from, in a line, for its layers' information and
    /// for every file written of them: that it is a concept is in it.
    pub fn provenance(&self) -> String {
        let when = if self.date.is_empty() { String::new() } else { format!(", {}", self.date) };
        let mut s = format!("CONCEPT. {}, {}{when}.", self.title, self.rev);
        for more in [&self.status, &self.basis, &self.crs, &self.author] {
            if !more.is_empty() {
                s.push(' ');
                s.push_str(more);
            }
        }
        s
    }

    // -------------------------------------------------------- its layers

    /// Its layers as the engine takes them, in the file's order, then the
    /// surface and the fill's depth. `key` is the design's own (`d/cap_r8`):
    /// the pack key its file has, or would have; attributes are kept under it.
    pub fn build(&self, key: &str) -> Vec<Built> {
        let mut out: Vec<Built> = self.layers.iter().map(|l| self.layer(l, key)).collect();
        let info = Some(self.provenance());
        let mut top = Layer::new(SURFACE, Some(SUB), &self.surface_name, false, vec![Class { fill: Some(self.surface_color.clone()), ..Default::default() }], info.clone());
        top.decl.chunk = String::new();
        top.decl.props = None;
        top.decl.sheet = Some(key.to_string());
        top.decl.opacity = Some(self.surface_opacity);
        let mut depth = Layer::new(DEPTH, Some(SUB), "Fill depth under the cap", false, vec![Class { fill: Some("#EE7B51".into()), ..Default::default() }], info);
        depth.decl.chunk = String::new();
        depth.decl.props = None;
        depth.decl.worked = Some(DEPTH_JOB.into());
        out.extend([top, depth].map(|layer| Built { layer, z: Vec::new() }));
        out
    }

    fn layer(&self, l: &FileLayer, key: &str) -> Built {
        let line = |name: &str, k: f64, labelled: bool| Class {
            name: name.into(),
            stroke: Some(Stroke { color: l.color.clone(), width: (l.weight * k) as f32, casing: if l.weight * k >= 1.5 { 1.0 } else { 0.7 }, dash: l.dash, flow: 0.0 }),
            fill: (l.kind == FileKind::Poly).then(|| col(&l.color, l.fill)),
            point: None,
            labelled,
            naming: labelled.then(|| Naming { style: "note".into(), ..Default::default() }),
        };
        let major = |f: &Feat| f.prop("major") == Some(&J::Bool(true));
        let two = l.features.iter().any(major);
        let mark = |size: f32, color: &str, outline: &str, labelled: bool| Class { point: Some(Symbol { shape: "circle".into(), size, color: color.into(), outline: Some(outline.into()) }), labelled, ..Default::default() };
        let classes = match l.kind {
            FileKind::Point => vec![mark(12.0, &l.color, "#12181C", false)],
            // a numbered note: a white mark ringed in its colour (white is the file's word for "as they are": red)
            FileKind::Note => vec![mark(13.0, "#FFFFFF", if l.color.eq_ignore_ascii_case("#FFFFFF") { "#D40000" } else { &l.color }, true)],
            _ if two => vec![line("contour", 1.0, false), line("index contour", 1.9, true)],
            _ => vec![line("", 1.0, false)],
        };
        let mut out = Layer::new(&format!("{PREFIX}{}", l.key), Some(SUB), &l.name, false, classes, Some(self.provenance()));
        out.decl.chunk = key.to_string();
        out.decl.props = Some(format!("p/{key}/{}", l.key));
        out.decl.level = l.level.then(|| l.color3d.clone().unwrap_or(l.color.clone()));
        (out.decl.label_max_ft_per_px, out.decl.label_priority) = match l.kind {
            FileKind::Note => (Some(2.5), 6.0),
            _ => (Some(1.6), 2.0),
        };
        let mut z = Vec::with_capacity(l.features.len());
        for f in &l.features {
            let elev = f.number("elev_ft");
            let name = f.words("name").unwrap_or_else(|| l.name.clone());
            let label = match l.kind {
                FileKind::Note => f.words("id").map_or(name.clone(), |id| format!("{id}. {name}")),
                FileKind::Point => name.clone(),
                _ => match (elev, f.number("depth_ft")) {
                    (Some(e), _) => level_text(e),
                    (_, Some(d)) => format!("{} of fill", level_text(d)),
                    _ => name.clone(),
                },
            };
            // the file's own words, then whose they are: a row that leaves as a file says it is a concept
            let mut p: Vec<(String, J)> = f.props.iter().filter(|p| p.0 != "color").cloned().collect();
            p.push(("design".into(), st(&format!("{} cap, concept", self.rev))));
            let p = J::Obj(p);
            let class = (two && major(f)) as u16;
            match l.kind {
                FileKind::Point | FileKind::Note => out.point(0, &label, f.pts[0], p),
                FileKind::Poly => out.polygon(0, &label, &[(f.pts.clone(), false)], p),
                FileKind::Line => {
                    let mut run = f.pts.clone();
                    if f.closed && run.first() != run.last() {
                        run.push(run[0]);
                    }
                    out.line(class, &label, &[run], p);
                }
            }
            if out.geom.features.len() > z.len() {
                // a mark with a colour of its own
                if let Some(c) = f.prop("color").and_then(colour6_of) {
                    out.geom.features.last_mut().expect("just added").tint = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
                }
                z.push(elev);
            }
        }
        Built { layer: out, z }
    }

    /// Everything about it that is said and not drawn, for its card: the
    /// heading, the numbers and the parameters in the file's order and words,
    /// the notes, and which of its layers are shown together.
    pub fn info(&self) -> Value {
        let list = |v: &[Entry]| -> Vec<Value> { v.iter().map(|e| json!({ "key": e.key, "label": e.label, "value": e.value, "unit": e.unit, "dp": e.dp })).collect() };
        let notes: Vec<Value> = self
            .layers
            .iter()
            .filter(|l| l.kind == FileKind::Note)
            .flat_map(|l| l.features.iter().map(|f| json!({ "id": f.words("id"), "name": f.words("name").unwrap_or_default(), "edge_ft": f.words("edge_ft"), "note": f.words("note").unwrap_or_default() })))
            .collect();
        let mut shown: Vec<String> = self.layers.iter().filter(|l| l.on).map(|l| format!("{PREFIX}{}", l.key)).collect();
        if self.surface_on {
            shown.push(SURFACE.into());
        }
        json!({
            "rev": self.rev, "date": self.date, "title": self.title, "status": self.status, "author": self.author, "crs": self.crs, "basis": self.basis,
            "numbers": list(&self.numbers), "params": list(&self.params), "notes": notes, "shown": shown, "about": self.provenance(),
            "surface": { "nodes": self.nodes, "cell": self.top.cell, "w": self.top.w, "h": self.top.h, "lo": self.lo, "hi": self.hi, "x0": self.top.x0, "y0": self.top.y0 },
        })
    }

    /// What a drawing calls a layer of it, before the class: the design, and that it is a concept.
    pub fn cad_label(&self, id: &str) -> String {
        format!("CAP {} CONCEPT {}", self.rev, id.strip_prefix(PREFIX).unwrap_or(id))
    }
}

fn colour6_of(j: &J) -> Option<[u8; 4]> {
    colour6(j).and_then(|c| crate::catalog::colour(&c))
}

/// A layer of a design, with the elevation each feature carries: a contour's
/// level, a low point's height.
pub struct Built {
    pub layer: Layer,
    pub z: Vec<Option<f64>>,
}

impl Built {
    pub fn decl(&self) -> &LayerDecl {
        &self.layer.decl
    }
}
