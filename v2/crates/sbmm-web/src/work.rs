//! The user's work, in the engine: the store of what they have made, the tool
//! in hand, and the two layers that draw them.
//!
//! A tool is a few points on the ground and a pointer. Nothing about it is
//! special to the view: the sketch is a layer like any other, laid on the
//! ground by the same code, so drawing works the same in plan and in 3D, and
//! the view can be moved while a sketch is open. Every number shown — on the
//! view, in the tool's line, on a feature's card — is worked out here, from
//! the points and the ground, by `sbmm_core::work::measure`; the page formats
//! nothing.

use super::*;
use sbmm_core::vector::VectorLayer;
use sbmm_core::work::{area_text, coord_text, csv, elev_text, geojson, length_text, measure, profile, Feature, Kind, Measure};

/// The tool in hand: what it makes, the points placed, and where the pointer is.
pub struct Tool {
    kind: Kind,
    pts: Vec<[f64; 2]>,
    hover: Option<[f64; 2]>,
}

/// Two clicks closer than this (feet) are one point: the second click of a double-click.
const SAME: f64 = 0.05;

fn kind_of(s: &str) -> Option<Kind> {
    match s {
        "point" => Some(Kind::Point),
        "distance" | "line" => Some(Kind::Line),
        "area" => Some(Kind::Area),
        _ => None,
    }
}

fn word(k: Kind) -> &'static str {
    match k {
        Kind::Point => "point",
        Kind::Line => "distance",
        Kind::Area => "area",
    }
}

/// What is written beside a feature on the view.
fn label(f: &Feature, m: &Measure) -> String {
    match f.kind {
        Kind::Line => length_text(m.length),
        Kind::Area => area_text(m.area),
        Kind::Point => m.z0.map_or(f.name.clone(), |z| format!("{} · {}", f.name, elev_text(z))),
    }
}

fn signed(ft: f64) -> String {
    format!("{}{}", if ft >= 0.0 { "+" } else { "-" }, length_text(ft.abs()))
}

/// A feature's card: what it measures, a row a fact.
fn rows(kind: Kind, pts: &[[f64; 2]], m: &Measure) -> Vec<[String; 2]> {
    let mut r: Vec<[String; 2]> = Vec::new();
    let mut row = |k: &str, v: String| r.push([k.to_string(), v]);
    match kind {
        Kind::Point => {
            row("Easting", coord_text(pts[0][0]));
            row("Northing", coord_text(pts[0][1]));
            row("Ground", m.z0.map_or("no ground here".into(), elev_text));
        }
        Kind::Line => {
            row("Length", length_text(m.length));
            if let Some(s) = m.surface {
                row("Over the ground", length_text(s));
            }
            if let (Some(a), Some(b)) = (m.z0, m.z1) {
                row("Ground at the start", elev_text(a));
                row("Ground at the end", elev_text(b));
                if m.length > 0.0 {
                    row("Rise", format!("{} ({:.1} %)", signed(b - a), (b - a) / m.length * 100.0));
                }
            }
            if let (Some(lo), Some(hi)) = (m.zmin, m.zmax) {
                row("Lowest ground", elev_text(lo));
                row("Highest ground", elev_text(hi));
            }
        }
        Kind::Area => {
            row("Area", format!("{:.3} ac", m.area / 43_560.0));
            row("", format!("{} sq ft", coord_text(m.area)));
            row("Perimeter", length_text(m.length));
            if let (Some(lo), Some(hi)) = (m.zmin, m.zmax) {
                row("Lowest ground", elev_text(lo));
                row("Highest ground", elev_text(hi));
            }
        }
    }
    r
}

impl Engine {
    /// The ground under a pointer position, world feet.
    fn ground_under(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let w = self.world.as_ref()?;
        let (o, d) = self.rig.cam.ray(DVec2::new(x, y), self.rig.size());
        Lands(&w.sources, self.cfg.z_scale).raycast(o, d).map(|p| [p.x, p.y])
    }

    fn measured(&self, kind: Kind, pts: &[[f64; 2]]) -> Measure {
        match self.world.as_ref() {
            Some(w) => measure(kind, pts, &Lands(&w.sources, 1.0)),
            None => Measure::default(),
        }
    }

    /// The store has changed: its layer is made again.
    pub(crate) fn sync_work(&mut self) {
        let Some(i) = self.layers.find(layers::WORK) else { return };
        let v = self.work.layer(|f| label(f, &self.measured(f.kind, &f.pts)));
        self.layers.install(&self.device, i, v);
        self.dirty = true;
    }

