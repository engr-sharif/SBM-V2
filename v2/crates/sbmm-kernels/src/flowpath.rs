//! `flowpath` — the raindrop of docs/V10_WATER_SPEC.md §2, with v12's conduit
//! shortcut rule.
//!
//! The walk (the inlet index, the fill, the steepest descent on EFFECTIVE
//! elevation, the fill-spill pond flood with its escape test against the
//! filled DEM, the conduit chain) is the code `wasm/sbmm-kernels` ported line
//! for line. The host-side parts V1 kept in JavaScript — the blocked ring's
//! mask and plateau level, the pond outlines, the simplification and the
//! result assembly — are ported here too, in the order `js/compute.js`'s tail
//! runs them, so [`flowpath`] answers the same object the app reads.
//!
//! Positions are NODE positions (`x0 + i*cell`): the planner's §9 reference
//! labels cells by their centre `x0 + (i + 0.5)*cell`, so every position here
//! sits half a cell south-west of the reference's label for the same sample.
//! That is inside every §9 tolerance and must not be "corrected".

use crate::fill::fill_dem_inner;
use crate::geom::{hypot, id_rings, ring_mask, simplify_path3};
use crate::heap::Heap;
use crate::{js_round, Grid, W_DD, W_DI, W_DJ};

/// One conduit: a TOPOLOGICAL SHORTCUT WITH AN ELEVATION AT EACH END.
#[derive(Clone, Debug, PartialEq)]
pub struct Conduit {
    /// The inlet's position (a sunken pipe mouth already moved by the host).
    pub ix: f64,
    pub iy: f64,
    /// The level the water has to reach to enter; NaN = the ground there.
    pub rim: f64,
    /// The outlet's position.
    pub ox: f64,
    pub oy: f64,
    /// The drawn length, ft; NaN = the straight line.
    pub len: f64,
    /// The conduit that starts at this one's outlet node (an index into the
    /// same list), if any.
    pub next: Option<usize>,
}

/// A raindrop job (`js/compute.js` flowpath's `job`).
#[derive(Clone, Debug)]
pub struct FlowJob<'a> {
    pub grid: &'a Grid,
    pub x: f64,
    pub y: f64,
    /// Ponds shallower than this are crossed but not reported (0.25 ft).
    pub min_pond_depth: f64,
    pub max_steps: i32,
    /// `None` = `0.6 * cell`; `Some(0.0)` = no simplification.
    pub simplify_ft: Option<f64>,
    /// An impoundment to treat as blocked water (its lidar plateau).
    pub block_ring: Option<Vec<[f64; 2]>>,
    pub plateau_tol: f64,
    /// `None` = the median ground inside the ring.
    pub block_level: Option<f64>,
    pub conduits: Vec<Conduit>,
    pub capture_ft: f64,
}

impl<'a> FlowJob<'a> {
    /// A drop at `(x, y)` with every default the app uses.
    pub fn new(grid: &'a Grid, x: f64, y: f64) -> FlowJob<'a> {
        FlowJob { grid, x, y, min_pond_depth: 0.25, max_steps: 4_000_000, simplify_ft: None,
                  block_ring: None, plateau_tol: 0.3, block_level: None,
                  conduits: Vec::new(), capture_ft: 3.0 }
    }
}

/// Why a run stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason { Window, Nodata, Pond, Conduit, Steps }

impl Reason {
    /// The JavaScript's string for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Window => "window", Reason::Nodata => "nodata", Reason::Pond => "pond",
            Reason::Conduit => "conduit", Reason::Steps => "steps",
        }
    }
}

/// A refusal; the JavaScript throws with these words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowError {
    /// "the drop is outside the terrain window"
    Outside,
    /// "no surveyed terrain under that point"
    NoTerrain,
}

