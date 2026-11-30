//! The perimeter triangulation of the volume job: Delaunator 5 with
//! robust-predicates' adaptive `orient2d`, exactly as bundled in
//! `vendor/d3-delaunay.min.js` (d3-delaunay 6.0.4) — the library V1's host
//! uses in `js/tools.js buildVolumeJob`.
//!
//! Why a port and not any Delaunay: the perimeter samples are collinear runs
//! along the polygon's edges, so the triangulation is full of cocircular ties.
//! Different (equally valid) tie-breaks give different triangles, and the TIN
//! base — and its 32 x 32 bucket order — would then differ from the app's. The
//! same algorithm, the same seed choice, the same quicksort, the same hull hash
//! and the same flip order give the same `triangles` array, index for index.
//!
//! Not mirrored: d3-delaunay's wrapper jitters the points and triangulates
//! again when EVERY triangle is degenerate (an all-collinear input). Here such
//! an input simply yields no triangles, and the volume kernel then falls back
//! to the nearest perimeter sample everywhere.

const EPSILON: f64 = f64::EPSILON; // 2^-52, Delaunator's EPSILON
const SPLITTER: f64 = 134217729.0; // 2^27 + 1
const CCW_ERR_A: f64 = 3.3306690738754716e-16;
const CCW_ERR_B: f64 = 2.2204460492503146e-16;
const CCW_ERR_C: f64 = 1.1093356479670487e-31;
const RESULT_ERR: f64 = 3.3306690738754706e-16;

// ------------------------------------------------- robust orient2d -------

/// `fast_expansion_sum_zeroelim`, as robust-predicates writes it. Reads past
/// an expansion's end are never used, so they read 0 here where JavaScript
/// would read `undefined` (or a stale element of the scratch buffer).
fn sum(elen: usize, e: &[f64], flen: usize, f: &[f64], h: &mut [f64]) -> usize {
    let ge = |i: usize| -> f64 { if i < e.len() { e[i] } else { 0.0 } };
    let gf = |i: usize| -> f64 { if i < f.len() { f[i] } else { 0.0 } };
    let mut q: f64;
    let mut qnew: f64;
    let mut hh: f64;
    let mut bvirt: f64;
    let mut enow = ge(0);
    let mut fnow = gf(0);
    let mut eindex = 0usize;
    let mut findex = 0usize;
    if (fnow > enow) == (fnow > -enow) {
        q = enow; eindex += 1; enow = ge(eindex);
    } else {
        q = fnow; findex += 1; fnow = gf(findex);
    }
    let mut hindex = 0usize;
    if eindex < elen && findex < flen {
        if (fnow > enow) == (fnow > -enow) {
            qnew = enow + q; hh = q - (qnew - enow); eindex += 1; enow = ge(eindex);
        } else {
            qnew = fnow + q; hh = q - (qnew - fnow); findex += 1; fnow = gf(findex);
        }
        q = qnew;
        if hh != 0.0 { h[hindex] = hh; hindex += 1; }
        while eindex < elen && findex < flen {
            if (fnow > enow) == (fnow > -enow) {
                qnew = q + enow; bvirt = qnew - q; hh = q - (qnew - bvirt) + (enow - bvirt);
                eindex += 1; enow = ge(eindex);
            } else {
                qnew = q + fnow; bvirt = qnew - q; hh = q - (qnew - bvirt) + (fnow - bvirt);
                findex += 1; fnow = gf(findex);
            }
            q = qnew;
            if hh != 0.0 { h[hindex] = hh; hindex += 1; }
        }
    }
    while eindex < elen {
        qnew = q + enow; bvirt = qnew - q; hh = q - (qnew - bvirt) + (enow - bvirt);
        eindex += 1; enow = ge(eindex);
        q = qnew;
        if hh != 0.0 { h[hindex] = hh; hindex += 1; }
    }
    while findex < flen {
        qnew = q + fnow; bvirt = qnew - q; hh = q - (qnew - bvirt) + (fnow - bvirt);
        findex += 1; fnow = gf(findex);
        q = qnew;
        if hh != 0.0 { h[hindex] = hh; hindex += 1; }
    }
    if q != 0.0 || hindex == 0 { h[hindex] = q; hindex += 1; }
    hindex
}

