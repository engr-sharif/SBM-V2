//! Layers of the user's own: a table brought in as ONE layer, and contours
//! worked out at an interval.
//!
//! A point the user drops is a feature of the store; a table of four hundred
//! wells is not four hundred of them. It is a layer, as the current app has it
//! (its "Add dataset"): named, drawn in one symbol and colour, a column to
//! label by and a column to colour by, its own row in the layer tree, its own
//! table, a card for each row with every column. Contours worked out over an
//! area are the same: thousands of lines belong in a layer, not in the list of
//! what was drawn.
//!
//! Such a layer is kept BY the store (`Store::owns`) so that bringing one in,
//! restyling it and taking it away are edits like any other — one undo each —
//! and it travels in the session under `layers` (the current app's sessions
//! carry theirs under `datasets`, and open as these). The engine draws each as
//! a layer of its own (`build`), keyed so that a layer changed is drawn again
//! and one unchanged is not (`props_key` carries the revision).

use crate::catalog::{Class, Naming, Stroke, Symbol};
use crate::csvin::{self, Affine, Attr, Crs, CrsChoice, Mapping};
use crate::layer::{num, st, Layer, J};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{coord_text, elev_text, Edit, Store};

/// A layer of the user's own, as the store keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub id: u64,
    /// Changed whenever the layer is: the engine draws it again when this moves.
    #[serde(default)]
    pub rev: u64,
    pub name: String,
    /// Where it came from: the file's name, or the area contours were worked out over.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub style: Style,
    pub body: Body,
}

/// How a layer of one's own is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub color: String,
    pub shape: String,
    /// Across, pixels.
    pub size: f32,
    /// Its names drawn on the view.
    #[serde(default)]
    pub labels: bool,
    /// The column a point is named by (none: its id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_col: Option<String>,
    /// The column it is coloured by: numbers on a ramp, words as kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

impl Default for Style {
    fn default() -> Style {
        Style { color: "#7CD0E6".into(), shape: "circle".into(), size: 11.0, labels: false, label_col: None, by: None }
    }
}

/// What the layer holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub enum Body {
    /// A table: its columns in the table's order (the coordinates and the id
    /// left out), and a row a point.
    Table {
        cols: Vec<String>,
        /// What the id column was called ("ID" when there was none).
        id_col: String,
        /// The column that is the ground's elevation, if one was named: it is
        /// the Z of the point when the layer leaves as a file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elev_col: Option<String>,
        rows: Vec<Row>,
    },
    /// Contours: a line a level, every `every`-th one an index contour.
    Contours {
        interval: f64,
        base: f64,
        every: u32,
        /// The grid they were worked out on, in words ("1-ft mine area"), and its cell.
        grid: String,
        cell: f64,
        lines: Vec<Line>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub x: f64,
    pub y: f64,
    /// A value a column, in the order of `cols`: a number, words, or nothing.
    pub v: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub z: f64,
    pub pts: Vec<[f64; 2]>,
}

/// One change to the layers of one's own, as the store remembers it.
#[derive(Clone, Debug, PartialEq)]
pub enum OwnEdit {
    Add(Own, usize),
    Remove(Own, usize),
    Change(Own, Own),
}

/// The symbols a point may be drawn as.
pub const SHAPES: [&str; 8] = ["circle", "square", "triangle", "diamond", "cross", "ring", "well", "boring"];
/// A ramp, low to high, for a column of numbers: five equal steps of its range.
const RAMP: [&str; 5] = ["#2C7BB6", "#ABD9E9", "#FFFFBF", "#FDAE61", "#D7191C"];
/// Kinds, one colour each; past these, the rest are "other".
const KINDS: [&str; 10] = ["#4FC3F7", "#FFB74D", "#81C784", "#E57373", "#BA68C8", "#FFF176", "#4DB6AC", "#F06292", "#A1887F", "#90A4AE"];
const NO_VALUE: &str = "#8A949B";
const OUTLINE: &str = "#0D1215";
/// The most rows a table brought in as a layer may have.
pub const MOST_ROWS: usize = 100_000;