/// A conduit leg of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowLeg {
    /// Index into the job's conduit list.
    pub conduit: usize,
    /// The ground stretch it leaves from.
    pub seg: usize,
    /// The index in `pts` of the vertex the water leaves the ground at.
    pub at: i64,
    pub length_ft: f64,
    /// `(x, y, z)`; z is NaN where the JavaScript says null.
    pub from: [f64; 3],
    pub to: [f64; 3],
}

/// A reported pond.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowPond {
    pub level: f64,
    pub depth_ft: f64,
    pub cells: i32,
    pub area_ft2: f64,
    pub volume_ft3: f64,
    pub rings: Vec<Vec<[f64; 2]>>,
    pub entry: [f64; 2],
    pub outlet: Option<[f64; 2]>,
    /// The conduit the pond left through, if any.
    pub via: Option<usize>,
}

/// The run, as the app reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowResult {
    /// The simplified path, `(x, y, z)` per vertex.
    pub pts: Vec<[f64; 3]>,
    /// Overland length of the simplified path (conduit jumps excluded).
    pub length_ft: f64,
    /// Overland length of the unsimplified path.
    pub length_raw_ft: f64,
    pub fall_ft: f64,
    pub reason: Reason,
    /// The last unsimplified vertex (z NaN when it is a NoData cell).
    pub end: [f64; 3],
    /// The last SURVEYED z on the run.
    pub z_end_ft: f64,
    pub exit: Option<[f64; 2]>,
    pub ponds: Vec<FlowPond>,
    pub cell: f64,
    pub steps: i32,
    pub legs: Vec<FlowLeg>,
    pub pipe_ft: f64,
}

struct Pond {
    level: f64, outlet: i32, entry: i32, zmin: f64,
    count: i32, sum_z: f64, bb: [i32; 4], blocked: bool, via: i32,
}

/// (cd, seg, len, fx, fy, fz, ox, oy, oz)
type RawLeg = (i32, i32, f64, f64, f64, f64, f64, f64, f64);

struct Raw {
    reason: Reason,
    steps: i32,
    exit_idx: i32,
    exit_xy: Option<(f64, f64)>,
    segs: Vec<Vec<i32>>,
    legs: Vec<RawLeg>,
    ponds: Vec<Pond>,
    pond_id: Vec<i32>,
}

/// `medianOf`: ascending sort, the middle (or the mean of the two middles).
fn median_of(mut a: Vec<f64>) -> f64 {
    a.sort_by(|p, q| p.partial_cmp(q).unwrap_or(core::cmp::Ordering::Equal));
    let m = a.len();
    if m % 2 == 1 { a[(m - 1) >> 1] } else { (a[m / 2 - 1] + a[m / 2]) / 2.0 }
}

