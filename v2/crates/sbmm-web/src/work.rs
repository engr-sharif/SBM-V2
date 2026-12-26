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
use sbmm_core::draft;
use sbmm_core::plane;
use sbmm_core::snap;
use sbmm_core::work::{COUNTRY, area_text, class_of, coord_text, csv, dim_tick, dxf, elev_text, fewest, geojson, length_text, measure, nearest_on_path, profile, Feature, Fence, Flow, Folder, Kind, Measure, Note, TEXT_FT};

/// The tool in hand: what it makes, the points placed, and where the pointer is.
pub struct Tool {
    kind: Kind,
    /// What the points are for.
    job: Job,
    pts: Vec<[f64; 2]>,
    hover: Option<[f64; 2]>,
    /// The pointer is held to a bearing from the last point: `[degrees
    /// counter-clockwise from east, feet along it]`.
    held: Option<[f64; 2]>,
}

/// Where a pointer aims: the place, what it snapped to there if it did (the
/// kind, and the words for it), and the bearing it is held to if it is.
struct Aim {
    at: [f64; 2],
    snap: Option<(snap::Kind, String)>,
    held: Option<[f64; 2]>,
}

/// What a tool's points are for.
#[derive(Clone, PartialEq)]
enum Job {
    /// A measurement: a point, a distance, an area.
    Make,
    /// A line kept as a section through the borings along it.
    Fence,
    /// Two points and where its line stands: a dimension.
    Dim,
    /// These words, at the point clicked.
    Text(String),
    /// A stroke drawn with the pointer held down.
    Ink,
    /// Something done to a feature already made: which, to which, and a
    /// number typed for it (a distance, an angle; NaN: by pointing).
    Op(Op, u64, f64),
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Move,
    Copy,
    Rotate,
    Mirror,
    Offset,
}

impl Op {
    fn of(s: &str) -> Option<Op> {
        Some(match s {
            "move" => Op::Move,
            "copy" => Op::Copy,
            "rotate" => Op::Rotate,
            "mirror" => Op::Mirror,
            "offset" => Op::Offset,
            _ => return None,
        })
    }
    fn word(self) -> &'static str {
        match self {
            Op::Move => "move",
            Op::Copy => "copy",
            Op::Rotate => "rotate",
            Op::Mirror => "mirror",
            Op::Offset => "offset",
        }
    }
}

/// A dimension's stand-off from where the pointer is: how far the pointer is
/// from the line through its two points, to the right of the way they run.
fn dim_off(a: [f64; 2], b: [f64; 2], q: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return 0.0;
    }
    ((q[0] - a[0]) * dy - (q[1] - a[1]) * dx) / len
}

/// An angle as it is written: degrees to the tenth, counter-clockwise from east.
fn angle_text(rad: f64) -> String {
    format!("{:.1}°", rad.to_degrees())
}

/// A feature whose shape is being changed: its points as they are being moved,
/// and the one in the hand. The store is changed when the hand lets go, so a
/// drag is one edit to undo, however far it went.
pub struct Editing {
    id: u64,
    kind: Kind,
    pts: Vec<[f64; 2]>,
    grabbed: Option<usize>,
    moved: bool,
}

/// How near the pointer must be, in pixels, to take hold of a point; to be on
/// a line; and to snap to a vertex of something drawn.
const HOLD_PX: f64 = 11.0;
const ON_LINE_PX: f64 = 8.0;
const SNAP_PX: f64 = 9.0;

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
    if let Some(flow) = &f.flow {
        return format!("{} · {}", f.name, length_text(flow.length_ft + flow.pipe_ft));
    }
    if f.fence.is_some() {
        return format!("{} · {}", f.name, length_text(m.length));
    }
    match f.note.as_deref() {
        Some(Note::Text { text, .. }) => return text.clone(),
        Some(Note::Ink) => return String::new(),
        Some(Note::Photo { .. }) => return f.name.clone(),
        _ => {}
    }
    match f.kind {
        Kind::Line => length_text(m.length),
        Kind::Area => area_said(m),
        Kind::Point => m.z0.map_or(f.name.clone(), |z| format!("{} · {}", f.name, elev_text(z))),
    }
}

/// An area as it is written, or that its outline crosses itself and has none.
fn area_said(m: &Measure) -> String {
    if m.crosses.is_some() { "crosses itself".into() } else { area_text(m.area) }
}

fn signed(ft: f64) -> String {
    format!("{}{}", if ft >= 0.0 { "+" } else { "-" }, length_text(ft.abs()))
}

/// How a run ended, in words.
fn ended(flow: &Flow) -> &'static str {
    match (flow.end.as_str(), flow.outfall) {
        ("nodata", true) => "leaves through the storm outfall to Clear Lake",
        ("nodata", false) => "reaches Clear Lake or the survey's limit",
        ("pond", _) => "ponds: no way out within reach",
        _ => "stopped at the length cap",
    }
}