/// A number as a legend writes it: whole with separators from a hundred up, else three figures.
pub fn short(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if v.abs() >= 100.0 {
        return coord_text(v);
    }
    let p = if v == 0.0 { 0 } else { (2 - v.abs().log10().floor() as i32).clamp(0, 6) as usize };
    let s = format!("{v:.p$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A contour's name: its level in feet, whole where it is whole.
pub fn level_text(z: f64) -> String {
    if (z - z.round()).abs() < 1e-9 {
        format!("{} ft", coord_text(z))
    } else {
        elev_text(z)
    }
}

impl Own {
    /// The engine's layer for it.
    pub fn layer_id(&self) -> String {
        format!("mywork/own{}", self.id)
    }
    /// Where its attributes are kept for the page: changes with the layer, so a table read of an older one is not shown for it.
    pub fn props_key(&self) -> String {
        format!("p/own{}r{}", self.id, self.rev)
    }
    pub fn count(&self) -> usize {
        match &self.body {
            Body::Table { rows, .. } => rows.len(),
            Body::Contours { lines, .. } => lines.len(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match &self.body {
            Body::Table { .. } => "table",
            Body::Contours { .. } => "contours",
        }
    }

    /// The column `col`'s values, a row each.
    fn column(&self, col: &str) -> Option<Vec<&Value>> {
        let Body::Table { cols, rows, .. } = &self.body else { return None };
        let k = cols.iter().position(|c| c == col)?;
        Some(rows.iter().map(|r| r.v.get(k).unwrap_or(&Value::Null)).collect())
    }

    /// Its classes, and the class of each row: one symbol for all of it, or
    /// coloured by a column — a column of numbers on a ramp of five equal
    /// steps of its range, a column of words as kinds (ten at most; the rest
    /// are "other"), and in either case "no value" where a row has none.
    pub fn classes(&self) -> (Vec<Class>, Vec<u16>) {
        let st = &self.style;
        let shape = if SHAPES.contains(&st.shape.as_str()) { st.shape.clone() } else { "circle".into() };
        let point = |name: String, color: &str| Class { name, stroke: None, fill: None, point: Some(Symbol { shape: shape.clone(), size: st.size.clamp(4.0, 30.0), color: color.into(), outline: Some(OUTLINE.into()) }), labelled: st.labels, naming: None };
        match &self.body {
            Body::Contours { .. } => {
                let line = |name: &str, width: f32, labelled: bool| Class {
                    name: name.into(),
                    stroke: Some(Stroke { color: st.color.clone(), width, casing: 0.8, dash: None, flow: 0.0 }),
                    fill: None,
                    point: None,
                    labelled,
                    naming: labelled.then(|| Naming { style: "note".into(), ..Default::default() }),
                };
                (vec![line("contour", 1.0, false), line("index contour", 1.9, st.labels)], Vec::new())
            }
            Body::Table { rows, .. } => {
                let n = rows.len();
                let Some(vals) = st.by.as_deref().and_then(|c| self.column(c)) else { return (vec![point(String::new(), &st.color)], vec![0; n]) };
                let present: Vec<&Value> = vals.iter().copied().filter(|v| !v.is_null() && v.as_str() != Some("")).collect();
                let none = present.len() < n;
                if !present.is_empty() && present.iter().all(|v| v.is_number()) {
                    let xs: Vec<f64> = present.iter().filter_map(|v| v.as_f64()).collect();
                    let (lo, hi) = xs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
                    let mut classes = Vec::new();
                    let bins = if hi > lo { RAMP.len() } else { 1 };
                    for k in 0..bins {
                        let name = if bins == 1 { short(lo) } else { format!("{} – {}", short(lo + (hi - lo) * k as f64 / bins as f64), short(lo + (hi - lo) * (k + 1) as f64 / bins as f64)) };
                        classes.push(point(name, RAMP[if bins == 1 { RAMP.len() / 2 } else { k }]));
                    }
                    if none {
                        classes.push(point("no value".into(), NO_VALUE));
                    }
                    let of = vals.iter().map(|v| match v.as_f64() {
                        Some(x) if bins > 1 => (((x - lo) / (hi - lo) * bins as f64).floor() as usize).min(bins - 1) as u16,
                        Some(_) => 0,
                        None => bins as u16,
                    });
                    return (classes, of.collect());
                }
                // words: the kinds in the order of the alphabet (with the numbers in them), the commonest ten kept
                let word = |v: &Value| match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    o => o.to_string(),
                };
                let mut kinds: Vec<(String, usize)> = Vec::new();
                for v in &present {
                    let w = word(v);
                    match kinds.iter_mut().find(|k| k.0 == w) {
                        Some(k) => k.1 += 1,
                        None => kinds.push((w, 1)),
                    }
                }
                let mut kept: Vec<(String, usize)> = kinds.clone();
                kept.sort_by(|a, b| b.1.cmp(&a.1));
                kept.truncate(KINDS.len());
                let mut names: Vec<String> = kept.into_iter().map(|k| k.0).collect();
                names.sort_by(|a, b| natural(a, b));
                let other = kinds.len() > names.len();
                let mut classes: Vec<Class> = names.iter().enumerate().map(|(k, w)| point(w.clone(), KINDS[k])).collect();
                if other {
                    classes.push(point("other".into(), "#C8D0D6"));
                }
                if none {
                    classes.push(point("no value".into(), NO_VALUE));
                }
                let of = vals.iter().map(|v| {
                    if v.is_null() || v.as_str() == Some("") {
                        return (classes.len() - 1) as u16;
                    }
                    let w = word(v);
                    match names.iter().position(|n| *n == w) {
                        Some(k) => k as u16,
                        None => names.len() as u16,
                    }
                });
                (classes.clone(), of.collect())
            }
        }
    }

    /// The layer as the engine takes one: its declaration, its geometry and a
    /// row of attributes a feature (what a card shows and a table lists).
    pub fn build(&self) -> Layer {
        let (classes, of) = self.classes();
        let id = self.layer_id();
        let what = match &self.body {
            Body::Table { rows, .. } => format!("{} {} from {}", coord_text(rows.len() as f64), if rows.len() == 1 { "row" } else { "rows" }, if self.source.is_empty() { "a table" } else { &self.source }),
            Body::Contours { interval, grid, lines, .. } => format!("{} contours every {} over {}, worked out here on the {grid} grid", coord_text(lines.len() as f64), short(*interval) + " ft", if self.source.is_empty() { "an area" } else { &self.source }),
        };
        let mut l = Layer::new(&id, Some(match self.body {
            Body::Table { .. } => "Imported",
            Body::Contours { .. } => "Worked out",
        }), &self.name, true, classes, Some(what));
        l.decl.chunk = String::new();
        l.decl.props = Some(self.props_key());
        l.decl.label_priority = 18.0;
        match &self.body {
            Body::Table { cols, id_col, rows, .. } => {
                let label_k = self.style.label_col.as_deref().and_then(|c| cols.iter().position(|x| x == c));
                for (r, class) in rows.iter().zip(of) {
                    let label = match label_k.and_then(|k| r.v.get(k)) {
                        Some(Value::String(s)) if !s.is_empty() => s.clone(),
                        Some(Value::Number(n)) => short(n.as_f64().unwrap_or(f64::NAN)),
                        _ => r.id.clone(),
                    };
                    let mut p: Vec<(String, J)> = vec![(id_col.clone(), st(&r.id)), ("easting_ft".into(), num(r.x)), ("northing_ft".into(), num(r.y))];
                    for (k, c) in cols.iter().enumerate() {
                        let v = r.v.get(k).unwrap_or(&Value::Null);
                        if v.is_null() || p.iter().any(|e| e.0 == *c) {
                            continue;
                        }
                        p.push((c.clone(), match v {
                            Value::Number(n) => num(n.as_f64().unwrap_or(f64::NAN)),
                            Value::String(s) => st(s),
                            o => st(&o.to_string()),
                        }));
                    }
                    l.point(class, &label, [r.x, r.y], J::Obj(p));
                }
            }
            Body::Contours { interval, base, every, lines, .. } => {
                for ln in lines {
                    let index = is_index(ln.z, *base, *interval, *every);
                    let p = J::Obj(vec![("elevation_ft".into(), num(ln.z)), ("index".into(), J::Bool(index)), ("interval_ft".into(), num(*interval))]);
                    l.line(index as u16, &if index { level_text(ln.z) } else { String::new() }, &[ln.pts.clone()], p);
                }
            }
        }
        l
    }

    /// The Z each feature leaves with in a file: a contour's level, a row's
    /// elevation column where one was named.
    pub fn z_of(&self) -> Vec<Option<f64>> {
        match &self.body {
            Body::Contours { lines, .. } => lines.iter().map(|l| Some(l.z)).collect(),
            Body::Table { cols, elev_col, rows, .. } => {
                let k = elev_col.as_deref().and_then(|c| cols.iter().position(|x| x == c));
                rows.iter().map(|r| k.and_then(|k| r.v.get(k)).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))).collect()
            }
        }
    }

    /// The layer's own columns, for its controls: `[[name, numeric]]`.
    pub fn columns(&self) -> Vec<(String, bool)> {
        match &self.body {
            Body::Table { cols, .. } => cols.iter().map(|c| (c.clone(), self.column(c).is_some_and(|v| v.iter().any(|x| x.is_number()) && v.iter().all(|x| x.is_number() || x.is_null())))).collect(),
            Body::Contours { .. } => Vec::new(),
        }
    }
}

/// Is a level an index contour: every `every`-th one up from the base.
pub fn is_index(z: f64, base: f64, interval: f64, every: u32) -> bool {
    if every <= 1 {
        return every == 1;
    }
    let k = ((z - base) / interval).round();
    (k.rem_euclid(every as f64)).abs() < 1e-6
}

/// Words compared as the table sorts them: the numbers in them by size (SB-9 before SB-10).
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let mut word = String::new();
        let mut n: Option<u64> = None;
        for c in s.to_lowercase().chars() {
            match (c.to_digit(10), n) {
                (Some(d), Some(v)) => n = Some(v.saturating_mul(10).saturating_add(d as u64)),
                (Some(d), None) => n = Some(d as u64),
                (None, Some(v)) => {
                    out.push((std::mem::take(&mut word), v));
                    n = None;
                    word.push(c);
                }
                (None, None) => word.push(c),
            }
        }
        out.push((word, n.unwrap_or(0)));
        out
    };
    key(a).cmp(&key(b))
}

