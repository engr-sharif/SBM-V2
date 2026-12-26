//! The drainage map's four layers, out of two runs of the `drainage` kernel
//! (js/drainage.js, js/wherewater.js).
//!
//! The pack works the map out once, with every storm drain working, and ships
//! it as four vector layers (`sbmm-pack/src/drainage.rs` says how). The same
//! map for a network in another state — the drains switched off, or some
//! conduits taken to be broken — is the `drainage` job of this crate. Both
//! build the layers HERE, with the same code, so a worker's map and the pack's
//! cannot be drawn differently: with every drain working the job hands back
//! the pack's own chunks byte for byte (`tests/pack.rs`).
//!
//! The code was moved here from the pack line for line; only paths changed.

use sbmm_core::catalog::Class;
use sbmm_core::layer::{class, col, num, obj, st, stroke, Layer, J};
use sbmm_kernels::drainage::{drainage, DrainConduit, DrainageJob, DrainageResult, Held, Hold, SinkKind};
use sbmm_kernels::geom::ring_area;
use sbmm_kernels::network::Network;
use sbmm_kernels::{js_round, js_to_fixed, point_in_poly};
use std::collections::HashMap;

/// The sub-heading the four rows sit under (js/drainage.js `mk`).
pub const SUB: &str = "Drainage (lidar + storm drains)";
pub const OUTLETS: &str = "framework/drainage_outlets";
pub const CAPTURE: &str = "framework/drainage_capture";
pub const PATHS: &str = "framework/drainage_paths";
/// How fast a flow path's dashes run in a view that animates, pixels a second.
const PATH_FLOW_PX: f32 = 30.0;
pub const WATER_GOES: &str = "framework/water_goes";

pub const SQFT_PER_AC: f64 = 43560.0;
/// The ponds a map reports start here (`SBMM.water.MIN_POND`: the lidar noise floor).
pub const MIN_POND_FT: f64 = 0.25;
/// The label rasters come back at about this many cells, whatever the grid.
const OUT_CELLS: f64 = 1.5e6;

// js/drainage.js `COL`, `IMPOUND`, `GREENS`, `FILL_OP`, `EDGE_W`
const KINDS: [(&str, &str); 6] = [("lake", "#2E6FD6"), ("outfall", "#7FA7C9"), ("off", "#7B8794"), ("pond", "#4FCE9B"), ("loop", "#E4796A"), ("flat", "#E8B34B")];
const IMPOUND: &str = "#3FB9B0";
const GREENS: [&str; 6] = ["#4FCE9B", "#8BE04B", "#59B37A", "#A7D96B", "#3E9E78", "#C3E06B"];
const FILL_OP: f64 = 0.28;
const EDGE_W: f32 = 1.5;
// js/wherewater.js `CLASSES`, `FILL_OP`
pub const CLASSES: [(&str, &str, &str); 4] = [
    ("lake", "Straight into Clear Lake", "#2E6FD6"),
    ("impound", "Into the Herman impoundment", "#3FB9B0"),
    ("ponds", "Into Frog Pond / Green Pond", "#4FCE9B"),
    ("off", "Off the surveyed ground", "#7B8794"),
];
const WW_FILL_OP: f64 = 0.30;
/// js/wherewater.js `BARREL_IDS`: what `barrels()` falls back to.
pub const BARREL_IDS: [&str; 2] = ["herman_pipe_n", "herman_pipe_s"];

// ------------------------------------------------------------ the conduit list

/// What the whole-site map kernels are handed (js/drainage.js
/// `conduitsForSite` → js/storm.js `conduitsFor` + `mapConduits`): every
/// working conduit whose inlet is on the site, with `outfall` set where it
/// ends at an outfall node and, when `merge` is true, the trunk rule of v22 §S
/// applied. Returns the list and, beside it, which link each entry is.
pub fn site_conduits(net: &Network, bbox: [f64; 4], merge: bool) -> (Vec<DrainConduit>, Vec<usize>) {
    let (cds, links) = net.conduits_for(bbox, &|_| false);
    let mut out: Vec<DrainConduit> = cds
        .iter()
        .zip(&links)
        .map(|(c, &l)| DrainConduit { ix: c.ix, iy: c.iy, rim: c.rim, ox: c.ox, oy: c.oy, next: c.next, outfall: net.nodes.get(net.links[l].to).is_some_and(|n| n.kind == "outfall") })
        .collect();
    if merge {
        trunk_rule(&mut out, |q| net.links[links[q]].to);
    }
    (out, links)
}

/// SEVERAL CONDUITS MAY DISCHARGE AT ONE OUTFALL, AND A MAP MUST NOT SPLIT
/// THAT INTO SEVERAL OUTLETS: the kernel names an outlet after the last
/// conduit of the chain that reaches it. So at each outfall node with two or
/// more discharging conduits the TRUNK — the one the most chains in the list
/// terminate at, the first listed on a tie — stays the terminal, and the
/// others stop being outfalls and point at it. The kernel follows `next` only
/// to find where a chain ends, so this decides which conduit the one outlet is
/// named after and nothing else. `to(q)` is the node entry `q` discharges at.
pub fn trunk_rule(cds: &mut [DrainConduit], to: impl Fn(usize) -> usize) {
    // the nodes, in the order the list first reaches them (an object's key order)
    let mut at: Vec<(usize, Vec<usize>)> = Vec::new();
    for q in 0..cds.len() {
        if !cds[q].outfall {
            continue;
        }
        let node = to(q);
        match at.iter_mut().find(|e| e.0 == node) {
            Some(e) => e.1.push(q),
            None => at.push((node, vec![q])),
        }
    }
    for (_, ids) in at {
        if ids.len() < 2 {
            continue;
        }
        let mut tally = vec![0usize; cds.len()];
        for c in 0..cds.len() {
            let mut seen = vec![false; cds.len()];
            let mut k = Some(c);
            let end = loop {
                match k {
                    None => break None,
                    Some(kk) => {
                        if seen[kk] {
                            break None;
                        }
                        seen[kk] = true;
                        if cds[kk].outfall {
                            break Some(kk);
                        }
                        k = cds[kk].next;
                    }
                }
            };
            if let Some(e) = end.filter(|e| ids.contains(e)) {
                tally[e] += 1;
            }
        }
        let mut best = ids[0];
        for &id in &ids {
            if tally[id] > tally[best] {
                best = id;
            }
        }
        for &id in &ids {
            if id != best {
                cds[id].outfall = false;
                cds[id].next = Some(best);
            }
        }
    }
}

