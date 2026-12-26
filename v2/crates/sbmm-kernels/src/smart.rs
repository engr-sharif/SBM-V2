//! The smart boundaries (js/compute.js section 7, "morphology + smart
//! boundaries"): `pileWand` (kind `wand`), `contourBoundary` (`cbound`),
//! `toeCrest` (`toecrest`) and `canopyStands` (`stands`), with the raster
//! helpers they share — `slideExt`, `discExt`, `boxMean`, `topHatResidual`
//! and `slopeRatio`. Marching squares, the mask tracing and the ring-aware
//! Douglas–Peucker are [`crate::geom`]'s.
//!
//! Three rulings of the current app are kept to the letter:
//!
//! * **The wand smooths the ground first** (an 18-ft box mean by default) and
//!   **measures its slope over a lag** (3 ft by default). On the raw lidar the
//!   memo's residual threshold and slope cutoff measure roughness rather than
//!   landform. Neither is optional.
//! * **An absent parameter takes the JavaScript's own default**, and the two
//!   spellings of "absent" differ: `x == null ? d : x` (a `None` here) keeps a
//!   given NaN or zero, `x || d` replaces them. Each field says which. The
//!   slope cutoff is the case that once bit: read straight off the job,
//!   `undefined > 0` is false and the slope test silently vanished.
//! * **The contour boundary never contours at the click's own elevation**: it
//!   nudges the level `level_eps` (0.25 ft) above the clicked ground, or the
//!   click lies ON the line it traces.
//!
//! Every raster here sweeps the WINDOW (`sw * sh`, `z[j*sw + i]`) and places
//! its output from the window's own south-west node, as the JavaScript does.

use crate::geom::{hypot, march_one, ring_area, simplify_path, trace_mask, Ring};
use crate::{js_round, js_to_fixed, point_in_poly, Grid};

// ------------------------------------------------------------ small rules ---

/// `Math.max(a, b)`: NaN if either is NaN.
#[inline]
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}

/// `x == null ? d : x`.
#[inline]
fn or_null(v: Option<f64>, d: f64) -> f64 { v.unwrap_or(d) }

/// `x || d`: zero, NaN and absent all take the default.
#[inline]
fn or_falsy(v: Option<f64>, d: f64) -> f64 {
    match v { Some(t) if t != 0.0 && !t.is_nan() => t, _ => d }
}

/// `v.toFixed(digits)` as the string JavaScript writes.
fn fixed(v: f64, digits: usize) -> String {
    if v.is_nan() { return "NaN".into(); }
    if v.is_infinite() { return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() }; }
    let r = js_to_fixed(v, digits);
    if r == 0.0 && v < 0.0 {
        // "-0.00": a negative that rounds to zero keeps its sign in toFixed
        return format!("-{:.*}", digits, 0.0);
    }
    format!("{:.*}", digits, r)
}

/// A Uint8ClampedArray store: NaN is 0, clamped to 0..255, the half rounded
/// to EVEN (not `Math.round`).
fn u8_clamp(x: f64) -> u8 {
    if x.is_nan() || x <= 0.0 { return 0; }
    if x >= 255.0 { return 255; }
    let f = x.floor();
    let r = if f + 0.5 < x { f + 1.0 } else if x < f + 0.5 { f } else if (f as i64) % 2 == 1 { f + 1.0 } else { f };
    r as u8
}

/// `clamp(v, a, b)` of js/compute.js.
#[inline]
#[allow(clippy::manual_clamp)]
fn clamp(v: f64, a: f64, b: f64) -> f64 { if v < a { a } else if v > b { b } else { v } }

/// `lerpRamp(stops, t)`.
fn lerp_ramp(stops: &[[f64; 3]], t: f64) -> [f64; 3] {
    let t = clamp(t, 0.0, 1.0);
    let n = stops.len() as f64 - 1.0;
    let f = t * n;
    let i = (n - 1.0).min(f.floor());
    let u = f - i;
    let a = stops[i as usize];
    let b = stops[i as usize + 1];
    [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u]
}

// ------------------------------------------------------------- morphology ---

/// `slideExt` along one row (stride 1): the sliding-window extremum of width
/// `k` (odd), by a monotonic deque. `dq` is scratch of at least `n` entries.
fn slide_ext(src: &[f32], dst: &mut [f32], n: usize, k: usize, is_max: bool, dq: &mut [usize]) {
    let rr = (k - 1) >> 1;
    let (mut head, mut tail) = (0usize, 0usize);
    for i in 0..n + rr {
        if i < n {
            let v = src[i];
            if is_max { while tail > head && src[dq[tail - 1]] <= v { tail -= 1; } }
            else { while tail > head && src[dq[tail - 1]] >= v { tail -= 1; } }
            dq[tail] = i;
            tail += 1;
        }
        if i >= rr {
            let o = i - rr;
            while (dq[head] as i64) < o as i64 - rr as i64 { head += 1; }
            dst[o] = src[dq[head]];
        }
    }
}

