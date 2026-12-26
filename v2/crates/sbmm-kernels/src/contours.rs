//! `contoursFromGrid` — marching squares over a windowed grid at a level
//! interval, chained the way `marchOne` chains.
//!
//! Two v9.7 rules live in here:
//! * the sweep is sized from the WINDOW (`sw x sh`) and positioned from the
//!   window's own origin, never from `w`/`h`;
//! * a polyline shorter than a tenth of a sweep cell is a STUB (two crossings
//!   of one cell whose ends round into different chaining keys) and is
//!   dropped.
//!
//! The level walk is repeated ADDITION (`lv += interval`), as the JavaScript
//! does it, not `lv0 + k*interval`: the two differ in the last bits and the
//! levels are reported.

use crate::geom::{case_segs, frac, hypot, march_chain, simplify_path, MarchSegs};
use crate::Grid;

/// Flat contour output, the JavaScript's own shape: line `k` is at
/// `levels[k]` and owns the points `offsets[k]..offsets[k+1]` of `coords`
/// (x, y pairs).
#[derive(Clone, Debug, PartialEq)]
pub struct Contours {
    pub levels: Vec<f64>,
    pub offsets: Vec<u32>,
    pub coords: Vec<f64>,
    pub truncated: bool,
}

impl Contours {
    /// Line `k` as points.
    pub fn line(&self, k: usize) -> Vec<[f64; 2]> {
        let (a, b) = (self.offsets[k] as usize, self.offsets[k + 1] as usize);
        (a..b).map(|q| [self.coords[q * 2], self.coords[q * 2 + 1]]).collect()
    }
    /// Number of polylines.
    pub fn len(&self) -> usize { self.levels.len() }
    /// True when no polyline was produced.
    pub fn is_empty(&self) -> bool { self.levels.is_empty() }
}

/// Contours of `grid`'s window every `interval` feet, sweeping every
/// `stride`-th node, stopping (and setting `truncated`) once more than
/// `max_pts` vertices have been emitted (the app's default is 500,000).
pub fn contours(grid: &Grid, interval: f64, stride: usize, max_pts: usize) -> Contours {
    let (w, h) = (grid.sw, grid.sh);
    let s = stride.max(1);
    let z = &grid.z;
    let cell = grid.cell;
    let (x0, y0) = grid.origin();
    let stub_ft = cell * s as f64 * 0.1;

    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut k = 0usize;
    while k < z.len() {
        let v = z[k] as f64;
        if !v.is_nan() {
            if v < lo { lo = v; }
            if v > hi { hi = v; }
        }
        k += 7;
    }

    let mut levels: Vec<f64> = Vec::new();
    let mut offsets: Vec<u32> = vec![0];
    let mut coords: Vec<f64> = Vec::new();
    let mut total_pts = 0i64;
    let mut truncated = false;

    let lv0 = (lo / interval).ceil() * interval;
    let mut segs = MarchSegs::default();
    let mut lv = lv0;
    'outer: while lv <= hi {
        segs.clear();
        let mut j = 0usize;
        while j + s < h {
            let mut i = 0usize;
            while i + s < w {
                let za = z[j * w + i] as f64;
                let zb = z[j * w + i + s] as f64;
                let zc = z[(j + s) * w + i + s] as f64;
                let zd = z[(j + s) * w + i] as f64;
                if za.is_nan() || zb.is_nan() || zc.is_nan() || zd.is_nan() { i += s; continue; }
                let mut idx = 0u8;
                if za >= lv { idx |= 1; }
                if zb >= lv { idx |= 2; }
                if zc >= lv { idx |= 4; }
                if zd >= lv { idx |= 8; }
                if idx == 0 || idx == 15 { i += s; continue; }
                let x = i as f64 * cell + x0;
                let y = j as f64 * cell + y0;
                let c = s as f64 * cell;
                let bot = [x + c * frac(za, zb, lv), y];
                let right = [x + c, y + c * frac(zb, zc, lv)];
                let top = [x + c * frac(zd, zc, lv), y + c];
                let left = [x, y + c * frac(za, zd, lv)];
                case_segs(&mut segs, idx, bot, right, top, left);
                i += s;
            }
            j += s;
        }
        let lines = march_chain(&segs, 100000);
        for line in lines {
            let line = if line.len() >= 3 { simplify_path(&line, cell * s as f64 * 0.3) } else { line };
            let mut line_len = 0f64;
            for q in 1..line.len() {
                line_len += hypot(line[q][0] - line[q - 1][0], line[q][1] - line[q - 1][1]);
            }
            if line.len() >= 2 && line_len >= stub_ft {
                levels.push(lv);
                for p in &line { coords.push(p[0]); coords.push(p[1]); }
                offsets.push((coords.len() / 2) as u32);
                total_pts += line.len() as i64;
            }
            if total_pts > max_pts as i64 { truncated = true; break 'outer; }
        }
        lv += interval;
    }

    Contours { levels, offsets, coords, truncated }
}
