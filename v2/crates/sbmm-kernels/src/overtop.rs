//! `overtop` — the overtopping analysis of docs/V10_WATER_SPEC.md §2, with
//! the August-2026 survey's surveyed water surface and exact stage rows (§10)
//! and v13's conduit spill; and, as [`analyse`], the host side `js/water.js`
//! runs around it (the window, its retry, the storm network, the survey).
//!
//! A static terrain analysis over the lidar bare earth, nothing more: no
//! rainfall, no inflow, no time. Given a water body (a ring or a point on the
//! water) it finds the water surface (the lidar's flat return, or the surveyed
//! level), floods inside-out from it with every escape to lower ground walled
//! off, and reports where the water first leaves (the rim spill), the rim lows
//! within `rim_range` of it, the storage and area at the spill, the stage
//! table, the rim band and — with a storm network — the first inlet the rising
//! water reaches.
//!
//! Ported from the JavaScript line for line. Four things decide bits and are
//! carried over exactly as written:
//!
//! * `level` and the rim band are `Float32Array`s, so a level is the f32 of
//!   the f64 it was computed from, while the spill level `sp`, the water
//!   surface `z0` and every sum are plain f64. A seed cell's ground is `z0`
//!   (an f64, the surveyed level when there is one), never its f32 level;
//! * the inlet index keeps its distances in a `Float32Array` and compares an
//!   f64 distance against the stored f32 one;
//! * the stage table's levels are `z0 + k*step` (a multiply, not a running
//!   sum) and its buckets are filled once and prefix-summed in the same order;
//! * the min-heap's north-major tie-break, the D8 neighbour order and every
//!   "first one wins" comparison decide which cell is the spill, which is the
//!   lowest of a cluster and which inlet is first.
//!
//! Positions are NODE positions (`x0 + i*cell`), half a cell south-west of the
//! §9 reference's labels, as everywhere in this crate.

use crate::fill::fill_dem_inner;
use crate::geom::{hypot, mask_rings, ring_mask};
use crate::heap::Heap;
use crate::job::grid_spec;
use crate::network::Network;
use crate::{js_round, js_to_fixed, Grid, W_DI, W_DJ};

/// One conduit as the overtopping kernel is handed it (`conduitsFor`'s
/// record). The kernel reads the inlet, the rim and, for the report only, the
/// outlet, `next` and `mouth_moved_ft`.
#[derive(Clone, Debug, PartialEq)]
pub struct OvertopConduit {
    pub id: String,
    /// The inlet's position (a sunken pipe mouth already moved by the host).
    pub ix: f64,
    pub iy: f64,
    /// The level the water has to reach to enter; not finite = the ground at
    /// the inlet's capture cell (`null` in the JavaScript).
    pub rim: f64,
    /// The outlet's position.
    pub ox: f64,
    pub oy: f64,
    /// The id of the working conduit that starts at the outlet, if any.
    pub next: Option<String>,
    /// How far a sunken mouth was moved, ft (rounded to 0.1 by the host).
    pub mouth_moved_ft: Option<f64>,
}

/// An overtopping job (`js/compute.js` overtop's `job`).
#[derive(Clone, Debug)]
pub struct OvertopJob<'a> {
    pub grid: &'a Grid,
    /// `seedRing`: the water polygon. Used when it has three vertices or more.
    pub seed_ring: Option<Vec<[f64; 2]>>,
    /// `seedPoint`: a point on the water, used when there is no usable ring.
    pub seed_point: Option<[f64; 2]>,
    /// `plateauTol`: how flat the water surface is, ft (0.3).
    pub plateau_tol: f64,
    /// `rimRange`: how far above the spill the flood goes on, ft (3).
    pub rim_range: f64,
    /// `levelStep`: the stage table's step, ft (0.25).
    pub level_step: f64,
    /// `maxClusters`: how many rim lows are kept (12); `Array.slice`'s rule,
    /// so a negative count drops that many from the end.
    pub max_clusters: i64,
    /// `outlineTol`: the stage rings' simplification; `None` = half a cell.
    pub outline_tol: Option<f64>,
    /// `z0Override`: today's water surface from a survey; NaN counts as none.
    pub z0_override: Option<f64>,
    /// `levels`: exact stage rows (a pipe invert, a crest); NaN is skipped.
    pub levels: Vec<f64>,
    /// `conduits`: the storm network; empty = none (bit-identical to v12).
    pub conduits: Vec<OvertopConduit>,
    /// `captureFt`: the capture radius around an inlet (3).
    pub capture_ft: f64,
}

impl<'a> OvertopJob<'a> {
    /// A job over `grid` with every default the kernel uses and no seed.
    pub fn new(grid: &'a Grid) -> OvertopJob<'a> {
        OvertopJob { grid, seed_ring: None, seed_point: None, plateau_tol: 0.3, rim_range: 3.0,
                     level_step: 0.25, max_clusters: 12, outline_tol: None, z0_override: None,
                     levels: Vec::new(), conduits: Vec::new(), capture_ft: 3.0 }
    }
}

/// Why the analysis ended (`reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OvertopReason {
    /// The flood reached `rim_range` above the spill.
    Ok,
    /// The flood filled 60 % of the window first.
    Window,
    /// No flat water surface under the seed (`noseed`).
    NoSeed,
    /// The heap ran dry with no spill found (`nospill`).
    NoSpill,
}

