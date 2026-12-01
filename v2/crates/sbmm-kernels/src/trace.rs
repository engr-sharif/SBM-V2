//! The raindrop as the app runs it: `js/water.js` `traceRun`, the kernel
//! chained across as many windows as the drop needs.
//!
//! One window is one [`flowpath`] run over a square of ONE grid — ±700 ft on a
//! 1-ft grid, ±1,400 ft on the 2-ft — picked by `demAt` at the point the run
//! is at. When the drop leaves the square (`window`), or a pipe carries it out
//! of the square (`conduit`), the run is re-centred on the exit, on whatever
//! grid covers THAT point, for up to [`MAX_HOPS`] windows or [`MAX_LEN`] ft of
//! overland run. Three things are the host's, not the kernel's:
//!
//! * the used-conduit set is carried ACROSS windows: "a conduit is used at
//!   most once per run" is a statement about the run, and a kernel window can
//!   only see itself;
//! * the first vertex of a new window repeats the exit cell of the last one
//!   and is dropped — but a CONDUIT hop reappears at the outlet, which was
//!   never a vertex, so nothing is dropped after one;
//! * the overland length is the SUM of the kernels' per-window lengths, never
//!   measured off the assembled path (which would count each pipe as ground).
//!
//! [`Tracer`] is that loop as a state machine, so a host that receives
//! terrain a window at a time (a web worker) can ask what it must load
//! ([`Tracer::needs`]) and hand over only that. [`trace`] drives it over
//! whole grids. The numbers are kept raw: the app rounds with `toFixed` for
//! its props and cards only, never to compute with.

use crate::flowpath::{flowpath, Conduit, FlowJob, FlowPond, Reason};
use crate::job::{dem_at, grid_spec};
use crate::network::{Network, CAPTURE_FT};
use crate::Grid;

/// Ponds shallower than this are crossed but never reported, ft (the lidar
/// noise floor).
pub const MIN_POND: f64 = 0.25;
/// How flat "the water surface" of a blocked impoundment is, ft.
pub const PLATEAU_TOL: f64 = 0.3;
/// The window half-size on a grid of 1 ft or finer, ft.
pub const HALF_FINE: f64 = 700.0;
/// The window half-size on a coarser grid, ft.
pub const HALF_COARSE: f64 = 1400.0;
/// The most windows one run may use.
pub const MAX_HOPS: usize = 8;
/// The overland length after which a run stops chaining, ft.
pub const MAX_LEN: f64 = 20000.0;

/// What a run assumes (`traceRun`'s `opts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TraceOptions {
    pub min_pond_depth: f64,
    pub plateau_tol: f64,
    /// Whether the storm drains are assumed to work (the master switch). A run
    /// with no network is ground-only whatever this says.
    pub storm: bool,
    /// An impoundment to treat as blocked water.
    pub block_ring: Option<Vec<[f64; 2]>>,
    /// Links this run has already been through (a route's continuation).
    pub used: Vec<usize>,
    /// Links the user has marked broken.
    pub broken: Vec<usize>,
}

impl Default for TraceOptions {
    fn default() -> Self {
        TraceOptions { min_pond_depth: MIN_POND, plateau_tol: PLATEAU_TOL, storm: true,
                       block_ring: None, used: Vec::new(), broken: Vec::new() }
    }
}

/// A conduit leg of the assembled run.
#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    /// Index into [`Network::links`].
    pub link: usize,
    /// The index in [`Trace::pts`] of the vertex the water leaves the ground at.
    pub at: usize,
    pub length_ft: f64,
    pub from: [f64; 2],
    /// `None` where the kernel had no ground (`null` in the app).
    pub from_z: Option<f64>,
    pub to: [f64; 2],
    pub to_z: Option<f64>,
}

/// The run, with the facts `traceRun` puts in the feature's props.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// The path, simplified per window, windows joined.
    pub pts: Vec<[f64; 2]>,
    /// The ground under each vertex (NaN where there is none).
    pub zraw: Vec<f64>,
    /// Every reported pond, in run order; `via` is an index into
    /// [`Network::links`] (not into a window's conduit list).
    pub ponds: Vec<FlowPond>,
    pub legs: Vec<Leg>,
    pub reason: Reason,
    /// The last vertex of the last window's unsimplified path (z NaN on NoData).
    pub end: [f64; 3],
    /// Overland length, ft (the conduit jumps excluded).
    pub length_ft: f64,
    /// Length in pipe, ft.
    pub pipe_ft: f64,
    /// The first surveyed z on the path.
    pub drop_z: Option<f64>,
    /// The last surveyed z on the run.
    pub z_last: Option<f64>,
    /// `drop_z - z_last`.
    pub fall_ft: Option<f64>,
    /// Re-centrings (windows used, less one).
    pub hops: usize,
    pub steps: i64,
    /// The cell size of each grid used, consecutive repeats collapsed (the
    /// app's `grids` list of "1-ft" / "2-ft" labels).
    pub cells: Vec<f64>,
    /// The side of the last window run, ft.
    pub searched_ft: f64,
    /// Whether the storm network was in force for this run.
    pub storm: bool,
    /// Whether a leg ends at the network's `outfall` node.
    pub outfall: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The first window has not been run.
    Start,
    /// A window ended at an exit; the next must find the grid at it.
    /// `conduit`: the exit is a pipe outlet rather than a window edge.
    Next { conduit: bool },
    /// Finished with a run to report.
    Done,
    /// Refused (no terrain under the drop, or a kernel refusal): nothing to report.
    Refused,
}

