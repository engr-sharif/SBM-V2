//! Individual trees in a canopy height model — `treeDetect` (`runJob` kind
//! `"trees"`).
//!
//! 1. Variable-window local maxima: one sliding-window max filter at the
//!    smallest radius the allometric rule can ask for (4 ft), then an exact
//!    square scan at each surviving candidate's own radius,
//!    `max(4 ft, 0.35 x height)`. A plateau keeps one seed (a seed with an
//!    earlier seed as a neighbour is dropped).
//! 2. Marker-based region grow in descending height (a counting sort on a
//!    0.05-ft quantum): a cell takes the label of its only labelled
//!    neighbour; two different labelled neighbours is a saddle; a cell below
//!    `cutFrac` of its apex has fallen out of the crown.
//! 3. The inventory: every tree whose crown reaches `minCrown` square feet.
//!
//! The window's values are read as the job ships them (`z` is the window,
//! `sw x sh`), and positions are reported from the window's own south-west
//! node.

use crate::tem::js_max;
use crate::{js_round, Grid};
use std::f64::consts::PI;

/// A tree job (`{ grid, minH, minCrown, cutFrac }`; the JavaScript's
/// `maxTrees` is read by nothing).
#[derive(Clone, Debug)]
pub struct TreeJob {
    /// `minH`, ft: the lowest apex reported. NaN stands for an absent value
    /// (every comparison with it is then false, as with `undefined`).
    pub min_h: f64,
    /// `minCrown`, ft² (`job.minCrown == null ? 4`).
    pub min_crown: Option<f64>,
    /// `cutFrac` (`job.cutFrac == null ? 0.3`).
    pub cut_frac: Option<f64>,
}

/// The inventory (`{ x, y, h, area, radius, n, maxima, dropped, minH }`).
#[derive(Clone, Debug, PartialEq)]
pub struct TreeResult {
    /// Apex positions, ft (`Float64Array`).
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// Apex heights, ft (`Float32Array`).
    pub h: Vec<f32>,
    /// Crown areas, ft² (`Float32Array`).
    pub area: Vec<f32>,
    /// `sqrt(area / pi)`, ft (`Float32Array`).
    pub radius: Vec<f32>,
    pub n: usize,
    /// Local maxima found (before the crown minimum).
    pub maxima: usize,
    /// Maxima whose crown was under `minCrown`.
    pub dropped: usize,
    /// `minH`, echoed.
    pub min_h: f64,
}

/// The JavaScript throws `new Error(...)` when the window has no maximum;
/// the same words.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeError(pub String);

impl std::fmt::Display for TreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for TreeError {}

/// A number the way `String(v)` writes one, over the range a height takes
/// (a whole number without a point; otherwise the shortest round trip).
fn js_num(v: f64) -> String {
    if v.is_finite() && v == v.trunc() && v.abs() < 1e21 { format!("{}", v as i64) } else { format!("{v}") }
}

/// `slideExt(src, dst, off, stride, n, k, isMax = true, dq)`: the
/// sliding-window maximum along one line, window `k` odd. `dq` is scratch of
/// at least `n` entries (not cleared between lines, as in the JavaScript).
fn slide_max(src: &[f32], dst: &mut [f32], off: usize, stride: usize, n: usize, k: usize, dq: &mut [usize]) {
    let rr = (k - 1) >> 1;
    let (mut head, mut tail) = (0usize, 0usize);
    for i in 0..n + rr {
        if i < n {
            let v = src[off + i * stride];
            while tail > head && src[off + dq[tail - 1] * stride] <= v { tail -= 1; }
            dq[tail] = i;
            tail += 1;
        }
        if i >= rr {
            let o = i - rr;
            // dq[head] < o - rr, in the JavaScript's signed arithmetic
            while (dq[head] as i64) < o as i64 - rr as i64 { head += 1; }
            dst[off + o * stride] = src[off + dq[head] * stride];
        }
    }
}

