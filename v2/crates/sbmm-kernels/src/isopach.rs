//! The isopach: a design surface less the ground under it (js/compute.js
//! `isopachGrid`, `isoTol`, `isoEdge`, `groundCell`).
//!
//! Positive is FILL (the design stands above the ground), negative is CUT.
//! Three things in it are rulings of the current app and are kept to the
//! letter:
//!
//! * **Two resolutions.** The volumes are summed at the design's own cell, up
//!   to a cap (`max_int_cells`): they are the number someone digs from. The
//!   picture is sampled coarser, to a display budget (`max_cells`), every
//!   `step`-th cell of the sum.
//! * **A tolerance that knows what was compared.** Two rasters of different
//!   resolution differ by the detail the coarser cannot hold, and that is not
//!   volume. A difference is taken as none when it is within the two rasters'
//!   own steps, plus — only where the ground's grid is coarser than the
//!   design's — twice the ground's slope times the difference of the cells.
//!   Where the ground is as fine as the design the allowance is the steps
//!   alone, so it cannot eat a real excavation.
//! * **The design's own edge is left out.** A cell whose 3 x 3 neighbourhood
//!   touches NoData is on the raster's boundary, where its interpolation had
//!   nothing on one side: counted (`n_edge`), not compared.

use crate::{elev_of, point_in_poly, Grid};

/// A design surface as it is compared: `z[j * nx + i]` at `(x0 + i * cell,
/// y0 + j * cell)`, the south row first, NaN where it has no value.
#[derive(Clone, Copy, Debug)]
pub struct DesignRaster<'a> {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub z: &'a [f32],
}

/// The `isopach` job.
#[derive(Clone, Debug)]
pub struct IsopachJob<'a> {
    pub dgrid: DesignRaster<'a>,
    /// The ground: the survey's grids, finest first.
    pub grids: &'a [Grid],
    /// Compared only inside this ring, when there is one.
    pub poly: Option<&'a [[f64; 2]]>,
    /// The two rasters' height steps (`zstepDesign`, `zstepGround`).
    pub zstep_design: f64,
    pub zstep_ground: f64,
    /// Cells summed at most (`maxIntCells`, 8,000,000) and drawn at most (`maxCells`, 700,000).
    pub max_int_cells: f64,
    pub max_cells: f64,
}

impl<'a> IsopachJob<'a> {
    /// A job with the JavaScript's own budgets.
    pub fn new(dgrid: DesignRaster<'a>, grids: &'a [Grid], zstep_design: f64, zstep_ground: f64) -> IsopachJob<'a> {
        IsopachJob { dgrid, grids, poly: None, zstep_design, zstep_ground, max_int_cells: 8_000_000.0, max_cells: 700_000.0 }
    }
}

/// The `isopach` result.
#[derive(Clone, Debug, PartialEq)]
pub struct IsopachResult {
    /// The picture: design less ground at every `step`-th cell, the south row
    /// first; NaN where nothing was compared and where the difference is
    /// within the tolerance (no change is not drawn).
    pub dz: Vec<f32>,
    pub nx: usize,
    pub ny: usize,
    /// The picture's cell, and the design's south-west node.
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
    pub step: usize,
    /// The cell the volumes were summed at (`intCell`).
    pub int_cell: f64,
    pub cut_ft3: f64,
    pub fill_ft3: f64,
    /// Cells compared; of them changed; and cells left out at the design's own edge.
    pub n: usize,
    pub n_changed: usize,
    pub n_edge: usize,
    /// The box of the cells that changed (`changedBox`).
    pub changed_box: Option<[f64; 4]>,
    /// The deepest cut (at most 0) and the deepest fill (at least 0).
    pub lo: f64,
    pub hi: f64,
}

/// `groundCell`: the cell of the finest grid that has ground at a point (the
/// coarsest's, when none has).
fn ground_cell(grids: &[Grid], x: f64, y: f64) -> f64 {
    for g in grids {
        if !g.inside(x, y) {
            continue;
        }
        if !g.at(x, y).is_nan() {
            return g.cell;
        }
    }
    grids.last().map_or(1.0, |g| g.cell)
}

/// `isoTol`: the difference that is not a difference, at a point.
fn iso_tol(job: &IsopachJob, x: f64, y: f64, dcell: f64) -> f64 {
    iso_tol_at(job.grids, job.zstep_design, job.zstep_ground, x, y, dcell)
}

