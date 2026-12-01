//! `volumeGrid` — the perimeter-TIN "memo" method (ABP memo Attachment E)
//! and its other bases: a best-fit plane through the perimeter, a fixed
//! elevation (also how "lowest rim" arrives: the host resolves it to the
//! perimeter's minimum), and a design raster.
//!
//! THE GOLDEN NUMBER LIVES HERE: Pile 1 (Fig 2 traced) = 278.4 yd³ fill,
//! −48.1 net. The JavaScript's order of operations is kept everywhere it could
//! matter: the row-major sweep (rows outer, columns inner) so `fill` and `cut`
//! accumulate in the same order; the triangle index's 32 x 32 shape and its
//! insertion order, so where two triangles overlap a query the SAME one
//! answers; and `pointInPoly`'s half-open crossing rule.
//!
//! The integration step, the bounding box and the perimeter samples are the
//! caller's (see [`crate::job::build_volume_job`], which mirrors
//! `js/tools.js buildVolumeJob`: the step is sized from the polygon's BBOX,
//! never its area).

use crate::{elev_of, point_in_poly, Grid};

/// A design surface as a NODE-based raster: node `(i, j)` is at
/// `(x0 + i*cell, y0 + j*cell)`, `z[j*nx + i]`, NaN = not covered.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignGrid {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub z: Vec<f32>,
}

/// What the ground is measured against.
#[derive(Clone, Debug, PartialEq)]
pub enum Base {
    /// The perimeter TIN; `tri` is the triangulation of the perimeter samples
    /// (three indices per triangle, Delaunator's order).
    Tin { tri: Vec<u32> },
    /// The least-squares plane through the perimeter samples.
    Plane,
    /// A fixed elevation (also "lowest rim", resolved by the host).
    Fixed(f64),
    /// A design raster.
    Design(DesignGrid),
}

/// One volume job, in `js/compute.js`'s own shape.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeJob {
    /// The footprint polygon (not closed: the last vertex is not repeated).
    pub poly: Vec<[f64; 2]>,
    /// Perimeter samples `(x, y, z)` with z off the DEM stack.
    pub perim: Vec<[f64; 3]>,
    pub base: Base,
    /// Integration step, ft; the sample in column `ix`, row `jy` is at
    /// `(bx0 + step/2 + ix*step, by0 + step/2 + jy*step)`.
    pub step: f64,
    pub bx0: f64,
    pub by0: f64,
    pub nx: usize,
    pub ny: usize,
    /// The DEM stack clipped to the footprint, finest first (`gridsFor`).
    pub grids: Vec<Grid>,
}

/// The integration's totals plus the per-sample height grid.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeResult {
    /// ft³ of ground above the base.
    pub fill: f64,
    /// ft³ of ground below the base (positive).
    pub cut: f64,
    /// Samples counted.
    pub n: u64,
    pub hmax: f64,
    pub hmin: f64,
    pub hsum: f64,
    pub zmin: f64,
    pub zmax: f64,
    /// ground − base per sample, `nx * ny`, NaN where not counted.
    pub h_grid: Vec<f32>,
}

#[inline]
fn clamp_i(v: f64, a: i32, b: i32) -> i32 {
    let v = v as i32;
    if v < a { a } else if v > b { b } else { v }
}

// The perimeter TIN with the same 32 x 32 uniform index the JavaScript builds.
const G: usize = 32;
struct Tin<'a> {
    // per triangle: ax ay az bx by bz cx cy cz minx miny maxx maxy
    tri: Vec<[f64; 13]>,
    cells: Vec<Vec<u32>>,
    x0: f64, y0: f64, gw: f64, gh: f64,
    perim: &'a [[f64; 3]],
}

