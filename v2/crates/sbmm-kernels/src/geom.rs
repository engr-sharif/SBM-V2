//! The shared geometry: the ring-aware Douglas–Peucker `simplifyPath`,
//! marching squares with its endpoint chaining (`marchOne`), and `traceMask`.
//!
//! THE CHAINING KEY IS JAVASCRIPT'S. `js/compute.js` chains segments through a
//! Map keyed by `Math.round(p*10)` on each axis, and `Math.round` is
//! round-half-UP, not Rust's round-half-away-from-zero; the key here says
//! `(v + 0.5).floor()` for that reason. The hash tables are hand-written and
//! deterministically seeded: an answer that depended on a hash seed would not
//! be a kernel, and `wasm32-unknown-unknown` has no entropy for std's
//! `RandomState` anyway.

#[inline]
fn js_round_i(v: f64) -> i64 { (v + 0.5).floor() as i64 }

#[inline]
fn pkey(x: f64, y: f64) -> u64 {
    ((js_round_i(x * 10.0) as u64) << 32) | (js_round_i(y * 10.0) as u32 as u64)
}

#[inline]
fn mix(mut k: u64) -> u64 {
    k ^= k >> 33; k = k.wrapping_mul(0xff51afd7ed558ccd);
    k ^= k >> 33; k = k.wrapping_mul(0xc4ceb9fe1a85ec53);
    k ^ (k >> 33)
}

/// key -> u32 value, open addressing, linear probe. `EMPTY` is `u64::MAX`.
pub(crate) struct U64Map { k: Vec<u64>, v: Vec<u32>, mask: usize, n: usize }
const EMPTY: u64 = u64::MAX;

impl U64Map {
    pub fn new(cap: usize) -> U64Map {
        let mut c = 16usize;
        while c < cap * 2 { c <<= 1; }
        U64Map { k: vec![EMPTY; c], v: vec![0; c], mask: c - 1, n: 0 }
    }
    fn grow(&mut self) {
        let c = self.k.len() * 2;
        let (ok, ov) = (core::mem::take(&mut self.k), core::mem::take(&mut self.v));
        self.k = vec![EMPTY; c]; self.v = vec![0; c]; self.mask = c - 1;
        for i in 0..ok.len() {
            if ok[i] == EMPTY { continue; }
            let mut p = (mix(ok[i]) as usize) & self.mask;
            while self.k[p] != EMPTY { p = (p + 1) & self.mask; }
            self.k[p] = ok[i]; self.v[p] = ov[i];
        }
    }
    #[inline]
    pub fn get(&self, key: u64) -> Option<u32> {
        let mut p = (mix(key) as usize) & self.mask;
        loop {
            if self.k[p] == EMPTY { return None; }
            if self.k[p] == key { return Some(self.v[p]); }
            p = (p + 1) & self.mask;
        }
    }
    /// Insert if absent, answering the value that is there afterwards.
    #[inline]
    pub fn entry(&mut self, key: u64, val: u32) -> u32 {
        if self.n * 2 >= self.k.len() { self.grow(); }
        let mut p = (mix(key) as usize) & self.mask;
        loop {
            if self.k[p] == EMPTY { self.k[p] = key; self.v[p] = val; self.n += 1; return val; }
            if self.k[p] == key { return self.v[p]; }
            p = (p + 1) & self.mask;
        }
    }
    /// `true` when the key was new.
    #[inline]
    pub fn insert(&mut self, key: u64) -> bool {
        if self.n * 2 >= self.k.len() { self.grow(); }
        let mut p = (mix(key) as usize) & self.mask;
        loop {
            if self.k[p] == EMPTY { self.k[p] = key; self.v[p] = 1; self.n += 1; return true; }
            if self.k[p] == key { return false; }
            p = (p + 1) & self.mask;
        }
    }
    #[inline]
    pub fn has(&self, key: u64) -> bool { self.get(key).is_some() }
}

/// V8's two-argument `Math.hypot`: it scales by the larger magnitude first, so
/// it is not `sqrt(a*a + b*b)` to the bit. Lengths compared against goldens
/// go through this.
#[inline]
pub fn hypot(a: f64, b: f64) -> f64 {
    let (x, y) = (a.abs(), b.abs());
    let m = if x > y { x } else { y };
    if m == 0.0 { return 0.0; }
    if m.is_infinite() { return f64::INFINITY; }
    let (x, y) = (x / m, y / m);
    m * (x * x + y * y).sqrt()
}

// ------------------------------------------- Douglas–Peucker, ring-aware ---
//
// Both functions work on indices so the same code simplifies 2-D points and
// the raindrop's 3-D vertices (the JavaScript passes [x, y, z] arrays and
// reads only x and y).

fn simplify_line_idx(pts: &[[f64; 2]], lo: usize, hi: usize, tol: f64) -> Vec<usize> {
    let n = hi - lo;
    if n < 3 { return (lo..hi).collect(); }
    let p = &pts[lo..hi];
    let mut keep = vec![0u8; n];
    keep[0] = 1; keep[n - 1] = 1;
    let mut stack: Vec<(usize, usize)> = vec![(0, n - 1)];
    while let Some((i0, i1)) = stack.pop() {
        let a = p[i0];
        let b = p[i1];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let mut l = hypot(dx, dy);
        if l == 0.0 { l = 1e-9; }
        let mut dmax = -1f64;
        let mut imax = usize::MAX;
        let mut i = i0 + 1;
        while i < i1 {
            let d = (dx * (a[1] - p[i][1]) - dy * (a[0] - p[i][0])).abs() / l;
            if d > dmax { dmax = d; imax = i; }
            i += 1;
        }
        if dmax > tol && imax != usize::MAX {
            keep[imax] = 1;
            stack.push((i0, imax));
            stack.push((imax, i1));
        }
    }
    (0..n).filter(|k| keep[*k] != 0).map(|k| k + lo).collect()
}