/// `isoTol` over any ground stack and pair of steps (the cross-sections' end
/// areas use the same tolerance).
pub(crate) fn iso_tol_at(grids: &[Grid], zstep_design: f64, zstep_ground: f64, x: f64, y: f64, dcell: f64) -> f64 {
    let q = zstep_design + zstep_ground;
    let gc = ground_cell(grids, x, y);
    if !(gc > dcell) {
        return q;
    }
    let (e, w, n, s) = (elev_of(grids, x + gc, y), elev_of(grids, x - gc, y), elev_of(grids, x, y + gc), elev_of(grids, x, y - gc));
    if e.is_nan() || w.is_nan() || n.is_nan() || s.is_nan() {
        return q;
    }
    let (gx, gy) = ((e - w) / (2.0 * gc), (n - s) / (2.0 * gc));
    q + 2.0 * (gx * gx + gy * gy).sqrt() * (gc - dcell)
}

/// `isoEdge`: a node of the 3 x 3 neighbourhood (at the summing stride) holds
/// nothing, or the neighbourhood runs off the raster.
fn iso_edge(d: &DesignRaster, ii: usize, jj: usize, s: usize) -> bool {
    if ii < s || jj < s || ii + s >= d.nx || jj + s >= d.ny {
        return true;
    }
    for dj in [jj - s, jj, jj + s] {
        for di in [ii - s, ii, ii + s] {
            if d.z[dj * d.nx + di].is_nan() {
                return true;
            }
        }
    }
    false
}

/// `isopachGrid`.
pub fn isopach(job: &IsopachJob) -> IsopachResult {
    isopach_where(job, &|_, _| true)
}

/// The same, only over the places `within` says are asked about (a corridor
/// along a line, which is no one ring).
pub fn isopach_where(job: &IsopachJob, within: &dyn Fn(f64, f64) -> bool) -> IsopachResult {
    let d = &job.dgrid;
    let (nx, ny, cell, x0, y0) = (d.nx, d.ny, d.cell, d.x0, d.y0);
    let mut i_step = 1usize;
    while (nx as f64 / i_step as f64) * (ny as f64 / i_step as f64) > job.max_int_cells {
        i_step *= 2;
    }
    let mut step = i_step;
    while (nx as f64 / step as f64) * (ny as f64 / step as f64) > job.max_cells {
        step *= 2;
    }
    let (ox, oy) = ((nx / step).max(1), (ny / step).max(1));
    let (ocell, icell) = (cell * step as f64, cell * i_step as f64);
    let mut dz = vec![f32::NAN; ox * oy];
    let (mut cut, mut fill) = (0.0f64, 0.0f64);
    let (mut n, mut n_changed, mut n_edge) = (0usize, 0usize, 0usize);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let cell_a = icell * icell;
    let every = step / i_step;
    let (mut cx0, mut cy0, mut cx1, mut cy1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let (rows, cols) = (ny / i_step, nx / i_step);
    for jr in 0..rows {
        let jj = jr * i_step;
        let y = y0 + jj as f64 * cell;
        let dj = (jr % every == 0).then_some(jr / every);
        for ir in 0..cols {
            let ii = ir * i_step;
            let zd = d.z[jj * nx + ii];
            if zd.is_nan() {
                continue;
            }
            if iso_edge(d, ii, jj, i_step) {
                n_edge += 1;
                continue;
            }
            let x = x0 + ii as f64 * cell;
            if !within(x, y) || job.poly.is_some_and(|p| !p.is_empty() && !point_in_poly(x, y, p)) {
                continue;
            }
            let zg = elev_of(job.grids, x, y);
            if zg.is_nan() {
                continue;
            }
            let mut v = zd as f64 - zg;
            n += 1;
            if v.abs() <= iso_tol(job, x, y, cell) {
                v = 0.0;
            }
            if v != 0.0 {
                n_changed += 1;
                cx0 = cx0.min(x);
                cx1 = cx1.max(x);
                cy0 = cy0.min(y);
                cy1 = cy1.max(y);
                if v > 0.0 {
                    fill += v * cell_a;
                } else {
                    cut += -v * cell_a;
                }
                lo = lo.min(v);
                hi = hi.max(v);
            }
            if let Some(dj) = dj.filter(|dj| ir % every == 0 && *dj < oy) {
                let di = ir / every;
                if di < ox {
                    dz[dj * ox + di] = if v == 0.0 { f32::NAN } else { v as f32 };
                }
            }
        }
    }
    let changed = n_changed > 0;
    IsopachResult {
        dz, nx: ox, ny: oy, cell: ocell, x0, y0, step, int_cell: icell,
        cut_ft3: cut, fill_ft3: fill, n, n_changed, n_edge,
        changed_box: changed.then_some([cx0, cy0, cx1, cy1]),
        lo: if changed { lo.min(0.0) } else { 0.0 },
        hi: if changed { hi.max(0.0) } else { 0.0 },
    }
}