/// Two_Product's error term.
#[inline]
fn two_product(a: f64, b: f64) -> (f64, f64) {
    let x = a * b;
    let mut c = SPLITTER * a;
    let ahi = c - (c - a);
    let alo = a - ahi;
    c = SPLITTER * b;
    let bhi = c - (c - b);
    let blo = b - bhi;
    let y = alo * blo - (x - ahi * bhi - alo * bhi - ahi * blo);
    (x, y)
}

/// Two_Two_Diff of (a1 + a0) - (b1 + b0) into a 4-term expansion.
#[inline]
fn two_two_diff(a1: f64, a0: f64, b1: f64, b0: f64) -> [f64; 4] {
    let mut out = [0f64; 4];
    let mut i = a0 - b0;
    let mut bv = a0 - i;
    out[0] = a0 - (i + bv) + (bv - b0);
    let j = a1 + i;
    bv = j - a1;
    let k = a1 - (j - bv) + (i - bv);
    i = k - b1;
    bv = k - i;
    out[1] = k - (i + bv) + (bv - b1);
    let zz = j + i;
    bv = zz - j;
    out[2] = j - (zz - bv) + (i - bv);
    out[3] = zz;
    out
}

#[allow(clippy::too_many_arguments)]
fn orient2d_adapt(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, detsum: f64) -> f64 {
    let acx = ax - cx;
    let bcx = bx - cx;
    let acy = ay - cy;
    let bcy = by - cy;

    let (s1, s0) = two_product(acx, bcy);
    let (t1, t0) = two_product(acy, bcx);
    let b = two_two_diff(s1, s0, t1, t0);
    let mut det = b[0];
    for v in &b[1..] { det += *v; }
    let mut errbound = CCW_ERR_B * detsum;
    if det >= errbound || -det >= errbound { return det; }

    let mut bvirt = ax - acx;
    let acxtail = ax - (acx + bvirt) + (bvirt - cx);
    bvirt = bx - bcx;
    let bcxtail = bx - (bcx + bvirt) + (bvirt - cx);
    bvirt = ay - acy;
    let acytail = ay - (acy + bvirt) + (bvirt - cy);
    bvirt = by - bcy;
    let bcytail = by - (bcy + bvirt) + (bvirt - cy);

    if acxtail == 0.0 && acytail == 0.0 && bcxtail == 0.0 && bcytail == 0.0 { return det; }

    errbound = CCW_ERR_C * detsum + RESULT_ERR * det.abs();
    det += acx * bcytail + bcy * acxtail - (acy * bcxtail + bcx * acytail);
    if det >= errbound || -det >= errbound { return det; }

    let mut c1 = [0f64; 8];
    let mut c2 = [0f64; 12];
    let mut d = [0f64; 16];

    let (s1, s0) = two_product(acxtail, bcy);
    let (t1, t0) = two_product(acytail, bcx);
    let u = two_two_diff(s1, s0, t1, t0);
    let c1len = sum(4, &b, 4, &u, &mut c1);

    let (s1, s0) = two_product(acx, bcytail);
    let (t1, t0) = two_product(acy, bcxtail);
    let u = two_two_diff(s1, s0, t1, t0);
    let c2len = sum(c1len, &c1, 4, &u, &mut c2);

    let (s1, s0) = two_product(acxtail, bcytail);
    let (t1, t0) = two_product(acytail, bcxtail);
    let u = two_two_diff(s1, s0, t1, t0);
    let dlen = sum(c2len, &c2, 4, &u, &mut d);

    d[dlen - 1]
}