/// `discExt`: grey-scale disc erosion (`is_max` false) or dilation, `r` in
/// CELLS (may be fractional). NoData must already be the neutral sentinel.
/// `out` is overwritten; `tmp` is scratch of the same size.
#[allow(clippy::too_many_arguments)]
fn disc_ext(src: &[f32], out: &mut [f32], tmp: &mut [f32], w: usize, h: usize, r: f64, is_max: bool, dq: &mut [usize]) {
    let sent = if is_max { f32::NEG_INFINITY } else { f32::INFINITY };
    out.fill(sent);
    let rr = js_max(1.0, js_round(r));
    // group row offsets by the width of their horizontal run, in order of first appearance
    let mut groups: Vec<(usize, Vec<i64>)> = Vec::new();
    if !rr.is_nan() {
        let rr = rr as i64;
        for dj in -rr..=rr {
            let d = dj as f64;
            let hw = (0f64.max(r * r - d * d)).sqrt().floor();
            let k = 2 * hw as usize + 1;
            match groups.iter_mut().find(|g| g.0 == k) {
                Some(g) => g.1.push(dj),
                None => groups.push((k, vec![dj])),
            }
        }
    }
    for (kk, djs) in &groups {
        for j in 0..h {
            let o = j * w;
            slide_ext(&src[o..o + w], &mut tmp[o..o + w], w, *kk, is_max, dq);
        }
        for &off in djs {
            for j in 0..h {
                let sj = j as i64 + off;
                if sj < 0 || sj >= h as i64 { continue; }
                let so = sj as usize * w;
                let oo = j * w;
                if is_max {
                    for i in 0..w { let a = tmp[so + i]; if a > out[oo + i] { out[oo + i] = a; } }
                } else {
                    for i in 0..w { let b = tmp[so + i]; if b < out[oo + i] { out[oo + i] = b; } }
                }
            }
        }
    }
}

/// `boxMean`: the separable box mean over a `(2r+1)` square, NoData-aware
/// (NoData neither contributes nor counts), stored as f32. NoData stays NoData.
fn box_mean(z: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let n = w * h;
    let mut s = vec![0f64; n];
    let mut c = vec![0f64; n];
    let mut s2 = vec![0f64; n];
    let mut c2 = vec![0f64; n];
    let win = 2 * r as i64 + 1;
    for j in 0..h {
        let (mut run, mut cn) = (0f64, 0f64);
        let off = j * w;
        for i in 0..w {
            let add = z[off + i] as f64;
            if !add.is_nan() { run += add; cn += 1.0; }
            let drop = i as i64 - win;
            if drop >= 0 { let dv = z[off + drop as usize] as f64; if !dv.is_nan() { run -= dv; cn -= 1.0; } }
            let o = i as i64 - r as i64;
            if o >= 0 { s[off + o as usize] = run; c[off + o as usize] = cn; }
        }
        for i in w.saturating_sub(r)..w {
            let lo = i.saturating_sub(r);
            let (mut sum, mut k2) = (0f64, 0f64);
            for q in lo..w { let vq = z[off + q] as f64; if !vq.is_nan() { sum += vq; k2 += 1.0; } }
            s[off + i] = sum; c[off + i] = k2;
        }
    }
    for i in 0..w {
        let (mut run2, mut cn2) = (0f64, 0f64);
        for j in 0..h {
            run2 += s[j * w + i]; cn2 += c[j * w + i];
            let dj2 = j as i64 - win;
            if dj2 >= 0 { run2 -= s[dj2 as usize * w + i]; cn2 -= c[dj2 as usize * w + i]; }
            let oj = j as i64 - r as i64;
            if oj >= 0 { s2[oj as usize * w + i] = run2; c2[oj as usize * w + i] = cn2; }
        }
        for j in h.saturating_sub(r)..h {
            let lo2 = j.saturating_sub(r);
            let (mut sm, mut km) = (0f64, 0f64);
            for q2 in lo2..h { sm += s[q2 * w + i]; km += c[q2 * w + i]; }
            s2[j * w + i] = sm; c2[j * w + i] = km;
        }
    }
    let mut out = vec![0f32; n];
    for i in 0..n {
        out[i] = if z[i].is_nan() { f32::NAN } else if c2[i] > 0.0 { (s2[i] / c2[i]) as f32 } else { f32::NAN };
    }
    out
}

