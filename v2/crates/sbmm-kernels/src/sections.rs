//! Stationed cross-sections (js/compute.js §5 `sectionsSample`).
//!
//! Sections perpendicular to an alignment polyline at a station interval,
//! sharing one offset axis (−width/2 … +width/2, left to right looking
//! up-station), so every profile is a row of one `ns × no` array. With a
//! design surface attached, each station gets its cut and fill end areas by
//! the trapezoid rule across the offsets, split at the zero crossing so cut
//! and fill never mix, and dead-banded by the isopach's tolerance (`isoTol`,
//! ruling F9): a ground/design difference inside the two rasters' steps —
//! plus the slope allowance where the ground's grid is coarser than the
//! design's — counts as none. The PROFILES are not touched; only the areas
//! are, and `tol` is returned per sample.
//!
//! The volume between stations by the average-end-area method is the host's
//! arithmetic over `cut_a` / `fill_a` (`js/sections.js` `regenerate`, the
//! `ceaCut` / `ceaFill` loop); [`end_area_volumes`] is that sum, in its order.

use crate::geom::hypot;
use crate::isopach::iso_tol_at;
use crate::volume::{dgrid_at, DesignGrid};
use crate::{elev_of, Grid};

/// The `sections` job.
#[derive(Clone, Debug)]
pub struct SectionsJob<'a> {
    /// The alignment's vertices (the JavaScript's flat `align` as pairs).
    pub align: Vec<[f64; 2]>,
    /// Station interval, swath width and offset step, ft
    /// (`> 0 ? v : 50`, `200`, `2`).
    pub interval: f64,
    pub width: f64,
    pub off_step: f64,
    /// The ground, finest first.
    pub grids: &'a [Grid],
    /// The canopy model's grids (`chm`), when the profile carries canopy.
    pub chm: Option<&'a [Grid]>,
    /// The design surface (`dgrid`), when the sections carry one.
    pub dgrid: Option<&'a DesignGrid>,
    /// The two rasters' height steps for the tolerance (`zstepDesign || 0`, `zstepGround || 0`).
    pub zstep_design: f64,
    pub zstep_ground: f64,
}

/// `sectionsSample`'s result.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionsResult {
    /// Stations, and offsets per station.
    pub ns: usize,
    pub no: usize,
    /// `offStep`, half the swath, the station interval, the alignment's length.
    pub off_step: f64,
    pub half: f64,
    pub interval: f64,
    pub total: f64,
    /// Per station: its chainage, its centre and its unit normal (`nx`, `ny`
    /// in the JavaScript — pointing to the positive offsets).
    pub sta: Vec<f64>,
    pub cx: Vec<f64>,
    pub cy: Vec<f64>,
    pub nx: Vec<f64>,
    pub ny: Vec<f64>,
    /// `ns * no` profiles: the ground, and the design and the canopy when asked for.
    pub ground: Vec<f32>,
    pub design: Option<Vec<f32>>,
    pub canopy: Option<Vec<f32>>,
    /// Per station: cut and fill end areas, ft² (`cutA`, `fillA`); with a design only.
    pub cut_a: Option<Vec<f64>>,
    pub fill_a: Option<Vec<f64>>,
    /// The tolerance applied at each sample, ft; with a design only.
    pub tol: Option<Vec<f32>>,
}

/// `x || d` for a number.
#[inline]
fn or(v: f64, d: f64) -> f64 { if v == 0.0 || v.is_nan() { d } else { v } }

/// `sectionsSample`.
///
/// # Errors
/// When the alignment has fewer than two vertices. The JavaScript throws a
/// `TypeError` there (it reads the second vertex of the first segment); this
/// is that failure as an `Err`.
pub fn sections(job: &SectionsJob) -> Result<SectionsResult, String> {
    match job.dgrid {
        Some(d) => sections_with(job, Some((&|x, y| dgrid_at(d, x, y), or(d.cell, 1.0)))),
        None => sections_with(job, None),
    }
}