/// [`trace`] as a resumable state machine. See the module docs.
#[derive(Clone, Debug)]
pub struct Tracer {
    opts: TraceOptions,
    phase: Phase,
    cx: f64,
    cy: f64,
    hops: usize,
    half: f64,
    storm_on: bool,
    used: Vec<usize>,
    pts: Vec<[f64; 2]>,
    zraw: Vec<f64>,
    ponds: Vec<FlowPond>,
    legs: Vec<Leg>,
    reason: Reason,
    end: Option<[f64; 3]>,
    steps: i64,
    z_last: f64,
    length_sum: f64,
    pipe_ft: f64,
    prev_reason: Option<Reason>,
    cells: Vec<f64>,
    outfall: bool,
}

impl Tracer {
    /// A drop at `(x, y)`.
    pub fn new(x: f64, y: f64, opts: TraceOptions) -> Tracer {
        let used = opts.used.clone();
        Tracer {
            opts, phase: Phase::Start, cx: x, cy: y, hops: 0, half: HALF_COARSE, storm_on: false,
            used, pts: Vec::new(), zraw: Vec::new(), ponds: Vec::new(), legs: Vec::new(),
            reason: Reason::Steps, end: None, steps: 0, z_last: f64::NAN, length_sum: 0.0,
            pipe_ft: 0.0, prev_reason: None, cells: Vec::new(), outfall: false,
        }
    }

    /// Whether the run is finished (one way or the other).
    pub fn done(&self) -> bool { matches!(self.phase, Phase::Done | Phase::Refused) }

    /// The ground the next [`advance`](Tracer::advance) may read,
    /// `[x0, y0, x1, y1]`: the COARSE window's square around the point the run
    /// is at. Why that square:
    ///
    /// * `demAt` at the point reads the four nodes around it;
    /// * the window is ±700 or ±1,400 ft depending on which grid `demAt`
    ///   answers, which is not known until it has answered, so the larger is
    ///   taken; `gridSpec` (pad 0) widens it to whole nodes, at most one cell
    ///   beyond each side — inside the 2-cell margin the caller adds;
    /// * the kernel reads nothing but that window;
    /// * the `demAt` at the window's EXIT is deliberately not done in the same
    ///   step: a pipe can discharge anywhere, outside any box chosen before the
    ///   run. It is the first thing the NEXT step does, at the centre of the
    ///   next box. Deferring it changes no answer: it is the same question,
    ///   asked of the same terrain, before anything else is read.
    /// The point the run is at: where the next window is centred.
    pub fn at(&self) -> [f64; 2] {
        [self.cx, self.cy]
    }

    pub fn needs(&self) -> [f64; 4] {
        [self.cx - HALF_COARSE, self.cy - HALF_COARSE, self.cx + HALF_COARSE, self.cy + HALF_COARSE]
    }