impl<'a> Tin<'a> {
    fn new(perim: &'a [[f64; 3]], tri_idx: &[u32]) -> Tin<'a> {
        let n = tri_idx.len() / 3;
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in perim {
            if p[0] < x0 { x0 = p[0]; }
            if p[0] > x1 { x1 = p[0]; }
            if p[1] < y0 { y0 = p[1]; }
            if p[1] > y1 { y1 = p[1]; }
        }
        let gw = { let v = (x1 - x0) / G as f64; if v == 0.0 || v.is_nan() { 1.0 } else { v } };
        let gh = { let v = (y1 - y0) / G as f64; if v == 0.0 || v.is_nan() { 1.0 } else { v } };
        let mut t = Tin { tri: Vec::with_capacity(n), cells: vec![Vec::new(); G * G], x0, y0, gw, gh, perim };
        for k in 0..n {
            let a = perim[tri_idx[3 * k] as usize];
            let b = perim[tri_idx[3 * k + 1] as usize];
            let c = perim[tri_idx[3 * k + 2] as usize];
            let rec = [a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2],
                       a[0].min(b[0]).min(c[0]), a[1].min(b[1]).min(c[1]),
                       a[0].max(b[0]).max(c[0]), a[1].max(b[1]).max(c[1])];
            let i0 = clamp_i(((rec[9] - x0) / gw).floor(), 0, G as i32 - 1);
            let i1 = clamp_i(((rec[11] - x0) / gw).floor(), 0, G as i32 - 1);
            let j0 = clamp_i(((rec[10] - y0) / gh).floor(), 0, G as i32 - 1);
            let j1 = clamp_i(((rec[12] - y0) / gh).floor(), 0, G as i32 - 1);
            let id = t.tri.len() as u32;
            t.tri.push(rec);
            for j in j0..=j1 { for i in i0..=i1 { t.cells[j as usize * G + i as usize].push(id); } }
        }
        t
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        let gi = clamp_i(((x - self.x0) / self.gw).floor(), 0, G as i32 - 1);
        let gj = clamp_i(((y - self.y0) / self.gh).floor(), 0, G as i32 - 1);
        for &id in self.cells[gj as usize * G + gi as usize].iter() {
            let t = &self.tri[id as usize];
            if x < t[9] || x > t[11] || y < t[10] || y > t[12] { continue; }
            let (ax, ay, az) = (t[0], t[1], t[2]);
            let (bx, by, bz) = (t[3], t[4], t[5]);
            let (cx, cy, cz) = (t[6], t[7], t[8]);
            let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
            if d.abs() < 1e-9 { continue; }
            let w1 = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) / d;
            let w2 = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) / d;
            let w3 = 1.0 - w1 - w2;
            if w1 < -1e-6 || w2 < -1e-6 || w3 < -1e-6 { continue; }
            return w1 * az + w2 * bz + w3 * cz;
        }
        // outside the hull: the nearest perimeter sample
        let mut best = 1e30f64;
        let mut bz = f64::NAN;
        for p in self.perim {
            let dd = (p[0] - x) * (p[0] - x) + (p[1] - y) * (p[1] - y);
            if dd < best { best = dd; bz = p[2]; }
        }
        bz
    }
}

/// `planeBase`: the same normal equations in the same order.
fn plane_base(perim: &[[f64; 3]]) -> (f64, f64, f64, f64, f64) {
    let n = perim.len() as f64;
    let (x0, y0) = (perim[0][0], perim[0][1]);
    let (mut sx, mut sy, mut sz) = (0f64, 0f64, 0f64);
    let (mut sxx, mut sxy, mut syy) = (0f64, 0f64, 0f64);
    let (mut sxz, mut syz) = (0f64, 0f64);
    for p in perim {
        let x = p[0] - x0;
        let y = p[1] - y0;
        let z = p[2];
        sx += x; sy += y; sz += z;
        sxx += x * x; sxy += x * y; syy += y * y;
        sxz += x * z; syz += y * z;
    }
    let mut det = sxx * (syy * n - sy * sy) - sxy * (sxy * n - sx * sy) + sx * (sxy * sy - syy * sx);
    if det == 0.0 { det = 1e-9; }
    let a = (sxz * (syy * n - sy * sy) - sxy * (syz * n - sy * sz) + sx * (syz * sy - syy * sz)) / det;
    let b = (sxx * (syz * n - sy * sz) - sxz * (sxy * n - sx * sy) + sx * (sxy * sz - syz * sx)) / det;
    let c = (sxx * (syy * sz - sy * syz) - sxy * (sxy * sz - sx * syz) + sxz * (sxy * sy - syy * sx)) / det;
    (a, b, c, x0, y0)
}