impl OvertopReason {
    /// The JavaScript's string for it.
    pub fn as_str(self) -> &'static str {
        match self {
            OvertopReason::Ok => "ok", OvertopReason::Window => "window",
            OvertopReason::NoSeed => "noseed", OvertopReason::NoSpill => "nospill",
        }
    }
}

/// The rim spill (`primary`).
#[derive(Clone, Debug, PartialEq)]
pub struct Primary {
    pub level: f64,
    pub x: f64,
    pub y: f64,
    /// The walled-off neighbour the water would escape to.
    pub next: Option<[f64; 2]>,
}

/// One rim low: an 8-connected group of spill cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    pub rank: usize,
    pub level: f64,
    pub x: f64,
    pub y: f64,
    pub cells: usize,
    pub above_ft: f64,
}

/// One row of the stage table.
#[derive(Clone, Debug, PartialEq)]
pub struct StageRow {
    pub level: f64,
    pub area_ft2: f64,
    pub storage_ft3: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
    /// An exact row at a caller's elevation or at the conduit spill.
    pub extra: bool,
    /// The conduit that discharges at this level, if any.
    pub via: Option<String>,
}

/// The first discharge through the storm network (`conduitSpill`).
#[derive(Clone, Debug, PartialEq)]
pub struct ConduitSpill {
    pub id: String,
    pub level: f64,
    /// The capture cell closest to the structure.
    pub x: f64,
    pub y: f64,
    pub outlet: [f64; 2],
    pub next: Option<String>,
    pub mouth_moved_ft: Option<f64>,
    /// `stageLevel`: the stage row that carries the `via`.
    pub stage_level: f64,
}

/// The rim band: every flooded cell between the spill and `rim_range` above
/// it, as its height above the spill (NaN elsewhere). `x0`/`y0` are the
/// CENTRE of cell (0, 0); `bx0..bx1` / `by0..by1` are the image rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub nx: usize,
    pub ny: usize,
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub v: Vec<f32>,
    pub bx0: f64,
    pub by0: f64,
    pub bx1: f64,
    pub by1: f64,
}

/// The spill cells (`spillMask`), 1 where water escapes.
#[derive(Clone, Debug, PartialEq)]
pub struct SpillMask {
    pub nx: usize,
    pub ny: usize,
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub v: Vec<u8>,
}

/// The analysis, as the app reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct OvertopResult {
    /// The water surface: the surveyed level when there is one, else the lidar's.
    pub z0: f64,
    /// `z0_lidar`: the lidar plateau. `None` where the JavaScript's early
    /// answers leave the key out.
    pub z0_lidar: Option<f64>,
    pub cell: f64,
    /// `seedCells`.
    pub seed_cells: usize,
    /// `seedArea_ft2`.
    pub seed_area_ft2: f64,
    pub primary: Option<Primary>,
    pub freeboard_ft: f64,
    pub storage_ft3: f64,
    pub area_ft2: f64,
    /// `conduitSpill`; `None` with no network (`null`) and in the early
    /// answers (the key is absent there).
    pub conduit_spill: Option<ConduitSpill>,
    /// `freeboardConduit_ft`.
    pub freeboard_conduit_ft: Option<f64>,
    pub clusters: Vec<Cluster>,
    pub stage: Vec<StageRow>,
    pub band: Option<Band>,
    /// `spillMask`.
    pub spill_mask: Option<SpillMask>,
    pub reason: OvertopReason,
}

fn early(z0: f64, cell: f64, seed_cells: usize, seed_area_ft2: f64, reason: OvertopReason) -> OvertopResult {
    OvertopResult { z0, z0_lidar: None, cell, seed_cells, seed_area_ft2, primary: None,
                    freeboard_ft: f64::NAN, storage_ft3: 0.0, area_ft2: 0.0, conduit_spill: None,
                    freeboard_conduit_ft: None, clusters: Vec::new(), stage: Vec::new(),
                    band: None, spill_mask: None, reason }
}

/// `medianOf`: ascending sort, the middle (or the mean of the two middles).
fn median_of(a: &mut [f64]) -> f64 {
    a.sort_by(|p, q| p.partial_cmp(q).unwrap_or(core::cmp::Ordering::Equal));
    let m = a.len();
    if m % 2 == 1 { a[(m - 1) >> 1] } else { (a[m / 2 - 1] + a[m / 2]) / 2.0 }
}