/// A raindrop's card: what its trace found. Planning-level, and static: the
/// lidar ground and the drains as drawn, with no rain, time or capacity in it.
fn run_rows(flow: &Flow) -> Vec<[String; 2]> {
    let mut r: Vec<[String; 2]> = Vec::new();
    let mut row = |k: &str, v: String| r.push([k.to_string(), v]);
    row("Over the ground", length_text(flow.length_ft));
    if !flow.legs.is_empty() {
        row("In pipes", length_text(flow.pipe_ft));
        // the same pipe twice running is said once
        let mut names: Vec<&str> = Vec::new();
        for g in &flow.legs {
            if names.last() != Some(&g.name.as_str()) {
                names.push(&g.name);
            }
        }
        row("", names.join(" → "));
    }
    if let Some(f) = flow.fall_ft {
        row("Fall", if flow.length_ft > 0.0 { format!("{} ({:.1} %)", length_text(f), f / flow.length_ft * 100.0) } else { length_text(f) });
    }
    row("Ends", ended(flow).into());
    for p in &flow.ponds {
        let drained = p.via.as_ref().and_then(|id| flow.legs.iter().find(|g| &g.id == id)).map_or("spills over its rim".to_string(), |g| format!("drained by {}", g.name));
        row("Pond", format!("fills to {} · {} deep · {}", elev_text(p.level), length_text(p.depth_ft), drained));
    }
    row("Storm drains", if flow.storm { "taken to work".into() } else { "not counted".into() });
    let grids: Vec<String> = flow.cells.iter().map(|c| format!("{c}-ft")).collect();
    if !grids.is_empty() {
        row("Traced on", format!("the {} lidar grid{}", grids.join(", then the "), if grids.len() > 1 { "s" } else { "" }));
    }
    r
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
            match m.crosses {
                // no number rather than two that disagree: the outline's own area counts one loop against the other
                Some(at) => row("Area", format!("none: its outline crosses itself at E {}, N {}", coord_text(at[0]), coord_text(at[1]))),
                None => {
                    row("Area", format!("{:.3} ac", m.area / 43_560.0));
                    row("", format!("{} sq ft", coord_text(m.area)));
                }
            }
            row("Perimeter", length_text(m.length));
            if let (Some(lo), Some(hi)) = (m.zmin, m.zmax) {
                row("Lowest ground", elev_text(lo));
                row("Highest ground", elev_text(hi));
            }
        }
    }
    if m.outside {
        row("Ground from", COUNTRY.into());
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
            Some(w) => measure(kind, pts, &Sure(&w.sources)),
            None => Measure::default(),
        }
    }

    /// Where the next point is measured from: the sketch's last point, or the
    /// point an operation was begun at. None with nothing placed, and for a
    /// dimension with both its points down (its third click is not a point of it).
    fn anchor(&self) -> Option<[f64; 2]> {
        let t = self.tool.as_ref()?;
        match t.job {
            Job::Ink | Job::Text(_) => None,
            Job::Dim if t.pts.len() >= 2 => None,
            _ => t.pts.last().copied(),
        }
    }

    /// What a point aimed at `p` snaps to, within `reach` feet, and the words
    /// for it: the kind of place and whose it is. One of the user's own is
    /// named as they named it (the layer's features are the store's, in its order).
    fn snap_at(&self, p: [f64; 2], reach: f64, ft_px: f64) -> Option<([f64; 2], snap::Kind, String)> {
        // a shape in the hand gives its points and not its lines
        let held = self.editing.as_ref().and_then(|e| self.work.features().iter().position(|f| f.id == e.id)).map(|i| i as u32);
        let s = self.layers.snap(p[0], p[1], reach, ft_px, self.anchor(), held)?;
        let name = |o: &layers::Owner| o.own.and_then(|i| self.work.features().get(i as usize)).map_or(o.name.clone(), |f| f.name.clone());
        let of = name(&s.of);
        let words = match (s.kind, s.with.as_ref().map(name)) {
            (snap::Kind::Point, _) => format!("on {of}"),
            (snap::Kind::End, _) => format!("on a point of {of}"),
            (snap::Kind::Intersection, Some(other)) => format!("intersection of {of} and {other}"),
            (snap::Kind::Intersection, None) => format!("intersection in {of}"),
            (snap::Kind::Midpoint, _) => format!("midpoint of {of}"),
            (snap::Kind::Perpendicular, _) => format!("perpendicular to {of}"),
            (snap::Kind::Nearest, _) => format!("on {of}"),
        };
        Some((s.at, s.kind, words))
    }

    /// Where a pointer position aims: the ground under it; or — when
    /// something drawn offers a place within a few pixels and snapping is on
    /// — that place exactly; or, with the pointer held to a bearing and a
    /// last point to hold it from, the pointer's place along the nearest of
    /// the bearings. A snap is taken before the bearing: what is drawn is
    /// more exact than a direction.
    fn aim(&self, x: f64, y: f64) -> Option<Aim> {
        let p = self.ground_under(x, y)?;
        let ft_px = self.rig.cam.ft_per_px() * self.scale;
        if let Some((at, kind, words)) = self.snap.then(|| self.snap_at(p, SNAP_PX * self.finger * ft_px, ft_px)).flatten() {
            return Some(Aim { at, snap: Some((kind, words)), held: None });
        }
        if let Some(h) = self.anchor().filter(|_| self.ortho).and_then(|a| snap::polar(a, p, snap::POLAR_STEP)) {
            return Some(Aim { at: h.at, snap: None, held: Some([h.angle, h.distance]) });
        }
        Some(Aim { at: p, snap: None, held: None })
    }

    /// Where a point of the ground is on the view, pixels; `None` behind the eye.
    fn on_view(&self, p: [f64; 2]) -> Option<DVec2> {
        let w = self.world.as_ref()?;
        let z = Lands(&w.sources, self.cfg.z_scale).height(p[0], p[1])?;
        let (q, front) = self.rig.cam.project(DVec3::new(p[0], p[1], z), self.rig.size());
        front.then_some(q)
    }

    /// The point of the feature being changed that is under the pointer.
    fn handle_under(&self, x: f64, y: f64) -> Option<usize> {
        let e = self.editing.as_ref()?;
        e.pts.iter().enumerate().filter_map(|(i, p)| self.on_view(*p).map(|q| (i, (q - DVec2::new(x, y)).length()))).filter(|h| h.1 <= HOLD_PX * self.finger).min_by(|a, b| a.1.total_cmp(&b.1)).map(|h| h.0)
    }

    /// The store has changed: its layer is made again.
    pub(crate) fn sync_work(&mut self) {
        // a feature being changed follows the store (an undo under the hand), and is let go if it has gone — or has been locked
        if let Some(e) = self.editing.as_mut() {
            match self.work.get(e.id).filter(|f| !f.locked) {
                Some(f) => e.pts = f.pts.clone(),
                None => self.editing = None,
            }
            self.sync_sketch();
        }
        // the ground under all of it, at its finest
        if let Some(w) = self.world.as_mut() {
            let fs = self.work.features();
            // (an area's edge closes on its first point)
            let last: Vec<[[f64; 2]; 2]> = fs.iter().filter(|f| f.kind == Kind::Area && f.pts.len() > 2).map(|f| [f.pts[f.pts.len() - 1], f.pts[0]]).collect();
            for s in &mut w.sources {
                let (under, ground) = (&mut s.under, &s.ground);
                under.stand(&ground.index, fs.iter().map(|f| &f.pts[..]).chain(last.iter().map(|e| &e[..])), |id| ground.nodes(id));
            }
        }
        // the layers of the user's own, as the store now has them
        self.sync_own();
        let Some(i) = self.layers.find(layers::WORK) else { return };
        let v = self.work.layer(|f| label(f, &self.measured(f.kind, &f.pts)));
        self.layers.install(&self.device, i, v);
        // the kinds that are put away (a bit a class), for what stands beside a feature: it goes with its kind
        let away = self.layers.list[i].away;
        if let Some(w) = self.layers.find(layers::WATER) {
            let mut v = self.work.water_of(|f| away >> class_of(f) & 1 == 0, |g| format!("in pipe · {}", length_text(g.length_ft)), |p| format!("fills to {}", elev_text(p.level)));
            if let Some(s) = &self.stage {
                s.lay(&mut v);
            }
            for n in self.notes.values() {
                n.lay(&mut v);
            }
            self.layers.install(&self.device, w, v);
        }
        self.dirty = true;
    }

    /// The tool has changed: the sketch is made again.
    fn sync_sketch(&mut self) {
        let Some(i) = self.layers.find(layers::SKETCH) else { return };
        let mut v = VectorLayer::default();
        if let Some(t) = &self.tool {
            let mut path = t.pts.clone();
            path.extend(t.hover.filter(|h| t.kind != Kind::Point && t.pts.last().is_none_or(|p| (p[0] - h[0]).hypot(p[1] - h[1]) > SAME)));
            match &t.job {
                // a stroke as it is being drawn, in its own colour and with no handles
                Job::Ink => {
                    if t.pts.len() >= 2 {
                        v.push_line(8, "", &[&t.pts]);
                    }
                }
                // a dimension with both its points down: as it would stand with its line where the pointer is
                Job::Dim if t.pts.len() == 2 => {
                    let off = t.hover.map_or(0.0, |h| dim_off(t.pts[0], t.pts[1], h));
                    let parts = draft::dimension(t.pts[0], t.pts[1], off, dim_tick(t.pts[0], t.pts[1]));
                    let runs: Vec<&[[f64; 2]]> = parts.iter().map(|p| &p[..]).collect();
                    v.push_line(0, "", &runs);
                }
                // something done to a feature: the feature as it would be, and the line the pointer is drawing
                Job::Op(..) => {
                    if let Some((kind, ghost)) = self.op_ghost() {
                        match kind {
                            Kind::Area => v.push_polygon(1, "", &[(&ghost, false)]),
                            Kind::Line => v.push_line(0, "", &[&ghost]),
                            Kind::Point => v.push_point(2, "", ghost[0]),
                        }
                    }
                    if path.len() >= 2 {
                        v.push_line(0, "", &[&path]);
                    }
                }
                _ => match (t.kind, path.len()) {
                    (Kind::Area, 3..) => v.push_polygon(1, "", &[(&path, false)]),
                    (Kind::Line | Kind::Area, 2..) => v.push_line(0, "", &[&path]),
                    _ => {}
                },
            }
            if t.job != Job::Ink {
                for p in &t.pts {
                    v.push_point(2, "", *p);
                }
            }
        }
        // a feature whose shape is being changed: as it would be, and a handle a point
        if let Some(e) = &self.editing {
            match e.kind {
                Kind::Area => v.push_polygon(1, "", &[(&e.pts, false)]),
                Kind::Line => v.push_line(0, "", &[&e.pts]),
                Kind::Point => {}
            }
            for p in &e.pts {
                v.push_point(2, "", *p);
            }
        }
        // the place the page is pointing at (a profile's cursor), and the place the pointer has snapped to, marked by its kind
        if let Some(m) = self.marker {
            v.push_point(3, "", m);
        }
        if let Some(m) = self.snapped {
            v.push_point(layers::snap_class(self.snap_kind), "", m);
        }
        // where the device says it is, and the circle it could be anywhere in
        if let Some((at, off)) = self.here {
            if off >= 3.0 {
                let ring: Vec<[f64; 2]> = (0..48).map(|k| { let a = k as f64 / 48.0 * std::f64::consts::TAU; [at[0] + off * a.cos(), at[1] + off * a.sin()] }).collect();
                v.push_polygon(5, "", &[(&ring, false)]);
            }
            v.push_point(4, "", at);
        }
        // what a card is about: its own shape again, in white over its own colour
        if let Some((lines, marks)) = &self.subject {
            for l in lines {
                v.push_line(6, "", &[l]);
            }
            for m in marks {
                v.push_point(7, "", *m);
            }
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

    /// What the operation in hand would leave, with the pointer where it is:
    /// the feature's kind and its points as they would be. None while there is
    /// not yet enough to say (no base point, an offset that leaves nothing).
    fn op_ghost(&self) -> Option<(Kind, Vec<[f64; 2]>)> {
        let t = self.tool.as_ref()?;
        let Job::Op(op, id, value) = t.job else { return None };
        let f = self.work.get(id)?;
        let at = t.hover?;
        let pts = match (op, t.pts.as_slice()) {
            (Op::Move | Op::Copy, [base]) => f.pts.iter().map(|p| [p[0] + at[0] - base[0], p[1] + at[1] - base[1]]).collect(),
            (Op::Rotate, [c]) => {
                let rad = if value.is_finite() { value.to_radians() } else { (at[1] - c[1]).atan2(at[0] - c[0]) };
                f.pts.iter().map(|p| draft::rotate(*p, *c, rad)).collect()
            }
            (Op::Rotate, []) if value.is_finite() => f.pts.iter().map(|p| draft::rotate(*p, at, value.to_radians())).collect(),
            (Op::Mirror, [a]) if (a[0] - at[0]).hypot(a[1] - at[1]) > SAME => f.pts.iter().map(|p| draft::reflect(*p, *a, at)).collect(),
            (Op::Offset, []) if f.kind != Kind::Point => {
                let closed = f.kind == Kind::Area;
                let d = if value.is_finite() { value.abs() } else { draft::distance_to(&f.pts, closed, at) };
                draft::offset_path(&f.pts, closed, d * draft::side_of(&f.pts, closed, at)).filter(|o| !o.crosses)?.pts
            }
            _ => return None,
        };
        Some((f.kind, pts))
    }

    /// The operation in hand is done at this click, if it now has what it
    /// needs: the id of the feature it changed or made, or None while it wants
    /// another point (or the click would make nothing).
    fn op_done(&mut self) -> Option<u64> {
        let (op, id, value, at) = match self.tool.as_ref()? {
            Tool { job: Job::Op(op, id, value), hover, .. } => (*op, *id, *value, (*hover)?),
            _ => return None,
        };
        let (_, pts) = self.op_ghost()?;
        let done = match op {
            Op::Move | Op::Rotate => {
                let from = self.work.get(id)?.pts.clone();
                // the same rule, said as a rule for one point: each goes where its ghost is
                self.work.transform(id, |p| from.iter().position(|q| *q == p).map_or(p, |i| pts[i])).then_some(id)
            }
            Op::Copy => self.work.copy_as(id, &pts, "copy"),
            Op::Mirror => self.work.copy_as(id, &pts, "mirrored"),
            Op::Offset => {
                let f = self.work.get(id)?;
                // how far, as it was asked for: the number typed, or the pointer's distance from the path
                let d = if value.is_finite() { value.abs() } else { draft::distance_to(&f.pts, f.kind == Kind::Area, at) };
                self.work.copy_as(id, &pts, &format!("offset {}", length_text(d)))
            }
        };
        if done.is_some() {
            self.tool = None;
            self.snapped = None;
            self.snap_name = None;
            self.sync_sketch();
            self.sync_work();
        }
        done
    }
}

impl Engine {
    /// A change to how features are kept: done, and — if anything changed —
    /// the view follows. Answers how many features changed.
    fn kept(&mut self, change: impl FnOnce(&mut sbmm_core::work::Store) -> usize) -> f64 {
        let n = change(&mut self.work);
        if n > 0 {
            self.sync_work();
        }
        n as f64
    }
}

/// The water of an overtopping analysis at the level being looked at.
pub(crate) struct Stage {
    rings: Vec<Vec<[f64; 2]>>,
    label: String,
    /// Each way out: where, and what to call it.
    marks: Vec<([f64; 2], String)>,
}

impl Stage {
    fn from_json(json: &str) -> Option<Stage> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        let xy = |p: &serde_json::Value| Some([p[0].as_f64()?, p[1].as_f64()?]);
        let rings = v["rings"].as_array()?.iter().map(|r| r.as_array().into_iter().flatten().filter_map(xy).collect()).collect();
        let marks = v["marks"].as_array().into_iter().flatten().filter_map(|m| Some(([m["x"].as_f64()?, m["y"].as_f64()?], m["name"].as_str().unwrap_or("").to_string()))).collect();
        Some(Stage { rings, label: v["label"].as_str().unwrap_or("").to_string(), marks })
    }

    /// Lay it into the water layer: the outline as a pond (class 1), each way out as a mark (class 3).
    fn lay(&self, v: &mut VectorLayer) {
        let rings: Vec<&Vec<[f64; 2]>> = self.rings.iter().filter(|r| r.len() >= 3 && r.iter().flatten().all(|c| c.is_finite())).collect();
        // a ring inside an odd number of the others is an island
        let inside = |r: &[[f64; 2]], x: f64, y: f64| {
            let mut c = false;
            let mut j = r.len() - 1;
            for i in 0..r.len() {
                if (r[i][1] > y) != (r[j][1] > y) && x < (r[j][0] - r[i][0]) * (y - r[i][1]) / (r[j][1] - r[i][1]) + r[i][0] {
                    c = !c;
                }
                j = i;
            }
            c
        };
        let parts: Vec<(&[[f64; 2]], bool)> = rings.iter().enumerate().map(|(k, r)| (&r[..], rings.iter().enumerate().filter(|(o, other)| *o != k && inside(other, r[0][0], r[0][1])).count() % 2 == 1)).collect();
        if !parts.is_empty() {
            v.push_polygon(1, &self.label, &parts);
        }
        for (at, name) in self.marks.iter().filter(|m| m.0.iter().all(|c| c.is_finite())) {
            v.push_point(3, name, *at);
        }
    }
}