/// [`sections`] over a design that is worked out where it is asked for rather
/// than read off a raster (`job.dgrid` is not looked at): its height at a
/// point, NaN where it has none, and the spacing of the finest detail it can
/// hold, for the tolerance. A pad graded on this very ground has all the
/// detail the ground has: its spacing is infinite, and the slope allowance —
/// which is for detail one of two rasters lacks — is then nothing.
///
/// # Errors
/// As [`sections`].
#[allow(clippy::needless_range_loop)]
pub fn sections_with(job: &SectionsJob, under: Option<(&dyn Fn(f64, f64) -> f64, f64)>) -> Result<SectionsResult, String> {
    let a = &job.align;
    if a.len() < 2 { return Err("Cannot read properties of undefined (reading '0')".into()); }
    let mut seg_len = Vec::with_capacity(a.len() - 1);
    let mut total = 0f64;
    for i in 1..a.len() {
        let d = hypot(a[i][0] - a[i - 1][0], a[i][1] - a[i - 1][1]);
        seg_len.push(d);
        total += d;
    }
    let interval = if job.interval > 0.0 { job.interval } else { 50.0 };
    let half = (if job.width > 0.0 { job.width } else { 200.0 }) / 2.0;
    let off_step = if job.off_step > 0.0 { job.off_step } else { 2.0 };
    // a typed array of a non-finite length is empty
    let len = |v: f64| if v.is_finite() && v > 0.0 { v as usize } else { 0 };
    let no = len((2.0 * half / off_step).floor() + 1.0);
    let ns = len((total / interval).floor() + 1.0);

    let (mut sta, mut cx, mut cy) = (vec![0f64; ns], vec![0f64; ns], vec![0f64; ns]);
    let (mut dx_, mut dy_) = (vec![0f64; ns], vec![0f64; ns]);
    let mut ground = vec![0f32; ns * no];
    let mut design = under.map(|_| vec![0f32; ns * no]);
    let chm = job.chm.filter(|c| !c.is_empty());
    let mut canopy = chm.map(|_| vec![0f32; ns * no]);

    for s in 0..ns {
        let want = s as f64 * interval;
        let mut acc = 0f64;
        let mut si = 0usize;
        while si < seg_len.len() - 1 && acc + seg_len[si] < want { acc += seg_len[si]; si += 1; }
        let mut t = if seg_len[si] > 0.0 { (want - acc) / seg_len[si] } else { 0.0 };
        if t > 1.0 { t = 1.0; }
        let (p0, p1) = (a[si], a[si + 1]);
        let l = or(seg_len[si], 1.0);
        let (ux, uy) = ((p1[0] - p0[0]) / l, (p1[1] - p0[1]) / l);
        let x = p0[0] + (p1[0] - p0[0]) * t;
        let y = p0[1] + (p1[1] - p0[1]) * t;
        let (nxx, nyy) = (-uy, ux);
        sta[s] = want; cx[s] = x; cy[s] = y; dx_[s] = nxx; dy_[s] = nyy;
        for o in 0..no {
            let off = -half + o as f64 * off_step;
            let (px, py) = (x + nxx * off, y + nyy * off);
            let k = s * no + o;
            ground[k] = elev_of(job.grids, px, py) as f32;
            if let (Some(dz), Some((at, _))) = (design.as_mut(), under) { dz[k] = at(px, py) as f32; }
            if let (Some(cz), Some(cg)) = (canopy.as_mut(), chm) { cz[k] = elev_of(cg, px, py) as f32; }
        }
    }

    let (mut cut_a, mut fill_a, mut tol) = (None, None, None);
    if let (Some(dz), Some((_, dcell))) = (design.as_ref(), under) {
        let mut ca = vec![0f64; ns];
        let mut fa = vec![0f64; ns];
        let mut tl = vec![0f32; ns * no];
        let (zd, zg) = (or(job.zstep_design, 0.0), or(job.zstep_ground, 0.0));
        for kt in 0..ns * no {
            let (st, ot) = (kt / no, kt % no);
            let off = -half + ot as f64 * off_step;
            tl[kt] = iso_tol_at(job.grids, zd, zg, cx[st] + dx_[st] * off, cy[st] + dy_[st] * off, dcell) as f32;
        }
        for ss in 0..ns {
            let (mut c, mut fl) = (0f64, 0f64);
            let mut oo = 0usize;
            while oo + 1 < no {
                let k1 = ss * no + oo;
                let k2 = k1 + 1;
                oo += 1;
                let (g1, g2, d1, d2) = (ground[k1] as f64, ground[k2] as f64, dz[k1] as f64, dz[k2] as f64);
                if g1.is_nan() || g2.is_nan() || d1.is_nan() || d2.is_nan() { continue; }
                let (mut h1, mut h2) = (g1 - d1, g2 - d2);
                if h1.abs() <= tl[k1] as f64 { h1 = 0.0; }
                if h2.abs() <= tl[k2] as f64 { h2 = 0.0; }
                if h1 >= 0.0 && h2 >= 0.0 { c += (h1 + h2) / 2.0 * off_step; }
                else if h1 <= 0.0 && h2 <= 0.0 { fl += (-h1 - h2) / 2.0 * off_step; }
                else {
                    let tt = h1 / (h1 - h2);
                    let xa = tt * off_step;
                    let xb = off_step - xa;
                    if h1 > 0.0 { c += h1 / 2.0 * xa; fl += -h2 / 2.0 * xb; }
                    else { fl += -h1 / 2.0 * xa; c += h2 / 2.0 * xb; }
                }
            }
            ca[ss] = c;
            fa[ss] = fl;
        }
        cut_a = Some(ca);
        fill_a = Some(fa);
        tol = Some(tl);
    }
    if chm.is_none() { canopy = None; }
    Ok(SectionsResult {
        ns, no, off_step, half, interval, total, sta, cx, cy, nx: dx_, ny: dy_,
        ground, design, canopy, cut_a, fill_a, tol,
    })
}

/// The cut and fill volumes between consecutive stations by the
/// average-end-area method, ft³: `(A_s + A_{s+1}) / 2 × (sta_{s+1} − sta_s)`,
/// summed over the stations in order. `None` without end areas.
pub fn end_area_volumes(r: &SectionsResult) -> Option<(f64, f64)> {
    let (ca, fa) = (r.cut_a.as_ref()?, r.fill_a.as_ref()?);
    let (mut c, mut f) = (0f64, 0f64);
    for s in 1..r.ns {
        let l = r.sta[s] - r.sta[s - 1];
        c += (ca[s - 1] + ca[s]) / 2.0 * l;
        f += (fa[s - 1] + fa[s]) / 2.0 * l;
    }
    Some((c, f))
}