/// Run the overtopping analysis.
pub fn overtop(job: &OvertopJob) -> OvertopResult {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let z = &g.z;
    let n = w * h;
    let (x0, y0) = g.origin();
    let p_tol = job.plateau_tol;
    let rim_range = job.rim_range;
    let step = job.level_step;
    let (wi, hi) = (w as i32, h as i32);

    // ---- the water surface (§2 "Water surface")
    let mut seed = vec![0u8; n];
    let mut z0 = f64::NAN;
    let mut seed_cells = 0usize;
    if let Some(ring) = job.seed_ring.as_ref().filter(|r| r.len() >= 3) {
        let inside = ring_mask(ring, w, h, cell, x0, y0);
        let mut vals: Vec<f64> = Vec::new();
        for i in 0..n { if inside[i] != 0 && !z[i].is_nan() { vals.push(z[i] as f64); } }
        if !vals.is_empty() {
            z0 = median_of(&mut vals);
            for i in 0..n {
                if inside[i] != 0 && !z[i].is_nan() && (z[i] as f64 - z0).abs() <= p_tol { seed[i] = 1; seed_cells += 1; }
            }
        }
    } else if let Some(sp0) = job.seed_point {
        let pi = js_round((sp0[0] - x0) / cell);
        let pj = js_round((sp0[1] - y0) / cell);
        if pi >= 0.0 && pj >= 0.0 && pi < w as f64 && pj < h as f64
            && !z[pj as usize * w + pi as usize].is_nan()
        {
            let (pi, pj) = (pi as usize, pj as usize);
            z0 = z[pj * w + pi] as f64;
            let mut st: Vec<usize> = Vec::new();
            let s0 = pj * w + pi;
            seed[s0] = 1; seed_cells = 1; st.push(s0);
            while let Some(c0) = st.pop() {
                let (i, j) = ((c0 % w) as i32, (c0 / w) as i32);
                for t in 0..8 {
                    let ni = i + W_DI[t];
                    let nj = j + W_DJ[t];
                    if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                    let vi = nj as usize * w + ni as usize;
                    if seed[vi] != 0 || z[vi].is_nan() || (z[vi] as f64 - z0).abs() > p_tol { continue; }
                    seed[vi] = 1; seed_cells += 1; st.push(vi);
                }
            }
        }
    }
    if seed_cells == 0 { return early(z0, cell, 0, 0.0, OvertopReason::NoSeed); }

    // the filled DEM, WITHOUT the conduit sinks (that is the raindrop's rule;
    // seeding it here would move the escape test and every golden)
    let mut fd = vec![0f32; n];
    fill_dem_inner(z, w, h, &[], &[], &mut fd, None);

    // ---- v13: the inlet index (built after the fill, which it does not seed).
    // Nearest inlet wins where two capture discs overlap; the distances are
    // kept as f32, as the JavaScript's Float32Array keeps them.
    let cdo: &[OvertopConduit] = &job.conduits;
    let has_cd = !cdo.is_empty();
    let mut in_at: Vec<i32> = Vec::new();
    let mut in_d: Vec<f32> = Vec::new();
    let mut c_seen: Vec<u8> = Vec::new();
    let mut c_cell: Vec<usize> = Vec::new();
    let mut c_pend: Vec<usize> = Vec::new();
    let mut conduit_spill: Option<ConduitSpill> = None;
    if has_cd {
        let cap_f = job.capture_ft;
        in_at = vec![-1; n];
        in_d = vec![f32::INFINITY; n];
        c_seen = vec![0; cdo.len()];
        c_cell = vec![0; cdo.len()];
        let crc = (cap_f / cell).ceil().max(0.0) as i64;
        for (ck, cd) in cdo.iter().enumerate() {
            let ki = js_round((cd.ix - x0) / cell) as i64;
            let kj = js_round((cd.iy - y0) / cell) as i64;
            for cjj in (kj - crc)..=(kj + crc) {
                if cjj < 0 || cjj >= h as i64 { continue; }
                for cii in (ki - crc)..=(ki + crc) {
                    if cii < 0 || cii >= w as i64 { continue; }
                    let kdx = x0 + cii as f64 * cell - cd.ix;
                    let kdy = y0 + cjj as f64 * cell - cd.iy;
                    let kd = (kdx * kdx + kdy * kdy).sqrt();
                    if kd > cap_f { continue; }
                    let kx = cjj as usize * w + cii as usize;
                    if z[kx].is_nan() { continue; }
                    if kd < in_d[kx] as f64 { in_d[kx] = kd as f32; in_at[kx] = ck as i32; }
                }
            }
        }
    }
    // a flooded cell reaches an inlet: the conduit joins the pending list
    // once, with the capture cell CLOSEST to the structure
    let reach_c = |idx: usize, c_seen: &mut [u8], c_cell: &mut [usize], c_pend: &mut Vec<usize>| {
        let kk = in_at[idx];
        if kk < 0 { return; }
        let kk = kk as usize;
        if c_seen[kk] == 0 { c_seen[kk] = 1; c_cell[kk] = idx; c_pend.push(kk); }
        else if in_d[idx] < in_d[c_cell[kk]] { c_cell[kk] = idx; }
    };
    // the FIRST inlet whose rim the level has reached; submerged inlets stay
    // pending and are re-tested on every rise
    let test_c = |cur2: f64, c_cell: &[usize], c_pend: &[usize], spill: &mut Option<ConduitSpill>| {
        if spill.is_some() || c_pend.is_empty() { return; }
        let mut best_rim = f64::INFINITY;
        let mut best_k: i64 = -1;
        for &pk in c_pend {
            let mut pr = cdo[pk].rim;
            if !pr.is_finite() { pr = z[c_cell[pk]] as f64; }
            if pr <= cur2 + 1e-9 && pr < best_rim { best_rim = pr; best_k = pk as i64; }
        }
        if best_k < 0 { return; }
        let bk = best_k as usize;
        let bc = c_cell[bk];
        let bi = bc % w;
        let bj = (bc - bi) / w;
        let c2 = &cdo[bk];
        *spill = Some(ConduitSpill { id: c2.id.clone(), level: best_rim,
                                     x: x0 + bi as f64 * cell, y: y0 + bj as f64 * cell,
                                     outlet: [c2.ox, c2.oy], next: c2.next.clone(),
                                     mouth_moved_ft: c2.mouth_moved_ft, stage_level: f64::NAN });
    };

    // ---- the sealed inside-out flood (§2 "Spill (pour point) and rim lows"):
    // a neighbour water would escape through is a WALL — recorded as a spill
    // and never flooded — so the flood keeps describing this water body as
    // its rim is raised
    let mut flooded = vec![0u8; n];
    let mut wall = vec![0u8; n];
    let mut in_heap = vec![0u8; n];
    let mut level = vec![f32::NAN; n];
    let mut hp = Heap::new(1 << 16);
    let mut n_flood = 0usize;
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if seed[k] == 0 { continue; }
            flooded[k] = 1; level[k] = z0 as f32; n_flood += 1;
            if has_cd { reach_c(k, &mut c_seen, &mut c_cell, &mut c_pend); }
            for t in 0..8 {
                let ni = i as i32 + W_DI[t];
                let nj = j as i32 + W_DJ[t];
                if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                let vi = nj as usize * w + ni as usize;
                if flooded[vi] != 0 || in_heap[vi] != 0 || z[vi].is_nan() { continue; }
                in_heap[vi] = 1;
                hp.push(z[vi] as f64, ((h - 1 - nj as usize) * w + ni as usize) as i32);
            }
        }
    }
    let z0_lidar = z0;
    if let Some(o) = job.z0_override.filter(|v| !v.is_nan()) {
        z0 = o;
        for k in 0..n { if seed[k] != 0 { level[k] = z0 as f32; } }
    }
    let mut cur = z0;
    let mut spills: Vec<usize> = Vec::new();
    let mut primary: i64 = -1;
    let mut primary_level = f64::NAN;
    let mut primary_next: i64 = -1;
    if has_cd { test_c(cur, &c_cell, &c_pend, &mut conduit_spill); }
    let mut reason = OvertopReason::Ok;
    let cap = (n as f64 * 0.6).floor() as usize;
    while hp.n > 0 {
        let nm = hp.pop() as usize;
        let rr = nm / w;
        let ci = (nm - rr * w) as i32;
        let cj = (h - 1 - rr) as i32;
        let cidx = cj as usize * w + ci as usize;
        if flooded[cidx] != 0 || wall[cidx] != 0 { continue; }
        if hp.top_key > cur { cur = hp.top_key; }
        let mut esc = false;
        let mut best_n: i64 = -1;
        for t in 0..8 {
            let ni = ci + W_DI[t];
            let nj = cj + W_DJ[t];
            if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
            let vi = nj as usize * w + ni as usize;
            if flooded[vi] != 0 || z[vi].is_nan() { continue; }
            if (z[vi] as f64) < cur - 1e-9 && (fd[vi] as f64) < cur - 1e-6 {
                esc = true; wall[vi] = 1;
                if best_n < 0 || z[vi] < z[best_n as usize] { best_n = vi as i64; }
            }
        }
        flooded[cidx] = 1; level[cidx] = cur as f32; n_flood += 1;
        // v13: the conduit spill, recorded BESIDE the rim analysis
        if has_cd && conduit_spill.is_none() {
            reach_c(cidx, &mut c_seen, &mut c_cell, &mut c_pend);
            test_c(cur, &c_cell, &c_pend, &mut conduit_spill);
        }
        if esc {
            spills.push(cidx);
            if primary < 0 { primary = cidx as i64; primary_level = cur; primary_next = best_n; }
        }
        for t in 0..8 {
            let ni = ci + W_DI[t];
            let nj = cj + W_DJ[t];
            if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
            let vi = nj as usize * w + ni as usize;
            if flooded[vi] != 0 || wall[vi] != 0 || in_heap[vi] != 0 || z[vi].is_nan() { continue; }
            in_heap[vi] = 1;
            hp.push(z[vi] as f64, ((h - 1 - nj as usize) * w + ni as usize) as i32);
        }
        if primary >= 0 && cur > primary_level + rim_range { break; }
        if n_flood > cap { reason = OvertopReason::Window; break; }
    }
    if primary < 0 {
        // `seedCells * cell * cell` here, `seedCells * (cell*cell)` below:
        // two different roundings, both the JavaScript's
        let r = if reason == OvertopReason::Window { OvertopReason::Window } else { OvertopReason::NoSpill };
        return early(z0, cell, seed_cells, seed_cells as f64 * cell * cell, r);
    }
    let primary = primary as usize;

    // ---- quantities at the primary spill
    let sp = primary_level;
    let mut area = 0f64;
    let mut storage = 0f64;
    let mut bb = [w as i32, h as i32, -1, -1];
    let mut flist: Vec<usize> = Vec::new();
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if flooded[k] == 0 { continue; }
            flist.push(k);
            let (ii, jj) = (i as i32, j as i32);
            if ii < bb[0] { bb[0] = ii; }
            if jj < bb[1] { bb[1] = jj; }
            if ii > bb[2] { bb[2] = ii; }
            if jj > bb[3] { bb[3] = jj; }
            if level[k] as f64 <= sp + 1e-9 {
                area += 1.0;
                // a water cell's ground is its surface
                let zg = if seed[k] != 0 { z0 } else { z[k] as f64 };
                if zg < sp { storage += sp - zg; }
            }
        }
    }
    area *= cell * cell;
    storage *= cell * cell;

    // ---- rim-low clusters (8-connected groups of spill cells)
    let mut is_spill = vec![0u8; n];
    for &s in &spills { is_spill[s] = 1; }
    let mut lab = vec![0i32; n];
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut stk: Vec<usize> = Vec::with_capacity(spills.len() + 1);
    for &s0i in &spills {
        if lab[s0i] != 0 { continue; }
        let id = clusters.len() as i32 + 1;
        let mut cnt = 0usize;
        let mut lo = s0i;
        lab[s0i] = id; stk.clear(); stk.push(s0i);
        while let Some(c1) = stk.pop() {
            cnt += 1;
            if level[c1] < level[lo] { lo = c1; }
            let (i, j) = ((c1 % w) as i32, (c1 / w) as i32);
            for t in 0..8 {
                let ni = i + W_DI[t];
                let nj = j + W_DJ[t];
                if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                let vi = nj as usize * w + ni as usize;
                if is_spill[vi] == 0 || lab[vi] != 0 { continue; }
                lab[vi] = id; stk.push(vi);
            }
        }
        let lw = lo % w;
        clusters.push(Cluster { rank: 0, level: level[lo] as f64, x: x0 + lw as f64 * cell,
                                y: y0 + ((lo - lw) / w) as f64 * cell, cells: cnt,
                                above_ft: level[lo] as f64 - sp });
    }
    clusters.sort_by(|a, b| a.level.partial_cmp(&b.level).unwrap_or(core::cmp::Ordering::Equal));
    let keep = if job.max_clusters >= 0 { (job.max_clusters as usize).min(clusters.len()) }
               else { clusters.len().saturating_sub(job.max_clusters.unsigned_abs() as usize) };
    clusters.truncate(keep);
    for (k, c) in clusters.iter_mut().enumerate() { c.rank = k + 1; }

    // ---- the stage table (§2 "Stage table"): area counts flooded cells with
    // level <= L, storage adds max(0, L - z) over them; both bucketed once and
    // prefix-summed
    let n_steps = (((sp + rim_range - z0) / step + 1e-9).floor() + 1.0).max(1.0) as usize;
    let mut c_a = vec![0f64; n_steps + 1];
    let mut c_n = vec![0f64; n_steps + 1];
    let mut c_z = vec![0f64; n_steps + 1];
    for &fc in &flist {
        let lv = level[fc] as f64;
        let zc = if seed[fc] != 0 { z0 } else { z[fc] as f64 };
        let mut ka = ((lv - z0 - 1e-9) / step).ceil();
        if ka < 0.0 { ka = 0.0; }
        if ka <= n_steps as f64 { c_a[ka as usize] += 1.0; }
        let act = if lv > zc { lv } else { zc };
        let mut kb = ((act - z0 - 1e-9) / step).ceil();
        if kb < 0.0 { kb = 0.0; }
        if kb <= n_steps as f64 { c_n[kb as usize] += 1.0; c_z[kb as usize] += zc; }
    }
    // the rows live in an arena and the table is a list of indices into it:
    // a row the JavaScript replaces in the table stays a live object its
    // caller may still write to (an orphan), and that has to be reproducible
    let mut rows: Vec<StageRow> = Vec::new();
    let mut stage: Vec<usize> = Vec::new();
    let (mut a_acc, mut n_acc, mut z_acc) = (0f64, 0f64, 0f64);
    let a2 = cell * cell;
    let mut smask = vec![0u8; n];
    let o_tol = job.outline_tol.unwrap_or(0.5 * cell);
    // `tol ? simplify : keep` — NaN is falsy in JavaScript
    let o_tol = if o_tol.is_nan() { 0.0 } else { o_tol };
    for k in 0..n_steps {
        let l = z0 + k as f64 * step;
        a_acc += c_a[k]; n_acc += c_n[k]; z_acc += c_z[k];
        for &fc in &flist { if level[fc] as f64 <= l + 1e-9 { smask[fc] = 1; } }
        rows.push(StageRow { level: l, area_ft2: a_acc * a2, storage_ft3: (l * n_acc - z_acc) * a2,
                             rings: mask_rings(&smask, w, h, cell, x0, y0, bb, o_tol),
                             extra: false, via: None });
        stage.push(rows.len() - 1);
    }
    // exact rows at the caller's own elevations: a direct pass each, inserted
    // in level order and flagged
    let direct_row = |lx: f64| -> StageRow {
        let mut ax = 0f64;
        let mut sx = 0f64;
        let mut emask = vec![0u8; n];
        for &xc in &flist {
            if level[xc] as f64 > lx + 1e-9 { continue; }
            ax += 1.0; emask[xc] = 1;
            let zgx = if seed[xc] != 0 { z0 } else { z[xc] as f64 };
            if zgx < lx { sx += lx - zgx; }
        }
        StageRow { level: lx, area_ft2: ax * a2, storage_ft3: sx * a2,
                   rings: mask_rings(&emask, w, h, cell, x0, y0, bb, o_tol), extra: true, via: None }
    };
    let insert_row = |row: StageRow, rows: &mut Vec<StageRow>, stage: &mut Vec<usize>| -> usize {
        let lv = row.level;
        rows.push(row);
        let id = rows.len() - 1;
        let mut at = 0usize;
        while at < stage.len() && rows[stage[at]].level < lv - 1e-9 { at += 1; }
        if at < stage.len() && (rows[stage[at]].level - lv).abs() < 1e-9 { stage[at] = id; }
        else { stage.insert(at, id); }
        id
    };
    let mut surveyed: Vec<usize> = Vec::new();
    for &lx in &job.levels {
        if lx.is_nan() || lx < z0 - 1e-9 { continue; }
        let r = direct_row(lx);
        surveyed.push(insert_row(r, &mut rows, &mut stage));
    }
    // v13: one exact row at the conduit spill, unless a surveyed row sits
    // within 0.1 ft of it (the survey wins and gains the via) or a regular
    // step lands on it exactly (tagged, not recomputed)
    if let Some(cs) = conduit_spill.as_mut() {
        let cs_l = cs.level;
        let mut merged: Option<usize> = None;
        for &r in &surveyed {
            if (rows[r].level - cs_l).abs() <= 0.1 { merged = Some(r); break; }
        }
        if merged.is_none() {
            for &r in &stage {
                if (rows[r].level - cs_l).abs() < 1e-9 { merged = Some(r); break; }
            }
        }
        if let Some(m) = merged {
            rows[m].via = Some(cs.id.clone());
            cs.stage_level = rows[m].level;
        } else if cs_l >= z0 - 1e-9 && cs_l <= sp + rim_range + 1e-9 {
            let r = direct_row(cs_l);
            let id = insert_row(r, &mut rows, &mut stage);
            rows[id].via = Some(cs.id.clone());
            cs.stage_level = cs_l;
        } else {
            cs.stage_level = cs_l;
        }
    }
    let stage_out: Vec<StageRow> = stage.iter().map(|&r| rows[r].clone()).collect();

    // ---- the rim band and the spill cells
    let mut band = vec![f32::NAN; n];
    let mut sm = vec![0u8; n];
    for &bc in &flist {
        let bl = level[bc] as f64;
        if bl > sp + 1e-9 && bl <= sp + rim_range + 1e-9 { band[bc] = (bl - sp) as f32; }
    }
    for &s in &spills { sm[s] = 1; }

    let px = primary % w;
    let py = (primary - px) / w;
    let next = if primary_next < 0 { None } else {
        let pn = primary_next as usize;
        let nx2 = pn % w;
        Some([x0 + nx2 as f64 * cell, y0 + ((pn - nx2) / w) as f64 * cell])
    };
    let freeboard_conduit_ft = conduit_spill.as_ref().map(|c| c.level - z0);
    OvertopResult {
        z0, z0_lidar: Some(z0_lidar), cell, seed_cells, seed_area_ft2: seed_cells as f64 * a2,
        primary: Some(Primary { level: sp, x: x0 + px as f64 * cell, y: y0 + py as f64 * cell, next }),
        freeboard_ft: sp - z0, storage_ft3: storage, area_ft2: area,
        conduit_spill, freeboard_conduit_ft,
        clusters, stage: stage_out,
        band: Some(Band { nx: w, ny: h, x0, y0, cell, v: band,
                          bx0: x0 - cell / 2.0, by0: y0 - cell / 2.0,
                          bx1: x0 + (w as f64 - 0.5) * cell, by1: y0 + (h as f64 - 0.5) * cell }),
        spill_mask: Some(SpillMask { nx: w, ny: h, x0, y0, cell, v: sm }),
        reason,
    }
}

