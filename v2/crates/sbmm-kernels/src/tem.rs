//! `tem` — v36, the 2026 TEM2Go soundings interpolated onto a grid one model
//! layer at a time (`temJob` and its helpers in `js/compute.js`).
//!
//! The JavaScript is itself a line-for-line port of the contractor's own
//! viewer, and the handover file says why nothing in it may be "improved": the
//! harness runs the viewer's script beside the kernel and requires the two
//! grids to be bit-identical. So everything here is carried over as written —
//! the brute-force neighbour search with its insertion sort and tie order, the
//! experimental semivariograms of standardised log10 resistivity, the
//! `sill += 0.05` grid search with its `toFixed(2)` rounding of the winner, the
//! partial-pivot Gaussian elimination, the reflected border of the minimum
//! curvature relaxation — and every `Math.log10`, `Math.exp`, `Math.pow` and
//! `Math.hypot` is V8's own (see `geom`).
//!
//! Units are the caller's: the app passes State Plane feet (and the viewer's
//! metric variogram defaults times 3937/1200), and the only constants left in
//! the kernel are dimensionless.
//!
//! The model this produces is what the three other TEM kernels read
//! ([`TemModel`]): `temmap`, `temwaste` and `temseep`.

// The JavaScript's `!(a > b)` tests are true for NaN, and that is part of
// what they mean, so they stay as written.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geom::{hypot, js_exp, js_log10, js_pow};
use crate::{js_round, js_to_fixed};

/// An error the JavaScript throws, with its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemError(pub String);

impl std::fmt::Display for TemError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for TemError {}

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T, TemError> { Err(TemError(msg.into())) }

/// `Math.max(a, b)`: NaN when either is, and +0 over -0.
#[inline]
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { return f64::NAN; }
    if a == 0.0 && b == 0.0 { return if a.is_sign_negative() { b } else { a }; }
    if a > b { a } else { b }
}

/// `Math.min(a, b)`: NaN when either is, and -0 under +0.
#[inline]
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { return f64::NAN; }
    if a == 0.0 && b == 0.0 { return if a.is_sign_negative() { a } else { b }; }
    if a < b { a } else { b }
}

/// `arr[i]` of a JavaScript array: `undefined` (read as NaN) past its end.
#[inline]
pub(crate) fn at(a: &[f64], i: usize) -> f64 { a.get(i).copied().unwrap_or(f64::NAN) }

/// The interpolation method (`job.method`, `"krig"` when absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TemMethod {
    /// `"krig"`: ordinary kriging, a shared or a per-layer variogram.
    #[default]
    Krig,
    /// `"mc"`: minimum curvature with tension.
    Mc,
    /// `"idw"`: inverse distance weighting.
    Idw,
    /// `"nn"`: the nearest sounding.
    Nn,
}

impl TemMethod {
    /// The name the JavaScript uses.
    pub fn as_str(self) -> &'static str {
        match self { TemMethod::Krig => "krig", TemMethod::Mc => "mc", TemMethod::Idw => "idw", TemMethod::Nn => "nn" }
    }
}

/// The variogram model (`vg.type`; anything that is not `"sph"` or `"exp"` is
/// the Gaussian, as `temGam`'s last branch is).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VgType {
    #[default]
    Sph,
    Exp,
    Gau,
}

impl VgType {
    /// The name the JavaScript uses.
    pub fn as_str(self) -> &'static str {
        match self { VgType::Sph => "sph", VgType::Exp => "exp", VgType::Gau => "gau" }
    }
}

/// `job.vg`. A number that is not above zero means "the default", exactly as
/// the JavaScript's `v > 0 ? v : d` does; the defaults are the field values of
/// [`Default`].
#[derive(Clone, Debug, PartialEq)]
pub struct TemVgOptions {
    /// `type`.
    pub kind: VgType,
    pub range: f64,
    /// `nug`: the nugget as a share of the sill; `None` is 0.1.
    pub nug: Option<f64>,
    pub sill: f64,
    /// Neighbours per kriged node (`k`, 16; at most the soundings). Over 64
    /// the JavaScript overruns its neighbour buffers; see `tem`.
    pub k: usize,
    /// A variogram fitted per layer (`per`).
    pub per: bool,
    /// Fit the shared variogram to the pooled experimental first (`fit`).
    pub fit: bool,
    /// The experimental's lag width and bin count.
    pub lag: f64,
    pub nb: usize,
    /// The range search of the fit.
    pub rmin: f64,
    pub rmax: f64,
    pub rstep: f64,
}

