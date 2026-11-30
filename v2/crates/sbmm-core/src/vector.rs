//! Vector layers: points, lines and polygons, as they travel in the pack and
//! as the engine asks questions of them.
//!
//! ONE FORM for every layer the app draws — decision units, lot lines, the
//! storm network, sample points. A layer is a list of FEATURES; a feature has
//! a kind, a style class, a label and one or more PARTS (a line's runs, a
//! polygon's rings); a part is a run of coordinates. Nothing about how it is
//! drawn is in here: that is the layer's declaration (`catalog`), so the same
//! chunk is a map layer and a 3D layer.
//!
//! In the pack (`SBV1`) coordinates are integers of 1/128 ft from the pack's
//! origin, each a difference from the one before, as varints, deflated. A
//! polygon ring is stored WITHOUT its closing vertex.
//!
//! What the engine derives, all tested below:
//!   * `segments`  — every line and polygon edge, with the distance along its
//!                   part, which is what a draped line is drawn from;
//!   * `triangles` — polygons cut into triangles (holes honoured) for fills;
//!   * `Index`     — "what is near this point": the pick, for every layer.

use crate::pack::PackError;

/// Coordinates are kept to 1/128 ft in the pack: finer than any survey here.
pub const UNITS_PER_FT: f64 = 128.0;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Point = 0,
    Line = 1,
    Polygon = 2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: Kind,
    /// Which of the layer's style classes this feature is drawn in.
    pub class: u16,
    /// Its parts: `parts[part0 .. part0 + parts]`.
    pub part0: u32,
    pub parts: u32,
    /// What it is called (empty = unnamed).
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub start: u32,
    pub len: u32,
    /// A polygon ring that is a hole in the ring before the holes began.
    pub hole: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorLayer {
    pub features: Vec<Feature>,
    pub parts: Vec<Part>,
    /// World feet.
    pub coords: Vec<[f64; 2]>,
}

/// One edge of a line or of a polygon's outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub feature: u32,
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// Feet from the start of the part to `a` (for dashes).
    pub along: f64,
}

impl VectorLayer {
    pub fn part(&self, p: &Part) -> &[[f64; 2]] {
        &self.coords[p.start as usize..(p.start + p.len) as usize]
    }
    pub fn parts_of(&self, f: &Feature) -> &[Part] {
        &self.parts[f.part0 as usize..(f.part0 + f.parts) as usize]
    }

    /// Add a point feature.
    pub fn push_point(&mut self, class: u16, label: &str, at: [f64; 2]) {
        self.push(Kind::Point, class, label, &[(&[at][..], false)]);
    }
    /// Add a line of one or more runs.
    pub fn push_line(&mut self, class: u16, label: &str, runs: &[&[[f64; 2]]]) {
        let parts: Vec<(&[[f64; 2]], bool)> = runs.iter().map(|r| (*r, false)).collect();
        self.push(Kind::Line, class, label, &parts);
    }
    /// Add a polygon: rings as `(ring, is_hole)`. A ring given closed (last
    /// vertex equal to the first) is stored open.
    pub fn push_polygon(&mut self, class: u16, label: &str, rings: &[(&[[f64; 2]], bool)]) {
        self.push(Kind::Polygon, class, label, rings);
    }

    fn push(&mut self, kind: Kind, class: u16, label: &str, parts: &[(&[[f64; 2]], bool)]) {
        let part0 = self.parts.len() as u32;
        for (pts, hole) in parts {
            let mut pts = *pts;
            if kind == Kind::Polygon && pts.len() > 1 && pts.first() == pts.last() {
                pts = &pts[..pts.len() - 1];
            }
            let need = match kind {
                Kind::Point => 1,
                Kind::Line => 2,
                Kind::Polygon => 3,
            };
            if pts.len() < need {
                continue; // nothing to draw
            }
            self.parts.push(Part { start: self.coords.len() as u32, len: pts.len() as u32, hole: *hole });
            self.coords.extend_from_slice(pts);
        }
        let parts = self.parts.len() as u32 - part0;
        if parts > 0 {
            self.features.push(Feature { kind, class, part0, parts, label: label.to_string() });
        }
    }

