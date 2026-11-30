//! The site's terrain-analysis kernels as a plain, safe Rust library.
//!
//! These are the algorithms of `js/compute.js` (the reference) as they were
//! already ported, bit for bit, in `wasm/sbmm-kernels` (the raw C-ABI core the
//! V1 app loads). They are MOVED here, not rewritten: the same loops, the same
//! order of accumulation, the same widths (f64 where the JavaScript holds a
//! plain number, f32 where it writes into a `Float32Array`) and the same
//! tie-breaks. Nothing in this crate may "improve" an algorithm — the published
//! numbers (Pile 1's 278.4 yd³, the §9 water references) and the identity
//! against the JavaScript both depend on that.
//!
//! # The grid convention (read this once)
//!
//! A [`Grid`] is a window of a terrain raster, in the exact layout of
//! `js/dem.js` and `js/jobs.js` `gridSpec`:
//!
//! * `x0`, `y0` are the coordinates of the FULL grid's south-west NODE, in
//!   State Plane feet; node `(i, j)` of the full grid sits exactly at
//!   `(x0 + i*cell, y0 + j*cell)`. A sample IS the cell centre: the raster
//!   spans half a cell either side of it.
//! * `w`, `h` are the full grid's size in nodes; `i0`, `j0`, `sw`, `sh` are the
//!   window inside it (a whole-grid spec has `i0 = j0 = 0`, `sw = w`,
//!   `sh = h`).
//! * `z` holds the WINDOW only: `sw * sh` values, row-major, **south-up**
//!   (row 0 is the window's southern row `j0`, unlike the PNG, whose row 0 is
//!   north). `z[j*sw + i]` is full-grid node `(i0 + i, j0 + j)`.
//! * NoData is `NaN`.
//!
//! Raster kernels (`fill`, `contours`, `flowpath`, `drainage`) sweep the
//! WINDOW and position their output from the window's own south-west node,
//! `(x0 + i0*cell, y0 + j0*cell)` ([`Grid::origin`]) — never from `w`/`h`
//! (the v9.7 rule: a `g.w`-sized sweep reads NaN outside the window). The
//! volume kernel instead reads a STACK of grids through full-grid indices and
//! treats anything outside a window as NaN, exactly as `gz()`/`gridAt()` do.
//!
//! # What is here
//!
//! | module | kernel | JS reference |
//! |---|---|---|
//! | [`volume`] | perimeter-TIN / plane / fixed / design base | `volumeGrid` |
//! | [`contours`] | windowed marching squares at an interval | `contoursFromGrid` |
//! | [`fill`] | priority-flood filled DEM (+ conduit sinks, parent forest) | `fillDem` |
//! | [`flowpath`] | the raindrop, with conduits and the blocked ring | `flowpath` |
//! | [`drainage`] | the whole-grid drainage map | `drainage` |
//! | [`geom`] | ring-aware Douglas–Peucker, `marchOne`, `traceMask` | same names |
//! | [`delaunay`] | Delaunator 5 + robust `orient2d`, as bundled in d3-delaunay 6.0.4 | `vendor/d3-delaunay.min.js` |
//! | [`job`] | the host side: DEM stack, `gridSpec`, `gridsFor`, the volume job | `js/jobs.js`, `js/tools.js` |
//!
//! The Delaunay triangulation of the volume job's perimeter is the host's job
//! in V1 (d3-delaunay). It is ported here as the same algorithm, so the
//! triangle list — and therefore which triangle answers where two overlap —
//! is the one the app uses, not merely "a" Delaunay triangulation.
//!
//! No floating-point fast math, no threads, no SIMD: IEEE-754 in the same
//! order as V8, so the same sum gives the same bits.

#![forbid(unsafe_code)]

pub mod contours;
pub mod delaunay;
pub mod drainage;
pub mod fill;
pub mod flowpath;
pub mod geom;
mod heap;
pub mod job;
pub mod volume;

pub use contours::{contours, Contours};
pub use delaunay::triangulate;
pub use drainage::{drainage, DrainageJob, DrainageResult};
pub use fill::fill;
pub use flowpath::{flowpath, Conduit, FlowError, FlowJob, FlowResult};
pub use geom::simplify_path;
pub use volume::{volume, Base, DesignGrid, VolumeJob, VolumeResult};

/// The api version of `js/compute.js` these kernels implement.
pub const API_VERSION: i32 = 10;

/// The D8 neighbourhood, in `js/compute.js`'s own order (`W_DI` / `W_DJ` /
/// `W_DD`). The order is a tie-break: steepest descent keeps the FIRST
/// neighbour of equal drop.
pub(crate) const W_DI: [i32; 8] = [-1, 0, 1, -1, 1, -1, 0, 1];
pub(crate) const W_DJ: [i32; 8] = [1, 1, 1, 0, 0, -1, -1, -1];
pub(crate) const W_SQ: f64 = std::f64::consts::SQRT_2;
pub(crate) const W_DD: [f64; 8] = [W_SQ, 1.0, W_SQ, 1.0, 1.0, W_SQ, 1.0, W_SQ];