// ------------------------------------------------------------- the host ---

/// The window around a water body, ft (`js/water.js` overtop: 800, grown by
/// 800 on each retry).
pub const PAD_FT: f64 = 800.0;
/// How many times the kernel is asked before a `window` answer stands.
pub const ATTEMPTS: usize = 3;
/// A surveyed water-level shot this close to the ring's edge still counts
/// as on this water body (it is taken AT the shoreline).
pub const SHORE_FT: f64 = 25.0;

/// The facts of the August-2026 survey that the analysis uses, as plain
/// numbers (`surveyFacts`; the crate reads no dataset).
#[derive(Clone, Debug, PartialEq)]
pub struct SurveyFacts {
    /// `waterLevel`: the surveyed water surface.
    pub water_level: Option<f64>,
    /// `waterXY`: where the water-level shot was taken.
    pub water_xy: [f64; 2],
    /// `pipeInvert`: the mean of the surveyed pipe inverts, to 0.01 ft.
    pub pipe_invert: Option<f64>,
    /// `wallCrest`: the lowest surveyed top of the sandbag wall.
    pub wall_crest: Option<f64>,
}

impl SurveyFacts {
    /// The facts from the survey's own shots, the way `surveyFacts` reduces
    /// them: the inverts summed from zero in order, averaged and rounded
    /// with `toFixed(2)`; the crest is `Math.min` of the tops.
    pub fn from_shots(water_level: Option<f64>, water_xy: [f64; 2], inverts: &[f64], tops: &[f64]) -> SurveyFacts {
        let pipe_invert = if inverts.is_empty() { None } else {
            let mut s = 0f64;
            for v in inverts { s += *v; }
            Some(js_to_fixed(s / inverts.len() as f64, 2))
        };
        let wall_crest = if tops.is_empty() { None } else {
            let mut m = f64::INFINITY;
            for &v in tops {
                if v.is_nan() || m.is_nan() { m = f64::NAN; }
                else if v < m || (v == 0.0 && m == 0.0 && v.is_sign_negative()) { m = v; }
            }
            Some(m)
        };
        SurveyFacts { water_level, water_xy, pipe_invert, wall_crest }
    }
}