/// The indices `simplifyPath` keeps, in order.
pub(crate) fn simplify_path_idx(pts: &[[f64; 2]], tol: f64) -> Vec<usize> {
    let n = pts.len();
    if n < 5 { return (0..n).collect(); }
    let a = pts[0];
    let b = pts[n - 1];
    if (a[0] - b[0]).abs() > 1e-9 || (a[1] - b[1]).abs() > 1e-9 { return simplify_line_idx(pts, 0, n, tol); }
    let mut far = 0usize;
    let mut fd = -1f64;
    for (i, p) in pts.iter().enumerate().take(n - 1).skip(1) {
        let d = (p[0] - a[0]) * (p[0] - a[0]) + (p[1] - a[1]) * (p[1] - a[1]);
        if d > fd { fd = d; far = i; }
    }
    if far < 2 || far > n - 3 { return (0..n).collect(); }
    let mut out = simplify_line_idx(pts, 0, far + 1, tol);
    let h2 = simplify_line_idx(pts, far, n, tol);
    out.extend_from_slice(&h2[1..]);
    out
}

/// Douglas–Peucker over a path that may be a CLOSED ring (`simplifyPath`).
///
/// Plain DP anchors on the first and last vertex; when those are the same
/// point — which is exactly what a closed marching-squares ring produces — the
/// baseline has zero length and the whole ring collapses. Splitting the ring at
/// its farthest vertex first gives DP two well-formed open halves. Paths of
/// fewer than five vertices are returned unchanged.
pub fn simplify_path(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    simplify_path_idx(pts, tol).into_iter().map(|i| pts[i]).collect()
}

/// `simplifyPath` over `[x, y, z]` vertices; z rides along, untouched.
pub fn simplify_path3(pts: &[[f64; 3]], tol: f64) -> Vec<[f64; 3]> {
    let xy: Vec<[f64; 2]> = pts.iter().map(|p| [p[0], p[1]]).collect();
    simplify_path_idx(&xy, tol).into_iter().map(|i| pts[i]).collect()
}

// --------------------------------------- marching squares + the chaining ---

// Written out rather than `clamp` so the NaN path is visibly the JavaScript's.
#[allow(clippy::manual_clamp)]
#[inline]
pub(crate) fn frac(a: f64, b: f64, lv: f64) -> f64 {
    if (b - a).abs() < 1e-12 { return 0.5; }
    let t = (lv - a) / (b - a);
    if t < 0.0 { 0.0 } else if t > 1.0 { 1.0 } else { t }
}

/// The segment list marching squares builds, in the JavaScript's order.
#[derive(Default)]
pub(crate) struct MarchSegs { pub a: Vec<[f64; 2]>, pub b: Vec<[f64; 2]> }
impl MarchSegs {
    #[inline]
    pub fn push(&mut self, p: [f64; 2], q: [f64; 2]) { self.a.push(p); self.b.push(q); }
    #[inline]
    pub fn clear(&mut self) { self.a.clear(); self.b.clear(); }
    #[inline]
    pub fn len(&self) -> usize { self.a.len() }
}

/// The marching-squares case table, shared by `march_one` and `contours`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn case_segs(segs: &mut MarchSegs, idx: u8, bot: [f64; 2], right: [f64; 2],
                        top: [f64; 2], left: [f64; 2]) {
    match idx {
        1 | 14 => segs.push(left, bot),
        2 | 13 => segs.push(bot, right),
        3 | 12 => segs.push(left, right),
        4 | 11 => segs.push(right, top),
        6 | 9 => segs.push(bot, top),
        7 | 8 => segs.push(left, top),
        5 => { segs.push(left, bot); segs.push(right, top); }
        10 => { segs.push(bot, right); segs.push(left, top); }
        _ => {}
    }
}

/// The endpoint chaining shared by `marchOne` and `contoursFromGrid`. Returns
/// the raw chained polylines; each caller applies its own simplify tolerance
/// and keep rule. `guard_max` is the per-SEED-line step cap, shared across
/// the two directions exactly as the JavaScript declares it.
pub(crate) fn march_chain(segs: &MarchSegs, guard_max: u32) -> Vec<Vec<[f64; 2]>> {
    let ns = segs.len();
    let mut lines: Vec<Vec<[f64; 2]>> = Vec::new();
    if ns == 0 { return lines; }
    let (sa, sb) = (&segs.a, &segs.b);

    // point ids by the rounded key, in first-seen order (the Map's own order)
    let mut pmap = U64Map::new(ns * 2);
    let mut npts = 0u32;
    let mut ka: Vec<u32> = Vec::with_capacity(ns);
    let mut kb: Vec<u32> = Vec::with_capacity(ns);
    for e in 0..ns {
        let a = pmap.entry(pkey(sa[e][0], sa[e][1]), npts);
        if a == npts { npts += 1; }
        let b = pmap.entry(pkey(sb[e][0], sb[e][1]), npts);
        if b == npts { npts += 1; }
        ka.push(a);
        kb.push(b);
    }
    // pools, in insertion order: segs.get(ka).push([a,b]); segs.get(kb).push([b,a])
    let mut pool: Vec<Vec<u32>> = vec![Vec::new(); npts as usize];
    for e in 0..ns {
        pool[ka[e] as usize].push((e as u32) << 1);
        pool[kb[e] as usize].push(((e as u32) << 1) | 1);
    }
    #[inline]
    fn dkey(from: u32, to: u32) -> u64 { ((from as u64) << 32) | to as u64 }

    let mut used = U64Map::new(ns * 4);
    let mut line: std::collections::VecDeque<[f64; 2]> = std::collections::VecDeque::new();

    for e in 0..ns {
        if used.has(dkey(ka[e], kb[e])) { continue; }
        line.clear();
        line.push_back(sa[e]);
        line.push_back(sb[e]);
        let mut head = ka[e];
        let mut tail = kb[e];
        used.insert(dkey(ka[e], kb[e]));
        used.insert(dkey(kb[e], ka[e]));
        let mut guard = 0u32;
        for di in 0..2 {
            let dir_end = di == 0; // dirs = [1, 0]
            loop {
                let g = guard; guard += 1;
                if g >= guard_max { break; }
                let end = if dir_end { tail } else { head };
                let mut cand: i64 = -1;
                for &pe in pool[end as usize].iter() {
                    let seg = (pe >> 1) as usize;
                    let (f, t) = if pe & 1 == 0 { (ka[seg], kb[seg]) } else { (kb[seg], ka[seg]) };
                    if !used.has(dkey(f, t)) { cand = pe as i64; break; }
                }
                if cand < 0 { break; }
                let pe = cand as u32;
                let seg = (pe >> 1) as usize;
                let (f, t, tp) = if pe & 1 == 0 { (ka[seg], kb[seg], sb[seg]) }
                                 else { (kb[seg], ka[seg], sa[seg]) };
                used.insert(dkey(f, t));
                used.insert(dkey(t, f));
                if dir_end { line.push_back(tp); tail = t; } else { line.push_front(tp); head = t; }
            }
        }
        lines.push(line.iter().copied().collect());
    }
    lines
}