/// A terrain raster window. See the crate docs for the convention.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// Full grid's south-west node, feet.
    pub x0: f64,
    pub y0: f64,
    /// Node spacing, feet.
    pub cell: f64,
    /// Full grid size, nodes.
    pub w: usize,
    pub h: usize,
    /// The window inside the full grid.
    pub i0: usize,
    pub j0: usize,
    pub sw: usize,
    pub sh: usize,
    /// The window's values, `sw * sh`, row-major, south-up, NaN = NoData.
    pub z: Vec<f32>,
}

impl Grid {
    /// A whole-grid spec (`i0 = j0 = 0`, the window is the grid).
    ///
    /// # Panics
    /// When `z.len() != w * h`.
    pub fn whole(x0: f64, y0: f64, cell: f64, w: usize, h: usize, z: Vec<f32>) -> Grid {
        assert_eq!(z.len(), w * h, "grid values do not match its size");
        Grid { x0, y0, cell, w, h, i0: 0, j0: 0, sw: w, sh: h, z }
    }

    /// The window's own south-west node, `x0 + i0*cell`, computed the way the
    /// JavaScript computes it (one multiply, one add).
    #[inline]
    pub fn origin(&self) -> (f64, f64) {
        (self.x0 + self.i0 as f64 * self.cell, self.y0 + self.j0 as f64 * self.cell)
    }

    /// The same window re-expressed as a standalone whole grid (the harness's
    /// `subGrid`): `i0 = j0 = 0` and the full grid IS the window.
    pub fn standalone(&self) -> Grid {
        let (x0, y0) = self.origin();
        Grid { x0, y0, cell: self.cell, w: self.sw, h: self.sh, i0: 0, j0: 0,
               sw: self.sw, sh: self.sh, z: self.z.clone() }
    }

    /// `gz()`: a value by FULL-grid index, NaN outside the shipped window.
    #[inline]
    pub fn gz(&self, i: i64, j: i64) -> f64 {
        let ii = i - self.i0 as i64;
        let jj = j - self.j0 as i64;
        if ii < 0 || jj < 0 || ii >= self.sw as i64 || jj >= self.sh as i64 { return f64::NAN; }
        self.z[jj as usize * self.sw + ii as usize] as f64
    }

    /// `gridInside()`: is the point inside the FULL grid's node extent.
    #[inline]
    pub fn inside(&self, x: f64, y: f64) -> bool {
        x >= self.x0 && y >= self.y0
            && x <= self.x0 + (self.w as f64 - 1.0) * self.cell
            && y <= self.y0 + (self.h as f64 - 1.0) * self.cell
    }

    /// `gridAt()` / `Dem.at()`: bilinear, with the "first valid corner" rule
    /// where a corner is NoData; NaN outside.
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let fx = (x - self.x0) / self.cell;
        let fy = (y - self.y0) / self.cell;
        let i = fx.floor();
        let j = fy.floor();
        if i < 0.0 || j < 0.0 || i >= self.w as f64 - 1.0 || j >= self.h as f64 - 1.0 {
            return f64::NAN;
        }
        let (ii, jj) = (i as i64, j as i64);
        let a = self.gz(ii, jj);
        let b = self.gz(ii + 1, jj);
        let c = self.gz(ii, jj + 1);
        let d = self.gz(ii + 1, jj + 1);
        if a.is_nan() || b.is_nan() || c.is_nan() || d.is_nan() {
            for v in [a, b, c, d] { if !v.is_nan() { return v; } }
            return f64::NAN;
        }
        let u = fx - i;
        let v = fy - j;
        a * (1.0 - u) * (1.0 - v) + b * u * (1.0 - v) + c * (1.0 - u) * v + d * u * v
    }
}

/// `elevOf()`: the first grid of a stack (finest first) that contains the
/// point and has a value there.
pub fn elev_of(grids: &[Grid], x: f64, y: f64) -> f64 {
    for g in grids {
        if !g.inside(x, y) { continue; }
        let z = g.at(x, y);
        if !z.is_nan() { return z; }
    }
    f64::NAN
}

/// `pointInPoly()`, the half-open crossing rule to the character.
pub fn point_in_poly(x: f64, y: f64, p: &[[f64; 2]]) -> bool {
    let n = p.len();
    if n == 0 { return false; }
    let mut inn = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (p[i][0], p[i][1], p[j][0], p[j][1]);
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) { inn = !inn; }
        j = i;
    }
    inn
}

/// `Math.round`: round half UP (towards +infinity), which is not
/// `f64::round` (half away from zero) for negative halves.
#[inline]
pub fn js_round(v: f64) -> f64 { (v + 0.5).floor() }