// ------------------------------------------------------------ one run

/// One run of the kernel and what it was handed.
pub struct Run {
    pub r: DrainageResult,
    /// The conduit list the run was given, and which link each entry is.
    pub cds: Vec<DrainConduit>,
    pub links: Vec<usize>,
    /// The grid it ran on: cell, nodes across, nodes up.
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub secs: f64,
}

impl Run {
    /// js/drainage.js `jobFor` (and js/wherewater.js's, with `merge` false and
    /// no longest flow paths, which are the drainage map's row, not that one's).
    pub fn new(grid: &sbmm_kernels::Grid, net: Option<&Network>, lake: Option<&Vec<[f64; 2]>>, merge: bool, longest: bool) -> Run {
        let (x0, y0) = grid.origin();
        let bbox = [x0, y0, x0 + grid.sw as f64 * grid.cell, y0 + grid.sh as f64 * grid.cell];
        let (cds, links) = match net {
            Some(n) => site_conduits(n, bbox, merge),
            None => (Vec::new(), Vec::new()),
        };
        let mut job = DrainageJob::new(grid);
        job.conduits = cds.clone();
        job.capture_ft = net.map_or(sbmm_kernels::network::CAPTURE_FT, |n| n.capture_ft);
        job.lake_ring = lake.cloned();
        job.min_pond_depth = MIN_POND_FT;
        job.stride = (js_round(((grid.sw * grid.sh) as f64 / OUT_CELLS).sqrt()) as usize).max(1);
        job.longest = longest;
        // (a worker in a browser has no clock std can read: its runs say 0 s)
        #[cfg(not(target_arch = "wasm32"))]
        let t = std::time::Instant::now();
        let r = drainage(&job);
        #[cfg(not(target_arch = "wasm32"))]
        let secs = t.elapsed().as_secs_f64();
        #[cfg(target_arch = "wasm32")]
        let secs = 0.0;
        Run { r, cds, links, cell: grid.cell, w: grid.sw, h: grid.sh, secs }
    }
    /// The same ground and conduits asked once more, with some of its ponds held:
    /// which of them each cell's water meets first, and where what they let out
    /// goes next. None with nothing to hold.
    pub fn held(&self, grid: &sbmm_kernels::Grid, net: Option<&Network>, hold: &[Hold]) -> Option<Held> {
        let mut job = DrainageJob::new(grid);
        job.conduits = self.cds.clone();
        job.capture_ft = net.map_or(sbmm_kernels::network::CAPTURE_FT, |n| n.capture_ft);
        job.min_pond_depth = MIN_POND_FT;
        job.stride = self.r.stride;
        // (no outlines, no longest ways to the outlets: those are the map's own, and are in hand)
        (job.longest, job.max_polys, job.max_ponds) = (false, 0, 0);
        job.hold = hold.to_vec();
        drainage(&job).held
    }
    pub fn a2(&self) -> f64 {
        self.cell * self.cell
    }
    pub fn acres(&self, cells: i64) -> f64 {
        cells as f64 * self.a2() / SQFT_PER_AC
    }
    pub fn surveyed_ac(&self) -> f64 {
        self.acres(self.r.surveyed)
    }
    /// The decimated raster's cell, feet.
    pub fn d_cell(&self) -> f64 {
        self.cell * self.r.stride as f64
    }
    /// The link a conduit entry is.
    pub fn link(&self, conduit: usize) -> Option<usize> {
        self.links.get(conduit).copied()
    }
}

// ------------------------------------------------------------ naming

/// What the names are read from: the network, and EA's water layer.
pub struct Names<'a> {
    pub net: Option<&'a Network>,
    /// EA's named water polygons (js/drainage.js `waterPolys`).
    pub water: Vec<(String, Vec<[f64; 2]>)>,
    /// Their names, once each, in the layer's order (js/wherewater.js `waterNames`).
    pub water_names: Vec<String>,
}

fn named_water(p: &J) -> Option<&str> {
    let name = p.get("name").s().filter(|n| !n.is_empty() && *n != "Unnamed Water Feature")?;
    (p.get("layer").s() == Some("water")).then_some(name)
}