/// `marchOne`: the `lv` contour of an `nx * ny` grid (south-up, NaN skipped),
/// chained, each line simplified at `simp` (the app passes `cell * 0.35`;
/// `<= 0` for none) and kept when it has at least three vertices.
#[allow(clippy::too_many_arguments)]
pub fn march_one(z: &[f32], nx: usize, ny: usize, cell: f64, x0: f64, y0: f64, lv: f64, simp: f64)
    -> Vec<Vec<[f64; 2]>>
{
    let mut segs = MarchSegs::default();
    for j in 0..ny.saturating_sub(1) {
        for i in 0..nx.saturating_sub(1) {
            let za = z[j * nx + i] as f64;
            let zb = z[j * nx + i + 1] as f64;
            let zc = z[(j + 1) * nx + i + 1] as f64;
            let zd = z[(j + 1) * nx + i] as f64;
            if za.is_nan() || zb.is_nan() || zc.is_nan() || zd.is_nan() { continue; }
            let mut idx = 0u8;
            if za >= lv { idx |= 1; }
            if zb >= lv { idx |= 2; }
            if zc >= lv { idx |= 4; }
            if zd >= lv { idx |= 8; }
            if idx == 0 || idx == 15 { continue; }
            let x = x0 + i as f64 * cell;
            let y = y0 + j as f64 * cell;
            let c = cell;
            let bot = [x + c * frac(za, zb, lv), y];
            let right = [x + c, y + c * frac(zb, zc, lv)];
            let top = [x + c * frac(zd, zc, lv), y + c];
            let left = [x, y + c * frac(za, zd, lv)];
            case_segs(&mut segs, idx, bot, right, top, left);
        }
    }
    let mut out = Vec::new();
    for v in march_chain(&segs, 200000) {
        let v = if v.len() >= 3 && simp > 0.0 { simplify_path(&v, simp) } else { v };
        if v.len() >= 3 { out.push(v); }
    }
    out
}

/// A traced ring: its vertices, its shoelace area and whether the marching
/// squares line closed on itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring { pub pts: Vec<[f64; 2]>, pub area: f64, pub closed: bool }

/// `ringArea`: the shoelace area of a ring (absolute).
pub fn ring_area(l: &[[f64; 2]]) -> f64 {
    let mut a = 0f64;
    let n = l.len();
    for i in 0..n {
        let p = l[i];
        let q = l[(i + 1) % n];
        a += p[0] * q[1] - q[0] * p[1];
    }
    a.abs() / 2.0
}

/// `traceMask`: the 0.5 contour of a 0/1 mask, simplified twice (by
/// `marchOne` at `0.35 * cell`, then at `tol`; `0` for none), sorted largest
/// first. The sort is stable, as the JavaScript's is, which matters when two
/// rings have exactly the same area.
pub fn trace_mask(mask: &[u8], w: usize, h: usize, cell: f64, x0: f64, y0: f64, tol: f64) -> Vec<Ring> {
    let f: Vec<f32> = mask.iter().map(|&m| if m != 0 { 1.0 } else { 0.0 }).collect();
    let lines = march_one(&f, w, h, cell, x0, y0, 0.5, cell * 0.35);
    let mut rings: Vec<Ring> = Vec::new();
    for l in lines {
        if l.len() < 4 { continue; }
        let closed = (l[0][0] - l[l.len() - 1][0]).abs() < 1e-6
                  && (l[0][1] - l[l.len() - 1][1]).abs() < 1e-6;
        let r = if tol != 0.0 { simplify_path(&l, tol) } else { l };
        if r.len() < 4 { continue; }
        let a = ring_area(&r);
        rings.push(Ring { pts: r, area: a, closed });
    }
    rings.sort_by(|a, b| b.area.partial_cmp(&a.area).unwrap_or(core::cmp::Ordering::Equal));
    rings
}

/// `maskRings`: the rings of a cell mask, traced in the mask's own bounding
/// box (`[i0, j0, i1, j1]`) padded one cell, so a ring that does not touch the
/// window edge always closes.
#[allow(clippy::too_many_arguments)]
pub fn mask_rings(mask: &[u8], w: usize, h: usize, cell: f64, x0: f64, y0: f64,
                  bb: [i32; 4], tol: f64) -> Vec<Vec<[f64; 2]>>
{
    let i0 = (bb[0] - 1).max(0) as usize;
    let j0 = (bb[1] - 1).max(0) as usize;
    let i1 = (bb[2] + 1).min(w as i32 - 1);
    let j1 = (bb[3] + 1).min(h as i32 - 1);
    if i1 < i0 as i32 || j1 < j0 as i32 { return Vec::new(); }
    let (i1, j1) = (i1 as usize, j1 as usize);
    let bw = i1 - i0 + 1;
    let bh = j1 - j0 + 1;
    if bw < 2 || bh < 2 { return Vec::new(); }
    let mut sub = vec![0u8; bw * bh];
    for j in 0..bh {
        for i in 0..bw { sub[j * bw + i] = mask[(j0 + j) * w + i0 + i]; }
    }
    trace_mask(&sub, bw, bh, cell, x0 + i0 as f64 * cell, y0 + j0 as f64 * cell, tol)
        .into_iter().map(|r| r.pts).collect()
}

