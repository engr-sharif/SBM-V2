//! Work: what the user draws and measures.
//!
//! A FEATURE is a point, a line or an area on the ground with a name. The
//! STORE holds them, in the order they were made, and every change to it goes
//! through one of four edits — add, remove, replace, rename — each of which
//! knows its own inverse. So undo and redo are not something each tool
//! implements: a change that can be made can be unmade and made again, and
//! there is no other way to change the store.
//!
//! What a feature MEASURES is not stored. It is worked out from its points
//! and the ground when it is asked for (`measure`), so a session never carries
//! a number the ground has since contradicted.
//!
//! Lengths are US survey feet, areas square feet; an acre is 43,560 of them.

use crate::rig::Surface;
use crate::vector::VectorLayer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Point,
    Line,
    Area,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    /// World feet. An area's ring is not closed here: the last point joins the first.
    pub pts: Vec<[f64; 2]>,
    /// For a line that water traced rather than a hand drew: what the trace found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Box<Flow>>,
    /// For a line that is a fence: how the section along it is cut and drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence: Option<Box<Fence>>,
}

/// A fence: a section through the borings along the feature's line. This is
/// all that is kept of one. Which holes are on it, the ground along it and the
/// drawing are worked out from the line, these and the logs when they are
/// asked for — so opening a session runs nothing, and a fence follows its line
/// when the line is reshaped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fence {
    /// A boring within this many feet of the line, either side, is on the fence.
    pub swath_ft: f64,
    /// How many times larger heights are drawn than distances.
    pub ve: f64,
    /// The holes the fence was drawn through, in order: then those are on it
    /// and no others, whatever the swath.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub through: Vec<String>,
}

impl Default for Fence {
    fn default() -> Fence {
        Fence { swath_ft: 150.0, ve: 2.0, through: Vec::new() }
    }
}

impl Fence {
    /// The same fence with its numbers made ones a section can be cut with: a
    /// swath of 1 to 2,000 ft, heights 1 to 20 times the distances.
    pub fn sane(mut self) -> Fence {
        self.swath_ft = if self.swath_ft.is_finite() { self.swath_ft.clamp(1.0, 2000.0) } else { 150.0 };
        self.ve = if self.ve.is_finite() { self.ve.clamp(1.0, 20.0) } else { 2.0 };
        self
    }

    /// The ground a boring is on the fence within, as one outline: the line
    /// moved the swath to its left, and back along itself the swath to its
    /// right, with a corner where the line bends (a sharp bend's corner is
    /// held to three swaths out, so a hairpin does not throw a spike across
    /// the site). Nothing for a fence through named holes: it has no swath.
    pub fn band(&self, pts: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
        if !self.through.is_empty() {
            return None;
        }
        // the line without points that repeat: a stretch of no length has no side
        let mut line: Vec<[f64; 2]> = Vec::new();
        for p in pts {
            if line.last().is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1e-6) {
                line.push(*p);
            }
        }
        if line.len() < 2 {
            return None;
        }
        // the unit normal to the left of each stretch
        let left: Vec<[f64; 2]> = line.windows(2).map(|w| { let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]); let len = dx.hypot(dy); [-dy / len, dx / len] }).collect();
        let n = line.len();
        let out: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let (a, b) = (left[i.saturating_sub(1)], left[i.min(n - 2)]);
                let (mx, my) = (a[0] + b[0], a[1] + b[1]);
                let m = mx.hypot(my);
                if m < 1e-9 {
                    return a; // the line doubles back on itself: the corner is the stretch's own side
                }
                // the corner where the two sides meet: along the bisector, further out the sharper the bend
                let k = (1.0 / (m / 2.0)).min(3.0) / m;
                [mx * k, my * k]
            })
            .collect();
        let side = |sign: f64| -> Vec<[f64; 2]> { (0..n).map(|i| [line[i][0] + out[i][0] * self.swath_ft * sign, line[i][1] + out[i][1] * self.swath_ft * sign]).collect() };
        let mut ring = side(1.0);
        ring.extend(side(-1.0).into_iter().rev());
        Some(ring)
    }
}

/// A raindrop's run: where water set down at the line's first point goes.
///
/// Everything else a feature says is worked out when it is asked for. This is
/// not: it is the answer of an analysis — of the ground and the storm drains as
/// they were taken to be — and it is KEPT, so opening a session never runs an
/// analysis, and a run says years later what it assumed. Its points are the
/// feature's own; a run is not reshaped, it is traced again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    /// The passages through pipes, in the order the water takes them.
    #[serde(default)]
    pub legs: Vec<Leg>,
    /// The ponds it fills on the way (each to where it spills or is drained).
    #[serde(default)]
    pub ponds: Vec<Pond>,
    /// Feet over the ground, and feet in pipes: two quantities, one measured
    /// off the survey and one off a drawing, and never added.
    pub length_ft: f64,
    #[serde(default)]
    pub pipe_ft: f64,
    /// From the ground where it set down to the last surveyed ground it reached.
    #[serde(default)]
    pub fall_ft: Option<f64>,
    /// How it ended: `"nodata"` (it left the surveyed ground: the lake, or the
    /// survey's limit), `"pond"` (a pond with no way out in reach), `"steps"`
    /// (it was stopped at the length cap).
    pub end: String,
    /// Whether it left through an outfall of the storm network.
    #[serde(default)]
    pub outfall: bool,
    /// Whether the storm drains were taken to work.
    #[serde(default)]
    pub storm: bool,
    /// The cell of each grid it was traced on, feet, in the order it met them.
    #[serde(default)]
    pub cells: Vec<f64>,
}

/// One passage through a pipe.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    /// The point of the run where the water leaves the ground: `pts[at]` is at
    /// the inlet, and `pts[at + 1]` where it comes out.
    pub at: usize,
    pub id: String,
    pub name: String,
    pub length_ft: f64,
    /// The pipe as it is drawn, from where the water goes in to where it comes out.
    pub pts: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pond {
    /// The water's level when it is full, and its greatest depth.
    pub level: f64,
    pub depth_ft: f64,
    pub area_ft2: f64,
    pub volume_ft3: f64,
    /// The pipe that drains it, if one does (it spills over its rim otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// Its shore: the first ring, and the islands in it.
    pub rings: Vec<Vec<[f64; 2]>>,
}

impl Flow {
    /// The run over the ground, in the stretches between its passages through
    /// pipes: one line through both would draw water running over the ground
    /// along a pipe, which is the one thing a run must not say.
    pub fn stretches<'a>(&self, pts: &'a [[f64; 2]]) -> Vec<&'a [[f64; 2]]> {
        let mut cuts: Vec<usize> = self.legs.iter().map(|l| l.at).filter(|&a| a < pts.len()).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = Vec::new();
        let mut from = 0;
        for c in cuts {
            if c >= from {
                out.push(&pts[from..=c]);
            }
            from = c + 1;
        }
        if from < pts.len() {
            out.push(&pts[from..]);
        }
        out.retain(|s| s.len() > 1);
        out
    }
}

/// One change to the store, as it is remembered: enough to undo it and to do it again.
#[derive(Clone, Debug, PartialEq)]
enum Edit {
    /// The feature, and where in the order it is (or was).
    Add(Feature, usize),
    Remove(Feature, usize),
    /// Before and after: points or name.
    Change(Feature, Feature),
    /// Several at once, as one: a file opened.
    Many(Vec<Edit>),
}

/// What opening a file took, and what it left: kinds of thing this app does
/// not keep yet, each with how many there were.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Opened {
    pub took: usize,
    pub left: Vec<(String, usize)>,
}

/// What a session file of this app says it is.
pub const SESSION_APP: &str = "SBMM Site Explorer V2";

#[derive(Clone, Debug, Default)]
pub struct Store {
    features: Vec<Feature>,
    next: u64,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

/// How many edits back undo goes.
const DEPTH: usize = 200;

impl Store {
    pub fn features(&self) -> &[Feature] {
        &self.features
    }
    pub fn get(&self, id: u64) -> Option<&Feature> {
        self.features.iter().find(|f| f.id == id)
    }

    fn did(&mut self, e: Edit) {
        self.undo.push(e);
        if self.undo.len() > DEPTH {
            self.undo.remove(0);
        }
        // a new edit after an undo forks history: what was undone is gone
        self.redo.clear();
    }