/// robust-predicates `orient2d` as bundled: positive, negative or zero by the
/// sign of `(ay - cy)(bx - cx) - (ax - cx)(by - cy)`, exact where the fast
/// estimate is not trustworthy.
pub fn orient2d(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> f64 {
    let detleft = (ay - cy) * (bx - cx);
    let detright = (ax - cx) * (by - cy);
    let det = detleft - detright;
    if detleft == 0.0 || detright == 0.0 || (detleft > 0.0) != (detright > 0.0) { return det; }
    let detsum = (detleft + detright).abs();
    if det.abs() >= CCW_ERR_A * detsum { return det; }
    -orient2d_adapt(ax, ay, bx, by, cx, cy, detsum)
}

// ------------------------------------------------------- Delaunator -------

#[inline]
fn dist(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn in_circle(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, px: f64, py: f64) -> bool {
    let dx = ax - px;
    let dy = ay - py;
    let ex = bx - px;
    let ey = by - py;
    let fx = cx - px;
    let fy = cy - py;
    let ap = dx * dx + dy * dy;
    let bp = ex * ex + ey * ey;
    let cp = fx * fx + fy * fy;
    dx * (ey * cp - bp * fy) - dy * (ex * cp - bp * fx) + ap * (ex * fy - ey * fx) < 0.0
}

#[inline]
fn circumradius(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let ex = cx - ax;
    let ey = cy - ay;
    let bl = dx * dx + dy * dy;
    let cl = ex * ex + ey * ey;
    let d = 0.5 / (dx * ey - dy * ex);
    let x = (ey * bl - dy * cl) * d;
    let y = (dx * cl - ex * bl) * d;
    x * x + y * y
}

#[inline]
fn circumcenter(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> (f64, f64) {
    let dx = bx - ax;
    let dy = by - ay;
    let ex = cx - ax;
    let ey = cy - ay;
    let bl = dx * dx + dy * dy;
    let cl = ex * ex + ey * ey;
    let d = 0.5 / (dx * ey - dy * ex);
    (ax + (ey * bl - dy * cl) * d, ay + (dx * cl - ex * bl) * d)
}

/// Delaunator's quicksort of `ids` by `dists` (insertion sort under 21).
fn quicksort(ids: &mut [u32], dists: &[f64], left: i64, right: i64) {
    let dd = |ids: &[u32], k: i64| -> f64 { dists[ids[k as usize] as usize] };
    if right - left <= 20 {
        let mut i = left + 1;
        while i <= right {
            let temp = ids[i as usize];
            let temp_dist = dists[temp as usize];
            let mut j = i - 1;
            while j >= left && dd(ids, j) > temp_dist {
                ids[(j + 1) as usize] = ids[j as usize];
                j -= 1;
            }
            ids[(j + 1) as usize] = temp;
            i += 1;
        }
    } else {
        let median = (left + right) >> 1;
        let mut i = left + 1;
        let mut j = right;
        ids.swap(median as usize, i as usize);
        if dd(ids, left) > dd(ids, right) { ids.swap(left as usize, right as usize); }
        if dd(ids, i) > dd(ids, right) { ids.swap(i as usize, right as usize); }
        if dd(ids, left) > dd(ids, i) { ids.swap(left as usize, i as usize); }
        let temp = ids[i as usize];
        let temp_dist = dists[temp as usize];
        loop {
            loop { i += 1; if dd(ids, i) >= temp_dist { break; } }
            loop { j -= 1; if dd(ids, j) <= temp_dist { break; } }
            if j < i { break; }
            ids.swap(i as usize, j as usize);
        }
        ids[(left + 1) as usize] = ids[j as usize];
        ids[j as usize] = temp;
        if right - i + 1 >= j - left {
            quicksort(ids, dists, i, right);
            quicksort(ids, dists, left, j - 1);
        } else {
            quicksort(ids, dists, left, j - 1);
            quicksort(ids, dists, i, right);
        }
    }
}

struct Del<'a> {
    coords: &'a [f64],
    triangles: Vec<u32>,
    halfedges: Vec<i32>,
    hull_prev: Vec<u32>,
    hull_next: Vec<u32>,
    hull_tri: Vec<u32>,
    hull_start: u32,
    tlen: usize,
    edge_stack: Vec<u32>,
}

impl<'a> Del<'a> {
    #[inline]
    fn link(&mut self, a: usize, b: i32) {
        self.halfedges[a] = b;
        if b != -1 { self.halfedges[b as usize] = a as i32; }
    }

    fn add_triangle(&mut self, i0: u32, i1: u32, i2: u32, a: i32, b: i32, c: i32) -> usize {
        let t = self.tlen;
        self.triangles[t] = i0;
        self.triangles[t + 1] = i1;
        self.triangles[t + 2] = i2;
        self.link(t, a);
        self.link(t + 1, b);
        self.link(t + 2, c);
        self.tlen += 3;
        t
    }

    fn legalize(&mut self, mut a: usize) -> u32 {
        let mut i = 0usize;
        let mut ar;
        loop {
            let b = self.halfedges[a];
            let a0 = a - a % 3;
            ar = a0 + (a + 2) % 3;
            if b == -1 {
                if i == 0 { break; }
                i -= 1;
                a = self.edge_stack[i] as usize;
                continue;
            }
            let b = b as usize;
            let b0 = b - b % 3;
            let al = a0 + (a + 1) % 3;
            let bl = b0 + (b + 2) % 3;
            let p0 = self.triangles[ar] as usize;
            let pr = self.triangles[a] as usize;
            let pl = self.triangles[al] as usize;
            let p1 = self.triangles[bl] as usize;
            let c = self.coords;
            let illegal = in_circle(c[2 * p0], c[2 * p0 + 1], c[2 * pr], c[2 * pr + 1],
                                    c[2 * pl], c[2 * pl + 1], c[2 * p1], c[2 * p1 + 1]);
            if illegal {
                self.triangles[a] = p1 as u32;
                self.triangles[b] = p0 as u32;
                let hbl = self.halfedges[bl];
                // edge swapped on the other side of the hull (rare)
                if hbl == -1 {
                    let mut e = self.hull_start;
                    loop {
                        if self.hull_tri[e as usize] == bl as u32 {
                            self.hull_tri[e as usize] = a as u32;
                            break;
                        }
                        e = self.hull_prev[e as usize];
                        if e == self.hull_start { break; }
                    }
                }
                self.link(a, hbl);
                let har = self.halfedges[ar];
                self.link(b, har);
                self.link(ar, bl as i32);
                let br = b0 + (b + 1) % 3;
                if i < self.edge_stack.len() { self.edge_stack[i] = br as u32; i += 1; }
            } else {
                if i == 0 { break; }
                i -= 1;
                a = self.edge_stack[i] as usize;
            }
        }
        ar as u32
    }
}

#[inline]
fn hash_key(x: f64, y: f64, cx: f64, cy: f64, size: usize) -> i64 {
    let dx = x - cx;
    let dy = y - cy;
    let p = dx / (dx.abs() + dy.abs());
    let a = (if dy > 0.0 { 3.0 - p } else { 1.0 + p }) / 4.0;
    // A point exactly at the seed circumcentre gives NaN; JavaScript then
    // indexes a typed array with NaN (a no-op write). It cannot happen on a
    // perimeter, and slot 0 keeps the arithmetic defined.
    let k = (a * size as f64).floor();
    if k.is_nan() { 0 } else { (k as i64) % size as i64 }
}

/// Delaunay-triangulate `pts` (x, y). Returns Delaunator's `triangles`:
/// three point indices per triangle, counter-clockwise, in Delaunator's order.
pub fn triangulate(pts: &[[f64; 2]]) -> Vec<u32> {
    let n = pts.len();
    let coords: Vec<f64> = pts.iter().flat_map(|p| [p[0], p[1]]).collect();
    let c = &coords[..];
    if n < 3 { return Vec::new(); }
    let max_tri = (2 * n).saturating_sub(5);
    let hash_size = (n as f64).sqrt().ceil() as usize;
    let mut ids: Vec<u32> = (0..n as u32).collect();
    let mut dists = vec![0f64; n];
    let mut hull_hash = vec![-1i32; hash_size];

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for i in 0..n {
        let x = c[2 * i];
        let y = c[2 * i + 1];
        if x < min_x { min_x = x; }
        if y < min_y { min_y = y; }
        if x > max_x { max_x = x; }
        if y > max_y { max_y = y; }
    }
    let cx = (min_x + max_x) / 2.0;
    let cy = (min_y + max_y) / 2.0;

    let mut min_dist = f64::INFINITY;
    let (mut i0, mut i1, mut i2) = (usize::MAX, usize::MAX, usize::MAX);
    for i in 0..n {
        let d = dist(cx, cy, c[2 * i], c[2 * i + 1]);
        if d < min_dist { i0 = i; min_dist = d; }
    }
    if i0 == usize::MAX { return Vec::new(); }
    let (i0x, i0y) = (c[2 * i0], c[2 * i0 + 1]);
    min_dist = f64::INFINITY;
    for i in 0..n {
        if i == i0 { continue; }
        let d = dist(i0x, i0y, c[2 * i], c[2 * i + 1]);
        if d < min_dist && d > 0.0 { i1 = i; min_dist = d; }
    }
    if i1 == usize::MAX { return Vec::new(); }
    let (mut i1x, mut i1y) = (c[2 * i1], c[2 * i1 + 1]);
    let mut min_radius = f64::INFINITY;
    for i in 0..n {
        if i == i0 || i == i1 { continue; }
        let r = circumradius(i0x, i0y, i1x, i1y, c[2 * i], c[2 * i + 1]);
        if r < min_radius { i2 = i; min_radius = r; }
    }
    if min_radius == f64::INFINITY || i2 == usize::MAX {
        // all collinear: Delaunator returns a hull and no triangles
        return Vec::new();
    }
    let (mut i2x, mut i2y) = (c[2 * i2], c[2 * i2 + 1]);

    // swap the order of the seed points for counter-clockwise orientation
    if orient2d(i0x, i0y, i1x, i1y, i2x, i2y) < 0.0 {
        std::mem::swap(&mut i1, &mut i2);
        std::mem::swap(&mut i1x, &mut i2x);
        std::mem::swap(&mut i1y, &mut i2y);
    }
    let (ccx, ccy) = circumcenter(i0x, i0y, i1x, i1y, i2x, i2y);
    for i in 0..n { dists[i] = dist(c[2 * i], c[2 * i + 1], ccx, ccy); }
    quicksort(&mut ids, &dists, 0, n as i64 - 1);

    let mut d = Del {
        coords: c,
        triangles: vec![0u32; max_tri * 3],
        halfedges: vec![0i32; max_tri * 3],
        hull_prev: vec![0u32; n],
        hull_next: vec![0u32; n],
        hull_tri: vec![0u32; n],
        hull_start: i0 as u32,
        tlen: 0,
        edge_stack: vec![0u32; 512],
    };
    let mut hull_size = 3usize;
    let (u0, u1, u2) = (i0 as u32, i1 as u32, i2 as u32);
    d.hull_next[i0] = u1; d.hull_prev[i2] = u1;
    d.hull_next[i1] = u2; d.hull_prev[i0] = u2;
    d.hull_next[i2] = u0; d.hull_prev[i1] = u0;
    d.hull_tri[i0] = 0;
    d.hull_tri[i1] = 1;
    d.hull_tri[i2] = 2;
    hull_hash[hash_key(i0x, i0y, ccx, ccy, hash_size) as usize] = i0 as i32;
    hull_hash[hash_key(i1x, i1y, ccx, ccy, hash_size) as usize] = i1 as i32;
    hull_hash[hash_key(i2x, i2y, ccx, ccy, hash_size) as usize] = i2 as i32;
    d.add_triangle(u0, u1, u2, -1, -1, -1);

    let (mut xp, mut yp) = (f64::NAN, f64::NAN);
    for (k, &id) in ids.iter().enumerate() {
        let i = id as usize;
        let x = c[2 * i];
        let y = c[2 * i + 1];
        // skip near-duplicate points
        if k > 0 && (x - xp).abs() <= EPSILON && (y - yp).abs() <= EPSILON { continue; }
        xp = x;
        yp = y;
        // skip seed triangle points
        if i == i0 || i == i1 || i == i2 { continue; }

        // find a visible edge on the convex hull using the edge hash
        let mut start: i32 = 0;
        let key = hash_key(x, y, ccx, ccy, hash_size);
        for j in 0..hash_size {
            start = hull_hash[((key + j as i64) % hash_size as i64) as usize];
            if start != -1 && start as u32 != d.hull_next[start as usize] { break; }
        }
        if start < 0 { continue; } // the JavaScript would read hullPrev[-1]; never reached on real data
        let start = d.hull_prev[start as usize];
        let mut e = start;
        let mut q;
        let mut lost = false;
        loop {
            q = d.hull_next[e as usize];
            if orient2d(x, y, c[2 * e as usize], c[2 * e as usize + 1], c[2 * q as usize], c[2 * q as usize + 1]) >= 0.0 {
                e = q;
                if e == start { lost = true; break; }
            } else { break; }
        }
        if lost { continue; } // likely a near-duplicate point; skip it

        // add the first triangle from the point
        let ht = d.hull_tri[e as usize] as i32;
        let mut t = d.add_triangle(e, i as u32, d.hull_next[e as usize], -1, -1, ht);
        // recursively flip triangles until they satisfy the Delaunay condition
        d.hull_tri[i] = d.legalize(t + 2);
        d.hull_tri[e as usize] = t as u32;
        hull_size += 1;

        // walk forward through the hull, adding more triangles and flipping
        let mut nn = d.hull_next[e as usize];
        loop {
            q = d.hull_next[nn as usize];
            if orient2d(x, y, c[2 * nn as usize], c[2 * nn as usize + 1], c[2 * q as usize], c[2 * q as usize + 1]) < 0.0 {
                let (hi, hn) = (d.hull_tri[i] as i32, d.hull_tri[nn as usize] as i32);
                t = d.add_triangle(nn, i as u32, q, hi, -1, hn);
                d.hull_tri[i] = d.legalize(t + 2);
                d.hull_next[nn as usize] = nn; // mark as removed
                hull_size -= 1;
                nn = q;
            } else { break; }
        }

        // walk backward from the other side, adding more triangles and flipping
        if e == start {
            loop {
                q = d.hull_prev[e as usize];
                if orient2d(x, y, c[2 * q as usize], c[2 * q as usize + 1], c[2 * e as usize], c[2 * e as usize + 1]) < 0.0 {
                    let (he, hq) = (d.hull_tri[e as usize] as i32, d.hull_tri[q as usize] as i32);
                    t = d.add_triangle(q, i as u32, e, -1, he, hq);
                    d.legalize(t + 2);
                    d.hull_tri[q as usize] = t as u32;
                    d.hull_next[e as usize] = e; // mark as removed
                    hull_size -= 1;
                    e = q;
                } else { break; }
            }
        }

        // update the hull indices
        d.hull_start = e;
        d.hull_prev[i] = e;
        d.hull_next[e as usize] = i as u32;
        d.hull_prev[nn as usize] = i as u32;
        d.hull_next[i] = nn;

        // save the two new edges in the hash table
        hull_hash[hash_key(x, y, ccx, ccy, hash_size) as usize] = i as i32;
        hull_hash[hash_key(c[2 * e as usize], c[2 * e as usize + 1], ccx, ccy, hash_size) as usize] = e as i32;
    }
    let _ = hull_size;
    d.triangles.truncate(d.tlen);
    d.triangles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orient_signs() {
        // (ay-cy)(bx-cx) - (ax-cx)(by-cy) for a counter-clockwise triangle is negative
        assert!(orient2d(0.0, 0.0, 1.0, 0.0, 0.0, 1.0) < 0.0);
        assert!(orient2d(0.0, 0.0, 0.0, 1.0, 1.0, 0.0) > 0.0);
        assert_eq!(orient2d(0.0, 0.0, 1.0, 1.0, 2.0, 2.0), 0.0);
        // a near-collinear case that needs the exact path still gets a sign
        let v = orient2d(0.5, 0.5, 12.0, 12.0, 24.0, 24.0 + 1e-13);
        assert!(v != 0.0);
    }

    #[test]
    fn square_grid_triangulates_completely() {
        let mut pts = Vec::new();
        for j in 0..10 { for i in 0..10 { pts.push([i as f64, j as f64]); } }
        let t = triangulate(&pts);
        // a convex point set of n points with h on the hull: 2n - h - 2 triangles
        assert_eq!(t.len() / 3, 2 * 100 - 36 - 2);
        let mut area = 0.0;
        for k in 0..t.len() / 3 {
            let (a, b, c) = (pts[t[3 * k] as usize], pts[t[3 * k + 1] as usize], pts[t[3 * k + 2] as usize]);
            area += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0;
        }
        assert!((area.abs() - 81.0).abs() < 1e-9, "area {area}");
    }
}
