//! Work: what the user draws and measures.
//!
//! A FEATURE is a point, a line or an area on the ground with a name. The
//! STORE holds them, in the order they were made, and every change to it goes
//! through one of four edits — add, remove, replace, rename — each of which
//! knows its own inverse. So undo and redo are not something each tool
//! implements: a change that can be made can be unmade and made again, and
//! there is no other way to change the store.
//!
//! How a feature is KEPT is the feature's too: a colour of its own, whether
//! it is hidden, whether it is locked, and the folder it is in. Each is
//! changed by an edit like any other (one for however many features it is
//! changed on), is in the session, and a locked feature refuses — here, so
//! nothing can go round it — to be reshaped, moved or deleted.
//!
//! What a feature MEASURES is not stored. It is worked out from its points
//! and the ground when it is asked for (`measure`), so a session never carries
//! a number the ground has since contradicted.
//!
//! Lengths are US survey feet, areas square feet; an acre is 43,560 of them.

use crate::rig::Surface;
use crate::vector::VectorLayer;
use serde::{Deserialize, Serialize};

/// Layers of the user's own (a table brought in, contours worked out): kept by the store, so they are edits too.
#[path = "own.rs"]
pub mod own;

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
    /// For a feature that is drafting rather than a measurement: which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Box<Note>>,
    /// What a table said of it: the columns of the row it came from, in the
    /// table's order (a point opened from a CSV).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attrs: Vec<(String, String)>,
    /// A colour of its own, `#rrggbb`. None: it is drawn as its kind is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// Kept, and not on the view: not drawn, not picked, not snapped to.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Not to be reshaped, moved or deleted until it is unlocked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// The folder it is kept in. None: it is among the loose ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// A colour as a feature keeps one: `#rrggbb`, in capitals. None for anything
/// that is not six hex digits after a `#`.
pub fn colour_of(s: &str) -> Option<String> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_uppercase()))
}

