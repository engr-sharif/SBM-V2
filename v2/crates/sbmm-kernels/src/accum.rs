//! `accum` — v19 Phase 3, flow accumulation (docs/V19_HYDRO3_SPEC.md §2).
//!
//! One number per cell: the area that drains THROUGH it, in square feet,
//! counting the cell itself. The physics is the drainage map's, cell for cell:
//! the same filled DEM with the same conduit-inlet seeding and the same parent
//! forest, the same pond components (`F > z`, at the MINIMUM `F` over the
//! component), the same pointer rules, a conduit a topological shortcut. It is
//! still terrain only — area, never discharge.
//!
//! The JavaScript DUPLICATES the drainage map's field rather than sharing it
//! (`accField`), with the sink table collapsed to "-1 = it leaves the model",
//! and that duplicate is what is ported here, as written. Two methods:
//!
//! * `D8` — steepest descent on effective elevation, exactly drainage's §4;
//!   the identity against the drainage map is exact for this one;
//! * `D-infinity` (the job's default) — Tarboton's eight facets on effective
//!   elevation, used only where BOTH receiving cells are strictly lower, so it
//!   cannot add a cycle the D8 field did not have.
//!
//! The accumulation is resolved by a Kahn sweep over a LIFO stack, in the
//! JavaScript's order: which cell is popped first and the order a cell's two
//! inflows are added decide the last bits of every sum, so neither is touched.
//! Whatever the sweep cannot reach (only a conduit can close a cycle) is
//! reported as `loops`.

use crate::fill::fill_dem_inner;
use crate::geom::{js_atan2, simplify_path, U64Map};
use crate::{js_round, js_to_fixed, Grid, W_DD, W_DI, W_DJ, W_SQ};

const ACC_RIM_EPS: f64 = 1e-3;
const ACC_POND_EPS: f64 = 1e-3;
const ACC_QPI: f64 = std::f64::consts::PI / 4.0;
const ACRE: f64 = 43560.0;

/// Tarboton's eight triangular facets, each (cardinal, diagonal) in grid steps.
const ACC_FACET: [[i32; 4]; 8] = [
    [1, 0, 1, 1], [0, 1, 1, 1], [0, 1, -1, 1], [-1, 0, -1, 1],
    [-1, 0, -1, -1], [0, -1, -1, -1], [0, -1, 1, -1], [1, 0, 1, -1],
];

/// How the flow leaves a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccumMethod {
    /// One of eight directions (`"d8"`).
    D8,
    /// Tarboton's D-infinity (`"dinf"`, and anything that is not `"d8"`).
    Dinf,
}

impl AccumMethod {
    /// The name the result carries (`method`).
    pub fn as_str(&self) -> &'static str { match self { AccumMethod::D8 => "d8", AccumMethod::Dinf => "dinf" } }
}

/// One conduit, the record `js/storm.js` hands the kernel (`job.conduits[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct AccumConduit {
    pub id: String,
    /// The inlet (a sunken pipe mouth already moved by the host).
    pub ix: f64,
    pub iy: f64,
    /// Not finite = the ground at the capture cell (`null` in the JavaScript).
    pub rim: f64,
    pub ox: f64,
    pub oy: f64,
    /// The id of the conduit the chain continues through.
    pub next: Option<String>,
    /// The chain leaves the model here, at the storm outfall.
    pub outfall: bool,
}

/// A label raster handed in for the identity (`job.labels`): the drainage
/// map's terminal label per cell, positioned by its own south-west node.
#[derive(Clone, Copy, Debug)]
pub struct LabelRaster<'a> {
    pub data: &'a [i32],
    pub w: usize,
    pub h: usize,
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
}

/// An accumulation job, with the JavaScript's defaults from [`AccumJob::new`].
#[derive(Clone, Debug)]
pub struct AccumJob<'a> {
    pub grid: &'a Grid,
    /// `method`; D-infinity unless asked for D8.
    pub method: AccumMethod,
    /// Decimation of the display rasters (`stride`, at least 1).
    pub stride: usize,
    /// A cell is a stream cell at or above this accumulation (`streamThreshold_ft2`, 5 ac).
    pub stream_threshold_ft2: f64,
    /// How many stream links the result draws (`maxStreams`, 400).
    pub max_streams: usize,
    pub conduits: Vec<AccumConduit>,
    /// `captureFt` (3 ft).
    pub capture_ft: f64,
    /// `labels`: when present the exits are summed by label (`byLabel`).
    pub labels: Option<LabelRaster<'a>>,
    /// Points to report the full-resolution value at.
    pub probes: Vec<[f64; 2]>,
}

