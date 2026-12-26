//! Design surfaces (js/compute.js §4 `designGrid`, `balancePad`, and their
//! helpers `polyNearest`, `planeOffset`, `preparePad`, `evalPad`,
//! `packLines`).
//!
//! A graded pad is a footprint polygon, a pad elevation (flat, or a plane at a
//! typed grade and direction), a side-slope ratio H:V and the way the slopes
//! run — OUTWARD from the pad edge until they daylight into the ground, or
//! INWARD as a batter contained by the footprint. The surface is rasterised to
//! a node grid: node `(i, j)` is at `(x0 + i*cell, y0 + j*cell)`, south row
//! first.
//!
//! What does not depend on the pad elevation — the ground at each node, its
//! distance to the footprint's edge, whether it is inside, the ground at the
//! nearest edge point and the plane's offsets — is computed ONCE
//! ([`prepare_pad`]); each trial elevation is then one cheap pass
//! ([`eval_pad`]). That is what makes the balance bisection affordable.
//!
//! Widths are the JavaScript's: the six node arrays are `Float32Array`s (each
//! value is truncated at the store and read back as f64), everything else is
//! f64. The daylight line is the 0.1-ft contour of |design − ground| through
//! the crate's `marchOne` ([`crate::geom::march_one`]).

use crate::geom::{march_one, ring_area};
use crate::{elev_of, Grid};

/// What a pad is (`job.kind`). Any kind string other than `"plane"` and
/// `"existing"` behaves as a flat pad in the JavaScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    /// A flat pad at `pad_z`.
    Pad,
    /// A plane through `pad_z` at the anchor, `grade_pct` towards `grade_dir_deg`.
    Plane,
    /// The existing ground (the design IS the ground; no daylight line).
    Existing,
}

/// Which way the side slopes run (`job.side`: `"in"` is inward, anything else outward).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadSide {
    Out,
    In,
}

/// The `design` job (`designGrid`'s job, `js/design.js` `jobFor`).
#[derive(Clone, Debug)]
pub struct DesignJob<'a> {
    /// The footprint, not closed.
    pub poly: Vec<[f64; 2]>,
    pub kind: PadKind,
    /// The pad elevation (`padZ`).
    pub pad_z: f64,
    /// The plane's grade in percent and its direction in degrees
    /// counter-clockwise from east (`gradePct || 0`, `gradeDirDeg || 0`).
    pub grade_pct: f64,
    pub grade_dir_deg: f64,
    /// The point the plane passes through at `pad_z` (`anchorX`, `anchorY`).
    pub anchor_x: f64,
    pub anchor_y: f64,
    /// Side slope H:V; `ratio > 0 ? ratio : 3`.
    pub ratio: f64,
    pub side: PadSide,
    /// The node grid.
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    /// The ground: the DEM stack clipped to the raster, finest first.
    pub grids: &'a [Grid],
    /// Design contours for the preview (`contourInterval || 0`; `<= 0` for none).
    pub contour_interval: f64,
}

/// `designGrid`'s result.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignResult {
    /// The design elevation per node, `nx * ny`, south row first; NaN where
    /// the ground is NoData.
    pub z: Vec<f32>,
    pub nx: usize,
    pub ny: usize,
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
    /// The design's range (1e30 / −1e30 when no node has ground).
    pub zmin: f64,
    pub zmax: f64,
    /// ft³: ground above the design (`cut`), design above the ground (`fill`).
    pub cut: f64,
    pub fill: f64,
    /// Nodes with ground.
    pub n: usize,
    /// The daylight loops, largest first, packed (`dlOffsets`, `dlCoords`):
    /// line `k` is the points `dl_offsets[k] .. dl_offsets[k+1]` of `dl_coords` (x, y pairs).
    pub dl_offsets: Vec<u32>,
    pub dl_coords: Vec<f64>,
    /// Loops under the minimum area that were dropped (`dlDropped`).
    pub dl_dropped: usize,
    /// The preview contours, packed the same way, and each line's level
    /// (`cOffsets`, `cCoords`, `cLevels`).
    pub c_offsets: Vec<u32>,
    pub c_coords: Vec<f64>,
    pub c_levels: Vec<f64>,
    /// What the current app does not count. Nodes inside the footprint or left
    /// more than [`DAYLIGHT_FT`] off the ground: the ground disturbed.
    pub disturbed: usize,
    /// Nodes on the raster's own edge still that far off the ground: the slopes
    /// ran out of raster before they met it, and what lies beyond is in neither
    /// the cut nor the fill.
    pub cut_short: usize,
    /// Nodes outside the footprint that far off the ground beside a node with
    /// no ground: the slopes ran out of survey.
    pub off_survey: usize,
}