    /// Run one window. `stack` is the DEM stack, finest first, in the same
    /// order on every call; each grid need only be populated over
    /// [`needs`](Tracer::needs) plus 2 cells. `net` is the storm network (the
    /// same one on every call), or `None` for a ground-only run. Returns true
    /// when the run is finished.
    pub fn advance(&mut self, stack: &[Grid], net: Option<&Network>) -> bool {
        let dem: &Grid = match self.phase {
            Phase::Done | Phase::Refused => return true,
            Phase::Start => {
                self.storm_on = self.opts.storm && net.is_some();
                match dem_at(stack, self.cx, self.cy) {
                    Some(d) => d,
                    None => { self.phase = Phase::Refused; return true; }
                }
            }
            Phase::Next { conduit } => match dem_at(stack, self.cx, self.cy) {
                Some(d) => { self.hops += 1; d }
                None => {
                    // ran off the surveyed ground; a pipe that discharges
                    // outside the lidar (the Clear Lake outfall is exactly
                    // this) still gets there: the outlet is where the run ends
                    self.reason = Reason::Nodata;
                    if conduit {
                        self.pts.push([self.cx, self.cy]);
                        self.zraw.push(f64::NAN);
                        self.end = Some([self.cx, self.cy, f64::NAN]);
                    }
                    self.phase = Phase::Done;
                    return true;
                }
            },
        };

        let (cx, cy) = (self.cx, self.cy);
        self.half = if dem.cell <= 1.0 { HALF_FINE } else { HALF_COARSE };
        let half = self.half;
        let win = [cx - half, cy - half, cx + half, cy + half];
        let Some(grid) = grid_spec(dem, Some(win), 0) else {
            self.reason = Reason::Nodata;
            self.phase = Phase::Done;
            return true;
        };
        if self.cells.last() != Some(&dem.cell) { self.cells.push(dem.cell); }

        // conduits whose INLET is in this window and that this run has not
        // already been through
        let (cds, ids): (Vec<Conduit>, Vec<usize>) = match net {
            Some(n) if self.storm_on => {
                let used = &self.used;
                let broken = &self.opts.broken;
                n.conduits_for(win, &|k| used.contains(&k) || broken.contains(&k))
            }
            _ => (Vec::new(), Vec::new()),
        };
        let mut job = FlowJob::new(&grid, cx, cy);
        job.min_pond_depth = self.opts.min_pond_depth;
        job.plateau_tol = self.opts.plateau_tol;
        job.block_ring = self.opts.block_ring.clone();
        job.conduits = cds;
        job.capture_ft = net.map_or(CAPTURE_FT, |n| n.capture_ft);
        let r = match flowpath(&job) {
            Ok(r) => r,
            // the app toasts "raindrop failed" and reports nothing
            Err(_) => { self.phase = Phase::Refused; return true; }
        };

        let skip = if !self.pts.is_empty() && self.prev_reason != Some(Reason::Conduit) { 1 } else { 0 };
        let base = self.pts.len() as i64;
        for p in r.pts.iter().skip(skip) {
            self.pts.push([p[0], p[1]]);
            self.zraw.push(p[2]);
        }
        let opt = |v: f64| if v.is_nan() { None } else { Some(v) };
        for lg in &r.legs {
            let link = ids[lg.conduit];
            if !self.used.contains(&link) { self.used.push(link); }
            if let Some(n) = net {
                if n.nodes.get(n.links[link].to).is_some_and(|nd| nd.id == "outfall") { self.outfall = true; }
            }
            self.legs.push(Leg {
                link, at: (base + lg.at - skip as i64) as usize, length_ft: lg.length_ft,
                from: [lg.from[0], lg.from[1]], from_z: opt(lg.from[2]),
                to: [lg.to[0], lg.to[1]], to_z: opt(lg.to[2]),
            });
        }
        self.pipe_ft += r.pipe_ft;
        self.length_sum += r.length_ft;
        for pd in &r.ponds {
            let mut p = pd.clone();
            p.via = pd.via.map(|v| ids[v]);
            self.ponds.push(p);
        }
        self.steps += r.steps as i64;
        self.prev_reason = Some(r.reason);
        self.reason = r.reason;
        self.end = Some(r.end);
        if !r.z_end_ft.is_nan() { self.z_last = r.z_end_ft; }
        if r.reason != Reason::Window && r.reason != Reason::Conduit { self.phase = Phase::Done; return true; }
        if self.hops >= MAX_HOPS - 1 || self.length_sum >= MAX_LEN {
            self.reason = Reason::Steps;
            self.phase = Phase::Done;
            return true;
        }
        let Some(ex) = r.exit else { self.phase = Phase::Done; return true; };
        self.cx = ex[0];
        self.cy = ex[1];
        self.phase = Phase::Next { conduit: r.reason == Reason::Conduit };
        false
    }

    /// The finished run. `None` in the two cases the app refuses with a toast
    /// — no surveyed terrain under the point, or nowhere to run from there
    /// (fewer than two vertices) — and when a window's kernel refused, where
    /// the app toasts the kernel's words and reports nothing either. Also
    /// `None` for a run that is not finished.
    pub fn finish(self) -> Option<Trace> {
        if self.phase != Phase::Done || self.pts.len() < 2 { return None; }
        let za = self.zraw.iter().copied().find(|v| !v.is_nan()).unwrap_or(f64::NAN);
        let mut zb = self.z_last;
        if zb.is_nan() {
            if let Some(v) = self.zraw.iter().rev().copied().find(|v| !v.is_nan()) { zb = v; }
        }
        let fall = if za.is_nan() || zb.is_nan() { None } else { Some(za - zb) };
        let last = self.pts[self.pts.len() - 1];
        Some(Trace {
            end: self.end.unwrap_or([last[0], last[1], f64::NAN]),
            pts: self.pts, zraw: self.zraw, ponds: self.ponds, legs: self.legs,
            reason: self.reason, length_ft: self.length_sum, pipe_ft: self.pipe_ft,
            drop_z: if za.is_nan() { None } else { Some(za) },
            z_last: if zb.is_nan() { None } else { Some(zb) },
            fall_ft: fall, hops: self.hops, steps: self.steps, cells: self.cells,
            searched_ft: self.half * 2.0, storm: self.storm_on, outfall: self.outfall,
        })
    }
}

/// The whole run over whole grids (`stack` finest first).
pub fn trace(stack: &[Grid], net: Option<&Network>, x: f64, y: f64, opts: TraceOptions) -> Option<Trace> {
    let mut t = Tracer::new(x, y, opts);
    while !t.advance(stack, net) {}
    t.finish()
}