/// A folder's name as it is kept: one line, without the space round it, sixty
/// characters at most. None for a name that is nothing.
pub fn folder_of(s: &str) -> Option<String> {
    let name: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(60).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

/// A feature's own colour as the view draws one: `0xRRGGBB`, and never 0 —
/// which is "no colour of its own" there — so black is the nearest thing to it.
pub fn tint_of(colour: &str) -> u32 {
    colour_of(colour).and_then(|c| u32::from_str_radix(&c[1..], 16).ok()).map_or(0, |v| v.max(0x01_01_01))
}

/// The class a feature is drawn in on the layer of what was made (`Store::layer`).
pub fn class_of(f: &Feature) -> u16 {
    if f.fence.is_some() {
        return 4;
    }
    match (f.note.as_deref(), f.kind, &f.flow) {
        (Some(Note::Dim { .. }), _, _) if f.pts.len() >= 2 => 5,
        (Some(Note::Text { .. }), _, _) => 6,
        (Some(Note::Photo { .. }), _, _) => 8,
        (Some(Note::Ink), Kind::Line, _) => 7,
        (_, Kind::Point, _) => 2,
        (_, Kind::Line, Some(_)) => 3,
        (_, Kind::Line, None) => 0,
        (_, Kind::Area, _) => 1,
    }
}

/// Drafting on the view: a dimension, words, a stroke drawn by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub enum Note {
    /// A dimension between a line's two points, its line set `off` feet to
    /// the right of the way they run (negative: to the left; 0: on them).
    Dim { off: f64 },
    /// Words at a point. `size_ft` is the height the current app draws them at
    /// on the ground; it is kept for a drawing that leaves here.
    Text { text: String, size_ft: f64 },
    /// A stroke drawn freehand: a redline.
    Ink,
    /// For an area: a pad graded on it — its elevation at its middle, its
    /// side slopes (horizontal to one vertical), and the fall across it (per
    /// cent, towards a bearing in degrees clockwise from north; 0: level).
    /// What it cuts and fills is worked out when it is looked at, not kept.
    Pad { z: f64, ratio: f64, #[serde(default)] grade_pct: f64, #[serde(default)] grade_dir: f64 },
    /// For a line: cross-sections along it — how far apart, how wide, and what
    /// is drawn under the ground in them: nothing said, the design the pack has
    /// there; `none`, the ground alone; `ea:<id>`, a surface of the pack;
    /// `pad:<id>`, the pad on another of these features.
    Sections { interval: f64, width: f64, #[serde(default, skip_serializing_if = "Option::is_none")] against: Option<String> },
    /// For a point: a photograph taken there — the picture (a data URL, made
    /// small enough to keep), when it says it was taken, and how it was
    /// placed: `exif` (its own GPS tag), `device` (where the device was) or
    /// `tap` (where the view was looking).
    Photo { img: String, #[serde(default, skip_serializing_if = "Option::is_none")] taken: Option<String>, source: String },
}

/// The height words are given in a drawing when nothing says otherwise, feet.
pub const TEXT_FT: f64 = 20.0;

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

/// What is done to a whole folder (`Store::folder`).
#[derive(Clone, Debug, PartialEq)]
pub enum Folder {
    Hidden(bool),
    Locked(bool),
    Rename(String),
    Ungroup,
}

/// One feature by its name, several by how many: "Area 3", "4 features".
fn some(names: &[&str]) -> String {
    match names {
        [one] => one.to_string(),
        many => format!("{} features", many.len()),
    }
}

/// A name as a person sorts one: without regard to case, and a run of digits
/// as the number it is (Lot 2 before Lot 10).
fn natural(s: &str) -> Vec<(u8, u64, String)> {
    let mut out: Vec<(u8, u64, String)> = Vec::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.peek().copied() {
        if c.is_ascii_digit() {
            let mut n = 0u64;
            while let Some(d) = it.peek().and_then(|d| d.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(d as u64);
                it.next();
            }
            out.push((0, n, String::new()));
        } else {
            let mut t = String::new();
            while let Some(d) = it.peek().filter(|d| !d.is_ascii_digit()) {
                t.extend(d.to_lowercase());
                it.next();
            }
            out.push((1, 0, t));
        }
    }
    out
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
    /// Several at once, as one, said in its own words ("explode Area 2").
    Named(String, Vec<Edit>),
    /// A layer of one's own brought in, restyled or taken away.
    Own(own::OwnEdit),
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
    /// The layers of the user's own (`own`).
    own: Vec<own::Own>,
    /// What a newer version of this app made and this one cannot read: kept as it was written, and written back.
    unread: Vec<serde_json::Value>,
    next: u64,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

/// Whether a place is near enough to the site to be meant: within a dozen miles of it.
fn on_site(x: f64, y: f64) -> bool {
    (x - 6_372_800.0).abs() < 60_000.0 && (y - 2_128_000.0).abs() < 60_000.0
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

    /// Add a feature named for what it is, with the next number of its kind
    /// ("Pile boundary 2"): a shape worked out for the user, kept as their own.
    pub fn add_as(&mut self, kind: Kind, word: &str, pts: &[[f64; 2]]) -> Option<u64> {
        let name = self.numbered(word.trim());
        self.add(kind, &name, pts)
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
        let f = Feature { id: self.next, kind, name: if name.is_empty() { self.name_for(kind) } else { name.to_string() }, pts: if kind == Kind::Point { pts[..1].to_vec() } else { pts.to_vec() }, flow: None, fence: None, note: None, attrs: Vec::new(), colour: None, hidden: false, locked: false, folder: None };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Add several areas worked out together (the canopy stands traced inside
    /// an area), each with its name and what was found of it, as ONE edit:
    /// one undo takes them all back. The edit is "add N `word`" ("add 7
    /// canopy stands"). An item that is not an area (fewer than three points,
    /// or a point that is not a number) is left out; answers how many were
    /// added, and with none there is no edit.
    pub fn add_areas(&mut self, items: Vec<(String, Vec<[f64; 2]>, Vec<(String, String)>)>, word: &str) -> usize {
        let mut edits = Vec::new();
        for (name, pts, attrs) in items {
            if pts.len() < 3 || pts.iter().flatten().any(|v| !v.is_finite()) {
                continue;
            }
            self.next += 1;
            let name = if name.trim().is_empty() { self.name_for(Kind::Area) } else { name.trim().to_string() };
            let f = Feature { id: self.next, kind: Kind::Area, name, pts, flow: None, fence: None, note: None, attrs, colour: None, hidden: false, locked: false, folder: None };
            self.features.push(f.clone());
            edits.push(Edit::Add(f, self.features.len() - 1));
        }
        let n = edits.len();
        if n > 0 {
            let word = if word.trim().is_empty() { "areas" } else { word.trim() };
            self.did(Edit::Named(format!("add {n} {word}"), edits));
        }
        n
    }

    /// Add a raindrop's run: a line, with what its trace found. One edit, like any other.
    pub fn add_flow(&mut self, name: &str, pts: &[[f64; 2]], flow: Flow) -> Option<u64> {
        if pts.len() < 2 || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        self.next += 1;
        let f = Feature { id: self.next, kind: Kind::Line, name: if name.is_empty() { self.numbered("Raindrop") } else { name.to_string() }, pts: pts.to_vec(), flow: Some(Box::new(flow)), fence: None, note: None, attrs: Vec::new(), colour: None, hidden: false, locked: false, folder: None };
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
        let f = Feature { id: self.next, kind: Kind::Line, name: if name.is_empty() { self.numbered("Fence") } else { name.to_string() }, pts: pts.to_vec(), flow: None, fence: Some(Box::new(fence.sane())), note: None, attrs: Vec::new(), colour: None, hidden: false, locked: false, folder: None };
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

    /// Is the feature locked? (False for one that is not here.)
    pub fn locked(&self, id: u64) -> bool {
        self.get(id).is_some_and(|f| f.locked)
    }

    /// Delete a feature. A locked one stays (false).
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(i) = self.features.iter().position(|f| f.id == id && !f.locked) else { return false };
        let f = self.features.remove(i);
        self.did(Edit::Remove(f, i));
        true
    }

    /// Remove several features as ONE edit, said in its own words ("delete 3
    /// water routes"): one undo puts them all back where they were. Ids that
    /// are not here are passed over, and so is a feature that is locked: it
    /// stays. Answers how many went, and with none there is no edit.
    pub fn remove_many(&mut self, ids: &[u64], word: &str) -> usize {
        let word = if word.trim().is_empty() { "features" } else { word.trim() };
        self.take(|f| ids.contains(&f.id) && !f.locked, |n| format!("delete {n} {word}"))
    }

    /// Clear all: everything goes, the locked with the rest — it is asked for
    /// by name, and once — as ONE edit, so one undo brings all of it back as
    /// it was kept. Answers how many went.
    pub fn clear(&mut self) -> usize {
        self.take(|_| true, |n| format!("clear all {n} feature{}", if n == 1 { "" } else { "s" }))
    }

    /// Take out every feature a rule picks, as one edit said in `words` of how many.
    fn take(&mut self, which: impl Fn(&Feature) -> bool, words: impl FnOnce(usize) -> String) -> usize {
        let mut edits = Vec::new();
        // from the end of the order back, so each remembered place is where it was when the others were still there
        let mut at: Vec<usize> = self.features.iter().enumerate().filter(|(_, f)| which(f)).map(|(i, _)| i).collect();
        at.sort_unstable_by(|a, b| b.cmp(a));
        for i in at {
            edits.push(Edit::Remove(self.features.remove(i), i));
        }
        let n = edits.len();
        if n > 0 {
            self.did(Edit::Named(words(n), edits));
        }
        n
    }

    // ---- how a feature is kept: its colour, whether it is hidden or locked, its folder

    /// Change how several features are kept, as ONE edit said in its own
    /// words: `change` is done to each of `ids` that is here, and those it
    /// left different are the edit — `words` is given their names. Answers
    /// how many changed; with none there is no edit.
    fn keep(&mut self, ids: &[u64], change: impl Fn(&mut Feature), words: impl FnOnce(&[&str]) -> String) -> usize {
        let mut edits = Vec::new();
        for f in self.features.iter_mut().filter(|f| ids.contains(&f.id)) {
            let before = f.clone();
            change(f);
            if *f != before {
                edits.push(Edit::Change(before, f.clone()));
            }
        }
        let n = edits.len();
        if n > 0 {
            let names: Vec<&str> = edits.iter().map(|e| match e { Edit::Change(_, after) => after.name.as_str(), _ => "" }).collect();
            let said = words(&names);
            self.did(Edit::Named(said, edits));
        }
        n
    }

    /// Hide features, or show them again. "hide Area 3", "show 4 features".
    pub fn set_hidden(&mut self, ids: &[u64], hidden: bool) -> usize {
        self.keep(ids, |f| f.hidden = hidden, |names| format!("{} {}", if hidden { "hide" } else { "show" }, some(names)))
    }

    /// Lock features, or unlock them. "lock Area 3", "unlock 4 features".
    pub fn set_locked(&mut self, ids: &[u64], locked: bool) -> usize {
        self.keep(ids, |f| f.locked = locked, |names| format!("{} {}", if locked { "lock" } else { "unlock" }, some(names)))
    }

    /// Give features a colour of their own (`#rrggbb`), or (None) their kind's
    /// again. "colour Area 3", "colour 3 features as drawn". A colour that is
    /// not one changes nothing.
    pub fn set_colour(&mut self, ids: &[u64], colour: Option<&str>) -> usize {
        let to = match colour {
            Some(c) => match colour_of(c) {
                Some(c) => Some(c),
                None => return 0,
            },
            None => None,
        };
        let own = to.is_some();
        self.keep(ids, |f| f.colour = to.clone(), |names| format!("colour {}{}", some(names), if own { "" } else { " as drawn" }))
    }

    /// Put features in a folder (it is there once something is in it), or
    /// (None) take them out of theirs. "move Area 3 to Borrow study", "move 3
    /// to Borrow study", "move Area 3 out of Borrow study".
    pub fn set_folder(&mut self, ids: &[u64], folder: Option<&str>) -> usize {
        let to = folder.and_then(folder_of);
        if folder.is_some() && to.is_none() {
            return 0;
        }
        // where one that is taken out was, for the words
        let from = ids.iter().find_map(|id| self.get(*id)?.folder.clone());
        self.keep(ids, |f| f.folder = to.clone(), |names| match (&to, names) {
            (Some(t), [one]) => format!("move {one} to {t}"),
            (Some(t), many) => format!("move {} to {t}", many.len()),
            (None, [one]) => format!("move {one} out of {}", from.as_deref().unwrap_or("its folder")),
            (None, many) => format!("move {} out of their folders", many.len()),
        })
    }

    /// The folders, by name (as a person would sort them: Lot 2 before Lot 10),
    /// each with the ids of what is in it, in the store's order.
    pub fn folders(&self) -> Vec<(String, Vec<u64>)> {
        let mut out: Vec<(String, Vec<u64>)> = Vec::new();
        for f in &self.features {
            let Some(name) = &f.folder else { continue };
            match out.iter_mut().find(|o| &o.0 == name) {
                Some(o) => o.1.push(f.id),
                None => out.push((name.clone(), vec![f.id])),
            }
        }
        out.sort_by(|a, b| natural(&a.0).cmp(&natural(&b.0)).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Do one thing to a whole folder, as ONE edit said of the folder: hide
    /// or show what is in it, lock or unlock it, call it something else
    /// (`Rename`; a name another folder has puts the two together), or take
    /// the folder away and leave what was in it loose (`Ungroup`). Answers how
    /// many features changed; a folder that is not there changes nothing.
    pub fn folder(&mut self, name: &str, to: Folder) -> usize {
        let ids: Vec<u64> = self.features.iter().filter(|f| f.folder.as_deref() == Some(name)).map(|f| f.id).collect();
        match to {
            Folder::Hidden(on) => self.keep(&ids, |f| f.hidden = on, |_| format!("{} folder {name}", if on { "hide" } else { "show" })),
            Folder::Locked(on) => self.keep(&ids, |f| f.locked = on, |_| format!("{} folder {name}", if on { "lock" } else { "unlock" })),
            Folder::Rename(new) => match folder_of(&new) {
                Some(new) => self.keep(&ids, |f| f.folder = Some(new.clone()), |_| format!("rename folder {name} to {new}")),
                None => 0,
            },
            Folder::Ungroup => self.keep(&ids, |f| f.folder = None, |_| format!("ungroup {name}")),
        }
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
        // a run is what a trace found: it is not reshaped by hand; nor is anything locked
        if f.flow.is_some() || f.locked || pts.len() < need || pts.iter().flatten().any(|v| !v.is_finite()) || f.pts == pts {
            return false;
        }
        let before = f.clone();
        f.pts = pts.to_vec();
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    // ---- drafting

    /// Add a piece of drafting: a dimension (a line of two points), words (a
    /// point), or a stroke (a line). One edit. None when the points do not
    /// make one, or the words are empty.
    pub fn add_note(&mut self, name: &str, pts: &[[f64; 2]], note: Note) -> Option<u64> {
        if pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        let (kind, pts, word) = match &note {
            Note::Dim { off } if pts.len() >= 2 && off.is_finite() => (Kind::Line, pts[..2].to_vec(), "Dim"),
            Note::Text { text, size_ft } if !pts.is_empty() && !text.trim().is_empty() && size_ft.is_finite() => (Kind::Point, pts[..1].to_vec(), ""),
            Note::Ink if pts.len() >= 2 => (Kind::Line, pts.to_vec(), "Redline"),
            Note::Photo { img, .. } if !pts.is_empty() && img.starts_with("data:image/") => (Kind::Point, pts[..1].to_vec(), "Photo"),
            _ => return None,
        };
        if kind == Kind::Line && pts.windows(2).all(|w| w[0] == w[1]) {
            return None;
        }
        self.next += 1;
        let name = match (&note, name.is_empty()) {
            (_, false) => name.to_string(),
            (Note::Text { text, .. }, true) => text.trim().to_string(),
            _ => self.numbered(word),
        };
        let f = Feature { id: self.next, kind, name, pts, flow: None, fence: None, note: Some(Box::new(note)), attrs: Vec::new(), colour: None, hidden: false, locked: false, folder: None };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Change a piece of drafting: a dimension's stand-off, or the words.
    pub fn set_note(&mut self, id: u64, note: Note) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        let same_kind = matches!((f.note.as_deref(), &note), (Some(Note::Dim { .. }), Note::Dim { off }) if off.is_finite()) || matches!((f.note.as_deref(), &note), (Some(Note::Text { .. }), Note::Text { text, size_ft }) if !text.trim().is_empty() && size_ft.is_finite());
        if !same_kind || f.locked || f.note.as_deref() == Some(&note) {
            return false;
        }
        let before = f.clone();
        // words are their feature's name while the name is still the words
        if let (Some(Note::Text { text: was, .. }), Note::Text { text, .. }) = (f.note.as_deref(), &note) {
            if f.name == was.trim() {
                f.name = text.trim().to_string();
            }
        }
        f.note = Some(Box::new(note));
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    /// Say what is planned on a plain feature — a pad on an area, sections
    /// along a line — or change it, or (None) take it away. One edit. A
    /// feature that is something else already (a fence, a run, drafting) has
    /// no plan.
    pub fn set_plan(&mut self, id: u64, plan: Option<Note>) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        let fits = match (&plan, f.kind) {
            (None, _) => true,
            (Some(Note::Pad { z, ratio, grade_pct, grade_dir }), Kind::Area) => [*z, *ratio, *grade_pct, *grade_dir].iter().all(|v| v.is_finite()) && *ratio > 0.0,
            (Some(Note::Sections { interval, width, .. }), Kind::Line) => interval.is_finite() && width.is_finite() && *interval > 0.0 && *width > 0.0,
            _ => false,
        };
        let plain = f.flow.is_none() && f.fence.is_none() && !matches!(f.note.as_deref(), Some(Note::Dim { .. } | Note::Text { .. } | Note::Ink | Note::Photo { .. }));
        if !fits || !plain || f.note.as_deref() == plan.as_ref() {
            return false;
        }
        let before = f.clone();
        f.note = plan.map(Box::new);
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    /// Move every point of a feature by a rule (a shift, a turn). One edit.
    /// A raindrop's run is where the water went: it is not moved. Nor is a
    /// feature that is locked.
    pub fn transform(&mut self, id: u64, to: impl Fn([f64; 2]) -> [f64; 2]) -> bool {
        let Some(f) = self.features.iter_mut().find(|f| f.id == id) else { return false };
        let pts: Vec<[f64; 2]> = f.pts.iter().map(|p| to(*p)).collect();
        if f.flow.is_some() || f.locked || pts == f.pts || pts.iter().flatten().any(|v| !v.is_finite()) {
            return false;
        }
        let before = f.clone();
        f.pts = pts;
        let after = f.clone();
        self.did(Edit::Change(before, after));
        true
    }

    /// A copy of a feature with other points, named for what made it ("Area 2
    /// · mirrored"). It is the same kind of thing — a fence's copy is a fence,
    /// a dimension's a dimension — but for a raindrop's run, whose copy is a
    /// plain line: nothing traced it. It is kept as the one it was made from
    /// is — in its colour, in its folder — but neither locked nor hidden: it
    /// is new, and is there to be put somewhere. One edit.
    pub fn copy_as(&mut self, id: u64, pts: &[[f64; 2]], how: &str) -> Option<u64> {
        let from = self.get(id)?.clone();
        if pts.len() < fewest(from.kind) || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        self.next += 1;
        let f = Feature { id: self.next, kind: from.kind, name: format!("{} · {how}", from.name), pts: pts.to_vec(), flow: None, fence: from.fence, note: from.note, attrs: from.attrs, colour: from.colour, hidden: false, locked: false, folder: from.folder };
        self.features.push(f.clone());
        self.did(Edit::Add(f, self.features.len() - 1));
        Some(self.next)
    }

    /// Is this a line as a hand drew it — not a run, a fence or a dimension?
    fn plain_line(f: &Feature) -> bool {
        f.kind == Kind::Line && f.flow.is_none() && f.fence.is_none() && !matches!(f.note.as_deref(), Some(Note::Dim { .. }))
    }

    /// Take a line or an area apart into its edges, each a line of its own
    /// ("Area 2 · 3"), in its place. One edit; answers how many there are now
    /// (0: it is not something with edges to take apart, or it has only one).
    pub fn explode(&mut self, id: u64) -> usize {
        let Some(i) = self.features.iter().position(|f| f.id == id) else { return 0 };
        let f = self.features[i].clone();
        if f.locked || !(f.kind == Kind::Area || Self::plain_line(&f)) {
            return 0;
        }
        let edges = crate::draft::explode(&f.pts, f.kind == Kind::Area);
        if edges.len() < 2 {
            return 0;
        }
        let mut edits = vec![Edit::Remove(self.features.remove(i), i)];
        for (k, e) in edges.iter().enumerate() {
            self.next += 1;
            let part = Feature { id: self.next, kind: Kind::Line, name: format!("{} · {}", f.name, k + 1), pts: e.to_vec(), flow: None, fence: None, note: f.note.clone().filter(|n| **n == Note::Ink), attrs: Vec::new(), colour: f.colour.clone(), hidden: false, locked: false, folder: f.folder.clone() };
            self.features.insert(i + k, part.clone());
            edits.push(Edit::Add(part, i + k));
        }
        self.did(Edit::Named(format!("explode {}", f.name), edits));
        edges.len()
    }

    /// Join a line with the other lines whose ends meet its ends (within
    /// `tol` feet), and theirs in turn, into one line: it keeps its name and
    /// its place, and the others are gone. One edit; answers how many lines
    /// went into it (1: nothing met it, and nothing changed).
    pub fn join(&mut self, id: u64, tol: f64) -> usize {
        let Some(me) = self.features.iter().position(|f| f.id == id).filter(|i| Self::plain_line(&self.features[*i]) && !self.features[*i].locked) else { return 0 };
        // itself first, then every other plain line, in the store's order (a locked line is not taken into another)
        let mut order = vec![me];
        order.extend((0..self.features.len()).filter(|k| *k != me && Self::plain_line(&self.features[*k]) && !self.features[*k].locked));
        let lines: Vec<Vec<[f64; 2]>> = order.iter().map(|k| self.features[*k].pts.clone()).collect();
        let (pts, used) = crate::draft::join(&lines, tol);
        if used.len() < 2 {
            return 1;
        }
        let before = self.features[me].clone();
        self.features[me].pts = pts;
        let mut edits = vec![Edit::Change(before, self.features[me].clone())];
        // the others, from the last so that each one's place is still its place
        let mut gone: Vec<usize> = used[1..].iter().map(|u| order[*u]).collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            edits.push(Edit::Remove(self.features.remove(i), i));
        }
        self.did(Edit::Named(format!("join {} lines into {}", used.len(), self.features.iter().find(|f| f.id == id).map_or("", |f| f.name.as_str())), edits));
        used.len()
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
            (Edit::Many(all) | Edit::Named(_, all), true) => all.iter().for_each(|e| self.apply(e, true)),
            (Edit::Many(all) | Edit::Named(_, all), false) => all.iter().rev().for_each(|e| self.apply(e, false)),
            (Edit::Own(e), forward) => own::apply(&mut self.own, e, forward),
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
        // a list of features, as it always was; with layers of one's own, the two side by side
        if self.own.is_empty() && self.unread.is_empty() {
            serde_json::to_string(&self.features).expect("features serialise")
        } else {
            serde_json::json!({ "features": self.all(), "layers": self.own }).to_string()
        }
    }

    /// The features as they are written, and after them what could not be read, as it was.
    fn all(&self) -> Vec<serde_json::Value> {
        self.features.iter().map(|f| serde_json::to_value(f).expect("a feature serialises")).chain(self.unread.iter().cloned()).collect()
    }

    /// How many things here were made by a newer version of this app, and are kept but not shown.
    pub fn unread(&self) -> usize {
        self.unread.len()
    }

    /// What is here as a file to keep: this app's session.
    pub fn session(&self) -> String {
        let mut v = serde_json::json!({ "app": SESSION_APP, "version": 1, "crs": "EPSG:6418 (NAD83(2011) CA SP Zone 2, ftUS)", "features": self.all() });
        // the layers of one's own are added beside the features: a session without them is as it always was
        if !self.own.is_empty() {
            v["layers"] = serde_json::json!(self.own);
        }
        v.to_string()
    }

    /// Open a file: ADD its features to what is here, as one edit (one undo
    /// takes them all back). The file is this app's session, or the current
    /// app's (`.sbmm.json`, any version): there a line, a profile and a redline
    /// are lines, an area and a volume are areas, a spot is a point, and a
    /// raindrop's run is kept as it was traced, a fence is a fence, a dimension
    /// a dimension, words are words, a redline is a stroke, a design pad is
    /// its footprint with the pad planned on it, sections are their line with
    /// their spacing, and a photograph is its place with its picture; what
    /// this app does not keep is left, and counted. How each was kept comes
    /// with it: its own colour, hidden, locked, its folder (the current app's
    /// `style.color`, `visible`, `locked` and `group`).
    pub fn open(&mut self, json: &str) -> Result<Opened, String> {
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not a session file: {e}"))?;
        let list = match &v {
            serde_json::Value::Array(a) => a,
            _ => v["features"].as_array().ok_or("not a session file: it has no features")?,
        };
        let mut out = Opened::default();
        let mut edits = Vec::new();
        // what each was called by in the file, and what it is called by here
        let mut named: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
        let leave = |out: &mut Opened, what: &str| match out.left.iter_mut().find(|l| l.0 == what) {
            Some(l) => l.1 += 1,
            None => out.left.push((what.to_string(), 1)),
        };
        for f in list {
            // what a table said of it travels with it; and a point the current app pinned on the TEM
            // model is one here too, carrying the depth it was read at (its `provenance`)
            let mut attrs: Vec<(String, String)> = if f.get("kind").is_some() {
                serde_json::from_value(f["attrs"].clone()).unwrap_or_default()
            } else {
                tem_pin_of_v1(f)
            };
            // how it was kept: its own colour, hidden, locked, its folder
            let mut kept: (Option<String>, bool, bool, Option<String>) = if f.get("kind").is_some() {
                (None, false, false, None)
            } else {
                (f["style"]["color"].as_str().and_then(colour_of), f["visible"].as_bool() == Some(false), f["locked"].as_bool() == Some(true), f["group"].as_str().and_then(folder_of))
            };
            // this app's own feature, or the current app's
            let read: Option<(Kind, String, Vec<[f64; 2]>, Option<Box<Flow>>, Option<Box<Fence>>, Option<Box<Note>>)> = if f.get("kind").is_some() {
                match serde_json::from_value::<Feature>(f.clone()) {
                    Ok(f) => {
                        attrs = f.attrs;
                        kept = (f.colour.as_deref().and_then(colour_of), f.hidden, f.locked, f.folder.as_deref().and_then(folder_of));
                        Some((f.kind, f.name, f.pts, f.flow, f.fence.map(|x| Box::new(x.sane())), f.note))
                    }
                    Err(_) => {
                        leave(&mut out, "made by a newer version of this app");
                        None
                    }
                }
            } else {
                let pts: Vec<[f64; 2]> = f["pts"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                let name = f["name"].as_str().unwrap_or("").to_string();
                match f["type"].as_str().unwrap_or("") {
                    "line" | "profile" => Some((Kind::Line, name, pts, None, None, None)),
                    "ink" => Some((Kind::Line, name, pts, None, None, Some(Box::new(Note::Ink)))),
                    "area" | "volume" => {
                        // a volume measured to a level, or to a design, is opened as its area: what it was measured to is said, not lost
                        if matches!(f["props"]["baseMode"].as_str(), Some("fixed" | "plane" | "rim" | "design")) {
                            leave(&mut out, "volume's own base (its area is here, on its perimeter)");
                        }
                        Some((Kind::Area, name, pts, None, None, None))
                    }
                    "spot" => Some((Kind::Point, name, pts, None, None, None)),
                    "flow" => Some((Kind::Line, name, pts, Some(Box::new(flow_of_v1(&f["props"]))), None, None)),
                    "fence" => Some((Kind::Line, name, pts, None, Some(Box::new(fence_of_v1(&f["props"]))), None)),
                    // a photograph: where it was taken, with the picture it carries (the full one, else its thumbnail)
                    "photo" if !pts.is_empty() => {
                        let p = &f["props"];
                        match p["img"].as_str().or(p["thumb"].as_str()).filter(|i| i.starts_with("data:image/")) {
                            Some(img) => Some((Kind::Point, name, pts, None, None, Some(Box::new(Note::Photo { img: img.to_string(), taken: p["taken"].as_str().filter(|t| !t.is_empty()).map(String::from), source: p["source"].as_str().unwrap_or("tap").to_string() })))),
                            None => {
                                leave(&mut out, "photo without its picture");
                                None
                            }
                        }
                    }
                    // a pad: its footprint, with what was graded on it (a copy of the ground is only its outline)
                    "surface" if pts.len() >= 3 => {
                        let p = &f["props"];
                        let num = |k: &str| p[k].as_f64().filter(|v| v.is_finite());
                        // (a pad battered inwards, a contained cell, is not one graded outwards: its outline is opened, and that said)
                        let inward = p["side"].as_str() == Some("in") && num("padZ").is_some();
                        if inward {
                            leave(&mut out, "pad with inward side slopes (its outline is here)");
                        }
                        let pad = num("padZ").filter(|_| !inward && p["kind"].as_str() != Some("existing")).map(|z| {
                            let sloped = p["kind"].as_str() == Some("plane");
                            let (grade_pct, grade_dir) = if sloped { fall_of_v1(num("gradePct").unwrap_or(0.0), num("gradeDirDeg").unwrap_or(0.0)) } else { (0.0, 0.0) };
                            Box::new(Note::Pad { z, ratio: num("ratio").filter(|r| *r > 0.0).unwrap_or(3.0), grade_pct, grade_dir })
                        });
                        Some((Kind::Area, name, pts, None, None, pad))
                    }
                    // sections: their alignment, how far apart and how wide, and the design under them
                    "sections" | "section" if pts.len() >= 2 => {
                        let p = &f["props"];
                        let num = |k: &str, d: f64| p[k].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(d);
                        Some((Kind::Line, name, pts, None, None, Some(Box::new(Note::Sections { interval: num("interval", 50.0), width: num("width", 200.0), against: p["designId"].as_str().map(|id| format!("pad:{id}")) }))))
                    }
                    // a dimension is its two points and how far off them it stands; words are a point
                    "dim" if pts.len() >= 2 => Some((Kind::Line, name, pts[..2].to_vec(), None, None, Some(Box::new(Note::Dim { off: f["props"]["off"].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0) })))),
                    "text" if !pts.is_empty() => {
                        let text = f["props"]["text"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(if name.is_empty() { "text" } else { &name }).to_string();
                        let size_ft = f["props"]["size_ft"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(TEXT_FT);
                        Some((Kind::Point, if name.is_empty() { text.clone() } else { name }, pts, None, None, Some(Box::new(Note::Text { text, size_ft }))))
                    }
                    other => {
                        leave(&mut out, if other.is_empty() { "unnamed kind" } else { other });
                        None
                    }
                }
            };
            let Some((kind, name, pts, flow, fence, note)) = read else { continue };
            let was = f["id"].as_str().map(String::from).unwrap_or_else(|| f["id"].to_string());
            if pts.len() < fewest(kind) || pts.iter().flatten().any(|v| !v.is_finite()) {
                leave(&mut out, "without points");
                continue;
            }
            self.next += 1;
            let name = if !name.is_empty() {
                name
            } else if fence.is_some() {
                self.numbered("Fence")
            } else {
                match note.as_deref() {
                    Some(Note::Dim { .. }) => self.numbered("Dim"),
                    Some(Note::Ink) => self.numbered("Redline"),
                    Some(Note::Photo { .. }) => self.numbered("Photo"),
                    _ => self.name_for(kind),
                }
            };
            let f = Feature { id: self.next, kind, name, pts: if kind == Kind::Point { pts[..1].to_vec() } else { pts }, flow, fence, note, attrs, colour: kept.0, hidden: kept.1, locked: kept.2, folder: kept.3 };
            named.insert(was, f.id);
            self.features.push(f.clone());
            edits.push(Edit::Add(f, self.features.len() - 1));
        }
        // sections against a pad name it by its id, and it has been given another; one that did not come is no design
        for e in &mut edits {
            let Edit::Add(f, at) = e else { continue };
            let Some(Note::Sections { against: against @ Some(_), .. }) = f.note.as_deref_mut() else { continue };
            let Some(old) = against.as_deref().and_then(|a| a.strip_prefix("pad:")) else { continue };
            *against = named.get(old).filter(|id| self.features.iter().any(|p| p.id == **id && matches!(p.note.as_deref(), Some(Note::Pad { .. })))).map(|id| format!("pad:{id}"));
            self.features[*at].note = f.note.clone();
        }
        // and its layers of one's own: this app's `layers`, the current app's `datasets`
        edits.extend(self.own_from_session(&v));
        out.took = edits.len();
        if !edits.is_empty() {
            self.did(Edit::Many(edits));
        }
        Ok(out)
    }

    /// Take a drawing in: an ASCII DXF, read as the current app reads one
    /// (`crate::dxfin`), its entities added to what is here as one edit — a
    /// point as a point, a text as words, a closed polyline as an area, a
    /// line, an arc or an open polyline as a line (one on the layer `REDLINE`
    /// as a redline). `left` counts the kinds of entity the reader does not
    /// read. `file` names what came in ("survey poly 3"). The reader's own
    /// refusals come back in its words: a drawing not in State Plane feet is
    /// refused, not placed wrongly.
    pub fn open_dxf(&mut self, text: &str, file: &str) -> Result<Opened, String> {
        use crate::dxfin::{features, read, FeatureKind};
        let drawing = read(text)?;
        let mut out = Opened { took: 0, left: drawing.skipped.clone() };
        let mut edits = Vec::new();
        let mut shapes = 0usize;
        for it in features(&drawing, file) {
            let (kind, note) = match it.kind {
                FeatureKind::Spot => (Kind::Point, None),
                FeatureKind::Text => match it.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                    Some(t) => (Kind::Point, Some(Note::Text { text: t.to_string(), size_ft: it.size_ft.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(TEXT_FT) })),
                    None => continue,
                },
                FeatureKind::Area => (Kind::Area, None),
                FeatureKind::Line => (Kind::Line, it.group.ends_with("/REDLINE").then_some(Note::Ink)),
            };
            if it.pts.len() < fewest(kind) || it.pts.iter().flatten().any(|v| !v.is_finite()) {
                continue;
            }
            self.next += 1;
            // the reader names every shape of a file alike: they are told apart by a number
            let name = match (&note, it.name.as_deref().map(str::trim).filter(|n| !n.is_empty())) {
                (Some(Note::Text { text, .. }), _) => text.clone(),
                (_, Some(n)) if kind != Kind::Point => {
                    shapes += 1;
                    format!("{n} {shapes}")
                }
                (_, Some(n)) => n.to_string(),
                (Some(Note::Ink), None) => self.numbered("Redline"),
                (_, None) => self.name_for(kind),
            };
            let f = Feature { id: self.next, kind, name, pts: if kind == Kind::Point { it.pts[..1].to_vec() } else { it.pts }, flow: None, fence: None, note: note.map(Box::new), attrs: Vec::new(), colour: None, hidden: false, locked: false, folder: None };
            self.features.push(f.clone());
            edits.push(Edit::Add(f, self.features.len() - 1));
        }
        out.took = edits.len();
        if !edits.is_empty() {
            self.did(Edit::Many(edits));
        }
        Ok(out)
    }

    /// Take a table of points in: a CSV, read as the current app reads one
    /// (`crate::csvin`: the columns guessed by their names and their numbers,
    /// State Plane feet or latitude and longitude told apart by size, the
    /// State Plane projection for the second). Each row with a place becomes a
    /// point of the user's own, named by its id, carrying the row's other
    /// columns; all of them one edit. `left` counts the rows that had no
    /// place. A table none of whose points is on the site is refused: its
    /// coordinates are something this does not read.
    pub fn open_csv(&mut self, text: &str, file: &str) -> Result<Opened, String> {
        use crate::csvin::{guess, import, parse, Zone, Attr, Crs, Mapping};
        let table = parse(text)?;
        // there is no dialog here to choose the columns in: a table whose columns cannot be told is not guessed at
        let g = guess(&table);
        if g.x.is_none() || g.y.is_none() {
            return Err("its columns do not say which is the easting and which the northing (or the latitude and the longitude)".into());
        }
        let got = import(&table, &Mapping::from_guess(&g), &Zone)?;
        if got.points.is_empty() {
            return Err("no row of that table has a place".into());
        }
        if got.in_site == 0 {
            return Err(format!("none of its {} points is on the site: its coordinates were read as {}", got.points.len(), if got.crs == Crs::LonLat { "latitude and longitude" } else { "State Plane feet (EPSG:6418)" }));
        }
        let stem = file.rsplit(['/', '\\']).next().unwrap_or(file);
        let stem = stem.rsplit_once('.').map_or(stem, |s| s.0).trim();
        let mut out = Opened::default();
        if !got.skipped.is_empty() {
            out.left.push(("rows without coordinates".to_string(), got.skipped.len()));
        }
        let mut edits = Vec::new();
        let mut off = 0usize;
        for (k, p) in got.points.into_iter().enumerate() {
            if !(p.x.is_finite() && p.y.is_finite()) {
                continue;
            }
            // a row whose numbers put it miles off is a slip in the table: it is left out and counted, not placed there
            if !on_site(p.x, p.y) {
                off += 1;
                continue;
            }
            self.next += 1;
            let name = if p.id.trim().is_empty() { format!("{} {}", if stem.is_empty() { "Point" } else { stem }, k + 1) } else { p.id.trim().to_string() };
            let attrs = p.attrs.into_iter().map(|(k, v)| (k, match v { Attr::Num(n) => format!("{n}"), Attr::Text(t) => t })).collect();
            let f = Feature { id: self.next, kind: Kind::Point, name, pts: vec![[p.x, p.y]], flow: None, fence: None, note: None, attrs, colour: None, hidden: false, locked: false, folder: None };
            self.features.push(f.clone());
            edits.push(Edit::Add(f, self.features.len() - 1));
        }
        if off > 0 {
            out.left.push(("rows whose place is off the site".to_string(), off));
        }
        out.took = edits.len();
        if !edits.is_empty() {
            self.did(Edit::Many(edits));
        }
        Ok(out)
    }

    /// Take a session's features in place of what is here. History starts again.
    pub fn load(&mut self, json: &str) -> Result<usize, String> {
        // a list of features; or features and layers of one's own side by side (`to_json`)
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let (list, layers) = match v {
            serde_json::Value::Object(mut m) => (m.remove("features").unwrap_or_default(), m.remove("layers").unwrap_or_default()),
            other => (other, serde_json::Value::Null),
        };
        let serde_json::Value::Array(list) = list else { return Err("no list of features in it".into()) };
        // one at a time: what a newer version made and this one cannot read is kept beside the rest, and written back as it was
        let (mut features, mut unread) = (Vec::new(), Vec::new());
        for f in list {
            match Feature::deserialize(&f) {
                Ok(read) => features.push(read),
                Err(_) => unread.push(f),
            }
        }
        self.unread = unread;
        let owns: Vec<own::Own> = layers.as_array().into_iter().flatten().filter_map(|o| serde_json::from_value(o.clone()).ok()).collect();
        self.own = owns.into_iter().filter(|o| o.count() > 0).collect();
        let ok = |f: &Feature| !f.pts.is_empty() && f.pts.iter().flatten().all(|v| v.is_finite()) && (f.kind != Kind::Line || f.pts.len() >= 2) && (f.kind != Kind::Area || f.pts.len() >= 3);
        self.features = features.into_iter().filter(ok).collect();
        // a colour that is not one is no colour, and a folder with no name is no folder
        for f in &mut self.features {
            f.colour = f.colour.as_deref().and_then(colour_of);
            f.folder = f.folder.as_deref().and_then(folder_of);
        }
        // ids are unique whatever the file said
        let mut seen = std::collections::HashSet::new();
        let mut next = self.features.iter().map(|f| f.id).chain(self.own.iter().flat_map(|o| [o.id, o.rev])).max().unwrap_or(0);
        for f in &mut self.features {
            if !seen.insert(f.id) {
                next += 1;
                f.id = next;
            }
        }
        for o in &mut self.own {
            if !seen.insert(o.id) {
                next += 1;
                o.id = next;
            }
        }
        self.next = next;
        self.undo.clear();
        self.redo.clear();
        Ok(self.features.len())
    }

    /// The features as a layer to draw and to pick: classes 0 line, 1 area,
    /// 2 point, 3 a raindrop's run over the ground, 4 a fence's line, 5 a
    /// dimension, 6 words, 7 a stroke drawn by hand, 8 a photograph; a feature's place in the
    /// layer is its place in the store. `label` gives what is written beside each.
    /// A hidden feature keeps its place and has nothing on the view (so it is
    /// not drawn, named, picked or snapped to); one with a colour of its own
    /// carries it (`vector::Feature::tint`).
    pub fn layer(&self, label: impl Fn(&Feature) -> String) -> VectorLayer {
        let mut l = VectorLayer::default();
        for f in &self.features {
            let n = l.features.len();
            if !f.hidden {
                Self::lay(&mut l, f, &label(f));
            }
            match l.features.get_mut(n) {
                Some(x) => x.tint = f.colour.as_deref().map_or(0, tint_of),
                // hidden — or nothing of it could be drawn: the features after it keep their numbers
                None => l.push_absent(),
            }
        }
        l
    }

    /// One feature, laid into the layer in its class (`class_of`).
    fn lay(l: &mut VectorLayer, f: &Feature, text: &str) {
        let class = class_of(f);
        match class {
            // a dimension: its line stood off, its witness lines and its ticks, as one feature
            5 => {
                let off = match f.note.as_deref() {
                    Some(Note::Dim { off }) => *off,
                    _ => 0.0,
                };
                let parts = crate::draft::dimension(f.pts[0], f.pts[1], off, dim_tick(f.pts[0], f.pts[1]));
                let runs: Vec<&[[f64; 2]]> = parts.iter().map(|p| &p[..]).collect();
                // (one whose two points are the same place has no line to stand off: it is the line itself)
                if runs.is_empty() { l.push_line(0, text, &[&f.pts]) } else { l.push_line(5, text, &runs) }
            }
            2 | 6 | 8 => l.push_point(class, text, f.pts[0]),
            3 => {
                // (a run that is all pipe has no stretch of ground: its points keep its place)
                let mut runs = f.flow.as_ref().map(|flow| flow.stretches(&f.pts)).unwrap_or_default();
                if runs.is_empty() {
                    runs.push(&f.pts);
                }
                l.push_line(3, text, &runs);
            }
            1 => l.push_polygon(1, text, &[(&f.pts, false)]),
            _ => l.push_line(class, text, &[&f.pts]),
        }
    }

    /// What the runs have beside their lines, as a second layer: classes 0 a
    /// pipe the water goes through, 1 a pond it fills, 4 the ground a fence
    /// takes its borings from (3 is the engine's own: a way out), 2 where the drop set
    /// down. `pipe` and `pond` give what is written on each. A hidden feature
    /// has nothing here either.
    pub fn water(&self, pipe: impl Fn(&Leg) -> String, pond: impl Fn(&Pond) -> String) -> VectorLayer {
        self.water_of(|_| true, pipe, pond)
    }

    /// The same, of the features `shown` says are on the view (a kind that
    /// has been put away takes what stands beside it with it).
    pub fn water_of(&self, shown: impl Fn(&Feature) -> bool, pipe: impl Fn(&Leg) -> String, pond: impl Fn(&Pond) -> String) -> VectorLayer {
        let mut l = VectorLayer::default();
        for f in self.features.iter().filter(|f| !f.hidden && shown(f)) {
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
/// A graded pad's fall, from the current app's words for it. There a grade is
/// typed "% toward" a direction in degrees counter-clockwise from east, and the
/// surface it makes RISES that way (js/compute.js `planeOffset`); here a pad
/// falls, towards a bearing clockwise from north. The same ground either way.
fn fall_of_v1(pct: f64, toward: f64) -> (f64, f64) {
    if pct == 0.0 {
        return (0.0, 0.0);
    }
    // up at `toward` is down the opposite way; a negative grade there is a fall towards it
    (pct.abs(), (if pct > 0.0 { 270.0 - toward } else { 90.0 - toward }).rem_euclid(360.0))
}

fn fence_of_v1(p: &serde_json::Value) -> Fence {
    let d = Fence::default();
    Fence {
        swath_ft: p["swath_ft"].as_f64().unwrap_or(d.swath_ft),
        ve: p["ve"].as_f64().unwrap_or(d.ve),
        through: p["through"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
    }
    .sane()
}

/// The attribute names a point pinned on the TEM model carries: the depth below
/// ground it was read at, and the elevation that was there.
pub const TEM_PIN_DEPTH: &str = "TEM probe depth (ft)";
pub const TEM_PIN_ELEV: &str = "TEM probe elevation (ft)";

/// A current app's spot pinned on the TEM model (`props.provenance = {source:
/// "tem", depth, elev}`) as this app's attributes; anything else carries none.
fn tem_pin_of_v1(f: &serde_json::Value) -> Vec<(String, String)> {
    let p = &f["props"]["provenance"];
    if f["type"] != "spot" || p["source"] != "tem" {
        return Vec::new();
    }
    let Some(d) = p["depth"].as_f64().filter(|d| d.is_finite()) else { return Vec::new() };
    let mut out = vec![(TEM_PIN_DEPTH.to_string(), format!("{d}"))];
    out.extend(p["elev"].as_f64().filter(|e| e.is_finite()).map(|e| (TEM_PIN_ELEV.to_string(), format!("{e}"))));
    out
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
        Edit::Many(all) => {
            let layers = all.iter().filter(|e| matches!(e, Edit::Own(_))).count();
            let n = all.len() - layers;
            let f = format!("open {n} feature{}", if n == 1 { "" } else { "s" });
            match layers {
                0 => f,
                _ if n == 0 => format!("open {layers} layer{}", if layers == 1 { "" } else { "s" }),
                _ => format!("{f} and {layers} layer{}", if layers == 1 { "" } else { "s" }),
            }
        }
        Edit::Named(what, _) => what.clone(),
        Edit::Own(e) => own::describe(e),
    }
}

/// What a set of points measures on a ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Measure {
    /// Along the points in plan (an area: its perimeter).
    pub length: f64,
    /// The same path walked over the ground; `None` where the ground is not known all the way.
    pub surface: Option<f64>,
    /// An area's, in plan; 0 where its outline crosses itself.
    pub area: f64,
    /// Where an area's outline crosses itself: what it encloses is then not one number, and none is given.
    pub crosses: Option<[f64; 2]>,
    /// Ground at the first and the last point.
    pub z0: Option<f64>,
    pub z1: Option<f64>,
    /// Lowest and highest ground along the path.
    pub zmin: Option<f64>,
    pub zmax: Option<f64>,
    /// Some of its points are outside the survey: the ground there is the public terrain's.
    pub outside: bool,
}

/// Feet between samples of the ground along a path (more on a very long one).
const WALK: f64 = 2.0;
const MOST_SAMPLES: usize = 20_000;

/// How long a dimension's ticks are, feet: a twenty-fifth of what it measures, between half a foot and six.
pub fn dim_tick(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).hypot(a[1] - b[1]) / 25.0).clamp(0.5, 6.0)
}

/// What the ground outside the survey is, in a file or on a card.
pub const COUNTRY: &str = "USGS 3DEP outside the survey";

pub fn measure(kind: Kind, pts: &[[f64; 2]], ground: &dyn Surface) -> Measure {
    let mut m = Measure::default();
    let Some(first) = pts.first() else { return m };
    m.z0 = ground.height(first[0], first[1]);
    m.z1 = pts.last().and_then(|p| ground.height(p[0], p[1]));
    m.outside = pts.iter().any(|p| !ground.surveyed(p[0], p[1]));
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
        m.crosses = crate::draft::crosses_itself(pts);
        m.area = if m.crosses.is_none() { a2.abs() * 0.5 } else { 0.0 };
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
/// a `name`, a `tool` (`point`, `distance`, `area`, `fence`, `dimension`,
/// `text`, `redline`) and what each measures, in
/// State Plane feet (`to_lonlat` absent: the file says so with a `crs`) or in
/// longitude and latitude. A feature with a colour of its own says so
/// (`colour`), one in a folder says which (`folder`), and a hidden one is
/// written like any other and says `hidden` — as the current app writes its
/// hidden features to GeoJSON (and leaves them out of a drawing).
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
                    match f.note.as_deref() {
                        Some(Note::Text { text, size_ft }) => {
                            p.insert("tool".into(), json!("text"));
                            p.insert("text".into(), json!(text));
                            p.insert("size_ft".into(), json!(size_ft));
                        }
                        // a photograph leaves as where and when: the picture stays in the session
                        Some(Note::Photo { taken, source, .. }) => {
                            p.insert("tool".into(), json!("photo"));
                            p.insert("placed".into(), json!(source));
                            p.extend(taken.as_ref().map(|t| ("taken".to_string(), json!(t))));
                        }
                        _ => {
                            p.insert("tool".into(), json!("point"));
                        }
                    }
                    p.insert("easting_ft".into(), json!(r2(f.pts[0][0])));
                    p.insert("northing_ft".into(), json!(r2(f.pts[0][1])));
                    p.extend(m.z0.map(|z| ("ground_ft".to_string(), json!(r2(z)))));
                }
                Kind::Line => {
                    p.insert(
                        "tool".into(),
                        json!(match f.note.as_deref() {
                            _ if f.fence.is_some() => "fence",
                            Some(Note::Dim { .. }) => "dimension",
                            Some(Note::Ink) => "redline",
                            _ => "distance",
                        }),
                    );
                    if let Some(Note::Dim { off }) = f.note.as_deref() {
                        p.insert("offset_ft".into(), json!(r2(*off)));
                    }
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
                    if m.crosses.is_some() {
                        p.insert("outline".into(), json!("crosses itself: no one area"));
                    } else {
                        p.insert("area_sqft".into(), json!(r2(m.area)));
                        p.insert("area_acres".into(), json!((m.area / 43_560.0 * 1e4).round() / 1e4));
                    }
                    p.insert("perimeter_ft".into(), json!(r2(m.length)));
                }
            }
            // how it is kept travels: its own colour, its folder, and that it was hidden (it is written all the same)
            p.extend(f.colour.as_ref().map(|c| ("colour".to_string(), json!(c))));
            p.extend(f.folder.as_ref().map(|d| ("folder".to_string(), json!(d))));
            if f.hidden {
                p.insert("hidden".into(), json!(true));
            }
            // what a table said of it travels with it, under the table's own names (never over this app's)
            for (k, v) in &f.attrs {
                if !p.contains_key(k) {
                    p.insert(k.clone(), json!(v));
                }
            }
            p.extend(m.zmin.filter(|_| f.kind != Kind::Point).map(|z| ("ground_lowest_ft".to_string(), json!(r2(z)))));
            p.extend(m.zmax.filter(|_| f.kind != Kind::Point).map(|z| ("ground_highest_ft".to_string(), json!(r2(z)))));
            if m.outside {
                p.insert("ground_from".into(), json!(COUNTRY));
            }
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
        Some(_) => fc["note"] = json!("WGS84 (NAD83(2011) longitude and latitude, from EPSG:6418). Feature measurements in properties are State-Plane-based."),
    }
    serde_json::to_string_pretty(&fc).expect("GeoJSON serialises")
}


/// AutoCAD's colour index nearest a colour (`#rrggbb`): the current app's own
/// table and rule (`js/dxf.js`, `ACI` and `toACI`) — the nine named colours,
/// then twenty-four hues at five strengths, each full and half saturated,
/// then six greys; the nearest by the squares of the differences in red,
/// green and blue, and of two as near, the lower index. None for what is not
/// a colour.
pub fn aci(colour: &str) -> Option<u8> {
    let c = colour_of(colour)?;
    let v = u32::from_str_radix(&c[1..], 16).ok()?;
    let want = [(v >> 16 & 255) as i32, (v >> 8 & 255) as i32, (v & 255) as i32];
    let mut table: Vec<(u8, [i32; 3])> = vec![(1, [255, 0, 0]), (2, [255, 255, 0]), (3, [0, 255, 0]), (4, [0, 255, 255]), (5, [0, 0, 255]), (6, [255, 0, 255]), (7, [255, 255, 255]), (8, [128, 128, 128]), (9, [192, 192, 192])];
    // a hue, a saturation and a value as bytes, rounded as JavaScript rounds (halves up)
    let hsv = |h: f64, s: f64, v: f64| -> [i32; 3] {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let seg = [[c, x, 0.0], [x, c, 0.0], [0.0, c, x], [0.0, x, c], [x, 0.0, c], [c, 0.0, x]][(h / 60.0).floor() as usize % 6];
        seg.map(|u| ((u + m) * 255.0 + 0.5).floor() as i32)
    };
    for h in 0..24u32 {
        for (k, val) in [255.0, 165.0, 127.0, 76.0, 38.0].into_iter().enumerate() {
            let idx = (10 + h * 10 + k as u32 * 2) as u8;
            table.push((idx, hsv(h as f64 * 15.0, 1.0, val / 255.0)));
            table.push((idx + 1, hsv(h as f64 * 15.0, 0.5, val / 255.0)));
        }
    }
    table.extend([51, 91, 132, 173, 214, 255].into_iter().enumerate().map(|(g, v)| (250 + g as u8, [v, v, v])));
    // (in the order of the index: the first of two as near is the lower)
    table.iter().min_by_key(|(i, c)| ((c[0] - want[0]).pow(2) + (c[1] - want[1]).pow(2) + (c[2] - want[2]).pow(2), *i)).map(|t| t.0)
}

/// The layers of a drawing exchange file, and each one's colour (AutoCAD's index).
const DXF_LAYERS: [(&str, u8); 11] =
    [("SBMM-DISTANCE", 2), ("SBMM-AREA", 2), ("SBMM-SPOT", 2), ("SBMM-FLOW", 4), ("WATER-PONDS", 5), ("WATER-PIPES", 8), ("FENCE", 6), ("FENCE-SWATH", 8), ("SBMM-DIM", 3), ("SBMM-TEXT", 7), ("REDLINE", 1)];

/// The features as a drawing: ASCII DXF, release 12 (the flavour everything
/// reads), in raw State Plane feet — what a drafter opens beside the survey.
/// A distance is an open polyline, an area a closed one, a point a point with
/// its name; a raindrop's run is a polyline a stretch of ground on `SBMM-FLOW`,
/// with its ponds closed on `WATER-PONDS` and its pipes on `WATER-PIPES`. A
/// dimension is its lines and its length written at its middle on `SBMM-DIM`,
/// words are a text at their own height on `SBMM-TEXT`, and a stroke drawn by
/// hand is a polyline on `REDLINE` (one layer, so the redlines can be frozen
/// together). Only the layers that are used are declared. A hidden feature is
/// left out, as the current app leaves one out of a drawing; a feature with a
/// colour of its own carries it on each of its entities (group 62: the index
/// of AutoCAD's nearest to it, `aci`), and the rest are BYLAYER as before.
/// Empty when there is nothing to write.
pub fn dxf(features: &[Feature]) -> String {
    let features: Vec<&Feature> = features.iter().filter(|f| !f.hidden).collect();
    if features.is_empty() {
        return String::new();
    }
    let n = |v: f64| format!("{v:.6}");
    let mut ent: Vec<String> = Vec::new();
    let mut used = [false; DXF_LAYERS.len()];
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    // (an entity's own colour goes after its layer, when it has one)
    let own = |ent: &mut Vec<String>, colour: Option<u8>| ent.extend(colour.into_iter().flat_map(|c| ["62".to_string(), c.to_string()]));
    let mut poly = |ent: &mut Vec<String>, layer: usize, pts: &[[f64; 2]], closed: bool, colour: Option<u8>| {
        if pts.len() < 2 {
            return;
        }
        used[layer] = true;
        let l = DXF_LAYERS[layer].0;
        ent.extend(["0", "POLYLINE", "8", l].map(String::from));
        own(ent, colour);
        ent.extend(["66", "1", "70", if closed { "1" } else { "0" }, "10", "0.0", "20", "0.0", "30", "0.0"].map(String::from));
        for p in pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            ent.extend(["0".into(), "VERTEX".into(), "8".into(), l.into(), "10".into(), n(p[0]), "20".into(), n(p[1]), "30".into(), "0.0".into()]);
        }
        ent.extend(["0", "SEQEND", "8", l].map(String::from));
    };
    // a text: (layer, where, the words, how tall, at what angle, its own colour)
    let mut words: Vec<(usize, [f64; 2], String, f64, f64, Option<u8>)> = Vec::new();
    let mut names: Vec<(usize, [f64; 2], String, Option<u8>)> = Vec::new();
    for f in features {
        let c = f.colour.as_deref().and_then(aci);
        match f.note.as_deref() {
            Some(Note::Dim { off }) if f.pts.len() >= 2 => {
                let (a, b) = (f.pts[0], f.pts[1]);
                let tick = dim_tick(a, b);
                for part in crate::draft::dimension(a, b, *off, tick) {
                    poly(&mut ent, 8, &part, false, c);
                }
                // its length over the middle of its line, written along it and never upside down
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                if len > 0.0 {
                    let (nx, ny) = (dy / len, -dx / len);
                    let mut ang = dy.atan2(dx).to_degrees();
                    if !(-90.0..=90.0).contains(&ang) {
                        ang += if ang > 0.0 { -180.0 } else { 180.0 };
                    }
                    let h = (tick * 1.6).max(1.0);
                    let lift = if (-90.0..=90.0).contains(&dy.atan2(dx).to_degrees()) { -1.0 } else { 1.0 };
                    let at = [(a[0] + b[0]) / 2.0 + nx * off + lift * nx * h * 0.4, (a[1] + b[1]) / 2.0 + ny * off + lift * ny * h * 0.4];
                    words.push((8, at, length_text(len), h, ang, c));
                }
                continue;
            }
            Some(Note::Text { text, size_ft }) => {
                words.push((9, f.pts[0], text.clone(), size_ft.max(0.1), 0.0, c));
                continue;
            }
            Some(Note::Ink) => {
                poly(&mut ent, 10, &f.pts, false, c);
                continue;
            }
            _ => {}
        }
        let layer = match (f.kind, &f.flow) {
            _ if f.fence.is_some() => 6,
            (_, Some(_)) => 3,
            (Kind::Line, _) => 0,
            (Kind::Area, _) => 1,
            (Kind::Point, _) => 2,
        };
        names.push((layer, f.pts[0], f.name.clone(), c));
        match (f.kind, &f.flow) {
            // a fence: its line, and the ground it takes its borings from
            _ if f.fence.is_some() => {
                poly(&mut ent, 6, &f.pts, false, c);
                // (the swath, the ponds and the pipes are worked out from it, on layers of their own: BYLAYER)
                if let Some(band) = f.fence.as_ref().and_then(|x| x.band(&f.pts)) {
                    poly(&mut ent, 7, &band, true, None);
                }
            }
            (_, Some(flow)) => {
                for s in flow.stretches(&f.pts) {
                    poly(&mut ent, 3, s, false, c);
                }
                for p in &flow.ponds {
                    for r in &p.rings {
                        poly(&mut ent, 4, r, true, None);
                    }
                }
                for g in &flow.legs {
                    poly(&mut ent, 5, &g.pts, false, None);
                }
            }
            (Kind::Line, _) => poly(&mut ent, 0, &f.pts, false, c),
            (Kind::Area, _) => poly(&mut ent, 1, &f.pts, true, c),
            (Kind::Point, _) => {}
        }
    }
    for (layer, at, name, colour) in names {
        used[layer] = true;
        lo = [lo[0].min(at[0]), lo[1].min(at[1])];
        hi = [hi[0].max(at[0]), hi[1].max(at[1])];
        let l = DXF_LAYERS[layer].0;
        if layer == 2 {
            ent.extend(["0".into(), "POINT".into(), "8".into(), l.into()]);
            own(&mut ent, colour);
            ent.extend(["10".into(), n(at[0]), "20".into(), n(at[1]), "30".into(), "0.0".into()]);
        }
        // its name beside its first point, six feet tall; a line break has no place in a DXF string
        let text: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        ent.extend(["0".into(), "TEXT".into(), "8".into(), l.into()]);
        own(&mut ent, colour);
        ent.extend(["10".into(), n(at[0] + 3.0), "20".into(), n(at[1] + 3.0), "30".into(), "0.0".into(), "40".into(), n(6.0), "1".into(), text, "50".into(), n(0.0)]);
    }
    for (layer, at, text, h, ang, colour) in words {
        used[layer] = true;
        lo = [lo[0].min(at[0]), lo[1].min(at[1])];
        hi = [hi[0].max(at[0]), hi[1].max(at[1])];
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        ent.extend(["0".into(), "TEXT".into(), "8".into(), DXF_LAYERS[layer].0.into()]);
        own(&mut ent, colour);
        ent.extend(["10".into(), n(at[0]), "20".into(), n(at[1]), "30".into(), "0.0".into(), "40".into(), n(h), "1".into(), text, "50".into(), n(ang)]);
    }
    let layers: Vec<(String, u8)> = DXF_LAYERS.iter().zip(&used).filter(|l| *l.1).map(|l| (l.0 .0.to_string(), l.0 .1)).collect();
    dxf_document(&layers, lo, hi, ent)
}

/// A release-12 drawing round its entities (group-code lines, as `dxf` makes
/// them): the header with its extent, the one line type, the layers named
/// with their colours (AutoCAD's index), the entities. The one envelope every
/// drawing this app writes is put in.
pub fn dxf_document(layers: &[(String, u8)], lo: [f64; 2], hi: [f64; 2], mut ent: Vec<String>) -> String {
    let n = |v: f64| format!("{v:.6}");
    let mut o: Vec<String> = Vec::new();
    o.extend(["0", "SECTION", "2", "HEADER", "9", "$ACADVER", "1", "AC1009"].map(String::from));
    o.extend(["9".into(), "$EXTMIN".into(), "10".into(), n(lo[0]), "20".into(), n(lo[1]), "30".into(), n(0.0)]);
    o.extend(["9".into(), "$EXTMAX".into(), "10".into(), n(hi[0]), "20".into(), n(hi[1]), "30".into(), n(0.0)]);
    o.extend(["9", "$LUNITS", "70", "2", "0", "ENDSEC"].map(String::from));
    o.extend(["0", "SECTION", "2", "TABLES", "0", "TABLE", "2", "LTYPE", "70", "1", "0", "LTYPE", "2", "CONTINUOUS", "70", "0", "3", "Solid line", "72", "65", "73", "0", "40", "0.0", "0", "ENDTAB"].map(String::from));
    o.extend(["0".into(), "TABLE".into(), "2".into(), "LAYER".into(), "70".into(), layers.len().to_string()]);
    for (name, colour) in layers {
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
    let mut out = String::from("name,kind,easting_ft,northing_ft,length_ft,surface_length_ft,area_sqft,area_acres,ground_start_ft,ground_end_ft,ground_lowest_ft,ground_highest_ft,ground_from\n");
    let n = |v: Option<f64>, dp: usize| v.map_or(String::new(), |v| format!("{v:.dp$}"));
    for f in features {
        let m = measure(f.kind, &f.pts, ground);
        let name = if f.name.contains([',', '"', '\n']) { format!("\"{}\"", f.name.replace('"', "\"\"")) } else { f.name.clone() };
        let (kind, len, area) = match f.kind {
            Kind::Point if matches!(f.note.as_deref(), Some(Note::Text { .. })) => ("text", None, None),
            Kind::Point if matches!(f.note.as_deref(), Some(Note::Photo { .. })) => ("photo", None, None),
            Kind::Point => ("point", None, None),
            Kind::Line if f.fence.is_some() => ("fence", Some(m.length), None),
            Kind::Line if matches!(f.note.as_deref(), Some(Note::Dim { .. })) => ("dimension", Some(m.length), None),
            Kind::Line if f.note.as_deref() == Some(&Note::Ink) => ("redline", Some(m.length), None),
            Kind::Line => ("distance", Some(m.length), None),
            Kind::Area => ("area", Some(m.length), Some(m.area).filter(|_| m.crosses.is_none())),
        };
        out += &format!(
            "{name},{kind},{:.2},{:.2},{},{},{},{},{},{},{},{},{}\n",
            f.pts[0][0], f.pts[0][1], n(len, 2), n(m.surface.filter(|_| f.kind == Kind::Line), 2), n(area, 1), n(area.map(|a| a / 43_560.0), 4), n(m.z0, 2), n(m.z1.filter(|_| f.kind == Kind::Line), 2), n(m.zmin, 2), n(m.zmax, 2), if m.outside { COUNTRY } else if m.z0.is_some() || m.zmin.is_some() { "site lidar" } else { "" }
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
    fn areas_worked_out_together_are_one_edit_and_keep_what_was_found() {
        let mut s = Store::default();
        let before = s.add(Kind::Point, "", &[at(5.0, 5.0)]).unwrap();
        let sq = |x: f64| vec![at(x, 0.0), at(x + 10.0, 0.0), at(x + 10.0, 10.0), at(x, 10.0)];
        let attrs = |a: &str| vec![("area_ft2".to_string(), a.to_string()), ("canopy_max_ft".to_string(), "72.3".to_string())];
        let items = vec![
            ("Stand 1".to_string(), sq(0.0), attrs("136260")),
            ("Stand 2".to_string(), sq(20.0), attrs("21834")),
            // not an area: left out, and not counted
            ("Stand 3".to_string(), vec![at(0.0, 0.0), at(1.0, 1.0)], attrs("1")),
            ("Stand 4".to_string(), vec![at(0.0, 0.0), at(f64::NAN, 1.0), at(2.0, 0.0)], attrs("1")),
        ];
        assert_eq!(s.add_areas(items, "canopy stands"), 2);
        let f = s.features();
        assert_eq!(f.len(), 3);
        assert_eq!((f[1].kind, f[1].name.as_str(), f[2].name.as_str()), (Kind::Area, "Stand 1", "Stand 2"));
        assert_eq!(f[2].attrs, attrs("21834"));
        // they travel in a session, what was found of them with them
        let mut back = Store::default();
        assert_eq!(back.open(&s.session()).unwrap().took, 3);
        assert_eq!(back.features()[1].attrs, attrs("136260"));
        let mut again = Store::default();
        again.load(&s.to_json()).unwrap();
        assert_eq!(again.features()[2].attrs, attrs("21834"));
        // one undo takes them all back, and one redo brings them all
        assert_eq!(s.undo().as_deref(), Some("add 2 canopy stands"));
        assert_eq!(s.features().iter().map(|f| f.id).collect::<Vec<_>>(), vec![before]);
        assert_eq!(s.redo().as_deref(), Some("add 2 canopy stands"));
        assert_eq!(s.features().len(), 3);
        // none to add is no edit
        assert_eq!(s.add_areas(Vec::new(), "canopy stands"), 0);
        assert_eq!(s.undo().as_deref(), Some("add 2 canopy stands"));
    }

    #[test]
    fn several_removed_at_once_are_one_edit_and_come_back_in_place() {
        let mut s = Store::default();
        let ids: Vec<u64> = (0..4).map(|k| s.add(Kind::Line, "", &[at(k as f64, 0.0), at(k as f64 + 1.0, 0.0)]).unwrap()).collect();
        let order = |s: &Store| s.features().iter().map(|f| f.id).collect::<Vec<_>>();
        // the first and the third, and one that is not here
        assert_eq!(s.remove_many(&[ids[0], ids[2], 999], "water routes"), 2);
        assert_eq!(order(&s), vec![ids[1], ids[3]]);
        assert_eq!(s.undo().as_deref(), Some("delete 2 water routes"));
        assert_eq!(order(&s), ids, "back where they were");
        assert_eq!(s.redo().as_deref(), Some("delete 2 water routes"));
        assert_eq!(order(&s), vec![ids[1], ids[3]]);
        // none to remove is no edit
        assert_eq!(s.remove_many(&[999], "water routes"), 0);
        assert_eq!(s.undo().as_deref(), Some("delete 2 water routes"));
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
            {{"name":"D","type":"photo","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"T","type":"surface","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"T2","type":"surface","pts":[[{x},{y}]],"props":{{}}}},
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
        assert_eq!((o.took, o.left.clone()), (4, vec![("photo without its picture".to_string(), 1), ("surface".to_string(), 2), ("without points".to_string(), 1)]));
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
    fn what_a_point_carries_is_kept_when_a_session_is_opened() {
        // a point of this app's own with attributes (a TEM pin), through a session file and back
        let mut s = Store::default();
        let pin = format!(r#"[{{"id":0,"kind":"point","name":"TEM P1","pts":[[{},{}]],"attrs":[["{TEM_PIN_DEPTH}","30"],["{TEM_PIN_ELEV}","1301.5"]]}}]"#, O[0], O[1]);
        assert_eq!(s.open(&pin).unwrap().took, 1);
        let want = vec![(TEM_PIN_DEPTH.to_string(), "30".to_string()), (TEM_PIN_ELEV.to_string(), "1301.5".to_string())];
        assert_eq!(s.features()[0].attrs, want);
        let mut t = Store::default();
        t.open(&s.session()).unwrap();
        assert_eq!(t.features()[0].attrs, want, "a session round trip keeps them");
        // and one undo takes the pin away
        assert!(s.undo().is_some() && s.features().is_empty());
        // the current app's pin: a spot whose provenance says it was read off the TEM model, and at what depth
        let v1 = format!(
            r#"{{"app":"SBMM Site Explorer","version":8,"features":[
            {{"name":"TEM P2","type":"spot","pts":[[{x},{y}]],"props":{{"provenance":{{"source":"tem","depth":42.5,"elev":1288.25}}}}}},
            {{"name":"Spot","type":"spot","pts":[[{x},{y}]],"props":{{"provenance":{{"source":"sheet"}}}}}}]}}"#,
            x = O[0],
            y = O[1]
        );
        let mut u = Store::default();
        assert_eq!(u.open(&v1).unwrap().took, 2);
        assert_eq!(u.features()[0].attrs, vec![(TEM_PIN_DEPTH.to_string(), "42.5".to_string()), (TEM_PIN_ELEV.to_string(), "1288.25".to_string())]);
        assert!(u.features()[1].attrs.is_empty());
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

    #[test]
    fn drafting_is_kept_drawn_and_written_as_what_it_is() {
        let mut s = Store::default();
        let d = s.add_note("", &[at(0.0, 0.0), at(100.0, 0.0)], Note::Dim { off: -12.0 }).unwrap();
        let t = s.add_note("", &[at(50.0, 50.0)], Note::Text { text: " Haul road ".into(), size_ft: 8.0 }).unwrap();
        let r = s.add_note("", &[at(0.0, 0.0), at(3.0, 4.0), at(9.0, 2.0)], Note::Ink).unwrap();
        assert_eq!(s.features().iter().map(|f| (f.kind, f.name.as_str())).collect::<Vec<_>>(), [(Kind::Line, "Dim 1"), (Kind::Point, "Haul road"), (Kind::Line, "Redline 1")]);
        // nothing is made of nothing
        assert!(s.add_note("", &[at(0.0, 0.0)], Note::Dim { off: 0.0 }).is_none());
        assert!(s.add_note("", &[at(0.0, 0.0), at(0.0, 0.0)], Note::Ink).is_none());
        assert!(s.add_note("", &[at(0.0, 0.0)], Note::Text { text: "  ".into(), size_ft: 8.0 }).is_none());
        assert!(s.add_note("", &[at(0.0, 0.0), at(1.0, f64::NAN)], Note::Ink).is_none());

        // a place in the layer a feature; a dimension is five runs, words a point, a stroke one run
        let l = s.layer(|f| f.name.clone());
        assert_eq!(l.features.len(), 3);
        assert_eq!(l.features.iter().map(|f| f.class).collect::<Vec<_>>(), [5, 6, 7]);
        assert_eq!(l.features[0].parts, 5);

        // the stand-off and the words change, each one edit; a dimension is not given words
        assert!(s.set_note(d, Note::Dim { off: 20.0 }) && !s.set_note(d, Note::Dim { off: 20.0 }) && !s.set_note(d, Note::Ink));
        assert!(!s.set_note(d, Note::Text { text: "x".into(), size_ft: 8.0 }));
        assert!(s.set_note(t, Note::Text { text: "Haul road (gravel)".into(), size_ft: 8.0 }));
        assert_eq!(s.get(t).unwrap().name, "Haul road (gravel)", "the name follows the words while it is the words");
        assert!(s.rename(t, "Label") && s.set_note(t, Note::Text { text: "Gate".into(), size_ft: 8.0 }));
        assert_eq!(s.get(t).unwrap().name, "Label", "and stops once it has been named");
        assert_eq!(s.undo().as_deref(), Some("edit Label"));

        // a session holds it and reads it back the same
        let back = {
            let mut b = Store::default();
            b.load(&s.to_json()).unwrap();
            b
        };
        assert_eq!(back.features(), s.features());
        // a measurement's own JSON says nothing of notes
        let mut plain = Store::default();
        plain.add(Kind::Line, "", &[at(0.0, 0.0), at(1.0, 0.0)]).unwrap();
        assert!(!plain.to_json().contains("note"));

        // out of the app: each on a layer of its own, the dimension with its length, the words as words
        let g: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Ramp, None)).unwrap();
        let tools: Vec<&str> = g["features"].as_array().unwrap().iter().map(|f| f["properties"]["tool"].as_str().unwrap()).collect();
        assert_eq!(tools, ["dimension", "text", "redline"]);
        assert_eq!((g["features"][0]["properties"]["offset_ft"].as_f64(), g["features"][1]["properties"]["text"].as_str()), (Some(20.0), Some("Haul road (gravel)")));
        let x = dxf(s.features());
        for layer in ["SBMM-DIM", "SBMM-TEXT", "REDLINE"] {
            assert!(x.contains(&format!("\r\n2\r\n{layer}\r\n")), "{layer} is declared");
        }
        assert!(x.contains("\r\n1\r\n100.0 ft\r\n") && x.contains("\r\n1\r\nHaul road (gravel)\r\n") && !x.contains("Redline 1"), "a length, the words, and no name on a stroke");
        assert!(!x.contains("SBMM-DISTANCE") && !x.contains("SBMM-SPOT"));
        let c = csv(s.features(), &Ramp);
        assert_eq!(c.lines().skip(1).map(|l| l.split(',').nth(1).unwrap()).collect::<Vec<_>>(), ["dimension", "text", "redline"]);
        let _ = r;
    }

    #[test]
    fn a_feature_is_moved_copied_taken_apart_and_joined_as_one_edit_each() {
        let mut s = Store::default();
        let a = s.add(Kind::Area, "", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]).unwrap();
        // moved: every point, one edit; a move by nothing is no edit
        assert!(s.transform(a, |p| [p[0] + 5.0, p[1] - 2.0]) && !s.transform(a, |p| p) && !s.transform(a, |p| [p[0] / 0.0, p[1]]));
        assert_eq!(s.get(a).unwrap().pts[2], at(15.0, 8.0));
        assert_eq!(s.undo().as_deref(), Some("edit Area 1"));
        assert_eq!(s.get(a).unwrap().pts[2], at(10.0, 10.0));
        // a raindrop's run stays where the water went
        let run = s.add_flow("", &[at(0.0, 0.0), at(5.0, 5.0)], Flow::default()).unwrap();
        assert!(!s.transform(run, |p| [p[0] + 1.0, p[1]]));
        // a copy is the same kind of thing, named for what made it; a run's copy is a line
        let m = s.copy_as(a, &[at(0.0, 0.0), at(-10.0, 0.0), at(-10.0, 10.0), at(0.0, 10.0)], "mirrored").unwrap();
        assert_eq!((s.get(m).unwrap().kind, s.get(m).unwrap().name.as_str()), (Kind::Area, "Area 1 · mirrored"));
        let rc = s.copy_as(run, &[at(1.0, 0.0), at(6.0, 5.0)], "copy").unwrap();
        assert!(s.get(rc).unwrap().flow.is_none());
        assert!(s.copy_as(a, &[at(0.0, 0.0), at(1.0, 0.0)], "copy").is_none(), "too few points for an area");
        assert!(s.remove(run) && s.remove(rc) && s.remove(m));

        // taken apart: four edges in the area's place, and back in one step
        let before = s.features().to_vec();
        assert_eq!(s.explode(a), 4);
        assert_eq!(s.features().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Area 1 · 1", "Area 1 · 2", "Area 1 · 3", "Area 1 · 4"]);
        assert!(s.features().iter().all(|f| f.kind == Kind::Line && f.pts.len() == 2));
        assert_eq!(s.undo().as_deref(), Some("explode Area 1"));
        assert_eq!(s.features(), &before[..]);
        assert_eq!(s.redo().as_deref(), Some("explode Area 1"));
        // a point, a single segment and a dimension have no edges to take apart
        let p = s.add(Kind::Point, "", &[at(0.0, 0.0)]).unwrap();
        let d = s.add_note("", &[at(0.0, -5.0), at(10.0, -5.0)], Note::Dim { off: 2.0 }).unwrap();
        let first = s.features()[0].id;
        assert_eq!((s.explode(p), s.explode(d), s.explode(first)), (0, 0, 0));

        // joined: the four edges, from any one of them, are one line again; the dimension is left out
        let third = s.features()[2].id;
        let n_before = s.features().len();
        assert_eq!(s.join(third, 0.01), 4);
        assert_eq!(s.features().len(), n_before - 3);
        let j = s.get(third).unwrap();
        assert_eq!((j.name.as_str(), j.pts.len()), ("Area 1 · 3", 5));
        assert_eq!(j.pts.first(), j.pts.last(), "the ring's edges close on themselves");
        assert!(s.get(d).is_some() && s.get(p).is_some());
        assert_eq!(s.join(third, 0.01), 1, "nothing left to meet it");
        assert_eq!(s.undo().as_deref(), Some("join 4 lines into Area 1 · 3"));
        assert_eq!(s.features().len(), n_before);
        assert_eq!(s.features().iter().take(4).map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Area 1 · 1", "Area 1 · 2", "Area 1 · 3", "Area 1 · 4"]);
        assert_eq!(s.join(d, 0.01), 0, "a dimension is not a line to join");
    }

    #[test]
    fn the_current_apps_dimensions_words_and_redlines_open_as_themselves() {
        let file = serde_json::json!({ "app": "SBMM Site Explorer", "version": 8, "features": [
            { "type": "dim", "name": "Dim 4", "pts": [[6371000.0, 2129000.0], [6371100.0, 2129000.0]], "props": { "off": 15.0, "length_ft": 100.0 } },
            { "type": "text", "name": "", "pts": [[6371050.0, 2129050.0]], "props": { "text": "Stockpile A", "size_ft": 12.0 } },
            { "type": "ink", "name": "Redline 2", "pts": [[6371000.0, 2129000.0], [6371003.0, 2129004.0], [6371009.0, 2129002.0]], "props": { "w": [1, 2, 1] } },
            { "type": "text", "name": "old", "pts": [[6371050.0, 2129060.0]], "props": {} },
            { "type": "section", "name": "A-A", "pts": [[6371000.0, 2129000.0], [6371100.0, 2129000.0]], "props": { "interval": 25 } },
            { "type": "surface", "name": "Bench", "pts": [[6371000.0, 2129000.0], [6371100.0, 2129000.0], [6371100.0, 2129100.0]], "props": { "kind": "plane", "padZ": 1382.5, "ratio": 2, "gradePct": 2, "gradeDirDeg": 90 } },
            { "type": "surface", "name": "As it is", "pts": [[6371000.0, 2129000.0], [6371100.0, 2129000.0], [6371100.0, 2129100.0]], "props": { "kind": "existing" } },
            { "type": "photo", "name": "IMG_1", "pts": [[6371000.0, 2129000.0]] },
            { "type": "photo", "name": "", "pts": [[6371020.0, 2129010.0]], "props": { "thumb": "data:image/jpeg;base64,/9j/AA==", "taken": "2026-08-14 09:41:07", "source": "exif", "note": "" } },
            { "type": "gizmo", "name": "?", "pts": [[6371000.0, 2129000.0]] },
        ] });
        let mut s = Store::default();
        let got = s.open(&file.to_string()).unwrap();
        assert_eq!((got.took, got.left.clone()), (8, vec![("photo without its picture".to_string(), 1), ("gizmo".to_string(), 1)]));
        {
            let ph = &s.features()[7];
            assert_eq!((ph.kind, ph.name.as_str()), (Kind::Point, "Photo 1"));
            assert_eq!(ph.note.as_deref(), Some(&Note::Photo { img: "data:image/jpeg;base64,/9j/AA==".into(), taken: Some("2026-08-14 09:41:07".into()), source: "exif".into() }));
            // it leaves as where and when, without its picture; and is a point in a drawing
            let g: serde_json::Value = serde_json::from_str(&geojson(&s.features()[7..], &Ramp, None)).unwrap();
            let p = &g["features"][0]["properties"];
            assert_eq!((p["tool"].as_str(), p["placed"].as_str(), p["taken"].as_str(), p.get("img")), (Some("photo"), Some("exif"), Some("2026-08-14 09:41:07"), None));
            assert!(csv(&s.features()[7..], &Ramp).lines().nth(1).unwrap().starts_with("Photo 1,photo,"));
            assert!(s.layer(|f| f.name.clone()).features[7].class == 8);
        }
        // a photograph is added at a place with its picture, and not without one
        assert!(s.add_note("", &[at(1.0, 1.0)], Note::Photo { img: "data:image/jpeg;base64,AAAA".into(), taken: None, source: "tap".into() }).is_some());
        assert!(s.add_note("", &[at(1.0, 1.0)], Note::Photo { img: "http://elsewhere/x.jpg".into(), taken: None, source: "tap".into() }).is_none());
        assert_eq!(s.undo().as_deref(), Some("add Photo 2"));
        {
            let f = s.features();
            assert_eq!((f[4].kind, f[4].note.as_deref()), (Kind::Line, Some(&Note::Sections { interval: 25.0, width: 200.0, against: None })));
            assert_eq!((f[5].kind, f[5].note.as_deref()), (Kind::Area, Some(&Note::Pad { z: 1382.5, ratio: 2.0, grade_pct: 2.0, grade_dir: 180.0 })), "2 % up towards the north there is 2 % down to the south here");
            assert_eq!([fall_of_v1(2.0, 0.0), fall_of_v1(3.5, 120.0), fall_of_v1(-1.0, 0.0), fall_of_v1(0.0, 45.0)], [(2.0, 270.0), (3.5, 150.0), (1.0, 90.0), (0.0, 0.0)]);
            // (the pad under it, not the words: both put the same height at the same place)
            for (pct, dir) in [(2.0, 0.0), (3.5, 120.0), (-1.0, 300.0)] {
                let (p, b) = fall_of_v1(pct, dir);
                let (x, y): (f64, f64) = (37.0, -12.0);
                let there = (x * f64::to_radians(dir).cos() + y * f64::to_radians(dir).sin()) * pct;
                let here = -(x * f64::to_radians(b).sin() + y * f64::to_radians(b).cos()) * p;
                assert!((there - here).abs() < 1e-9, "{pct} % towards {dir}: {there} against {here}");
            }
            assert_eq!((f[6].kind, f[6].note.as_deref()), (Kind::Area, None));
        }
        // a plan is set on a plain feature, changed, and taken away, each one edit; drafting has none
        let (line, bench) = (s.features()[4].id, s.features()[5].id);
        assert!(s.set_plan(bench, Some(Note::Pad { z: 1390.0, ratio: 3.0, grade_pct: 0.0, grade_dir: 0.0 })) && !s.set_plan(bench, Some(Note::Sections { interval: 50.0, width: 200.0, against: None })));
        assert!(!s.set_plan(bench, Some(Note::Pad { z: 1390.0, ratio: 0.0, grade_pct: 0.0, grade_dir: 0.0 })));
        assert!(s.set_plan(line, None) && !s.set_plan(line, None) && !s.set_plan(s.features()[0].id, Some(Note::Sections { interval: 50.0, width: 200.0, against: None })));
        assert_eq!(s.undo().as_deref(), Some("edit A-A"));
        let f = s.features();
        assert_eq!(f[0].note.as_deref(), Some(&Note::Dim { off: 15.0 }));
        assert_eq!((f[1].name.as_str(), f[1].note.as_deref()), ("Stockpile A", Some(&Note::Text { text: "Stockpile A".into(), size_ft: 12.0 })));
        assert_eq!((f[2].kind, f[2].note.as_deref()), (Kind::Line, Some(&Note::Ink)));
        assert_eq!(f[3].note.as_deref(), Some(&Note::Text { text: "old".into(), size_ft: TEXT_FT }));
    }

    #[test]
    fn sections_keep_the_pad_they_are_against_when_it_is_given_another_id() {
        let ring = "[[6371300,2129000],[6371500,2129000],[6371500,2129200],[6371300,2129200]]";
        let mut s = Store::default();
        // the current app's session: a pad, sections against it, and sections against a surface that is not in the file
        s.add(Kind::Point, "here before", &[[6371000.0, 2129000.0]]);
        let o = s.open(&format!(r#"{{"version":8,"features":[
            {{"id":"f1","type":"sections","name":"A-A","pts":[[6371300,2129100],[6371500,2129100]],"props":{{"interval":25,"width":100,"designId":"f7"}}}},
            {{"id":"f7","type":"surface","name":"Bench","pts":{ring},"props":{{"kind":"pad","padZ":1390,"ratio":3}}}},
            {{"id":"f8","type":"sections","name":"B-B","pts":[[6371300,2129150],[6371500,2129150]],"props":{{"designId":"f99"}}}}]}}"#)).unwrap();
        assert_eq!((o.took, o.left.len()), (3, 0), "{:?}", o.left);
        let bench = s.features()[2].id;
        assert_eq!(s.features()[1].note.as_deref(), Some(&Note::Sections { interval: 25.0, width: 100.0, against: Some(format!("pad:{bench}")) }));
        assert_eq!(s.features()[3].note.as_deref(), Some(&Note::Sections { interval: 50.0, width: 200.0, against: None }));
        // this app's own session, opened beside what is here: the same; undone and done again, the same
        let file = s.session();
        s.open(&file).unwrap();
        let again = s.features()[6].id;
        assert!(again != bench && matches!(s.features()[6].note.as_deref(), Some(Note::Pad { .. })));
        assert_eq!(s.features()[5].note.as_deref(), Some(&Note::Sections { interval: 25.0, width: 100.0, against: Some(format!("pad:{again}")) }));
        s.undo();
        s.redo();
        assert_eq!(s.features()[5].note.as_deref(), Some(&Note::Sections { interval: 25.0, width: 100.0, against: Some(format!("pad:{again}")) }));
        // one kept before sections said what they are against reads as it always did, and says no more than it did
        let old: Note = serde_json::from_str(r#"{"is":"sections","interval":50.0,"width":200.0}"#).unwrap();
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"is":"sections","interval":50.0,"width":200.0}"#);
        // a surface of the pack is named by its own id and is left as it is
        let line = s.features()[1].id;
        assert!(s.set_plan(line, Some(Note::Sections { interval: 25.0, width: 100.0, against: Some("ea:eg_ea".into()) })));
        s.open(&s.session()).unwrap();
        assert!(s.features().iter().filter(|f| matches!(f.note.as_deref(), Some(Note::Sections { against: Some(a), .. }) if a == "ea:eg_ea")).count() == 2);
    }

    #[test]
    fn a_drawing_this_app_wrote_comes_back_as_what_it_was() {
        let mut s = Store::default();
        s.add(Kind::Line, "", &[at(0.0, 0.0), at(100.0, 0.0), at(100.0, 50.0)]).unwrap();
        s.add(Kind::Area, "", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]).unwrap();
        s.add(Kind::Point, "MW-1", &[at(5.0, 5.0)]).unwrap();
        s.add_note("", &[at(50.0, 50.0)], Note::Text { text: "Haul road".into(), size_ft: 8.0 }).unwrap();
        s.add_note("", &[at(0.0, 0.0), at(3.0, 4.0), at(9.0, 2.0)], Note::Ink).unwrap();
        let file = dxf(s.features());
        let mut back = Store::default();
        let o = back.open_dxf(&file, "site.dxf").unwrap();
        let f = back.features();
        let got: Vec<(Kind, usize, Option<&Note>)> = f.iter().map(|f| (f.kind, f.pts.len(), f.note.as_deref())).collect();
        // the line, the area and the stroke as themselves; the point; and every written name as words where it was written
        assert!(got.contains(&(Kind::Line, 3, None)) && got.contains(&(Kind::Area, 4, None)) && got.contains(&(Kind::Line, 3, Some(&Note::Ink))), "{got:?}");
        assert!(f.iter().any(|f| f.kind == Kind::Point && f.note.is_none() && f.pts[0] == at(5.0, 5.0)));
        assert!(f.iter().any(|f| matches!(f.note.as_deref(), Some(Note::Text { text, size_ft }) if text == "Haul road" && *size_ft == 8.0)));
        assert_eq!(o.took, f.len());
        assert!(f.iter().filter(|f| f.kind != Kind::Point).all(|f| f.name.starts_with("site ")), "{:?}", f.iter().map(|f| &f.name).collect::<Vec<_>>());
        assert_eq!(back.undo().as_deref(), Some(format!("open {} features", o.took).as_str()));
        assert!(back.features().is_empty());
        // a drawing in some other coordinates is refused in the reader's words, and nothing is taken
        let local = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n10\n0\nENDSEC\n0\nEOF\n";
        assert!(back.open_dxf(local, "local.dxf").is_err() && back.features().is_empty());
        assert_eq!(back.open_dxf("", "empty.dxf").unwrap_err(), crate::dxfin::NOTHING_READ);
    }

    #[test]
    fn a_table_of_points_is_opened_as_points_with_their_rows() {
        let mut s = Store::default();
        let csv = "Location,Easting,Northing,Hg (mg/kg),Note\nMW-1,6371000.004,2129000,12.5,\"by the gate, north\"\nMW-2,6371100,2129050,,\nbad,,,3,\n";
        let o = s.open_csv(csv, "wells 2026.csv").unwrap();
        assert_eq!((o.took, o.left.clone()), (2, vec![("rows without coordinates".to_string(), 1)]));
        let f = s.features();
        assert_eq!((f[0].kind, f[0].name.as_str(), f[0].pts[0]), (Kind::Point, "MW-1", [6371000.0, 2129000.0]));
        assert_eq!(f[0].attrs, vec![("Hg (mg/kg)".to_string(), "12.5".to_string()), ("Note".to_string(), "by the gate, north".to_string())]);
        assert!(f[1].attrs.is_empty(), "an empty cell is no attribute: {:?}", f[1].attrs);
        // they travel: in the session, and in the GeoJSON under the table's own names
        let mut back = Store::default();
        back.load(&s.to_json()).unwrap();
        assert_eq!(back.features(), s.features());
        let g: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Ramp, None)).unwrap();
        assert_eq!((g["features"][0]["properties"]["Hg (mg/kg)"].as_str(), g["features"][0]["properties"]["tool"].as_str()), (Some("12.5"), Some("point")));
        assert_eq!(s.undo().as_deref(), Some("open 2 features"));
        // latitude and longitude are told by their size and projected onto the State Plane
        let ll = "id,lat,lon\nA,39.0036,-122.6680\n";
        let o = s.open_csv(ll, "gps.csv").unwrap();
        let p = s.features()[0].pts[0];
        assert!(o.took == 1 && p[0] > 6_360_000.0 && p[0] < 6_385_000.0 && p[1] > 2_120_000.0 && p[1] < 2_140_000.0, "{p:?}");
        // a table that is somewhere else, or of no points, is refused in words and nothing is taken
        let n = s.features().len();
        assert!(s.open_csv("id,x,y\nA,100,200\n", "local.csv").unwrap_err().contains("none of its 1 points is on the site"));
        assert!(s.open_csv("a;b;c\n1;2;3\n", "semi.csv").unwrap_err().starts_with("its columns do not say"));
        assert_eq!(s.open_csv("", "empty.csv").unwrap_err(), crate::csvin::NO_ROWS);
        assert_eq!(s.features().len(), n);
        // a plain measurement's session says nothing of attributes
        assert!(!{ let mut p = Store::default(); p.add(Kind::Point, "", &[at(0.0, 0.0)]); p.to_json() }.contains("attrs"));
    }

    // ---- how a feature is kept: colour, hidden, locked, folder

    /// A line, an area and a point, named.
    fn three() -> (Store, u64, u64, u64) {
        let mut s = Store::default();
        let a = s.add(Kind::Line, "Haul road", &[at(0.0, 0.0), at(100.0, 0.0), at(100.0, 50.0)]).unwrap();
        let b = s.add(Kind::Area, "Area 3", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]).unwrap();
        let c = s.add(Kind::Point, "MW-1", &[at(5.0, 5.0)]).unwrap();
        (s, a, b, c)
    }

    #[test]
    fn how_a_feature_is_kept_is_an_edit_said_in_its_own_words() {
        let (mut s, a, b, c) = three();
        assert_eq!(s.set_hidden(&[b], true), 1);
        assert_eq!(s.set_hidden(&[b], true), 0, "hidden already: no edit");
        assert_eq!(s.set_locked(&[a, b, c, 999], true), 3);
        assert_eq!(s.set_colour(&[a], Some("#ff5a4f")), 1);
        assert_eq!(s.set_colour(&[a], Some("red")), 0, "not a colour: nothing changes");
        assert_eq!(s.set_folder(&[a, b], Some("  Borrow study ")), 2);
        assert_eq!(s.set_folder(&[c], Some("Borrow study")), 1);
        assert_eq!(s.set_folder(&[c], Some("   ")), 0, "a folder with no name is not one");
        assert_eq!(s.set_folder(&[c], None), 1);
        assert_eq!(s.set_colour(&[a, b], None), 1, "only the one that had a colour changes");
        let f = |s: &Store, id: u64| s.get(id).unwrap().clone();
        assert_eq!((f(&s, a).colour, f(&s, a).locked, f(&s, a).folder.as_deref(), f(&s, b).hidden, f(&s, c).folder), (None, true, Some("Borrow study"), true, None));
        // undone one at a time, each says what it was
        let said: Vec<String> = (0..7).filter_map(|_| s.undo()).collect();
        assert_eq!(said, ["colour Haul road as drawn", "move MW-1 out of Borrow study", "move MW-1 to Borrow study", "move 2 to Borrow study", "colour Haul road", "lock 3 features", "hide Area 3"]);
        assert!(s.features().iter().all(|f| f.colour.is_none() && !f.hidden && !f.locked && f.folder.is_none()), "back as they were made");
        // and done again to where it was
        while s.redo().is_some() {}
        assert_eq!((f(&s, a).locked, f(&s, a).folder.as_deref(), f(&s, b).hidden, f(&s, a).colour), (true, Some("Borrow study"), true, None));
        s.undo();
        assert_eq!(f(&s, a).colour.as_deref(), Some("#FF5A4F"), "a colour is kept in capitals");
        // several shown again, several unlocked, several out of their folders
        assert_eq!(s.set_locked(&[a, b], false), 2);
        assert_eq!(s.set_folder(&[a, b], None), 2);
        assert_eq!(s.set_hidden(&[b], false), 1);
        assert_eq!((s.undo().as_deref(), s.undo().as_deref(), s.undo().as_deref()), (Some("show Area 3"), Some("move 2 out of their folders"), Some("unlock 2 features")));
    }

    #[test]
    fn a_folder_is_hidden_locked_renamed_and_taken_away_as_one_edit_each() {
        let (mut s, a, b, c) = three();
        let d = s.add(Kind::Point, "MW-2", &[at(6.0, 6.0)]).unwrap();
        s.set_folder(&[b, c], Some("Lot 10"));
        s.set_folder(&[a], Some("Lot 2"));
        // by name as a person sorts them, each with what is in it in the store's order; the loose one is in none
        assert_eq!(s.folders(), vec![("Lot 2".to_string(), vec![a]), ("Lot 10".to_string(), vec![b, c])]);
        assert_eq!(s.folder("Lot 10", Folder::Hidden(true)), 2);
        assert!(s.get(b).unwrap().hidden && s.get(c).unwrap().hidden && !s.get(a).unwrap().hidden && !s.get(d).unwrap().hidden);
        assert_eq!(s.folder("Lot 10", Folder::Locked(true)), 2);
        assert_eq!(s.folder("Lot 10", Folder::Rename("Borrow study".into())), 2);
        assert_eq!(s.folder("Lot 10", Folder::Hidden(false)), 0, "there is no folder of that name any more");
        assert_eq!(s.folder("Borrow study", Folder::Rename(" ".into())), 0);
        assert_eq!(s.folders().iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Borrow study", "Lot 2"]);
        // a name another folder has puts the two together
        assert_eq!(s.folder("Lot 2", Folder::Rename("Borrow study".into())), 1);
        assert_eq!(s.folders(), vec![("Borrow study".to_string(), vec![a, b, c])]);
        assert_eq!(s.folder("Borrow study", Folder::Ungroup), 3);
        assert!(s.folders().is_empty() && s.get(b).unwrap().hidden && s.get(b).unwrap().locked, "what was in it is loose, and kept as it was");
        let said: Vec<String> = (0..5).filter_map(|_| s.undo()).collect();
        assert_eq!(said, ["ungroup Borrow study", "rename folder Lot 2 to Borrow study", "rename folder Lot 10 to Borrow study", "lock folder Lot 10", "hide folder Lot 10"]);
        assert_eq!(s.folders(), vec![("Lot 2".to_string(), vec![a]), ("Lot 10".to_string(), vec![b, c])]);
        assert!(s.features().iter().all(|f| !f.hidden && !f.locked));
    }

    #[test]
    fn a_locked_feature_is_not_reshaped_moved_or_deleted_until_it_is_unlocked() {
        let (mut s, a, b, c) = three();
        let t = s.add_note("", &[at(1.0, 1.0)], Note::Text { text: "toe".into(), size_ft: TEXT_FT }).unwrap();
        let other = s.add(Kind::Line, "Stub", &[at(100.0, 50.0), at(150.0, 50.0)]).unwrap();
        assert_eq!(s.set_locked(&[a, b, c, t], true), 4);
        let before = s.features().to_vec();
        assert!(!s.remove(b), "not deleted");
        assert!(!s.reshape(b, &[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 20.0)]), "not reshaped");
        assert!(!s.transform(c, |p| [p[0] + 1.0, p[1]]), "not moved");
        assert!(!s.set_note(t, Note::Text { text: "crest".into(), size_ft: TEXT_FT }), "its words are not changed");
        assert_eq!(s.explode(a), 0, "not taken apart");
        assert_eq!(s.join(a, 0.1), 0, "not joined to another");
        assert_eq!(s.join(other, 0.1), 1, "nor taken into another: nothing else meets it");
        // several deleted at once: the locked stay, the rest go
        assert_eq!(s.remove_many(&[a, b, other], "features"), 1);
        assert_eq!(s.undo().as_deref(), Some("delete 1 features"));
        assert_eq!(s.features(), &before[..], "nothing of the locked ones changed");
        // it is still renamed, coloured, hidden and filed: those are how it is kept, not what it is
        assert!(s.rename(b, "Pad A") && s.set_colour(&[b], Some("#4DA3FF")) == 1 && s.set_hidden(&[b], true) == 1 && s.set_folder(&[b], Some("Pads")) == 1);
        // a copy of a locked feature is made, in its colour and its folder, and is neither locked nor hidden
        let copy = s.copy_as(b, &[at(50.0, 0.0), at(60.0, 0.0), at(60.0, 10.0)], "copy").unwrap();
        let k = s.get(copy).unwrap();
        assert_eq!((k.colour.as_deref(), k.folder.as_deref(), k.locked, k.hidden), (Some("#4DA3FF"), Some("Pads"), false, false));
        // unlocked, it is what it was: reshaped, deleted
        assert_eq!(s.set_locked(&[b], false), 1);
        assert!(s.reshape(b, &[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 20.0)]) && s.remove(b));
        // the edges a line is taken apart into keep its colour and its folder
        s.set_locked(&[a], false);
        s.set_colour(&[a], Some("#FF9F43"));
        s.set_folder(&[a], Some("Roads"));
        assert_eq!(s.explode(a), 2);
        assert!(s.features().iter().filter(|f| f.name.starts_with("Haul road · ")).all(|f| f.colour.as_deref() == Some("#FF9F43") && f.folder.as_deref() == Some("Roads")));
    }

    #[test]
    fn clear_all_is_one_edit_and_one_undo_brings_everything_back_as_it_was_kept() {
        let (mut s, a, b, c) = three();
        s.set_colour(&[a], Some("#B58CFF"));
        s.set_locked(&[b], true);
        s.set_hidden(&[c], true);
        s.set_folder(&[a, b], Some("Borrow study"));
        let before = s.features().to_vec();
        assert_eq!(s.clear(), 3, "the locked one with the rest");
        assert!(s.features().is_empty());
        assert_eq!(s.clear(), 0, "nothing to clear is no edit");
        assert_eq!(s.undo().as_deref(), Some("clear all 3 features"));
        assert_eq!(s.features(), &before[..], "same features, same order, same ids, colour and lock and folder with them");
        assert_eq!(s.redo().as_deref(), Some("clear all 3 features"));
        assert!(s.features().is_empty());
        s.undo();
        let mut one = Store::default();
        one.add(Kind::Point, "", &[at(0.0, 0.0)]);
        one.clear();
        assert_eq!(one.undo().as_deref(), Some("clear all 1 feature"));
    }

    #[test]
    fn a_session_keeps_how_each_feature_is_kept_and_an_old_one_opens_as_before() {
        let (mut s, a, b, c) = three();
        s.set_colour(&[a], Some("#3FE0D0"));
        s.set_hidden(&[b], true);
        s.set_locked(&[c], true);
        s.set_folder(&[a, c], Some("Borrow study"));
        // kept between visits (`to_json` / `load`), and in a session file (`session` / `open`)
        let mut t = Store::default();
        assert_eq!(t.load(&s.to_json()), Ok(3));
        assert_eq!(t.features(), s.features());
        let mut u = Store::default();
        assert_eq!(u.open(&s.session()).unwrap().took, 3);
        let kept = |s: &Store| s.features().iter().map(|f| (f.name.clone(), f.colour.clone(), f.hidden, f.locked, f.folder.clone())).collect::<Vec<_>>();
        assert_eq!(kept(&u), kept(&s));
        // a plain feature's session says nothing of any of it: a file as an older build wrote one
        let mut plain = Store::default();
        plain.add(Kind::Line, "", &[at(0.0, 0.0), at(1.0, 0.0)]);
        let j = plain.to_json();
        assert!(!j.contains("colour") && !j.contains("hidden") && !j.contains("locked") && !j.contains("folder"), "{j}");
        // and such a file — the one `a_session_round_trips_and_a_bad_one_is_cleaned` cleans — loads as it always did
        let old = r#"[{"id":7,"kind":"line","name":"a","pts":[[1,2],[3,4]]},{"id":7,"kind":"point","name":"b","pts":[[1,2]]},{"id":9,"kind":"line","name":"c","pts":[[1,2]]}]"#;
        let mut o = Store::default();
        assert_eq!(o.load(old), Ok(2));
        assert!(o.features().iter().all(|f| f.colour.is_none() && !f.hidden && !f.locked && f.folder.is_none()));
        assert_eq!(o.features().iter().map(|f| (f.id, f.name.as_str())).collect::<Vec<_>>(), [(7, "a"), (8, "b")]);
        let mut o2 = Store::default();
        assert_eq!(o2.open(old).unwrap().took, 2);
        assert!(o2.features().iter().all(|f| f.colour.is_none() && !f.hidden && !f.locked && f.folder.is_none()));
        // a colour that is not one and a folder that is nothing are dropped, not kept as they came
        let odd = r##"[{"id":1,"kind":"point","name":"p","pts":[[1,2]],"colour":"blue","folder":"  ","locked":true},{"id":2,"kind":"point","name":"q","pts":[[1,2]],"colour":"#abcdef","folder":" Wells\n2026 "}]"##;
        let mut w = Store::default();
        w.load(odd).unwrap();
        assert_eq!(kept(&w), vec![("p".to_string(), None, false, true, None), ("q".to_string(), Some("#ABCDEF".to_string()), false, false, Some("Wells 2026".to_string()))]);
        // the current app's session: its style's colour, visible, locked and group
        let v1 = format!(
            r##"{{"app":"SBMM Site Explorer","version":8,"groups":["Design/Cut"],"features":[
            {{"name":"Line 1","type":"line","pts":[[{x},{y}],[{x1},{y}]],"props":{{}},"group":"Design/Cut","style":{{"color":"#ff00aa","weight":3}},"visible":false,"locked":true}},
            {{"name":"Spot","type":"spot","pts":[[{x},{y}]],"props":{{}}}},
            {{"name":"Pile","type":"volume","pts":[[{x},{y}],[{x1},{y}],[{x1},{y1}]],"props":{{}},"style":null,"visible":true,"locked":false,"group":""}}]}}"##,
            x = O[0],
            y = O[1],
            x1 = O[0] + 10.0,
            y1 = O[1] + 10.0
        );
        let mut v = Store::default();
        assert_eq!(v.open(&v1).unwrap().took, 3);
        assert_eq!(kept(&v), vec![("Line 1".to_string(), Some("#FF00AA".to_string()), true, true, Some("Design/Cut".to_string())), ("Spot".to_string(), None, false, false, None), ("Pile".to_string(), None, false, false, None)]);
    }

    #[test]
    fn a_hidden_feature_keeps_its_place_and_has_nothing_on_the_view_to_pick_or_snap_to() {
        use crate::vector::Index;
        let (mut s, a, b, c) = three();
        let on_view = |s: &Store| {
            let l = s.layer(|f| f.name.clone());
            let ix = Index::new(&l);
            // what is within a foot of the middle of the line's first stretch, of the area's edge and of the point
            let near = |x: f64, y: f64| ix.near(&l, O[0] + x, O[1] + y, 1.0).iter().map(|h| h.feature).collect::<Vec<_>>();
            let segs = ix.segments_near(&l, O[0] + 50.0, O[1], 1.0).iter().map(|s| s.0).collect::<Vec<_>>();
            (l.features.len(), near(50.0, 0.0), near(5.0, 10.0), near(5.0, 5.0), segs, l.features.iter().map(|f| (f.parts, f.tint, f.label.clone())).collect::<Vec<_>>())
        };
        let (n, line, area, point, segs, feats) = on_view(&s);
        assert_eq!((n, line.contains(&0), area.contains(&1), point.contains(&2), segs.contains(&0)), (3, true, true, true, true));
        assert!(feats.iter().all(|f| f.0 == 1 && f.1 == 0));
        // the line hidden, the area in a colour of its own
        s.set_hidden(&[a], true);
        s.set_colour(&[b], Some("#FF5A4F"));
        let (n, line, area, point, segs, feats) = on_view(&s);
        assert_eq!(n, 3, "it keeps its place: the others keep their numbers");
        assert!(!line.contains(&0) && !segs.contains(&0), "nothing of it to pick, nor a line of it to snap to: {line:?} {segs:?}");
        assert!(area.contains(&1) && point.contains(&2));
        assert_eq!(feats, vec![(0, 0, String::new()), (1, 0xFF5A4F, "Area 3".to_string()), (1, 0, "MW-1".to_string())]);
        assert_eq!(l_vertex(&s, 0), None, "nor a vertex of it");
        // a hidden run has no pond, pipe or drop mark beside it; a hidden fence no swath
        let pts = [at(0.0, 0.0), at(10.0, 0.0), at(20.0, 0.0)];
        let flow = Flow { legs: vec![Leg { at: 1, pts: vec![at(10.0, 0.0), at(20.0, 0.0)], ..Default::default() }], ponds: vec![Pond { rings: vec![vec![at(0.0, -5.0), at(8.0, -5.0), at(8.0, 5.0)]], ..Default::default() }], ..Default::default() };
        let run = s.add_flow("", &pts, flow).unwrap();
        let fence = s.add_fence("", &[at(0.0, 100.0), at(100.0, 100.0)], Fence::default()).unwrap();
        let water = |s: &Store| s.water(|_| String::new(), |_| String::new()).features.len();
        assert_eq!(water(&s), 4, "a swath, a pond, a pipe and where the drop set down");
        s.set_hidden(&[run], true);
        assert_eq!(water(&s), 1);
        s.set_hidden(&[fence], true);
        assert_eq!(water(&s), 0);
        // and a kind that is put away takes what stands beside it with it
        s.set_hidden(&[run, fence], false);
        assert_eq!(s.water_of(|f| class_of(f) != 3, |_| String::new(), |_| String::new()).features.len(), 1);
        // shown again, it is where it was
        s.set_hidden(&[a], false);
        assert!(on_view(&s).1.contains(&0));
        let _ = c;
    }

    /// A vertex of a feature of the store's layer, if it has one on the view.
    fn l_vertex(s: &Store, feature: u32) -> Option<[f64; 2]> {
        s.layer(|f| f.name.clone()).nearest_vertex(feature, O[0], O[1]).map(|v| v.0)
    }

    #[test]
    fn a_colour_and_a_folder_go_out_with_the_work_and_a_hidden_feature_is_left_out_of_a_drawing() {
        let (mut s, a, b, c) = three();
        let plain_dxf = dxf(s.features());
        let plain_geo = geojson(s.features(), &Ramp, None);
        assert!(!plain_dxf.contains("\r\n62\r\n1\r\n") && !plain_geo.contains("colour") && !plain_geo.contains("folder") && !plain_geo.contains("hidden"), "nothing kept specially says nothing new");
        s.set_colour(&[a], Some("#FF5A4F"));
        s.set_colour(&[c], Some("#4DA3FF"));
        s.set_folder(&[a], Some("Roads"));
        s.set_hidden(&[b], true);
        // GeoJSON: all three, the hidden one saying so (as the current app writes its hidden features)
        let g: serde_json::Value = serde_json::from_str(&geojson(s.features(), &Ramp, None)).unwrap();
        let p = |i: usize| g["features"][i]["properties"].clone();
        assert_eq!(g["features"].as_array().unwrap().len(), 3);
        assert_eq!((p(0)["colour"].as_str(), p(0)["folder"].as_str(), p(0).get("hidden").is_none()), (Some("#FF5A4F"), Some("Roads"), true));
        assert_eq!((p(1)["hidden"].as_bool(), p(1).get("colour").is_none(), p(2)["colour"].as_str()), (Some(true), true, Some("#4DA3FF")));
        // the table: a row each, hidden or not, and the same columns as ever
        assert_eq!(csv(s.features(), &Ramp).lines().count(), 4);
        // the drawing: the hidden area is left out; the line and its name, the point and its name carry their colour
        let d = dxf(s.features());
        let lines: Vec<&str> = d.split("\r\n").collect();
        let pairs: Vec<(&str, &str)> = lines.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        let count = |what: &str| pairs.iter().filter(|p| p.0 == "0" && p.1 == what).count();
        assert_eq!((count("POLYLINE"), count("POINT"), count("TEXT")), (1, 1, 2));
        assert!(!d.contains("SBMM-AREA"), "its layer is not declared either");
        let coloured: Vec<(&str, &str)> = pairs.windows(3).filter(|w| w[0].0 == "0" && w[2].0 == "62" && w[1].0 == "8").map(|w| (w[0].1, w[2].1)).collect();
        assert_eq!(coloured, [("POLYLINE", "11"), ("TEXT", "11"), ("POINT", "161"), ("TEXT", "161")]);
        // (and it is still a drawing the reader reads: the colour is skipped, the shapes are the same)
        let read = crate::dxfin::read(&d).unwrap();
        assert_eq!(crate::dxfin::features(&read, "f").len(), 4, "a line and a point, each with its name");
        // everything hidden is nothing to draw
        s.set_hidden(&[a, c], true);
        assert_eq!(dxf(s.features()), "");
    }

    #[test]
    fn autocads_colour_index_is_the_current_apps() {
        // recorded from the current app's own `toACI` (js/dxf.js): the palette, the kinds' own colours, and the corners
        for (hex, index) in [("#FF5A4F", 11), ("#FF9F43", 21), ("#B8F04A", 71), ("#3FE0D0", 120), ("#4DA3FF", 161), ("#B58CFF", 191), ("#FF6BD6", 221), ("#FFFFFF", 7), ("#FFD166", 41), ("#4FC3F7", 151), ("#C9A7FF", 191), ("#FF4D4D", 11), ("#000000", 18), ("#808080", 8), ("#123456", 146), ("#00FF00", 3), ("#0000FF", 5), ("#FF00FF", 6), ("#7F3F00", 34), ("#336699", 155), ("#C0C0C0", 9), ("#FF0000", 1), ("#FFFF00", 2), ("#00FFFF", 4), ("#4C4C4C", 251), ("#263300", 58)] {
            assert_eq!(aci(hex), Some(index), "{hex}");
        }
        assert_eq!((aci("#ff5a4f"), aci("red"), aci("#12345")), (Some(11), None, None));
        // and a sweep of 5,832 colours, folded as the same sweep of the JavaScript was: 936778517
        let mut sum = 0u64;
        for r in (0..256).step_by(15) {
            for g in (0..256).step_by(15) {
                for b in (0..256).step_by(15) {
                    sum = (sum * 31 + aci(&format!("#{r:02x}{g:02x}{b:02x}")).unwrap() as u64) % 1_000_000_007;
                }
            }
        }
        assert_eq!(sum, 936_778_517);
    }

    #[test]
    fn what_a_newer_version_made_is_kept_and_written_back_and_never_costs_the_rest() {
        let mut a = Store::default();
        a.add(Kind::Point, "Mark", &[[6371500.0, 2129300.0]]).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&a.to_json()).unwrap();
        let newer = serde_json::json!({ "id": 99, "kind": "spiral", "name": "From next year", "turns": 3 });
        v.as_array_mut().unwrap().push(newer.clone());
        let mut b = Store::default();
        assert_eq!(b.load(&v.to_string()), Ok(1), "the rest is here");
        assert_eq!((b.features().len(), b.unread()), (1, 1));
        // another thing is made, and all three are written
        b.add(Kind::Point, "Another", &[[6371510.0, 2129300.0]]).unwrap();
        for text in [b.to_json(), b.session()] {
            let w: serde_json::Value = serde_json::from_str(&text).unwrap();
            let list = w["features"].as_array().unwrap();
            assert_eq!(list.len(), 3);
            assert!(list.contains(&newer), "as it was written: {text}");
        }
        // and opened as a file it is counted
        let mut c = Store::default();
        let o = c.open(&b.session()).unwrap();
        assert_eq!((o.took, o.left), (2, vec![("made by a newer version of this app".to_string(), 1)]));
        assert!(b.load("{\"nothing\":1}").is_err());
        assert_eq!(b.features().len(), 2, "what cannot be read replaces nothing");
    }

    #[test]
    fn what_a_file_loses_on_the_way_in_is_said() {
        let ring = "[[6371500,2129300],[6371560,2129300],[6371560,2129360]]";
        let v1 = format!(r#"{{"features":[
            {{"type":"volume","name":"To a level","pts":{ring},"props":{{"baseMode":"fixed","fixedZ":1380}}}},
            {{"type":"volume","name":"Its rim","pts":{ring},"props":{{"baseMode":"tin"}}}},
            {{"type":"surface","name":"Cell","pts":{ring},"props":{{"kind":"pad","padZ":1380,"ratio":3,"side":"in"}}}}]}}"#);
        let mut s = Store::default();
        let o = s.open(&v1).unwrap();
        assert_eq!(o.took, 3);
        assert_eq!(o.left.len(), 2, "{:?}", o.left);
        assert!(s.features().iter().all(|f| f.note.is_none()), "a cell battered inwards is not opened as a pad graded outwards");
        // a slip in a table's coordinates is a row left out, not a point in another county
        let mut t = Store::default();
        let o = t.open_csv("id,easting,northing\nA,6371200,2129100\nB,637120,2129100\nC,6371300,2192400\nD,6371210,2129110\n", "pts.csv").unwrap();
        assert_eq!(o.took, 2, "{o:?}");
        assert_eq!(o.left, vec![("rows whose place is off the site".to_string(), 2)]);
    }
}