impl Default for TemVgOptions {
    fn default() -> Self {
        TemVgOptions { kind: VgType::Sph, range: 80.0, nug: None, sill: 1.0, k: 16, per: false, fit: false,
                       lag: 8.0, nb: 20, rmin: 10.0, rmax: 400.0, rstep: 5.0 }
    }
}

/// `job.mc`: the relaxation's tension (`t`, `None` is 0.35) and its iteration
/// cap (`it`, 300).
#[derive(Clone, Debug, PartialEq)]
pub struct TemMcOptions { pub t: Option<f64>, pub it: usize }

impl Default for TemMcOptions { fn default() -> Self { TemMcOptions { t: None, it: 300 } } }

/// `job.idw`: the power (`p`, 2) and the neighbours (`k`, 12).
#[derive(Clone, Debug, PartialEq)]
pub struct TemIdwOptions { pub p: f64, pub k: usize }

impl Default for TemIdwOptions { fn default() -> Self { TemIdwOptions { p: 2.0, k: 12 } } }

/// The `tem` job: the soundings and how to grid them.
#[derive(Clone, Debug)]
pub struct TemJob<'a> {
    /// Sounding positions and ground, one per sounding.
    pub x: &'a [f64],
    pub y: &'a [f64],
    pub z: &'a [f64],
    /// Resistivity, ohm-m, `r[i*nl + l]`.
    pub r: &'a [f64],
    pub nl: usize,
    /// Grid spacing (6) and the blanking distance (18), the caller's units.
    pub cell: f64,
    pub blank: f64,
    pub method: TemMethod,
    pub vg: TemVgOptions,
    pub mc: TemMcOptions,
    pub idw: TemIdwOptions,
}

impl<'a> TemJob<'a> {
    /// A job with every option at the JavaScript's default.
    pub fn new(x: &'a [f64], y: &'a [f64], z: &'a [f64], r: &'a [f64], nl: usize) -> TemJob<'a> {
        TemJob { x, y, z, r, nl, cell: 6.0, blank: 18.0, method: TemMethod::Krig,
                 vg: TemVgOptions::default(), mc: TemMcOptions::default(), idw: TemIdwOptions::default() }
    }
}

/// A variogram: the model, the range, the nugget as a share of the sill, and
/// the sill (in units of the layer's own variance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variogram { pub kind: VgType, pub range: f64, pub nug: f64, pub sill: f64 }

/// The pooled experimental semivariogram the result carries (`exp`).
#[derive(Clone, Debug, PartialEq)]
pub struct Experimental {
    /// Mean lag of each kept bin, its pair count, the semivariance pooled over
    /// the layers, and the lag width.
    pub h: Vec<f64>,
    pub c: Vec<f64>,
    pub pooled: Vec<f64>,
    pub lag: f64,
}

/// The `tem` result.
#[derive(Clone, Debug, PartialEq)]
pub struct TemResult {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    pub nl: usize,
    pub method: TemMethod,
    pub blank: f64,
    /// 1 where a sounding is within the blanking distance.
    pub mask: Vec<u8>,
    /// The model's ground: IDW of the soundings' own z at every node.
    pub surf: Vec<f32>,
    /// log10 ohm-m, LAYER-major: `log[l*N + id]`, NaN outside the mask.
    pub log: Vec<f32>,
    /// The kriging standard error in log10 units, the same layout (`sig`;
    /// kriging only).
    pub sig: Option<Vec<f32>>,
    /// Nodes inside the mask.
    pub nodes: usize,
    /// The shared variogram (`vg`) and the per-layer ones (`vgs`).
    pub vg: Variogram,
    pub vgs: Option<Vec<Variogram>>,
    pub fitted: bool,
    pub exp: Experimental,
    pub lmean: Vec<f64>,
    pub lstd: Vec<f64>,
}

impl TemResult {
    /// The grid as the three other TEM kernels read it, with the layers'
    /// depths (the payload's `top_ft` / `bot_ft`).
    pub fn model<'a>(&'a self, top_ft: &'a [f64], bot_ft: &'a [f64]) -> TemModel<'a> {
        TemModel { nx: self.nx, ny: self.ny, dx: self.dx, x0: self.x0, y0: self.y0, nl: self.nl,
                   mask: &self.mask, log: &self.log, surf: Some(&self.surf), top_ft, bot_ft }
    }
}