impl<'a> AccumJob<'a> {
    pub fn new(grid: &'a Grid) -> AccumJob<'a> {
        AccumJob { grid, method: AccumMethod::Dinf, stride: 1, stream_threshold_ft2: 5.0 * ACRE,
                   max_streams: 400, conduits: Vec::new(), capture_ft: 3.0, labels: None, probes: Vec::new() }
    }
}

/// What a stream link ends in (`ends`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// The water leaves the model (`"sink"`).
    Sink,
    /// A conduit inlet: a pipe is not a stream (`"conduit"`).
    Conduit,
    /// The link it flows into (`"junction"`).
    Junction,
    /// The next cell is under the threshold (`"below threshold"`).
    BelowThreshold,
    /// The walk ran 400,000 steps (`"guard"`).
    Guard,
}

impl StreamEnd {
    pub fn as_str(&self) -> &'static str {
        match self {
            StreamEnd::Sink => "sink", StreamEnd::Conduit => "conduit", StreamEnd::Junction => "junction",
            StreamEnd::BelowThreshold => "below threshold", StreamEnd::Guard => "guard",
        }
    }
}

/// A stream link of constant Strahler order.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamLink {
    /// Simplified at half a cell.
    pub pts: Vec<[f64; 2]>,
    pub order: i32,
    pub ends: StreamEnd,
    /// Rounded to 0.1 ft, as the JavaScript rounds it.
    pub length_ft: f64,
    pub acc_min_ft2: f64,
    pub acc_max_ft2: f64,
}

/// A probe's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// The node the point fell on.
    pub x: f64,
    pub y: f64,
    pub acc_ft2: f64,
    pub acc_ac: f64,
    pub stream: bool,
    /// Its Strahler order, 0 off the streams.
    pub order: i32,
    /// The level of the pond it stands in, rounded to 0.01 ft.
    pub pond: Option<f64>,
    /// The conduit whose capture cell it is.
    pub conduit: Option<String>,
}

/// What left the model under one label (`byLabel[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct LabelSum {
    pub label: i32,
    pub area_ft2: f64,
    /// Exit cells, not area cells.
    pub cells: i64,
}

/// The accumulation.
#[derive(Clone, Debug, PartialEq)]
pub struct AccumResult {
    pub method: AccumMethod,
    pub cell: f64,
    pub stride: usize,
    /// Size of the display rasters (`w`, `h`).
    pub dw: usize,
    pub dh: usize,
    /// `dCell`.
    pub d_cell: f64,
    /// The window's south-west node.
    pub x0: f64,
    pub y0: f64,
    /// Size of the full-resolution window (`gw`, `gh`).
    pub gw: usize,
    pub gh: usize,
    /// The display raster, the MAXIMUM over each block, ft².
    pub acc: Vec<f32>,
    /// Specific catchment area, `acc / cell`.
    pub sca: Vec<f32>,
    /// 1 where the block holds a stream cell (`channelMask`).
    pub channel_mask: Vec<u8>,
    /// Biggest first, at most `max_streams`.
    pub streams: Vec<StreamLink>,
    pub stream_count: usize,
    /// Links traced before the display budget (`streamLinks`).
    pub stream_links: usize,
    pub stream_cells: usize,
    /// Every link's length, rounded to 0.1 ft.
    pub stream_length_ft: f64,
    pub max_order: i32,
    /// Stream cells per Strahler order, ascending order (`orders`).
    pub orders: Vec<(i32, usize)>,
    pub threshold_ft2: f64,
    pub threshold_ac: f64,
    /// One per probe asked, `None` off the window or on NoData.
    pub probes: Vec<Option<Probe>>,
    /// Biggest first (`byLabel`); empty without labels.
    pub by_label: Vec<LabelSum>,
    pub max_acc_ft2: f64,
    pub max_acc_ac: f64,
    pub surveyed_cells: i64,
    pub surveyed_area_ft2: f64,
    pub exit_total_ft2: f64,
    pub exit_cells: i64,
    pub loops: i64,
    pub flats: i64,
    pub pond_sinks: i64,
    pub pipe_cells: i64,
    /// How many conduits the job carried.
    pub conduits: usize,
}