/// `ringContains` (js/water.js): the crossing rule with a guarded divide.
fn ring_contains(ring: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let n = ring.len();
    if n == 0 { return false; }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (ring[i][0], ring[i][1], ring[j][0], ring[j][1]);
        let dy = yj - yi;
        let dy = if dy == 0.0 || dy.is_nan() { 1e-12 } else { dy };
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / dy + xi { inside = !inside; }
        j = i;
    }
    inside
}

/// `distToRing` (js/water.js): the distance to the nearest edge.
fn dist_to_ring(ring: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let mut best = f64::INFINITY;
    let n = ring.len();
    if n == 0 { return best; }
    let mut j = n - 1;
    for i in 0..n {
        let (ax, ay, bx, by) = (ring[j][0], ring[j][1], ring[i][0], ring[i][1]);
        let (dx, dy) = (bx - ax, by - ay);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            let u = ((x - ax) * dx + (y - ay) * dy) / l2;
            // Math.max(0, Math.min(1, u)): a NaN passes through both
            let u = if u.is_nan() || u < 1.0 { u } else { 1.0 };
            if u.is_nan() || u > 0.0 { u } else { 0.0 }
        } else { 0.0 };
        let d = hypot(x - (ax + t * dx), y - (ay + t * dy));
        if d < best { best = d; }
        j = i;
    }
    best
}