/// `Math.round(smooth / cell)` and the `> 0` test that decides whether to
/// smooth at all: the smoothed copy, or `None` for the grid as it is.
fn smoothed(z: &[f32], w: usize, h: usize, smooth: f64, cell: f64) -> Option<Vec<f32>> {
    let sm_r = js_round(smooth / cell);
    if sm_r > 0.0 { Some(box_mean(z, w, h, sm_r as usize)) } else { None }
}

/// `topHatResidual`: `z` less its opening by a disc of `r_cells` — the mound
/// left above the base surface the memo's pile delineation slides under it.
fn top_hat_residual(z: &[f32], w: usize, h: usize, r_cells: f64) -> Vec<f32> {
    let n = w * h;
    let mut src: Vec<f32> = z.iter().map(|&v| if v.is_nan() { f32::INFINITY } else { v }).collect();
    let mut tmp = vec![0f32; n];
    let mut out = vec![0f32; n];
    let mut dq = vec![0usize; w.max(h) + 4];
    disc_ext(&src, &mut out, &mut tmp, w, h, r_cells, false, &mut dq);   // erode
    for i in 0..n { src[i] = if out[i].is_finite() { out[i] } else { f32::NEG_INFINITY }; }
    disc_ext(&src, &mut out, &mut tmp, w, h, r_cells, true, &mut dq);    // dilate
    let mut res = vec![0f32; n];
    for i in 0..n {
        let zv = z[i];
        res[i] = if zv.is_nan() || !out[i].is_finite() { f32::NAN } else { (zv as f64 - out[i] as f64) as f32 };
    }
    res
}

/// The lag a call site hands `slopeRatio`, after `Math.max(1, Math.round(x / cell))`
/// and `slopeRatio`'s own `L || 1`.
fn lag_cells(x: f64, cell: f64) -> f64 {
    let l = js_max(1.0, js_round(x / cell));
    if l.is_nan() || l == 0.0 { 1.0 } else { l }
}

/// `slopeRatio`: rise over run at node `(i, j)`, measured over a lag of `l`
/// cells, NoData ends replaced by the centre (and the run shortened with it).
fn slope_ratio(z: &[f32], w: usize, h: usize, cell: f64, i: usize, j: usize, l: f64) -> f64 {
    let zc = z[j * w + i] as f64;
    if zc.is_nan() { return f64::NAN; }
    let mut il = (i as f64 - l).max(0.0) as usize;
    let mut ir = (i as f64 + l).min(w as f64 - 1.0) as usize;
    let mut jd = (j as f64 - l).max(0.0) as usize;
    let mut ju = (j as f64 + l).min(h as f64 - 1.0) as usize;
    let mut zl = z[j * w + il] as f64;
    let mut zr = z[j * w + ir] as f64;
    let mut zd = z[jd * w + i] as f64;
    let mut zu = z[ju * w + i] as f64;
    if zl.is_nan() { zl = zc; il = i; }
    if zr.is_nan() { zr = zc; ir = i; }
    if zd.is_nan() { zd = zc; jd = j; }
    if zu.is_nan() { zu = zc; ju = j; }
    let dx = (ir as f64 - il as f64) * cell;
    let dy = (ju as f64 - jd as f64) * cell;
    hypot(if dx > 0.0 { (zr - zl) / dx } else { 0.0 }, if dy > 0.0 { (zu - zd) / dy } else { 0.0 })
}

fn flat_of(pts: &[[f64; 2]]) -> Vec<f64> {
    let mut f = Vec::with_capacity(pts.len() * 2);
    for p in pts { f.push(p[0]); f.push(p[1]); }
    f
}

// ------------------------------------------------------------- pile wand ---

/// The `wand` job (`mode: "wand"` for [`pile_wand`], `"preview"` for
/// [`pile_wand_preview`]).
#[derive(Clone, Debug)]
pub struct WandJob<'a> {
    pub grid: &'a Grid,
    /// The opening's disc radius, feet (no default in the JavaScript; NaN
    /// behaves as its `undefined` does — no disc at all).
    pub r: f64,
    /// The residual threshold, feet.
    pub thresh: f64,
    /// The click (`cx`, `cy`); unused by the preview.
    pub cx: f64,
    pub cy: f64,
    /// Pre-smooth box half-width in feet (`smooth == null ? 18`).
    pub smooth: Option<f64>,
    /// The memo's rim slope cutoff (`slopeCut == null ? 0.30 : (> 0 ? it : Infinity)`;
    /// the steep share of the boundary uses `slopeCut || 0.30`).
    pub slope_cut: Option<f64>,
    /// The slope's lag in feet (`slopeLag == null ? 3`).
    pub slope_lag: Option<f64>,
    /// The ring's simplification (`tol || 1.0`).
    pub tol: Option<f64>,
    /// The preview's alpha (`alpha == null ? 165`) and colour ramp.
    pub alpha: Option<f64>,
    pub ramp: &'a [[f64; 3]],
}