/// Why the kernel refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccumError {
    /// A cell received more than 65,535 flow edges ("accum: in-degree overflow").
    InDegreeOverflow,
}

/// The field `accField` builds: the pond components and the conduit chains
/// (the filled DEM and its parent forest are handed to the edge loop and
/// dropped there).
struct Field {
    f: Vec<f32>,
    parent: Vec<i32>,
    pond_id: Vec<i32>,
    p_level: Vec<f64>,
    inlet_at: Vec<i16>,
    chain_cell: Vec<i32>,
}

/// `accField`: the conduit index and the filled DEM, built exactly the way
/// `drainage` builds them, then the pond components and the chains.
///
/// The ponds' `via` (the lowest rim inside each) is part of the JavaScript's
/// return and is read by nothing in the kernel, so it is not computed here.
fn acc_field(job: &AccumJob, w: usize, h: usize, cell: f64, x0: f64, y0: f64, z: &[f32]) -> Field {
    let n = w * h;
    let cd = &job.conduits;
    let has_cd = !cd.is_empty();
    let mut inlet_at = vec![-1i16; if has_cd { n } else { 0 }];
    let mut sink_i: Vec<i32> = Vec::new();
    let mut sink_k: Vec<f64> = Vec::new();
    if has_cd {
        let cap = job.capture_ft;
        // the capture discs live in a sparse map with the JavaScript Map's own
        // insertion order; a re-set does not move a key
        let mut dkey = U64Map::new(1024);
        let mut dcell: Vec<usize> = Vec::new();
        let mut dval: Vec<f64> = Vec::new();
        let crc_f = (cap / cell).ceil();
        let crc = if crc_f.is_nan() { None } else { Some(crc_f.max(0.0) as i64) };
        for (k, c) in cd.iter().enumerate() {
            let Some(crc) = crc else { break };
            let ki = js_round((c.ix - x0) / cell) as i64;
            let kj = js_round((c.iy - y0) / cell) as i64;
            for cjj in (kj - crc)..=(kj + crc) {
                if cjj < 0 || cjj >= h as i64 { continue; }
                for cii in (ki - crc)..=(ki + crc) {
                    if cii < 0 || cii >= w as i64 { continue; }
                    let kdx = x0 + cii as f64 * cell - c.ix;
                    let kdy = y0 + cjj as f64 * cell - c.iy;
                    let kd = (kdx * kdx + kdy * kdy).sqrt();
                    if kd > cap { continue; }
                    let kidx = cjj as usize * w + cii as usize;
                    if z[kidx].is_nan() { continue; }
                    let slot = dkey.entry(kidx as u64, dval.len() as u32) as usize;
                    if slot == dval.len() {
                        dval.push(kd); dcell.push(kidx); inlet_at[kidx] = k as i16;
                    } else if kd < dval[slot] {
                        dval[slot] = kd; inlet_at[kidx] = k as i16;
                    }
                }
            }
        }
        // an inlet's OWN nearest cell is always a capture cell, whatever
        // captureFt says (3 ft does not reach the centre of a 4-ft cell)
        for (k, c) in cd.iter().enumerate() {
            let ni2 = js_round((c.ix - x0) / cell);
            let nj2 = js_round((c.iy - y0) / cell);
            if ni2 < 0.0 || nj2 < 0.0 || ni2 >= w as f64 || nj2 >= h as f64 { continue; }
            let nidx = nj2 as usize * w + ni2 as usize;
            if z[nidx].is_nan() || dkey.has(nidx as u64) { continue; }
            dkey.entry(nidx as u64, dval.len() as u32);
            dval.push(0.0); dcell.push(nidx);
            inlet_at[nidx] = k as i16;
        }
        for &ix in &dcell {
            let r = cd[inlet_at[ix] as usize].rim;
            sink_i.push(ix as i32);
            sink_k.push(if r.is_finite() { r } else { z[ix] as f64 });
        }
    }

    let mut parent = vec![0i32; n];
    let mut f = vec![0f32; n];
    fill_dem_inner(z, w, h, &sink_i, &sink_k, &mut f, Some(&mut parent));

    // the ponds: the connected components of F > z, at the MINIMUM F over the
    // component, walked with the JavaScript's LIFO stack
    let mut pond_id = vec![0i32; n];
    let mut p_level: Vec<f64> = vec![0.0];
    let mut stk: Vec<i32> = Vec::with_capacity(1 << 16);
    let wet = |ix: usize, f: &[f32]| -> bool { !z[ix].is_nan() && (f[ix] as f64) > z[ix] as f64 + ACC_POND_EPS };
    let (wi, hi) = (w as i32, h as i32);
    for j in 0..h {
        for i in 0..w {
            let c = j * w + i;
            if pond_id[c] != 0 || !wet(c, &f) { continue; }
            let pid = p_level.len() as i32;
            stk.clear();
            stk.push(c as i32);
            pond_id[c] = pid;
            let mut level = f[c] as f64;
            while let Some(uv) = stk.pop() {
                let u = uv as usize;
                let ui = (u % w) as i32;
                let uj = ((u - u % w) / w) as i32;
                if (f[u] as f64) < level { level = f[u] as f64; }
                for t in 0..8 {
                    let ni = ui + W_DI[t];
                    let nj = uj + W_DJ[t];
                    if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                    let vi = nj as usize * w + ni as usize;
                    if pond_id[vi] == pid || z[vi].is_nan() { continue; }
                    if pond_id[vi] == 0 && wet(vi, &f) { pond_id[vi] = pid; stk.push(vi as i32); }
                }
            }
            p_level.push(level);
        }
    }
    drop(stk);

    // each conduit's chain resolved once: the cell the water reappears in, or
    // -1 where the chain leaves the model (an outfall, or off the surveyed ground)
    let nc = cd.len();
    let mut chain_cell = vec![-1i32; nc];
    if has_cd {
        // `cdIx[id]` keeps the LAST conduit of an id
        let cd_ix = |id: &str| -> i32 { cd.iter().rposition(|q| q.id == id).map_or(-1, |p| p as i32) };
        let mut seen_c = vec![-1i32; nc];
        for k in 0..nc {
            let mut cur2 = k;
            let mut last = k;
            loop {
                if seen_c[cur2] == k as i32 { break; }
                seen_c[cur2] = k as i32;
                last = cur2;
                if cd[cur2].outfall { break; }
                let nx = cd[cur2].next.as_deref().map_or(-1, cd_ix);
                if nx < 0 { break; }
                cur2 = nx as usize;
            }
            let cl = &cd[last];
            chain_cell[k] = if cl.outfall { -1 } else {
                let oi = js_round((cl.ox - x0) / cell);
                let oj = js_round((cl.oy - y0) / cell);
                if oi >= 0.0 && oj >= 0.0 && oi < w as f64 && oj < h as f64
                    && !z[oj as usize * w + oi as usize].is_nan() { (oj as usize * w + oi as usize) as i32 } else { -1 }
            };
        }
    }
    Field { f, parent, pond_id, p_level, inlet_at, chain_cell }
}

