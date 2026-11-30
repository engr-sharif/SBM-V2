//! The host side of a job: what `js/jobs.js` and `js/tools.js` do before a
//! kernel runs, so a native caller builds a job the way the app builds it.
//!
//! * the DEM stack is a slice of whole grids, FINEST FIRST
//!   (`[dem_abp, dem_res, dem_site]` on this site — the order is a decision,
//!   and `elevOf` relies on it);
//! * [`grid_spec`] / [`grids_for`] are `gridSpec` / `gridsFor` verbatim;
//! * [`build_volume_job`] is `buildVolumeJob`: the DEM from `demForBox` over
//!   the footprint, the integration step sized from the polygon's BBOX
//!   (doubled until the bbox holds at most 400,000 cells — never sized from
//!   the area, which lets a sliver explode the loop), the perimeter sampled at
//!   that step and lifted onto the stack, and the perimeter triangulated.

use crate::delaunay::triangulate;
use crate::geom::hypot;
use crate::volume::{Base, VolumeJob};
use crate::{elev_of, js_round, Grid};

/// `SBMM.demForBox`: the first (finest) grid of the stack containing both
/// corners of the bbox `[x0, y0, x1, y1]`.
pub fn dem_for_box(stack: &[Grid], bbox: [f64; 4]) -> Option<&Grid> {
    stack.iter().find(|d| d.inside(bbox[0], bbox[1]) && d.inside(bbox[2], bbox[3]))
}

/// `SBMM.demAt`: the first grid with a value at the point.
pub fn dem_at(stack: &[Grid], x: f64, y: f64) -> Option<&Grid> {
    stack.iter().find(|d| d.inside(x, y) && !d.at(x, y).is_nan())
}

/// `SBMM.elev` (value only).
pub fn elev(stack: &[Grid], x: f64, y: f64) -> f64 { elev_of(stack, x, y) }

/// `gridSpec(dem, bbox, pad)`: the full grid's metadata plus only the window
/// the job can touch (`pad` cells around the bbox, default 2 in the app).
/// `None` when the bbox misses the grid.
///
/// `dem` may itself be a window (a host that is handed terrain a piece at a
/// time). The window indices are computed from the FULL grid's metadata
/// exactly as `js/jobs.js` computes them, and each value is read by full-grid
/// index, so when the requested window lies inside the populated one the
/// result is byte-for-byte what the whole grid gives; a node outside the
/// populated window reads NaN, as `gz()` does.
pub fn grid_spec(dem: &Grid, bbox: Option<[f64; 4]>, pad: i64) -> Option<Grid> {
    let (w, h) = (dem.w as i64, dem.h as i64);
    let (mut i0, mut j0, mut i1, mut j1) = (0i64, 0i64, w - 1, h - 1);
    if let Some(b) = bbox {
        i0 = ((b[0] - dem.x0) / dem.cell).floor() as i64 - pad;
        j0 = ((b[1] - dem.y0) / dem.cell).floor() as i64 - pad;
        i1 = ((b[2] - dem.x0) / dem.cell).ceil() as i64 + pad;
        j1 = ((b[3] - dem.y0) / dem.cell).ceil() as i64 + pad;
        if i1 < 0 || j1 < 0 || i0 > w - 1 || j0 > h - 1 { return None; }
        i0 = i0.clamp(0, w - 1); j0 = j0.clamp(0, h - 1);
        i1 = i1.clamp(0, w - 1); j1 = j1.clamp(0, h - 1);
    }
    let sw = (i1 - i0 + 1) as usize;
    let sh = (j1 - j0 + 1) as usize;
    let (i0, j0) = (i0 as usize, j0 as usize);
    let mut z = vec![0f32; sw * sh];
    for j in 0..sh {
        let (fi, fj) = (i0, j0 + j);
        let row_inside = fj >= dem.j0 && fj < dem.j0 + dem.sh && fi >= dem.i0 && fi + sw <= dem.i0 + dem.sw;
        if row_inside {
            // the whole row is populated: one copy (a whole grid always lands here)
            let src = (fj - dem.j0) * dem.sw + (fi - dem.i0);
            z[j * sw..(j + 1) * sw].copy_from_slice(&dem.z[src..src + sw]);
        } else {
            for i in 0..sw { z[j * sw + i] = dem.gz((fi + i) as i64, fj as i64) as f32; }
        }
    }
    Some(Grid { x0: dem.x0, y0: dem.y0, cell: dem.cell, w: dem.w, h: dem.h, i0, j0, sw, sh, z })
}