/// `pondRings`: the outline of every cell of `ids` equal to `id`, traced in
/// the bounding box padded one cell, simplified at half a cell.
#[allow(clippy::too_many_arguments)]
pub(crate) fn id_rings(ids: &[i32], id: i32, w: usize, h: usize, cell: f64, x0: f64, y0: f64,
                       bb: [i32; 4]) -> Vec<Vec<[f64; 2]>>
{
    let i0 = (bb[0] - 1).max(0) as usize;
    let j0 = (bb[1] - 1).max(0) as usize;
    let i1 = (bb[2] + 1).min(w as i32 - 1);
    let j1 = (bb[3] + 1).min(h as i32 - 1);
    if i1 < i0 as i32 || j1 < j0 as i32 { return Vec::new(); }
    let (i1, j1) = (i1 as usize, j1 as usize);
    let bw = i1 - i0 + 1;
    let bh = j1 - j0 + 1;
    if bw < 2 || bh < 2 { return Vec::new(); }
    let mut sub = vec![0u8; bw * bh];
    for j in 0..bh {
        for i in 0..bw { sub[j * bw + i] = if ids[(j0 + j) * w + i0 + i] == id { 1 } else { 0 }; }
    }
    trace_mask(&sub, bw, bh, cell, x0 + i0 as f64 * cell, y0 + j0 as f64 * cell, 0.5 * cell)
        .into_iter().map(|r| r.pts).collect()
}

/// `ringMask`: even-odd scanline rasterisation of a ring onto a window's cell
/// centres, with `pointInPoly`'s inclusion rule.
pub fn ring_mask(ring: &[[f64; 2]], w: usize, h: usize, cell: f64, x0: f64, y0: f64) -> Vec<u8> {
    let mut mask = vec![0u8; w * h];
    let np = ring.len();
    if np < 3 { return mask; }
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for p in ring {
        if p[1] < ymin { ymin = p[1]; }
        if p[1] > ymax { ymax = p[1]; }
    }
    let j0 = ((ymin - y0) / cell).ceil().max(0.0);
    let j1 = ((ymax - y0) / cell).floor().min(h as f64 - 1.0);
    if j1 < j0 { return mask; }
    let mut xs: Vec<f64> = Vec::new();
    let mut j = j0 as i64;
    while j <= j1 as i64 {
        let py = y0 + j as f64 * cell;
        xs.clear();
        for i in 0..np {
            let a = ring[i];
            let b = ring[(i + 1) % np];
            if (a[1] > py) != (b[1] > py) { xs.push((b[0] - a[0]) * (py - a[1]) / (b[1] - a[1]) + a[0]); }
        }
        if xs.len() >= 2 {
            xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(core::cmp::Ordering::Equal));
            let mut s = 0usize;
            while s + 1 < xs.len() {
                let ia = ((xs[s] - x0) / cell).ceil().max(0.0) as i64;
                let ib = (((xs[s + 1] - x0) / cell).ceil() - 1.0).min(w as f64 - 1.0) as i64;
                let mut i = ia;
                while i <= ib { mask[j as usize * w + i as usize] = 1; i += 1; }
                s += 2;
            }
        }
        j += 1;
    }
    mask
}

/// `dilateMask`: a square dilation of radius `r` cells, as two box passes.
pub fn dilate_mask(m: &[u8], w: usize, h: usize, r: i64) -> Vec<u8> {
    if r <= 0 { return m.to_vec(); }
    let (wi, hi) = (w as i64, h as i64);
    let mut a = vec![0u8; w * h];
    let mut b = vec![0u8; w * h];
    for j in 0..hi {
        let base = j * wi;
        let mut s: i64 = 0;
        let mut i = 0;
        while i <= r && i < wi { s += m[(base + i) as usize] as i64; i += 1; }
        for i in 0..wi {
            a[(base + i) as usize] = if s > 0 { 1 } else { 0 };
            if i + r + 1 < wi { s += m[(base + i + r + 1) as usize] as i64; }
            if i - r >= 0 { s -= m[(base + i - r) as usize] as i64; }
        }
    }
    for i in 0..wi {
        let mut s: i64 = 0;
        let mut j = 0;
        while j <= r && j < hi { s += a[(j * wi + i) as usize] as i64; j += 1; }
        for j in 0..hi {
            b[(j * wi + i) as usize] = if s > 0 { 1 } else { 0 };
            if j + r + 1 < hi { s += a[((j + r + 1) * wi + i) as usize] as i64; }
            if j - r >= 0 { s -= a[((j - r) * wi + i) as usize] as i64; }
        }
    }
    b
}

// ------------------------------------------- V8's Math.atan2, to the bit ---
//
// `Math.atan2` in V8 is the classic fdlibm routine (`e_atan2.c` over
// `s_atan.c`), which is not correctly rounded and so is not the platform's
// `atan2` to the last bit. The D-infinity split feeds its angle straight into
// a share of the flow, so the routine is written out here as V8 carries it:
// the same constants, the same polynomial, the same branch on the high word.

#[allow(clippy::excessive_precision, clippy::approx_constant)]
const ATAN_HI: [f64; 4] = [
    4.63647609000806093515e-01, 7.85398163397448278999e-01,
    9.82793723247329054082e-01, 1.57079632679489655800e+00,
];
#[allow(clippy::excessive_precision, clippy::approx_constant)]
const ATAN_LO: [f64; 4] = [
    2.26987774529616870924e-17, 3.06161699786838301793e-17,
    1.39033110312309984516e-17, 6.12323399573676603587e-17,
];
#[allow(clippy::excessive_precision, clippy::approx_constant)]
const ATAN_T: [f64; 11] = [
    3.33333333333329318027e-01, -1.99999999998764832476e-01,
    1.42857142725034663711e-01, -1.11111104054623557880e-01,
    9.09088713343650656196e-02, -7.69187620504482999495e-02,
    6.66107313738753120669e-02, -5.83357013379057348645e-02,
    4.97687799461593236017e-02, -3.65315727442169155270e-02,
    1.62858201153657823623e-02,
];