impl<'a> WandJob<'a> {
    /// A job with every optional parameter absent.
    pub fn new(grid: &'a Grid, r: f64, thresh: f64, cx: f64, cy: f64) -> WandJob<'a> {
        WandJob { grid, r, thresh, cx, cy, smooth: None, slope_cut: None, slope_lag: None, tol: None, alpha: None, ramp: &[] }
    }
}

/// The `wand` result.
#[derive(Clone, Debug, PartialEq)]
pub struct WandResult {
    /// The ring, `[x0, y0, x1, y1, ...]`.
    pub coords: Vec<f64>,
    /// `nPts`.
    pub n_pts: usize,
    pub area: f64,
    pub cells: usize,
    /// `cellArea`.
    pub cell_area: f64,
    /// The peak residual inside the region (f32 widened).
    pub peak: f64,
    /// The number of rings the region traced.
    pub rings: usize,
    /// `steepPct`: of the ring's vertices on ground with a slope, the share steeper than the cutoff.
    pub steep_pct: f64,
    /// `touchedEdge`.
    pub touched_edge: bool,
    pub closed: bool,
}

/// The `wand` preview: an RGBA wash of the residual, row 0 = north.
#[derive(Clone, Debug, PartialEq)]
pub struct WandPreview {
    pub rgba: Vec<u8>,
    /// `W`, `H`.
    pub w: usize,
    pub h: usize,
    pub bx0: f64,
    pub by0: f64,
    pub bx1: f64,
    pub by1: f64,
}

/// The residual the wand delineates on, and the ground it measured slope on.
fn wand_surfaces(job: &WandJob) -> (Vec<f32>, Option<Vec<f32>>) {
    let g = job.grid;
    let zf = smoothed(&g.z, g.sw, g.sh, or_null(job.smooth, 18.0), g.cell);
    let res = top_hat_residual(zf.as_deref().unwrap_or(&g.z), g.sw, g.sh, js_max(1.0, job.r / g.cell));
    (res, zf)
}

/// `pileWand` in `mode: "preview"`: solid above the threshold, ghosted below.
pub fn pile_wand_preview(job: &WandJob) -> WandPreview {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let (res, _) = wand_surfaces(job);
    let thresh = job.thresh;
    let alpha = or_null(job.alpha, 165.0);
    let mut px = vec![0u8; w * h * 4];
    for j in 0..h {
        let out_row = h - 1 - j;
        for i in 0..w {
            let v = res[j * w + i] as f64;
            let k4 = (out_row * w + i) * 4;
            if v.is_nan() || v <= 0.08 { px[k4 + 3] = 0; continue; }
            let t = clamp(v / js_max(0.5, thresh * 4.0), 0.0, 1.0);
            let rgb = lerp_ramp(job.ramp, t);
            px[k4] = u8_clamp(rgb[0]); px[k4 + 1] = u8_clamp(rgb[1]); px[k4 + 2] = u8_clamp(rgb[2]);
            px[k4 + 3] = u8_clamp(if v > thresh { alpha } else { js_round(alpha * 0.30) });
        }
    }
    WandPreview { rgba: px, w, h, bx0: x0 - cell / 2.0, by0: y0 - cell / 2.0,
                  bx1: x0 + (w as f64 - 0.5) * cell, by1: y0 + (h as f64 - 0.5) * cell }
}

/// `pileWand` in `mode: "wand"`: the memo's top-hat delineation from a click.
///
/// # Errors
/// The JavaScript's own words: the click outside the window, no terrain
/// under it, no mound within 12 ft, or a region that traced no ring.
pub fn pile_wand(job: &WandJob) -> Result<WandResult, String> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let n = w * h;
    let (res, zf) = wand_surfaces(job);
    let zf: &[f32] = zf.as_deref().unwrap_or(&g.z);
    let thresh = job.thresh;