    /// The name a new feature of this kind gets: "Distance 3".
    fn name_for(&self, kind: Kind) -> String {
        self.numbered(match kind {
            Kind::Point => "Point",
            Kind::Line => "Distance",
            Kind::Area => "Area",
        })
    }
    fn numbered(&self, word: &str) -> String {
        let n = self.features.iter().filter_map(|f| f.name.strip_prefix(word)?.trim().parse::<u32>().ok()).max().unwrap_or(0);
        format!("{word} {}", n + 1)
    }

    /// Add a feature (named for its kind if `name` is empty). `None` if the
    /// points do not make one: a line needs two, an area three.
    pub fn add(&mut self, kind: Kind, name: &str, pts: &[[f64; 2]]) -> Option<u64> {
        let need = match kind {
            Kind::Point => 1,
            Kind::Line => 2,
            Kind::Area => 3,
        };
        if pts.len() < need || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        self.next += 1;
        let f = Feature { id: self.next, kind, name: if name.is_empty() { self.name_for(kind) } else { name.to_string() }, pts: if kind == Kind::Point { pts[..1].to_vec() } else { pts.to_vec() }, flow: None, fence: None };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Add a raindrop's run: a line, with what its trace found. One edit, like any other.
    pub fn add_flow(&mut self, name: &str, pts: &[[f64; 2]], flow: Flow) -> Option<u64> {
        if pts.len() < 2 || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        self.next += 1;
        let f = Feature { id: self.next, kind: Kind::Line, name: if name.is_empty() { self.numbered("Raindrop") } else { name.to_string() }, pts: pts.to_vec(), flow: Some(Box::new(flow)), fence: None };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Add a fence: a line, and how the section along it is cut. One edit.
    pub fn add_fence(&mut self, name: &str, pts: &[[f64; 2]], fence: Fence) -> Option<u64> {
        if pts.len() < 2 || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        self.next += 1;
        let f = Feature { id: self.next, kind: Kind::Line, name: if name.is_empty() { self.numbered("Fence") } else { name.to_string() }, pts: pts.to_vec(), flow: None, fence: Some(Box::new(fence.sane())) };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Cut a fence differently: another swath, another exaggeration. False if
    /// the feature is not a fence or nothing would change.
    pub fn set_fence(&mut self, id: u64, swath_ft: f64, ve: f64) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        let Some(was) = f.fence.as_deref() else { return false };
        let now = Fence { swath_ft, ve, through: was.through.clone() }.sane();
        if *was == now {
            return false;
        }
        let before = f.clone();
        f.fence = Some(Box::new(now));
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let Some(i) = self.features.iter().position(|f| f.id == id) else { return false };
        let f = self.features.remove(i);
        self.did(Edit::Remove(f, i));
        true
    }

    pub fn rename(&mut self, id: u64, name: &str) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        if name.is_empty() || f.name == name {
            return false;
        }
        let before = f.clone();
        f.name = name.to_string();
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    /// Replace a feature's points (a vertex moved, added or taken out).
    pub fn reshape(&mut self, id: u64, pts: &[[f64; 2]]) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        let need = match f.kind {
            Kind::Point => 1,
            Kind::Line => 2,
            Kind::Area => 3,
        };
        // a run is what a trace found: it is not reshaped by hand
        if f.flow.is_some() || pts.len() < need || pts.iter().flatten().any(|v| !v.is_finite()) || f.pts == pts {
            return false;
        }
        let before = f.clone();
        f.pts = pts.to_vec();
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn apply(&mut self, e: &Edit, forward: bool) {
        match (e, forward) {
            (Edit::Add(f, i), true) | (Edit::Remove(f, i), false) => self.features.insert((*i).min(self.features.len()), f.clone()),
            (Edit::Add(f, _), false) | (Edit::Remove(f, _), true) => self.features.retain(|x| x.id != f.id),
            (Edit::Change(before, after), _) => {
                let to = if forward { after } else { before };
                if let Some(f) = self.features.iter_mut().find(|f| f.id == to.id) {
                    *f = to.clone();
                }
            }
            (Edit::Many(all), true) => all.iter().for_each(|e| self.apply(e, true)),
            (Edit::Many(all), false) => all.iter().rev().for_each(|e| self.apply(e, false)),
        }
    }

    /// Undo the last edit; says what it was ("add Distance 3").
    pub fn undo(&mut self) -> Option<String> {
        let e = self.undo.pop()?;
        self.apply(&e, false);
        let what = describe(&e);
        self.redo.push(e);
        Some(what)
    }

    pub fn redo(&mut self) -> Option<String> {
        let e = self.redo.pop()?;
        self.apply(&e, true);
        let what = describe(&e);
        self.undo.push(e);
        Some(what)
    }

    /// The features as a session keeps them.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.features).expect("features serialise")
    }

    /// What is here as a file to keep: this app's session.
    pub fn session(&self) -> String {
        serde_json::json!({ "app": SESSION_APP, "version": 1, "crs": "EPSG:6418 (NAD83(2011) CA SP Zone 2, ftUS)", "features": self.features }).to_string()
    }

    /// Open a file: ADD its features to what is here, as one edit (one undo
    /// takes them all back). The file is this app's session, or the current
    /// app's (`.sbmm.json`, any version): there a line, a profile and a redline
    /// are lines, an area and a volume are areas, a spot is a point, and a
    /// raindrop's run is kept as it was traced; what this app does not keep yet
    /// — dimensions, text, design surfaces, sections, fences, photographs — is
    /// left, and counted.
    pub fn open(&mut self, json: &str) -> Result<Opened, String> {
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not a session file: {e}"))?;
        let list = match &v {
            serde_json::Value::Array(a) => a,
            _ => v["features"].as_array().ok_or("not a session file: it has no features")?,
        };
        let mut out = Opened::default();
        let mut edits = Vec::new();
        let leave = |out: &mut Opened, what: &str| match out.left.iter_mut().find(|l| l.0 == what) {
            Some(l) => l.1 += 1,
            None => out.left.push((what.to_string(), 1)),
        };
        for f in list {
            // this app's own feature, or the current app's
            let read: Option<(Kind, String, Vec<[f64; 2]>, Option<Box<Flow>>, Option<Box<Fence>>)> = if f.get("kind").is_some() {
                serde_json::from_value::<Feature>(f.clone()).ok().map(|f| (f.kind, f.name, f.pts, f.flow, f.fence.map(|x| Box::new(x.sane()))))
            } else {
                let pts: Vec<[f64; 2]> = f["pts"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                let name = f["name"].as_str().unwrap_or("").to_string();
                match f["type"].as_str().unwrap_or("") {
                    "line" | "profile" | "ink" => Some((Kind::Line, name, pts, None, None)),
                    "area" | "volume" => Some((Kind::Area, name, pts, None, None)),
                    "spot" => Some((Kind::Point, name, pts, None, None)),
                    "flow" => Some((Kind::Line, name, pts, Some(Box::new(flow_of_v1(&f["props"]))), None)),
                    "fence" => Some((Kind::Line, name, pts, None, Some(Box::new(fence_of_v1(&f["props"]))))),
                    other => {
                        leave(&mut out, if other.is_empty() { "unnamed kind" } else { other });
                        None
                    }
                }
            };
            let Some((kind, name, pts, flow, fence)) = read else { continue };
            if pts.len() < fewest(kind) || pts.iter().flatten().any(|v| !v.is_finite()) {
                leave(&mut out, "without points");
                continue;
            }
            self.next += 1;
            let name = if !name.is_empty() { name } else if fence.is_some() { self.numbered("Fence") } else { self.name_for(kind) };
            let f = Feature { id: self.next, kind, name, pts: if kind == Kind::Point { pts[..1].to_vec() } else { pts }, flow, fence };
            self.features.push(f.clone());
            edits.push(Edit::Add(f, self.features.len() - 1));
        }
        out.took = edits.len();
        if !edits.is_empty() {
            self.did(Edit::Many(edits));
        }
        Ok(out)
    }

    /// Take a session's features in place of what is here. History starts again.
    pub fn load(&mut self, json: &str) -> Result<usize, String> {
        let features: Vec<Feature> = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let ok = |f: &Feature| !f.pts.is_empty() && f.pts.iter().flatten().all(|v| v.is_finite()) && (f.kind != Kind::Line || f.pts.len() >= 2) && (f.kind != Kind::Area || f.pts.len() >= 3);
        self.features = features.into_iter().filter(ok).collect();
        // ids are unique whatever the file said
        let mut seen = std::collections::HashSet::new();
        let mut next = self.features.iter().map(|f| f.id).max().unwrap_or(0);
        for f in &mut self.features {
            if !seen.insert(f.id) {
                next += 1;
                f.id = next;
            }
        }
        self.next = next;
        self.undo.clear();
        self.redo.clear();
        Ok(self.features.len())
    }

    /// The features as a layer to draw and to pick: classes 0 line, 1 area,
    /// 2 point, 3 a raindrop's run over the ground, 4 a fence's line; a feature's place in the
    /// layer is its place in the store. `label` gives what is written beside each.
    pub fn layer(&self, label: impl Fn(&Feature) -> String) -> VectorLayer {
        let mut l = VectorLayer::default();
        for f in &self.features {
            let text = label(f);
            if f.fence.is_some() {
                l.push_line(4, &text, &[&f.pts]);
                continue;
            }
            match (f.kind, &f.flow) {
                (Kind::Point, _) => l.push_point(2, &text, f.pts[0]),
                (Kind::Line, Some(flow)) => {
                    // (a run that is all pipe has no stretch of ground: its points keep its place)
                    let mut runs = flow.stretches(&f.pts);
                    if runs.is_empty() {
                        runs.push(&f.pts);
                    }
                    l.push_line(3, &text, &runs);
                }
                (Kind::Line, None) => l.push_line(0, &text, &[&f.pts]),
                (Kind::Area, _) => l.push_polygon(1, &text, &[(&f.pts, false)]),
            }
        }
        l
    }

    /// What the runs have beside their lines, as a second layer: classes 0 a
    /// pipe the water goes through, 1 a pond it fills, 4 the ground a fence
    /// takes its borings from (3 is the engine's own: a way out), 2 where the drop set
    /// down. `pipe` and `pond` give what is written on each.
    pub fn water(&self, pipe: impl Fn(&Leg) -> String, pond: impl Fn(&Pond) -> String) -> VectorLayer {
        let mut l = VectorLayer::default();
        for f in &self.features {
            // the ground a fence takes its borings from
            if let Some(band) = f.fence.as_ref().and_then(|x| x.band(&f.pts)) {
                l.push_polygon(4, "", &[(&band[..], false)]);
            }
            let Some(flow) = &f.flow else { continue };
            for p in &flow.ponds {
                let Some(shore) = p.rings.first().filter(|r| r.len() >= 3) else { continue };
                // a ring inside the shore is an island; one outside it is more of the same pond
                let inside = |r: &Vec<[f64; 2]>| {
                    let (x, y) = (r[0][0], r[0][1]);
                    let mut c = false;
                    let mut j = shore.len() - 1;
                    for i in 0..shore.len() {
                        if (shore[i][1] > y) != (shore[j][1] > y) && x < (shore[j][0] - shore[i][0]) * (y - shore[i][1]) / (shore[j][1] - shore[i][1]) + shore[i][0] {
                            c = !c;
                        }
                        j = i;
                    }
                    c
                };
                let rings: Vec<(&[[f64; 2]], bool)> = p.rings.iter().enumerate().filter(|(_, r)| r.len() >= 3).map(|(i, r)| (&r[..], i > 0 && inside(r))).collect();
                l.push_polygon(1, &pond(p), &rings);
            }
            for g in &flow.legs {
                l.push_line(0, &pipe(g), &[&g.pts]);
            }
            l.push_point(2, "", f.pts[0]);
        }
        l
    }
}

/// A fence as the current app kept it (`props` of a `fence` feature): its
/// swath, its exaggeration and the holes it was drawn through.
fn fence_of_v1(p: &serde_json::Value) -> Fence {
    let d = Fence::default();
    Fence {
        swath_ft: p["swath_ft"].as_f64().unwrap_or(d.swath_ft),
        ve: p["ve"].as_f64().unwrap_or(d.ve),
        through: p["through"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
    }
    .sane()
}

/// A raindrop's run as the current app kept it (`props` of a `flow` feature).
/// A pipe there is its two ends: the app drew it from its network.
fn flow_of_v1(p: &serde_json::Value) -> Flow {
    let xy = |v: &serde_json::Value| Some([v[0].as_f64()?, v[1].as_f64()?]);
    let num = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let each = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    Flow {
        legs: each(&p["legs"])
            .iter()
            .filter_map(|g| {
                let (from, to) = (xy(&g["from"])?, xy(&g["to"])?);
                Some(Leg { at: g["at"].as_u64()? as usize, id: text(&g["id"]), name: if g["name"].is_string() { text(&g["name"]) } else { text(&g["id"]).replace('_', " ") }, length_ft: num(&g["length_ft"]), pts: vec![from, to] })
            })
            .collect(),
        ponds: each(&p["ponds"])
            .iter()
            .map(|d| Pond {
                level: num(&d["level"]),
                depth_ft: num(&d["depth_ft"]),
                area_ft2: num(&d["area_ft2"]),
                volume_ft3: num(&d["volume_ft3"]),
                via: d["via"].as_str().map(String::from),
                rings: each(&d["rings"]).iter().map(|r| each(r).iter().filter_map(xy).collect()).collect(),
            })
            .collect(),
        length_ft: num(&p["length_ft"]),
        pipe_ft: num(&p["pipe_ft"]),
        fall_ft: p["fall_ft"].as_f64(),
        end: p["end"]["reason"].as_str().unwrap_or("steps").to_string(),
        outfall: p["outfall"].as_bool().unwrap_or(false),
        storm: p["storm"].as_bool().unwrap_or(false),
        // "1-ft …" is a grid of 1-ft cells
        cells: each(&p["grids"]).iter().filter_map(|g| g.as_str()?.split('-').next()?.trim().parse::<f64>().ok()).collect(),
    }
}

fn describe(e: &Edit) -> String {
    match e {
        Edit::Add(f, _) => format!("add {}", f.name),
        Edit::Remove(f, _) => format!("delete {}", f.name),
        Edit::Change(a, b) if a.name != b.name => format!("rename {}", b.name),
        Edit::Change(a, b) if a.fence != b.fence => format!("recut {}", b.name),
        Edit::Change(_, b) => format!("edit {}", b.name),
        Edit::Many(all) => format!("open {} features", all.len()),
    }
}

/// What a set of points measures on a ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Measure {
    /// Along the points in plan (an area: its perimeter).
    pub length: f64,
    /// The same path walked over the ground; `None` where the ground is not known all the way.
    pub surface: Option<f64>,
    /// An area's, in plan.
    pub area: f64,
    /// Ground at the first and the last point.
    pub z0: Option<f64>,
    pub z1: Option<f64>,
    /// Lowest and highest ground along the path.
    pub zmin: Option<f64>,
    pub zmax: Option<f64>,
}

/// Feet between samples of the ground along a path (more on a very long one).
const WALK: f64 = 2.0;
const MOST_SAMPLES: usize = 20_000;

pub fn measure(kind: Kind, pts: &[[f64; 2]], ground: &dyn Surface) -> Measure {
    let mut m = Measure::default();
    let Some(first) = pts.first() else { return m };
    m.z0 = ground.height(first[0], first[1]);
    m.z1 = pts.last().and_then(|p| ground.height(p[0], p[1]));
    let closed = kind == Kind::Area && pts.len() >= 3;
    let n = if closed { pts.len() } else { pts.len() - 1 };
    let seg = |i: usize| (pts[i], pts[(i + 1) % pts.len()]);
    for i in 0..n {
        let (a, b) = seg(i);
        m.length += (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    if closed {
        let mut a2 = 0.0;
        for i in 0..pts.len() {
            let (a, b) = seg(i);
            // about the first point: State Plane coordinates are millions of feet
            a2 += (a[0] - first[0]) * (b[1] - first[1]) - (b[0] - first[0]) * (a[1] - first[1]);
        }
        m.area = a2.abs() * 0.5;
    }
    // walk it
    let step = WALK.max(m.length / MOST_SAMPLES as f64);
    let (mut surface, mut whole) = (0.0, true);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut see = |z: Option<f64>| {
        if let Some(z) = z {
            lo = lo.min(z);
            hi = hi.max(z);
        }
        z
    };
    if n == 0 {
        see(m.z0);
    }
    for i in 0..n {
        let (a, b) = seg(i);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let k = (len / step).ceil().max(1.0) as usize;
        let mut last = see(ground.height(a[0], a[1]));
        for j in 1..=k {
            let t = j as f64 / k as f64;
            let z = see(ground.height(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t));
            match (last, z) {
                (Some(p), Some(q)) => surface += (len / k as f64).hypot(q - p),
                _ => whole = false,
            }
            last = z;
        }
    }
    m.surface = (whole && n > 0).then_some(surface);
    if lo.is_finite() {
        m.zmin = Some(lo);
        m.zmax = Some(hi);
    }
    m
}

/// Where on a path a point is nearest: the segment (the one from `pts[i]`),
/// the place on it, and how far. An area's path closes on itself.
pub fn nearest_on_path(kind: Kind, pts: &[[f64; 2]], p: [f64; 2]) -> Option<(usize, [f64; 2], f64)> {
    let n = match kind {
        Kind::Point => 0,
        Kind::Line => pts.len().saturating_sub(1),
        Kind::Area => pts.len(),
    };
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = if dx == 0.0 && dy == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
            let q = [a[0] + dx * t, a[1] + dy * t];
            (i, q, (q[0] - p[0]).hypot(q[1] - p[1]))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// The fewest points a feature of a kind can have.
pub fn fewest(kind: Kind) -> usize {
    match kind {
        Kind::Point => 1,
        Kind::Line => 2,
        Kind::Area => 3,
    }
}

/// The ground along a path: `[distance from the start, elevation, x, y]` for
/// about `most` evenly spaced places and every corner of the path. Where there
/// is no ground the elevation is NaN.
pub fn profile(pts: &[[f64; 2]], ground: &dyn Surface, most: usize) -> Vec<[f64; 4]> {
    let total: f64 = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let mut out = Vec::new();
    if pts.len() < 2 || total <= 0.0 {
        return out;
    }
    let step = (total / most.max(2) as f64).max(0.5);
    let mut at = 0.0;
    let z = |p: [f64; 2]| ground.height(p[0], p[1]).unwrap_or(f64::NAN);
    out.push([0.0, z(pts[0]), pts[0][0], pts[0][1]]);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let k = (len / step).ceil().max(1.0) as usize;
        for j in 1..=k {
            let t = j as f64 / k as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            out.push([at + len * t, z(p), p[0], p[1]]);
        }
        at += len;
    }
    out
}

/// The features as GeoJSON, in the shape the current app writes and reads:
/// a `name`, a `tool` (`point`, `distance`, `area`) and what each measures, in
/// State Plane feet (`to_lonlat` absent: the file says so with a `crs`) or in
/// WGS84 through the site's affine.
pub fn geojson(features: &[Feature], ground: &dyn Surface, to_lonlat: Option<&dyn Fn(f64, f64) -> [f64; 2]>) -> String {
    use serde_json::{json, Value};
    // a file read by other programs: feet to the hundredth, degrees to the ninth place
    let at = |p: &[f64; 2]| match to_lonlat {
        Some(f) => {
            let ll = f(p[0], p[1]);
            json!([(ll[0] * 1e9).round() / 1e9, (ll[1] * 1e9).round() / 1e9])
        }
        None => json!([(p[0] * 100.0).round() / 100.0, (p[1] * 100.0).round() / 100.0]),
    };
    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    let feats: Vec<Value> = features
        .iter()
        .map(|f| {
            let m = measure(f.kind, &f.pts, ground);
            let mut p = serde_json::Map::new();
            p.insert("name".into(), json!(f.name));
            match f.kind {
                Kind::Point => {
                    p.insert("tool".into(), json!("point"));
                    p.insert("easting_ft".into(), json!(r2(f.pts[0][0])));
                    p.insert("northing_ft".into(), json!(r2(f.pts[0][1])));
                    p.extend(m.z0.map(|z| ("ground_ft".to_string(), json!(r2(z)))));
                }
                Kind::Line => {
                    p.insert("tool".into(), json!(if f.fence.is_some() { "fence" } else { "distance" }));
                    if let Some(x) = &f.fence {
                        p.insert("swath_ft".into(), json!(x.swath_ft));
                        p.insert("vertical_exaggeration".into(), json!(x.ve));
                        if !x.through.is_empty() {
                            p.insert("through".into(), json!(x.through));
                        }
                    }
                    p.insert("length_ft".into(), json!(r2(m.length)));
                    p.extend(m.surface.map(|s| ("surface_length_ft".to_string(), json!(r2(s)))));
                    p.extend(m.z0.map(|z| ("ground_start_ft".to_string(), json!(r2(z)))));
                    p.extend(m.z1.map(|z| ("ground_end_ft".to_string(), json!(r2(z)))));
                }
                Kind::Area => {
                    p.insert("tool".into(), json!("area"));
                    p.insert("area_sqft".into(), json!(r2(m.area)));
                    p.insert("area_acres".into(), json!((m.area / 43_560.0 * 1e4).round() / 1e4));
                    p.insert("perimeter_ft".into(), json!(r2(m.length)));
                }
            }
            p.extend(m.zmin.filter(|_| f.kind != Kind::Point).map(|z| ("ground_lowest_ft".to_string(), json!(r2(z)))));
            p.extend(m.zmax.filter(|_| f.kind != Kind::Point).map(|z| ("ground_highest_ft".to_string(), json!(r2(z)))));
            let geometry = match f.kind {
                Kind::Point => json!({ "type": "Point", "coordinates": at(&f.pts[0]) }),
                Kind::Line => json!({ "type": "LineString", "coordinates": f.pts.iter().map(&at).collect::<Vec<_>>() }),
                // a GeoJSON ring is closed: its first position again at the end
                Kind::Area => json!({ "type": "Polygon", "coordinates": [f.pts.iter().chain(f.pts.first()).map(&at).collect::<Vec<_>>()] }),
            };
            json!({ "type": "Feature", "properties": p, "geometry": geometry })
        })
        .collect();
    let mut fc = json!({ "type": "FeatureCollection", "features": feats });
    match to_lonlat {
        None => fc["crs"] = json!({ "type": "name", "properties": { "name": "urn:ogc:def:crs:EPSG::6418" } }),
        Some(_) => fc["note"] = json!("WGS84 via local site affine (±1 ft). Feature measurements in properties are State-Plane-based."),
    }
    serde_json::to_string_pretty(&fc).expect("GeoJSON serialises")
}


/// The layers of a drawing exchange file, and each one's colour (AutoCAD's index).
const DXF_LAYERS: [(&str, u8); 8] = [("SBMM-DISTANCE", 2), ("SBMM-AREA", 2), ("SBMM-SPOT", 2), ("SBMM-FLOW", 4), ("WATER-PONDS", 5), ("WATER-PIPES", 8), ("FENCE", 6), ("FENCE-SWATH", 8)];

/// The features as a drawing: ASCII DXF, release 12 (the flavour everything
/// reads), in raw State Plane feet — what a drafter opens beside the survey.
/// A distance is an open polyline, an area a closed one, a point a point with
/// its name; a raindrop's run is a polyline a stretch of ground on `SBMM-FLOW`,
/// with its ponds closed on `WATER-PONDS` and its pipes on `WATER-PIPES`. Only
/// the layers that are used are declared. Empty when there is nothing to write.
pub fn dxf(features: &[Feature]) -> String {
    if features.is_empty() {
        return String::new();
    }
    let n = |v: f64| format!("{v:.6}");
    let mut ent: Vec<String> = Vec::new();
    let mut used = [false; DXF_LAYERS.len()];
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut poly = |ent: &mut Vec<String>, layer: usize, pts: &[[f64; 2]], closed: bool| {
        if pts.len() < 2 {
            return;
        }
        used[layer] = true;
        let l = DXF_LAYERS[layer].0;
        ent.extend(["0", "POLYLINE", "8", l, "66", "1", "70", if closed { "1" } else { "0" }, "10", "0.0", "20", "0.0", "30", "0.0"].map(String::from));
        for p in pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            ent.extend(["0".into(), "VERTEX".into(), "8".into(), l.into(), "10".into(), n(p[0]), "20".into(), n(p[1]), "30".into(), "0.0".into()]);
        }
        ent.extend(["0", "SEQEND", "8", l].map(String::from));
    };
    let mut names: Vec<(usize, [f64; 2], String)> = Vec::new();
    for f in features {
        let layer = match (f.kind, &f.flow) {
            _ if f.fence.is_some() => 6,
            (_, Some(_)) => 3,
            (Kind::Line, _) => 0,
            (Kind::Area, _) => 1,
            (Kind::Point, _) => 2,
        };
        names.push((layer, f.pts[0], f.name.clone()));
        match (f.kind, &f.flow) {
            // a fence: its line, and the ground it takes its borings from
            _ if f.fence.is_some() => {
                poly(&mut ent, 6, &f.pts, false);
                if let Some(band) = f.fence.as_ref().and_then(|x| x.band(&f.pts)) {
                    poly(&mut ent, 7, &band, true);
                }
            }
            (_, Some(flow)) => {
                for s in flow.stretches(&f.pts) {
                    poly(&mut ent, 3, s, false);
                }
                for p in &flow.ponds {
                    for r in &p.rings {
                        poly(&mut ent, 4, r, true);
                    }
                }
                for g in &flow.legs {
                    poly(&mut ent, 5, &g.pts, false);
                }
            }
            (Kind::Line, _) => poly(&mut ent, 0, &f.pts, false),
            (Kind::Area, _) => poly(&mut ent, 1, &f.pts, true),
            (Kind::Point, _) => {}
        }
    }
    for (layer, at, name) in names {
        used[layer] = true;
        lo = [lo[0].min(at[0]), lo[1].min(at[1])];
        hi = [hi[0].max(at[0]), hi[1].max(at[1])];
        let l = DXF_LAYERS[layer].0;
        if layer == 2 {
            ent.extend(["0".into(), "POINT".into(), "8".into(), l.into(), "10".into(), n(at[0]), "20".into(), n(at[1]), "30".into(), "0.0".into()]);
        }
        // its name beside its first point, six feet tall; a line break has no place in a DXF string
        let text: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        ent.extend(["0".into(), "TEXT".into(), "8".into(), l.into(), "10".into(), n(at[0] + 3.0), "20".into(), n(at[1] + 3.0), "30".into(), "0.0".into(), "40".into(), n(6.0), "1".into(), text, "50".into(), n(0.0)]);
    }
    let mut o: Vec<String> = Vec::new();
    o.extend(["0", "SECTION", "2", "HEADER", "9", "$ACADVER", "1", "AC1009"].map(String::from));
    o.extend(["9".into(), "$EXTMIN".into(), "10".into(), n(lo[0]), "20".into(), n(lo[1]), "30".into(), n(0.0)]);
    o.extend(["9".into(), "$EXTMAX".into(), "10".into(), n(hi[0]), "20".into(), n(hi[1]), "30".into(), n(0.0)]);
    o.extend(["9", "$LUNITS", "70", "2", "0", "ENDSEC"].map(String::from));
    o.extend(["0", "SECTION", "2", "TABLES", "0", "TABLE", "2", "LTYPE", "70", "1", "0", "LTYPE", "2", "CONTINUOUS", "70", "0", "3", "Solid line", "72", "65", "73", "0", "40", "0.0", "0", "ENDTAB"].map(String::from));
    o.extend(["0".into(), "TABLE".into(), "2".into(), "LAYER".into(), "70".into(), used.iter().filter(|u| **u).count().to_string()]);
    for (name, colour) in DXF_LAYERS.iter().zip(&used).filter(|l| *l.1).map(|l| l.0) {
        o.extend(["0".into(), "LAYER".into(), "2".into(), name.to_string(), "70".into(), "0".into(), "62".into(), colour.to_string(), "6".into(), "CONTINUOUS".into()]);
    }
    o.extend(["0", "ENDTAB", "0", "ENDSEC", "0", "SECTION", "2", "ENTITIES"].map(String::from));
    o.append(&mut ent);
    o.extend(["0", "ENDSEC", "0", "EOF"].map(String::from));
    o.join("\r\n") + "\r\n"
}

/// The features as a table: a row a feature, what each measures. Commas in a
/// name are kept by quoting it.
pub fn csv(features: &[Feature], ground: &dyn Surface) -> String {
    let mut out = String::from("name,kind,easting_ft,northing_ft,length_ft,surface_length_ft,area_sqft,area_acres,ground_start_ft,ground_end_ft,ground_lowest_ft,ground_highest_ft\n");
    let n = |v: Option<f64>, dp: usize| v.map_or(String::new(), |v| format!("{v:.dp$}"));
    for f in features {
        let m = measure(f.kind, &f.pts, ground);
        let name = if f.name.contains([',', '"', '\n']) { format!("\"{}\"", f.name.replace('"', "\"\"")) } else { f.name.clone() };
        let (kind, len, area) = match f.kind {
            Kind::Point => ("point", None, None),
            Kind::Line if f.fence.is_some() => ("fence", Some(m.length), None),
            Kind::Line => ("distance", Some(m.length), None),
            Kind::Area => ("area", Some(m.length), Some(m.area)),
        };
        out += &format!(
            "{name},{kind},{:.2},{:.2},{},{},{},{},{},{},{},{}\n",
            f.pts[0][0], f.pts[0][1], n(len, 2), n(m.surface.filter(|_| f.kind == Kind::Line), 2), n(area, 1), n(area.map(|a| a / 43_560.0), 4), n(m.z0, 2), n(m.z1.filter(|_| f.kind == Kind::Line), 2), n(m.zmin, 2), n(m.zmax, 2)
        );
    }
    out
}

/// A length as it is written: feet, and miles past five of them (the whole
/// site is under two miles across, and a site is measured in feet).
pub fn length_text(ft: f64) -> String {
    if ft >= 5.0 * 5280.0 {
        format!("{:.2} mi", ft / 5280.0)
    } else if ft >= 1000.0 {
        format!("{} ft", thousands(ft.round() as i64))
    } else {
        format!("{ft:.1} ft")
    }
}

/// An area as it is written: square feet under a quarter acre, acres over.
pub fn area_text(ft2: f64) -> String {
    let ac = ft2 / 43_560.0;
    if ac >= 0.25 {
        format!("{ac:.2} ac")
    } else {
        format!("{} sq ft", thousands(ft2.round() as i64))
    }
}

/// An elevation as it is written: a tenth of a foot, whatever its size.
pub fn elev_text(ft: f64) -> String {
    let tenths = (ft.abs() * 10.0).round() as i64;
    format!("{}{}.{} ft", if ft < 0.0 && tenths > 0 { "-" } else { "" }, thousands(tenths / 10), tenths % 10)
}

/// A coordinate as it is written: whole feet with separators.
pub fn coord_text(ft: f64) -> String {
    thousands(ft.round() as i64)
}

fn thousands(v: i64) -> String {
    let s = v.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0 {
        out.insert(0, '-');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: [f64; 2] = [6_371_000.0, 2_129_000.0];
    fn at(x: f64, y: f64) -> [f64; 2] {
        [O[0] + x, O[1] + y]
    }

    /// A plane rising one foot in ten to the east, and nothing east of x = 1000.
    struct Ramp;
    impl Surface for Ramp {
        fn height(&self, x: f64, _: f64) -> Option<f64> {
            (x - O[0] < 1000.0).then(|| 1400.0 + (x - O[0]) * 0.1)
        }
    }

    #[test]
    fn every_edit_can_be_undone_and_done_again() {
        let mut s = Store::default();
        let a = s.add(Kind::Line, "", &[at(0.0, 0.0), at(100.0, 0.0)]).unwrap();
        let b = s.add(Kind::Area, "", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0)]).unwrap();
        let p = s.add(Kind::Point, "MW", &[at(5.0, 5.0)]).unwrap();
        assert_eq!(s.features().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Distance 1", "Area 1", "MW"]);
        assert!(s.add(Kind::Line, "", &[at(0.0, 0.0)]).is_none() && s.add(Kind::Area, "", &[at(0.0, 0.0), at(1.0, 1.0)]).is_none(), "too few points make nothing");
        assert!(s.rename(a, "Fence line") && !s.rename(a, "Fence line") && !s.rename(a, ""));
        assert!(s.reshape(b, &[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 20.0), at(0.0, 20.0)]) && !s.reshape(b, &[at(0.0, 0.0)]));
        assert!(s.remove(a) && !s.remove(a));
        let after = s.features().to_vec();
        // back to nothing, one edit at a time, saying what each was
        let said: Vec<String> = std::iter::from_fn(|| s.undo()).collect();
        assert_eq!(said, ["delete Fence line", "edit Area 1", "rename Fence line", "add MW", "add Area 1", "add Distance 1"]);
        assert!(s.features().is_empty() && !s.can_undo());
        // and forward again to exactly where it was: same features, same order, same ids
        while s.redo().is_some() {}
        assert_eq!(s.features(), &after[..]);
        assert_eq!((s.get(b).unwrap().pts.len(), s.get(p).is_some(), s.get(a).is_none()), (4, true, true));
        // a deleted feature comes back in its own place
        s.undo();
        assert_eq!(s.features()[0].id, a);
        // a new edit after an undo forks history
        s.add(Kind::Point, "", &[at(1.0, 1.0)]);
        assert!(!s.can_redo());
        assert_eq!(s.features().last().unwrap().name, "Point 1", "numbered after the highest of its kind");
    }

    #[test]
    fn a_session_round_trips_and_a_bad_one_is_cleaned() {
        let mut s = Store::default();
        s.add(Kind::Line, "", &[at(0.0, 0.0), at(100.0, 0.0)]);
        s.add(Kind::Area, "Pad", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0)]);
        let json = s.to_json();
        let mut t = Store::default();
        assert_eq!(t.load(&json), Ok(2));
        assert_eq!(t.features(), s.features());
        assert!(!t.can_undo(), "loading is not an edit");
        assert_eq!(t.add(Kind::Point, "", &[at(0.0, 0.0)]), Some(3), "new ids carry on from the file's");
        // a line of one point is dropped, a repeated id is given a new one
        let bad = r#"[{"id":7,"kind":"line","name":"a","pts":[[1,2],[3,4]]},{"id":7,"kind":"point","name":"b","pts":[[1,2]]},{"id":9,"kind":"line","name":"c","pts":[[1,2]]}]"#;
        assert_eq!(t.load(bad), Ok(2));
        assert_eq!(t.features().iter().map(|f| f.id).collect::<Vec<_>>(), [7, 8]);
        assert!(t.load("not json").is_err());
    }