// ------------------------------------------------------------ a table brought in

/// The choices of the dialog a table is brought in by. Columns by their
/// position in the header; `crs` is `"auto"`, `"sp"` or `"ll"`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Ask {
    #[serde(default)]
    pub name: String,
    pub x: Option<usize>,
    pub y: Option<usize>,
    #[serde(default)]
    pub id: Option<usize>,
    #[serde(default)]
    pub elev: Option<usize>,
    #[serde(default)]
    pub crs: String,
    /// The column to colour by, by name.
    #[serde(default)]
    pub by: Option<String>,
}

/// A column that is the ground's elevation, by its name.
fn elev_named(h: &str) -> bool {
    let l = h.trim().to_ascii_lowercase();
    l == "z" || l == "elev" || l == "elevation" || (l.contains("elev") && !l.contains("toc") && !l.contains("casing") && !l.contains("water")) || l.starts_with("ground") && l.contains("ft")
}

impl Ask {
    fn mapping(&self, g: &csvin::Guess) -> Mapping {
        Mapping {
            x: self.x.or(g.x).unwrap_or(0),
            y: self.y.or(g.y).unwrap_or(0),
            id: if self.x.is_some() { self.id } else { self.id.or(g.id) },
            crs: match self.crs.as_str() {
                "sp" => CrsChoice::StatePlane,
                "ll" => CrsChoice::LonLat,
                _ => CrsChoice::Auto,
            },
        }
    }
}