/// `treeDetect(job)`.
pub fn tree_detect(g: &Grid, job: &TreeJob) -> Result<TreeResult, TreeError> {
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let n = w * h;
    let z = &g.z;
    let min_h = job.min_h;
    let cut_frac = job.cut_frac.unwrap_or(0.3);

    // ---- 1. variable-window local maxima ----
    let r_min_c = js_max(1.0, js_round(4.0 / cell)) as usize;
    let mut mx = vec![0f32; n];
    let mut tmp = vec![0f32; n];
    let mut dq = vec![0usize; w.max(h) + 4];
    for i in 0..n { tmp[i] = if z[i].is_nan() { f32::NEG_INFINITY } else { z[i] }; }
    let k_min = 2 * r_min_c + 1;
    for j in 0..h { slide_max(&tmp, &mut mx, j * w, 1, w, k_min, &mut dq); }
    for i in 0..w { slide_max(&mx, &mut tmp, i, w, h, k_min, &mut dq); }
    drop(mx);

    let mut seed_i: Vec<usize> = Vec::new();
    let mut seed_h: Vec<f64> = Vec::new();
    for p0 in 0..n {
        let v0 = z[p0] as f64;
        if v0.is_nan() || v0 < min_h { continue; }
        if v0 < tmp[p0] as f64 { continue; }
        let r = js_max(1.0, js_round(js_max(4.0, 0.35 * v0) / cell)) as usize;
        let pi0 = p0 % w;
        let pj0 = (p0 - pi0) / w;
        let mut beaten = false;
        if r > r_min_c {
            let ja = pj0.saturating_sub(r);
            let jb = (h - 1).min(pj0 + r);
            let ia = pi0.saturating_sub(r);
            let ib = (w - 1).min(pi0 + r);
            let mut jj = ja;
            while jj <= jb && !beaten {
                let ro = jj * w;
                for ii in ia..=ib { if z[ro + ii] as f64 > v0 { beaten = true; break; } }
                jj += 1;
            }
        }
        if !beaten { seed_i.push(p0); seed_h.push(v0); }
    }
    drop(tmp);

    // a plateau keeps one seed
    let mut is_seed = vec![0u8; n];
    for &p in &seed_i { is_seed[p] = 1; }
    let mut lab = vec![0i32; n];
    let mut apex_i: Vec<usize> = Vec::new();
    let mut apex_h: Vec<f64> = Vec::new();
    for k in 0..seed_i.len() {
        let p = seed_i[k];
        let pi = (p % w) as i64;
        let pj = ((p - p % w) / w) as i64;
        let mut dup = false;
        'nb: for dj in -1i64..=1 {
            for di in -1i64..=1 {
                if di == 0 && dj == 0 { continue; }
                let (qi, qj) = (pi + di, pj + dj);
                if qi < 0 || qj < 0 || qi >= w as i64 || qj >= h as i64 { continue; }
                let qp = qj as usize * w + qi as usize;
                if is_seed[qp] != 0 && lab[qp] != 0 { dup = true; break 'nb; }
            }
        }
        if dup { continue; }
        apex_i.push(p);
        apex_h.push(seed_h[k]);
        lab[p] = apex_i.len() as i32;
    }
    let n_trees = apex_i.len();
    if n_trees == 0 {
        return Err(TreeError(format!("no canopy maxima at or above {} ft in this window", js_num(min_h))));
    }

    // ---- 2. marker-based region grow, descending height (counting sort) ----
    const QUANT: f64 = 0.05;
    let grow_min = min_h * cut_frac;
    let mut max_v = 0.0f64;
    for i in 0..n { let q2 = z[i] as f64; if !q2.is_nan() && q2 > max_v { max_v = q2; } }
    let nb2 = (max_v / QUANT).floor() as usize + 2;
    // A bin below 0 (a negative height above a negative growMin) is not an
    // element of the JavaScript's Int32Array: its count and its slot are
    // silently dropped, while the cell is still counted in `m`.
    let bin = |v: f64| -> Option<usize> { let b = (v / QUANT).floor(); if b >= 0.0 && b <= nb2 as f64 { Some(b as usize) } else { None } };
    let mut cnt = vec![0i32; nb2 + 1];
    let mut m = 0usize;
    for i in 0..n {
        let v2 = z[i] as f64;
        if v2.is_nan() || v2 < grow_min { continue; }
        if let Some(b) = bin(v2) { cnt[b] += 1; }
        m += 1;
    }
    let mut start_at = vec![0i32; nb2 + 1];
    let mut acc = 0i32;
    for k in (0..=nb2).rev() { start_at[k] = acc; acc += cnt[k]; }
    let mut ord_idx = vec![0usize; m];
    let mut fill_at = start_at.clone();
    for i in 0..n {
        let v3 = z[i] as f64;
        if v3.is_nan() || v3 < grow_min { continue; }
        if let Some(b) = bin(v3) { ord_idx[fill_at[b] as usize] = i; fill_at[b] += 1; }
    }

    let mut area = vec![0i32; n_trees + 1];
    for k in 0..n_trees { area[k + 1] = 1; }
    for &pp in ord_idx.iter().take(m) {
        if lab[pp] != 0 { continue; }
        let hv2 = z[pp] as f64;
        let ppi = (pp % w) as i64;
        let ppj = ((pp - pp % w) / w) as i64;
        let mut found = 0i32;
        let mut multi = false;
        'nb2: for dj2 in -1i64..=1 {
            for di2 in -1i64..=1 {
                if di2 == 0 && dj2 == 0 { continue; }
                let (ni, nj) = (ppi + di2, ppj + dj2);
                if ni < 0 || nj < 0 || ni >= w as i64 || nj >= h as i64 { continue; }
                let l2 = lab[nj as usize * w + ni as usize];
                if l2 == 0 { continue; }
                if found == 0 { found = l2; }
                else if l2 != found { multi = true; break 'nb2; }
            }
        }
        if found == 0 || multi { continue; }
        if hv2 < cut_frac * apex_h[found as usize - 1] { continue; }
        lab[pp] = found;
        area[found as usize] += 1;
    }

    // ---- 3. pack the inventory ----
    let min_crown = job.min_crown.unwrap_or(4.0);
    let cell_a = cell * cell;
    let keep: Vec<usize> = (0..n_trees).filter(|&k| area[k + 1] as f64 * cell_a >= min_crown).collect();
    let nk = keep.len();
    let (mut tx, mut ty) = (vec![0f64; nk], vec![0f64; nk]);
    let (mut th, mut ta, mut tr) = (vec![0f32; nk], vec![0f32; nk], vec![0f32; nk]);
    for k in 0..nk {
        let t = keep[k];
        let p = apex_i[t];
        let pi2 = p % w;
        let pj2 = (p - pi2) / w;
        tx[k] = x0 + pi2 as f64 * cell;
        ty[k] = y0 + pj2 as f64 * cell;
        th[k] = apex_h[t] as f32;
        ta[k] = (area[t + 1] as f64 * cell_a) as f32;
        tr[k] = (ta[k] as f64 / PI).sqrt() as f32;
    }
    Ok(TreeResult { x: tx, y: ty, h: th, area: ta, radius: tr, n: nk, maxima: n_trees, dropped: n_trees - nk, min_h })
}
