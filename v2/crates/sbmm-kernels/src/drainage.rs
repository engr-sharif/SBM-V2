//! `drainage` — v14 Phase 1, the drainage map (docs/V14_DRAINAGE_SPEC.md).
//!
//! ONE LABEL PER CELL: the outlet that cell drains to. The same physics the
//! raindrop uses — the filled DEM with conduit inlets seeded at their rims,
//! ponds read at their level, conduits as topological shortcuts — run once
//! over the whole window. Terrain only: no rainfall, no runoff, no time.
//!
//! Sections 1–7 of the JavaScript, the polygon tracing and the longest flow
//! paths included, as `wasm/sbmm-kernels` ported them. The three rulings the
//! kernel makes for itself are reproduced exactly:
//!
//! * the ponds are the connected components of `F > z` (`POND_EPS`), and the
//!   pour level is the MINIMUM `F` over the component, not the maximum;
//! * a pond cell points at `parent[c]`, not at the outlet — and only while
//!   the parent is in the same pond or its ground is at or below the pond's
//!   level (the one-cell-component rule);
//! * `RIM_EPS` is 1e-3 ft, not 1e-9: `F` is an f32 and a surveyed invert an
//!   f64, and `rim <= level` fails by one ULP on exactly the cell the
//!   analysis turns on.
//!
//! The result is in indices (sink kinds, conduit and pond numbers); the
//! naming (`"outfall:<id>"`, `toFixed` strings) is the host's, as it is in V1.

use crate::fill::fill_dem_inner;
use crate::geom::{dilate_mask, id_rings, mask_rings, ring_mask, simplify_path};
use crate::{js_round, point_in_poly, Grid, W_DD, W_DI, W_DJ};

const POND_EPS: f64 = 1e-3;
const RIM_EPS: f64 = 1e-3;

/// What a sink is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkKind {
    /// Left the survey into Clear Lake (the lake mask).
    Lake,
    /// Left the survey elsewhere (or the window edge).
    Off,
    /// A pointer cycle (only a conduit can make one).
    Loop,
    /// A flat with no pointer.
    Flat,
    /// The end of a conduit chain marked `outfall`; `param` is that conduit.
    Outfall,
    /// A closed depression; `param` is the pond number.
    Pond,
}

const K_LAKE: i32 = 0;
const K_OFF: i32 = 1;
const K_LOOP: i32 = 2;
const K_FLAT: i32 = 3;
const K_OUTFALL: i32 = 4;
const K_POND: i32 = 5;

fn kind_of(k: i32) -> SinkKind {
    match k {
        K_LAKE => SinkKind::Lake, K_OFF => SinkKind::Off, K_LOOP => SinkKind::Loop,
        K_FLAT => SinkKind::Flat, K_OUTFALL => SinkKind::Outfall, _ => SinkKind::Pond,
    }
}

/// One conduit, as the drainage map needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct DrainConduit {
    pub ix: f64,
    pub iy: f64,
    /// NaN = the ground at the inlet.
    pub rim: f64,
    pub ox: f64,
    pub oy: f64,
    /// Index of the conduit starting at this one's outlet node.
    pub next: Option<usize>,
    /// The chain ends here, at the storm outfall.
    pub outfall: bool,
}

/// A drainage job, with the JavaScript's defaults from [`DrainageJob::new`].
#[derive(Clone, Debug)]
pub struct DrainageJob<'a> {
    pub grid: &'a Grid,
    pub min_pond_depth: f64,
    /// Decimation of the returned label rasters (and of the outline tracing).
    pub stride: usize,
    /// Accumulate flow distance for the longest paths.
    pub longest: bool,
    pub conduits: Vec<DrainConduit>,
    pub capture_ft: f64,
    /// Clear Lake, so a run that leaves the survey can say which way it left.
    pub lake_ring: Option<Vec<[f64; 2]>>,
    pub lake_buffer: f64,
    /// `None` = `cell * stride`.
    pub outline_tol: Option<f64>,
    pub min_poly_cells: i32,
    pub max_polys: i32,
    pub max_ponds: i32,
    /// Ponds the water is HELD in (a design storm routes each through its own
    /// stage table): the map then also says, cell by cell, which of them the
    /// water meets FIRST ([`DrainageResult::held`]). The current app has no such
    /// question; empty (the default), nothing here is computed and the answer
    /// is its own.
    pub hold: Vec<Hold>,
}

/// A pond to hold the water in: any point of its water, and its rim's low point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub at: [f64; 2],
    pub rim: Option<[f64; 2]>,
}

/// What meets which of the held ponds first.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub ponds: Vec<HeldPond>,
    /// Which held pond each decimated cell's water meets first; [`NO_POND`]
    /// where it meets none, -1 where there is no ground.
    pub labels: Vec<i32>,
    /// Cells whose water meets none of them.
    pub free_cells: i64,
    /// Per conduit of the job: the held pond the water that comes out of its
    /// chain meets next, by the ground it lands on.
    pub conduit_next: Vec<Option<usize>>,
}

/// [`Held::labels`]: surveyed ground whose water meets no held pond.
pub const NO_POND: i32 = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct HeldPond {
    /// Its own catchment: every cell whose path meets this pond before any other
    /// held one, its own water included. A depression on the way that is not
    /// held is taken as full: it passes on what reaches it.
    pub cells: i64,
    /// The longest way in over the ground (pipes not counted), and that way.
    pub longest_ft: f64,
    pub path: Vec<[f64; 2]>,
    /// The held pond water over its rim meets next, and where that water starts
    /// down: the nearest ground to the rim's low point that does not drain back in.
    pub rim_next: Option<usize>,
    pub rim_from: Option<[f64; 2]>,
}