/// A `tem` grid as `temmap`, `temwaste` and `temseep` are handed it (the
/// fields their jobs share: `nx, ny, dx, x0, y0, nl, mask, log, surf, top_ft,
/// bot_ft`). `log` may be empty where a job reads none of it.
#[derive(Clone, Copy, Debug)]
pub struct TemModel<'a> {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    pub nl: usize,
    pub mask: &'a [u8],
    pub log: &'a [f32],
    pub surf: Option<&'a [f32]>,
    pub top_ft: &'a [f64],
    pub bot_ft: &'a [f64],
}

// ------------------------------------------------------------ the helpers --

/// `temKnn`: the `k` nearest soundings by brute force, an insertion sort on
/// the squared distance (a tie keeps the earlier sounding first), the
/// distances square-rooted at the end. Returns how many were found.
#[allow(clippy::too_many_arguments)]
fn knn(px: &[f64], py: &[f64], x: f64, y: f64, k: usize, idx: &mut [i32], dist: &mut [f64]) -> usize {
    let mut c = 0usize;
    for i in 0..px.len() {
        let dx = px[i] - x;
        let dy = py[i] - y;
        let d = dx * dx + dy * dy;
        if c < k {
            let mut j = c;
            c += 1;
            while j > 0 && dist[j - 1] > d { dist[j] = dist[j - 1]; idx[j] = idx[j - 1]; j -= 1; }
            dist[j] = d;
            idx[j] = i as i32;
        } else if d < dist[k - 1] {
            let mut j = k - 1;
            while j > 0 && dist[j - 1] > d { dist[j] = dist[j - 1]; idx[j] = idx[j - 1]; j -= 1; }
            dist[j] = d;
            idx[j] = i as i32;
        }
    }
    for d in dist.iter_mut().take(c) { *d = d.sqrt(); }
    c
}

/// `temIdw`: the value at a sounding when one is within 1e-6, else the
/// inverse-distance mean of `k` neighbours to the power `p`.
fn idw(vals: &[f64], stride: usize, off: usize, idx: &[i32], dist: &[f64], k: usize, p: f64) -> f64 {
    if dist[0] < 1e-6 { return vals[idx[0] as usize * stride + off]; }
    let (mut sw, mut sv) = (0.0, 0.0);
    for j in 0..k {
        let w = 1.0 / js_pow(dist[j], p);
        sw += w;
        sv += w * vals[idx[j] as usize * stride + off];
    }
    sv / sw
}

/// `temGam`: the variogram at lag `h`.
fn gam(kind: VgType, h: f64, nug: f64, sill: f64, range: f64) -> f64 {
    if h <= 0.0 { return 0.0; }
    let r = h / range;
    let f = match kind {
        VgType::Sph => if r >= 1.0 { 1.0 } else { 1.5 * r - 0.5 * r * r * r },
        VgType::Exp => 1.0 - js_exp(-3.0 * r),
        VgType::Gau => 1.0 - js_exp(-3.0 * r * r),
    };
    nug + (sill - nug) * f
}

/// `temSolve`: Gaussian elimination with partial pivoting, in place; false
/// when a pivot is under 1e-12.
fn solve(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    for c in 0..n {
        let mut p = c;
        let mut pv = a[c * n + c].abs();
        for r in c + 1..n {
            let v = a[r * n + c].abs();
            if v > pv { pv = v; p = r; }
        }
        if pv < 1e-12 { return false; }
        if p != c {
            for k in 0..n { a.swap(c * n + k, p * n + k); }
            b.swap(c, p);
        }
        let d = a[c * n + c];
        for r in c + 1..n {
            let f = a[r * n + c] / d;
            if f == 0.0 { continue; }
            for k in c..n { a[r * n + k] -= f * a[c * n + k]; }
            b[r] -= f * b[c];
        }
    }
    for r in (0..n).rev() {
        let mut s = b[r];
        for k in r + 1..n { s -= a[r * n + k] * b[k]; }
        b[r] = s / a[r * n + r];
    }
    true
}

