//! The storm network as plain data, and the host rules `js/storm.js` applies
//! before a raindrop kernel ever sees a conduit.
//!
//! A conduit is a TOPOLOGICAL SHORTCUT WITH AN ELEVATION AT EACH END (v12):
//! no capacity, no hydraulic grade, no time. What the host adds to the
//! payload, and what is ported here, is:
//!
//! * the node's lidar ground ([`Node::ground_ft`]), computed from the DEM
//!   stack rather than baked, so it follows the stack — `computeRims`, which
//!   rounds it with `toFixed(2)` before it is ever used, so this does too;
//! * the rim the kernel is handed ([`Network::rim_for`]): a surveyed invert,
//!   else a surveyed rim, else the lidar ground, never anything else;
//! * the SUNKEN INLET (ruling, Sep 2026): an inlet whose surveyed invert is
//!   below the lidar ground at its own point is a pipe mouth the January-2024
//!   lidar never saw, so the kernel is handed the nearest DEM node at or below
//!   the invert within [`MOUTH_SEARCH_FT`] ([`Node::mouth`]) — `findMouth`;
//! * the graph flattened into `next` ([`Network::next_of`]): the first
//!   conduit in data order that starts at this one's outlet node;
//! * the list a window's kernel run is given ([`Network::conduits_for`]):
//!   every working conduit whose INLET lies in the window.
//!
//! There is no JSON here (the crate has no dependencies): a caller builds the
//! structs from `data/storm_network.json` and calls [`Network::prepare`].

use crate::flowpath::Conduit;
use crate::geom::hypot;
use crate::job::{dem_at, elev};
use crate::{js_round, js_to_fixed, Grid};

/// The capture radius around an inlet, ft (a ruling of the v12 spec).
pub const CAPTURE_FT: f64 = 3.0;
/// How far from its surveyed point a sunken pipe mouth is looked for, ft.
pub const MOUTH_SEARCH_FT: f64 = 30.0;

/// Where a sunken inlet enters the ground the lidar measured (`mouths[id]`).
///
/// The values are kept as computed; `js/storm.js` rounds `z`, `moved` and
/// `ground` with `toFixed` for its popup only, and only `x`, `y` and whether
/// `moved_ft` exists are read back by anything that computes.
#[derive(Clone, Debug, PartialEq)]
pub struct Mouth {
    /// The DEM node the kernel is handed (the surveyed point when `unfound`).
    pub x: f64,
    pub y: f64,
    /// The lidar at that node; `None` when nothing was found.
    pub z: Option<f64>,
    /// How far it is from the surveyed point; `None` when nothing was found.
    pub moved_ft: Option<f64>,
    /// The lidar at the surveyed point (the reason the inlet counts as sunken).
    pub ground_ft: f64,
    /// Sunken, but no node at or below the invert within the search: the inlet
    /// stays where it was surveyed and says so.
    pub unfound: bool,
}

/// A structure of the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    /// Surveyed invert, ft (two nodes today: the pipe ends at the sandbag wall).
    pub invert_ft: Option<f64>,
    /// A surveyed rim baked into the payload (none today).
    pub rim_ft: Option<f64>,
    /// The lidar at the node, rounded to 0.01 ft as the app rounds it
    /// (`rims[id]`). Filled by [`Network::prepare`].
    pub ground_ft: Option<f64>,
    /// The sunken-inlet mouth, if this node is one. Filled by [`Network::prepare`].
    pub mouth: Option<Mouth>,
}

/// A conduit of the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub id: String,
    pub label: String,
    /// Indices into [`Network::nodes`].
    pub from: usize,
    pub to: usize,
    /// The drawn length, ft; NaN when the payload has none (the kernel then
    /// measures the straight line).
    pub length_ft: f64,
    pub size_in: Option<f64>,
    /// The payload's own status is `broken`. The user's switches are passed
    /// to a run separately ([`crate::trace::TraceOptions::broken`]).
    pub broken: bool,
    pub source: String,
    pub pts: Vec<[f64; 2]>,
}

/// The network.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// The capture radius handed to the kernel ([`CAPTURE_FT`] in the app).
    pub capture_ft: f64,
}

impl Network {
    /// `computeRims` then `computeMouths`, over the DEM stack, finest first.
    /// Every node's neighbourhood (and the 30-ft mouth search around a sunken
    /// one) has to be populated; whole grids always are.
    pub fn prepare(&mut self, stack: &[Grid]) {
        for n in self.nodes.iter_mut() {
            let z = elev(stack, n.x, n.y);
            n.ground_ft = if z.is_nan() { None } else { Some(js_to_fixed(z, 2)) };
        }
        for n in self.nodes.iter_mut() {
            n.mouth = find_mouth(stack, n);
        }
    }

