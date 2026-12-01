//! `catchment` — the ground that drains to a point (docs/V10_WATER_SPEC.md §2
//! "Catchment"): every cell whose D8 path over the FILLED dem reaches the drop
//! cell. On `F` rather than `z`, so a path is never lost in a puddle — the
//! same reason the raindrop ponds instead of stopping.
//!
//! The filled DEM is [`crate::fill::fill`] with no sinks (the JavaScript calls
//! `fillDem` with no conduits), the outline is [`crate::geom::mask_rings`] at
//! half a cell. What is here is the kernel's own two passes, in the
//! JavaScript's order:
//!
//! * the descent pointer of every surveyed cell: the neighbour of steepest
//!   drop in `F` per unit distance, strictly more than `1e-9`, the FIRST of
//!   equal drops in `W_DI`/`W_DJ` order, never a NoData neighbour;
//! * a depth-first walk UP the pointers from the drop cell, with an explicit
//!   stack (the visiting order decides nothing but the bounding box, which is
//!   order-free).

use crate::fill::fill;
use crate::geom::mask_rings;
use crate::{js_round, Grid, W_DD, W_DI, W_DJ};

/// The `catchment` job: `{ grid, x, y }`.
#[derive(Clone, Copy, Debug)]
pub struct CatchmentJob<'a> {
    pub grid: &'a Grid,
    pub x: f64,
    pub y: f64,
}

/// A refusal; the JavaScript throws with these words ([`CatchmentError::message`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatchmentError {
    /// "the point is outside the terrain window"
    Outside,
    /// "no surveyed terrain under that point"
    NoTerrain,
}

impl CatchmentError {
    /// The JavaScript's own words.
    pub fn message(self) -> &'static str {
        match self {
            CatchmentError::Outside => "the point is outside the terrain window",
            CatchmentError::NoTerrain => "no surveyed terrain under that point",
        }
    }
}

impl core::fmt::Display for CatchmentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { f.write_str(self.message()) }
}

/// The `catchment` result.
#[derive(Clone, Debug, PartialEq)]
pub struct CatchmentResult {
    /// `area_ft2`: `cells * cell * cell`.
    pub area_ft2: f64,
    pub cells: u32,
    /// The outline(s) of the mask, largest first, simplified at half a cell.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// `touchesEdge`: a cell of the catchment is on the window's border, so
    /// the true catchment may run on beyond it.
    pub touches_edge: bool,
    pub cell: f64,
    /// The catchment as a `sw * sh` 0/1 mask (the JavaScript's `seen`, which
    /// it does not return; kept for the caller).
    pub mask: Vec<u8>,
}

/// `catchment(job)`.
pub fn catchment(job: &CatchmentJob<'_>) -> Result<CatchmentResult, CatchmentError> {
    let g = job.grid;
    let (w, h, cell) = (g.sw, g.sh, g.cell);
    let z = &g.z;
    let n = w * h;
    let (x0, y0) = g.origin();
    let (f, _) = fill(z, w, h, &[], false);

    let mut down = vec![-1i32; n];
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if z[k].is_nan() { continue; }
            let mut best = -1i32;
            let mut bd = 1e-9f64;
            for t in 0..8 {
                let ni = i as i64 + W_DI[t] as i64;
                let nj = j as i64 + W_DJ[t] as i64;
                if ni < 0 || nj < 0 || ni >= w as i64 || nj >= h as i64 { continue; }
                let vi = nj as usize * w + ni as usize;
                if z[vi].is_nan() { continue; }
                let d = (f[k] as f64 - f[vi] as f64) / W_DD[t];
                if d > bd { bd = d; best = vi as i32; }
            }
            down[k] = best;
        }
    }

    let si = js_round((job.x - x0) / cell);
    let sj = js_round((job.y - y0) / cell);
    if si < 0.0 || sj < 0.0 || si >= w as f64 || sj >= h as f64 { return Err(CatchmentError::Outside); }
    // a NaN index passes the test above in the JavaScript too, and then reads
    // `z[NaN]`, which is undefined: "no surveyed terrain"
    if si.is_nan() || sj.is_nan() { return Err(CatchmentError::NoTerrain); }
    let start = sj as usize * w + si as usize;
    if z[start].is_nan() { return Err(CatchmentError::NoTerrain); }

    let mut seen = vec![0u8; n];
    let mut stack: Vec<usize> = Vec::with_capacity(1024);
    let mut cells = 0u32;
    let mut edge = false;
    let mut bb: [i32; 4] = [w as i32, h as i32, -1, -1];
    seen[start] = 1;
    stack.push(start);
    while let Some(c) = stack.pop() {
        cells += 1;
        let i = c % w;
        let j = c / w;
        if i == 0 || j == 0 || i == w - 1 || j == h - 1 { edge = true; }
        let (ii, jj) = (i as i32, j as i32);
        if ii < bb[0] { bb[0] = ii; }
        if jj < bb[1] { bb[1] = jj; }
        if ii > bb[2] { bb[2] = ii; }
        if jj > bb[3] { bb[3] = jj; }
        for t in 0..8 {
            let ni = i as i64 + W_DI[t] as i64;
            let nj = j as i64 + W_DJ[t] as i64;
            if ni < 0 || nj < 0 || ni >= w as i64 || nj >= h as i64 { continue; }
            let vi = nj as usize * w + ni as usize;
            if seen[vi] != 0 || down[vi] != c as i32 { continue; }
            seen[vi] = 1;
            stack.push(vi);
        }
    }
    let rings = mask_rings(&seen, w, h, cell, x0, y0, bb, 0.5 * cell);
    Ok(CatchmentResult { area_ft2: cells as f64 * cell * cell, cells, rings, touches_edge: edge, cell, mask: seen })
}