    let slope_cut = match job.slope_cut { None => 0.30, Some(v) => if v > 0.0 { v } else { f64::INFINITY } };
    let slope_lag = lag_cells(or_null(job.slope_lag, 3.0), cell);
    let mut passable = vec![0u8; n];
    let mut n_steep = 0usize;
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            let r = res[k] as f64;
            if r.is_nan() || r <= thresh { continue; }
            if slope_ratio(zf, w, h, cell, i, j, slope_lag) > slope_cut { n_steep += 1; continue; }
            passable[k] = 1;
        }
    }

    let ci = js_round((job.cx - x0) / cell);
    let cj = js_round((job.cy - y0) / cell);
    if ci < 0.0 || cj < 0.0 || ci >= w as f64 || cj >= h as f64 { return Err("click is outside the terrain window".into()); }
    if ci.is_nan() || cj.is_nan() { return Err("no terrain data under the click".into()); }
    let (ci, cj) = (ci as i64, cj as i64);
    let mut start = cj as usize * w + ci as usize;
    if res[start].is_nan() { return Err("no terrain data under the click".into()); }
    if passable[start] == 0 {
        let mut best: i64 = -1;
        let mut bv = thresh;
        let rad = (12.0 / cell).ceil() as i64;
        let jlo = 0i64.max(cj - rad);
        let jhi = (h as i64 - 1).min(cj + rad);
        let ilo = 0i64.max(ci - rad);
        let ihi = (w as i64 - 1).min(ci + rad);
        let mut j = jlo;
        while j <= jhi {
            let mut i = ilo;
            while i <= ihi {
                let k = j as usize * w + i as usize;
                let vv = res[k] as f64;
                if passable[k] != 0 && vv > bv { bv = vv; best = k as i64; }
                i += 1;
            }
            j += 1;
        }
        if best < 0 {
            let rs = res[start] as f64;
            let mut msg = format!("no mound here — residual under the click is {} ft, threshold {} ft",
                                  if rs.is_nan() { "nodata".to_string() } else { fixed(rs, 2) }, fixed(thresh, 2));
            if n_steep > 0 {
                msg += &format!(" (and the ground here is steeper than the {}% rim cutoff)", fixed(slope_cut * 100.0, 0));
            }
            return Err(msg);
        }
        start = best as usize;
    }
    let mut mask = vec![0u8; n];
    let mut stack: Vec<usize> = Vec::with_capacity(1024);
    let mut cells = 0usize;
    stack.push(start); mask[start] = 1;
    while let Some(p) = stack.pop() {
        cells += 1;
        let pi = p % w;
        let pj = p / w;
        if pi > 0 && mask[p - 1] == 0 && passable[p - 1] != 0 { mask[p - 1] = 1; stack.push(p - 1); }
        if pi < w - 1 && mask[p + 1] == 0 && passable[p + 1] != 0 { mask[p + 1] = 1; stack.push(p + 1); }
        if pj > 0 && mask[p - w] == 0 && passable[p - w] != 0 { mask[p - w] = 1; stack.push(p - w); }
        if pj < h - 1 && mask[p + w] == 0 && passable[p + w] != 0 { mask[p + w] = 1; stack.push(p + w); }
    }

    let mut touched_edge = false;
    for i in 0..w { if mask[i] != 0 || mask[(h - 1) * w + i] != 0 { touched_edge = true; break; } }
    if !touched_edge {
        for j in 0..h { if mask[j * w] != 0 || mask[j * w + w - 1] != 0 { touched_edge = true; break; } }
    }

    let rings = trace_mask(&mask, w, h, cell, x0, y0, or_falsy(job.tol, 1.0));
    if rings.is_empty() { return Err("the region traced no closed boundary".into()); }
    let pick: &Ring = rings.iter().find(|r| point_in_poly(job.cx, job.cy, &r.pts)).unwrap_or(&rings[0]);

    let (mut steep, mut tot) = (0usize, 0usize);
    let cut = or_falsy(job.slope_cut, 0.30);
    for p in &pick.pts {
        let gi = js_round((p[0] - x0) / cell);
        let gj = js_round((p[1] - y0) / cell);
        if !(gi >= 1.0 && gj >= 1.0 && gi < w as f64 - 1.0 && gj < h as f64 - 1.0) {
            // the JavaScript's `gi < 1 || ... ` skip; a NaN index reads undefined and is skipped by isNaN below
            continue;
        }
        let s = slope_ratio(zf, w, h, cell, gi as usize, gj as usize, slope_lag);
        if s.is_nan() { continue; }
        tot += 1;
        if s > cut { steep += 1; }
    }
    let mut peak = 0f64;
    for i in 0..n { if mask[i] != 0 && (res[i] as f64) > peak { peak = res[i] as f64; } }

    Ok(WandResult {
        coords: flat_of(&pick.pts), n_pts: pick.pts.len(), area: pick.area, cells,
        cell_area: cells as f64 * cell * cell, peak, rings: rings.len(),
        steep_pct: if tot > 0 { 100.0 * steep as f64 / tot as f64 } else { 0.0 },
        touched_edge, closed: pick.closed,
    })
}

// -------------------------------------------------- contour-snap boundary ---