impl<'a> Names<'a> {
    pub fn new(net: Option<&'a Network>, gis: Option<&J>) -> Names<'a> {
        let (mut water, mut water_names) = (Vec::new(), Vec::<String>::new());
        for f in gis.map(|d| d.get("features").arr()).unwrap_or_default() {
            let Some(name) = named_water(f.get("properties")) else { continue };
            if !water_names.iter().any(|w| w == name) {
                water_names.push(name.to_string());
            }
            let g = f.get("geometry");
            let ring = sbmm_core::layer::path(g.get("coordinates").at(0));
            if g.get("type").s() == Some("Polygon") && !ring.is_empty() {
                water.push((name.to_string(), ring));
            }
        }
        Names { net, water, water_names }
    }

    fn water_at(&self, x: f64, y: f64) -> Option<&str> {
        self.water.iter().find(|q| point_in_poly(x, y, &q.1)).map(|q| q.0.as_str())
    }

    /// `sinkName`.
    pub fn sink(&self, run: &Run, s: &sbmm_kernels::drainage::SinkOut) -> String {
        match s.kind {
            SinkKind::Lake => "Clear Lake — direct overland".into(),
            SinkKind::Off => "Off the surveyed ground".into(),
            SinkKind::Loop => "Unresolved (a conduit loop)".into(),
            SinkKind::Flat => "Unresolved (a flat with no route)".into(),
            SinkKind::Outfall => {
                let node = self.net.zip(usize::try_from(s.param).ok().and_then(|c| run.link(c))).and_then(|(n, l)| n.nodes.get(n.links[l].to));
                node.map_or_else(|| "Storm outfall".into(), |n| n.name.clone())
            }
            SinkKind::Pond => match self.water_at(s.x, s.y) {
                Some(w) => format!("{w} — no outlet"),
                None => format!("Closed depression · {}", place(s.x, s.y)),
            },
        }
    }
    /// `pondName`.
    pub fn pond(&self, entry: [f64; 2]) -> String {
        match self.water_at(entry[0], entry[1]) {
            Some(w) => w.to_string(),
            None => format!("Depression · {}", place(entry[0], entry[1])),
        }
    }
    /// `inletName`: the structure the conduit starts at.
    pub fn inlet(&self, link: usize) -> String {
        let Some(net) = self.net else { return String::new() };
        let c = &net.links[link];
        match net.nodes.get(c.from) {
            Some(n) => n.name.clone(),
            None => c.id.replace('_', " "),
        }
    }
    /// js/storm.js `labelOf`: each end's structure name.
    pub fn conduit(&self, link: usize) -> String {
        let Some(net) = self.net else { return String::new() };
        let c = &net.links[link];
        let end = |k: usize| net.nodes.get(k).map(|n| n.name.clone()).unwrap_or_default();
        format!("{} → {}", end(c.from), end(c.to))
    }
    /// js/wherewater.js `nameFromNetwork`: the water body the conduit's
    /// structure is named after.
    fn from_network(&self, link: usize) -> Option<String> {
        let net = self.net?;
        let n = net.nodes.get(net.links[link].from)?;
        if n.name.is_empty() {
            return None;
        }
        self.water_names.iter().find(|w| n.name.contains(w.as_str())).cloned()
    }
}

/// `place(x, y)`.
fn place(x: f64, y: f64) -> String {
    format!("E {}, N {}", fmt0(x), fmt0(y))
}

/// `fmt(v, d)`: `toLocaleString("en-US")` with `d` decimals.
pub fn fmt(v: f64, d: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let s = format!("{:.*}", d, js_to_fixed(v.abs(), d));
    let (ip, fp) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let mut g = String::new();
    for (k, ch) in ip.chars().enumerate() {
        if k > 0 && (ip.len() - k) % 3 == 0 {
            g.push(',');
        }
        g.push(ch);
    }
    let sign = if v < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') { "-" } else { "" };
    match fp {
        Some(f) => format!("{sign}{g}.{f}"),
        None => format!("{sign}{g}"),
    }
}
/// `fmt0(v)`.
pub fn fmt0(v: f64) -> String {
    fmt(js_round(v), 0)
}
/// `ac(ft²)`: acres, three decimals under an acre and two over.
pub fn ac(ft2: f64) -> String {
    fmt(ft2 / SQFT_PER_AC, if ft2 < SQFT_PER_AC { 3 } else { 2 })
}
/// js/wherewater.js `listWords`.
pub fn list_words(a: &[String]) -> String {
    match a.len() {
        0 => String::new(),
        1 => a[0].clone(),
        n => format!("{} and {}", a[..n - 1].join(", "), a[n - 1]),
    }
}

/// A sink's id as the app writes it (`lake`, `outfall:<conduit>`, `pond:<n>`).
pub fn sink_id(run: &Run, net: Option<&Network>, s: &sbmm_kernels::drainage::SinkOut) -> String {
    match s.kind {
        SinkKind::Lake => "lake".into(),
        SinkKind::Off => "off".into(),
        SinkKind::Loop => "loop".into(),
        SinkKind::Flat => "flat".into(),
        SinkKind::Outfall => format!("outfall:{}", via_id(run, net, s.param).unwrap_or_default()),
        SinkKind::Pond => format!("pond:{}", s.param),
    }
}
fn kind_word(k: SinkKind) -> &'static str {
    match k {
        SinkKind::Lake => "lake",
        SinkKind::Off => "off",
        SinkKind::Loop => "loop",
        SinkKind::Flat => "flat",
        SinkKind::Outfall => "outfall",
        SinkKind::Pond => "pond",
    }
}
fn via_link(run: &Run, conduit: i32) -> Option<usize> {
    usize::try_from(conduit).ok().and_then(|c| run.link(c))
}
fn via_id(run: &Run, net: Option<&Network>, conduit: i32) -> Option<String> {
    Some(net?.links[via_link(run, conduit)?].id.clone())
}

// ------------------------------------------------------------ the four classes

/// js/wherewater.js `barrels()`: the impoundment's discharge pipes are the
/// conduits whose INLET NODE carries a surveyed invert — exactly the two
/// barrels, or the two ids when the survey has grown past them.
pub fn barrels(net: &Network) -> Vec<usize> {
    let surveyed: Vec<usize> = (0..net.links.len()).filter(|&l| net.nodes.get(net.links[l].from).is_some_and(|n| n.invert_ft.is_some())).collect();
    let ok = surveyed.len() == BARREL_IDS.len() && BARREL_IDS.iter().all(|id| surveyed.iter().any(|&l| net.links[l].id == *id));
    if ok {
        surveyed
    } else {
        BARREL_IDS.iter().filter_map(|id| net.links.iter().position(|c| c.id == *id)).collect()
    }
}

/// js/wherewater.js `hermanTerminals()`: walk `next` IN THE LIST THE RUN WAS
/// GIVEN from each barrel to the end; the links the kernel names the
/// impoundment's outlets after.
pub fn herman_terminals(run: &Run, net: &Network) -> Vec<usize> {
    let mut out = Vec::new();
    for b in barrels(net) {
        let Some(start) = run.links.iter().position(|&l| l == b) else { continue };
        let mut k = start;
        let mut seen = vec![k];
        while let Some(nx) = run.cds[k].next {
            if nx == k || seen.contains(&nx) {
                break;
            }
            seen.push(nx);
            k = nx;
        }
        if !out.contains(&run.links[k]) {
            out.push(run.links[k]);
        }
    }
    out
}

/// js/wherewater.js `classOf`: lake → 0, an outfall the barrels end at → 1,
/// any other outfall → 2, everything else (off, loop, flat, a closed pit) → 3.
pub fn class_of(kind: SinkKind, via: Option<usize>, terminals: &[usize]) -> usize {
    match kind {
        SinkKind::Lake => 0,
        SinkKind::Outfall => {
            if via.is_some_and(|v| terminals.contains(&v)) {
                1
            } else {
                2
            }
        }
        _ => 3,
    }
}

/// One of the four, with its sentence.
pub struct WwClass {
    pub cells: i64,
    pub outlets: Vec<String>,
    pub sentence: String,
}