/// What the dialog shows of a table, and what bringing it in as the choices
/// stand would make: `{header, rows (the first five), guess {x, y, id, elev},
/// ask {x, y, id, elev, crs}, points, skipped, crs, in_site, duplicates,
/// first, why}`. `why` is the refusal, in words, when nothing would be made.
/// `ask` is null for the dialog as it opens (the guess).
pub fn preview(text: &str, ask: Option<&Ask>) -> Value {
    let t = match csvin::parse(text) {
        Ok(t) => t,
        Err(why) => return json!({ "why": capital(&why), "header": [], "rows": [] }),
    };
    let g = csvin::guess(&t);
    let elev = t.header.iter().position(|h| elev_named(h)).filter(|k| Some(*k) != g.x && Some(*k) != g.y);
    let guess = json!({ "x": g.x, "y": g.y, "id": g.id, "elev": elev });
    let first: Vec<&Vec<String>> = t.rows.iter().take(5).collect();
    let mut out = json!({ "header": t.header, "rows": first, "count": t.rows.len(), "guess": guess });
    let own = Ask { elev: ask.map_or(elev, |a| a.elev), ..ask.cloned().unwrap_or_default() };
    let m = own.mapping(&g);
    out["ask"] = json!({ "x": m.x, "y": m.y, "id": m.id, "elev": own.elev, "crs": match m.crs { CrsChoice::StatePlane => "sp", CrsChoice::LonLat => "ll", CrsChoice::Auto => "auto" } });
    if ask.is_none() && (g.x.is_none() || g.y.is_none()) {
        out["why"] = json!("Its columns do not say which is the easting and which the northing: choose them.");
        return out;
    }
    if m.x == m.y {
        out["why"] = json!("The easting and the northing are the same column.");
        return out;
    }
    match csvin::import(&t, &m, &Affine::site()) {
        Ok(got) => {
            out["points"] = json!(got.points.len());
            out["skipped"] = json!(got.skipped.len());
            out["crs"] = json!(if got.crs == Crs::LonLat { "ll" } else { "sp" });
            out["in_site"] = json!(got.in_site);
            out["duplicates"] = json!(got.duplicates);
            let p = &got.points[0];
            out["first"] = json!([p.id, p.x, p.y]);
            if got.in_site == 0 {
                out["why"] = json!(format!("None of its {} points is on the site: its coordinates were read as {}.", got.points.len(), if got.crs == Crs::LonLat { "latitude and longitude" } else { "State Plane feet (EPSG:6418)" }));
            } else if got.points.len() > MOST_ROWS {
                out["why"] = json!(format!("{} rows: a layer of one's own holds {} at most.", coord_text(got.points.len() as f64), coord_text(MOST_ROWS as f64)));
            }
        }
        Err(why) => out["why"] = json!(if why == csvin::NOTHING_TO_ADD { "No row has a number in both of those columns: choose the easting and the northing.".to_string() } else { capital(&why) }),
    }
    out
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    let t = c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str());
    if t.ends_with('.') { t } else { t + "." }
}