/// The `cbound` job.
#[derive(Clone, Debug)]
pub struct CboundJob<'a> {
    pub grid: &'a Grid,
    pub cx: f64,
    pub cy: f64,
    /// The contour level; `None` or NaN: the clicked ground plus `level_eps`.
    pub level: Option<f64>,
    /// `levelEps == null ? 0.25`.
    pub level_eps: Option<f64>,
    /// `smooth == null ? 3` (feet).
    pub smooth: Option<f64>,
    /// `tol || cell * 0.6`.
    pub tol: Option<f64>,
}

impl<'a> CboundJob<'a> {
    /// A job with every optional parameter absent.
    pub fn new(grid: &'a Grid, cx: f64, cy: f64) -> CboundJob<'a> {
        CboundJob { grid, cx, cy, level: None, level_eps: None, smooth: None, tol: None }
    }
}

/// The `cbound` result.
#[derive(Clone, Debug, PartialEq)]
pub struct CboundResult {
    pub coords: Vec<f64>,
    /// `nPts`.
    pub n_pts: usize,
    pub area: f64,
    pub level: f64,
    /// The clicked ground (NaN when a level was given).
    pub sampled: f64,
    /// `autoLevel`.
    pub auto_level: bool,
    /// Closed rings kept.
    pub rings: usize,
    /// `openLines`.
    pub open_lines: usize,
    /// Did a closed ring enclose the click (else the largest was taken).
    pub enclosing: bool,
}

/// `contourBoundary`: the LARGEST closed contour around the click.
///
/// # Errors
/// No terrain under the click, or a level whose contour does not close.
pub fn contour_boundary(job: &CboundJob) -> Result<CboundResult, String> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let mut level = job.level.unwrap_or(f64::NAN);
    let mut sampled = f64::NAN;
    let auto_level = job.level.is_none_or(|v| v.is_nan());
    if auto_level {
        sampled = g.at(job.cx, job.cy);
        if sampled.is_nan() { return Err("no terrain data under the click".into()); }
        level = sampled + or_null(job.level_eps, 0.25);
    }
    let zc = smoothed(&g.z, w, h, or_null(job.smooth, 3.0), cell);
    let lines = march_one(zc.as_deref().unwrap_or(&g.z), w, h, cell, x0, y0, level, cell * 0.35);
    let mut closed: Vec<(Vec<[f64; 2]>, f64)> = Vec::new();
    let mut open = 0usize;
    let tol = or_falsy(job.tol, cell * 0.6);
    for l in &lines {
        if l.len() < 4 { continue; }
        let is_closed = (l[0][0] - l[l.len() - 1][0]).abs() < 1e-6 && (l[0][1] - l[l.len() - 1][1]).abs() < 1e-6;
        if !is_closed { open += 1; continue; }
        let r = simplify_path(l, tol);
        if r.len() < 4 { continue; }
        let a = ring_area(&r);
        closed.push((r, a));
    }
    if closed.is_empty() {
        return Err(format!("the {}-ft contour does not close inside this window ({} open line{}) — try a different elevation or zoom out",
                           fixed(level, 2), open, if open == 1 { "" } else { "s" }));
    }
    closed.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(core::cmp::Ordering::Equal));
    let found = closed.iter().position(|c| point_in_poly(job.cx, job.cy, &c.0));
    let enclosing = found.is_some();
    let pick = &closed[found.unwrap_or(0)];
    Ok(CboundResult { coords: flat_of(&pick.0), n_pts: pick.0.len(), area: pick.1, level, sampled, auto_level,
                      rings: closed.len(), open_lines: open, enclosing })
}

// ------------------------------------------------------------- toe / crest ---

/// The `toecrest` job.
#[derive(Clone, Debug)]
pub struct ToeCrestJob<'a> {
    pub grid: &'a Grid,
    pub cx: f64,
    pub cy: f64,
    /// The slope ratio contoured (0.15 for 15 %).
    pub thresh: f64,
    /// `smooth == null ? 12` (feet).
    pub smooth: Option<f64>,
    /// `lag == null ? 6` (feet).
    pub lag: Option<f64>,
    /// `tol || cell * 0.8`.
    pub tol: Option<f64>,
}

/// The `toecrest` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ToeCrestResult {
    pub coords: Vec<f64>,
    /// `nPts`.
    pub n_pts: usize,
    /// Length over the simplified line.
    pub length: f64,
    /// Chains that crossed the threshold.
    pub chains: usize,
    /// `distFt`: nearest vertex of the chosen chain to the click.
    pub dist_ft: f64,
}