/// How far the graded surface stands off the ground where it is taken to have
/// met it (the level the daylight line is drawn at).
pub const DAYLIGHT_FT: f64 = 0.1;

/// The pad-elevation-independent node arrays (`preparePad`'s return).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedPad {
    /// Ground (`G`), distance to the footprint edge (`D`), ground at the
    /// nearest edge point (`EG`), inside (`IN`), the plane's offset at the
    /// node (`PO`) and at the nearest edge point (`PEO`).
    pub g: Vec<f32>,
    pub d: Vec<f32>,
    pub eg: Vec<f32>,
    pub inside: Vec<u8>,
    pub po: Vec<f32>,
    pub peo: Vec<f32>,
    pub nx: usize,
    pub ny: usize,
    pub cell: f64,
    pub x0: f64,
    pub y0: f64,
}

/// `evalPad`'s return: the earthwork of one trial elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadEval {
    pub cut: f64,
    pub fill: f64,
    pub n: usize,
    pub zmin: f64,
    pub zmax: f64,
}

/// `x || 0` for a number.
#[inline]
fn or0(v: f64) -> f64 { if v == 0.0 || v.is_nan() { 0.0 } else { v } }

/// `polyNearest`: the distance to the nearest point of the footprint's edge,
/// that point, and the inside test, in one sweep. (The clamp is written out
/// so the NaN path is visibly the JavaScript's.)
#[allow(clippy::manual_clamp)]
fn poly_nearest(x: f64, y: f64, sx: &[f64], sy: &[f64]) -> (f64, f64, f64, bool) {
    let n = sx.len();
    let (mut best, mut bx, mut by, mut inn) = (1e30f64, 0f64, 0f64, false);
    if n == 0 { return (best.sqrt(), bx, by, inn); }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (sx[i], sy[i], sx[j], sy[j]);
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) { inn = !inn; }
        let (dx, dy) = (xj - xi, yj - yi);
        let l2 = dx * dx + dy * dy;
        let mut t = if l2 > 0.0 { ((x - xi) * dx + (y - yi) * dy) / l2 } else { 0.0 };
        if t < 0.0 { t = 0.0; } else if t > 1.0 { t = 1.0; }
        let (px, py) = (xi + t * dx, yi + t * dy);
        let d2 = (x - px) * (x - px) + (y - py) * (y - py);
        if d2 < best { best = d2; bx = px; by = py; }
        j = i;
    }
    (best.sqrt(), bx, by, inn)
}

/// `planeOffset`: the plane's rise above `pad_z` at a point; 0 unless a plane.
fn plane_offset(job: &DesignJob, x: f64, y: f64) -> f64 {
    if job.kind != PadKind::Plane { return 0.0; }
    let g = or0(job.grade_pct) / 100.0;
    let a = or0(job.grade_dir_deg) * std::f64::consts::PI / 180.0;
    ((x - job.anchor_x) * js_cos(a) + (y - job.anchor_y) * js_sin(a)) * g
}

// ------------------------------------------------ Math.cos / Math.sin ------
//
// V8's `Math.cos` / `Math.sin` are fdlibm (`base::ieee754::cos` / `sin`:
// `k_cos.c`, `k_sin.c`, `e_rem_pio2.c`), which are not correctly rounded and
// differ from the platform's in the last bit for about one argument in fifty.
// The plane's direction goes through them, so they are written out here with
// fdlibm's constants and branches, including the multi-precision argument
// reduction (`k_rem_pio2.c`) past 2^19 * pi/2.

#[inline]
fn hi_word(x: f64) -> i32 { (x.to_bits() >> 32) as u32 as i32 }