/// `gridsFor(bbox)`: the stack clipped to the bbox (pad 2), finest first.
pub fn grids_for(stack: &[Grid], bbox: [f64; 4]) -> Vec<Grid> {
    stack.iter().filter_map(|d| grid_spec(d, Some(bbox), 2)).collect()
}

/// `samplePerimeter(p, step)` (js/util.js): each edge cut into
/// `max(1, round(len/step))` equal pieces, the closing edge included.
pub fn sample_perimeter(p: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for i in 0..p.len() {
        let a = p[i];
        let b = p[(i + 1) % p.len()];
        let d = hypot(a[0] - b[0], a[1] - b[1]);
        let n = js_round(d / step).max(1.0) as usize;
        for k in 0..n {
            let (kf, nf) = (k as f64, n as f64);
            out.push([a[0] + (b[0] - a[0]) * kf / nf, a[1] + (b[1] - a[1]) * kf / nf]);
        }
    }
    out
}

/// Which base [`build_volume_job`] should build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaseMode { Tin, Plane, Lowest, Fixed(f64) }

/// A built volume job plus the facts the call site reports beside it.
#[derive(Clone, Debug)]
pub struct BuiltVolume {
    pub job: VolumeJob,
    pub step: f64,
    /// Cell size of the DEM the step was sized from.
    pub dem_cell: f64,
    pub n_perim: usize,
}

/// `buildVolumeJob(pts, {baseMode, perimMul})` as `test/kernels.mjs` and
/// `js/tools.js` build it. `None` when fewer than six perimeter samples have
/// ground under them (the app refuses those).
pub fn build_volume_job(stack: &[Grid], pts: &[[f64; 2]], mode: BaseMode, perim_mul: f64) -> Option<BuiltVolume> {
    if pts.is_empty() || stack.is_empty() { return None; }
    let (mut bx0, mut by0, mut bx1, mut by1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts {
        if p[0] < bx0 { bx0 = p[0]; }
        if p[0] > bx1 { bx1 = p[0]; }
        if p[1] < by0 { by0 = p[1]; }
        if p[1] > by1 { by1 = p[1]; }
    }
    let dem = dem_for_box(stack, [bx0, by0, bx1, by1]).unwrap_or(&stack[stack.len() - 1]);
    let bbox_cells = |s: f64| ((bx1 - bx0) / s) * ((by1 - by0) / s);
    let mut step = dem.cell;
    while bbox_cells(step) > 400000.0 { step *= 2.0; }

    let per: Vec<[f64; 3]> = sample_perimeter(pts, (step * perim_mul).max(1.0))
        .into_iter().map(|p| [p[0], p[1], elev(stack, p[0], p[1])])
        .filter(|p| !p[2].is_nan()).collect();
    if per.len() < 6 { return None; }

    let base = match mode {
        BaseMode::Tin => {
            let xy: Vec<[f64; 2]> = per.iter().map(|p| [p[0], p[1]]).collect();
            Base::Tin { tri: triangulate(&xy) }
        }
        BaseMode::Plane => Base::Plane,
        BaseMode::Lowest => {
            let mut m = f64::INFINITY;
            for p in &per { if p[2] < m { m = p[2]; } }
            Base::Fixed(m)
        }
        BaseMode::Fixed(z) => Base::Fixed(z),
    };
    let nx = (((bx1 - bx0) / step).floor() as usize).max(1);
    let ny = (((by1 - by0) / step).floor() as usize).max(1);
    let grids = grids_for(stack, [bx0, by0, bx1, by1]);
    let n_perim = per.len();
    Some(BuiltVolume {
        job: VolumeJob { poly: pts.to_vec(), perim: per, base, step, bx0, by0, nx, ny, grids },
        step, dem_cell: dem.cell, n_perim,
    })
}