    #[test]
    fn a_line_measures_in_plan_and_over_the_ground() {
        // 300 ft east up a 1-in-10 ramp, then 400 ft north along it
        let m = measure(Kind::Line, &[at(0.0, 0.0), at(300.0, 0.0), at(300.0, 400.0)], &Ramp);
        assert!((m.length - 700.0).abs() < 1e-9);
        let want = 300.0 * (1.0f64 + 0.01).sqrt() + 400.0;
        assert!((m.surface.unwrap() - want).abs() < 1e-6, "{:?} vs {want}", m.surface);
        assert_eq!((m.z0, m.z1), (Some(1400.0), Some(1430.0)));
        assert!((m.zmin.unwrap() - 1400.0).abs() < 1e-9 && (m.zmax.unwrap() - 1430.0).abs() < 1e-9);
        assert_eq!(m.area, 0.0);
        // off the edge of the ground: the plan length stands, the walked one is not claimed
        let m = measure(Kind::Line, &[at(900.0, 0.0), at(1100.0, 0.0)], &Ramp);
        assert!((m.length - 200.0).abs() < 1e-9 && m.surface.is_none() && m.z1.is_none() && m.z0.is_some());
    }

    #[test]
    fn an_area_is_its_plan_area_whatever_way_round_it_was_drawn() {
        let ring = [at(0.0, 0.0), at(208.71, 0.0), at(208.71, 208.71), at(0.0, 208.71)];
        let m = measure(Kind::Area, &ring, &Ramp);
        assert!((m.area - 208.71 * 208.71).abs() < 1e-4, "{}", m.area);
        assert!((m.area / 43_560.0 - 1.0).abs() < 1e-4, "a 208.71-ft square is an acre");
        assert!((m.length - 4.0 * 208.71).abs() < 1e-9, "the perimeter, closed");
        let mut back = ring;
        back.reverse();
        assert!((measure(Kind::Area, &back, &Ramp).area - m.area).abs() < 1e-6);
        // a point measures its ground
        let p = measure(Kind::Point, &[at(50.0, 0.0)], &Ramp);
        assert_eq!((p.z0, p.length, p.zmin), (Some(1405.0), 0.0, Some(1405.0)));
    }