#[allow(clippy::excessive_precision)]
fn k_sin(x: f64, y: f64, iy: i32) -> f64 {
    const S1: f64 = -1.66666666666666324348e-01;
    const S2: f64 = 8.33333333332248946124e-03;
    const S3: f64 = -1.98412698298579493134e-04;
    const S4: f64 = 2.75573137070700676789e-06;
    const S5: f64 = -2.50507602534068634195e-08;
    const S6: f64 = 1.58969099521155010221e-10;
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 { return x; }
    let z = x * x;
    let v = z * x;
    let r = S2 + z * (S3 + z * (S4 + z * (S5 + z * S6)));
    if iy == 0 { x + v * (S1 + z * r) } else { x - ((z * (0.5 * y - v * r) - y) - v * S1) }
}

#[allow(clippy::excessive_precision)]
fn k_cos(x: f64, y: f64) -> f64 {
    const C1: f64 = 4.16666666666666019037e-02;
    const C2: f64 = -1.38888888888741095749e-03;
    const C3: f64 = 2.48015872894767294178e-05;
    const C4: f64 = -2.75573143513906633035e-07;
    const C5: f64 = 2.08757232129817482790e-09;
    const C6: f64 = -1.13596475577881948265e-11;
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 { return 1.0; }
    let z = x * x;
    let r = z * (C1 + z * (C2 + z * (C3 + z * (C4 + z * (C5 + z * C6)))));
    if ix < 0x3fd3_3333 { return 1.0 - (0.5 * z - (z * r - x * y)); }
    let qx = if ix > 0x3fe9_0000 { 0.28125 } else { f64::from_bits(((ix - 0x0020_0000) as u32 as u64) << 32) };
    let hz = 0.5 * z - qx;
    let a = 1.0 - qx;
    a - (hz - (z * r - x * y))
}

/// fdlibm `__ieee754_rem_pio2` for a finite x: `(n, y0, y1)`.
#[allow(clippy::excessive_precision, clippy::approx_constant)]
fn rem_pio2(x: f64) -> (i32, f64, f64) {
    const INVPIO2: f64 = 6.36619772367581382433e-01;
    const PIO2_1: f64 = 1.57079632673412561417e+00;
    const PIO2_1T: f64 = 6.07710050650619224932e-11;
    const PIO2_2: f64 = 6.07710050630396597660e-11;
    const PIO2_2T: f64 = 2.02226624879595063154e-21;
    const PIO2_3: f64 = 2.02226624871116645580e-21;
    const PIO2_3T: f64 = 8.47842766036889956997e-32;
    const NPIO2_HW: [i32; 32] = [
        0x3FF921FB, 0x400921FB, 0x4012D97C, 0x401921FB, 0x401F6A7A, 0x4022D97C, 0x4025FDBB, 0x402921FB,
        0x402C463A, 0x402F6A7A, 0x4031475C, 0x4032D97C, 0x40346B9C, 0x4035FDBB, 0x40378FDB, 0x403921FB,
        0x403AB41B, 0x403C463A, 0x403DD85A, 0x403F6A7A, 0x40407E4C, 0x4041475C, 0x4042106C, 0x4042D97C,
        0x4043A28C, 0x40446B9C, 0x404534AC, 0x4045FDBB, 0x4046C6CB, 0x40478FDB, 0x404858EB, 0x404921FB,
    ];
    let hx = hi_word(x);
    let ix = hx & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb { return (0, x, 0.0); }
    if ix < 0x4002_d97c {
        if hx > 0 {
            let mut z = x - PIO2_1;
            let (y0, y1);
            if ix != 0x3ff9_21fb { y0 = z - PIO2_1T; y1 = (z - y0) - PIO2_1T; }
            else { z -= PIO2_2; y0 = z - PIO2_2T; y1 = (z - y0) - PIO2_2T; }
            return (1, y0, y1);
        }
        let mut z = x + PIO2_1;
        let (y0, y1);
        if ix != 0x3ff9_21fb { y0 = z + PIO2_1T; y1 = (z - y0) + PIO2_1T; }
        else { z += PIO2_2; y0 = z + PIO2_2T; y1 = (z - y0) + PIO2_2T; }
        return (-1, y0, y1);
    }
    if ix <= 0x4139_21fb {
        let t = x.abs();
        let n = (t * INVPIO2 + 0.5) as i32;
        let fnn = n as f64;
        let mut r = t - fnn * PIO2_1;
        let mut w = fnn * PIO2_1T;
        let mut y0;
        if n < 32 && ix != NPIO2_HW[(n - 1) as usize] {
            y0 = r - w;
        } else {
            let j = ix >> 20;
            y0 = r - w;
            let mut i = j - ((hi_word(y0) >> 20) & 0x7ff);
            if i > 16 {
                let t = r;
                w = fnn * PIO2_2;
                r = t - w;
                w = fnn * PIO2_2T - ((t - r) - w);
                y0 = r - w;
                i = j - ((hi_word(y0) >> 20) & 0x7ff);
                if i > 49 {
                    let t = r;
                    w = fnn * PIO2_3;
                    r = t - w;
                    w = fnn * PIO2_3T - ((t - r) - w);
                    y0 = r - w;
                }
            }
        }
        let y1 = (r - y0) - w;
        if hx < 0 { return (-n, -y0, -y1); }
        return (n, y0, y1);
    }
    if ix >= 0x7ff0_0000 { return (0, f64::NAN, f64::NAN); }
    // the large arguments: split |x| into three 24-bit pieces
    let low = x.to_bits() as u32;
    let e0 = (ix >> 20) - 1046;
    let mut z = f64::from_bits((((ix - (e0 << 20)) as u32 as u64) << 32) | low as u64);
    let mut tx = [0f64; 3];
    for t in tx.iter_mut().take(2) {
        *t = (z as i32) as f64;
        z = (z - *t) * TWO24;
    }
    tx[2] = z;
    let mut nx = 3usize;
    while tx[nx - 1] == 0.0 { nx -= 1; }
    let (n, y0, y1) = k_rem_pio2(&tx[..nx], e0);
    if hx < 0 { return (-n, -y0, -y1); }
    (n, y0, y1)
}