pub fn ww_classes(run: &Run, names: &Names) -> (Vec<WwClass>, HashMap<i32, usize>) {
    let terminals = names.net.map(|n| herman_terminals(run, n)).unwrap_or_default();
    let mut of: HashMap<i32, usize> = HashMap::new();
    for s in &run.r.sinks {
        of.insert(s.label, class_of(s.kind, via_link(run, s.param), &terminals));
    }
    let a2 = run.a2();
    let bar = names.net.map(barrels).unwrap_or_default();
    // js/wherewater.js `directIntoImpoundment`
    let direct: Option<i64> = {
        let ps: Vec<i64> = run.r.ponds.iter().filter(|p| p.via.and_then(|v| run.link(v)).is_some_and(|l| bar.contains(&l))).map(|p| p.contributing_cells as i64).collect();
        (!ps.is_empty()).then(|| ps.iter().sum())
    };
    // js/wherewater.js `barrelWords`
    let barrel_words = {
        let mut sizes: Vec<String> = Vec::new();
        if let Some(net) = names.net {
            for &l in &bar {
                if let Some(s) = net.links[l].size_in.filter(|s| *s != 0.0) {
                    let w = format!("{}-in", sbmm_core::layer::js_num(s));
                    if !sizes.contains(&w) {
                        sizes.push(w);
                    }
                }
            }
        }
        let n = match bar.len() {
            2 => "two".to_string(),
            1 => "the".to_string(),
            k => k.to_string(),
        };
        if bar.is_empty() {
            "the discharge pipes".to_string()
        } else {
            format!("the {n} {}{}", if sizes.len() == 1 { format!("{} ", sizes[0]) } else { String::new() }, if bar.len() == 1 { "pipe" } else { "pipes" })
        }
    };
    // js/wherewater.js `pondsIn("ponds")`
    let ponds_in = |want: usize| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in &run.r.ponds {
            let Some(via) = p.via.and_then(|v| run.link(v)) else { continue };
            if of.get(&p.terminal) != Some(&want) {
                continue;
            }
            let mut n = Some(names.pond(p.entry));
            if n.as_deref().is_none_or(|s| s.is_empty() || s.starts_with("Depression")) {
                n = names.from_network(via);
            }
            if let Some(n) = n.filter(|n| !out.contains(n)) {
                out.push(n);
            }
        }
        out
    };
    let mut out = Vec::new();
    for idx in 0..CLASSES.len() {
        let sinks: Vec<&sbmm_kernels::drainage::SinkOut> = run.r.sinks.iter().filter(|s| of.get(&s.label) == Some(&idx)).collect();
        let cells: i64 = sinks.iter().map(|s| s.cells as i64).sum();
        let area = cells as f64 * a2;
        let a = format!("{} ac", ac(area));
        let sentence = match idx {
            0 => format!("{a} run overland into Clear Lake — they never enter a pipe and never leave the survey."),
            1 => format!(
                "{a} drain into the Herman impoundment and leave through {barrel_words} to the Clear Lake outfall{}",
                match direct {
                    Some(d) => format!(" — of which {} ac reach it directly, the rest through smaller depressions on the way.", ac(d as f64 * a2)),
                    None => ".".into(),
                }
            ),
            2 => {
                let n = ponds_in(2);
                format!("{a} drain into {} and leave through the road drain to the same Clear Lake outfall.", if n.is_empty() { "the eastern ponds".to_string() } else { list_words(&n) })
            }
            _ => format!("{a} leave the surveyed ground somewhere other than Clear Lake — the lidar stops at the survey limit, so the map stops with it."),
        };
        out.push(WwClass { cells, outlets: sinks.iter().map(|s| sink_id(run, names.net, s)).collect(), sentence });
    }
    (out, of)
}

// ------------------------------------------------------------ geometry

/// js/drainage.js `toPolys`: the traced rings carry no word about which are
/// holes, so containment decides — a ring inside an odd number of others is a
/// hole of the smallest even-depth ring that contains it.
pub fn to_polys(rings: &[Vec<[f64; 2]>]) -> Vec<Vec<Vec<[f64; 2]>>> {
    if rings.is_empty() {
        return Vec::new();
    }
    let area: Vec<f64> = rings.iter().map(|r| ring_area(r)).collect();
    let mut idx: Vec<usize> = (0..rings.len()).collect();
    idx.sort_by(|&a, &b| area[b].partial_cmp(&area[a]).unwrap_or(std::cmp::Ordering::Equal));
    let mut depth = vec![0usize; rings.len()];
    let mut owner: Vec<Option<usize>> = vec![None; rings.len()];
    for &i in &idx {
        let p = rings[i][0];
        for &j in &idx {
            if j == i || area[j] <= area[i] {
                continue;
            }
            if point_in_poly(p[0], p[1], &rings[j]) {
                depth[i] += 1;
                if owner[i].is_none() {
                    owner[i] = Some(j);
                }
            }
        }
    }
    let mut polys: Vec<(usize, Vec<Vec<[f64; 2]>>)> = idx.iter().filter(|&&i| depth[i] % 2 == 0).map(|&i| (i, vec![rings[i].clone()])).collect();
    for &i in &idx {
        if depth[i] % 2 == 0 {
            continue;
        }
        let mut o = owner[i];
        for &j in &idx {
            if depth[j] % 2 == 0 && j != i && point_in_poly(rings[i][0][0], rings[i][0][1], &rings[j]) && o.is_none_or(|o| area[j] < area[o]) {
                o = Some(j);
            }
        }
        if let Some(e) = o.and_then(|o| polys.iter_mut().find(|e| e.0 == o)) {
            e.1.push(rings[i].clone());
        }
    }
    polys.into_iter().map(|e| e.1).collect()
}

/// The rings of a feature as the vector layer takes them: each polygon's
/// outer ring, then its holes.
fn parts(rings: &[Vec<[f64; 2]>]) -> Vec<(Vec<[f64; 2]>, bool)> {
    let mut out = Vec::new();
    for poly in to_polys(rings) {
        for (k, r) in poly.into_iter().enumerate() {
            out.push((r, k > 0));
        }
    }
    out
}

// ------------------------------------------------------------ the layers

fn fixed(v: f64, d: usize) -> J {
    num(js_to_fixed(v, d))
}
fn opt_str(s: Option<String>) -> J {
    s.map_or(J::Null, |s| st(&s))
}