/// `temExperimental`'s full answer: the kept bins and the per-layer and
/// pooled semivariances.
struct Exp { h: Vec<f64>, c: Vec<f64>, per: Vec<Vec<f64>>, pooled: Vec<f64> }

/// `temExperimental`: every pair inside `nb` lags, per layer, of log10
/// resistivity standardised by the layer's own mean and deviation; a bin with
/// fewer than ten pairs is dropped.
#[allow(clippy::too_many_arguments)]
fn experimental(px: &[f64], py: &[f64], log: &[f64], ns: usize, nl: usize, lmean: &[f64], lstd: &[f64],
                lag: f64, nb: usize) -> Exp {
    let mut cnt = vec![0f64; nb];
    let mut hs = vec![0f64; nb];
    let mut sum = vec![0f64; nb * nl];
    let mut zs = vec![0f64; ns * nl];
    for i in 0..ns { for l in 0..nl { zs[i * nl + l] = (log[i * nl + l] - lmean[l]) / lstd[l]; } }
    for i in 0..ns {
        for j in i + 1..ns {
            let h = hypot(px[i] - px[j], py[i] - py[j]);
            let bf = (h / lag).floor();
            // a NaN bin is written nowhere (a typed array ignores the index)
            if bf.is_nan() || bf >= nb as f64 { continue; }
            if bf < 0.0 { continue; }
            let b = bf as usize;
            cnt[b] += 1.0;
            hs[b] += h;
            let (oi, oj, ob) = (i * nl, j * nl, b * nl);
            for l in 0..nl {
                let d = zs[oi + l] - zs[oj + l];
                sum[ob + l] += d * d;
            }
        }
    }
    let mut out = Exp { h: Vec::new(), c: Vec::new(), per: vec![Vec::new(); nl], pooled: Vec::new() };
    for b in 0..nb {
        if cnt[b] < 10.0 { continue; }
        out.h.push(hs[b] / cnt[b]);
        out.c.push(cnt[b]);
        let mut s = 0.0;
        for l in 0..nl {
            let g = sum[b * nl + l] / (2.0 * cnt[b]);
            out.per[l].push(g);
            s += g;
        }
        out.pooled.push(s / nl as f64);
    }
    out
}

/// `temFitVg`: the grid search — sill 0.3..1.6 by 0.05, nugget share
/// 0.01..0.7 by 0.03, range `rmin..rmax` by `rstep`, each bin weighted by its
/// pair count over its distance. The winner's nugget share and sill are
/// rounded through `toFixed(2)`. `None` when no candidate scores (every error
/// NaN), where the JavaScript returns `null`.
fn fit_vg(kind: VgType, g: &[f64], e: &Exp, lag: f64, rmin: f64, rmax: f64, rstep: f64) -> Option<(f64, f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    let mut bv = f64::INFINITY;
    let (hh, cc) = (&e.h, &e.c);
    let mut sill = 0.3;
    while sill <= 1.6001 {
        let mut nf = 0.01;
        while nf <= 0.7001 {
            let mut r = rmin;
            while r <= rmax {
                let mut err = 0.0;
                for b in 0..hh.len() {
                    let m = gam(kind, hh[b], nf * sill, sill, r);
                    let d = g[b] - m;
                    err += cc[b] * d * d / (hh[b] + lag);
                }
                if err < bv { bv = err; best = Some((r, nf, sill)); }
                r += rstep;
            }
            nf += 0.03;
        }
        sill += 0.05;
    }
    best.map(|(r, nf, sill)| (r, js_to_fixed(nf, 2), js_to_fixed(sill, 2)))
}

/// `temKrigWeights`: the ordinary-kriging system for `k` neighbours, solved
/// in place (the weights are left in `rhs`); the kriging variance, floored at
/// 0, or NaN when the system is singular.
#[allow(clippy::too_many_arguments)]
fn krig_weights(px: &[f64], py: &[f64], k: usize, idx: &[i32], dist: &[f64], vg: &Variogram,
                a: &mut [f64], rhs: &mut [f64], g0: &mut [f64]) -> f64 {
    let n = k + 1;
    for i in 0..k {
        let xi = px[idx[i] as usize];
        let yi = py[idx[i] as usize];
        for j in i..k {
            let v = if i == j { 0.0 } else {
                gam(vg.kind, hypot(xi - px[idx[j] as usize], yi - py[idx[j] as usize]), vg.nug * vg.sill, vg.sill, vg.range)
            };
            a[i * n + j] = v;
            a[j * n + i] = v;
        }
        a[i * n + k] = 1.0;
        a[k * n + i] = 1.0;
        g0[i] = gam(vg.kind, dist[i], vg.nug * vg.sill, vg.sill, vg.range);
        rhs[i] = g0[i];
    }
    a[k * n + k] = 0.0;
    rhs[k] = 1.0;
    if !solve(a, rhs, n) { return f64::NAN; }
    let mut s = rhs[k];
    for i in 0..k { s += rhs[i] * g0[i]; }
    js_max(s, 0.0)
}