const TWO24: f64 = 16777216.0;
const TWON24: f64 = 5.960_464_477_539_063e-8;

/// `scalbn` by exact powers of two (no subnormal results arise here).
fn scalbn(mut x: f64, mut n: i32) -> f64 {
    while n > 1023 { x *= f64::from_bits(0x7fe0_0000_0000_0000); n -= 1023; }
    while n < -1022 { x *= f64::from_bits(0x0010_0000_0000_0000); n += 1022; }
    x * f64::from_bits(((n + 1023) as u64) << 52)
}

/// 2/pi in 24-bit pieces (fdlibm `two_over_pi`).
const TWO_OVER_PI: [i32; 66] = [
    0xA2F983, 0x6E4E44, 0x1529FC, 0x2757D1, 0xF534DD, 0xC0DB62, 0x95993C, 0x439041, 0xFE5163, 0xABDEBB, 0xC561B7,
    0x246E3A, 0x424DD2, 0xE00649, 0x2EEA09, 0xD1921C, 0xFE1DEB, 0x1CB129, 0xA73EE8, 0x8235F5, 0x2EBB44, 0x84E99C,
    0x7026B4, 0x5F7E41, 0x3991D6, 0x398353, 0x39F49C, 0x845F8B, 0xBDF928, 0x3B1FF8, 0x97FFDE, 0x05980F, 0xEF2F11,
    0x8B5A0A, 0x6D1F6D, 0x367ECF, 0x27CB09, 0xB74F46, 0x3F669E, 0x5FEA2D, 0x7527BA, 0xC7EBE5, 0xF17B3D, 0x0739F7,
    0x8A5292, 0xEA6BFB, 0x5FB11F, 0x8D5D08, 0x560330, 0x46FC7B, 0x6BABF0, 0xCFBC20, 0x9AF436, 0x1DA9E3, 0x91615E,
    0xE61B08, 0x659985, 0x5F14A0, 0x68408D, 0xFFD880, 0x4D7327, 0x310606, 0x1556CA, 0x73A8C9, 0x60E27B, 0xC08C6B,
];