/// Whether the survey's facts apply to this ring: its water-level shot is
/// inside it, or within [`SHORE_FT`] of its edge.
pub fn facts_apply(ring: &[[f64; 2]], facts: &SurveyFacts) -> bool {
    let (x, y) = (facts.water_xy[0], facts.water_xy[1]);
    ring_contains(ring, x, y) || dist_to_ring(ring, x, y) <= SHORE_FT
}

/// What the analysis is seeded from.
#[derive(Clone, Debug, PartialEq)]
pub enum Seed {
    /// A water polygon (`spec.ring`).
    Ring(Vec<[f64; 2]>),
    /// A point on the water (`spec.point`).
    Point([f64; 2]),
}

/// The switches `js/water.js` overtop takes beside the seed.
#[derive(Clone, Debug)]
pub struct AnalyseOptions<'a> {
    /// The storm network, prepared over the same stack; `None` = no network
    /// in this build.
    pub network: Option<&'a Network>,
    /// The "storm drains work" switch (and `spec.storm !== false`).
    pub storm: bool,
    /// Links the user has marked broken (indices into the network's links).
    pub broken: Vec<usize>,
    /// The survey's facts; applied only to a ring that holds the water-level
    /// shot (`spec.survey !== false` is `Some`).
    pub survey: Option<SurveyFacts>,
}