/// A table as a layer of one's own, as the dialog's choices say (the guess
/// where they say nothing). The refusal is the preview's, in its words.
pub fn from_table(text: &str, file: &str, ask: &Ask) -> Result<(Own, usize), String> {
    let p = preview(text, Some(ask));
    if let Some(why) = p["why"].as_str() {
        return Err(why.to_string());
    }
    let t = csvin::parse(text).map_err(|w| capital(&w))?;
    let g = csvin::guess(&t);
    let m = ask.mapping(&g);
    let got = csvin::import(&t, &m, &Affine::site()).map_err(|w| capital(&w))?;
    // the columns in the table's order, the coordinates and the id left out
    let cols: Vec<String> = t.header.iter().enumerate().filter(|(i, _)| *i != m.x && *i != m.y && Some(*i) != m.id).map(|(_, h)| h.clone()).collect::<Vec<_>>().into_iter().fold(Vec::new(), |mut a, h| {
        if !a.contains(&h) {
            a.push(h);
        }
        a
    });
    let rows = got
        .points
        .into_iter()
        .map(|p| Row {
            id: p.id,
            x: p.x,
            y: p.y,
            v: cols.iter().map(|c| p.attrs.iter().find(|a| a.0 == *c).map_or(Value::Null, |a| match &a.1 {
                Attr::Num(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
                Attr::Text(s) => Value::String(s.clone()),
            })).collect(),
        })
        .collect();
    let elev_col = ask.elev.and_then(|k| t.header.get(k)).filter(|h| cols.contains(h)).cloned();
    let by = ask.by.clone().filter(|b| cols.contains(b));
    let name = if ask.name.trim().is_empty() { csvin::default_name(Some(file.rsplit(['/', '\\']).next().unwrap_or(file))) } else { ask.name.trim().to_string() };
    let own = Own { id: 0, rev: 0, name, source: file.rsplit(['/', '\\']).next().unwrap_or(file).to_string(), style: Style { by, ..Style::default() }, body: Body::Table { cols, id_col: got.id_field, elev_col, rows } };
    Ok((own, got.skipped.len()))
}

/// A dataset of the current app's session (`datasets` in a `.sbmm.json`):
/// its points with their attributes, its symbol and its colour.
pub fn from_v1(d: &Value) -> Option<Own> {
    let pts = d["points"].as_array()?;
    let mut cols: Vec<String> = Vec::new();
    for p in pts {
        for k in p["a"].as_object().into_iter().flat_map(|o| o.keys()) {
            if !cols.contains(k) {
                cols.push(k.clone());
            }
        }
    }
    let rows: Vec<Row> = pts
        .iter()
        .filter_map(|p| {
            let (x, y) = (p["x"].as_f64()?, p["y"].as_f64()?);
            (x.is_finite() && y.is_finite()).then(|| Row { id: p["id"].as_str().map(String::from).unwrap_or_else(|| p["id"].to_string()), x, y, v: cols.iter().map(|c| p["a"][c].clone()).collect() })
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let s = &d["style"];
    let style = Style {
        color: s["color"].as_str().filter(|c| c.starts_with('#')).unwrap_or("#7CD0E6").to_string(),
        shape: s["shape"].as_str().filter(|c| SHAPES.contains(c)).unwrap_or("circle").to_string(),
        // the current app's size is a radius in pixels
        size: s["size"].as_f64().map_or(11.0, |v| (v * 2.0).clamp(4.0, 30.0) as f32),
        labels: s["labels"].as_bool().unwrap_or(false),
        label_col: None,
        by: None,
    };
    Some(Own {
        id: 0,
        rev: 0,
        name: d["name"].as_str().unwrap_or("Dataset").to_string(),
        source: d["source"].as_str().unwrap_or("").to_string(),
        style,
        body: Body::Table { cols, id_col: d["idField"].as_str().unwrap_or("ID").to_string(), elev_col: None, rows },
    })
}

// ------------------------------------------------------------ contours

/// Contours as the worker's `contours` job answers them, kept as a layer:
/// `{"lines": [{"z", "pts"}], "interval", "base", "grid", "cell", "over"}`.
pub fn from_contours(job: &Value, every: u32, name: &str) -> Result<Own, String> {
    let lines: Vec<Line> = serde_json::from_value(job["lines"].clone()).map_err(|_| "not contours".to_string())?;
    let lines: Vec<Line> = lines.into_iter().filter(|l| l.pts.len() >= 2 && l.z.is_finite() && l.pts.iter().flatten().all(|v| v.is_finite())).collect();
    if lines.is_empty() {
        return Err("No contour crosses that ground at that interval.".into());
    }
    let interval = job["interval"].as_f64().filter(|v| *v > 0.0).ok_or("contours without their interval")?;
    let base = job["base"].as_f64().unwrap_or(0.0);
    let over = job["over"].as_str().unwrap_or("").to_string();
    Ok(Own {
        id: 0,
        rev: 0,
        name: if name.trim().is_empty() { format!("Contours {} ft", short(interval)) } else { name.trim().to_string() },
        source: over,
        style: Style { color: "#E8C27A".into(), shape: "circle".into(), size: 8.0, labels: true, label_col: None, by: None },
        body: Body::Contours { interval, base, every: every.clamp(1, 100), grid: job["grid"].as_str().unwrap_or("").to_string(), cell: job["cell"].as_f64().unwrap_or(0.0), lines },
    })
}

// ------------------------------------------------------------ in the store

pub(super) fn apply(owns: &mut Vec<Own>, e: &OwnEdit, forward: bool) {
    match (e, forward) {
        (OwnEdit::Add(o, i), true) | (OwnEdit::Remove(o, i), false) => owns.insert((*i).min(owns.len()), o.clone()),
        (OwnEdit::Add(o, _), false) | (OwnEdit::Remove(o, _), true) => owns.retain(|x| x.id != o.id),
        (OwnEdit::Change(before, after), _) => {
            let to = if forward { after } else { before };
            if let Some(o) = owns.iter_mut().find(|o| o.id == to.id) {
                *o = to.clone();
            }
        }
    }
}

pub(super) fn describe(e: &OwnEdit) -> String {
    match e {
        OwnEdit::Add(o, _) => format!("add the layer {}", o.name),
        OwnEdit::Remove(o, _) => format!("remove the layer {}", o.name),
        OwnEdit::Change(_, b) => format!("restyle {}", b.name),
    }
}

impl Store {
    /// The layers of one's own, in the order they were made.
    pub fn owns(&self) -> &[Own] {
        &self.own
    }
    pub fn own_by_layer(&self, layer: &str) -> Option<&Own> {
        self.own.iter().find(|o| o.layer_id() == layer)
    }

    /// Keep a layer of one's own: ONE edit. Answers its id.
    pub fn add_own(&mut self, mut o: Own) -> u64 {
        self.next += 1;
        o.id = self.next;
        self.next += 1;
        o.rev = self.next;
        self.own.push(o.clone());
        self.did(Edit::Own(OwnEdit::Add(o, self.own.len() - 1)));
        self.own.last().map_or(0, |o| o.id)
    }

    /// Take a layer of one's own away: ONE edit.
    pub fn remove_own(&mut self, id: u64) -> bool {
        let Some(i) = self.own.iter().position(|o| o.id == id) else { return false };
        let o = self.own.remove(i);
        self.did(Edit::Own(OwnEdit::Remove(o, i)));
        true
    }

    /// Draw a layer of one's own otherwise: ONE edit. False if nothing changed.
    pub fn restyle_own(&mut self, id: u64, style: Style, name: Option<&str>) -> bool {
        let Some(i) = self.own.iter().position(|o| o.id == id) else { return false };
        let before = self.own[i].clone();
        let mut after = before.clone();
        after.style = Style { size: style.size.clamp(4.0, 30.0), shape: if SHAPES.contains(&style.shape.as_str()) { style.shape } else { before.style.shape.clone() }, color: if crate::catalog::colour(&style.color).is_some() { style.color } else { before.style.color.clone() }, ..style };
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            after.name = n.to_string();
        }
        if after.style == before.style && after.name == before.name {
            return false;
        }
        self.next += 1;
        after.rev = self.next;
        self.own[i] = after.clone();
        self.did(Edit::Own(OwnEdit::Change(before, after)));
        true
    }

    /// The edits that bring a session's layers in (its own `layers`, or the
    /// current app's `datasets`): each given an id here.
    pub(super) fn own_from_session(&mut self, v: &Value) -> Vec<Edit> {
        let mut found: Vec<Own> = v["layers"].as_array().into_iter().flatten().filter_map(|o| serde_json::from_value::<Own>(o.clone()).ok()).collect();
        found.extend(v["datasets"].as_array().into_iter().flatten().filter_map(from_v1));
        found
            .into_iter()
            .filter(|o| o.count() > 0)
            .map(|mut o| {
                self.next += 1;
                o.id = self.next;
                self.next += 1;
                o.rev = self.next;
                self.own.push(o.clone());
                Edit::Own(OwnEdit::Add(o, self.own.len() - 1))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PITS: &str = "Location,Easting,Northing,Hg (mg/kg),Kind,Ground elev (ft)\nT-1,6371500,2129300,12.5,pit,1340.2\nT-2,6371520,2129310,,boring,1341\nT-3,6371540,2129330,40,pit,1339.5\nT-4,6371560,2129350,4,pit,\n,,,4,,\n";

    #[test]
    fn a_table_is_guessed_previewed_and_brought_in_as_one_layer() {
        let p = preview(PITS, None);
        assert_eq!(p["guess"]["x"], 1);
        assert_eq!(p["guess"]["y"], 2);
        assert_eq!(p["guess"]["id"], 0);
        assert_eq!(p["guess"]["elev"], 5, "{p}");
        assert_eq!(p["points"], 4);
        assert_eq!(p["skipped"], 1);
        assert_eq!(p["in_site"], 4);
        assert!(p["why"].is_null());
        assert_eq!(p["rows"].as_array().unwrap().len(), 5);
        let (o, skipped) = from_table(PITS, "C:\\data\\pits.csv", &Ask { by: Some("Hg (mg/kg)".into()), elev: Some(5), ..Default::default() }).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(o.name, "pits");
        assert_eq!(o.source, "pits.csv");
        let Body::Table { cols, id_col, elev_col, rows } = &o.body else { panic!() };
        assert_eq!(cols, &["Hg (mg/kg)", "Kind", "Ground elev (ft)"]);
        assert_eq!(id_col, "Location");
        assert_eq!(elev_col.as_deref(), Some("Ground elev (ft)"));
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1].v[0], Value::Null);
        assert_eq!(o.z_of(), vec![Some(1340.2), Some(1341.0), Some(1339.5), None]);
        // coloured by the numbers: five steps of 4..40 and "no value"
        let (classes, of) = o.classes();
        assert_eq!(classes.len(), 6);
        assert_eq!(classes[0].name, "4 – 11.2");
        assert_eq!(classes[5].name, "no value");
        assert_eq!(of, vec![1, 5, 4, 0]);
        let l = o.build();
        assert_eq!(l.geom.features.len(), 4);
        assert_eq!(l.props.len(), 4);
        assert_eq!(l.props[0].get("Location").s(), Some("T-1"));
        assert_eq!(l.props[0].get("Hg (mg/kg)").f(), Some(12.5));
        assert!(l.props[1].get("Hg (mg/kg)") == &J::Null);
        assert_eq!(l.geom.features[2].label, "T-3");
        assert!(l.decl.chunk.is_empty() && l.decl.props.as_deref() == Some(&o.props_key()[..]));
    }

    #[test]
    fn words_are_kinds_and_a_refusal_is_said() {
        let (mut o, _) = from_table(PITS, "pits.csv", &Ask::default()).unwrap();
        o.style.by = Some("Kind".into());
        let (classes, of) = o.classes();
        assert_eq!(classes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["boring", "pit"]);
        assert_eq!(of, vec![1, 0, 1, 1]);
        o.style.label_col = Some("Kind".into());
        assert_eq!(o.build().geom.features[1].label, "boring");
        assert!(preview("a,b\n1,2\n", None)["why"].as_str().unwrap().starts_with("Its columns do not say"));
        assert!(preview("x,y\n10,20\n", None)["why"].as_str().unwrap().starts_with("None of its 1 points is on the site"));
        assert!(preview("only a header\n", None)["why"].as_str().unwrap().starts_with("That CSV has no data rows"));
        assert!(from_table("x,y\n10,20\n", "f.csv", &Ask::default()).is_err());
        assert!(preview(PITS, Some(&Ask { x: Some(1), y: Some(1), ..Default::default() }))["why"].as_str().unwrap().contains("same column"));
    }

    #[test]
    fn index_contours_and_names() {
        assert!(is_index(1340.0, 0.0, 2.0, 5) && !is_index(1342.0, 0.0, 2.0, 5) && is_index(1351.0, 1.0, 2.0, 5));
        assert_eq!(level_text(1340.0), "1,340 ft");
        assert_eq!(level_text(1340.5), "1,340.5 ft");
        assert_eq!(short(12.345), "12.3");
        assert_eq!(short(0.0123), "0.0123");
        assert_eq!(short(1234.4), "1,234");
    }
}