/// The words V8 uses for a property read off `null`, which is what the
/// JavaScript throws when the variogram fit finds no candidate.
fn null_read(prop: &str) -> TemError { TemError(format!("Cannot read properties of null (reading '{prop}')")) }

// ----------------------------------------------------------------- the job --

/// `temJob`.
///
/// # Errors
/// The JavaScript's own: soundings and layers that do not match, a grid that
/// is too fine, and the property read off a `null` fit.
pub fn tem(job: &TemJob) -> Result<TemResult, TemError> {
    let ns = job.x.len();
    let nl = job.nl;
    if ns == 0 || nl == 0 || job.r.len() != ns * nl { return err("tem: soundings and layers do not match"); }
    let px: Vec<f64> = (0..ns).map(|i| at(job.x, i)).collect();
    let py: Vec<f64> = (0..ns).map(|i| at(job.y, i)).collect();
    let pz: Vec<f64> = (0..ns).map(|i| at(job.z, i)).collect();
    let log: Vec<f64> = job.r.iter().map(|&v| js_log10(js_max(v, 1e-3))).collect();
    let (mut min_e, mut max_e, mut min_n, mut max_n) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..ns {
        min_e = js_min(min_e, px[i]);
        max_e = js_max(max_e, px[i]);
        min_n = js_min(min_n, py[i]);
        max_n = js_max(max_n, py[i]);
    }
    let mut lmean = vec![0f64; nl];
    let mut lstd = vec![0f64; nl];
    for l in 0..nl {
        let (mut s, mut s2) = (0.0, 0.0);
        for i in 0..ns { let v = log[i * nl + l]; s += v; s2 += v * v; }
        lmean[l] = s / ns as f64;
        lstd[l] = js_max(s2 / ns as f64 - js_pow(lmean[l], 2.0), 1e-9).sqrt();
    }
    let method = job.method;
    let vgo = &job.vg;
    let lag = if vgo.lag > 0.0 { vgo.lag } else { 8.0 };
    let nb = if vgo.nb > 0 { vgo.nb } else { 20 };
    let ex = experimental(&px, &py, &log, ns, nl, &lmean, &lstd, lag, nb);
    let rmin = if vgo.rmin > 0.0 { vgo.rmin } else { 10.0 };
    let rmax = if vgo.rmax > 0.0 { vgo.rmax } else { 400.0 };
    let rstep = if vgo.rstep > 0.0 { vgo.rstep } else { 5.0 };
    let vg_type = vgo.kind;
    let mut shared0 = Some((if vgo.range > 0.0 { vgo.range } else { 80.0 },
                            vgo.nug.unwrap_or(0.1),
                            if vgo.sill > 0.0 { vgo.sill } else { 1.0 }));
    if vgo.fit { shared0 = fit_vg(vg_type, &ex.pooled, &ex, lag, rmin, rmax, rstep); }

    let dx = if job.cell > 0.0 { job.cell } else { 6.0 };
    let blank = if job.blank > 0.0 { job.blank } else { 18.0 };
    let x0 = (min_e / dx).floor() * dx;
    let y0 = (min_n / dx).floor() * dx;
    let nxf = ((max_e - x0) / dx).ceil() + 1.0;
    let nyf = ((max_n - y0) / dx).ceil() + 1.0;
    if nxf * nyf * nl as f64 > 40e6 || !(nxf * nyf > 0.0) {
        return err(format!("tem: a {nxf} x {nyf} grid is too fine"));
    }
    let (nx, ny) = (nxf as usize, nyf as usize);
    let n = nx * ny;
    let mut mask = vec![0u8; n];
    let mut surf = vec![0f32; n];
    let mut lg = vec![f32::NAN; n * nl];
    let mut sg: Option<Vec<f32>> = None;
    // the JavaScript's neighbour buffers are 64 long and a `k` over 64
    // writes past them (typed-array stores out of range are dropped); these
    // grow instead, so such a job is not the JavaScript's answer
    let kcap = 64usize.max(vgo.k).max(job.idw.k) + 1;
    let mut idx = vec![0i32; kcap];
    let mut dist = vec![0f64; kcap];
    for iy in 0..ny {
        for ix in 0..nx {
            let id = iy * nx + ix;
            let c = knn(&px, &py, x0 + ix as f64 * dx, y0 + iy as f64 * dx, 8, &mut idx, &mut dist);
            mask[id] = if dist[0] <= blank { 1 } else { 0 };
            surf[id] = idw(&pz, 1, 0, &idx, &dist, c, 2.0) as f32;
        }
    }
    let nodes: Vec<usize> = (0..n).filter(|&i| mask[i] != 0).collect();
    let nn = nodes.len();
    let mut vgs: Option<Vec<Variogram>> = None;
    // a fit that found nothing is read here, after the grid, as in the JavaScript
    let shared0 = shared0.ok_or_else(|| null_read("range"))?;
    let shared = Variogram { kind: vg_type, range: shared0.0, nug: js_max(shared0.1, 0.01), sill: shared0.2 };
    let node_xy = |id: usize| (x0 + (id % nx) as f64 * dx, y0 + (id / nx) as f64 * dx);

    match method {
        TemMethod::Idw | TemMethod::Nn => {
            let kk = if method == TemMethod::Nn { 1 } else if job.idw.k > 0 { job.idw.k } else { 12 };
            let p = if job.idw.p > 0.0 { job.idw.p } else { 2.0 };
            for &id in &nodes {
                let (x, y) = node_xy(id);
                let c = knn(&px, &py, x, y, kk, &mut idx, &mut dist);
                for l in 0..nl {
                    lg[l * n + id] = if kk == 1 { log[idx[0] as usize * nl + l] } else { idw(&log, nl, l, &idx, &dist, c, p) } as f32;
                }
            }
        }
        TemMethod::Krig => {
            let mut s_out = vec![f32::NAN; n * nl];
            let k = (if vgo.k > 0 { vgo.k } else { 16 }).min(ns);
            let m = k + 1;
            let mut a = vec![0f64; m * m];
            let mut rhs = vec![0f64; m];
            let mut g0 = vec![0f64; m];
            if vgo.per {
                let mut v = Vec::with_capacity(nl);
                for gl in &ex.per {
                    let f = fit_vg(vg_type, gl, &ex, lag, rmin, rmax, rstep).ok_or_else(|| null_read("range"))?;
                    v.push(Variogram { kind: vg_type, range: f.0, nug: js_max(f.1, 0.01), sill: f.2 });
                }
                vgs = Some(v);
            }
            for &id in &nodes {
                let (x, y) = node_xy(id);
                let c = knn(&px, &py, x, y, k, &mut idx, &mut dist);
                match &vgs {
                    None => {
                        let v1 = krig_weights(&px, &py, c, &idx, &dist, &shared, &mut a, &mut rhs, &mut g0);
                        for l in 0..nl {
                            if v1.is_nan() { lg[l * n + id] = idw(&log, nl, l, &idx, &dist, c, 2.0) as f32; continue; }
                            let mut s1 = 0.0;
                            for j in 0..c { s1 += rhs[j] * log[idx[j] as usize * nl + l]; }
                            lg[l * n + id] = s1 as f32;
                            s_out[l * n + id] = (lstd[l] * v1.sqrt()) as f32;
                        }
                    }
                    Some(vv) => {
                        for l in 0..nl {
                            let v2 = krig_weights(&px, &py, c, &idx, &dist, &vv[l], &mut a, &mut rhs, &mut g0);
                            if v2.is_nan() { lg[l * n + id] = idw(&log, nl, l, &idx, &dist, c, 2.0) as f32; continue; }
                            let mut s3 = 0.0;
                            for j in 0..c { s3 += rhs[j] * log[idx[j] as usize * nl + l]; }
                            lg[l * n + id] = s3 as f32;
                            s_out[l * n + id] = (lstd[l] * v2.sqrt()) as f32;
                        }
                    }
                }
            }
            sg = Some(s_out);
        }
        TemMethod::Mc => {
            // minimum curvature with tension (a Smith & Wessel style
            // relaxation): the soundings snap to their nearest node, which is
            // then held fixed
            let mut fixed = vec![0u8; n];
            let mut cnt = vec![0f64; n];
            let mut acc = vec![0f64; n * nl];
            for i in 0..ns {
                let fx = js_round((px[i] - x0) / dx);
                let fy = js_round((py[i] - y0) / dx);
                if !(fx >= 0.0 && fy >= 0.0 && fx < nx as f64 && fy < ny as f64) { continue; }
                let fid = fy as usize * nx + fx as usize;
                cnt[fid] += 1.0;
                for l in 0..nl { acc[fid * nl + l] += log[i * nl + l]; }
                fixed[fid] = 1;
            }
            let mut init = vec![0f64; n * nl];
            for id in 0..n {
                let (x, y) = node_xy(id);
                let c = knn(&px, &py, x, y, 8, &mut idx, &mut dist);
                for l in 0..nl {
                    init[id * nl + l] = if fixed[id] != 0 { acc[id * nl + l] / cnt[id] } else { idw(&log, nl, l, &idx, &dist, c, 2.0) };
                }
            }
            let t = job.mc.t.unwrap_or(0.35);
            let aa = 1.0 - t;
            let den = 20.0 * aa + 4.0 * t;
            let om = 1.3;
            let max_it = if job.mc.it > 0 { job.mc.it } else { 300 };
            let (nxi, nyi) = (nx as i64, ny as i64);
            let rf = |q: i64, m: i64| -> i64 {
                let mut q = q;
                if q < 0 { q = -q; }
                if q >= m { q = 2 * m - 2 - q; }
                0.max((m - 1).min(q))
            };
            let mut zz = vec![0f64; n];
            for l in 0..nl {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for i in 0..ns {
                    let lv = log[i * nl + l];
                    if lv < lo { lo = lv; }
                    if lv > hi { hi = lv; }
                }
                lo -= 0.3;
                hi += 0.3;
                for id in 0..n { zz[id] = init[id * nl + l]; }
                for _it in 0..max_it {
                    let mut mx = 0.0;
                    for jy in 0..nyi {
                        for jx in 0..nxi {
                            let id = (jy * nxi + jx) as usize;
                            if fixed[id] != 0 { continue; }
                            let (s4, s5, s6);
                            if jx >= 2 && jy >= 2 && jx < nxi - 2 && jy < nyi - 2 {
                                s4 = zz[id - 1] + zz[id + 1] + zz[id - nx] + zz[id + nx];
                                s5 = zz[id - nx - 1] + zz[id - nx + 1] + zz[id + nx - 1] + zz[id + nx + 1];
                                s6 = zz[id - 2] + zz[id + 2] + zz[id - 2 * nx] + zz[id + 2 * nx];
                            } else {
                                let g = |q: i64, r2: i64| zz[(rf(r2, nyi) * nxi + rf(q, nxi)) as usize];
                                s4 = g(jx - 1, jy) + g(jx + 1, jy) + g(jx, jy - 1) + g(jx, jy + 1);
                                s5 = g(jx - 1, jy - 1) + g(jx + 1, jy - 1) + g(jx - 1, jy + 1) + g(jx + 1, jy + 1);
                                s6 = g(jx - 2, jy) + g(jx + 2, jy) + g(jx, jy - 2) + g(jx, jy + 2);
                            }
                            let zn = (aa * (8.0 * s4 - 2.0 * s5 - s6) + t * s4) / den;
                            let dd = om * (zn - zz[id]);
                            zz[id] += dd;
                            let ad = dd.abs();
                            if ad > mx { mx = ad; }
                        }
                    }
                    if mx < 2e-5 { break; }
                }
                for &id in &nodes { lg[l * n + id] = js_max(lo, js_min(hi, zz[id])) as f32; }
            }
        }
    }

    Ok(TemResult {
        nx, ny, dx, x0, y0, nl, method, blank, mask, surf, log: lg, sig: sg, nodes: nn,
        vg: shared, vgs, fitted: vgo.fit,
        exp: Experimental { h: ex.h, c: ex.c, pooled: ex.pooled, lag },
        lmean, lstd,
    })
}