/// Build the accumulation.
pub fn accum(job: &AccumJob) -> Result<AccumResult, AccumError> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let n = w * h;
    let z: &[f32] = &g.z;
    let (x0, y0) = g.origin();
    let stride = job.stride.max(1);
    let dinf = job.method != AccumMethod::D8;
    let a2 = cell * cell;
    let thr = job.stream_threshold_ft2;
    let cd = &job.conduits;
    let has_cd = !cd.is_empty();

    let fld = acc_field(job, w, h, cell, x0, y0, z);
    let Field { f, parent, pond_id, p_level, inlet_at, chain_cell } = fld;
    let eff_of = |idx: usize| -> f64 { let pk = pond_id[idx]; if pk != 0 { p_level[pk as usize] } else { z[idx] as f64 } };
    let rim_le = |kk: i16, at: usize, lev: f64| -> bool {
        let r = cd[kk as usize].rim;
        (if r.is_finite() { r } else { z[at] as f64 }) <= lev + ACC_RIM_EPS
    };

    /* ---- the flow edges ------------------------------------------------
       t1/t2 are the two receiving cells (-1 = the water leaves the model) and
       f2 the share going to t2. Under D8 there is never a second receiver, so
       t2/f2 are not allocated at all (172 MB at 2 ft). The JavaScript's `mode`
       array is written and never read, and is not kept. */
    let mut t1 = vec![0i32; n];
    let mut t2 = vec![-1i32; if dinf { n } else { 0 }];
    let mut f2 = vec![0f32; if dinf { n } else { 0 }];
    let mut via_pipe = vec![0u8; n];
    let (mut flats, mut pond_sinks, mut pipe_cells) = (0i64, 0i64, 0i64);
    for j in 0..h {
        for i in 0..w {
            let c = j * w + i;
            if z[c].is_nan() { t1[c] = -1; continue; }
            let pk = pond_id[c];
            let mut single: i32 = -2;
            if pk != 0 {
                if has_cd && inlet_at[c] >= 0 && (parent[c] < 0 || rim_le(inlet_at[c], c, p_level[pk as usize])) {
                    t1[c] = chain_cell[inlet_at[c] as usize];
                    via_pipe[c] = 1; pipe_cells += 1;
                    continue;
                }
                let pp0 = parent[c];
                if pp0 >= 0 && pp0 != c as i32 && !z[pp0 as usize].is_nan()
                    && (pond_id[pp0 as usize] == pk || (z[pp0 as usize] as f64) <= p_level[pk as usize] + 1e-9) {
                    single = pp0;
                }
            }
            if single == -2 && has_cd && inlet_at[c] >= 0 {
                t1[c] = chain_cell[inlet_at[c] as usize];
                via_pipe[c] = 1; pipe_cells += 1;
                continue;
            }
            if single >= 0 { t1[c] = single; continue; }
            if i == 0 || j == 0 || i == w - 1 || j == h - 1 { t1[c] = -1; continue; }
            // steepest descent on EFFECTIVE elevation, drainage's §4 exactly:
            // a NoData neighbour ends the run where it is found
            let ze = if pk != 0 { p_level[pk as usize] } else { z[c] as f64 };
            let mut best = -1i32;
            let mut bd = -1f64;
            let mut nod = false;
            for t in 0..8 {
                let vi = ((j as i32 + W_DJ[t]) as usize) * w + (i as i32 + W_DI[t]) as usize;
                let zv = z[vi];
                if zv.is_nan() { nod = true; break; }
                let pv = pond_id[vi];
                let dr = (ze - if pv != 0 { p_level[pv as usize] } else { zv as f64 }) / W_DD[t];
                if dr > 1e-9 && dr > bd { bd = dr; best = vi as i32; }
            }
            if nod { t1[c] = -1; continue; }
            if best >= 0 {
                t1[c] = best;
                if dinf && pk == 0 { dinf_split(i, j, c, ze, w, h, cell, z, &eff_of, &mut t1, &mut t2, &mut f2); }
                continue;
            }
            if pk != 0 { pond_sinks += 1; t1[c] = -1; continue; }
            let pp = parent[c];
            if pp >= 0 && pp != c as i32 && !z[pp as usize].is_nan() { t1[c] = pp; continue; }
            flats += 1;
            t1[c] = -1;
        }
    }
    // the fill's own arrays are not read below: the edges ARE the pointer field
    drop(f);
    drop(parent);

    /* ---- the topological sweep (Kahn) ---------------------------------- */
    let mut indeg = vec![0u16; n];
    let mut live = 0usize;
    for c in 0..n {
        if z[c].is_nan() { continue; }
        live += 1;
        let b = t1[c];
        if b >= 0 {
            if indeg[b as usize] == 65535 { return Err(AccumError::InDegreeOverflow); }
            indeg[b as usize] += 1;
        }
        let d = if dinf { t2[c] } else { -1 };
        if d >= 0 {
            if indeg[d as usize] == 65535 { return Err(AccumError::InDegreeOverflow); }
            indeg[d as usize] += 1;
        }
    }
    let mut acc = vec![0f64; n];
    let mut stack = vec![0i32; live + 1];
    let mut sp = 0usize;
    for c in 0..n {
        if z[c].is_nan() { continue; }
        acc[c] = a2;
        if indeg[c] == 0 { stack[sp] = c as i32; sp += 1; }
    }
    let mut order = vec![0i32; live];
    let mut on2 = 0usize;
    let mut exit_total = 0f64;
    let mut exit_cells = 0i64;
    let lab = job.labels.filter(|l| !l.data.is_empty());
    // per label: (area, exit cells), indexed by the label itself so the list
    // comes out in ascending label order, the order a JavaScript object keyed
    // by integers iterates in
    let mut by_lab: Vec<Option<(f64, i64)>> = Vec::new();
    while sp > 0 {
        sp -= 1;
        let c = stack[sp] as usize;
        order[on2] = c as i32;
        on2 += 1;
        let av = acc[c];
        let b = t1[c];
        let (d, p2f) = if dinf { (t2[c], f2[c] as f64) } else { (-1, 0.0) };
        if b >= 0 {
            let bu = b as usize;
            acc[bu] += if d >= 0 { av * (1.0 - p2f) } else { av };
            indeg[bu] -= 1;
            if indeg[bu] == 0 { stack[sp] = b; sp += 1; }
        }
        if d >= 0 {
            let du = d as usize;
            acc[du] += av * p2f;
            indeg[du] -= 1;
            if indeg[du] == 0 { stack[sp] = d; sp += 1; }
        }
        if b < 0 && d < 0 {
            exit_total += av;
            exit_cells += 1;
            if let Some(l) = lab {
                let ii = c % w;
                let jj = (c - ii) / w;
                let lx = x0 + ii as f64 * cell;
                let ly = y0 + jj as f64 * cell;
                let li = js_round((lx - l.x0) / l.cell);
                let lj = js_round((ly - l.y0) / l.cell);
                if li >= 0.0 && lj >= 0.0 && li < l.w as f64 && lj < l.h as f64 {
                    let lv = l.data[lj as usize * l.w + li as usize];
                    if lv >= 0 {
                        let k = lv as usize;
                        if by_lab.len() <= k { by_lab.resize(k + 1, None); }
                        let e = by_lab[k].get_or_insert((0.0, 0));
                        e.0 += av;
                        e.1 += 1;
                    }
                }
            }
        }
    }
    let loops = (live - on2) as i64;
    drop(indeg);
    drop(stack);

    /* ---- the streams ---------------------------------------------------
       Every cell over the threshold, chained along the PRIMARY direction (the
       larger of the two D-infinity shares), decomposed into links of constant
       Strahler order. A link that ends at a conduit inlet says so. */
    let primary_of = |idx: usize| -> i32 {
        if dinf && t2[idx] >= 0 && f2[idx] > 0.5 { return t2[idx]; }
        t1[idx]
    };
    let mut s_cells: Vec<usize> = Vec::new();
    for &cv in order.iter().take(on2) {
        let c = cv as usize;
        if !z[c].is_nan() && acc[c] >= thr { s_cells.push(c); }
    }
    let ns = s_cells.len();
    let mut s_idx = U64Map::new(ns.max(16));
    for (k, &c) in s_cells.iter().enumerate() { s_idx.entry(c as u64, k as u32); }
    let s_get = |c: i32| -> Option<usize> { if c < 0 { None } else { s_idx.get(c as u64).map(|v| v as usize) } };
    // `sIdx.get(sCells[k])` is k itself: the stream cells are distinct
    let mut up_count = vec![0i32; ns];
    for &c in &s_cells {
        if let Some(t) = s_get(primary_of(c)) { up_count[t] += 1; }
    }
    // Strahler in the sweep's own topological order
    let mut s_order = vec![0i32; ns];
    let mut s_max = vec![0i32; ns];
    let mut s_max_n = vec![0i32; ns];
    for (kk, &c) in s_cells.iter().enumerate() {
        let o = if up_count[kk] == 0 { 1 } else if s_max_n[kk] >= 2 { s_max[kk] + 1 } else { s_max[kk] };
        s_order[kk] = o;
        if let Some(dk) = s_get(primary_of(c)) {
            if o > s_max[dk] { s_max[dk] = o; s_max_n[dk] = 1; }
            else if o == s_max[dk] { s_max_n[dk] += 1; }
        }
    }
    let mut max_order = 0i32;
    let mut ord_count: Vec<usize> = Vec::new();
    for &o in &s_order {
        if o > max_order { max_order = o; }
        let ou = o as usize;
        if ord_count.len() <= ou { ord_count.resize(ou + 1, 0); }
        ord_count[ou] += 1;
    }
    let orders: Vec<(i32, usize)> = ord_count.iter().enumerate().filter(|(_, &c)| c > 0).map(|(o, &c)| (o as i32, c)).collect();
    // a link starts at a head, at a junction, or where a pipe puts water back on the ground
    let mut link_start = vec![0u8; ns];
    for (kx, &c) in s_cells.iter().enumerate() {
        if up_count[kx] != 1 || via_pipe[c] != 0 { link_start[kx] = 1; }
    }
    for &c in &s_cells {
        if via_pipe[c] == 0 { continue; }
        if let Some(t) = s_get(primary_of(c)) { link_start[t] = 1; }
    }
    let node = |c: usize| -> [f64; 2] { let ci = c % w; [x0 + ci as f64 * cell, y0 + ((c - ci) / w) as f64 * cell] };
    let mut streams: Vec<StreamLink> = Vec::new();
    let mut s_len = 0f64;
    let mut seen_link = vec![0u8; ns];
    for k0 in 0..ns {
        if link_start[k0] == 0 || seen_link[k0] != 0 { continue; }
        let mut cur = s_cells[k0];
        let mut pts: Vec<[f64; 2]> = Vec::new();
        let (mut acc_min, mut acc_max) = (acc[cur], acc[cur]);
        let ord = s_order[k0];
        let ends;
        let mut guard = 0u32;
        loop {
            pts.push(node(cur));
            if acc[cur] > acc_max { acc_max = acc[cur]; }
            if acc[cur] < acc_min { acc_min = acc[cur]; }
            if via_pipe[cur] != 0 { ends = StreamEnd::Conduit; break; }
            let nx = primary_of(cur);
            if nx < 0 { ends = StreamEnd::Sink; break; }
            let Some(nk) = s_get(nx) else { ends = StreamEnd::BelowThreshold; break };
            let gd = guard;
            guard += 1;
            if gd > 400000 { ends = StreamEnd::Guard; break; }
            let nxu = nx as usize;
            if link_start[nk] != 0 && nxu != cur {
                pts.push(node(nxu));
                ends = if via_pipe[nxu] != 0 { StreamEnd::Conduit } else { StreamEnd::Junction };
                break;
            }
            seen_link[nk] = 1;
            cur = nxu;
        }
        seen_link[k0] = 1;
        if pts.len() < 2 { continue; }
        let mut lf = 0f64;
        for q in 1..pts.len() {
            let dx = pts[q][0] - pts[q - 1][0];
            let dy = pts[q][1] - pts[q - 1][1];
            lf += (dx * dx + dy * dy).sqrt();
        }
        s_len += lf;
        streams.push(StreamLink { pts: simplify_path(&pts, cell * 0.5), order: ord, ends,
                                  length_ft: js_to_fixed(lf, 1), acc_min_ft2: acc_min, acc_max_ft2: acc_max });
    }
    let stream_links = streams.len();
    // biggest first (a stable sort, as the JavaScript's is), then the display budget
    streams.sort_by(|a, b| b.acc_max_ft2.partial_cmp(&a.acc_max_ft2).unwrap_or(std::cmp::Ordering::Equal));
    streams.truncate(job.max_streams);

    /* ---- the probes: FULL-resolution values where the host asked -------- */
    let probes: Vec<Option<Probe>> = job.probes.iter().map(|p| {
        let pi = js_round((p[0] - x0) / cell);
        let pj = js_round((p[1] - y0) / cell);
        if pi < 0.0 || pj < 0.0 || pi >= w as f64 || pj >= h as f64 { return None; }
        let (pi, pj) = (pi as usize, pj as usize);
        let pidx = pj * w + pi;
        if z[pidx].is_nan() { return None; }
        let pk = pond_id[pidx];
        Some(Probe {
            x: x0 + pi as f64 * cell, y: y0 + pj as f64 * cell,
            acc_ft2: acc[pidx], acc_ac: acc[pidx] / ACRE, stream: acc[pidx] >= thr,
            order: s_get(pidx as i32).map_or(0, |k| s_order[k]),
            pond: if pk != 0 { Some(js_to_fixed(p_level[pk as usize], 2)) } else { None },
            conduit: if has_cd && inlet_at[pidx] >= 0 { Some(cd[inlet_at[pidx] as usize].id.clone()) } else { None },
        })
    }).collect();

    /* ---- the display rasters: the MAXIMUM over each block, never a sample:
       a channel is one cell wide and a sampled decimation loses it --------- */
    let dw = w.div_ceil(stride).max(1);
    let dh = h.div_ceil(stride).max(1);
    let mut d_acc = vec![0f32; dw * dh];
    let mut d_sca = vec![0f32; dw * dh];
    let mut d_chan = vec![0u8; dw * dh];
    for j in 0..dh {
        for i in 0..dw {
            let mut bm = f64::NAN;
            for jj in (j * stride)..h.min((j + 1) * stride) {
                for ii in (i * stride)..w.min((i + 1) * stride) {
                    let s = jj * w + ii;
                    if z[s].is_nan() { continue; }
                    if bm.is_nan() || acc[s] > bm { bm = acc[s]; }
                }
            }
            let o = j * dw + i;
            d_acc[o] = if bm.is_nan() { 0.0 } else { bm as f32 };
            d_sca[o] = if bm.is_nan() { 0.0 } else { (bm / cell) as f32 };
            d_chan[o] = if !bm.is_nan() && bm >= thr { 1 } else { 0 };
        }
    }
    let mut max_acc = 0f64;
    let mut surveyed = 0i64;
    for c in 0..n {
        if z[c].is_nan() { continue; }
        surveyed += 1;
        if acc[c] > max_acc { max_acc = acc[c]; }
    }
    let mut by_label: Vec<LabelSum> = by_lab.iter().enumerate()
        .filter_map(|(k, e)| e.map(|(a, c)| LabelSum { label: k as i32, area_ft2: a, cells: c })).collect();
    by_label.sort_by(|a, b| b.area_ft2.partial_cmp(&a.area_ft2).unwrap_or(std::cmp::Ordering::Equal));

    Ok(AccumResult {
        method: if dinf { AccumMethod::Dinf } else { AccumMethod::D8 }, cell, stride, dw, dh,
        d_cell: cell * stride as f64, x0, y0, gw: w, gh: h,
        acc: d_acc, sca: d_sca, channel_mask: d_chan,
        stream_count: streams.len(), streams, stream_links, stream_cells: ns,
        stream_length_ft: js_to_fixed(s_len, 1), max_order, orders,
        threshold_ft2: thr, threshold_ac: thr / ACRE, probes, by_label,
        max_acc_ft2: max_acc, max_acc_ac: max_acc / ACRE,
        surveyed_cells: surveyed, surveyed_area_ft2: surveyed as f64 * a2,
        exit_total_ft2: exit_total, exit_cells, loops, flats, pond_sinks, pipe_cells,
        conduits: cd.len(),
    })
}

