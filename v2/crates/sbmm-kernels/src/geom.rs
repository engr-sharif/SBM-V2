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