fn provenance(run: &Run, storm: bool, what: &str) -> String {
    format!(
        "{what} Worked out when the pack was built, by the app's own drainage kernel over the whole {}-ft site grid ({} x {} nodes of data/dem_site: the surveyor's lidar-derived bare earth, flight of 30 January 2024): depressions filled to their pour point, ponds shallower than {MIN_POND_FT} ft crossed, {}, Clear Lake from EA's water layer. Acres are the kernel's full-resolution cell counts; outlines are traced on the label raster decimated to {} ft. Terrain only: where the water goes, never how much.",
        sbmm_core::layer::js_num(run.cell),
        run.w,
        run.h,
        if storm { "the storm network's conduits taken as shortcuts and assumed working" } else { "no storm network (it is not in this build)" },
        sbmm_core::layer::js_num(run.d_cell()),
    )
}

/// The four layers out of the two runs (the merged run for the first three,
/// the un-merged one for "where the water goes").
pub fn build_layers(m: &Run, s: &Run, names: &Names) -> Vec<Layer> {
    let net = names.net;
    let storm = net.is_some();
    let a2 = m.a2();
    let tot = (m.r.surveyed as f64 * a2).max(1e-9);
    let share = |cells: i64| fixed(100.0 * cells as f64 * a2 / tot, 2);
    let kind_class = |used: &[&str], dash: Option<[f32; 2]>, width: f32, op: f64, fill: bool| -> Vec<Class> {
        KINDS.iter().filter(|k| used.contains(&k.0)).map(|(k, c)| class(k, stroke(c, op, width, 0.0, dash), fill.then(|| col(c, FILL_OP)), None)).collect()
    };

    // ---- by outlet: one feature per outlet that has an outline
    let drawn: Vec<&sbmm_kernels::drainage::SinkOut> = m.r.sinks.iter().filter(|x| !x.rings.is_empty()).collect();
    let used: Vec<&str> = KINDS.iter().map(|k| k.0).filter(|k| drawn.iter().any(|x| kind_word(x.kind) == *k)).collect();
    let mut outl = Layer::new(OUTLETS, Some(SUB), "Catchments — by outlet", false, kind_class(&used, None, EDGE_W, 0.9, true), Some(provenance(m, storm, "The outlet every square foot of the surveyed ground drains to.")));
    for x in &drawn {
        let name = names.sink(m, x);
        let via = via_link(m, x.param).filter(|_| x.kind == SinkKind::Outfall);
        let row = obj(vec![
            ("name", st(&name)),
            ("kind", st(kind_word(x.kind))),
            ("id", st(&sink_id(m, net, x))),
            ("acres", fixed(m.acres(x.cells as i64), 3)),
            ("share_pct", share(x.cells as i64)),
            ("cells", num(x.cells as f64)),
            ("longest_ft", fixed(x.longest_ft, 1)),
            ("slope_pct", if x.cells > 0 { fixed(x.slope_sum / x.cells as f64, 2) } else { num(0.0) }),
            ("via", opt_str(via.and_then(|l| net.map(|n| n.links[l].id.clone())))),
            ("via_label", opt_str(via.map(|l| names.conduit(l)))),
        ]);
        let c = used.iter().position(|k| *k == kind_word(x.kind)).unwrap_or(0) as u16;
        outl.polygon(c, &name, &parts(&x.rings), row);
    }

    // ---- by first capture: the through-ponds, then the inlets
    // a pond's colour is by its rank (the biggest is the impoundment's teal), an inlet's the storm blue
    let mut cap_cls: Vec<(String, String)> = vec![("largest pond".into(), IMPOUND.into())];
    cap_cls.extend(GREENS.iter().enumerate().map(|(k, g)| (format!("pond, shade {}", k + 1), g.to_string())));
    cap_cls.push(("storm inlet".into(), KINDS[1].1.into()));
    let pond_cls = |i: usize| if i == 0 { 0 } else { 1 + i % GREENS.len() };
    let terminal_name = |label: i32| m.r.sinks.iter().find(|x| x.label == label).map(|x| names.sink(m, x));
    let mut feats: Vec<(usize, String, Vec<(Vec<[f64; 2]>, bool)>, J)> = Vec::new();
    for (i, p) in m.r.ponds.iter().enumerate() {
        let ps = parts(&p.contributing_rings);
        if ps.is_empty() {
            continue;
        }
        let name = names.pond(p.entry);
        let via = p.via.and_then(|v| m.link(v));
        let row = obj(vec![
            ("name", st(&name)),
            ("kind", st("pond")),
            ("id", st(&format!("pond:{}", p.pond))),
            ("acres", fixed(m.acres(p.contributing_cells as i64), 3)),
            ("share_pct", share(p.contributing_cells as i64)),
            ("cells", num(p.contributing_cells as f64)),
            ("longest_ft", fixed(p.longest_ft, 1)),
            ("slope_pct", if p.contributing_cells > 0 { fixed(p.slope_sum / p.contributing_cells as f64, 2) } else { num(0.0) }),
            ("level_ft", fixed(p.level, 2)),
            ("depth_ft", fixed(p.level - p.zmin, 2)),
            ("water_ac", fixed(m.acres(p.cells as i64), 3)),
            ("via", opt_str(via.and_then(|l| net.map(|n| n.links[l].id.clone())))),
            ("via_label", opt_str(via.map(|l| names.conduit(l)))),
            // what the conduit it leaves through takes in all (`through_area`): most
            // inlets capture next to nothing over the ground and have no outline of
            // their own, so this row is where their number is kept
            ("via_through_ac", p.via.and_then(|v| m.r.inlets.iter().find(|q| q.conduit == v)).map_or(J::Null, |q| fixed(m.acres(q.cells as i64 + q.via_cells as i64), 3))),
            ("drains_to", opt_str(terminal_name(p.terminal))),
        ]);
        feats.push((pond_cls(i), name, ps, row));
    }
    for q in &m.r.inlets {
        let ps = parts(&q.rings);
        let Some(l) = m.link(q.conduit) else { continue };
        if ps.is_empty() {
            continue;
        }
        let name = names.inlet(l);
        let row = obj(vec![
            ("name", st(&name)),
            ("kind", st("inlet")),
            ("id", st(&net.map(|n| n.links[l].id.clone()).unwrap_or_default())),
            ("acres", fixed(m.acres(q.cells as i64), 3)),
            ("through_ac", fixed(m.acres(q.cells as i64 + q.via_cells as i64), 3)),
            ("share_pct", share(q.cells as i64)),
            ("cells", num(q.cells as f64)),
            ("longest_ft", fixed(q.longest_ft, 1)),
            ("slope_pct", if q.cells > 0 { fixed(q.slope_sum / q.cells as f64, 2) } else { num(0.0) }),
            ("via_label", st(&names.conduit(l))),
            ("drains_to", opt_str(terminal_name(q.terminal))),
        ]);
        feats.push((GREENS.len() + 1, name, ps, row));
    }
    let used_cap: Vec<usize> = (0..cap_cls.len()).filter(|c| feats.iter().any(|f| f.0 == *c)).collect();
    let classes = used_cap.iter().map(|&c| class(&cap_cls[c].0, stroke(&cap_cls[c].1, 0.9, EDGE_W, 0.0, None), Some(col(&cap_cls[c].1, FILL_OP)), None)).collect();
    let mut cap = Layer::new(CAPTURE, Some(SUB), "Catchments — by first capture", false, classes, Some(provenance(m, storm, "The first pond or storm inlet each square foot reaches on the way; a pond's acres are the ground it captures first, an inlet's through acres add the ponds that pour into it.")));
    for (c, name, ps, row) in feats {
        cap.polygon(used_cap.iter().position(|u| *u == c).unwrap_or(0) as u16, &name, &ps, row);
    }

    // ---- the longest flow path of each outlet
    let with_path: Vec<&sbmm_kernels::drainage::SinkOut> = m.r.sinks.iter().filter(|x| x.path.len() >= 2).collect();
    let used_p: Vec<&str> = KINDS.iter().map(|k| k.0).filter(|k| with_path.iter().any(|x| kind_word(x.kind) == *k)).collect();
    let mut paths = Layer::new(PATHS, Some(SUB), "Flow paths (longest per catchment)", false, kind_class(&used_p, Some([6.0, 4.0]), 1.6, 0.95, false), Some(provenance(m, storm, "The longest single flow path inside each outlet's catchment, drawn as it runs; a conduit leg is the straight jump it is.")));
    // the water runs the way each path is drawn: from the cell furthest from the outlet, down to it
    for c in &mut paths.decl.classes {
        if let Some(st) = c.stroke.as_mut() {
            st.flow = PATH_FLOW_PX;
        }
    }
    for x in &with_path {
        let name = names.sink(m, x);
        let row = obj(vec![("name", st(&name)), ("kind", st(kind_word(x.kind))), ("id", st(&sink_id(m, net, x))), ("length_ft", fixed(x.longest_ft, 1))]);
        let c = used_p.iter().position(|k| *k == kind_word(x.kind)).unwrap_or(0) as u16;
        paths.line(c, &format!("Longest flow path to {name}"), std::slice::from_ref(&x.path), row);
    }

    // ---- where the water goes: one feature per outlet of the un-merged run, in its class
    let (wcs, of) = ww_classes(s, names);
    let sa2 = s.a2();
    let stot = (s.r.surveyed as f64 * sa2).max(1e-9);
    let classes = CLASSES.iter().map(|(id, _, c)| class(id, stroke(c, 0.9, EDGE_W, 0.0, None), Some(col(c, WW_FILL_OP)), None)).collect();
    let mut ww = Layer::new(WATER_GOES, Some(SUB), "Where the water goes", false, classes, Some(provenance(s, storm, "Clear Lake overland, the Herman impoundment, Frog Pond / Green Pond, off the surveyed ground: the outlets of the same map with each discharge pipe left as its own outlet, classed.")));
    for x in s.r.sinks.iter().filter(|x| !x.rings.is_empty()) {
        let Some(&ci) = of.get(&x.label) else { continue };
        let c = &wcs[ci];
        let row = obj(vec![
            ("class", st(CLASSES[ci].0)),
            ("name", st(CLASSES[ci].1)),
            ("acres", fixed(c.cells as f64 * sa2 / SQFT_PER_AC, 3)),
            ("share_pct", fixed(100.0 * c.cells as f64 * sa2 / stot, 2)),
            ("cells", num(c.cells as f64)),
            ("outlet", st(&sink_id(s, net, x))),
            ("outlet_ac", fixed(s.acres(x.cells as i64), 3)),
            ("outlets", J::Arr(c.outlets.iter().map(|o| st(o)).collect())),
            ("sentence", st(&c.sentence)),
        ]);
        ww.polygon(ci as u16, CLASSES[ci].1, &parts(&x.rings), row);
    }
    vec![outl, cap, paths, ww]
}