/// Tarboton (1997) over the eight facets, on EFFECTIVE elevation so a pond is
/// a flat lid rather than a hole. A facet's split is used only where BOTH of
/// its receiving cells are strictly lower than this one; anything else keeps
/// the D8 answer already in `t1`.
#[allow(clippy::too_many_arguments)]
fn dinf_split(i: usize, j: usize, c: usize, e0: f64, w: usize, h: usize, cell: f64, z: &[f32],
              eff_of: &dyn Fn(usize) -> f64, t1: &mut [i32], t2: &mut [i32], f2: &mut [f32]) {
    let (mut bs, mut br, mut bi1, mut bi2) = (-1f64, 0f64, -1i64, -1i64);
    let (wi, hi) = (w as i64, h as i64);
    for fq in ACC_FACET.iter() {
        let i1 = i as i64 + fq[0] as i64;
        let j1 = j as i64 + fq[1] as i64;
        let i2 = i as i64 + fq[2] as i64;
        let j2 = j as i64 + fq[3] as i64;
        if i1 < 0 || j1 < 0 || i1 >= wi || j1 >= hi { continue; }
        if i2 < 0 || j2 < 0 || i2 >= wi || j2 >= hi { continue; }
        let k1 = (j1 * wi + i1) as usize;
        let k2 = (j2 * wi + i2) as usize;
        if z[k1].is_nan() || z[k2].is_nan() { continue; }
        let e1 = eff_of(k1);
        let e2 = eff_of(k2);
        let s1 = (e0 - e1) / cell;
        let s2 = (e1 - e2) / cell;
        let mut r = js_atan2(s2, s1);
        let mut s = (s1 * s1 + s2 * s2).sqrt();
        if r < 0.0 { r = 0.0; s = s1; }
        else if r > ACC_QPI { r = ACC_QPI; s = (e0 - e2) / (cell * W_SQ); }
        if s > bs { bs = s; br = r; bi1 = k1 as i64; bi2 = k2 as i64; }
    }
    if bs <= 0.0 || bi1 < 0 { return; }
    let (b1, b2) = (bi1 as usize, bi2 as usize);
    let p2 = br / ACC_QPI;
    let p1 = 1.0 - p2;
    let lo1 = eff_of(b1) < e0 - 1e-9;
    let lo2 = eff_of(b2) < e0 - 1e-9;
    if p2 > 1e-6 && p1 > 1e-6 && lo1 && lo2 { t1[c] = b1 as i32; t2[c] = b2 as i32; f2[c] = p2 as f32; }
    else if p2 >= 1.0 - 1e-6 && lo2 { t1[c] = b2 as i32; }
    else if p1 >= 1.0 - 1e-6 && lo1 { t1[c] = b1 as i32; }
}