/// Trace a raindrop.
pub fn flowpath(job: &FlowJob) -> Result<FlowResult, FlowError> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let z = &g.z;
    let n = w * h;
    let (x0, y0) = g.origin();

    // the blocked ring: the water SURFACE (inside the ring AND on the
    // plateau), never merely inside the ring
    let mut bmask_flat: Option<Vec<u8>> = None;
    let mut bz0 = 0f64;
    if let Some(ring) = job.block_ring.as_ref().filter(|r| r.len() >= 3) {
        let mut bmask = ring_mask(ring, w, h, cell, x0, y0);
        let vals: Vec<f64> = (0..n).filter(|&i| bmask[i] != 0 && !z[i].is_nan()).map(|i| z[i] as f64).collect();
        if !vals.is_empty() {
            bz0 = match job.block_level { Some(v) => v, None => median_of(vals) };
            let btol = job.plateau_tol;
            for i in 0..n {
                bmask[i] = if bmask[i] != 0 && !(z[i].is_nan() || (z[i] as f64 - bz0).abs() > btol) { 1 } else { 0 };
            }
            bmask_flat = Some(bmask);
        }
    }

    let si = js_round((job.x - x0) / cell);
    let sj = js_round((job.y - y0) / cell);
    if si < 0.0 || sj < 0.0 || si >= w as f64 || sj >= h as f64 { return Err(FlowError::Outside); }
    let (si, sj) = (si as i32, sj as i32);
    if z[sj as usize * w + si as usize].is_nan() { return Err(FlowError::NoTerrain); }

    let raw = run(z, w, h, cell, x0, y0, si, sj, job.max_steps, &job.conduits, job.capture_ft,
                  bmask_flat.as_deref(), bz0);

    // ---- the tail, in the JavaScript's order ----
    let mut legs: Vec<FlowLeg> = raw.legs.iter().map(|l| FlowLeg {
        conduit: l.0 as usize, seg: l.1 as usize, at: -1, length_ft: l.2,
        from: [l.3, l.4, l.5], to: [l.6, l.7, l.8],
    }).collect();
    let mut pipe_ft = 0f64;
    for l in &legs { pipe_ft += l.length_ft; }
    let tol = job.simplify_ft.unwrap_or(0.6 * cell);
    let mut raw_pts: Vec<[f64; 3]> = Vec::new();
    let mut raw_len = 0f64;
    let mut z_end = f64::NAN;
    let mut sp: Vec<[f64; 3]> = Vec::new();
    let mut seg_len: Vec<usize> = Vec::new();
    for seg_cells in &raw.segs {
        let mut raw_seg: Vec<[f64; 3]> = Vec::with_capacity(seg_cells.len());
        for (k, &c) in seg_cells.iter().enumerate() {
            let cu = c as usize;
            let i = cu % w;
            let j = (cu - i) / w;
            let pzv = z[cu] as f64;
            raw_seg.push([x0 + i as f64 * cell, y0 + j as f64 * cell, pzv]);
            if !pzv.is_nan() { z_end = pzv; }
            if k > 0 { raw_len += hypot(raw_seg[k][0] - raw_seg[k - 1][0], raw_seg[k][1] - raw_seg[k - 1][1]); }
        }
        raw_pts.extend_from_slice(&raw_seg);
        let sp_seg = if tol > 0.0 { simplify_path3(&raw_seg, tol) } else { raw_seg };
        seg_len.push(sp_seg.len());
        sp.extend_from_slice(&sp_seg);
    }
    for l in legs.iter_mut() {
        let mut end = 0i64;
        let mut s = 0usize;
        while s <= l.seg && s < seg_len.len() { end += seg_len[s] as i64; s += 1; }
        l.at = end - 1;
    }
    let mut len = 0f64;
    let mut k = 0usize;
    for &sl in &seg_len {
        for sk in 0..sl {
            if sk > 0 { len += hypot(sp[k][0] - sp[k - 1][0], sp[k][1] - sp[k - 1][1]); }
            k += 1;
        }
    }
    let mut ponds_out: Vec<FlowPond> = Vec::new();
    for (pk, q) in raw.ponds.iter().enumerate().skip(1) {
        if q.blocked || q.count == 0 { continue; }
        let depth = q.level - q.zmin;
        if depth < job.min_pond_depth { continue; }
        let e = q.entry as usize;
        let ei = e % w;
        let ej = (e - ei) / w;
        ponds_out.push(FlowPond {
            level: q.level, depth_ft: depth, cells: q.count,
            area_ft2: q.count as f64 * cell * cell,
            volume_ft3: (q.level * q.count as f64 - q.sum_z) * cell * cell,
            rings: id_rings(&raw.pond_id, pk as i32, w, h, cell, x0, y0, q.bb),
            entry: [x0 + ei as f64 * cell, y0 + ej as f64 * cell],
            outlet: if q.outlet < 0 { None } else {
                let o = q.outlet as usize;
                Some([x0 + (o % w) as f64 * cell, y0 + ((o - o % w) / w) as f64 * cell])
            },
            via: if q.via >= 0 { Some(q.via as usize) } else { None },
        });
    }
    let last = *raw_pts.last().unwrap_or(&[f64::NAN; 3]);
    let first_z = raw_pts.first().map_or(f64::NAN, |p| p[2]);
    let exit = match raw.exit_xy {
        Some((ex, ey)) => Some([ex, ey]),
        None if raw.exit_idx < 0 => None,
        None => {
            let e = raw.exit_idx as usize;
            Some([x0 + (e % w) as f64 * cell, y0 + ((e - e % w) / w) as f64 * cell])
        }
    };
    Ok(FlowResult {
        pts: sp, length_ft: len, length_raw_ft: raw_len, fall_ft: first_z - z_end,
        reason: raw.reason, end: last, z_end_ft: z_end, exit, ponds: ponds_out, cell,
        steps: raw.steps, legs, pipe_ft,
    })
}