/// js/drainage.js `lakeRing`: EA's Clear Lake polygon.
pub fn lake_ring(gis: Option<&J>) -> Option<Vec<[f64; 2]>> {
    gis?.get("features").arr().iter().find(|f| {
        let p = f.get("properties");
        p.get("layer").s() == Some("water") && p.get("name").s() == Some("Clear Lake") && f.get("geometry").get("type").s() == Some("Polygon")
    }).map(|f| sbmm_core::layer::path(f.get("geometry").get("coordinates").at(0)))
}

// ------------------------------------------------------------ for the worker's job

/// The pack's key for what the map reads beyond the site grid and the storm
/// network: EA's water layer (`setup_of`).
pub const SETUP: &str = "a/drainage_setup";

/// EA's GIS cut down to what the map reads from it: the features of its
/// `water` layer, each with its geometry as it is and only the two properties
/// `Names::new` and `lake_ring` ask (`layer`, `name`). Handed to either in
/// place of the whole GIS, it gives the same names and the same Clear Lake —
/// both look at the water layer and at nothing else.
pub fn setup_of(gis: &J) -> J {
    let water = gis.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some("water")).map(|f| {
        let p = f.get("properties");
        let mut props = vec![("layer", p.get("layer").clone())];
        if !matches!(p.get("name"), J::Null) {
            props.push(("name", p.get("name").clone()));
        }
        obj(vec![("properties", obj(props)), ("geometry", f.get("geometry").clone())])
    });
    obj(vec![("features", J::Arr(water.collect()))])
}