#[inline]
fn hi_word(x: f64) -> i32 { (x.to_bits() >> 32) as u32 as i32 }
#[inline]
fn lo_word(x: f64) -> u32 { x.to_bits() as u32 }

/// fdlibm `atan` (V8 `base::ieee754::atan`).
pub fn js_atan(x0: f64) -> f64 {
    let mut x = x0;
    let hx = hi_word(x);
    let ix = hx & 0x7fff_ffff;
    let id: i32;
    if ix >= 0x4410_0000 {
        if ix > 0x7ff0_0000 || (ix == 0x7ff0_0000 && lo_word(x) != 0) { return x + x; }
        return if hx > 0 { ATAN_HI[3] + ATAN_LO[3] } else { -ATAN_HI[3] - ATAN_LO[3] };
    }
    if ix < 0x3fdc_0000 {
        if ix < 0x3e40_0000 { return x; }
        id = -1;
    } else {
        x = x.abs();
        if ix < 0x3ff3_0000 {
            if ix < 0x3fe6_0000 { id = 0; x = (2.0 * x - 1.0) / (2.0 + x); }
            else { id = 1; x = (x - 1.0) / (x + 1.0); }
        } else if ix < 0x4003_8000 { id = 2; x = (x - 1.5) / (1.0 + 1.5 * x); }
        else { id = 3; x = -1.0 / x; }
    }
    let z = x * x;
    let w = z * z;
    let t = &ATAN_T;
    let s1 = z * (t[0] + w * (t[2] + w * (t[4] + w * (t[6] + w * (t[8] + w * t[10])))));
    let s2 = w * (t[1] + w * (t[3] + w * (t[5] + w * (t[7] + w * t[9]))));
    if id < 0 { return x - x * (s1 + s2); }
    let k = id as usize;
    let zz = ATAN_HI[k] - ((x * (s1 + s2) - ATAN_LO[k]) - x);
    if hx < 0 { -zz } else { zz }
}

/// V8's `Math.atan2(y, x)` (fdlibm `__ieee754_atan2`).
#[allow(clippy::excessive_precision, clippy::approx_constant)]
pub fn js_atan2(y: f64, x: f64) -> f64 {
    const TINY: f64 = 1.0e-300;
    const PI_O_4: f64 = 7.8539816339744827900E-01;
    const PI_O_2: f64 = 1.5707963267948965580E+00;
    const PI: f64 = 3.1415926535897931160E+00;
    const PI_LO: f64 = 1.2246467991473531772E-16;
    let (hx, lx) = (hi_word(x), lo_word(x));
    let (hy, ly) = (hi_word(y), lo_word(y));
    let ix = hx & 0x7fff_ffff;
    let iy = hy & 0x7fff_ffff;
    let lxn = (lx != 0) as i32;
    let lyn = (ly != 0) as i32;
    if (ix | lxn) > 0x7ff0_0000 || (iy | lyn) > 0x7ff0_0000 { return x + y; }
    if (hx.wrapping_sub(0x3ff0_0000) as u32 | lx) == 0 { return js_atan(y); }
    let mut m = ((hy >> 31) & 1) | ((hx >> 30) & 2);
    if (iy as u32 | ly) == 0 {
        return match m { 0 | 1 => y, 2 => PI + TINY, _ => -PI - TINY };
    }
    if (ix as u32 | lx) == 0 { return if hy < 0 { -PI_O_2 - TINY } else { PI_O_2 + TINY }; }
    if ix == 0x7ff0_0000 {
        if iy == 0x7ff0_0000 {
            return match m { 0 => PI_O_4 + TINY, 1 => -PI_O_4 - TINY, 2 => 3.0 * PI_O_4 + TINY, _ => -3.0 * PI_O_4 - TINY };
        }
        return match m { 0 => 0.0, 1 => -0.0, 2 => PI + TINY, _ => -PI - TINY };
    }
    if iy == 0x7ff0_0000 { return if hy < 0 { -PI_O_2 - TINY } else { PI_O_2 + TINY }; }
    let k = (iy - ix) >> 20;
    let z;
    if k > 60 { z = PI_O_2 + 0.5 * PI_LO; m &= 1; }
    else if hx < 0 && k < -60 { z = 0.0; }
    else { z = js_atan((y / x).abs()); }
    match m {
        0 => z,
        1 => -z,
        2 => PI - (z - PI_LO),
        _ => (z - PI_LO) - PI,
    }
}

// ------------------------------- V8's Math.exp, Math.log, Math.pow ---------
//
// The design storm feeds `Math.exp`, `Math.log` and `Math.pow` straight into
// its numbers (the unit hydrograph's ordinates, the log-log rainfall curve,
// TR-55's sheet flow, the weir over a rim). V8 carries its own routines for
// all three, which are not the platform's to the last bit: on a wide spread of
// arguments the platform's `exp` differs from V8's in about one case in twelve,
// `ln` in one in forty and `powf` in one in eleven. They are written out here
// as V8 carries them. `exp` and `log` are the classic fdlibm routines (with
// V8's one addition, `exp(1)` returning E exactly); `pow` is fdlibm's with the
// one change V8 made to it — the last division takes `w + z*w` inside the
// denominator, `(z*t1) / ((t1 - 2) - (w + z*w))`, where fdlibm subtracts it
// after dividing — and with V8's guards on a zero denominator. The identity
// test in `tests/runoff.rs` compares all three with node over a spread of
// arguments and requires every one to be bit-identical.

#[inline]
fn with_hi(x: f64, hi: i32) -> f64 { f64::from_bits(((hi as u32 as u64) << 32) | (x.to_bits() & 0xffff_ffff)) }
#[inline]
fn with_lo(x: f64, lo: u32) -> f64 { f64::from_bits((x.to_bits() & 0xffff_ffff_0000_0000) | lo as u64) }
#[inline]
fn from_words(hi: i32, lo: u32) -> f64 { f64::from_bits(((hi as u32 as u64) << 32) | lo as u64) }