    /// `rimFor`: the surveyed invert, else a surveyed rim, else the lidar.
    pub fn rim_for(&self, node: usize) -> Option<f64> {
        let n = self.nodes.get(node)?;
        if n.invert_ft.is_some() { return n.invert_ft; }
        if n.rim_ft.is_some() { return n.rim_ft; }
        n.ground_ft
    }

    /// `nextOf`: the conduit that starts at this one's OUTLET node — the first
    /// in data order, so the answer does not depend on anything else.
    pub fn next_of(&self, link: usize) -> Option<usize> {
        let c = self.links.get(link)?;
        self.links.iter().enumerate()
            .find(|(_, q)| q.from == c.to && q.id != c.id)
            .map(|(k, _)| k)
    }

    /// `conduitsFor(bbox)` with the run's own filter applied (js/water.js
    /// drops the conduits the run has already used before the kernel sees
    /// the list). `off(link)` is true for a link that must not be handed over:
    /// broken by the user, or used. A link whose payload status is broken is
    /// never handed over either.
    ///
    /// Returns the kernel's list and, beside it, which link each entry is.
    /// `next` is resolved the way the kernel resolves the conduit ID it is
    /// given: to the entry for `next_of(link)` if that link is IN THIS LIST,
    /// otherwise to nothing — a next conduit that is broken, used or has its
    /// inlet outside the window ends the chain, exactly as `js/storm.js`'s
    /// status check plus `js/compute.js`'s `cdIx` lookup end it.
    pub fn conduits_for(&self, bbox: [f64; 4], off: &dyn Fn(usize) -> bool) -> (Vec<Conduit>, Vec<usize>) {
        let mut out: Vec<Conduit> = Vec::new();
        let mut ids: Vec<usize> = Vec::new();
        for (k, c) in self.links.iter().enumerate() {
            if c.broken || off(k) { continue; }
            let (Some(a), Some(b)) = (self.nodes.get(c.from), self.nodes.get(c.to)) else { continue };
            if a.x < bbox[0] || a.x > bbox[2] || a.y < bbox[1] || a.y > bbox[3] { continue; }
            // a sunken pipe mouth is handed over at the channel floor the lidar
            // can see; the rim is still the surveyed invert
            let mouth = a.mouth.as_ref().filter(|m| m.moved_ft.is_some());
            let (ix, iy) = match mouth { Some(m) => (m.x, m.y), None => (a.x, a.y) };
            out.push(Conduit { ix, iy, rim: self.rim_for(c.from).unwrap_or(f64::NAN),
                               ox: b.x, oy: b.y, len: c.length_ft, next: None });
            ids.push(k);
        }
        for q in 0..out.len() {
            // the kernel's `cdIx[id]` keeps the LAST entry of an id
            out[q].next = self.next_of(ids[q]).and_then(|nl| ids.iter().rposition(|&x| x == nl));
        }
        (out, ids)
    }
}

/// `findMouth(n)`: `None` for a node with no invert, no terrain, or an invert
/// not below the ground at its own point.
fn find_mouth(stack: &[Grid], n: &Node) -> Option<Mouth> {
    let inv = n.invert_ft?;
    let dem = dem_at(stack, n.x, n.y)?;
    let gz = dem.at(n.x, n.y);
    if gz.is_nan() || gz <= inv + 1e-9 { return None; }
    let cell = dem.cell;
    let rc = (MOUTH_SEARCH_FT / cell).ceil() as i64;
    let i0 = js_round((n.x - dem.x0) / cell) as i64;
    let j0 = js_round((n.y - dem.y0) / cell) as i64;
    let mut best: Option<Mouth> = None;
    let mut bd = f64::INFINITY;
    for j in (j0 - rc)..=(j0 + rc) {
        if j < 0 || j >= dem.h as i64 { continue; }
        for i in (i0 - rc)..=(i0 + rc) {
            if i < 0 || i >= dem.w as i64 { continue; }
            let z = dem.gz(i, j);
            if z.is_nan() || z > inv { continue; }
            let x = dem.x0 + i as f64 * cell;
            let y = dem.y0 + j as f64 * cell;
            let d = hypot(x - n.x, y - n.y);
            if d > MOUTH_SEARCH_FT || d >= bd { continue; }
            bd = d;
            best = Some(Mouth { x, y, z: Some(z), moved_ft: Some(d), ground_ft: gz, unfound: false });
        }
    }
    Some(best.unwrap_or(Mouth { x: n.x, y: n.y, z: None, moved_ft: None, ground_ft: gz, unfound: true }))
}