    /// The tool has changed: the sketch is made again.
    fn sync_sketch(&mut self) {
        let Some(i) = self.layers.find(layers::SKETCH) else { return };
        let mut v = VectorLayer::default();
        if let Some(t) = &self.tool {
            let mut path = t.pts.clone();
            path.extend(t.hover.filter(|h| t.kind != Kind::Point && t.pts.last().is_none_or(|p| (p[0] - h[0]).hypot(p[1] - h[1]) > SAME)));
            match (t.kind, path.len()) {
                (Kind::Area, 3..) => v.push_polygon(1, "", &[(&path, false)]),
                (Kind::Line | Kind::Area, 2..) => v.push_line(0, "", &[&path]),
                _ => {}
            }
            for p in &t.pts {
                v.push_point(2, "", *p);
            }
        }
        // the place the page is pointing at (a profile's cursor)
        if let Some(m) = self.marker {
            v.push_point(3, "", m);
        }
        self.layers.install(&self.device, i, v);
        self.dirty = true;
    }

    /// The tool's points with the pointer's as the next one.
    fn in_hand(&self) -> Option<(Kind, Vec<[f64; 2]>)> {
        let t = self.tool.as_ref()?;
        let mut pts = t.pts.clone();
        pts.extend(t.hover.filter(|h| t.pts.last().is_none_or(|p| (p[0] - h[0]).hypot(p[1] - h[1]) > SAME)));
        Some((t.kind, pts))
    }
}

#[wasm_bindgen]
impl Engine {
    /// Take up a tool — `"distance"`, `"area"` or `"point"` — or put it down (anything else).
    /// A sketch in hand is dropped. True if a tool is now in hand.
    pub fn tool(&mut self, kind: &str) -> bool {
        self.tool = kind_of(kind).map(|kind| Tool { kind, pts: Vec::new(), hover: None });
        self.sync_sketch();
        self.tool.is_some()
    }

    /// The pointer moved with a tool in hand.
    pub fn tool_move(&mut self, x: f64, y: f64) {
        if self.tool.is_none() {
            return;
        }
        let at = self.ground_under(x, y);
        if let Some(t) = self.tool.as_mut() {
            if t.hover != at {
                t.hover = at;
                self.sync_sketch();
            }
        }
    }

    /// A click with a tool in hand: a point on the ground under it. Returns the
    /// id of the feature it made (the point tool makes one at once), 0 when it
    /// placed a point of a sketch, -1 when there was no ground under it.
    pub fn tool_click(&mut self, x: f64, y: f64) -> f64 {
        let Some(at) = self.ground_under(x, y) else { return -1.0 };
        let Some(t) = self.tool.as_mut() else { return -1.0 };
        if t.kind == Kind::Point {
            let id = self.work.add(Kind::Point, "", &[at]);
            self.sync_work();
            return id.map_or(-1.0, |i| i as f64);
        }
        if t.pts.last().is_none_or(|p| (p[0] - at[0]).hypot(p[1] - at[1]) > SAME) {
            t.pts.push(at);
        }
        t.hover = Some(at);
        self.sync_sketch();
        0.0
    }

    /// Take back the last point placed. False when there was none.
    pub fn tool_back(&mut self) -> bool {
        let took = self.tool.as_mut().is_some_and(|t| t.pts.pop().is_some());
        if took {
            self.sync_sketch();
        }
        took
    }

    /// Finish the sketch: it becomes a feature, and the tool stays in hand for
    /// the next. Returns the feature's id, or -1 if the sketch was not yet one
    /// (a distance needs two points, an area three).
    pub fn tool_finish(&mut self) -> f64 {
        let Some(t) = self.tool.as_mut() else { return -1.0 };
        let (kind, pts) = (t.kind, std::mem::take(&mut t.pts));
        let id = self.work.add(kind, "", &pts);
        if id.is_none() {
            // not enough yet: the points stay
            self.tool.as_mut().unwrap().pts = pts;
            return -1.0;
        }
        self.tool.as_mut().unwrap().hover = None;
        self.sync_sketch();
        self.sync_work();
        id.unwrap() as f64
    }