impl Default for AnalyseOptions<'_> {
    fn default() -> Self { AnalyseOptions { network: None, storm: true, broken: Vec::new(), survey: None } }
}

/// One analysis as the host ran it.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub result: OvertopResult,
    /// The window of the attempt that stood, and its pad.
    pub bbox: [f64; 4],
    pub pad: f64,
    /// How many times the kernel was asked.
    pub attempts: usize,
    /// Which grid of the stack it ran on.
    pub dem: usize,
    /// The job it ran (the grid itself is not kept).
    pub conduits: Vec<OvertopConduit>,
    pub z0_override: Option<f64>,
    pub levels: Vec<f64>,
    /// Whether the survey's facts applied (the JavaScript then sets `levels`,
    /// even when it is empty).
    pub survey_applied: bool,
}

/// `conduitsFor(bbox)` as the overtopping analysis is handed it: every
/// working conduit whose inlet is in the window, with its id, the id of the
/// working conduit that starts at its outlet (whether or not that one is in
/// the window) and the sunken mouth's distance to 0.1 ft.
pub fn conduits_for(net: &Network, bbox: [f64; 4], broken: &[usize]) -> Vec<OvertopConduit> {
    let off = |k: usize| broken.contains(&k);
    let (cds, ids) = net.conduits_for(bbox, &off);
    cds.iter().zip(&ids).map(|(c, &k)| {
        let a = &net.nodes[net.links[k].from];
        let mouth = a.mouth.as_ref().and_then(|m| m.moved_ft).map(|d| js_to_fixed(d, 1));
        let next = net.next_of(k).filter(|&nl| !net.links[nl].broken && !off(nl))
                      .map(|nl| net.links[nl].id.clone());
        OvertopConduit { id: net.links[k].id.clone(), ix: c.ix, iy: c.iy, rim: c.rim,
                         ox: c.ox, oy: c.oy, next, mouth_moved_ft: mouth }
    }).collect()
}