/// `toeCrest`: the slope-magnitude contour at `thresh` nearest the click.
///
/// # Errors
/// The slope never crosses the threshold in the window.
pub fn toe_crest(job: &ToeCrestJob) -> Result<ToeCrestResult, String> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let zs = smoothed(&g.z, w, h, or_null(job.smooth, 12.0), cell);
    let zs: &[f32] = zs.as_deref().unwrap_or(&g.z);
    let lag = lag_cells(or_null(job.lag, 6.0), cell);
    let mut sl = vec![0f32; w * h];
    for j in 0..h { for i in 0..w { sl[j * w + i] = slope_ratio(zs, w, h, cell, i, j, lag) as f32; } }
    let lines = march_one(&sl, w, h, cell, x0, y0, job.thresh, cell * 0.35);
    if lines.is_empty() {
        return Err(format!("slope never crosses {}% inside this window — try a different threshold", fixed(job.thresh * 100.0, 0)));
    }
    let mut best: Option<&Vec<[f64; 2]>> = None;
    let mut best_d = f64::INFINITY;
    let mut total = 0usize;
    for l in &lines {
        if l.len() < 3 { continue; }
        total += 1;
        let mut d = f64::INFINITY;
        for p in l {
            let dd = (p[0] - job.cx) * (p[0] - job.cx) + (p[1] - job.cy) * (p[1] - job.cy);
            if dd < d { d = dd; }
        }
        if d < best_d { best_d = d; best = Some(l); }
    }
    let best = best.ok_or_else(|| "no usable slope break near the click".to_string())?;
    let r = simplify_path(best, or_falsy(job.tol, cell * 0.8));
    let mut len = 0f64;
    for q in 0..r.len().saturating_sub(1) { len += hypot(r[q + 1][0] - r[q][0], r[q + 1][1] - r[q][1]); }
    Ok(ToeCrestResult { coords: flat_of(&r), n_pts: r.len(), length: len, chains: total, dist_ft: best_d.sqrt() })
}

// ---------------------------------------------------------- canopy stands ---

/// The `stands` job, over the canopy height model.
#[derive(Clone, Debug)]
pub struct StandsJob<'a> {
    pub grid: &'a Grid,
    /// The polygon, flat `[x0, y0, x1, y1, ...]`; used when it has at least
    /// three vertices (six numbers).
    pub poly: Option<&'a [f64]>,
    /// Canopy at or above this height (NaN: every value, as `undefined` compares).
    pub thresh: f64,
    /// Stands under this area are dropped (NaN: none are).
    pub min_area: f64,
    /// The binary close's disc radius in CELLS (`closeR == null ? 1`; `<= 0` none).
    pub close_r: Option<f64>,
    /// `tol || cell * 0.9`.
    pub tol: Option<f64>,
}

/// One stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub coords: Vec<f64>,
    /// `nPts`.
    pub n_pts: usize,
    /// `ringArea`.
    pub ring_area: f64,
    /// `cellArea`.
    pub cell_area: f64,
    /// `meanH`, `maxH`.
    pub mean_h: f64,
    pub max_h: f64,
}

/// The `stands` result.
#[derive(Clone, Debug, PartialEq)]
pub struct StandsResult {
    /// Largest first.
    pub stands: Vec<Stand>,
    pub dropped: usize,
    /// Every component labelled, kept or not.
    pub components: usize,
    /// `totalArea`.
    pub total_area: f64,
    pub thresh: f64,
}