    #[test]
    fn numbers_are_written_the_way_they_are_read() {
        assert_eq!(length_text(128.44), "128.4 ft");
        assert_eq!(length_text(12_345.6), "12,346 ft");
        assert_eq!(length_text(31_680.0), "6.00 mi");
        assert_eq!(area_text(5_000.0), "5,000 sq ft");
        assert_eq!(area_text(43_560.0 * 2.5), "2.50 ac");
        assert_eq!((elev_text(1402.34), elev_text(999.96), elev_text(-3.26)), ("1,402.3 ft".to_string(), "1,000.0 ft".to_string(), "-3.3 ft".to_string()));
        assert_eq!(coord_text(6_371_234.6), "6,371,235");
    }

    #[test]
    fn the_store_as_a_layer_keeps_its_order_and_its_kinds() {
        let mut s = Store::default();
        s.add(Kind::Point, "P", &[at(1.0, 1.0)]);
        s.add(Kind::Line, "L", &[at(0.0, 0.0), at(10.0, 0.0)]);
        s.add(Kind::Area, "A", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0)]);
        let l = s.layer(|f| format!("{}!", f.name));
        assert_eq!(l.features.iter().map(|f| (f.class, f.label.as_str())).collect::<Vec<_>>(), [(2, "P!"), (0, "L!"), (1, "A!")]);
        assert_eq!(l.segments().len(), 1 + 3);
    }

    #[test]
    fn a_profile_walks_the_path_and_keeps_its_corners() {
        let path = [at(0.0, 0.0), at(300.0, 0.0), at(300.0, 400.0)];
        let p = profile(&path, &Ramp, 70);
        assert!(p.len() >= 70 && p.len() <= 75, "{}", p.len());
        assert_eq!(p[0], [0.0, 1400.0, path[0][0], path[0][1]]);
        let last = p.last().unwrap();
        assert!((last[0] - 700.0).abs() < 1e-9 && (last[1] - 1430.0).abs() < 1e-9);
        // the corner at 300 ft is one of the places, exactly
        assert!(p.iter().any(|r| (r[0] - 300.0).abs() < 1e-9 && r[2] == path[1][0] && r[3] == path[1][1]));
        // distances only ever grow, and the elevation is the ramp's
        assert!(p.windows(2).all(|w| w[1][0] > w[0][0]));
        assert!(p.iter().all(|r| (r[1] - (1400.0 + (r[2] - O[0]) * 0.1)).abs() < 1e-9));
        // off the ground the elevation is not a number, and the place is still there
        let off = profile(&[at(900.0, 0.0), at(1100.0, 0.0)], &Ramp, 10);
        assert!(off[0][1].is_finite() && off.last().unwrap()[1].is_nan());
        assert!(profile(&[at(0.0, 0.0)], &Ramp, 10).is_empty());
    }

    #[test]
    fn the_work_goes_out_as_geojson_the_current_app_reads_and_as_a_table() {
        let mut s = Store::default();
        s.add(Kind::Point, "MW, north", &[at(50.0, 10.0)]);
        s.add(Kind::Line, "", &[at(0.0, 0.0), at(300.0, 0.0)]);
        s.add(Kind::Area, "", &[at(0.0, 0.0), at(100.0, 0.0), at(100.0, 100.0), at(0.0, 100.0)]);
        // State Plane: says its CRS, a polygon's ring is closed, measurements are properties
        let sp: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Ramp, None)).unwrap();
        assert_eq!(sp["crs"]["properties"]["name"], "urn:ogc:def:crs:EPSG::6418");
        let f = sp["features"].as_array().unwrap();
        assert_eq!((f.len(), f[0]["geometry"]["type"].as_str(), f[1]["properties"]["tool"].as_str()), (3, Some("Point"), Some("distance")));
        assert_eq!(f[0]["geometry"]["coordinates"], serde_json::json!([O[0] + 50.0, O[1] + 10.0]));
        assert_eq!((f[1]["properties"]["length_ft"].as_f64(), f[1]["properties"]["ground_end_ft"].as_f64()), (Some(300.0), Some(1430.0)));
        let ring = f[2]["geometry"]["coordinates"][0].as_array().unwrap();
        assert!(ring.len() == 5 && ring[0] == ring[4]);
        assert_eq!((f[2]["properties"]["area_sqft"].as_f64(), f[2]["properties"]["area_acres"].as_f64()), (Some(10_000.0), Some(0.2296)));
        // WGS84: through the function given, and no CRS member (GeoJSON's own default)
        let ll: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Ramp, Some(&|x, y| [-122.0 + (x - O[0]) * 1e-6, 39.0 + (y - O[1]) * 1e-6]))).unwrap();
        assert!(ll.get("crs").is_none() && ll["note"].as_str().unwrap().contains("WGS84"));
        assert_eq!(ll["features"][0]["geometry"]["coordinates"], serde_json::json!([-121.99995, 39.00001]));
        // the table: a header and a row each, a name with a comma quoted
        let t = csv(s.features(), &Ramp);
        let rows: Vec<&str> = t.lines().collect();
        assert_eq!(rows.len(), 4);
        assert!(rows[1].starts_with("\"MW, north\",point,") && rows[1].contains(",1405.00,"));
        assert!(rows[2].starts_with("Distance 1,distance,") && rows[2].contains(",300.00,301.50,"));
        assert!(rows[3].contains(",400.00,,10000.0,0.2296,"));
    }

    #[test]
    fn a_file_is_opened_into_what_is_here_as_one_edit() {
        let mut s = Store::default();
        s.add(Kind::Point, "Here already", &[at(1.0, 1.0)]);
        // a session of the current app: what this app keeps is taken, the rest left and counted
        let v1 = format!(
            r#"{{"app":"SBMM Site Explorer","version":8,"features":[
            {{"name":"Line 1","type":"line","pts":[[{x},{y}],[{x1},{y}]],"props":{{}}}},
            {{"name":"Pile","type":"volume","pts":[[{x},{y}],[{x1},{y}],[{x1},{y1}]],"props":{{"fill":12}}}},
            {{"name":"","type":"spot","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"D","type":"dim","pts":[[{x},{y}],[{x1},{y}]],"props":{{}}}},
            {{"name":"T","type":"text","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"T2","type":"text","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"Broken","type":"area","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"Raindrop 4","type":"flow","pts":[[{x},{y}],[{x1},{y}],[{x1},{y1}]],"props":{{"length_ft":44.1,"pipe_ft":75,"fall_ft":2.5,"storm":true,"outfall":false,
              "end":{{"reason":"nodata"}},"grids":["1-ft mine","2-ft site"],
              "legs":[{{"id":"pond_culvert","at":0,"length_ft":75,"from":[{x},{y}],"to":[{x1},{y}],"name":"Frog Pond outlet → culvert"}}],
              "ponds":[{{"level":1415.74,"depth_ft":1.2,"area_ft2":300,"volume_ft3":120.5,"via":"pond_culvert","rings":[[[{x},{y}],[{x1},{y}],[{x1},{y1}]]]}}]}}}}]}}"#,
            x = O[0],
            y = O[1],
            x1 = O[0] + 10.0,
            y1 = O[1] + 10.0
        );
        let o = s.open(&v1).unwrap();
        assert_eq!((o.took, o.left.clone()), (4, vec![("dim".to_string(), 1), ("text".to_string(), 2), ("without points".to_string(), 1)]));
        let f = s.features();
        assert_eq!(f.iter().map(|f| (f.kind, f.name.as_str())).collect::<Vec<_>>(), [(Kind::Point, "Here already"), (Kind::Line, "Line 1"), (Kind::Area, "Pile"), (Kind::Point, "Point 1"), (Kind::Line, "Raindrop 4")]);
        let flow = f[4].flow.as_ref().unwrap();
        assert_eq!((flow.legs[0].name.as_str(), flow.legs[0].pts.len(), flow.ponds[0].via.as_deref(), flow.end.as_str(), flow.cells.clone(), flow.fall_ft), ("Frog Pond outlet → culvert", 2, Some("pond_culvert"), "nodata", vec![1.0, 2.0], Some(2.5)));
        // one edit: undone, the file's features are gone and what was here is not; redone, they are back
        assert_eq!(s.undo().as_deref(), Some("open 4 features"));
        assert_eq!(s.features().len(), 1);
        s.redo();
        assert_eq!(s.features().len(), 5);
        // this app's own session opens into another store whole, with ids of its own
        let mut t = Store::default();
        t.add(Kind::Line, "Mine", &[at(0.0, 0.0), at(5.0, 0.0)]);
        let o = t.open(&s.session()).unwrap();
        assert_eq!((o.took, o.left.len(), t.features().len()), (5, 0, 6));
        assert_eq!(t.features()[5].flow, s.features()[4].flow);
        let mut ids: Vec<u64> = t.features().iter().map(|f| f.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 6);
        assert!(t.open("{}").is_err() && t.open("nonsense").is_err());
        assert_eq!(t.open("[]").unwrap().took, 0, "an empty file is no edit");
        assert!(t.undo().is_some() && t.features().len() == 1);
    }

    #[test]
    fn the_work_is_written_as_a_drawing_a_drafter_can_open() {
        assert_eq!(dxf(&[]), "");
        let mut s = Store::default();
        s.add(Kind::Line, "", &[at(0.0, 0.0), at(100.0, 0.0), at(100.0, 50.0)]);
        s.add(Kind::Area, "Pad\nA", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0)]);
        s.add(Kind::Point, "MW-1", &[at(5.5, 5.25)]);
        let pts = [at(0.0, 0.0), at(10.0, 0.0), at(20.0, 0.0), at(120.0, 50.0), at(130.0, 50.0)];
        let flow = Flow { legs: vec![Leg { at: 2, pts: vec![at(20.0, 0.0), at(120.0, 50.0)], ..Default::default() }], ponds: vec![Pond { rings: vec![vec![at(0.0, -5.0), at(8.0, -5.0), at(8.0, 5.0)]], ..Default::default() }], ..Default::default() };
        s.add_flow("", &pts, flow);
        let d = dxf(s.features());
        // pairs of code and value, CRLF, from HEADER to EOF
        let lines: Vec<&str> = d.split("\r\n").collect();
        assert!(d.ends_with("0\r\nEOF\r\n") && lines.len() % 2 == 1 && lines[..4] == ["0", "SECTION", "2", "HEADER"] && d.contains("AC1009"));
        let pairs: Vec<(&str, &str)> = lines.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        let count = |what: &str| pairs.iter().filter(|p| p.0 == "0" && p.1 == what).count();
        // a distance, an area, two stretches of the run, its pond, its pipe; one point; a name each
        assert_eq!((count("POLYLINE"), count("SEQEND"), count("POINT"), count("TEXT"), count("LAYER")), (6, 6, 1, 4, 6), "six polylines, a point, four names, and the six layers declared");
        assert_eq!(count("VERTEX"), 3 + 3 + 3 + 2 + 3 + 2);
        // the area and the pond are closed, the rest open; the coordinates are State Plane feet as they are
        let closed: Vec<&str> = pairs.windows(4).filter(|w| w[0] == ("0", "POLYLINE")).map(|w| w[3].1).collect();
        assert_eq!(closed, ["0", "1", "0", "0", "1", "0"]);
        assert!(d.contains(&format!("10\r\n{:.6}\r\n20\r\n{:.6}", O[0] + 5.5, O[1] + 5.25)));
        assert!(d.contains("1\r\nPad A\r\n") && d.contains("8\r\nWATER-PONDS") && d.contains("8\r\nWATER-PIPES") && d.contains("8\r\nSBMM-FLOW"));
        // a drawing of distances alone declares that layer alone
        let mut t = Store::default();
        t.add(Kind::Line, "", &[at(0.0, 0.0), at(1.0, 0.0)]);
        let d = dxf(t.features());
        assert!(d.contains("SBMM-DISTANCE") && !d.contains("SBMM-AREA") && !d.contains("WATER"));
    }

    #[test]
    fn a_raindrop_s_run_is_kept_as_traced_and_drawn_in_its_stretches() {
        let mut s = Store::default();
        s.add(Kind::Line, "", &[at(0.0, 0.0), at(10.0, 0.0)]);
        // over the ground to an inlet at point 2, out of the pipe at point 3, and on
        let pts = [at(0.0, 0.0), at(10.0, 0.0), at(20.0, 0.0), at(120.0, 50.0), at(130.0, 50.0), at(140.0, 60.0)];
        let flow = Flow {
            legs: vec![Leg { at: 2, id: "p1".into(), name: "pond culvert".into(), length_ft: 112.0, pts: vec![at(20.0, 0.0), at(60.0, 40.0), at(120.0, 50.0)] }],
            ponds: vec![Pond { level: 1394.5, depth_ft: 3.08, area_ft2: 400.0, volume_ft3: 600.0, via: Some("p1".into()), rings: vec![vec![at(0.0, -10.0), at(30.0, -10.0), at(30.0, 10.0), at(0.0, 10.0)], vec![at(10.0, -2.0), at(14.0, -2.0), at(14.0, 2.0)]] }],
            length_ft: 44.1,
            pipe_ft: 112.0,
            fall_ft: Some(21.5),
            end: "nodata".into(),
            outfall: true,
            storm: true,
            cells: vec![1.0],
        };
        let id = s.add_flow("", &pts, flow.clone()).unwrap();
        assert_eq!(s.get(id).unwrap().name, "Raindrop 1");
        assert_eq!(flow.stretches(&pts), vec![&pts[..3], &pts[3..]], "the ground either side of the pipe, never across it");
        // in the layer it keeps its place, as one line of two runs in the class of runs
        let l = s.layer(|f| f.name.clone());
        assert_eq!((l.features.len(), l.features[1].class, l.features[1].parts), (2, 3, 2));
        // and beside it: the pond with its island, the pipe as it is drawn, and where the drop set down
        let w = s.water(|g| format!("in pipe · {:.0} ft", g.length_ft), |p| format!("{:.1} ft", p.level));
        let said: Vec<(crate::vector::Kind, u16, &str)> = w.features.iter().map(|f| (f.kind, f.class, f.label.as_str())).collect();
        assert_eq!(said, [(crate::vector::Kind::Polygon, 1, "1394.5 ft"), (crate::vector::Kind::Line, 0, "in pipe · 112 ft"), (crate::vector::Kind::Point, 2, "")]);
        assert!(w.parts[1].hole && w.contains(&w.features[0], O[0] + 5.0, O[1]) && !w.contains(&w.features[0], O[0] + 12.0, O[1] - 0.5), "the island is not water");
        // it is not reshaped by hand; it is renamed, removed and brought back like anything else
        assert!(!s.reshape(id, &pts[..4]) && s.rename(id, "North ditch"));
        s.remove(id);
        s.undo();
        assert_eq!(s.get(id).unwrap().flow.as_deref(), Some(&flow));
        // and a session keeps what the trace found, word for word; a plain feature carries none of it
        let json = s.to_json();
        let mut t = Store::default();
        t.load(&json).unwrap();
        assert_eq!(t.features(), s.features());
        assert!(!serde_json::to_string(&s.features()[0]).unwrap().contains("flow"));
        // a run that is all pipe still has its place in the layer
        let mut u = Store::default();
        u.add_flow("", &pts[..2], Flow { legs: vec![Leg { at: 0, pts: vec![pts[0], pts[1]], ..Default::default() }], ..Default::default() }).unwrap();
        assert_eq!(u.layer(|_| String::new()).features.len(), 1);
    }

    #[test]
    fn a_fence_is_a_line_and_how_its_section_is_cut() {
        let pts = [[0.0, 0.0], [300.0, 0.0], [300.0, 400.0]];
        let mut s = Store::default();
        assert_eq!(s.add_fence("", &pts[..1], Fence::default()), None, "a fence needs a line");
        // numbers a section cannot be cut with are made ones it can
        let id = s.add_fence("", &pts, Fence { swath_ft: 0.0, ve: 500.0, through: Vec::new() }).unwrap();
        let f = s.get(id).unwrap();
        assert_eq!((f.name.as_str(), f.kind, f.fence.as_deref()), ("Fence 1", Kind::Line, Some(&Fence { swath_ft: 1.0, ve: 20.0, through: Vec::new() })));
        // cut differently: one edit, undone and done again; the same cut again is no edit
        assert!(s.set_fence(id, 150.0, 2.0) && !s.set_fence(id, 150.0, 2.0));
        assert_eq!(s.undo().as_deref(), Some("recut Fence 1"));
        assert_eq!(s.get(id).unwrap().fence.as_ref().unwrap().swath_ft, 1.0);
        s.redo();
        assert_eq!(s.get(id).unwrap().fence.as_deref(), Some(&Fence::default()));
        let line = s.add(Kind::Line, "", &pts).unwrap();
        assert!(!s.set_fence(line, 10.0, 1.0), "a distance is not a fence");
        // it follows its line when the line is reshaped
        assert!(s.reshape(id, &pts[..2]) && s.get(id).unwrap().fence.is_some());
        s.undo();

        // the ground it takes its borings from: one outline, the swath either side, a corner where the line bends
        let band = Fence::default().band(&pts).unwrap();
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        assert_eq!(band.len(), 6);
        for (got, want) in band.iter().zip([[0.0, 150.0], [150.0, 150.0], [150.0, 400.0], [450.0, 400.0], [450.0, -150.0], [0.0, -150.0]]) {
            assert!(near(*got, want), "{got:?} {want:?}");
        }
        // a straight line: a rectangle; a point repeated is not a stretch; a hairpin's corner is held in
        assert_eq!(Fence::default().band(&[[0.0, 0.0], [0.0, 0.0], [100.0, 0.0]]).unwrap(), vec![[0.0, 150.0], [100.0, 150.0], [100.0, -150.0], [0.0, -150.0]]);
        let pin = Fence::default().band(&[[0.0, 0.0], [1000.0, 0.0], [0.0, 10.0]]).unwrap();
        assert!(pin.iter().all(|p| (p[0] - 1000.0).hypot(p[1]) <= 150.0 * 3.0 + 1e-6 || p[0] < 1000.0), "{pin:?}");
        assert!(Fence::default().band(&pts[..1]).is_none());
        assert!(Fence { through: vec!["SB-9".into(), "SB-10".into()], ..Fence::default() }.band(&pts).is_none(), "through named holes there is no swath");

        // drawn in its own class, with its bands beside it in the second layer
        let l = s.layer(|f| f.name.clone());
        assert_eq!((l.features[0].class, l.features[0].kind, l.features[1].class), (4, crate::vector::Kind::Line, 0));
        let w = s.water(|_| String::new(), |_| String::new());
        assert_eq!(w.features.iter().filter(|f| f.class == 4 && f.kind == crate::vector::Kind::Polygon).count(), 1);

        // kept in a session and read back; the current app's fence is opened as one
        let mut t = Store::default();
        assert_eq!(t.load(&s.to_json()).unwrap(), 2);
        assert_eq!(t.features()[0].fence, s.features()[0].fence);
        assert!(!serde_json::to_string(&s.features()[1]).unwrap().contains("fence"), "a distance says nothing of fences");
        let v1 = r#"{"features":[{"name":"Fence — SB-9 to SB-11","type":"fence","pts":[[0,0],[463.7,0],[869.19,10]],"props":{"swath_ft":0,"ve":5,"through":["SB-9","SB-10","SB-11"],"n_holes":3}},{"type":"fence","pts":[[0,0],[10,0]],"props":{}}]}"#;
        let got = t.open(v1).unwrap();
        assert_eq!((got.took, got.left.len()), (2, 0));
        let f = &t.features()[2];
        assert_eq!((f.name.as_str(), f.fence.as_ref().unwrap().through.join(" "), f.fence.as_ref().unwrap().ve), ("Fence — SB-9 to SB-11", "SB-9 SB-10 SB-11".to_string(), 5.0));
        assert_eq!((t.features()[3].name.as_str(), t.features()[3].fence.as_deref()), ("Fence 2", Some(&Fence::default())));

        // out: a line that says it is a fence and how it is cut, on its own layers of a drawing, a row of the table
        struct Flat;
        impl Surface for Flat {
            fn height(&self, _: f64, _: f64) -> Option<f64> {
                Some(100.0)
            }
        }
        let g: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Flat, None)).unwrap();
        let p = &g["features"][0]["properties"];
        assert_eq!((p["tool"].as_str(), p["swath_ft"].as_f64(), p["vertical_exaggeration"].as_f64(), p.get("through")), (Some("fence"), Some(150.0), Some(2.0), None));
        assert_eq!(g["features"][1]["properties"]["tool"], "distance");
        let d = dxf(s.features());
        assert!(d.contains("\r\nFENCE\r\n") && d.contains("\r\nFENCE-SWATH\r\n") && d.contains("\r\nSBMM-DISTANCE\r\n"));
        assert!(csv(s.features(), &Flat).lines().nth(1).unwrap().starts_with("Fence 1,fence,"));
    }

    #[test]
    fn the_place_on_a_path_nearest_a_point_is_on_the_right_segment() {
        let sq = [at(0.0, 0.0), at(100.0, 0.0), at(100.0, 100.0), at(0.0, 100.0)];
        // beside the second side of an open line
        let (i, q, d) = nearest_on_path(Kind::Line, &sq, at(104.0, 40.0)).unwrap();
        assert_eq!((i, q, d), (1, at(100.0, 40.0), 4.0));
        // an open line has no side from its last point back to its first; an area has
        let west = at(-3.0, 50.0);
        assert_eq!(nearest_on_path(Kind::Line, &sq, west).unwrap().0, 0);
        let (i, q, d) = nearest_on_path(Kind::Area, &sq, west).unwrap();
        assert_eq!((i, q, d), (3, at(0.0, 50.0), 3.0));
        // past an end, the end itself
        assert_eq!(nearest_on_path(Kind::Line, &sq[..2], at(130.0, 0.0)).unwrap().1, at(100.0, 0.0));
        assert!(nearest_on_path(Kind::Point, &sq[..1], west).is_none());
        assert_eq!((fewest(Kind::Point), fewest(Kind::Line), fewest(Kind::Area)), (1, 2, 3));
    }
}