/// fdlibm `__kernel_rem_pio2` at `prec = 2` (double-double result), over
/// the 24-bit pieces of |x| and its exponent offset `e0`.
#[allow(clippy::excessive_precision, clippy::needless_range_loop, clippy::explicit_counter_loop)]
fn k_rem_pio2(x: &[f64], e0: i32) -> (i32, f64, f64) {
    const PIO2: [f64; 8] = [
        1.57079625129699707031e+00, 7.54978941586159635335e-08, 5.39030252995776476554e-15,
        3.28200341580791294123e-22, 1.27065575308067607349e-29, 1.22933308981111328932e-36,
        2.73370053816464559624e-44, 2.16741683877804819444e-51,
    ];
    let ipio2 = &TWO_OVER_PI;
    let jk: i32 = 4; // init_jk[2]
    let jp = jk;
    let jx = x.len() as i32 - 1;
    let mut jv = (e0 - 3) / 24;
    if jv < 0 { jv = 0; }
    let mut q0 = e0 - 24 * (jv + 1);
    let (mut iq, mut f, mut fq, mut q) = ([0i32; 20], [0f64; 20], [0f64; 20], [0f64; 20]);
    let mut j = jv - jx;
    let m = jx + jk;
    for i in 0..=m {
        f[i as usize] = if j < 0 { 0.0 } else { ipio2[j as usize] as f64 };
        j += 1;
    }
    for i in 0..=jk {
        let mut fw = 0.0;
        for j in 0..=jx { fw += x[j as usize] * f[(jx + i - j) as usize]; }
        q[i as usize] = fw;
    }
    let mut jz = jk;
    let (mut z, mut n, mut ih);
    loop {
        // recompute:
        let (mut i, mut j) = (0i32, jz);
        z = q[jz as usize];
        while j > 0 {
            let fw = ((TWON24 * z) as i32) as f64;
            iq[i as usize] = (z - TWO24 * fw) as i32;
            z = q[(j - 1) as usize] + fw;
            i += 1;
            j -= 1;
        }
        z = scalbn(z, q0);
        z -= 8.0 * (z * 0.125).floor();
        n = z as i32;
        z -= n as f64;
        ih = 0;
        if q0 > 0 {
            let i = iq[(jz - 1) as usize] >> (24 - q0);
            n += i;
            iq[(jz - 1) as usize] -= i << (24 - q0);
            ih = iq[(jz - 1) as usize] >> (23 - q0);
        } else if q0 == 0 {
            ih = iq[(jz - 1) as usize] >> 23;
        } else if z >= 0.5 {
            ih = 2;
        }
        if ih > 0 {
            n += 1;
            let mut carry = 0;
            for i in 0..jz as usize {
                let j = iq[i];
                if carry == 0 {
                    if j != 0 { carry = 1; iq[i] = 0x1000000 - j; }
                } else {
                    iq[i] = 0xffffff - j;
                }
            }
            if q0 > 0 {
                match q0 {
                    1 => iq[(jz - 1) as usize] &= 0x7fffff,
                    2 => iq[(jz - 1) as usize] &= 0x3fffff,
                    _ => {}
                }
            }
            if ih == 2 {
                z = 1.0 - z;
                if carry != 0 { z -= scalbn(1.0, q0); }
            }
        }
        if z == 0.0 {
            let mut jj = 0;
            let mut i = jz - 1;
            while i >= jk { jj |= iq[i as usize]; i -= 1; }
            if jj == 0 {
                let mut k = 1;
                while iq[(jk - k) as usize] == 0 { k += 1; }
                for i in (jz + 1)..=(jz + k) {
                    f[(jx + i) as usize] = ipio2[(jv + i) as usize] as f64;
                    let mut fw = 0.0;
                    for j in 0..=jx { fw += x[j as usize] * f[(jx + i - j) as usize]; }
                    q[i as usize] = fw;
                }
                jz += k;
                continue;
            }
        }
        break;
    }
    if z == 0.0 {
        jz -= 1;
        q0 -= 24;
        while iq[jz as usize] == 0 { jz -= 1; q0 -= 24; }
    } else {
        z = scalbn(z, -q0);
        if z >= TWO24 {
            let fw = ((TWON24 * z) as i32) as f64;
            iq[jz as usize] = (z - TWO24 * fw) as i32;
            jz += 1;
            q0 += 24;
            iq[jz as usize] = fw as i32;
        } else {
            iq[jz as usize] = z as i32;
        }
    }
    let mut fw = scalbn(1.0, q0);
    let mut i = jz;
    while i >= 0 { q[i as usize] = fw * iq[i as usize] as f64; fw *= TWON24; i -= 1; }
    let mut i = jz;
    while i >= 0 {
        let mut fw = 0.0;
        let mut k = 0;
        while k <= jp && k <= jz - i { fw += PIO2[k as usize] * q[(i + k) as usize]; k += 1; }
        fq[(jz - i) as usize] = fw;
        i -= 1;
    }
    let mut fw = 0.0;
    let mut i = jz;
    while i >= 0 { fw += fq[i as usize]; i -= 1; }
    let y0 = if ih == 0 { fw } else { -fw };
    let mut fw = fq[0] - fw;
    for i in 1..=jz { fw += fq[i as usize]; }
    let y1 = if ih == 0 { fw } else { -fw };
    (n & 7, y0, y1)
}