/// `js/water.js` overtop(): the window is the seed's box ±[`PAD_FT`] on the
/// finest grid that holds all of it (else the coarsest), with the storm
/// network's conduits in it and the survey's facts when they apply; a
/// `window` answer grows the pad by [`PAD_FT`] and asks again, up to
/// [`ATTEMPTS`] times. `None` when the window misses the terrain
/// ("outside the surveyed terrain"). The refusals the app then toasts
/// (`noseed`, no spill) are left to the caller: they are in the result.
pub fn analyse(stack: &[Grid], seed: &Seed, opts: &AnalyseOptions) -> Option<Analysis> {
    let mut pad = PAD_FT;
    let mut out: Option<Analysis> = None;
    for attempt in 0..ATTEMPTS {
        let a = attempt_at(stack, seed, opts, pad, attempt + 1)?;
        let window = a.result.reason == OvertopReason::Window;
        out = Some(a);
        if window && attempt < ATTEMPTS - 1 { pad += PAD_FT; continue; }
        break;
    }
    out
}

/// The box one attempt of [`analyse`] reads: the seed's own box, `pad` feet
/// wider all round.
pub fn window_of(seed: &Seed, pad: f64) -> [f64; 4] {
    let b = match seed {
        Seed::Ring(r) => {
            let (mut bx0, mut by0, mut bx1, mut by1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for p in r {
                if p[0] < bx0 { bx0 = p[0]; }
                if p[0] > bx1 { bx1 = p[0]; }
                if p[1] < by0 { by0 = p[1]; }
                if p[1] > by1 { by1 = p[1]; }
            }
            [bx0, by0, bx1, by1]
        }
        Seed::Point(p) => [p[0], p[1], p[0], p[1]],
    };
    [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]
}

/// Which grid of the stack an attempt over a box reads: the finest that holds
/// all of it, else the coarsest (`SBMM.demForBox(bbox) || SBMM.demSite`). It
/// asks the grids' extents only, so a caller that holds no heights yet can
/// ask which heights to fetch.
pub fn grid_for(stack: &[Grid], bbox: [f64; 4]) -> Option<usize> {
    if stack.is_empty() { return None; }
    Some(stack.iter().position(|d| d.inside(bbox[0], bbox[1]) && d.inside(bbox[2], bbox[3])).unwrap_or(stack.len() - 1))
}

/// ONE attempt of [`analyse`], with the pad it is to use: what a caller that
/// fetches the ground a window at a time drives itself (it must hold the
/// heights of [`grid_for`]`(stack, `[`window_of`]`(seed, pad))` over that box;
/// an answer of `window` means: ask again with [`PAD_FT`] more, up to
/// [`ATTEMPTS`] times). `attempt` is only recorded in the answer.
pub fn attempt_at(stack: &[Grid], seed: &Seed, opts: &AnalyseOptions, pad: f64, attempt: usize) -> Option<Analysis> {
    let bbox = window_of(seed, pad);
    let dem_ix = grid_for(stack, bbox)?;
    let grid = grid_spec(&stack[dem_ix], Some(bbox), 0)?;
    let mut job = OvertopJob::new(&grid);
    if let (Some(net), true) = (opts.network, opts.storm) {
        job.conduits = conduits_for(net, bbox, &opts.broken);
        if !job.conduits.is_empty() { job.capture_ft = net.capture_ft; }
    }
    let mut survey_applied = false;
    match seed {
        Seed::Ring(r) => {
            job.seed_ring = Some(r.clone());
            if let Some(f) = opts.survey.as_ref().filter(|f| facts_apply(r, f)) {
                survey_applied = true;
                if f.water_level.is_some() { job.z0_override = f.water_level; }
                job.levels = [f.pipe_invert, f.wall_crest].into_iter().flatten().collect();
            }
        }
        Seed::Point(p) => job.seed_point = Some(*p),
    }
    let result = overtop(&job);
    Some(Analysis { result, bbox, pad, attempts: attempt, dem: dem_ix,
                    conduits: job.conduits.clone(), z0_override: job.z0_override,
                    levels: job.levels.clone(), survey_applied })
}