    /// `[x0, y0, x1, y1]` of a feature.
    pub fn bbox(&self, f: &Feature) -> [f64; 4] {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in self.parts_of(f) {
            for c in self.part(p) {
                b = [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[0]), b[3].max(c[1])];
            }
        }
        b
    }

    /// Every edge of every line and polygon outline.
    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        for (fi, f) in self.features.iter().enumerate() {
            if f.kind == Kind::Point {
                continue;
            }
            for p in self.parts_of(f) {
                let pts = self.part(p);
                let n = if f.kind == Kind::Polygon { pts.len() } else { pts.len() - 1 };
                let mut along = 0.0;
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    out.push(Segment { feature: fi as u32, a, b, along });
                    along += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                }
            }
        }
        out
    }

    /// Every polygon, cut into triangles: `(feature, corners)`.
    pub fn triangles(&self) -> Vec<(u32, [[f64; 2]; 3])> {
        let mut out = Vec::new();
        for (fi, f) in self.features.iter().enumerate() {
            if f.kind != Kind::Polygon {
                continue;
            }
            // each outer ring with the holes that follow it
            let parts = self.parts_of(f);
            let mut i = 0;
            while i < parts.len() {
                let mut j = i + 1;
                while j < parts.len() && parts[j].hole {
                    j += 1;
                }
                let rings: Vec<&[[f64; 2]]> = parts[i..j].iter().map(|p| self.part(p)).collect();
                for t in triangulate(&rings) {
                    out.push((fi as u32, t));
                }
                i = j;
            }
        }
        out
    }

    /// Is the point inside the polygon feature (holes are outside)?
    pub fn contains(&self, f: &Feature, x: f64, y: f64) -> bool {
        if f.kind != Kind::Polygon {
            return false;
        }
        let mut inside = false;
        for p in self.parts_of(f) {
            let pts = self.part(p);
            let mut j = pts.len() - 1;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[j]);
                if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    }

    // ---- the pack ---------------------------------------------------------

    pub fn to_bytes(&self, origin: [f64; 2]) -> Vec<u8> {
        let mut raw = Vec::new();
        varint(&mut raw, self.features.len() as u64);
        for f in &self.features {
            raw.push(f.kind as u8);
            varint(&mut raw, f.class as u64);
            varint(&mut raw, f.parts as u64);
            varint(&mut raw, f.label.len() as u64);
            raw.extend_from_slice(f.label.as_bytes());
        }
        varint(&mut raw, self.parts.len() as u64);
        for p in &self.parts {
            varint(&mut raw, (p.len as u64) << 1 | p.hole as u64);
        }
        // every coordinate is a step from the one before it, across parts
        let (mut px, mut py) = (0i64, 0i64);
        for c in &self.coords {
            let (x, y) = (((c[0] - origin[0]) * UNITS_PER_FT).round() as i64, ((c[1] - origin[1]) * UNITS_PER_FT).round() as i64);
            varint(&mut raw, zigzag(x - px));
            varint(&mut raw, zigzag(y - py));
            (px, py) = (x, y);
        }
        let mut out = b"SBV1".to_vec();
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&raw, 9));
        out
    }

    pub fn from_bytes(bytes: &[u8], origin: [f64; 2]) -> Result<VectorLayer, PackError> {
        const BAD: PackError = PackError::Corrupt("vector chunk");
        if bytes.len() < 8 || &bytes[..4] != b"SBV1" {
            return Err(PackError::Corrupt("not a vector chunk"));
        }
        let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], n).map_err(|_| BAD)?;
        let mut r = Reader { b: &raw, i: 0 };
        let mut out = VectorLayer::default();
        let nf = r.varint()? as usize;
        let mut part0 = 0u32;
        for _ in 0..nf {
            let kind = match r.byte()? {
                0 => Kind::Point,
                1 => Kind::Line,
                2 => Kind::Polygon,
                _ => return Err(BAD),
            };
            let class = r.varint()? as u16;
            let parts = r.varint()? as u32;
            let len = r.varint()? as usize;
            let label = std::str::from_utf8(r.take(len)?).map_err(|_| BAD)?.to_string();
            out.features.push(Feature { kind, class, part0, parts, label });
            part0 = part0.checked_add(parts).ok_or(BAD)?;
        }
        let np = r.varint()? as usize;
        if np != part0 as usize {
            return Err(BAD);
        }
        let mut start = 0u32;
        for _ in 0..np {
            let v = r.varint()?;
            let len = (v >> 1) as u32;
            out.parts.push(Part { start, len, hole: v & 1 == 1 });
            start = start.checked_add(len).ok_or(BAD)?;
        }
        let (mut px, mut py) = (0i64, 0i64);
        out.coords.reserve(start as usize);
        for _ in 0..start {
            px += unzigzag(r.varint()?);
            py += unzigzag(r.varint()?);
            out.coords.push([origin[0] + px as f64 / UNITS_PER_FT, origin[1] + py as f64 / UNITS_PER_FT]);
        }
        Ok(out)
    }
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}
fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}
impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, PackError> {
        let v = *self.b.get(self.i).ok_or(PackError::Corrupt("vector chunk is short"))?;
        self.i += 1;
        Ok(v)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], PackError> {
        let s = self.b.get(self.i..self.i + n).ok_or(PackError::Corrupt("vector chunk is short"))?;
        self.i += n;
        Ok(s)
    }
    fn varint(&mut self) -> Result<u64, PackError> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let b = self.byte()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err(PackError::Corrupt("vector chunk"));
            }
        }
    }
}