/// `canopyStands`: canopy at or above a height, closed, split into
/// 4-connected stands, filtered by area and each traced.
pub fn canopy_stands(job: &StandsJob) -> StandsResult {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let (x0, y0) = g.origin();
    let n = w * h;
    let pts: Option<Vec<[f64; 2]>> = match job.poly {
        Some(p) if p.len() >= 6 => Some((0..p.len()).step_by(2).map(|i| [p[i], p.get(i + 1).copied().unwrap_or(f64::NAN)]).collect()),
        _ => None,
    };
    let mut mask = vec![0u8; n];
    for j in 0..h {
        let yy = y0 + j as f64 * cell;
        for i in 0..w {
            let v = g.z[j * w + i] as f64;
            if v.is_nan() || v < job.thresh { continue; }
            if let Some(p) = &pts { if !point_in_poly(x0 + i as f64 * cell, yy, p) { continue; } }
            mask[j * w + i] = 1;
        }
    }

    let cr = or_null(job.close_r, 1.0);
    if cr > 0.0 {
        let mut f: Vec<f32> = mask.iter().map(|&m| m as f32).collect();
        let mut o1 = vec![0f32; n];
        let mut t1 = vec![0f32; n];
        let mut dq = vec![0usize; w.max(h) + 4];
        disc_ext(&f, &mut o1, &mut t1, w, h, cr, true, &mut dq);
        disc_ext(&o1, &mut f, &mut t1, w, h, cr, false, &mut dq);
        for i in 0..n { mask[i] = if f[i] > 0.5 { 1 } else { 0 }; }
        for i in 0..n { if g.z[i].is_nan() { mask[i] = 0; } }
    }

    struct Comp { lab: i32, cnt: usize, i0: usize, i1: usize, j0: usize, j1: usize }
    let mut lab = vec![0i32; n];
    let mut stack: Vec<usize> = Vec::with_capacity(1024);
    let mut n_lab = 0i32;
    let mut keep: Vec<Comp> = Vec::new();
    let mut dropped = 0usize;
    let cell_a = cell * cell;
    for s in 0..n {
        if mask[s] == 0 || lab[s] != 0 { continue; }
        n_lab += 1;
        let mut cnt = 0usize;
        let (mut i0, mut i1, mut j0, mut j1) = (w as i64, -1i64, h as i64, -1i64);
        stack.push(s); lab[s] = n_lab;
        while let Some(p) = stack.pop() {
            cnt += 1;
            let pi = p % w;
            let pj = p / w;
            let (pi_, pj_) = (pi as i64, pj as i64);
            if pi_ < i0 { i0 = pi_; }
            if pi_ > i1 { i1 = pi_; }
            if pj_ < j0 { j0 = pj_; }
            if pj_ > j1 { j1 = pj_; }
            if pi > 0 && mask[p - 1] != 0 && lab[p - 1] == 0 { lab[p - 1] = n_lab; stack.push(p - 1); }
            if pi < w - 1 && mask[p + 1] != 0 && lab[p + 1] == 0 { lab[p + 1] = n_lab; stack.push(p + 1); }
            if pj > 0 && mask[p - w] != 0 && lab[p - w] == 0 { lab[p - w] = n_lab; stack.push(p - w); }
            if pj < h - 1 && mask[p + w] != 0 && lab[p + w] == 0 { lab[p + w] = n_lab; stack.push(p + w); }
        }
        if (cnt as f64) * cell_a < job.min_area { dropped += 1; continue; }
        keep.push(Comp { lab: n_lab, cnt, i0: i0 as usize, i1: i1 as usize, j0: j0 as usize, j1: j1 as usize });
    }

    keep.sort_by(|a, b| b.cnt.cmp(&a.cnt));
    let tol = or_falsy(job.tol, cell * 0.9);
    let mut out: Vec<Stand> = Vec::new();
    let mut tot_cells = 0usize;
    for c in &keep {
        let bi0 = c.i0.saturating_sub(2);
        let bi1 = (w - 1).min(c.i1 + 2);
        let bj0 = c.j0.saturating_sub(2);
        let bj1 = (h - 1).min(c.j1 + 2);
        let (bw, bh) = (bi1 - bi0 + 1, bj1 - bj0 + 1);
        let mut sub = vec![0u8; bw * bh];
        let (mut hsum, mut hn, mut hmax) = (0f64, 0usize, 0f64);
        for j in 0..bh {
            for i in 0..bw {
                let src = (bj0 + j) * w + (bi0 + i);
                if lab[src] == c.lab {
                    sub[j * bw + i] = 1;
                    let hv = g.z[src] as f64;
                    if !hv.is_nan() { hsum += hv; hn += 1; if hv > hmax { hmax = hv; } }
                }
            }
        }
        let rings = trace_mask(&sub, bw, bh, cell, x0 + bi0 as f64 * cell, y0 + bj0 as f64 * cell, tol);
        if rings.is_empty() { continue; }
        let r = &rings[0];
        tot_cells += c.cnt;
        out.push(Stand { coords: flat_of(&r.pts), n_pts: r.pts.len(), ring_area: r.area,
                         cell_area: c.cnt as f64 * cell_a, mean_h: if hn > 0 { hsum / hn as f64 } else { 0.0 }, max_h: hmax });
    }
    StandsResult { stands: out, dropped, components: n_lab as usize, total_area: tot_cells as f64 * cell_a, thresh: job.thresh }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uint8_clamped_rounds_half_to_even() {
        assert_eq!(u8_clamp(0.5), 0);
        assert_eq!(u8_clamp(1.5), 2);
        assert_eq!(u8_clamp(2.5), 2);
        assert_eq!(u8_clamp(49.5), 50);
        assert_eq!(u8_clamp(-3.0), 0);
        assert_eq!(u8_clamp(300.0), 255);
        assert_eq!(u8_clamp(f64::NAN), 0);
    }

    #[test]
    fn to_fixed_strings() {
        assert_eq!(fixed(1336.834, 2), "1336.83");
        assert_eq!(fixed(30.000000000000004, 0), "30");
        assert_eq!(fixed(-0.001, 2), "-0.00");
        assert_eq!(fixed(f64::INFINITY, 0), "Infinity");
        assert_eq!(fixed(1.005, 2), "1.00");
    }
}
