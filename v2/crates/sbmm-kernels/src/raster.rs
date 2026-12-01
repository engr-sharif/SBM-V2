//! The analysis rasters as colours — `demRasterRGBA` (`runJob` kind
//! `"raster"`), with the helpers it calls: `slopeAspect`, `lerpRamp` and
//! `hsl2rgb`.
//!
//! The raster covers the WINDOW the grid spec ships (`i0/j0/sw/sh`), sampled
//! every `stride` nodes; rows are written NORTH-first (canvas order), four
//! bytes a pixel. A pixel the kernel has no colour for keeps red, green and
//! blue at 0 and gets alpha 0.
//!
//! Every byte goes through [`clamped`], which is what a store into a
//! `Uint8ClampedArray` does: NaN is 0, the value is clamped to 0..255 and a
//! fraction is rounded half to EVEN. The ramp colours are rounded with
//! `Math.round` (half up) before the store, as the JavaScript does, so the
//! clamped rounding only ever sees an alpha or a `nanColor` that is not a
//! whole number.

use crate::geom::{hypot, js_atan, js_atan2};
use crate::tem::{js_max, js_min};
use crate::{js_round, Grid};
use std::f64::consts::PI;

/// The four analysis rasters (`job.kind`). The JavaScript treats any kind it
/// does not name as the canopy height model, which is `Canopy` here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterKind {
    /// slope in degrees through the ramp over 0..45.
    Slope,
    /// aspect as a hue (grey where the slope is under half a degree).
    Aspect,
    /// the elevation tint: `(z - zlo) / (zhi - zlo)` through the ramp.
    Hypso,
    /// canopy height through the ramp over 0..100 ft; 2 ft or less is clear.
    Canopy,
}

/// A raster job (`{ grid, stride, alpha, kind, ramp, zlo, zhi, nanColor }`).
#[derive(Clone, Debug)]
pub struct RasterJob {
    /// `job.stride || 1`: 0 means 1.
    pub stride: usize,
    /// The alpha byte of a coloured pixel (stored clamped; NaN, the
    /// JavaScript's `undefined`, stores 0).
    pub alpha: f64,
    pub kind: RasterKind,
    /// The colour ramp's stops (`[[r,g,b], …]`); unused by `Aspect`.
    pub ramp: Vec<[f64; 3]>,
    /// The hypso domain; NaN stands for an absent value.
    pub zlo: f64,
    pub zhi: f64,
    /// `nanColor`: the colour of a NoData node for `Slope` and `Hypso`, or
    /// `None` (transparent).
    pub nan_color: Option<[f64; 3]>,
}

/// The result (`{ rgba, W, H }`).
#[derive(Clone, Debug, PartialEq)]
pub struct RasterResult {
    /// `W * H * 4` bytes, row 0 = north.
    pub rgba: Vec<u8>,
    /// `W`.
    pub w: usize,
    /// `H`.
    pub h: usize,
}

/// The JavaScript would throw a `TypeError` reading a ramp stop that does
/// not exist (a ramp of fewer than two stops, or a NaN position on it, met at
/// a pixel that needs it). Raised at the first such pixel, as the JavaScript
/// raises it.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterError(pub String);

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for RasterError {}

/// A store into a `Uint8ClampedArray` (ToUint8Clamp): NaN is 0, clamped to
/// 0..255, a fraction rounded half to even.
#[inline]
pub fn clamped(v: f64) -> u8 {
    if v.is_nan() || v <= 0.0 { return 0; }
    if v >= 255.0 { return 255; }
    v.round_ties_even() as u8
}

/// `clamp(v, a, b)`: NaN passes through.
#[inline]
fn clamp(v: f64, a: f64, b: f64) -> f64 { if v < a { a } else if v > b { b } else { v } }

/// `lerpRamp(stops, t)`: `None` where the JavaScript would read a stop that
/// is not there (fewer than two stops, or `t` NaN).
pub fn lerp_ramp(stops: &[[f64; 3]], t: f64) -> Option<[f64; 3]> {
    let t = clamp(t, 0.0, 1.0);
    let n = stops.len() as f64 - 1.0;
    let f = t * n;
    let i = js_min(n - 1.0, f.floor());
    if i.is_nan() || i < 0.0 { return None; }
    let u = f - i;
    let iu = i as usize;
    let (a, b) = (stops.get(iu)?, stops.get(iu + 1)?);
    Some([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u])
}