// ---- triangulation ----------------------------------------------------------

fn area2(r: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    a
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn in_tri(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
}

/// Cut a polygon (an outer ring, then its holes) into triangles by clipping
/// ears. Rings may wind either way; a ring is not closed.
pub fn triangulate(rings: &[&[[f64; 2]]]) -> Vec<[[f64; 2]; 3]> {
    let Some(outer) = rings.first() else { return Vec::new() };
    // the outer ring counter-clockwise, relative to its first vertex (the
    // coordinates are millions of feet; the arithmetic below wants small numbers)
    let o = outer[0];
    let rel = |r: &[[f64; 2]], ccw: bool| -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = r.iter().map(|p| [p[0] - o[0], p[1] - o[1]]).collect();
        if (area2(&v) > 0.0) != ccw {
            v.reverse();
        }
        v
    };
    let mut poly = rel(outer, true);
    // each hole is spliced into the outline through a bridge to a vertex that sees it
    let mut holes: Vec<Vec<[f64; 2]>> = rings[1..].iter().filter(|h| h.len() >= 3).map(|h| rel(h, false)).collect();
    holes.sort_by(|a, b| {
        let mx = |h: &Vec<[f64; 2]>| h.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        mx(b).total_cmp(&mx(a))
    });
    for h in holes {
        let hi = (0..h.len()).max_by(|&a, &b| h[a][0].total_cmp(&h[b][0])).unwrap();
        // the nearest outline vertex the bridge to which crosses no edge
        let visible = |poly: &[[f64; 2]], pi: usize| -> bool {
            let (a, b) = (h[hi], poly[pi]);
            let hits = |ring: &[[f64; 2]], skip: Option<usize>| {
                (0..ring.len()).any(|i| {
                    let j = (i + 1) % ring.len();
                    if Some(i) == skip || Some(j) == skip {
                        return false;
                    }
                    let (c, d) = (ring[i], ring[j]);
                    cross(a, b, c) * cross(a, b, d) < 0.0 && cross(c, d, a) * cross(c, d, b) < 0.0
                })
            };
            !hits(poly, Some(pi)) && !hits(&h, Some(hi))
        };
        let mut order: Vec<usize> = (0..poly.len()).collect();
        let d2 = |p: [f64; 2]| (p[0] - h[hi][0]).powi(2) + (p[1] - h[hi][1]).powi(2);
        order.sort_by(|&a, &b| d2(poly[a]).total_cmp(&d2(poly[b])));
        let pi = order.iter().copied().find(|&pi| visible(&poly, pi)).unwrap_or(order[0]);
        let mut next = Vec::with_capacity(poly.len() + h.len() + 2);
        next.extend_from_slice(&poly[..=pi]);
        next.extend((0..=h.len()).map(|k| h[(hi + k) % h.len()]));
        next.extend_from_slice(&poly[pi..]);
        poly = next;
    }

    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut out = Vec::with_capacity(poly.len());
    let back = |t: [[f64; 2]; 3]| t.map(|p| [p[0] + o[0], p[1] + o[1]]);
    let mut guard = 0;
    while idx.len() > 3 {
        let n = idx.len();
        let mut cut = None;
        for i in 0..n {
            let (a, b, c) = (poly[idx[(i + n - 1) % n]], poly[idx[i]], poly[idx[(i + 1) % n]]);
            if cross(a, b, c) <= 0.0 {
                continue; // a reflex corner is not an ear
            }
            let empty = (0..n).all(|k| {
                let p = poly[idx[k]];
                k == i || k == (i + n - 1) % n || k == (i + 1) % n || p == a || p == b || p == c || !in_tri(p, a, b, c)
            });
            if empty {
                cut = Some(i);
                break;
            }
        }
        // a ring that crosses itself has no ear: cut the flattest corner and carry on
        let i = cut.unwrap_or_else(|| {
            (0..n).min_by(|&p, &q| {
                let f = |i: usize| cross(poly[idx[(i + n - 1) % n]], poly[idx[i]], poly[idx[(i + 1) % n]]).abs();
                f(p).total_cmp(&f(q))
            }).unwrap()
        });
        let t = [poly[idx[(i + n - 1) % n]], poly[idx[i]], poly[idx[(i + 1) % n]]];
        if cross(t[0], t[1], t[2]).abs() > 1e-9 {
            out.push(back(t));
        }
        idx.remove(i);
        guard += 1;
        if guard > 4 * poly.len() + 16 {
            break;
        }
    }
    if idx.len() == 3 {
        let t = [poly[idx[0]], poly[idx[1]], poly[idx[2]]];
        if cross(t[0], t[1], t[2]).abs() > 1e-9 {
            out.push(back(t));
        }
    }
    out
}