/// V8's `Math.cos` (fdlibm `cos`).
pub fn js_cos(x: f64) -> f64 {
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb { return k_cos(x, 0.0); }
    if ix >= 0x7ff0_0000 { return f64::NAN; } // fdlibm's x - x
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 { 0 => k_cos(y0, y1), 1 => -k_sin(y0, y1, 1), 2 => -k_cos(y0, y1), _ => k_sin(y0, y1, 1) }
}

/// V8's `Math.sin` (fdlibm `sin`).
pub fn js_sin(x: f64) -> f64 {
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb { return k_sin(x, 0.0, 0); }
    if ix >= 0x7ff0_0000 { return f64::NAN; } // fdlibm's x - x
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 { 0 => k_sin(y0, y1, 1), 1 => k_cos(y0, y1), 2 => -k_sin(y0, y1, 1), _ => -k_cos(y0, y1) }
}

/// `preparePad`.
pub fn prepare_pad(job: &DesignJob) -> PreparedPad {
    let (nx, ny, cell, x0, y0) = (job.nx, job.ny, job.cell, job.x0, job.y0);
    let n = nx * ny;
    let sx: Vec<f64> = job.poly.iter().map(|p| p[0]).collect();
    let sy: Vec<f64> = job.poly.iter().map(|p| p[1]).collect();
    let mut pre = PreparedPad {
        g: vec![0f32; n], d: vec![0f32; n], eg: vec![0f32; n], inside: vec![0u8; n],
        po: vec![0f32; n], peo: vec![0f32; n], nx, ny, cell, x0, y0,
    };
    for j in 0..ny {
        let y = y0 + j as f64 * cell;
        for i in 0..nx {
            let k = j * nx + i;
            let x = x0 + i as f64 * cell;
            pre.g[k] = elev_of(job.grids, x, y) as f32;
            let (d, bx, by, inn) = poly_nearest(x, y, &sx, &sy);
            pre.d[k] = d as f32;
            pre.inside[k] = inn as u8;
            pre.eg[k] = elev_of(job.grids, bx, by) as f32;
            pre.po[k] = plane_offset(job, x, y) as f32;
            pre.peo[k] = plane_offset(job, bx, by) as f32;
        }
    }
    pre
}