/// `hsl2rgb(h, s, l)`, each channel already `Math.round`ed.
pub fn hsl2rgb(h: f64, s: f64, l: f64) -> [f64; 3] {
    let f = |n: f64| {
        let k = (n + h * 12.0) % 12.0;
        let m3 = js_min(js_min(k - 3.0, 9.0 - k), 1.0);
        js_round(255.0 * (l - s * js_min(l, 1.0 - l) * js_max(-1.0, m3)))
    };
    [f(0.0), f(8.0), f(4.0)]
}

/// `slopeAspect(g, i, j)` (a port of `Dem.slopeAspect`): slope in degrees
/// and aspect in degrees clockwise from grid north, at FULL-grid node
/// `(i, j)`. The neighbours are clamped to the full grid (`w`/`h`) and read
/// through `gz`, so a neighbour outside the window is NoData and the centre
/// stands in for it.
pub fn slope_aspect(g: &Grid, i: i64, j: i64) -> (f64, f64) {
    let zc = g.gz(i, j);
    if zc.is_nan() { return (f64::NAN, f64::NAN); }
    let w = g.w as i64;
    let h = g.h as i64;
    let zl = g.gz((i - 1).max(0), j);
    let zr = g.gz((i + 1).min(w - 1), j);
    let zd = g.gz(i, (j - 1).max(0));
    let zu = g.gz(i, (j + 1).min(h - 1));
    let or = |v: f64| if v.is_nan() { zc } else { v };
    let dzdx = (or(zr) - or(zl)) / (2.0 * g.cell);
    let dzdy = (or(zu) - or(zd)) / (2.0 * g.cell);
    let slope = js_atan(hypot(dzdx, dzdy)) * 180.0 / PI;
    let mut aspect = js_atan2(dzdx, dzdy) * 180.0 / PI;
    if aspect < 0.0 { aspect += 360.0; }
    (slope, aspect)
}

fn ramp_err() -> RasterError {
    RasterError("the colour ramp has no stop at this position (fewer than two stops, or a NaN value)".into())
}

/// `demRasterRGBA(job)`.
pub fn raster(g: &Grid, job: &RasterJob) -> Result<RasterResult, RasterError> {
    let s = if job.stride == 0 { 1 } else { job.stride };
    // Math.floor((sw - 1) / s) + 1, which is 0 for an empty window
    let ww = if g.sw == 0 { 0 } else { (g.sw - 1) / s + 1 };
    let hh = if g.sh == 0 { 0 } else { (g.sh - 1) / s + 1 };
    let mut px = vec![0u8; ww * hh * 4];
    let alpha = clamped(job.alpha);
    let span = js_max(1e-9, job.zhi - job.zlo);
    let rnd = |c: [f64; 3]| [js_round(c[0]), js_round(c[1]), js_round(c[2])];

    for j in 0..hh {
        let out_row = hh - 1 - j;
        let gj = (g.j0 + (g.sh - 1).min(j * s)) as i64;
        for i in 0..ww {
            let k = (out_row * ww + i) * 4;
            let gi = (g.i0 + (g.sw - 1).min(i * s)) as i64;
            let rgb: Option<[f64; 3]> = match job.kind {
                RasterKind::Slope => {
                    let sa = slope_aspect(g, gi, gj);
                    if sa.0.is_nan() { job.nan_color }
                    else { Some(rnd(lerp_ramp(&job.ramp, sa.0 / 45.0).ok_or_else(ramp_err)?)) }
                }
                RasterKind::Aspect => {
                    let sa = slope_aspect(g, gi, gj);
                    if sa.1.is_nan() || sa.0 < 0.5 { Some([110.0, 116.0, 121.0]) }
                    else { Some(hsl2rgb(sa.1 / 360.0, 0.55, 0.55)) }
                }
                RasterKind::Hypso => {
                    let z = g.gz(gi, gj);
                    if z.is_nan() { job.nan_color }
                    else { Some(rnd(lerp_ramp(&job.ramp, (z - job.zlo) / span).ok_or_else(ramp_err)?)) }
                }
                RasterKind::Canopy => {
                    let hv = g.gz(gi, gj);
                    if hv.is_nan() || hv <= 2.0 { None }
                    else { Some(rnd(lerp_ramp(&job.ramp, hv / 100.0).ok_or_else(ramp_err)?)) }
                }
            };
            match rgb {
                None => px[k + 3] = 0,
                Some(c) => {
                    px[k] = clamped(c[0]);
                    px[k + 1] = clamped(c[1]);
                    px[k + 2] = clamped(c[2]);
                    px[k + 3] = alpha;
                }
            }
        }
    }
    Ok(RasterResult { rgba: px, w: ww, h: hh })
}