/// The whole site grid at `s` times its cell, as the current app's phone asks
/// for it (js/jobs.js `subGrid`): every `s`-th node from the south-west one,
/// the last row and column standing in where the step runs past the edge.
/// `g` is a whole grid (no window).
pub fn sub_grid(g: &sbmm_kernels::Grid, s: usize) -> sbmm_kernels::Grid {
    let s = s.max(1);
    let (w, h) = (g.w.div_ceil(s), g.h.div_ceil(s));
    let mut z = vec![0f32; w * h];
    for j in 0..h {
        let src = (j * s).min(g.h - 1) * g.w;
        for i in 0..w {
            z[j * w + i] = g.z[src + (i * s).min(g.w - 1)];
        }
    }
    sbmm_kernels::Grid::whole(g.x0, g.y0, g.cell * s as f64, w, h, z)
}

/// The network as a run takes it with some conduits broken: those links are
/// marked so (`Network::conduits_for` leaves a broken link out, as the current
/// app's `conduitsFor` does). Answers the network and the ids it marked.
pub fn with_broken(net: &Network, broken: &[String]) -> (Network, Vec<String>) {
    let mut n = net.clone();
    let mut marked = Vec::new();
    for l in n.links.iter_mut() {
        if broken.contains(&l.id) {
            l.broken = true;
            marked.push(l.id.clone());
        }
    }
    (n, marked)
}

/// The four layers as the page takes them, each in the form the pack ships
/// it: `decl` its catalog declaration; `geom` the `v/…` chunk's bytes in
/// base64; `props` the `p/…` chunk's text, as a STRING — a JSON value here
/// would sort each row's keys, and their order is the order a popup shows them
/// in (the pack writes them in order: `sbmm_core::layer::J`).
pub fn layers_json(layers: &[Layer], origin: [f64; 2]) -> Vec<serde_json::Value> {
    use base64::Engine as _;
    layers
        .iter()
        .map(|l| {
            serde_json::json!({
                // through its text, as the catalog writes it: `to_value` would widen each f32
                // (a width of 1.6) to the f64 nearest it, 1.600000023841858
                "decl": serde_json::from_str::<serde_json::Value>(&serde_json::to_string(&l.decl).expect("a declaration serialises")).expect("and reads back"),
                "geom": base64::engine::general_purpose::STANDARD.encode(l.geom.to_bytes(origin)),
                "props": serde_json::to_string(&l.props).expect("attributes serialise"),
            })
        })
        .collect()
}