    /// The tool in hand, as the page shows it: `{kind, points, text, detail}`,
    /// or `null` with none. `text` is the measurement so far with the pointer
    /// as the next point.
    pub fn tool_state(&self) -> String {
        let Some((kind, pts)) = self.in_hand() else { return "null".into() };
        let placed = self.tool.as_ref().map_or(0, |t| t.pts.len());
        let m = self.measured(kind, &pts);
        let (text, detail) = match kind {
            Kind::Point => (m.z0.map_or(String::new(), elev_text), pts.first().map_or(String::new(), |p| format!("E {}  N {}", coord_text(p[0]), coord_text(p[1])))),
            Kind::Line if pts.len() >= 2 => {
                let mut d = Vec::new();
                d.extend(m.surface.filter(|s| s - m.length > 0.05).map(|s| format!("{} over the ground", length_text(s))));
                if let (Some(a), Some(b)) = (m.z0, m.z1) {
                    d.push(format!("{} ({:.1} %)", signed(b - a), (b - a) / m.length.max(1e-9) * 100.0));
                }
                (length_text(m.length), d.join(" · "))
            }
            Kind::Area if pts.len() >= 3 => (area_text(m.area), format!("{} sq ft · {} around", coord_text(m.area), length_text(m.length))),
            Kind::Area if pts.len() == 2 => (length_text(m.length), String::new()),
            _ => (String::new(), String::new()),
        };
        serde_json::json!({ "kind": word(kind), "points": placed, "text": text, "detail": detail }).to_string()
    }

    /// What the user has made: `[{id, kind, name, text, rows}]`, in the order of
    /// the layer `mywork/features` (a feature's place here is its feature
    /// number there). `rows` is its card, a `[label, value]` a fact.
    pub fn work(&self) -> String {
        let out: Vec<serde_json::Value> = self
            .work
            .features()
            .iter()
            .map(|f| {
                let m = self.measured(f.kind, &f.pts);
                serde_json::json!({ "id": f.id, "kind": word(f.kind), "name": f.name, "text": label(f, &m), "rows": rows(f.kind, &f.pts, &m) })
            })
            .collect();
        serde_json::Value::Array(out).to_string()
    }

    pub fn work_remove(&mut self, id: f64) -> bool {
        let done = self.work.remove(id as u64);
        if done {
            self.sync_work();
        }
        done
    }

    pub fn work_rename(&mut self, id: f64, name: &str) -> bool {
        let done = self.work.rename(id as u64, name.trim());
        if done {
            self.sync_work();
        }
        done
    }

    /// The ground along a line the user has made: `[distance, elevation, x, y]`
    /// a place, flat, about `most` places; an elevation is NaN where there is
    /// no ground. Empty for a feature that is not a line.
    pub fn work_profile(&self, id: f64, most: u32) -> Vec<f64> {
        let (Some(f), Some(w)) = (self.work.get(id as u64).filter(|f| f.kind == Kind::Line), self.world.as_ref()) else { return Vec::new() };
        profile(&f.pts, &Lands(&w.sources, 1.0), most.clamp(2, 4000) as usize).into_iter().flatten().collect()
    }

    /// Show a mark on the ground at a place (world feet), or take it away (NaN).
    pub fn mark(&mut self, x: f64, y: f64) {
        let m = (x.is_finite() && y.is_finite()).then_some([x, y]);
        if m != self.marker {
            self.marker = m;
            self.sync_sketch();
        }
    }

    /// Undo the last change to what the user has made; says what it was, or `""`.
    pub fn work_undo(&mut self) -> String {
        let what = self.work.undo().unwrap_or_default();
        if !what.is_empty() {
            self.sync_work();
        }
        what
    }

    pub fn work_redo(&mut self) -> String {
        let what = self.work.redo().unwrap_or_default();
        if !what.is_empty() {
            self.sync_work();
        }
        what
    }

    /// `[can undo, can redo]`, each 0 or 1.
    pub fn work_history(&self) -> Vec<u8> {
        vec![self.work.can_undo() as u8, self.work.can_redo() as u8]
    }

    /// What the user has made, as a file for another program: `"geojson"`
    /// (WGS84, through the site's affine), `"geojson-6418"` (State Plane feet,
    /// which is what the measurements are in) or `"csv"`. Empty when there is
    /// nothing to write, or the pack does not say where the site is.
    pub fn work_export(&self, what: &str) -> String {
        let Some(w) = self.world.as_ref().filter(|_| !self.work.features().is_empty()) else { return String::new() };
        let ground = Lands(&w.sources, 1.0);
        match (what, w.lonlat) {
            ("geojson", Some(ll)) => geojson(self.work.features(), &ground, Some(&|x, y| ll.of(x, y))),
            ("geojson-6418", _) => geojson(self.work.features(), &ground, None),
            ("csv", _) => csv(self.work.features(), &ground),
            _ => String::new(),
        }
    }

    /// The features as a session keeps them, and back. Loading replaces what
    /// is there and starts history again; it answers how many it took.
    pub fn work_json(&self) -> String {
        self.work.to_json()
    }
    pub fn work_load(&mut self, json: &str) -> Result<f64, JsValue> {
        let n = self.work.load(json).map_err(|e| JsValue::from_str(&e))?;
        self.sync_work();
        Ok(n as f64)
    }
}