/// `evalPad`: the design surface for one trial pad elevation, written into
/// `out` when given, and its earthwork against the ground over the raster.
pub fn eval_pad(pre: &PreparedPad, job: &DesignJob, pad_z: f64, mut out: Option<&mut [f32]>) -> PadEval {
    let n_all = pre.nx * pre.ny;
    let ratio = if job.ratio > 0.0 { job.ratio } else { 3.0 };
    let inward = job.side == PadSide::In;
    let existing = job.kind == PadKind::Existing;
    let a = pre.cell * pre.cell;
    let (mut cut, mut fill, mut n, mut zmin, mut zmax) = (0f64, 0f64, 0usize, 1e30f64, -1e30f64);
    for k in 0..n_all {
        let g = pre.g[k] as f64;
        if g.is_nan() {
            if let Some(o) = out.as_deref_mut() { o[k] = f32::NAN; }
            continue;
        }
        let z: f64;
        if existing {
            z = g;
        } else if !inward {
            if pre.inside[k] != 0 {
                z = pad_z + pre.po[k] as f64;
            } else {
                let ez = pad_z + pre.peo[k] as f64;
                let d = pre.d[k] as f64;
                let mut eg = pre.eg[k] as f64;
                if eg.is_nan() { eg = g; }
                let mut zz;
                if eg >= ez { zz = ez + d / ratio; if zz > g { zz = g; } }
                else { zz = ez - d / ratio; if zz < g { zz = g; } }
                z = zz;
            }
        } else if pre.inside[k] == 0 {
            z = g;
        } else {
            let pz = pad_z + pre.po[k] as f64;
            let mut eg2 = pre.eg[k] as f64;
            let d2 = pre.d[k] as f64;
            if eg2.is_nan() { eg2 = g; }
            let mut zz;
            if eg2 >= pz { zz = eg2 - d2 / ratio; if zz < pz { zz = pz; } }
            else { zz = eg2 + d2 / ratio; if zz > pz { zz = pz; } }
            z = zz;
        }
        if let Some(o) = out.as_deref_mut() { o[k] = z as f32; }
        let h = g - z;
        if h > 0.0 { cut += h * a; } else { fill += -h * a; }
        if z < zmin { zmin = z; }
        if z > zmax { zmax = z; }
        n += 1;
    }
    PadEval { cut, fill, n, zmin, zmax }
}

/// `packLines`.
fn pack_lines(lines: &[Vec<[f64; 2]>]) -> (Vec<u32>, Vec<f64>) {
    let mut offsets = vec![0u32];
    let mut coords = Vec::new();
    for l in lines {
        for p in l { coords.push(p[0]); coords.push(p[1]); }
        offsets.push((coords.len() / 2) as u32);
    }
    (offsets, coords)
}

/// `designGrid`.
pub fn design(job: &DesignJob) -> DesignResult {
    let pre = prepare_pad(job);
    let n_all = pre.nx * pre.ny;
    let mut z = vec![0f32; n_all];
    let q = eval_pad(&pre, job, job.pad_z, Some(&mut z));

    // the daylight line: |design − ground| at 0.1 ft
    let mut diff = vec![0f32; n_all];
    for k in 0..n_all {
        let (g, d) = (pre.g[k] as f64, z[k] as f64);
        diff[k] = if g.is_nan() || d.is_nan() { f32::NAN } else { (d - g).abs() as f32 };
    }
    let (mut disturbed, mut cut_short, mut off_survey) = (0usize, 0usize, 0usize);
    if job.kind != PadKind::Existing {
        for k in 0..n_all {
            let (i, j) = (k % pre.nx, k / pre.nx);
            let off = diff[k] as f64 > DAYLIGHT_FT;
            if diff[k].is_nan() { continue; }
            if off || pre.inside[k] != 0 { disturbed += 1; }
            if !off { continue; }
            if i == 0 || j == 0 || i + 1 == pre.nx || j + 1 == pre.ny { cut_short += 1; continue; }
            if pre.inside[k] == 0 && [k - 1, k + 1, k - pre.nx, k + pre.nx].iter().any(|q| pre.g[*q].is_nan()) { off_survey += 1; }
        }
    }
    let mut dl = if job.kind == PadKind::Existing { Vec::new() }
                 else { march_one(&diff, pre.nx, pre.ny, pre.cell, pre.x0, pre.y0, DAYLIGHT_FT, pre.cell * 0.35) };
    let mut dropped = 0usize;
    if !dl.is_empty() {
        let min_a = 100f64.max(25.0 * pre.cell * pre.cell);
        let mut kept: Vec<Vec<[f64; 2]>> = Vec::new();
        for l in dl {
            if ring_area(&l) >= min_a { kept.push(l); } else { dropped += 1; }
        }
        // a stable sort, largest first, as Array.prototype.sort with (b - a)
        kept.sort_by(|a, b| {
            let d = ring_area(b) - ring_area(a);
            if d < 0.0 { std::cmp::Ordering::Less } else if d > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
        });
        dl = kept;
    }

    // design contours for the preview
    let ci = or0(job.contour_interval);
    let mut cont: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut clev: Vec<f64> = Vec::new();
    if ci > 0.0 && q.zmin.is_finite() && q.zmax.is_finite() {
        let mut lv = (q.zmin / ci).ceil() * ci;
        while lv <= q.zmax {
            for l in march_one(&z, pre.nx, pre.ny, pre.cell, pre.x0, pre.y0, lv, pre.cell * 0.35) {
                cont.push(l);
                clev.push(lv);
            }
            if cont.len() > 4000 { break; }
            lv += ci;
        }
    }
    let (dl_offsets, dl_coords) = pack_lines(&dl);
    let (c_offsets, c_coords) = pack_lines(&cont);
    DesignResult {
        z, nx: pre.nx, ny: pre.ny, cell: pre.cell, x0: pre.x0, y0: pre.y0,
        zmin: q.zmin, zmax: q.zmax, cut: q.cut, fill: q.fill, n: q.n,
        dl_offsets, dl_coords, dl_dropped: dropped, c_offsets, c_coords, c_levels: clev,
        disturbed, cut_short, off_survey,
    }
}