/// `dgridAt`: node-based bilinear, NaN outside or on any NaN corner.
pub(crate) fn dgrid_at(d: &DesignGrid, x: f64, y: f64) -> f64 {
    let fx = (x - d.x0) / d.cell;
    let fy = (y - d.y0) / d.cell;
    let i = fx.floor();
    let j = fy.floor();
    if i < 0.0 || j < 0.0 || i >= d.nx as f64 - 1.0 || j >= d.ny as f64 - 1.0 { return f64::NAN; }
    let (i, j) = (i as usize, j as usize);
    let nx = d.nx;
    let a = d.z[j * nx + i] as f64;
    let b = d.z[j * nx + i + 1] as f64;
    let c = d.z[(j + 1) * nx + i] as f64;
    let e = d.z[(j + 1) * nx + i + 1] as f64;
    if a.is_nan() || b.is_nan() || c.is_nan() || e.is_nan() { return f64::NAN; }
    let u = fx - i as f64;
    let v = fy - j as f64;
    a * (1.0 - u) * (1.0 - v) + b * u * (1.0 - v) + c * (1.0 - u) * v + e * u * v
}

/// Integrate ground minus base over the footprint.
pub fn volume(job: &VolumeJob) -> VolumeResult {
    let tin = match &job.base { Base::Tin { tri } => Some(Tin::new(&job.perim, tri)), _ => None };
    // An empty perimeter has no plane; every sample is then skipped (NaN base).
    let plane = match &job.base {
        Base::Plane if !job.perim.is_empty() => Some(plane_base(&job.perim)),
        _ => None,
    };

    let (nx, ny, step) = (job.nx, job.ny, job.step);
    let mut h_grid = vec![f32::NAN; nx * ny];
    let (mut fill, mut cut) = (0f64, 0f64);
    let mut n = 0u64;
    let (mut hmax, mut hmin, mut hsum) = (0f64, 0f64, 0f64);
    let (mut zmin, mut zmax) = (1e9f64, -1e9f64);
    let cell_a = step * step;

    for jy in 0..ny {
        let y = job.by0 + step / 2.0 + jy as f64 * step;
        for ix in 0..nx {
            let x = job.bx0 + step / 2.0 + ix as f64 * step;
            if !point_in_poly(x, y, &job.poly) { continue; }
            let z = elev_of(&job.grids, x, y);
            if z.is_nan() { continue; }
            let b = match &job.base {
                Base::Tin { .. } => tin.as_ref().map_or(f64::NAN, |t| t.at(x, y)),
                Base::Plane => { let p = plane.unwrap_or((0.0, 0.0, f64::NAN, 0.0, 0.0)); p.0 * (x - p.3) + p.1 * (y - p.4) + p.2 }
                Base::Design(d) => dgrid_at(d, x, y),
                Base::Fixed(fz) => *fz,
            };
            if b.is_nan() { continue; }
            let hh = z - b;
            h_grid[jy * nx + ix] = hh as f32;
            if hh > 0.0 {
                fill += hh * cell_a;
                hsum += hh;
                if hh > hmax { hmax = hh; }
            } else {
                cut += -hh * cell_a;
                if hh < hmin { hmin = hh; }
            }
            if z < zmin { zmin = z; }
            if z > zmax { zmax = z; }
            n += 1;
        }
    }
    VolumeResult { fill, cut, n, hmax, hmin, hsum, zmin, zmax, h_grid }
}