// ---- the pick ----------------------------------------------------------------

/// What is near a point, in one layer.
pub struct Index {
    cell: f64,
    origin: [f64; 2],
    w: i64,
    h: i64,
    /// Per grid cell: the segments, points and polygons that touch it.
    cells: Vec<Vec<Item>>,
    segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Segment(u32),
    Point(u32),
    Polygon(u32),
}

/// One answer of the pick: a feature, and the two things that can be true of
/// the point and it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub feature: u32,
    /// Feet from the point to the feature's linework or point symbol, when
    /// that is within reach; infinite when it is not.
    pub distance: f64,
    /// The point is inside the polygon (a hole is outside).
    pub inside: bool,
}

impl Index {
    pub fn new(layer: &VectorLayer) -> Index {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for c in &layer.coords {
            b = [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[0]), b[3].max(c[1])];
        }
        if layer.coords.is_empty() {
            b = [0.0, 0.0, 1.0, 1.0];
        }
        // about one item to a cell, between 8 and 512 cells a side
        let side = ((layer.coords.len() as f64).sqrt().ceil()).clamp(8.0, 512.0);
        let cell = ((b[2] - b[0]).max(b[3] - b[1]) / side).max(1.0);
        let (w, h) = (((b[2] - b[0]) / cell) as i64 + 1, ((b[3] - b[1]) / cell) as i64 + 1);
        let mut ix = Index { cell, origin: [b[0], b[1]], w, h, cells: vec![Vec::new(); (w * h) as usize], segments: layer.segments() };
        for si in 0..ix.segments.len() {
            let s = ix.segments[si];
            let bb = [s.a[0].min(s.b[0]), s.a[1].min(s.b[1]), s.a[0].max(s.b[0]), s.a[1].max(s.b[1])];
            ix.mark(bb, Item::Segment(si as u32));
        }
        for (fi, f) in layer.features.iter().enumerate() {
            match f.kind {
                Kind::Point => {
                    for p in layer.parts_of(f) {
                        let c = layer.part(p)[0];
                        ix.mark([c[0], c[1], c[0], c[1]], Item::Point(fi as u32));
                    }
                }
                Kind::Polygon => ix.mark(layer.bbox(f), Item::Polygon(fi as u32)),
                Kind::Line => {}
            }
        }
        ix
    }

    fn span(&self, b: [f64; 4]) -> (i64, i64, i64, i64) {
        let c = |v: f64, o: f64, n: i64| (((v - o) / self.cell).floor() as i64).clamp(0, n - 1);
        (c(b[0], self.origin[0], self.w), c(b[1], self.origin[1], self.h), c(b[2], self.origin[0], self.w), c(b[3], self.origin[1], self.h))
    }

    fn mark(&mut self, b: [f64; 4], item: Item) {
        let (i0, j0, i1, j1) = self.span(b);
        for j in j0..=j1 {
            for i in i0..=i1 {
                self.cells[(j * self.w + i) as usize].push(item);
            }
        }
    }

    /// Every feature whose linework or symbol is within `reach` feet of the
    /// point, and every polygon the point is inside: nearest first, then the
    /// polygons it is only inside.
    pub fn near(&self, layer: &VectorLayer, x: f64, y: f64, reach: f64) -> Vec<Hit> {
        let mut best: std::collections::HashMap<u32, Hit> = std::collections::HashMap::new();
        let mut put = |feature: u32, distance: f64, inside: bool| {
            let e = best.entry(feature).or_insert(Hit { feature, distance: f64::INFINITY, inside: false });
            e.distance = e.distance.min(distance);
            e.inside |= inside;
        };
        if x < self.origin[0] - reach || y < self.origin[1] - reach || x > self.origin[0] + self.w as f64 * self.cell + reach || y > self.origin[1] + self.h as f64 * self.cell + reach {
            return Vec::new();
        }
        let (i0, j0, i1, j1) = self.span([x - reach, y - reach, x + reach, y + reach]);
        for j in j0..=j1 {
            for i in i0..=i1 {
                for item in &self.cells[(j * self.w + i) as usize] {
                    match *item {
                        Item::Segment(si) => {
                            let s = &self.segments[si as usize];
                            let d = dist_to_segment([x, y], s.a, s.b);
                            if d <= reach {
                                put(s.feature, d, false);
                            }
                        }
                        Item::Point(fi) => {
                            for p in layer.parts_of(&layer.features[fi as usize]) {
                                let c = layer.part(p)[0];
                                let d = ((c[0] - x).powi(2) + (c[1] - y).powi(2)).sqrt();
                                if d <= reach {
                                    put(fi, d, false);
                                }
                            }
                        }
                        Item::Polygon(fi) => {
                            if layer.contains(&layer.features[fi as usize], x, y) {
                                put(fi, f64::INFINITY, true);
                            }
                        }
                    }
                }
            }
        }
        let mut out: Vec<Hit> = best.into_values().collect();
        // what the point is nearest first; what it is only inside, after
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.feature.cmp(&b.feature)));
        out
    }
}