/// V8's `Math.exp(x)` (fdlibm `__ieee754_exp`, with `exp(1) == E`).
#[allow(clippy::excessive_precision, clippy::approx_constant)]
pub fn js_exp(x0: f64) -> f64 {
    const HALF: [f64; 2] = [0.5, -0.5];
    const HUGE: f64 = 1.0e+300;
    const TWOM1000: f64 = 9.33263618503218878990e-302;
    const TWO1023: f64 = 8.988465674311579539e307;
    const O_THRESHOLD: f64 = 7.09782712893383973096e+02;
    const U_THRESHOLD: f64 = -7.45133219101941108420e+02;
    const LN2HI: [f64; 2] = [6.93147180369123816490e-01, -6.93147180369123816490e-01];
    const LN2LO: [f64; 2] = [1.90821492927058770002e-10, -1.90821492927058770002e-10];
    const INVLN2: f64 = 1.44269504088896338700e+00;
    const P1: f64 = 1.66666666666666019037e-01;
    const P2: f64 = -2.77777777770155933842e-03;
    const P3: f64 = 6.61375632143793436117e-05;
    const P4: f64 = -1.65339022054652515390e-06;
    const P5: f64 = 4.13813679705723846039e-08;
    const E: f64 = 2.718281828459045;
    let mut x = x0;
    let mut hx = hi_word(x) as u32;
    let xsb = ((hx >> 31) & 1) as usize;
    hx &= 0x7fff_ffff;
    // non-finite and out-of-range arguments
    if hx >= 0x4086_2E42 {
        if hx >= 0x7ff0_0000 {
            if ((hx & 0xfffff) | lo_word(x)) != 0 { return x + x; }
            return if xsb == 0 { x } else { 0.0 };
        }
        if x > O_THRESHOLD { return HUGE * HUGE; }
        if x < U_THRESHOLD { return TWOM1000 * TWOM1000; }
    }
    // argument reduction
    let (mut hi, mut lo) = (0.0, 0.0);
    let k: i32;
    if hx > 0x3fd6_2e42 {
        if hx < 0x3FF0_A2B2 {
            if x == 1.0 { return E; }
            hi = x - LN2HI[xsb];
            lo = LN2LO[xsb];
            k = 1 - xsb as i32 - xsb as i32;
        } else {
            k = (INVLN2 * x + HALF[xsb]) as i32;
            let t = k as f64;
            hi = x - t * LN2HI[0];
            lo = t * LN2LO[0];
        }
        x = hi - lo;
    } else if hx < 0x3e30_0000 {
        if HUGE + x > 1.0 { return 1.0 + x; }
        k = 0;
    } else {
        k = 0;
    }
    // x is now in the primary range
    let t = x * x;
    let twopk = if k >= -1021 { from_words(0x3ff0_0000 + (k << 20), 0) }
                else { from_words(0x3ff0_0000 + ((k + 1000) << 20), 0) };
    let c = x - t * (P1 + t * (P2 + t * (P3 + t * (P4 + t * P5))));
    if k == 0 { return 1.0 - ((x * c) / (c - 2.0) - x); }
    let y = 1.0 - ((lo - (x * c) / (2.0 - c)) - hi);
    if k >= -1021 {
        if k == 1024 { return y * 2.0 * TWO1023; }
        y * twopk
    } else {
        y * twopk * TWOM1000
    }
}

/// V8's `Math.log(x)` (fdlibm `__ieee754_log`).
#[allow(clippy::excessive_precision, clippy::approx_constant)]
pub fn js_log(x0: f64) -> f64 {
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const TWO54: f64 = 1.80143985094819840000e+16;
    const LG1: f64 = 6.666666666666735130e-01;
    const LG2: f64 = 3.999999999940941908e-01;
    const LG3: f64 = 2.857142874366239149e-01;
    const LG4: f64 = 2.222219843214978396e-01;
    const LG5: f64 = 1.818357216161805012e-01;
    const LG6: f64 = 1.531383769920937332e-01;
    const LG7: f64 = 1.479819860511658591e-01;
    let mut x = x0;
    let mut hx = hi_word(x);
    let lx = lo_word(x);
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        if ((hx & 0x7fff_ffff) as u32 | lx) == 0 { return f64::NEG_INFINITY; }
        if hx < 0 { return f64::NAN; }
        // a subnormal: scale it up
        k -= 54;
        x *= TWO54;
        hx = hi_word(x);
    }
    if hx >= 0x7ff0_0000 { return x + x; }
    k += (hx >> 20) - 1023;
    hx &= 0x000f_ffff;
    let i = (hx + 0x95f64) & 0x10_0000;
    x = with_hi(x, hx | (i ^ 0x3ff0_0000)); // normalise x or x/2
    k += i >> 20;
    let f = x - 1.0;
    if (0x000f_ffff & (2 + hx)) < 3 {
        // |f| < 2**-20
        if f == 0.0 {
            if k == 0 { return 0.0; }
            let dk = k as f64;
            return dk * LN2_HI + dk * LN2_LO;
        }
        let r = f * f * (0.5 - 0.33333333333333333 * f);
        if k == 0 { return f - r; }
        let dk = k as f64;
        return dk * LN2_HI - ((r - dk * LN2_LO) - f);
    }
    let s = f / (2.0 + f);
    let dk = k as f64;
    let z = s * s;
    let mut i = hx - 0x6147a;
    let w = z * z;
    let j = 0x6b851 - hx;
    let t1 = w * (LG2 + w * (LG4 + w * LG6));
    let t2 = z * (LG1 + w * (LG3 + w * (LG5 + w * LG7)));
    i |= j;
    let r = t2 + t1;
    if i > 0 {
        let hfsq = 0.5 * f * f;
        if k == 0 { f - (hfsq - s * (hfsq + r)) }
        else { dk * LN2_HI - ((hfsq - (s * (hfsq + r) + dk * LN2_LO)) - f) }
    } else if k == 0 {
        f - s * (f - r)
    } else {
        dk * LN2_HI - ((s * (f - r) - dk * LN2_LO) - f)
    }
}