/// What an analysis found, to be seen where it is: ways across the ground and
/// places on it, each named. Not features: nothing here is kept or picked.
pub(crate) struct Notes {
    lines: Vec<(Vec<[f64; 2]>, String)>,
    marks: Vec<([f64; 2], String)>,
}

impl Notes {
    fn from_json(json: &str) -> Option<Notes> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        let xy = |p: &serde_json::Value| Some([p[0].as_f64()?, p[1].as_f64()?]).filter(|q: &[f64; 2]| q.iter().all(|c| c.is_finite()));
        let lines: Vec<(Vec<[f64; 2]>, String)> = v["lines"].as_array().into_iter().flatten().map(|l| (l["pts"].as_array().into_iter().flatten().filter_map(xy).collect::<Vec<_>>(), l["name"].as_str().unwrap_or("").to_string())).filter(|l| l.0.len() >= 2).collect();
        let marks: Vec<([f64; 2], String)> = v["marks"].as_array().into_iter().flatten().filter_map(|m| Some((xy(&serde_json::json!([m["x"], m["y"]]))?, m["name"].as_str().unwrap_or("").to_string()))).collect();
        (v.is_object() && (!lines.is_empty() || !marks.is_empty())).then_some(Notes { lines, marks })
    }

    /// Lay them into the water layer: a way as a route (class 5), a place as one proposed (class 6).
    fn lay(&self, v: &mut VectorLayer) {
        for (pts, name) in &self.lines {
            v.push_line(5, name, &[pts]);
        }
        for (at, name) in &self.marks {
            v.push_point(6, name, *at);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Show what an analysis found, where it is: `{"lines": [{"pts": [[x, y]…],
    /// "name"}…], "marks": [{"x", "y", "name"}…]}` — ways across the ground and
    /// places on it, each named. `owner` says whose they are, so that two
    /// analyses' notes stand together and each takes away its own: an empty
    /// string for the JSON takes that owner's away. False for anything that is
    /// neither notes nor nothing.
    pub fn set_notes(&mut self, owner: &str, json: &str) -> bool {
        if json.trim().is_empty() {
            if self.notes.remove(owner).is_some() {
                self.sync_work();
            }
            return true;
        }
        match Notes::from_json(json) {
            Some(n) => {
                self.notes.insert(owner.to_string(), n);
                self.sync_work();
                true
            }
            None => false,
        }
    }

    /// Mark a feature on the view — the one a card is about: its own shape
    /// again, in white. One thing is marked at a time. False (and nothing
    /// marked) for a feature that is not there, or has no shape of its own.
    pub fn mark_feature(&mut self, layer: &str, feature: u32) -> bool {
        self.subject = self.layers.find(layer).and_then(|i| self.layers.shape(i, feature));
        self.sync_sketch();
        self.subject.is_some()
    }

    /// Mark a place on the view: something that stands there (a tree, a building).
    pub fn mark_place(&mut self, x: f64, y: f64) {
        self.subject = (x.is_finite() && y.is_finite()).then(|| (Vec::new(), vec![[x, y]]));
        self.sync_sketch();
    }

    /// Take the mark away.
    pub fn unmark(&mut self) {
        if self.subject.take().is_some() {
            self.sync_sketch();
        }
    }

    /// What is marked: `[lines, places]`.
    pub fn marked(&self) -> Vec<u32> {
        self.subject.as_ref().map_or(vec![0, 0], |s| vec![s.0.len() as u32, s.1.len() as u32])
    }

    /// Whose notes are on the view, and how many ways and places each: `{"owner": [ways, places]}`.
    pub fn notes(&self) -> String {
        serde_json::Value::Object(self.notes.iter().map(|(k, n)| (k.clone(), serde_json::json!([n.lines.len(), n.marks.len()]))).collect()).to_string()
    }

    /// Take up a tool — `"distance"`, `"area"`, `"point"`, `"fence"` (a line
    /// that is kept as a section through the borings along it), `"dimension"`
    /// (two points, then where its line stands), `"text"` (the words given by
    /// `tool_words`, at a click) or `"redline"` (a stroke: `ink_start`,
    /// `ink_to`, `ink_end`) — or put it down (anything else). A sketch in hand
    /// is dropped. True if a tool is now in hand.
    pub fn tool(&mut self, kind: &str) -> bool {
        let made = match kind {
            "fence" => Some((Kind::Line, Job::Fence)),
            "dimension" => Some((Kind::Line, Job::Dim)),
            "text" => Some((Kind::Point, Job::Text(String::new()))),
            "redline" => Some((Kind::Line, Job::Ink)),
            k => kind_of(k).map(|k| (k, Job::Make)),
        };
        self.tool = made.map(|(kind, job)| Tool { kind, job, pts: Vec::new(), hover: None, held: None });
        self.editing = None;
        self.snapped = None;
        self.snap_name = None;
        self.sync_sketch();
        self.tool.is_some()
    }

    /// The pointer moved with a tool in hand.
    pub fn tool_move(&mut self, x: f64, y: f64) {
        if self.tool.is_none() {
            return;
        }
        let aim = self.aim(x, y);
        self.tool_move_to(aim);
    }

    /// The same from a place on the ground (world feet) rather than on the
    /// view — a pointer over a drawing sheet laid out flat. What is drawn
    /// within `reach_ft` is snapped to; a reach of 0 is that place exactly.
    pub fn tool_move_world(&mut self, x: f64, y: f64, reach_ft: f64) {
        if self.tool.is_some() && x.is_finite() && y.is_finite() {
            let aim = self.aim_world([x, y], reach_ft);
            self.tool_move_to(Some(aim));
        }
    }

    /// A click at a place on the ground (world feet): as `tool_click` answers.
    /// With a reach of 0 the point is exactly where it was said to be — a
    /// point typed in — with no snap and no bearing.
    pub fn tool_click_world(&mut self, x: f64, y: f64, reach_ft: f64) -> f64 {
        if !(x.is_finite() && y.is_finite()) {
            return -1.0;
        }
        let aim = self.aim_world([x, y], reach_ft);
        self.tool_click_to(Some(aim))
    }

    /// A drawing sheet's picture, for a page that shows it flat: `{"chunk":
    /// pack key of its image, "rect": [x0, y0, x1, y1] world feet, "size":
    /// [w, h] pixels}`, north up; empty for a layer that is not one.
    pub fn picture_of(&self, id: &str) -> String {
        self.layers.find(id).and_then(|i| self.layers.list[i].decl.picture.as_ref()).map_or(String::new(), |p| serde_json::json!({ "chunk": p.chunk, "rect": p.rect, "size": p.size }).to_string())
    }
}

impl Engine {
    fn tool_move_to(&mut self, aim: Option<Aim>) {
        let (at, held) = (aim.as_ref().map(|a| a.at), aim.as_ref().and_then(|a| a.held));
        let snapped = aim.as_ref().and_then(|a| a.snap.as_ref().map(|s| (a.at, s.0)));
        self.snap_name = aim.and_then(|a| a.snap.map(|s| s.1));
        if let Some(t) = self.tool.as_mut() {
            t.held = held;
            if t.hover != at || self.snapped.map(|p| (p, self.snap_kind)) != snapped {
                t.hover = at;
                self.snapped = snapped.map(|s| s.0);
                self.snap_kind = snapped.map_or(self.snap_kind, |s| s.1);
                self.sync_sketch();
            }
        }
    }

    fn aim_world(&self, p: [f64; 2], reach_ft: f64) -> Aim {
        match (self.snap && reach_ft > 0.0).then(|| self.snap_at(p, reach_ft, reach_ft / SNAP_PX)).flatten() {
            Some((at, kind, words)) => Aim { at, snap: Some((kind, words)), held: None },
            None => Aim { at: p, snap: None, held: None },
        }
    }

    fn tool_click_to(&mut self, aim: Option<Aim>) -> f64 {
        let Some(at) = aim.map(|a| a.at) else { return -1.0 };
        let Some(t) = self.tool.as_mut() else { return -1.0 };
        // the point is placed: the pointer is held to nothing until it moves again
        t.held = None;
        match &t.job {
            Job::Ink => return -1.0,
            Job::Text(words) => {
                let id = self.work.add_note("", &[at], Note::Text { text: words.clone(), size_ft: TEXT_FT });
                self.sync_work();
                return id.map_or(-1.0, |i| i as f64);
            }
            // both its points are down: this click says where its line stands
            Job::Dim if t.pts.len() == 2 => {
                let (a, b) = (t.pts[0], t.pts[1]);
                let id = self.work.add_note("", &[a, b], Note::Dim { off: dim_off(a, b, at) });
                let t = self.tool.as_mut().unwrap();
                t.pts.clear();
                t.hover = None;
                self.sync_sketch();
                self.sync_work();
                return id.map_or(-1.0, |i| i as f64);
            }
            Job::Op(..) => {
                // the click is where the pointer is: done there if that is enough, else a point of the operation
                t.hover = Some(at);
                if let Some(id) = self.op_done() {
                    return id as f64;
                }
                let t = self.tool.as_mut().unwrap();
                let wants = match t.job {
                    Job::Op(Op::Offset, ..) => 0,
                    _ => 1,
                };
                if t.pts.len() < wants {
                    t.pts.push(at);
                }
                self.sync_sketch();
                return 0.0;
            }
            _ => {}
        }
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

    /// A tool's account of itself, with what the pointer is aimed at added:
    /// what it has snapped to and of what kind, and the bearing it is held to.
    fn aimed(&self, mut o: serde_json::Value) -> String {
        let snapped = self.snap_name.as_ref().filter(|_| self.snapped.is_some());
        o["snap"] = serde_json::json!(snapped);
        o["snap_kind"] = serde_json::json!(snapped.map(|_| self.snap_kind.word()));
        // degrees counter-clockwise from east, as an angle typed is read
        o["held"] = serde_json::json!(self.tool.as_ref().and_then(|t| t.held).map(|h| format!("{:.0}° · {}", h[0], length_text(h[1]))));
        o.to_string()
    }
}

#[wasm_bindgen]
impl Engine {
    /// A click with a tool in hand: a point on the ground under it. Returns the
    /// id of the feature it made (the point tool makes one at once), 0 when it
    /// placed a point of a sketch, -1 when there was no ground under it.
    pub fn tool_click(&mut self, x: f64, y: f64) -> f64 {
        let aim = self.aim(x, y);
        self.tool_click_to(aim)
    }

    /// The words the text tool places at the next click.
    pub fn tool_words(&mut self, words: &str) -> bool {
        match self.tool.as_mut() {
            Some(t) if matches!(t.job, Job::Text(_)) && !words.trim().is_empty() => {
                t.job = Job::Text(words.trim().to_string());
                true
            }
            _ => false,
        }
    }

    /// Do something to a feature already made: `"move"` and `"copy"` (a base
    /// point, then where it goes), `"rotate"` (a centre, then a direction —
    /// or `value` degrees, counter-clockwise, at the centre clicked),
    /// `"mirror"` (two points of the mirror line; the feature is kept and its
    /// mirror image added) and `"offset"` (a copy `value` feet to the side
    /// clicked — or, with no value, through the point clicked). The points are
    /// given with `tool_move` and `tool_click`, whose answer is the id of the
    /// feature changed or made; the tool is then put down. A raindrop's run is
    /// only copied, and so is a feature that is locked; a point has no offset.
    /// True if the operation is in hand.
    pub fn op(&mut self, what: &str, id: f64, value: f64) -> bool {
        let able = Op::of(what).zip(self.work.get(id as u64)).filter(|(op, f)| match op {
            Op::Move | Op::Rotate => f.flow.is_none() && !f.locked,
            Op::Offset => f.kind != Kind::Point && f.flow.is_none() && !matches!(f.note.as_deref(), Some(Note::Dim { .. })),
            _ => true,
        });
        self.tool = able.map(|(op, f)| Tool { kind: Kind::Line, job: Job::Op(op, f.id, value), pts: Vec::new(), hover: None, held: None });
        self.editing = None;
        self.snapped = None;
        self.snap_name = None;
        self.sync_sketch();
        self.tool.is_some()
    }

    /// Take a line or an area apart into its edges. Answers how many (0: nothing to take apart).
    pub fn work_explode(&mut self, id: f64) -> f64 {
        let n = self.work.explode(id as u64);
        if n > 0 {
            self.editing = None;
            self.sync_sketch();
            self.sync_work();
        }
        n as f64
    }

    /// Join a line with the lines whose ends meet its ends (and theirs in
    /// turn). Answers how many lines went into it: 1 when nothing met it, 0
    /// when it is not a line to join.
    pub fn work_join(&mut self, id: f64) -> f64 {
        // ends that were snapped together are the same point; ends set down by eye are within a few pixels
        let tol = (3.0 * self.rig.cam.ft_per_px() * self.scale).clamp(0.05, 2.0);
        let n = self.work.join(id as u64, tol);
        if n > 1 {
            self.editing = None;
            self.sync_sketch();
            self.sync_work();
        }
        n as f64
    }

    /// Say what is planned on a feature, change it, or (an empty string) take
    /// it away: `{"pad": {"z", "ratio", "grade_pct", "grade_dir"}}` on an
    /// area, `{"sections": {"interval", "width", "against"}}` on a line. One edit.
    pub fn work_plan(&mut self, id: f64, plan: &str) -> bool {
        let plan = if plan.trim().is_empty() {
            None
        } else {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(plan) else { return false };
            let num = |o: &serde_json::Value, k: &str, d: f64| o[k].as_f64().unwrap_or(d);
            match (v.get("pad"), v.get("sections")) {
                (Some(p), None) => Some(Note::Pad { z: num(p, "z", f64::NAN), ratio: num(p, "ratio", 3.0), grade_pct: num(p, "grade_pct", 0.0), grade_dir: num(p, "grade_dir", 0.0) }),
                (None, Some(x)) => Some(Note::Sections { interval: num(x, "interval", 50.0), width: num(x, "width", 200.0), against: x["against"].as_str().filter(|a| !a.is_empty()).map(String::from) }),
                _ => return false,
            }
        };
        let done = self.work.set_plan(id as u64, plan);
        if done {
            self.sync_work();
        }
        done
    }

    /// Change a dimension's stand-off (feet to the right of the way its points run).
    pub fn work_set_dim(&mut self, id: f64, off: f64) -> bool {
        let done = self.work.set_note(id as u64, Note::Dim { off });
        if done {
            self.sync_work();
        }
        done
    }

    /// Change the words of a text.
    pub fn work_set_text(&mut self, id: f64, words: &str) -> bool {
        let size_ft = match self.work.get(id as u64).and_then(|f| f.note.as_deref()) {
            Some(Note::Text { size_ft, .. }) => *size_ft,
            _ => return false,
        };
        let done = self.work.set_note(id as u64, Note::Text { text: words.trim().to_string(), size_ft });
        if done {
            self.sync_work();
        }
        done
    }

    /// The pointer went down with the redline tool in hand: a stroke begins.
    pub fn ink_start(&mut self, x: f64, y: f64) -> bool {
        let at = self.ground_under(x, y);
        match (self.tool.as_mut(), at) {
            (Some(t), Some(at)) if t.job == Job::Ink => {
                t.pts = vec![at];
                self.sync_sketch();
                true
            }
            _ => false,
        }
    }

    /// The pointer moved with a stroke begun: the stroke follows it.
    pub fn ink_to(&mut self, x: f64, y: f64) {
        let Some(at) = self.ground_under(x, y) else { return };
        // a point a pixel and a half: finer than that is the hand's tremor, not the stroke
        let least = 1.5 * self.rig.cam.ft_per_px() * self.scale;
        if let Some(t) = self.tool.as_mut().filter(|t| t.job == Job::Ink && !t.pts.is_empty()) {
            if t.pts.last().is_some_and(|p| (p[0] - at[0]).hypot(p[1] - at[1]) >= least) {
                t.pts.push(at);
                self.sync_sketch();
            }
        }
    }

    /// The pointer came up: the stroke is kept, with no more points than its
    /// shape needs. Answers its id, or -1 if it was not long enough to be one.
    pub fn ink_end(&mut self) -> f64 {
        let tol = 0.75 * self.rig.cam.ft_per_px() * self.scale;
        let Some(t) = self.tool.as_mut().filter(|t| t.job == Job::Ink) else { return -1.0 };
        let pts = draft::simplify(&std::mem::take(&mut t.pts), tol);
        let id = self.work.add_note("", &pts, Note::Ink);
        self.sync_sketch();
        if id.is_some() {
            self.sync_work();
        }
        id.map_or(-1.0, |i| i as f64)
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
        if !matches!(t.job, Job::Make | Job::Fence) {
            return -1.0;
        }
        let (kind, fence, pts) = (t.kind, t.job == Job::Fence, std::mem::take(&mut t.pts));
        let id = if fence { self.work.add_fence("", &pts, Fence::default()) } else { self.work.add(kind, "", &pts) };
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

    /// The tool in hand, as the page shows it: `{kind, points, text, detail,
    /// snap, snap_kind, held}`, or `null` with none. `text` is the measurement
    /// so far with the pointer as the next point. `snap` is what the pointer
    /// has snapped to, in words ("midpoint of Distance 2"), and `snap_kind`
    /// its kind in one (`point`, `end`, `intersection`, `midpoint`,
    /// `perpendicular`, `nearest`); `held` is the bearing the pointer is held
    /// to and how far along it ("45° · 212.1 ft"). Each is null when it is not so.
    pub fn tool_state(&self) -> String {
        if let Some(e) = &self.editing {
            let name = self.work.get(e.id).map_or(String::new(), |f| f.name.clone());
            let m = self.measured(e.kind, &e.pts);
            let text = match e.kind {
                Kind::Line => length_text(m.length),
                Kind::Area => area_said(&m),
                Kind::Point => m.z0.map_or(String::new(), elev_text),
            };
            return self.aimed(serde_json::json!({ "kind": "edit", "points": e.pts.len(), "text": text, "detail": name }));
        }
        let Some((kind, pts)) = self.in_hand() else { return "null".into() };
        let placed = self.tool.as_ref().map_or(0, |t| t.pts.len());
        // drafting and operations say what they are, what they read, and what they want next
        if let Some(t) = self.tool.as_ref().filter(|t| !matches!(t.job, Job::Make | Job::Fence)) {
            let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            let (word, text, detail): (&str, String, String) = match &t.job {
                Job::Dim => ("dimension", if pts.len() >= 2 { length_text(far(pts[0], pts[1])) } else { String::new() }, ["first point", "second point", "where its line stands"][placed.min(2)].into()),
                Job::Text(w) => ("text", w.clone(), if w.is_empty() { "the words".into() } else { "where".into() }),
                Job::Ink => ("redline", String::new(), String::new()),
                Job::Op(op, id, value) => {
                    let name = self.work.get(*id).map_or(String::new(), |f| f.name.clone());
                    let (text, want) = match (op, placed, t.hover) {
                        (Op::Move | Op::Copy, 0, _) => (String::new(), "base point"),
                        (Op::Move | Op::Copy, _, Some(h)) => (length_text(far(t.pts[0], h)), "to"),
                        (Op::Rotate, _, _) if value.is_finite() => (angle_text(value.to_radians()), "about"),
                        (Op::Rotate, 0, _) => (String::new(), "about"),
                        (Op::Rotate, _, Some(h)) => (angle_text((h[1] - t.pts[0][1]).atan2(h[0] - t.pts[0][0])), "direction"),
                        (Op::Mirror, 0, _) => (String::new(), "first point of the mirror line"),
                        (Op::Mirror, _, _) => (String::new(), "second point"),
                        (Op::Offset, _, _) if value.is_finite() => (length_text(value.abs()), "which side"),
                        (Op::Offset, _, Some(h)) => (self.work.get(*id).map_or(String::new(), |f| length_text(draft::distance_to(&f.pts, f.kind == Kind::Area, h))), "through"),
                        _ => (String::new(), ""),
                    };
                    return self.aimed(serde_json::json!({ "kind": op.word(), "points": placed, "text": text, "detail": format!("{name} · {want}"), "of": id }));
                }
                _ => unreachable!("measurements are below"),
            };
            return self.aimed(serde_json::json!({ "kind": word, "points": placed, "text": text, "detail": detail }));
        }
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
            Kind::Area if pts.len() >= 3 && m.crosses.is_some() => (area_said(&m), format!("{} around", length_text(m.length))),
            Kind::Area if pts.len() >= 3 => (area_text(m.area), format!("{} sq ft · {} around", coord_text(m.area), length_text(m.length))),
            Kind::Area if pts.len() == 2 => (length_text(m.length), String::new()),
            _ => (String::new(), String::new()),
        };
        let kind = if self.tool.as_ref().is_some_and(|t| t.job == Job::Fence) { "fence" } else { word(kind) };
        self.aimed(serde_json::json!({ "kind": kind, "points": placed, "text": text, "detail": detail }))
    }

    /// How blunt the pointer is: 1 for a mouse or a pen's tip, about 2 for a
    /// fingertip (clamped to 1..3). Every nearness that is measured in pixels —
    /// taking hold of a point, being on a line, snapping to a vertex, being on
    /// a feature under a pick — is that many times as wide. The page says it
    /// event by event: a finger and a mouse on one screen each get their own.
    pub fn set_finger(&mut self, scale: f64) {
        self.finger = if scale.is_finite() { scale.clamp(1.0, 3.0) } else { 1.0 };
    }

    /// Snap to what is drawn — its points, crossings and midpoints, the
    /// perpendicular to it and the nearest point of it — (on by default), or
    /// do not.
    pub fn set_snap(&mut self, on: bool) {
        self.snap = on;
        if !on && self.snapped.take().is_some() {
            self.snap_name = None;
            self.sync_sketch();
        }
    }

    /// Hold the pointer to a bearing from the last point placed (off by
    /// default): the next point is on the nearest of the rays fifteen degrees
    /// apart — east, north and the 45s among them — unless something drawn
    /// is snapped to. It is read at the next `tool_move` or `tool_click`:
    /// switched off, the sketch stays where it was aimed until then.
    pub fn set_ortho(&mut self, on: bool) {
        self.ortho = on;
    }

    /// Where the next point is measured from, and where the pointer aims:
    /// `[x, y]` of the last point placed (an operation's base point), then —
    /// when the pointer is on the ground — the `[x, y]` it aims at, world
    /// feet. Empty when the tool has no point to measure from. What a point
    /// typed in relative to the last one is worked out from.
    pub fn tool_anchor(&self) -> Vec<f64> {
        let Some(a) = self.anchor() else { return Vec::new() };
        let mut out = a.to_vec();
        out.extend(self.tool.as_ref().and_then(|t| t.hover).into_iter().flatten());
        out
    }

    /// The points of the shape in hand that have been placed, and not where the pointer is.
    pub fn tool_placed(&self) -> Vec<f64> {
        self.tool.as_ref().map_or(Vec::new(), |t| t.pts.iter().flatten().copied().collect())
    }
    /// The sketch in hand as it would be drawn: `[x, y]` of each point placed,
    /// then of where the pointer aims, world feet. Empty with no sketch in
    /// hand. A sheet laid out flat draws the sketch from this: the view's own
    /// drawing of it is on the ground, which the sheet's panel covers.
    pub fn tool_points(&self) -> Vec<f64> {
        self.in_hand().map_or(Vec::new(), |(_, pts)| pts.into_iter().flatten().collect())
    }

    /// Change the shape of one of the user's features (its id), or stop (a
    /// negative id). Any tool in hand is put down. True if a feature is now
    /// being changed: a raindrop's run is not, nor a feature that is locked.
    pub fn edit(&mut self, id: f64) -> bool {
        self.tool = None;
        self.snapped = None;
        self.snap_name = None;
        self.editing = (id >= 0.0).then(|| self.work.get(id as u64)).flatten().filter(|f| f.flow.is_none() && !f.locked).map(|f| Editing { id: f.id, kind: f.kind, pts: f.pts.clone(), grabbed: None, moved: false });
        self.sync_sketch();
        self.editing.is_some()
    }

    /// The id of the feature being changed, or -1.
    pub fn editing(&self) -> f64 {
        self.editing.as_ref().map_or(-1.0, |e| e.id as f64)
    }

    /// A press while a feature is being changed: true if it took hold of one of its points.
    pub fn edit_grab(&mut self, x: f64, y: f64) -> bool {
        let h = self.handle_under(x, y);
        if let Some(e) = self.editing.as_mut() {
            e.grabbed = h;
            e.moved = false;
        }
        h.is_some()
    }

    /// The pointer moved with a point in the hand.
    pub fn edit_drag(&mut self, x: f64, y: f64) {
        let Some(i) = self.editing.as_ref().and_then(|e| e.grabbed) else { return };
        let Some(Aim { at, snap, .. }) = self.aim(x, y) else { return };
        self.snapped = snap.is_some().then_some(at);
        self.snap_kind = snap.as_ref().map_or(self.snap_kind, |s| s.0);
        self.snap_name = snap.map(|s| s.1);
        let e = self.editing.as_mut().unwrap();
        e.pts[i] = at;
        e.moved = true;
        self.sync_sketch();
    }

    /// The hand let go: the feature takes its new shape (one edit). True if it changed.
    pub fn edit_drop(&mut self) -> bool {
        let Some(e) = self.editing.as_mut() else { return false };
        let (id, pts, moved) = (e.id, e.pts.clone(), e.moved && e.grabbed.is_some());
        e.grabbed = None;
        e.moved = false;
        self.snapped = None;
        self.snap_name = None;
        let done = moved && self.work.reshape(id, &pts);
        self.sync_work();
        self.sync_sketch();
        done
    }

    /// A double-click while a feature is being changed: on one of its points,
    /// the point is taken out (if the feature can spare it); on its line, a
    /// point is put in there. True if the feature changed.
    pub fn edit_double(&mut self, x: f64, y: f64) -> bool {
        let Some((id, kind, mut pts)) = self.editing.as_ref().map(|e| (e.id, e.kind, e.pts.clone())) else { return false };
        if let Some(i) = self.handle_under(x, y) {
            if pts.len() <= fewest(kind) {
                return false;
            }
            pts.remove(i);
        } else {
            let Some(p) = self.ground_under(x, y) else { return false };
            let ft_px = self.rig.cam.ft_per_px() * self.scale;
            let Some((i, q, _)) = nearest_on_path(kind, &pts, p).filter(|n| n.2 <= ON_LINE_PX * self.finger * ft_px) else { return false };
            pts.insert(i + 1, q);
        }
        let done = self.work.reshape(id, &pts);
        self.sync_work();
        done
    }

    /// What the user has made: `[{id, kind, name, text, rows}]` (a fence also
    /// `fence`: its line and how its section is cut), in the order of
    /// the layer `mywork/features` (a feature's place here is its feature
    /// number there). `rows` is its card, a `[label, value]` a fact. How each
    /// is kept is with it: `colour` (`"#RRGGBB"`, or null for one drawn as
    /// its kind is), `hidden`, `locked`, `folder` (its name, or null) and
    /// `class` (its kind's place among the layer's classes).
    pub fn work(&self) -> String {
        let out: Vec<serde_json::Value> = self
            .work
            .features()
            .iter()
            .map(|f| {
                let m = self.measured(f.kind, &f.pts);
                let fact = |k: &str, v: String| [k.to_string(), v];
                let (kind, rows) = match (&f.flow, &f.fence, f.note.as_deref()) {
                    (Some(flow), ..) => ("raindrop", run_rows(flow)),
                    // a fence's card is the page's: it is made from the logs, which the engine does not hold
                    (None, Some(_), _) => ("fence", Vec::new()),
                    (None, None, Some(Note::Dim { off })) => ("dimension", vec![fact("Length", length_text(m.length)), fact("Stands off", if *off == 0.0 { "on its points".into() } else { format!("{} to the {}", length_text(off.abs()), if *off > 0.0 { "right" } else { "left" }) })]),
                    (None, None, Some(Note::Text { text, .. })) => ("text", vec![fact("Text", text.clone()), fact("Easting", coord_text(f.pts[0][0])), fact("Northing", coord_text(f.pts[0][1]))]),
                    (None, None, Some(Note::Ink)) => ("redline", vec![fact("Length", length_text(m.length))]),
                    (None, None, Some(Note::Photo { taken, source, .. })) => ("photo", vec![
                        fact("Placed", match source.as_str() { "exif" => "from the photograph's own GPS tag", "device" => "where the device was", _ => "where the view was looking" }.into()),
                        fact("Taken", taken.clone().unwrap_or_else(|| "not recorded".into())),
                        fact("Ground", m.z0.map_or("no ground here".into(), elev_text)),
                        fact("Easting", coord_text(f.pts[0][0])),
                        fact("Northing", coord_text(f.pts[0][1])),
                    ]),
                    (None, None, _) => (word(f.kind), rows(f.kind, &f.pts, &m)),
                };
                // what a table said of it follows what the ground says
                let mut rows = rows;
                rows.extend(f.attrs.iter().map(|(k, v)| [k.clone(), v.clone()]));
                let mut o = serde_json::json!({ "id": f.id, "kind": kind, "name": f.name, "text": label(f, &m), "rows": rows, "at": f.pts[0], "colour": f.colour, "hidden": f.hidden, "locked": f.locked, "folder": f.folder, "class": class_of(f) });
                // what can be done to it: the page offers these and no others (a locked feature is copied, and that is all)
                let plain = f.flow.is_none() && f.fence.is_none() && !matches!(f.note.as_deref(), Some(Note::Dim { .. } | Note::Text { .. } | Note::Ink | Note::Photo { .. }));
                let mut can: Vec<&str> = vec!["copy", "mirror"];
                if f.flow.is_none() && !f.locked {
                    can.extend(["move", "rotate"]);
                }
                if f.kind != Kind::Point && f.flow.is_none() && !matches!(f.note.as_deref(), Some(Note::Dim { .. })) {
                    can.push("offset");
                }
                if !f.locked && ((f.kind == Kind::Area && plain) || (f.kind == Kind::Line && f.pts.len() > 2 && (plain || f.note.as_deref() == Some(&Note::Ink)))) {
                    can.push("explode");
                }
                if !f.locked && f.kind == Kind::Line && (plain || f.note.as_deref() == Some(&Note::Ink)) {
                    can.push("join");
                }
                o["can"] = serde_json::json!(can);
                // a line's own points, for what is worked along it; and what is planned on a feature
                if f.kind == Kind::Line && f.flow.is_none() && f.fence.is_none() {
                    o["pts"] = serde_json::json!(f.pts);
                }
                match f.note.as_deref() {
                    Some(Note::Pad { z, ratio, grade_pct, grade_dir }) => o["pad"] = serde_json::json!({ "z": z, "ratio": ratio, "grade_pct": grade_pct, "grade_dir": grade_dir }),
                    Some(Note::Sections { interval, width, against }) => o["sections"] = serde_json::json!({ "interval": interval, "width": width, "against": against }),
                    _ => {}
                }
                if let Some(x) = &f.fence {
                    o["fence"] = serde_json::json!({ "pts": f.pts, "swath_ft": x.swath_ft, "ve": x.ve, "through": x.through });
                }
                o
            })
            .collect();
        serde_json::Value::Array(out).to_string()
    }

    /// Show the water of an analysis at one level: `{"rings": [[[x, y]…]…],
    /// "label": "…", "marks": [{"x", "y", "name"}…]}` — the water's outline at
    /// that level (rings inside rings are islands), what to call it, and the
    /// ways out to mark. It is drawn with the raindrops' ponds, and is not kept:
    /// an empty string takes it away. False for anything that is not one.
    pub fn set_stage(&mut self, json: &str) -> bool {
        let stage = if json.trim().is_empty() { None } else { Stage::from_json(json) };
        let ok = json.trim().is_empty() || stage.is_some();
        if ok {
            self.stage = stage;
            self.sync_work();
        }
        ok
    }

    /// Keep a shape worked out elsewhere as the user's own: `kind` is `"area"`
    /// or `"distance"`, `pts` flat (`[x, y, …]`), and it is named `word` and
    /// the next number ("Pile boundary 2"). Answers its id, 0 if the points do
    /// not make one.
    pub fn work_add(&mut self, kind: &str, pts: &[f64], word: &str) -> f64 {
        let pts: Vec<[f64; 2]> = pts.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        let Some(kind) = kind_of(kind).filter(|_| !word.trim().is_empty() && pts.iter().flatten().all(|v| v.is_finite())) else { return 0.0 };
        match self.work.add_as(kind, word, &pts) {
            Some(id) => {
                self.sync_work();
                id as f64
            }
            None => 0.0,
        }
    }

    /// Keep several areas worked out together (the canopy stands traced inside
    /// an area) as ONE edit, one undo taking them all back: `json` is
    /// `[{"name", "pts": [[x, y], …], "attrs": [[key, value], …]}, …]` (a
    /// number in `attrs` is kept as it is written), and the edit is said
    /// "add N `word`". Answers how many were added, 0 (and no edit) for none.
    pub fn work_add_areas(&mut self, json: &str, word: &str) -> f64 {
        let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else { return 0.0 };
        let text = |v: &serde_json::Value| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let items = list
            .iter()
            .map(|it| {
                let pts = it["pts"].as_array().map(|a| a.iter().map(|p| [p[0].as_f64().unwrap_or(f64::NAN), p[1].as_f64().unwrap_or(f64::NAN)]).collect()).unwrap_or_default();
                let attrs = it["attrs"].as_array().map(|a| a.iter().filter_map(|kv| Some((kv[0].as_str()?.to_string(), text(kv.get(1)?)))).collect()).unwrap_or_default();
                (it["name"].as_str().unwrap_or("").to_string(), pts, attrs)
            })
            .collect();
        let n = self.work.add_areas(items, word);
        if n > 0 {
            self.sync_work();
        }
        n as f64
    }

    /// Keep a photograph at a place: its picture as a data URL, when it says
    /// it was taken (empty: it does not say), and how it was placed (`exif`,
    /// `device` or `tap`). Answers its id, 0 if it is not one.
    pub fn work_add_photo(&mut self, x: f64, y: f64, img: &str, taken: &str, source: &str) -> f64 {
        if !(x.is_finite() && y.is_finite()) {
            return 0.0;
        }
        let note = Note::Photo { img: img.to_string(), taken: Some(taken.trim().to_string()).filter(|t| !t.is_empty()), source: source.to_string() };
        match self.work.add_note("", &[[x, y]], note) {
            Some(id) => {
                self.sync_work();
                id as f64
            }
            None => 0.0,
        }
    }

    /// A photograph's picture (a data URL); empty for anything else.
    pub fn work_photo(&self, id: f64) -> String {
        match self.work.get(id as u64).and_then(|f| f.note.as_deref()) {
            Some(Note::Photo { img, .. }) => img.clone(),
            _ => String::new(),
        }
    }

    /// A longitude and latitude as world feet: the State Plane projection itself.
    pub fn to_plane(&self, lon: f64, lat: f64) -> Vec<f64> {
        plane::from_lonlat(lon, lat).to_vec()
    }

    /// World feet as `[longitude, latitude]`.
    pub fn to_lonlat(&self, x: f64, y: f64) -> Vec<f64> {
        plane::to_lonlat(x, y).to_vec()
    }

    /// Keep a raindrop's run: `{"pts": [[x, y]…], "flow": {…}}` as the trace
    /// answered it (`sbmm_core::work::Flow`). Answers its id, 0 if it is not a run.
    pub fn work_add_flow(&mut self, run: &str) -> f64 {
        let Ok(mut r) = serde_json::from_str::<serde_json::Value>(run) else { return 0.0 };
        let (Ok(pts), Ok(flow)) = (serde_json::from_value::<Vec<[f64; 2]>>(r["pts"].take()), serde_json::from_value::<Flow>(r["flow"].take())) else { return 0.0 };
        // a run that comes with a name (a what-if says what it assumes) is made under it: one edit, not two
        let name = r["name"].as_str().unwrap_or("").to_string();
        match self.work.add_flow(&name, &pts, flow) {
            Some(id) => {
                self.sync_work();
                id as f64
            }
            None => 0.0,
        }
    }

    /// Cut a fence differently: its swath (feet either side of its line) and
    /// how many times larger heights are drawn than distances. One edit.
    pub fn work_set_fence(&mut self, id: f64, swath_ft: f64, ve: f64) -> bool {
        let done = self.work.set_fence(id as u64, swath_ft, ve);
        if done {
            self.sync_work();
        }
        done
    }

    /// Keep a fence through named places: `pts` flat (`[x, y, …]`), in the
    /// order of `names`. Its section takes those holes and no others. Answers
    /// its id, 0 if the points do not make a line.
    pub fn work_add_fence(&mut self, pts: &[f64], names: Vec<String>, name: &str) -> f64 {
        let pts: Vec<[f64; 2]> = pts.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        match self.work.add_fence(name, &pts, Fence { through: names, ..Fence::default() }) {
            Some(id) => {
                self.sync_work();
                id as f64
            }
            None => 0.0,
        }
    }

    /// Whether what the user has made is measured on the finest ground there is:
    /// false while some of it is still coming. (It is asked for with the rest,
    /// after what the view wants, and the measures are said again when it is in.)
    pub fn work_sure(&self) -> bool {
        self.world.as_ref().is_none_or(|w| w.sources.iter().all(|s| s.under.sure()))
    }

    /// The ground at a place (world feet), as the view has it now; NaN where
    /// there is none. What a line's profile is made of.
    pub fn ground_at(&self, x: f64, y: f64) -> f64 {
        self.world.as_ref().and_then(|w| Lands(&w.sources, 1.0).height(x, y)).unwrap_or(f64::NAN)
    }

    /// Delete a feature. False for one that is locked: it stays.
    pub fn work_remove(&mut self, id: f64) -> bool {
        let done = self.work.remove(id as u64);
        if done {
            self.sync_work();
        }
        done
    }

    /// Remove several features as one edit (one undo puts them all back),
    /// said as "delete N `word`". A locked one stays. Answers how many went.
    pub fn work_remove_many(&mut self, ids: &[f64], word: &str) -> f64 {
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        let n = self.work.remove_many(&ids, word);
        if n > 0 {
            self.sync_work();
        }
        n as f64
    }

    /// Clear all: everything the user has made goes, locked or not, as one
    /// edit — one undo brings all of it back as it was kept. Answers how many went.
    pub fn work_clear(&mut self) -> f64 {
        let n = self.work.clear();
        if n > 0 {
            self.sync_work();
        }
        n as f64
    }

    /// Hide features (by id) or show them again, as one edit. A hidden
    /// feature is kept and is not on the view: not drawn, not named, not
    /// picked, not snapped to. Answers how many changed.
    pub fn work_set_hidden(&mut self, ids: &[f64], hidden: bool) -> f64 {
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        self.kept(|w| w.set_hidden(&ids, hidden))
    }

    /// Lock features or unlock them, as one edit. A locked feature is drawn
    /// and picked like any other, and is not reshaped, moved or deleted.
    pub fn work_set_locked(&mut self, ids: &[f64], locked: bool) -> f64 {
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        self.kept(|w| w.set_locked(&ids, locked))
    }

    /// Give features a colour of their own (`"#rrggbb"`), or their kind's
    /// again (`""`), as one edit. Its line, its fill, its symbol and its name
    /// on the view are drawn in it.
    pub fn work_set_colour(&mut self, ids: &[f64], colour: &str) -> f64 {
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        self.kept(|w| w.set_colour(&ids, (!colour.trim().is_empty()).then_some(colour)))
    }

    /// Put features in a folder (it is there once something is in it), or
    /// take them out of theirs (`""`), as one edit.
    pub fn work_set_folder(&mut self, ids: &[f64], folder: &str) -> f64 {
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        self.kept(|w| w.set_folder(&ids, (!folder.trim().is_empty()).then_some(folder)))
    }

    /// Do one thing to a whole folder, as one edit said of the folder:
    /// `"hide"`, `"show"`, `"lock"`, `"unlock"`, `"rename"` (to `value`) or
    /// `"ungroup"` (the folder goes; what was in it stays, loose). Answers how
    /// many features changed.
    pub fn work_folder(&mut self, name: &str, what: &str, value: &str) -> f64 {
        let to = match what {
            "hide" => Folder::Hidden(true),
            "show" => Folder::Hidden(false),
            "lock" => Folder::Locked(true),
            "unlock" => Folder::Locked(false),
            "rename" => Folder::Rename(value.to_string()),
            "ungroup" => Folder::Ungroup,
            _ => return 0.0,
        };
        self.kept(|w| w.folder(name, to))
    }

    /// One of the user's features as the view is drawing it now, read from
    /// the layer and not from the store: `{"on": is anything of it on the
    /// view, "class": the class it is drawn in, "colour": "#RRGGBB" if it is
    /// drawn in a colour of its own, else null}`; empty for one that is not there.
    pub fn work_drawn(&self, id: f64) -> String {
        let at = self.work.features().iter().position(|f| f.id == id as u64);
        let drawn = at.zip(self.layers.find(layers::WORK)).and_then(|(k, i)| self.layers.drawn_as(i, k as u32));
        drawn.map_or(String::new(), |(class, tint, parts)| serde_json::json!({ "on": parts > 0, "class": class, "colour": (tint != 0).then(|| format!("#{tint:06X}")) }).to_string())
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
        profile(&f.pts, &Sure(&w.sources), most.clamp(2, 4000) as usize).into_iter().flatten().collect()
    }

    /// Show a mark on the ground at a place (world feet), or take it away (NaN).
    pub fn mark(&mut self, x: f64, y: f64) {
        let m = (x.is_finite() && y.is_finite()).then_some([x, y]);
        if m != self.marker {
            self.marker = m;
            self.sync_sketch();
        }
    }

    /// Where the device says it is: a longitude and latitude (WGS84) and how
    /// far off it may be, metres. It is drawn as a dot in a circle of that
    /// radius. Answers `[x, y, feet it may be off, feet outside the survey's
    /// box (0 inside)]` in world feet. A NaN takes the dot away.
    pub fn set_position(&mut self, lon: f64, lat: f64, off_m: f64) -> Vec<f64> {
        let at = (lon.is_finite() && lat.is_finite()).then(|| plane::from_lonlat(lon, lat));
        // metres to US survey feet
        let off = if off_m.is_finite() { off_m.max(0.0) * 3937.0 / 1200.0 } else { 0.0 };
        let here = at.map(|p| (p, off));
        if here != self.here {
            self.here = here;
            self.layers.clear_of = here.map(|(p, _)| [p[0], p[1], self.ground_at(p[0], p[1])]).filter(|c| c[2].is_finite());
            self.sync_sketch();
        }
        let Some(p) = at else { return Vec::new() };
        let away = self.world.as_ref().and_then(|w| w.extent).map_or(0.0, |e| (e[0] - p[0]).max(p[0] - e[2]).max(0.0).hypot((e[1] - p[1]).max(p[1] - e[3]).max(0.0)));
        vec![p[0], p[1], off, away]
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
    /// (longitude and latitude), `"geojson-6418"` (State Plane feet,
    /// which is what the measurements are in), `"csv"` or `"dxf"` (a release-12
    /// drawing in State Plane feet). Empty when there is
    /// nothing to write.
    pub fn work_export(&self, what: &str) -> String {
        let Some(w) = self.world.as_ref().filter(|_| !self.work.features().is_empty()) else { return String::new() };
        let ground = Sure(&w.sources);
        match what {
            "geojson" => geojson(self.work.features(), &ground, Some(&plane::to_lonlat)),
            "geojson-6418" => geojson(self.work.features(), &ground, None),
            "csv" => csv(self.work.features(), &ground),
            "dxf" => dxf(self.work.features()),
            _ => String::new(),
        }
    }

    /// What the user has made, as a file to keep.
    pub fn work_session(&self) -> String {
        self.work.session()
    }

    /// Open a file into what is here: this app's session, or the current app's
    /// (`.sbmm.json`). Answers JSON `{"took": n, "left": [[kind, n]…]}`, or
    /// `{"why": "…"}` when the file is not one.
    pub fn work_open(&mut self, json: &str) -> String {
        match self.work.open(json) {
            Ok(o) => {
                if o.took > 0 {
                    self.sync_work();
                }
                serde_json::to_string(&o).unwrap_or_default()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// Open a drawing (an ASCII DXF, State Plane feet) into what is here, as
    /// one edit. `{"took": n, "left": [[kind, n]…]}`, or `{"why": "…"}`.
    pub fn work_open_dxf(&mut self, text: &str, file: &str) -> String {
        match self.work.open_dxf(text, file) {
            Ok(o) => {
                if o.took > 0 {
                    self.sync_work();
                }
                serde_json::to_string(&o).unwrap_or_default()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// Open a table of points (a CSV) into what is here, as one edit: a row a
    /// point of the user's own, with the row's columns. `{"took", "left"}`, or `{"why"}`.
    pub fn work_open_csv(&mut self, text: &str, file: &str) -> String {
        match self.work.open_csv(text, file) {
            Ok(o) => {
                if o.took > 0 {
                    self.sync_work();
                }
                serde_json::to_string(&o).unwrap_or_default()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// The features as a session keeps them, and back. Loading replaces what
    /// is there and starts history again; it answers how many it took.
    pub fn work_json(&self) -> String {
        self.work.to_json()
    }
    /// How many of the things kept here were made by a newer version of this app: they are kept, and not shown.
    pub fn work_unread(&self) -> u32 {
        self.work.unread() as u32
    }
    pub fn work_load(&mut self, json: &str) -> Result<f64, JsValue> {
        let n = self.work.load(json).map_err(|e| JsValue::from_str(&e))?;
        self.sync_work();
        Ok(n as f64)
    }
}