// ------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use sbmm_kernels::network::{Link, Node};

    fn node(id: &str, kind: &str, x: f64, y: f64, invert: Option<f64>) -> Node {
        Node { id: id.into(), name: format!("{id} structure"), kind: kind.into(), x, y, invert_ft: invert, rim_ft: None, ground_ft: Some(100.0), mouth: None }
    }
    fn link(id: &str, from: usize, to: usize) -> Link {
        Link { id: id.into(), label: id.replace('_', " "), from, to, length_ft: f64::NAN, size_in: Some(24.0), broken: false, source: "cad_line".into(), pts: Vec::new() }
    }
    /// Two barrels from an impoundment and a road drain of three runs, all
    /// discharging at one outfall node; one more conduit ends in a ditch.
    fn net() -> Network {
        let nodes = vec![
            node("bar_n_inv", "pipe_end", 10.0, 50.0, Some(90.0)), // 0
            node("bar_s_inv", "pipe_end", 10.0, 40.0, Some(89.9)), // 1
            node("g1", "grate", 50.0, 10.0, None),                 // 2
            node("g2", "grate", 40.0, 10.0, None),                 // 3
            node("g3", "grate", 30.0, 10.0, None),                 // 4
            node("outfall", "outfall", 0.0, 0.0, None),            // 5
            node("ditch", "fes", 60.0, 60.0, None),                // 6
            node("ditch_end", "pipe_end", 70.0, 70.0, None),       // 7
        ];
        let links = vec![link("herman_pipe_n", 0, 5), link("herman_pipe_s", 1, 5), link("road_1", 2, 3), link("road_2", 3, 4), link("road_3", 4, 5), link("ditch_pipe", 6, 7)];
        Network { nodes, links, capture_ft: 3.0 }
    }
    const SITE: [f64; 4] = [-100.0, -100.0, 200.0, 200.0];

    #[test]
    fn the_trunk_is_the_outfall_most_chains_end_at() {
        let n = net();
        let (raw, links) = site_conduits(&n, SITE, false);
        assert_eq!(links, vec![0, 1, 2, 3, 4, 5]);
        // un-merged: every conduit that discharges at the outfall node is an outfall
        assert_eq!(raw.iter().map(|c| c.outfall).collect::<Vec<_>>(), vec![true, true, false, false, true, false]);
        assert_eq!((raw[2].next, raw[3].next, raw[4].next), (Some(3), Some(4), None));
        let (m, _) = site_conduits(&n, SITE, true);
        // road_3 ends three chains (road_1, road_2, itself); each barrel only its own
        assert_eq!(m.iter().map(|c| c.outfall).collect::<Vec<_>>(), vec![false, false, false, false, true, false]);
        assert_eq!((m[0].next, m[1].next, m[4].next, m[5].next), (Some(4), Some(4), None, None));
        // a tie keeps the first listed: two lone outfalls at one node
        let mut two = vec![
            DrainConduit { ix: 0.0, iy: 0.0, rim: 1.0, ox: 5.0, oy: 5.0, next: None, outfall: true },
            DrainConduit { ix: 1.0, iy: 0.0, rim: 1.0, ox: 5.0, oy: 5.0, next: None, outfall: true },
        ];
        trunk_rule(&mut two, |_| 9);
        assert_eq!((two[0].outfall, two[1].outfall, two[1].next), (true, false, Some(0)));
        // a broken conduit is not handed over, and the chain before it ends there
        let mut b = net();
        b.links[3].broken = true;
        let (m, links) = site_conduits(&b, SITE, true);
        assert_eq!(links, vec![0, 1, 2, 4, 5]);
        assert_eq!(m[2].next, None, "road_1 no longer reaches road_3");
        // now each outfall ends one chain of its own, and the first listed is the trunk
        assert_eq!(m.iter().map(|c| c.outfall).collect::<Vec<_>>(), vec![true, false, false, false, false]);
    }

    #[test]
    fn an_outlet_is_classed_by_where_its_chain_ends() {
        let n = net();
        assert_eq!(barrels(&n), vec![0, 1], "the conduits whose inlet node carries a surveyed invert");
        let mut more = net();
        more.nodes[2].invert_ft = Some(95.0);
        assert_eq!(barrels(&more), vec![0, 1], "a grown survey falls back to the two ids");
        // the barrels' terminals in the un-merged list are the barrels themselves
        let (cds, links) = site_conduits(&n, SITE, false);
        let run = Run { r: empty(), cds, links, cell: 2.0, w: 1, h: 1, secs: 0.0 };
        let t = herman_terminals(&run, &n);
        assert_eq!(t, vec![0, 1]);
        assert_eq!(class_of(SinkKind::Lake, None, &t), 0);
        assert_eq!(class_of(SinkKind::Outfall, Some(1), &t), 1);
        assert_eq!(class_of(SinkKind::Outfall, Some(4), &t), 2, "the road drain's outfall is the ponds' class");
        for k in [SinkKind::Off, SinkKind::Loop, SinkKind::Flat, SinkKind::Pond] {
            assert_eq!(class_of(k, None, &t), 3);
        }
        // in the merged list a barrel's chain runs on to the trunk
        let (cds, links) = site_conduits(&n, SITE, true);
        let run = Run { r: empty(), cds, links, cell: 2.0, w: 1, h: 1, secs: 0.0 };
        assert_eq!(herman_terminals(&run, &n), vec![4]);
    }

    fn empty() -> DrainageResult {
        DrainageResult { cell: 2.0, stride: 1, dw: 1, dh: 1, x0: 0.0, y0: 0.0, ponds_total: 0, loops: 0, flats: 0, pond_sinks: 0, surveyed: 0, n_sinks: 4, loop_sample: Vec::new(), sinks: Vec::new(), ponds: Vec::new(), inlets: Vec::new(), labels: vec![0], first: vec![0], held: None }
    }

    #[test]
    fn things_are_named_as_the_app_names_them() {
        assert_eq!((fmt0(6371234.4), fmt0(2127238.5), fmt0(12.0)), ("6,371,234".into(), "2,127,239".into(), "12".into()));
        assert_eq!((ac(43560.0 * 84.1449), ac(43560.0 * 0.0194), ac(43560.0 * 1234.5)), ("84.14".into(), "0.019".into(), "1,234.50".into()));
        assert_eq!(list_words(&["Green Pond".into(), "Frog Pond".into()]), "Green Pond and Frog Pond");
        assert_eq!(list_words(&["a".into(), "b".into(), "c".into()]), "a, b and c");
        let gis: J = serde_json::from_str(r#"{"features":[
            {"properties":{"layer":"water","name":"Herman Impoundment"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[100,0],[100,100],[0,100],[0,0]]]}},
            {"properties":{"layer":"water","name":"Unnamed Water Feature"},"geometry":{"type":"Polygon","coordinates":[[[200,0],[300,0],[300,100],[200,0]]]}},
            {"properties":{"layer":"water","name":"Frog Pond"},"geometry":{"type":"LineString","coordinates":[[500,0],[600,0]]}},
            {"properties":{"layer":"roads","name":"Herman Road"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,0]]]}}]}"#).unwrap();
        let n = net();
        let names = Names::new(Some(&n), Some(&gis));
        assert_eq!(names.water_names, vec!["Herman Impoundment".to_string(), "Frog Pond".to_string()]);
        assert_eq!(names.pond([50.0, 50.0]), "Herman Impoundment");
        assert_eq!(names.pond([6370000.4, 2127000.6]), "Depression · E 6,370,000, N 2,127,001");
        assert_eq!(names.inlet(2), "g1 structure");
        assert_eq!(names.conduit(4), "g3 structure → outfall structure");
        let mut frog = net();
        frog.nodes[6].name = "Frog Pond outlet".into();
        let fnames = Names::new(Some(&frog), Some(&gis));
        assert_eq!(fnames.from_network(5), Some("Frog Pond".into()), "a pond the polygons miss is named off its outlet structure");
        let run = Run { r: empty(), cds: Vec::new(), links: vec![4], cell: 2.0, w: 1, h: 1, secs: 0.0 };
        let sink = |kind, param, x, y| sbmm_kernels::drainage::SinkOut { label: 0, kind, param, x, y, cells: 1, longest_ft: 0.0, slope_sum: 0.0, rings: Vec::new(), path: Vec::new() };
        assert_eq!(names.sink(&run, &sink(SinkKind::Outfall, 0, 0.0, 0.0)), "outfall structure");
        assert_eq!(sink_id(&run, Some(&n), &sink(SinkKind::Outfall, 0, 0.0, 0.0)), "outfall:road_3");
        assert_eq!(names.sink(&run, &sink(SinkKind::Pond, 7, 50.0, 50.0)), "Herman Impoundment — no outlet");
        assert_eq!(names.sink(&run, &sink(SinkKind::Pond, 7, 150.0, 50.0)), "Closed depression · E 150, N 50");
        assert_eq!(names.sink(&run, &sink(SinkKind::Lake, -1, 0.0, 0.0)), "Clear Lake — direct overland");
    }

    #[test]
    fn a_ring_inside_another_is_its_hole() {
        let sq = |x0: f64, y0: f64, s: f64| vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s]];
        // an island (depth 1) in a catchment, a pond (depth 2) on the island, and a second catchment
        let rings = vec![sq(10.0, 10.0, 20.0), sq(0.0, 0.0, 100.0), sq(15.0, 15.0, 5.0), sq(200.0, 0.0, 10.0)];
        let p = to_polys(&rings);
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].len(), p[0][0][0], p[0][1][0]), (2, [0.0, 0.0], [10.0, 10.0]), "the catchment with the island as its hole");
        assert_eq!((p[1].len(), p[1][0][0]), (1, [200.0, 0.0]));
        assert_eq!((p[2].len(), p[2][0][0]), (1, [15.0, 15.0]), "the pond on the island is solid again");
        let pp = parts(&rings);
        assert_eq!(pp.iter().map(|r| r.1).collect::<Vec<_>>(), vec![false, true, false, false]);
    }
}