/// V8's `Math.log10(x)` (fdlibm `__ieee754_log10`, built on [`js_log`]): the
/// exponent is split off, the mantissa's natural log is scaled by 1/ln 10 and
/// the exponent's share is added in two parts. The TEM kernels take every
/// resistivity through it, and the platform's `log10` is not this routine to
/// the last bit (`tests/tem.rs` counts the cases).
#[allow(clippy::excessive_precision, clippy::approx_constant)]
pub fn js_log10(x0: f64) -> f64 {
    const TWO54: f64 = 1.80143985094819840000e+16;
    const IVLN10: f64 = 4.34294481903251816668e-01;
    const LOG10_2HI: f64 = 3.01029995663611771306e-01;
    const LOG10_2LO: f64 = 3.69423907715893078616e-13;
    let mut x = x0;
    let mut hx = hi_word(x);
    let mut lx = lo_word(x);
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        if ((hx & 0x7fff_ffff) as u32 | lx) == 0 { return f64::NEG_INFINITY; }
        if hx < 0 { return f64::NAN; }
        // a subnormal: scale it up
        k -= 54;
        x *= TWO54;
        hx = hi_word(x);
        lx = lo_word(x);
    }
    if hx >= 0x7ff0_0000 { return x + x; }
    if hx == 0x3ff0_0000 && lx == 0 { return 0.0; }
    k += (hx >> 20) - 1023;
    let i = ((k as u32) & 0x8000_0000) >> 31;
    hx = (hx & 0x000f_ffff) | ((0x3ff - i as i32) << 20);
    let y = (k + i as i32) as f64;
    x = from_words(hx, lx);
    let z = y * LOG10_2LO + IVLN10 * js_log(x);
    z + y * LOG10_2HI
}