#[allow(clippy::too_many_arguments)]
fn run(
    z: &[f32], w: usize, h: usize, cell: f64, x0: f64, y0: f64,
    si: i32, sj: i32, max_steps: i32,
    cd: &[Conduit], capture_ft: f64,
    bmask: Option<&[u8]>, block_level: f64,
) -> Raw {
    let n = w * h;
    let nc = cd.len();
    let (wi, hi) = (w as i32, h as i32);
    let idx = |i: i32, j: i32| -> usize { j as usize * w + i as usize };

    // ---- v12: the inlet index (built BEFORE the fill, which it seeds) ----
    let has_cd = nc > 0;
    let mut inlet_at = vec![-1i32; if has_cd { n } else { 0 }];
    let mut inlet_d = vec![f32::INFINITY; if has_cd { n } else { 0 }];
    let mut cd_used = vec![0u8; nc];
    let mut cd_seen = vec![0u8; nc];
    let mut cd_cell = vec![0i32; nc];
    let mut sink_i: Vec<i32> = Vec::new();
    let mut sink_k: Vec<f64> = Vec::new();
    if has_cd {
        let crc = if capture_ft / cell > 0.0 { (capture_ft / cell).ceil() as i32 } else { 0 };
        for (k, c) in cd.iter().enumerate() {
            let ki = ((c.ix - x0) / cell).round() as i32;
            let kj = ((c.iy - y0) / cell).round() as i32;
            for cjj in (kj - crc)..=(kj + crc) {
                if cjj < 0 || cjj >= hi { continue; }
                for cii in (ki - crc)..=(ki + crc) {
                    if cii < 0 || cii >= wi { continue; }
                    let kdx = x0 + cii as f64 * cell - c.ix;
                    let kdy = y0 + cjj as f64 * cell - c.iy;
                    let kd = (kdx * kdx + kdy * kdy).sqrt();
                    if kd > capture_ft { continue; }
                    let kidx = idx(cii, cjj);
                    if z[kidx].is_nan() { continue; }
                    if (kd as f32) < inlet_d[kidx] { inlet_d[kidx] = kd as f32; inlet_at[kidx] = k as i32; }
                }
            }
        }
        for i in 0..n {
            if inlet_at[i] >= 0 {
                let r = cd[inlet_at[i] as usize].rim;
                sink_i.push(i as i32);
                sink_k.push(if r.is_finite() { r } else { z[i] as f64 });
            }
        }
    }

    let mut f = vec![0f32; n];
    fill_dem_inner(z, w, h, &sink_i, &sink_k, &mut f, None);

    let mut pond_id = vec![0i32; n];
    let mut ponds: Vec<Pond> = Vec::new();
    ponds.push(Pond { level: 0.0, outlet: -1, entry: -1, zmin: 0.0, count: 0, sum_z: 0.0,
                      bb: [0, 0, 0, 0], blocked: false, via: -1 }); // ponds[0] unused

    // the impoundment, pre-marked as a pond with no outlet
    if let Some(bm) = bmask {
        let bz0 = block_level;
        let mut p0 = Pond { level: bz0, outlet: -1, entry: -1, zmin: bz0, count: 0, sum_z: 0.0,
                            bb: [wi, hi, -1, -1], blocked: true, via: -1 };
        for vi in 0..n {
            if bm[vi] == 0 { continue; }
            p0.count += 1;
            pond_id[vi] = 1;
        }
        ponds.push(p0);
    }

    let mut cur = idx(si, sj);
    let mut segs: Vec<Vec<i32>> = vec![vec![cur as i32]];
    let mut legs: Vec<RawLeg> = Vec::new();
    let mut reason: Option<Reason> = None;
    let mut steps = 0i32;
    let mut exit_idx = -1i32;
    let mut exit_xy: Option<(f64, f64)> = None;
    let mut hp = Heap::new(1 << 14);
    let mut stamp = vec![0i32; n];

    macro_rules! eff {
        ($i:expr) => {{ let k = pond_id[$i]; if k != 0 { ponds[k as usize].level } else { z[$i] as f64 } }};
    }

    // Follow the conduit chain from k0, departing the ground at `from`.
    // Yields the cell the water reappears in, or -1 when the last outlet is
    // outside the window / on NoData (exit_xy then carries it).
    macro_rules! follow_chain {
        ($k0:expr, $from:expr) => {{
            let mut kk: i32 = $k0;
            let from_idx: usize = $from;
            let seg_ix = (segs.len() - 1) as i32;
            let fi = (from_idx % w) as i32;
            let fj = ((from_idx - from_idx % w) / w) as i32;
            let mut fx = x0 + fi as f64 * cell;
            let mut fy = y0 + fj as f64 * cell;
            let mut fz = z[from_idx] as f64;
            let (mut oi, mut oj) = (-1i32, -1i32);
            let (mut ox, mut oy) = (fx, fy);
            let mut inside = false;
            let mut oz = f64::NAN;
            while kk >= 0 && cd_used[kk as usize] == 0 {
                let c1 = kk as usize;
                cd_used[c1] = 1;
                ox = cd[c1].ox; oy = cd[c1].oy;
                oi = ((ox - x0) / cell).round() as i32;
                oj = ((oy - y0) / cell).round() as i32;
                inside = oi >= 0 && oj >= 0 && oi < wi && oj < hi;
                oz = if inside { z[idx(oi, oj)] as f64 } else { f64::NAN };
                let l = if cd[c1].len.is_finite() { cd[c1].len } else { hypot(ox - fx, oy - fy) };
                legs.push((c1 as i32, seg_ix, l, fx, fy, fz, ox, oy, oz));
                fx = ox; fy = oy; fz = oz;
                kk = match cd[c1].next { Some(nx) if nx < nc && cd_used[nx] == 0 => nx as i32, _ => -1 };
            }
            if inside && !oz.is_nan() { idx(oi, oj) as i32 } else { exit_xy = Some((ox, oy)); -1 }
        }};
    }

    while steps < max_steps {
        steps += 1;
        let i = (cur % w) as i32;
        let j = ((cur - cur % w) / w) as i32;
        if i == 0 || j == 0 || i == wi - 1 || j == hi - 1 { reason = Some(Reason::Window); exit_idx = cur as i32; break; }

        // v12 §2 "the shortcut rule", tested at the TOP of the step
        if has_cd && inlet_at[cur] >= 0 && cd_used[inlet_at[cur] as usize] == 0 {
            let oc = follow_chain!(inlet_at[cur], cur);
            if oc < 0 { reason = Some(Reason::Conduit); break; }
            segs.push(vec![oc]);
            cur = oc as usize;
            continue;
        }

        // steepest descent on EFFECTIVE elevation
        let ze = eff!(cur);
        let (mut b_drop, mut b_idx, mut nod) = (-1f64, -1i32, -1i32);
        for t in 0..8 {
            let ni = i + W_DI[t];
            let nj = j + W_DJ[t];
            if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
            let vi = idx(ni, nj);
            if z[vi].is_nan() { nod = vi as i32; break; }
            let dr = (ze - eff!(vi)) / W_DD[t];
            if dr > 1e-9 && dr > b_drop { b_drop = dr; b_idx = vi as i32; }
        }
        if nod >= 0 { last_seg(&mut segs).push(nod); reason = Some(Reason::Nodata); break; }

        if b_idx >= 0 {
            let pk = pond_id[b_idx as usize];
            if pk != 0 {
                last_seg(&mut segs).push(b_idx);
                if ponds[pk as usize].outlet < 0 { reason = Some(Reason::Pond); break; }
                cur = ponds[pk as usize].outlet as usize;
                last_seg(&mut segs).push(cur as i32);
            } else {
                cur = b_idx as usize;
                last_seg(&mut segs).push(cur as i32);
            }
            continue;
        }

        // ---- a pit: flood it until water escapes ----
        let pid = ponds.len() as i32;
        ponds.push(Pond { level: z[cur] as f64, outlet: -1, entry: cur as i32, zmin: z[cur] as f64,
                          count: 0, sum_z: 0.0, bb: [wi, hi, -1, -1], blocked: false, via: -1 });
        hp.clear();
        hp.push(z[cur] as f64, ((h - 1 - j as usize) * w + i as usize) as i32);
        stamp[cur] = pid;
        let mut level = z[cur] as f64;
        let mut outlet = -1i32;
        let mut pend: Vec<usize> = Vec::new();
        let mut via_inlet = -1i32;
        if has_cd { for v in cd_seen.iter_mut() { *v = 0; } }

        macro_rules! absorb {
            ($p:expr, $ui:expr, $uj:expr, $uidx:expr) => {{
                let p = &mut ponds[$p as usize];
                p.count += 1;
                p.sum_z += z[$uidx] as f64;
                if (z[$uidx] as f64) < p.zmin { p.zmin = z[$uidx] as f64; }
                if $ui < p.bb[0] { p.bb[0] = $ui; }
                if $uj < p.bb[1] { p.bb[1] = $uj; }
                if $ui > p.bb[2] { p.bb[2] = $ui; }
                if $uj > p.bb[3] { p.bb[3] = $uj; }
            }};
        }

        while hp.n > 0 {
            let nm = hp.pop() as usize;
            let rr = nm / w;
            let ui = (nm - rr * w) as i32;
            let uj = (h - 1 - rr) as i32;
            let uidx = idx(ui, uj);
            if pond_id[uidx] != 0 { continue; }
            if hp.top_key > level { level = hp.top_key; }
            pond_id[uidx] = pid;
            absorb!(pid, ui, uj, uidx);
            if ui == 0 || uj == 0 || ui == wi - 1 || uj == hi - 1 { reason = Some(Reason::Window); exit_idx = uidx as i32; break; }

            if has_cd {
                // reach(uidx)
                let kk = inlet_at[uidx];
                if kk >= 0 && cd_used[kk as usize] == 0 {
                    let ku = kk as usize;
                    if cd_seen[ku] == 0 { cd_seen[ku] = 1; cd_cell[ku] = uidx as i32; pend.push(ku); }
                    else if inlet_d[uidx] < inlet_d[cd_cell[ku] as usize] { cd_cell[ku] = uidx as i32; }
                }
                let mut best_rim = f64::INFINITY;
                for &pk in &pend {
                    if cd_used[pk] != 0 { continue; }
                    let mut prim = cd[pk].rim;
                    if !prim.is_finite() { prim = z[cd_cell[pk] as usize] as f64; }
                    if prim <= level + 1e-9 && prim < best_rim { best_rim = prim; via_inlet = cd_cell[pk]; }
                }
                if via_inlet >= 0 { outlet = via_inlet; break; }
            }

            let (mut e_nod, mut e_idx, mut e_drop) = (-1i32, -1i32, -1f64);
            for t in 0..8 {
                let ni = ui + W_DI[t];
                let nj = uj + W_DJ[t];
                if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                let vi = idx(ni, nj);
                if z[vi].is_nan() { e_nod = vi as i32; break; }
                if pond_id[vi] != 0 { continue; }
                if (z[vi] as f64) < level - 1e-9 && (f[vi] as f64) < level - 1e-6 {
                    let ed = (level - z[vi] as f64) / W_DD[t];
                    if ed > e_drop { e_drop = ed; e_idx = vi as i32; }
                }
            }
            if e_nod >= 0 { last_seg(&mut segs).push(e_nod); reason = Some(Reason::Nodata); break; }
            if e_idx >= 0 { outlet = e_idx; break; }
            for t in 0..8 {
                let ni = ui + W_DI[t];
                let nj = uj + W_DJ[t];
                if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                let vi = idx(ni, nj);
                if z[vi].is_nan() || pond_id[vi] != 0 || stamp[vi] == pid { continue; }
                stamp[vi] = pid;
                hp.push(z[vi] as f64, ((h - 1 - nj as usize) * w + ni as usize) as i32);
            }
        }
        // completion: everything still under the pour level is under water
        // unless it escapes (then it is a wall, and the flood never crosses it)
        if outlet >= 0 {
            while hp.n > 0 && hp.k[0] <= level + 1e-9 {
                let nm = hp.pop() as usize;
                let rr = nm / w;
                let ui = (nm - rr * w) as i32;
                let uj = (h - 1 - rr) as i32;
                let uidx = idx(ui, uj);
                if pond_id[uidx] != 0 { continue; }
                if (z[uidx] as f64) < level - 1e-9 && (f[uidx] as f64) < level - 1e-6 { continue; }
                pond_id[uidx] = pid;
                absorb!(pid, ui, uj, uidx);
                for t in 0..8 {
                    let ni = ui + W_DI[t];
                    let nj = uj + W_DJ[t];
                    if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
                    let vi = idx(ni, nj);
                    if z[vi].is_nan() || pond_id[vi] != 0 || stamp[vi] == pid { continue; }
                    if (z[vi] as f64) > level + 1e-9 { continue; }
                    stamp[vi] = pid;
                    hp.push(z[vi] as f64, ((h - 1 - nj as usize) * w + ni as usize) as i32);
                }
            }
        }
        ponds[pid as usize].level = level;
        ponds[pid as usize].outlet = outlet;
        if reason.is_some() { break; }
        if outlet < 0 { reason = Some(Reason::Pond); break; }
        // 2026-09-08: the walk across the floor of a depression that has just
        // filled is under water; the stretch is cut back to the cell the drop
        // ENTERED the pond at and the run continues from the outlet.
        {
            let seg = last_seg(&mut segs);
            let mut t = 0usize;
            while t < seg.len() && pond_id[seg[t] as usize] != pid { t += 1; }
            if t + 1 < seg.len() { seg.truncate(t + 1); }
            if t < seg.len() { ponds[pid as usize].entry = seg[t]; }
        }
        cur = outlet as usize;
        last_seg(&mut segs).push(cur as i32);
        if via_inlet >= 0 {
            ponds[pid as usize].via = inlet_at[via_inlet as usize];
            let oc2 = follow_chain!(inlet_at[via_inlet as usize], via_inlet as usize);
            if oc2 < 0 { reason = Some(Reason::Conduit); break; }
            segs.push(vec![oc2]);
            cur = oc2 as usize;
        }
    }

    Raw { reason: reason.unwrap_or(Reason::Steps), steps, exit_idx, exit_xy, segs, legs, ponds, pond_id }
}

#[inline]
fn last_seg(segs: &mut [Vec<i32>]) -> &mut Vec<i32> {
    let k = segs.len() - 1;
    &mut segs[k]
}