pub fn dist_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - t * vx).powi(2) + (p[1] - a[1] - t * vy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: [f64; 2] = [6_368_100.0, 2_122_800.0];
    fn at(x: f64, y: f64) -> [f64; 2] {
        [O[0] + x, O[1] + y]
    }

    fn sample() -> VectorLayer {
        let mut l = VectorLayer::default();
        // a 100 x 60 lot with a 20 x 20 hole, given closed and clockwise
        let outer = [at(0.0, 0.0), at(0.0, 60.0), at(100.0, 60.0), at(100.0, 0.0), at(0.0, 0.0)];
        let hole = [at(40.0, 20.0), at(60.0, 20.0), at(60.0, 40.0), at(40.0, 40.0)];
        l.push_polygon(1, "Lot 7", &[(&outer, false), (&hole, true)]);
        l.push_line(0, "storm main", &[&[at(-50.0, 100.0), at(50.0, 100.0), at(50.0, 200.0)]]);
        l.push_point(2, "MW-05", at(300.0, 30.25));
        l.push_line(0, "", &[&[at(1.0, 1.0)]]); // one vertex: not a line, dropped
        l
    }

    fn tri_area(t: &[[f64; 2]; 3]) -> f64 {
        0.5 * cross(t[0], t[1], t[2]).abs()
    }

    #[test]
    fn a_layer_survives_the_pack_to_the_hundredth_of_a_foot() {
        let l = sample();
        assert_eq!(l.features.len(), 3, "the one-vertex line was not kept");
        let bytes = l.to_bytes(O);
        let back = VectorLayer::from_bytes(&bytes, O).unwrap();
        assert_eq!(back.features, l.features);
        assert_eq!(back.parts, l.parts);
        for (a, b) in back.coords.iter().zip(&l.coords) {
            assert!((a[0] - b[0]).abs() <= 0.5 / UNITS_PER_FT && (a[1] - b[1]).abs() <= 0.5 / UNITS_PER_FT);
        }
        assert_eq!(back.coords[l.parts[3].start as usize], at(300.0, 30.25), "a quarter of a foot is exact");
        assert!(VectorLayer::from_bytes(&bytes[..bytes.len() - 3], O).is_err());
        assert!(VectorLayer::from_bytes(b"nope", O).is_err());
    }

    #[test]
    fn rings_are_stored_open_and_edges_close_them() {
        let l = sample();
        assert_eq!(l.parts[0].len, 4, "the closing vertex was dropped");
        let segs = l.segments();
        let lot: Vec<&Segment> = segs.iter().filter(|s| s.feature == 0).collect();
        assert_eq!(lot.len(), 8, "four edges of the lot and four of its hole");
        assert_eq!(lot[3].b, lot[0].a, "the last edge returns to the first vertex");
        let main: Vec<&Segment> = segs.iter().filter(|s| s.feature == 1).collect();
        assert_eq!(main.len(), 2);
        assert_eq!((main[0].along, main[1].along), (0.0, 100.0), "distance along the run");
    }

    #[test]
    fn triangles_cover_the_polygon_and_leave_the_hole() {
        let l = sample();
        let tris = l.triangles();
        let area: f64 = tris.iter().map(|t| tri_area(&t.1)).sum();
        assert!((area - (100.0 * 60.0 - 20.0 * 20.0)).abs() < 1e-6, "area {area}");
        let centre = |t: &[[f64; 2]; 3]| [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0];
        for (f, t) in &tris {
            let c = centre(t);
            assert!(l.contains(&l.features[*f as usize], c[0], c[1]), "a triangle lies in the hole or outside");
        }
    }

    #[test]
    fn a_concave_ring_and_a_real_outline_triangulate_to_their_area() {
        // an L, a comb with deep teeth, and a wobbly circle of 200 points
        let ell = [at(0.0, 0.0), at(30.0, 0.0), at(30.0, 10.0), at(10.0, 10.0), at(10.0, 30.0), at(0.0, 30.0)];
        let mut comb = vec![at(0.0, 0.0)];
        for k in 0..10 {
            let x = k as f64 * 10.0;
            comb.extend_from_slice(&[at(x, 50.0), at(x + 4.0, 50.0), at(x + 4.0, 5.0), at(x + 10.0, 5.0)]);
        }
        comb.extend_from_slice(&[at(100.0, 0.0)]);
        let blob: Vec<[f64; 2]> = (0..200).map(|k| { let a = k as f64 * std::f64::consts::TAU / 200.0; let r = 80.0 + 25.0 * (a * 7.0).sin(); at(r * a.cos(), r * a.sin()) }).collect();
        for ring in [&ell[..], &comb[..], &blob[..]] {
            let want = 0.5 * area2(&ring.iter().map(|p| [p[0] - O[0], p[1] - O[1]]).collect::<Vec<_>>()).abs();
            let got: f64 = triangulate(&[ring]).iter().map(tri_area).sum();
            assert!((got - want).abs() < want * 1e-9 + 1e-6, "{} vertices: {got} against {want}", ring.len());
        }
    }

    #[test]
    fn the_pick_finds_what_is_near_and_what_the_point_is_inside() {
        let l = sample();
        let ix = Index::new(&l);
        // two feet from the lot's west edge, inside it: both are true, and said
        let h = ix.near(&l, O[0] + 2.0, O[1] + 30.0, 5.0);
        assert_eq!(h, vec![Hit { feature: 0, distance: 2.0, inside: true }]);
        // two feet OUTSIDE it: near, not inside
        assert_eq!(ix.near(&l, O[0] - 2.0, O[1] + 30.0, 5.0), vec![Hit { feature: 0, distance: 2.0, inside: false }]);
        // in the middle of the solid part: inside, nothing near
        assert_eq!(ix.near(&l, O[0] + 20.0, O[1] + 30.0, 5.0), vec![Hit { feature: 0, distance: f64::INFINITY, inside: true }]);
        // in the hole: not inside
        assert_eq!(ix.near(&l, O[0] + 50.0, O[1] + 30.0, 5.0), vec![]);
        // the well, from three feet
        let h = ix.near(&l, O[0] + 303.0, O[1] + 30.25, 5.0);
        assert_eq!((h.len(), h[0].feature), (1, 2));
        assert!((h[0].distance - 3.0).abs() < 1e-9);
        // the bend of the storm main, and nothing far away
        assert_eq!(ix.near(&l, O[0] + 51.0, O[1] + 101.0, 5.0)[0].feature, 1);
        assert_eq!(ix.near(&l, O[0] + 900.0, O[1] + 900.0, 5.0), vec![]);
    }
}