impl<'a> DrainageJob<'a> {
    pub fn new(grid: &'a Grid) -> DrainageJob<'a> {
        DrainageJob { grid, min_pond_depth: 0.25, stride: 1, longest: true, conduits: Vec::new(),
                      capture_ft: 3.0, lake_ring: None, lake_buffer: 10.0, outline_tol: None,
                      min_poly_cells: 8, max_polys: 240, max_ponds: 60, hold: Vec::new() }
    }
}

/// A terminal label.
#[derive(Clone, Debug, PartialEq)]
pub struct SinkOut {
    /// The label value in `labels`.
    pub label: i32,
    pub kind: SinkKind,
    /// Conduit index for an outfall, pond number for a pond, else -1.
    pub param: i32,
    pub x: f64,
    pub y: f64,
    pub cells: i32,
    pub longest_ft: f64,
    /// Sum over the catchment's cells of the slope in percent.
    pub slope_sum: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
    pub path: Vec<[f64; 2]>,
}

/// A reported (through-)pond.
#[derive(Clone, Debug, PartialEq)]
pub struct PondOut {
    /// The pond's label in `first`.
    pub label: i32,
    pub pond: i32,
    pub level: f64,
    pub zmin: f64,
    pub cells: i32,
    pub sum_z: f64,
    pub via: Option<usize>,
    pub outlet: Option<[f64; 2]>,
    pub entry: [f64; 2],
    /// The terminal label its entry cell drains to.
    pub terminal: i32,
    pub contributing_cells: i32,
    pub longest_ft: f64,
    pub slope_sum: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
    pub contributing_rings: Vec<Vec<[f64; 2]>>,
}

/// An inlet that captures anything, sorted by `cells + via_cells`, largest first.
#[derive(Clone, Debug, PartialEq)]
pub struct InletOut {
    pub label: i32,
    pub conduit: usize,
    pub terminal: i32,
    pub cells: i32,
    pub longest_ft: f64,
    pub slope_sum: f64,
    /// Cells of the ponds that pour into this inlet.
    pub via_cells: i32,
    pub rings: Vec<Vec<[f64; 2]>>,
}

/// The first cell of a detected loop and the chain after it (diagnostic).
#[derive(Clone, Debug, PartialEq)]
pub struct LoopSample { pub x: f64, pub y: f64, pub z: f64, pub pond: i32, pub level: f64, pub inlet: i32 }

/// The drainage map.
#[derive(Clone, Debug, PartialEq)]
pub struct DrainageResult {
    pub cell: f64,
    pub stride: usize,
    /// Size and origin of the decimated label rasters.
    pub dw: usize,
    pub dh: usize,
    pub x0: f64,
    pub y0: f64,
    pub ponds_total: usize,
    pub loops: i64,
    pub flats: i64,
    pub pond_sinks: i64,
    pub surveyed: i64,
    pub n_sinks: usize,
    pub loop_sample: Vec<LoopSample>,
    /// Biggest first.
    pub sinks: Vec<SinkOut>,
    pub ponds: Vec<PondOut>,
    pub inlets: Vec<InletOut>,
    /// Terminal label per decimated cell (-1 = no ground).
    pub labels: Vec<i32>,
    /// First-capture label per decimated cell: sinks from 0, ponds from
    /// `n_sinks`, inlets from `n_sinks + ponds_total + 1`.
    pub first: Vec<i32>,
    /// Which held pond the water meets first, when the job names any.
    pub held: Option<Held>,
}

struct Sink { kind: i32, param: i32, x: f64, y: f64, seen: i32 }

/// Build the drainage map.
pub fn drainage(job: &DrainageJob) -> DrainageResult {
    let g = job.grid;
    let (wu, hu, cell) = (g.sw, g.sh, g.cell);
    let n = wu * hu;
    let z: &[f32] = &g.z;
    let (x0, y0) = g.origin();
    let min_pond_depth = job.min_pond_depth;
    let want_long = job.longest;
    let capture_ft = job.capture_ft;

    // Clear Lake (the host's half in V1): a ring mask, dilated by the buffer
    let lake_v: Option<Vec<u8>> = job.lake_ring.as_ref().filter(|r| r.len() >= 3).map(|r| {
        let m = ring_mask(r, wu, hu, cell, x0, y0);
        dilate_mask(&m, wu, hu, js_round(job.lake_buffer / cell) as i64)
    });
    let lake: Option<&[u8]> = lake_v.as_deref();

    let nc = job.conduits.len();
    let cix: Vec<f64> = job.conduits.iter().map(|c| c.ix).collect();
    let ciy: Vec<f64> = job.conduits.iter().map(|c| c.iy).collect();
    let crim: Vec<f64> = job.conduits.iter().map(|c| if c.rim.is_finite() { c.rim } else { f64::NAN }).collect();
    let cox: Vec<f64> = job.conduits.iter().map(|c| c.ox).collect();
    let coy: Vec<f64> = job.conduits.iter().map(|c| c.oy).collect();
    let cnext: Vec<i32> = job.conduits.iter().map(|c| match c.next { Some(k) if k < nc => k as i32, _ => -1 }).collect();
    let coutf: Vec<u8> = job.conduits.iter().map(|c| c.outfall as u8).collect();
    let clake: Vec<u8> = job.conduits.iter().map(|c| match job.lake_ring.as_ref() {
        Some(r) if r.len() >= 3 && point_in_poly(c.ox, c.oy, r) => 1, _ => 0 }).collect();

    let stride = job.stride.max(1);
    let dw = wu.div_ceil(stride).max(1);
    let dh = hu.div_ceil(stride).max(1);
    let mut dterm = vec![0i32; dw * dh];
    let mut dfirst = vec![0i32; dw * dh];
    let outline_tol = job.outline_tol.unwrap_or(cell * stride as f64);
    let min_poly_cells = job.min_poly_cells;
    let max_polys = job.max_polys;
    let max_ponds = job.max_ponds;

    let wi = wu as i32;
    let hi = hu as i32;
    let idx = |i: i32, j: i32| -> usize { j as usize * wu + i as usize };

    /* ---- 1. the inlet index -------------------------------------------- */
    let has_cd = nc > 0;
    /* i16, not i32: js/compute.js uses an Int16Array here and at 2 ft the
       difference is 43 MB of linear memory on a kernel that already wants
       ~700 MB of it. The conduit count is a couple of dozen. */
    let mut inlet_at = vec![-1i16; if has_cd { n } else { 0 }];
    let mut sink_i: Vec<i32> = Vec::new();
    let mut sink_k: Vec<f64> = Vec::new();
    if has_cd {
        /* The capture discs are a few hundred cells between them, so the
           distances live in a SPARSE map exactly as the JavaScript's own `Map`
           does. A full-grid f64 shadow here was 172 MB of allocation and
           zeroing at 2 ft, and it made the whole kernel slower than the
           JavaScript it replaces -- which is how it was found. */
        let mut dkey = crate::geom::U64Map::new(1024);
        let mut dcell: Vec<usize> = Vec::new();   /* insertion order, the Map's own */
        let mut dval: Vec<f64> = Vec::new();
        let crc = if capture_ft / cell > 0.0 { (capture_ft / cell).ceil() as i32 } else { 0 };
        for k in 0..nc {
            let ki = ((cix[k] - x0) / cell).round() as i32;
            let kj = ((ciy[k] - y0) / cell).round() as i32;
            for cjj in (kj - crc)..=(kj + crc) {
                if cjj < 0 || cjj >= hi { continue; }
                for cii in (ki - crc)..=(ki + crc) {
                    if cii < 0 || cii >= wi { continue; }
                    let kdx = x0 + cii as f64 * cell - cix[k];
                    let kdy = y0 + cjj as f64 * cell - ciy[k];
                    let kd = (kdx * kdx + kdy * kdy).sqrt();
                    if kd > capture_ft { continue; }
                    let kidx = idx(cii, cjj);
                    if z[kidx].is_nan() { continue; }
                    let slot = dkey.entry(kidx as u64, dval.len() as u32);
                    if slot as usize == dval.len() {
                        dval.push(kd); dcell.push(kidx); inlet_at[kidx] = k as i16;
                    } else if kd < dval[slot as usize] {
                        dval[slot as usize] = kd; inlet_at[kidx] = k as i16;
                    }
                }
            }
        }
        /* an inlet's OWN nearest cell is always a capture cell, whatever
           captureFt says -- 3 ft does not reach the centre of a 4-ft cell */
        for k in 0..nc {
            let ni2 = ((cix[k] - x0) / cell).round() as i32;
            let nj2 = ((ciy[k] - y0) / cell).round() as i32;
            if ni2 < 0 || nj2 < 0 || ni2 >= wi || nj2 >= hi { continue; }
            let nidx = idx(ni2, nj2);
            if z[nidx].is_nan() || dkey.has(nidx as u64) { continue; }
            dkey.entry(nidx as u64, dval.len() as u32);
            dval.push(0.0); dcell.push(nidx);
            inlet_at[nidx] = k as i16;
        }
        for ix in &dcell {
            let r = crim[inlet_at[*ix] as usize];
            sink_i.push(*ix as i32);
            sink_k.push(if r.is_finite() { r } else { z[*ix] as f64 });
        }
    }
    let rim_of = |kk: i32, at: usize| -> f64 {
        let r = crim[kk as usize];
        if r.is_finite() { r } else { z[at] as f64 }
    };

    /* ---- 2. the filled DEM, plus the priority-flood parent -------------- */
    let mut parent = vec![0i32; n];
    let mut f = vec![0f32; n];
    fill_dem_inner(z, wu, hu, &sink_i, &sink_k, &mut f, Some(&mut parent));

    /* ---- the sink table -------------------------------------------------- */
    let mut sinks: Vec<Sink> = Vec::new();
    let push_sink = |sinks: &mut Vec<Sink>, kind: i32, param: i32, x: f64, y: f64| -> i32 {
        sinks.push(Sink { kind, param, x, y, seen: -1 });
        (sinks.len() - 1) as i32
    };
    let s_lake = push_sink(&mut sinks, K_LAKE, -1, 0.0, 0.0);
    let s_off = push_sink(&mut sinks, K_OFF, -1, 0.0, 0.0);
    let s_loop = push_sink(&mut sinks, K_LOOP, -1, 0.0, 0.0);
    let s_flat = push_sink(&mut sinks, K_FLAT, -1, 0.0, 0.0);

    macro_rules! mark_sink {
        ($s:expr, $ix:expr) => {{
            let s: i32 = $s;
            let ii: usize = $ix;
            let ss = &mut sinks[s as usize];
            if ss.seen < 0 {
                ss.seen = ii as i32;
                ss.x = x0 + (ii % wu) as f64 * cell;
                ss.y = y0 + ((ii - ii % wu) / wu) as f64 * cell;
            }
            s
        }};
    }

    /* ---- 3. the ponds -- the connected components of F > z -------------- */
    let mut pond_id = vec![0i32; n];
    let mut p_level: Vec<f64> = vec![0.0];
    let mut p_outlet: Vec<i32> = vec![-1];
    let mut p_entry: Vec<i32> = vec![-1];
    let mut p_zmin: Vec<f64> = vec![0.0];
    let mut p_count: Vec<i32> = vec![0];
    let mut p_sumz: Vec<f64> = vec![0.0];
    let mut p_bb: Vec<[i32; 4]> = vec![[0, 0, 0, 0]];
    let mut p_via: Vec<i32> = vec![-1];
    let mut stk: Vec<i32> = Vec::with_capacity(1 << 16);

    let wet = |ix: usize, f: &[f32]| -> bool { !z[ix].is_nan() && (f[ix] as f64) > z[ix] as f64 + POND_EPS };

    for j in 0..hu {
        for i in 0..wu {
            let c = j * wu + i;
            if pond_id[c] != 0 || !wet(c, &f) { continue; }
            let pid = p_level.len() as i32;
            stk.clear();
            stk.push(c as i32);
            pond_id[c] = pid;
            let mut level = f[c] as f64;
            let mut zmin = z[c] as f64;
            let mut count = 0i32;
            let mut sumz = 0f64;
            let mut entry = c as i32;
            let mut bb = [i as i32, j as i32, i as i32, j as i32];
            let mut out_f = f64::INFINITY;
            let mut out_z = f64::INFINITY;
            let mut out_idx = -1i32;
            let mut seed_in = -1i32;
            let mut via_k = -1i32;
            let mut via_cell = -1i32;
            let mut via_rim = f64::INFINITY;
            while let Some(u32v) = stk.pop() {
                let u = u32v as usize;
                let ui = (u % wu) as i32;
                let uj = ((u - u % wu) / wu) as i32;
                count += 1;
                sumz += z[u] as f64;
                if (z[u] as f64) < zmin { zmin = z[u] as f64; entry = u as i32; }
                if (f[u] as f64) < level { level = f[u] as f64; }
                if ui < bb[0] { bb[0] = ui; }
                if uj < bb[1] { bb[1] = uj; }
                if ui > bb[2] { bb[2] = ui; }
                if uj > bb[3] { bb[3] = uj; }
                if has_cd && inlet_at[u] >= 0 {
                    let ru = rim_of(inlet_at[u] as i32, u);
                    if ru < via_rim { via_rim = ru; via_k = inlet_at[u] as i32; via_cell = u as i32; }
                }
                if parent[u] < 0 { seed_in = u as i32; }
                for t in 0..8 {
                    let ni = ui + W_DI[t];
                    let nj = uj + W_DJ[t];
                    if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                    let vi = idx(ni, nj);
                    if pond_id[vi] == pid { continue; }
                    if z[vi].is_nan() { continue; }
                    if pond_id[vi] == 0 && wet(vi, &f) { pond_id[vi] = pid; stk.push(vi as i32); continue; }
                    if has_cd && inlet_at[vi] >= 0 {
                        let rv = rim_of(inlet_at[vi] as i32, vi);
                        if rv <= level + RIM_EPS && rv < via_rim { via_rim = rv; via_k = inlet_at[vi] as i32; via_cell = vi as i32; }
                    }
                }
                /* THE POUR POINT, taken from the priority flood itself */
                let pu = parent[u];
                if pu >= 0 && pond_id[pu as usize] != pid && !z[pu as usize].is_nan() {
                    let fp = f[pu as usize] as f64;
                    let zp = z[pu as usize] as f64;
                    if fp < out_f || (fp == out_f && zp < out_z) { out_f = fp; out_z = zp; out_idx = pu; }
                }
            }
            if has_cd && via_k >= 0 && (via_rim <= level + RIM_EPS || seed_in >= 0) {
                p_outlet.push(via_cell); p_via.push(via_k);
            } else {
                p_outlet.push(out_idx); p_via.push(-1);
            }
            p_level.push(level);
            p_entry.push(entry);
            p_zmin.push(zmin);
            p_count.push(count);
            p_sumz.push(sumz);
            p_bb.push(bb);
        }
    }
    let pn = p_level.len();
    drop(stk);

    /* ---- 4a. the conduit chains ---------------------------------------- */
    let mut chain_cell = vec![-1i32; nc];
    let mut chain_sink = vec![-1i32; nc];
    let mut outfall_sink = vec![-1i32; nc];
    if has_cd {
        let mut seen_c = vec![-1i32; nc];
        for k in 0..nc {
            let mut cur2 = k;
            let mut last = k;
            loop {
                if seen_c[cur2] == k as i32 { break; }
                seen_c[cur2] = k as i32;
                last = cur2;
                if coutf[cur2] != 0 { break; }
                let nx = cnext[cur2];
                if nx < 0 { break; }
                cur2 = nx as usize;
            }
            if coutf[last] != 0 {
                chain_cell[k] = -1;
                if outfall_sink[last] < 0 {
                    outfall_sink[last] = push_sink(&mut sinks, K_OUTFALL, last as i32, cox[last], coy[last]);
                }
                chain_sink[k] = outfall_sink[last];
            } else {
                let oi = ((cox[last] - x0) / cell).round() as i32;
                let oj = ((coy[last] - y0) / cell).round() as i32;
                if oi >= 0 && oj >= 0 && oi < wi && oj < hi && !z[idx(oi, oj)].is_nan() {
                    chain_cell[k] = idx(oi, oj) as i32;
                    chain_sink[k] = -1;
                } else {
                    chain_cell[k] = -1;
                    chain_sink[k] = if clake[last] != 0 { s_lake } else { s_off };
                }
            }
        }
    }

    /* ---- 4b. the flow pointer ------------------------------------------ */
    let mut pointer = vec![0i32; n];
    let mut flats = 0i64;
    let mut pond_sinks_n = 0i64;
    let mut pond_sink_of = vec![-1i32; pn];
    let chain_target = |kk: i32, chain_cell: &Vec<i32>, chain_sink: &Vec<i32>| -> i32 {
        let k = kk as usize;
        if chain_cell[k] >= 0 { chain_cell[k] } else { -2 - chain_sink[k] }
    };
    for j in 0..hu {
        for i in 0..wu {
            let c = j * wu + i;
            if z[c].is_nan() { pointer[c] = -1; continue; }
            let pk = pond_id[c];
            if pk != 0 {
                if has_cd && inlet_at[c] >= 0
                    && (parent[c] < 0 || rim_of(inlet_at[c] as i32, c) <= p_level[pk as usize] + RIM_EPS) {
                    pointer[c] = chain_target(inlet_at[c] as i32, &chain_cell, &chain_sink);
                    continue;
                }
                let pp0 = parent[c];
                if pp0 >= 0 && pp0 != c as i32 && !z[pp0 as usize].is_nan()
                    && (pond_id[pp0 as usize] == pk || (z[pp0 as usize] as f64) <= p_level[pk as usize] + 1e-9) {
                    pointer[c] = pp0;
                    continue;
                }
            }
            if has_cd && inlet_at[c] >= 0 {
                pointer[c] = chain_target(inlet_at[c] as i32, &chain_cell, &chain_sink);
                continue;
            }
            if i == 0 || j == 0 || i == wu - 1 || j == hu - 1 {
                pointer[c] = -2 - mark_sink!(s_off, c);
                continue;
            }
            let ze = if pk != 0 { p_level[pk as usize] } else { z[c] as f64 };
            let mut best = -1i32;
            let mut bd = -1f64;
            let mut nod_n = -1i32;
            for t in 0..8 {
                let vi = ((j as i32 + W_DJ[t]) as usize) * wu + (i as i32 + W_DI[t]) as usize;
                let zv2 = z[vi];
                if zv2.is_nan() { nod_n = vi as i32; break; }
                let pv = pond_id[vi];
                let dr = (ze - if pv != 0 { p_level[pv as usize] } else { zv2 as f64 }) / W_DD[t];
                if dr > 1e-9 && dr > bd { bd = dr; best = vi as i32; }
            }
            if nod_n >= 0 {
                let s = if lake.map(|l| l[nod_n as usize] != 0).unwrap_or(false) { s_lake } else { s_off };
                pointer[c] = -2 - mark_sink!(s, nod_n as usize);
                continue;
            }
            if best >= 0 { pointer[c] = best; continue; }
            if pk != 0 {
                pond_sinks_n += 1;
                let pku = pk as usize;
                if pond_sink_of[pku] < 0 {
                    let e = p_entry[pku] as usize;
                    pond_sink_of[pku] = push_sink(&mut sinks, K_POND, pk,
                        x0 + (e % wu) as f64 * cell, y0 + ((e - e % wu) / wu) as f64 * cell);
                }
                pointer[c] = -2 - mark_sink!(pond_sink_of[pku], c);
                continue;
            }
            let pp = parent[c];
            if pp >= 0 && pp != c as i32 && !z[pp as usize].is_nan() { pointer[c] = pp; continue; }
            flats += 1;
            pointer[c] = -2 - mark_sink!(s_flat, c);
        }
    }
    drop(f);
    let n_sinks = sinks.len();

    /* ---- 5. labels ------------------------------------------------------ */
    let fb_pond = n_sinks as i32;
    let fb_inlet = n_sinks as i32 + pn as i32;
    let mut term = vec![-1i32; n];
    let mut first_l = vec![-1i32; n];
    let want_dist = want_long;
    let mut dist = vec![0f32; if want_dist { n } else { 0 }];
    let mut onwalk = vec![0u8; n];
    let mut stack: Vec<i32> = Vec::with_capacity(1 << 16);
    let mut loops = 0i64;
    /* the loop sample: (x, y, z, pond, level, inlet) */
    let mut loop_sample: Vec<(f64, f64, f64, i32, f64, i32)> = Vec::new();
    let mut p_rep = vec![0u8; pn];
    for k in 1..pn { p_rep[k] = if p_level[k] - p_zmin[k] >= min_pond_depth { 1 } else { 0 }; }

    for c in 0..n {
        if pointer[c] == -1 || term[c] >= 0 { continue; }
        stack.clear();
        let mut cur = c;
        let s_s: i32;
        let mut f_down: i32;
        let d_down: f64;
        loop {
            if term[cur] >= 0 {
                s_s = term[cur];
                f_down = first_l[cur];
                d_down = if want_dist { dist[cur] as f64 } else { 0.0 };
                break;
            }
            let p = pointer[cur];
            if p <= -2 || onwalk[cur] != 0 {
                if p > -2 {
                    s_s = mark_sink!(s_loop, cur);
                    loops += 1;
                    if loop_sample.is_empty() {
                        let mut lc = cur as i32;
                        let mut lg = 0;
                        loop {
                            let li = (lc as usize) % wu;
                            let lp2 = pond_id[lc as usize];
                            loop_sample.push((
                                x0 + li as f64 * cell,
                                y0 + ((lc as usize - li) / wu) as f64 * cell,
                                z[lc as usize] as f64,
                                lp2,
                                if lp2 != 0 { p_level[lp2 as usize] } else { f64::NAN },
                                if has_cd { inlet_at[lc as usize] as i32 } else { -1 },
                            ));
                            lc = pointer[lc as usize];
                            let g = lg; lg += 1;
                            if !(lc >= 0 && lc != cur as i32 && g < 40) { break; }
                        }
                    }
                } else {
                    s_s = -p - 2;
                }
                f_down = -1;
                d_down = 0.0;
                onwalk[cur] = 1;
                stack.push(cur as i32);
                break;
            }
            onwalk[cur] = 1;
            stack.push(cur as i32);
            cur = p as usize;
        }
        if f_down < 0 { f_down = s_s; }
        let mut dd = d_down;
        while let Some(qv) = stack.pop() {
            let q = qv as usize;
            onwalk[q] = 0;
            term[q] = s_s;
            let pq = pointer[q];
            if want_dist {
                if pq >= 0 {
                    let qi = (q % wu) as i64;
                    let qj = ((q - q % wu) / wu) as i64;
                    let ppi = (pq as usize % wu) as i64;
                    let ppj = ((pq as usize - pq as usize % wu) / wu) as i64;
                    let piped = has_cd && inlet_at[q] >= 0 && chain_cell[inlet_at[q] as usize] == pq;
                    if !piped {
                        let dx = (ppi - qi) as f64;
                        let dy = (ppj - qj) as f64;
                        dd += (dx * dx + dy * dy).sqrt() * cell;
                    }
                }
                dist[q] = dd as f32;
            }
            let qk = pond_id[q];
            let of2 = if qk != 0 && p_rep[qk as usize] != 0 { fb_pond + qk }
                      else if has_cd && inlet_at[q] >= 0 { fb_inlet + inlet_at[q] as i32 }
                      else { -1 };
            first_l[q] = if of2 >= 0 { of2 } else { f_down };
            f_down = first_l[q];
        }
    }
    drop(onwalk);
    drop(stack);
    drop(parent);

    /* ---- 6. per-label totals ------------------------------------------- */
    let nf = (fb_inlet as usize) + nc;
    let mut f_cells = vec![0i32; nf];
    let mut f_slope = vec![0f64; nf];
    let mut f_long = vec![0f64; nf];
    let mut s_cells = vec![0i32; n_sinks];
    let mut s_slope = vec![0f64; n_sinks];
    let mut s_long = vec![0f64; n_sinks];
    let mut s_long_at = vec![-1i32; n_sinks];
    let mut surveyed = 0i64;
    for j in 0..hu {
        for i in 0..wu {
            let c = j * wu + i;
            let s2 = term[c];
            if s2 < 0 { continue; }
            surveyed += 1;
            let i0s = if i > 0 { i - 1 } else { i };
            let i1s = if i < wu - 1 { i + 1 } else { i };
            let j0s = if j > 0 { j - 1 } else { j };
            let j1s = if j < hu - 1 { j + 1 } else { j };
            let za = z[j * wu + i0s] as f64;
            let zb = z[j * wu + i1s] as f64;
            let zc2 = z[j0s * wu + i] as f64;
            let zd = z[j1s * wu + i] as f64;
            let mut sl = 0f64;
            if !za.is_nan() && !zb.is_nan() && !zc2.is_nan() && !zd.is_nan() {
                let di = (i1s as f64) - (i0s as f64);
                let dj = (j1s as f64) - (j0s as f64);
                let gx = (zb - za) / ((if di != 0.0 { di } else { 1.0 }) * cell);
                let gy = (zd - zc2) / ((if dj != 0.0 { dj } else { 1.0 }) * cell);
                sl = (gx * gx + gy * gy).sqrt() * 100.0;
            }
            let su = s2 as usize;
            s_cells[su] += 1;
            s_slope[su] += sl;
            let dv = if want_dist { dist[c] as f64 } else { 0.0 };
            if dv > s_long[su] || s_long_at[su] < 0 { s_long[su] = dv; s_long_at[su] = c as i32; }
            let f3 = first_l[c];
            if f3 >= 0 && (f3 as usize) < nf {
                let fu = f3 as usize;
                f_cells[fu] += 1;
                f_slope[fu] += sl;
                if dv > f_long[fu] { f_long[fu] = dv; }
            }
        }
    }

    /* ---- 7. polygons ---------------------------------------------------- */
    let d_cell = cell * stride as f64;
    for j in 0..dh {
        for i in 0..dw {
            let sc = (hu - 1).min(j * stride) * wu + (wu - 1).min(i * stride);
            dterm[j * dw + i] = term[sc];
            dfirst[j * dw + i] = first_l[sc];
        }
    }
    let mut d_mask = vec![0u8; dw * dh];
    let tol_r = outline_tol;
    let min_cells = min_poly_cells;
    let mut poly_budget = max_polys;

    macro_rules! rings_of {
        ($src:expr, $label:expr) => {{
            let src: &[i32] = $src;
            let label: i32 = $label;
            if poly_budget <= 0 { Vec::new() } else {
                let (mut b0, mut b1, mut b2, mut b3) = (dw as i32, dh as i32, -1i32, -1i32);
                let mut cnt = 0i32;
                for jj in 0..dh {
                    for ii in 0..dw {
                        let cc = jj * dw + ii;
                        if src[cc] != label { continue; }
                        d_mask[cc] = 1;
                        cnt += 1;
                        if (ii as i32) < b0 { b0 = ii as i32; }
                        if (jj as i32) < b1 { b1 = jj as i32; }
                        if (ii as i32) > b2 { b2 = ii as i32; }
                        if (jj as i32) > b3 { b3 = jj as i32; }
                    }
                }
                let out = if cnt >= min_cells && b2 >= 0 {
                    mask_rings(&d_mask, dw, dh, d_cell, x0, y0, [b0, b1, b2, b3], tol_r)
                } else { Vec::new() };
                if b2 >= 0 {
                    for jj in b1..=b3 { for ii in b0..=b2 { d_mask[jj as usize * dw + ii as usize] = 0; } }
                }
                poly_budget -= 1;
                out
            }
        }};
    }

    /* the longest flow path of a catchment: the pointer chain from the cell
       furthest from the outlet, drawn as it runs */
    let longest_path = |from: i32| -> Vec<[f64; 2]> {
        if from < 0 { return Vec::new(); }
        let mut raw: Vec<[f64; 2]> = Vec::new();
        let mut cur = from;
        let mut guard = 0;
        while cur >= 0 && guard < 400000 {
            guard += 1;
            let ci = (cur as usize) % wu;
            raw.push([x0 + ci as f64 * cell, y0 + ((cur as usize - ci) / wu) as f64 * cell]);
            let nx2 = pointer[cur as usize];
            if nx2 < 0 { break; }
            cur = nx2;
        }
        if raw.len() < 2 { return raw; }
        simplify_path(&raw, cell)
    };

    /* the sinks, biggest first -- the reading order of the card's table */
    let mut order: Vec<usize> = (0..n_sinks).filter(|k| s_cells[*k] > 0).collect();
    order.sort_by(|a, b| s_cells[*b].cmp(&s_cells[*a]));


    let sinks_out: Vec<SinkOut> = order.iter().map(|&k| {
        let rings = rings_of!(&dterm, k as i32);
        SinkOut {
            label: k as i32, kind: kind_of(sinks[k].kind), param: sinks[k].param,
            x: sinks[k].x, y: sinks[k].y, cells: s_cells[k], longest_ft: s_long[k],
            slope_sum: s_slope[k], rings, path: longest_path(s_long_at[k]),
        }
    }).collect();

    // the through-ponds, and what drains into each
    let mut p_order: Vec<usize> = (1..pn).filter(|k| p_rep[*k] != 0 && p_count[*k] > 0).collect();
    p_order.sort_by(|a, b| p_count[*b].cmp(&p_count[*a]));
    let mut via_cells = vec![0i64; nc];
    for k in 1..pn {
        if has_cd && p_via[k] >= 0 { via_cells[p_via[k] as usize] += f_cells[(fb_pond + k as i32) as usize] as i64; }
    }
    let np_out = p_order.len().min(max_ponds.max(0) as usize);
    let mut ponds_out: Vec<PondOut> = Vec::with_capacity(np_out);
    for &k in p_order.iter().take(np_out) {
        let fl2 = (fb_pond + k as i32) as usize;
        let e = p_entry[k] as usize;
        let outlet = if p_outlet[k] >= 0 {
            let o = p_outlet[k] as usize;
            Some([x0 + (o % wu) as f64 * cell, y0 + ((o - o % wu) / wu) as f64 * cell])
        } else { None };
        // the pond's own outline, on the FULL-resolution raster
        let rings = id_rings(&pond_id, k as i32, wu, hu, cell, x0, y0, p_bb[k]);
        let crings = rings_of!(&dfirst, fl2 as i32);
        ponds_out.push(PondOut {
            label: fl2 as i32, pond: k as i32, level: p_level[k], zmin: p_zmin[k], cells: p_count[k],
            sum_z: p_sumz[k], via: if p_via[k] >= 0 { Some(p_via[k] as usize) } else { None },
            outlet, entry: [x0 + (e % wu) as f64 * cell, y0 + ((e - e % wu) / wu) as f64 * cell],
            terminal: term[e], contributing_cells: f_cells[fl2], longest_ft: f_long[fl2],
            slope_sum: f_slope[fl2], rings, contributing_rings: crings,
        });
    }

    // the inlets, in k order, then by through-cells as the host sorts them
    let mut inlets_out: Vec<InletOut> = Vec::new();
    for k in 0..nc {
        let fl3 = (fb_inlet + k as i32) as usize;
        let via_c = via_cells[k];
        if f_cells[fl3] == 0 && via_c == 0 { continue; }
        let rings = rings_of!(&dfirst, fl3 as i32);
        inlets_out.push(InletOut {
            label: fl3 as i32, conduit: k,
            terminal: if chain_sink[k] >= 0 { chain_sink[k] }
                      else if chain_cell[k] >= 0 { term[chain_cell[k] as usize] } else { -1 },
            cells: f_cells[fl3], longest_ft: f_long[fl3], slope_sum: f_slope[fl3],
            via_cells: via_cells[k] as i32, rings,
        });
    }
    inlets_out.sort_by_key(|a| std::cmp::Reverse(a.cells + a.via_cells));

    /* ---- 8. what the held ponds catch (not the current app's: only when asked) */
    let held = (!job.hold.is_empty()).then(|| {
        let node = |p: [f64; 2]| -> Option<usize> {
            let (i, j) = (((p[0] - x0) / cell).round(), ((p[1] - y0) / cell).round());
            (i >= 0.0 && j >= 0.0 && i < wu as f64 && j < hu as f64).then(|| j as usize * wu + i as usize)
        };
        // which held pond each depression is
        let mut hold_of = vec![-1i32; pn];
        for (h, q) in job.hold.iter().enumerate() {
            if let Some(pid) = node(q.at).map(|c| pond_id[c]).filter(|p| *p != 0) {
                if hold_of[pid as usize] < 0 { hold_of[pid as usize] = h as i32; }
            }
        }
        // the pointers again, stopping at the first held pond: UNSEEN, else the pond or NO_POND
        const UNSEEN: i32 = -2;
        let mut lab = vec![UNSEEN; n];
        let mut way = vec![0f32; n];
        let mut on = vec![false; n];
        let mut chain: Vec<u32> = Vec::new();
        for c in 0..n {
            if pointer[c] == -1 { lab[c] = -1; continue; }
            if lab[c] != UNSEEN { continue; }
            chain.clear();
            let mut cur = c;
            let (l, d) = loop {
                if lab[cur] != UNSEEN { break (lab[cur], way[cur] as f64); }
                let pk = pond_id[cur] as usize;
                if pk != 0 && hold_of[pk] >= 0 { lab[cur] = hold_of[pk]; break (hold_of[pk], 0.0); }
                let p = pointer[cur];
                // out of the model, or round a loop: it meets none
                if p <= -2 || on[cur] { lab[cur] = NO_POND; break (NO_POND, 0.0); }
                on[cur] = true;
                chain.push(cur as u32);
                cur = p as usize;
            };
            let mut dd = d;
            while let Some(q) = chain.pop() {
                let q = q as usize;
                on[q] = false;
                let to = pointer[q] as usize;
                let piped = has_cd && inlet_at[q] >= 0 && chain_cell[inlet_at[q] as usize] == pointer[q];
                if !piped {
                    let (dx, dy) = ((to % wu) as f64 - (q % wu) as f64, (to / wu) as f64 - (q / wu) as f64);
                    dd += (dx * dx + dy * dy).sqrt() * cell;
                }
                lab[q] = l;
                way[q] = dd as f32;
            }
        }
        let nh = job.hold.len();
        let mut cells = vec![0i64; nh];
        let mut free_cells = 0i64;
        let mut far: Vec<(f64, usize)> = vec![(-1.0, 0); nh];
        for c in 0..n {
            match lab[c] {
                -1 => {}
                NO_POND => free_cells += 1,
                h => {
                    let h = h as usize;
                    cells[h] += 1;
                    if way[c] as f64 > far[h].0 { far[h] = (way[c] as f64, c); }
                }
            }
        }
        let next_at = |c: usize| -> Option<usize> { (lab[c] >= 0 && lab[c] != NO_POND).then(|| lab[c] as usize) };
        let ponds = job.hold.iter().enumerate().map(|(h, q)| {
            // the farthest cell's way in, to the first cell of the pond
            let mut raw: Vec<[f64; 2]> = Vec::new();
            if far[h].0 > 0.0 {
                let mut cur = far[h].1;
                for _ in 0..400000 {
                    raw.push([x0 + (cur % wu) as f64 * cell, y0 + (cur / wu) as f64 * cell]);
                    if hold_of[pond_id[cur] as usize] == h as i32 || pointer[cur] < 0 { break; }
                    cur = pointer[cur] as usize;
                }
            }
            let path = if raw.len() < 2 { raw } else { simplify_path(&raw, cell) };
            // over the rim: the ground beside its low point that does not lead back in (the low point
            // itself is on the divide, and may have been measured on a finer grid than this)
            let mut from: Option<(f64, usize)> = None;
            if let Some(r) = q.rim.and_then(node) {
                let reach = (40.0 / cell).ceil() as i64;
                let (ri, rj) = ((r % wu) as i64, (r / wu) as i64);
                for j in (rj - reach).max(0)..=(rj + reach).min(hu as i64 - 1) {
                    for i in (ri - reach).max(0)..=(ri + reach).min(wu as i64 - 1) {
                        let c = j as usize * wu + i as usize;
                        if lab[c] < 0 || lab[c] == h as i32 { continue; }
                        let d = (((i - ri) * (i - ri) + (j - rj) * (j - rj)) as f64).sqrt();
                        if from.is_none_or(|b| d < b.0 || (d == b.0 && z[c] < z[b.1])) { from = Some((d, c)); }
                    }
                }
            }
            HeldPond {
                cells: cells[h], longest_ft: far[h].0.max(0.0), path,
                rim_next: from.and_then(|f| next_at(f.1)),
                rim_from: from.map(|f| [x0 + (f.1 % wu) as f64 * cell, y0 + (f.1 / wu) as f64 * cell]),
            }
        }).collect();
        let conduit_next = (0..nc).map(|k| if chain_cell[k] >= 0 { next_at(chain_cell[k] as usize) } else { None }).collect();
        let mut labels = vec![-1i32; dw * dh];
        for j in 0..dh {
            for i in 0..dw { labels[j * dw + i] = lab[(hu - 1).min(j * stride) * wu + (wu - 1).min(i * stride)]; }
        }
        Held { ponds, labels, free_cells, conduit_next }
    });

    DrainageResult {
        cell, stride, dw, dh, x0, y0, ponds_total: pn - 1, loops, flats, pond_sinks: pond_sinks_n,
        surveyed, n_sinks,
        loop_sample: loop_sample.into_iter().map(|l| LoopSample { x: l.0, y: l.1, z: l.2, pond: l.3, level: l.4, inlet: l.5 }).collect(),
        sinks: sinks_out, ponds: ponds_out, inlets: inlets_out, labels: dterm, first: dfirst, held,
    }
}