/// V8's `Math.pow(x, y)`: fdlibm `__ieee754_pow` (the 5.3 special cases, so
/// `1 ** NaN` and `(±1) ** ±Infinity` are NaN as JavaScript wants) with V8's
/// own last step. See the section note.
#[allow(clippy::excessive_precision, clippy::approx_constant)]
pub fn js_pow(x: f64, y: f64) -> f64 {
    const BP: [f64; 2] = [1.0, 1.5];
    const DP_H: [f64; 2] = [0.0, 5.84962487220764160156e-01];
    const DP_L: [f64; 2] = [0.0, 1.35003920212974897128e-08];
    const TWO53: f64 = 9007199254740992.0;
    const HUGE: f64 = 1.0e300;
    const TINY: f64 = 1.0e-300;
    const L1: f64 = 5.99999999999994648725e-01;
    const L2: f64 = 4.28571428578550184252e-01;
    const L3: f64 = 3.33333329818377432918e-01;
    const L4: f64 = 2.72728123808534006489e-01;
    const L5: f64 = 2.30660745775561754067e-01;
    const L6: f64 = 2.06975017800338417784e-01;
    const P1: f64 = 1.66666666666666019037e-01;
    const P2: f64 = -2.77777777770155933842e-03;
    const P3: f64 = 6.61375632143793436117e-05;
    const P4: f64 = -1.65339022054652515390e-06;
    const P5: f64 = 4.13813679705723846039e-08;
    const LG2: f64 = 6.93147180559945286227e-01;
    const LG2_H: f64 = 6.93147182464599609375e-01;
    const LG2_L: f64 = -1.90465429995776804525e-09;
    const OVT: f64 = 8.0085662595372944372e-17;
    const CP: f64 = 9.61796693925975554329e-01;
    const CP_H: f64 = 9.61796700954437255859e-01;
    const CP_L: f64 = -7.02846165095275826516e-09;
    const IVLN2: f64 = 1.44269504088896338700e+00;
    const IVLN2_H: f64 = 1.44269502162933349609e+00;
    const IVLN2_L: f64 = 1.92596299112661746887e-08;

    let (hx, lx) = (hi_word(x), lo_word(x));
    let (hy, ly) = (hi_word(y), lo_word(y));
    let mut ix = hx & 0x7fff_ffff;
    let iy = hy & 0x7fff_ffff;

    // y == 0: x**0 = 1
    if (iy as u32 | ly) == 0 { return 1.0; }
    // either is NaN
    if ix > 0x7ff0_0000 || (ix == 0x7ff0_0000 && lx != 0) || iy > 0x7ff0_0000 || (iy == 0x7ff0_0000 && ly != 0) {
        return x + y;
    }
    // is y an odd (1) or even (2) integer, when x < 0
    let mut yisint = 0;
    if hx < 0 {
        if iy >= 0x4340_0000 { yisint = 2; }
        else if iy >= 0x3ff0_0000 {
            let k = (iy >> 20) - 0x3ff;
            if k > 20 {
                let j = ly >> (52 - k);
                if (j << (52 - k)) == ly { yisint = 2 - (j & 1) as i32; }
            } else if ly == 0 {
                let j = iy >> (20 - k);
                if (j << (20 - k)) == iy { yisint = 2 - (j & 1); }
            }
        }
    }
    // special values of y
    if ly == 0 {
        if iy == 0x7ff0_0000 {
            if ((ix - 0x3ff0_0000) as u32 | lx) == 0 { return f64::NAN; } // fdlibm's y - y
            if ix >= 0x3ff0_0000 { return if hy >= 0 { y } else { 0.0 }; }
            return if hy < 0 { -y } else { 0.0 };
        }
        if iy == 0x3ff0_0000 { return if hy < 0 { 1.0 / x } else { x }; }
        if hy == 0x4000_0000 { return x * x; }
        if hy == 0x3fe0_0000 && hx >= 0 { return x.sqrt(); }
    }
    let mut ax = x.abs();
    // special values of x: ±0, ±inf, ±1
    if lx == 0 && (ix == 0x7ff0_0000 || ix == 0 || ix == 0x3ff0_0000) {
        let mut z = ax;
        if hy < 0 { z = 1.0 / z; }
        if hx < 0 {
            if ((ix - 0x3ff0_0000) | yisint) == 0 { z = f64::NAN; } // (-1)**non-integer
            else if yisint == 1 { z = -z; }
        }
        return z;
    }
    // (hx >> 31) + 1, an arithmetic shift: 0 for a negative x, 1 otherwise
    let n0: i32 = (hx >> 31) + 1;
    if (n0 | yisint) == 0 { return f64::NAN; } // (x < 0)**non-integer
    let mut s = 1.0;
    if (n0 | (yisint - 1)) == 0 { s = -1.0; }

    let (t1, t2);
    if iy > 0x41e0_0000 {
        // |y| > 2**31
        if iy > 0x43f0_0000 {
            if ix <= 0x3fef_ffff { return if hy < 0 { HUGE * HUGE } else { TINY * TINY }; }
            if ix >= 0x3ff0_0000 { return if hy > 0 { HUGE * HUGE } else { TINY * TINY }; }
        }
        if ix < 0x3fef_ffff { return if hy < 0 { s * HUGE * HUGE } else { s * TINY * TINY }; }
        if ix > 0x3ff0_0000 { return if hy > 0 { s * HUGE * HUGE } else { s * TINY * TINY }; }
        let t = ax - 1.0;
        let w = (t * t) * (0.5 - t * (0.3333333333333333333333 - t * 0.25));
        let u = IVLN2_H * t;
        let v = t * IVLN2_L - w * IVLN2;
        let a = with_lo(u + v, 0);
        t1 = a;
        t2 = v - (a - u);
    } else {
        let mut n: i32 = 0;
        if ix < 0x0010_0000 { ax *= TWO53; n -= 53; ix = hi_word(ax); }
        n += (ix >> 20) - 0x3ff;
        let j = ix & 0x000f_ffff;
        ix = j | 0x3ff0_0000;
        let k: usize;
        if j <= 0x3988E { k = 0; } else if j < 0xBB67A { k = 1; } else { k = 0; n += 1; ix -= 0x0010_0000; }
        ax = with_hi(ax, ix);
        let u = ax - BP[k];
        // V8 guards this division; ax + bp[k] is at least 1 here, so the guard never fires
        let v = 1.0 / (ax + BP[k]);
        let ss = u * v;
        let s_h = with_lo(ss, 0);
        let t_h = from_words(((ix >> 1) | 0x2000_0000) + 0x0008_0000 + ((k as i32) << 18), 0);
        let t_l = ax - (t_h - BP[k]);
        let s_l = v * ((u - s_h * t_h) - s_h * t_l);
        let mut s2 = ss * ss;
        let mut r = s2 * s2 * (L1 + s2 * (L2 + s2 * (L3 + s2 * (L4 + s2 * (L5 + s2 * L6)))));
        r += s_l * (s_h + ss);
        s2 = s_h * s_h;
        let t_h = with_lo(3.0 + s2 + r, 0);
        let t_l = r - ((t_h - 3.0) - s2);
        let u = s_h * t_h;
        let v = s_l * t_h + t_l * ss;
        let p_h = with_lo(u + v, 0);
        let p_l = v - (p_h - u);
        let z_h = CP_H * p_h;
        let z_l = CP_L * p_h + p_l * CP + DP_L[k];
        let t = n as f64;
        let a = with_lo(((z_h + z_l) + DP_H[k]) + t, 0);
        t1 = a;
        t2 = z_l - (((a - t) - DP_H[k]) - z_h);
    }
    // (y1 + y2) * (t1 + t2)
    let y1 = with_lo(y, 0);
    let p_l = (y - y1) * t1 + y * t2;
    let mut p_h = y1 * t1;
    let mut z = p_l + p_h;
    let j = hi_word(z);
    let i = lo_word(z) as i32;
    if j >= 0x4090_0000 {
        if ((j - 0x4090_0000) | i) != 0 { return s * HUGE * HUGE; }
        if p_l + OVT > z - p_h { return s * HUGE * HUGE; }
    } else if (j & 0x7fff_ffff) >= 0x4090_cc00 {
        if (j.wrapping_sub(0xc090_cc00u32 as i32) | i) != 0 { return s * TINY * TINY; }
        if p_l <= z - p_h { return s * TINY * TINY; }
    }
    // 2**(p_h + p_l)
    let i = j & 0x7fff_ffff;
    let mut k = (i >> 20) - 0x3ff;
    let mut n: i32 = 0;
    if i > 0x3fe0_0000 {
        n = j + (0x0010_0000 >> (k + 1));
        k = ((n & 0x7fff_ffff) >> 20) - 0x3ff;
        let t = from_words(n & !(0x000f_ffff >> k), 0);
        n = ((n & 0x000f_ffff) | 0x0010_0000) >> (20 - k);
        if j < 0 { n = -n; }
        p_h -= t;
    }
    let t = with_lo(p_l + p_h, 0);
    let u = t * LG2_H;
    let v = (p_l - (t - p_h)) * LG2 + t * LG2_L;
    z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (P1 + t * (P2 + t * (P3 + t * (P4 + t * P5))));
    // V8's last division, with its guard on a zero denominator (the sign of
    // the infinity is the numerator's)
    let num = z * t1;
    let den = (t1 - 2.0) - (w + z * w);
    let r = if den == 0.0 {
        if num == 0.0 || num.is_nan() { f64::NAN } else if num >= 0.0 { f64::INFINITY } else { f64::NEG_INFINITY }
    } else {
        num / den
    };
    z = 1.0 - (r - z);
    let jz = hi_word(z).wrapping_add(n << 20);
    if (jz >> 20) <= 0 { z = scalbn(z, n); } else { z = with_hi(z, jz); }
    s * z
}

/// `scalbn(x, n)`: x times 2**n, exactly (only reached for a subnormal result).
fn scalbn(x: f64, n: i32) -> f64 {
    let mut y = x;
    let mut n = n;
    let p = |e: i32| f64::from_bits(((1023 + e) as u64) << 52);
    while n > 1023 { y *= p(1023); n -= 1023; }
    while n < -1022 { y *= p(-1022) * p(53); n += 1022 - 53; }
    y * p(n)
}