/// The `balance` job: a design job and the search (`targetNet_ft3 || 0`,
/// `zLo`, `zHi`, `iters || 34`).
#[derive(Clone, Debug)]
pub struct BalanceJob<'a> {
    pub design: DesignJob<'a>,
    pub target_net_ft3: f64,
    pub z_lo: f64,
    pub z_hi: f64,
    pub iters: f64,
}

/// `balancePad`'s result.
#[derive(Clone, Debug, PartialEq)]
pub enum BalanceResult {
    /// `ok: true` — the last bisection's elevation and its earthwork.
    Solved {
        z: f64,
        cut: f64,
        fill: f64,
        /// fill − cut.
        net: f64,
        n: usize,
        /// Bisections run.
        iters: usize,
        /// `(elevation, net)` per bisection, flattened as the JavaScript's
        /// `Float64Array` is: `[z0, net0, z1, net1, …]`.
        history: Vec<f64>,
        target: f64,
    },
    /// `ok: false` — the bracket does not contain the target.
    OutOfReach { net_lo: f64, net_hi: f64, z_lo: f64, z_hi: f64, reason: String },
}

/// `balancePad`: bisection on the pad elevation for `fill − cut = target`.
///
/// # Errors
/// When the bracket contains the target but no bisection runs (`iters` is
/// negative). The JavaScript throws a `TypeError` there (it reads `best.z`
/// with `best` null); this is that failure as an `Err`.
pub fn balance(job: &BalanceJob) -> Result<BalanceResult, String> {
    let dj = &job.design;
    let pre = prepare_pad(dj);
    let target = or0(job.target_net_ft3);
    let (mut lo, mut hi) = (job.z_lo, job.z_hi);
    let iters = if job.iters == 0.0 || job.iters.is_nan() { 34.0 } else { job.iters };
    let f_lo = eval_pad(&pre, dj, lo, None);
    let f_hi = eval_pad(&pre, dj, hi, None);
    let (net_lo, net_hi) = (f_lo.fill - f_lo.cut, f_hi.fill - f_hi.cut);
    if !(net_lo <= target && target <= net_hi) {
        return Ok(BalanceResult::OutOfReach {
            net_lo, net_hi, z_lo: lo, z_hi: hi,
            reason: "the target is outside what this footprint can reach".into(),
        });
    }
    let mut history: Vec<f64> = Vec::new();
    let mut best: Option<(f64, PadEval, f64)> = None;
    let mut it = 0f64;
    while it < iters {
        let mid = (lo + hi) / 2.0;
        let f = eval_pad(&pre, dj, mid, None);
        let net = f.fill - f.cut;
        best = Some((mid, f, net));
        history.push(mid);
        history.push(net);
        if net < target { lo = mid; } else { hi = mid; }
        if hi - lo < 0.005 { break; }
        it += 1.0;
    }
    let (z, f, net) = best.ok_or_else(|| "Cannot read properties of null (reading 'z')".to_string())?;
    Ok(BalanceResult::Solved { z, cut: f.cut, fill: f.fill, net, n: f.n, iters: history.len() / 2, history, target })
}
