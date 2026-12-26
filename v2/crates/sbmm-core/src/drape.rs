//! Draping: a vector layer as the GPU draws it on the ground.
//!
//! Nothing here follows the terrain vertex by vertex. A line segment is drawn
//! as a BOX standing through the ground along it, a polygon's triangle as a
//! PRISM, and the fragment shader finds, for every pixel the box covers, the
//! point of ground that pixel already shows (from the depth the ground drew)
//! and asks how far that point is from the segment, or whether it is inside
//! the triangle. So a 500-ft boundary is one instance and lies exactly on the
//! ground at every level of detail, in a plan view and a tilted one alike; a
//! hill in front of it hides it; and it is a pixel wide at any distance.
//!
//! What this module makes is those instances. The one thing they need from
//! the terrain is how LOW and how HIGH the ground runs under them, so the box
//! is sure to contain it: `span` asks the ground for its range under them and
//! adds a margin, for the little by which the ground as DRAWN (at whatever
//! level of detail the view calls for) can differ from the ground as asked. A
//! box too short leaves a gap in the line; a box too tall costs overdraw.

use crate::rig::Surface;
use crate::vector::{Kind, Segment, VectorLayer};
use bytemuck::{Pod, Zeroable};

/// Feet added below and above the sampled ground.
pub const MARGIN: f32 = 14.0;
/// Feet between samples along a segment (fewer on a very long one).
const STEP: f64 = 24.0;

/// One line segment. Positions are feet from the pack origin; heights are
/// elevations, unscaled.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LineInst {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub zmin: f32,
    pub zmax: f32,
    /// Feet from the start of the run to `a`, for dashes.
    pub along: f32,
    /// The elevation the segment lies AT, for a line that is not laid on the
    /// ground (a contour of a cap); 0 for every other.
    pub level: f32,
    pub feature: u32,
    pub class: u32,
}

/// One triangle of a polygon's fill, counter-clockwise.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FillInst {
    pub p: [[f32; 2]; 3],
    pub zmin: f32,
    pub zmax: f32,
    pub feature: u32,
    pub class: u32,
}

/// One point symbol, standing on the ground at `z`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct PointInst {
    pub xy: [f32; 2],
    pub z: f32,
    pub pad: f32,
    pub feature: u32,
    pub class: u32,
}

/// An instance that is made once, from the layer's geometry, and LAID on the
/// ground afterwards — and again whenever the ground under it changes. So a
/// layer can be on the GPU before any of it has been laid, and only the part
/// in view need ever be.
pub trait Laid: Pod {
    /// Where it is: `[x0, y0, x1, y1]`, feet from the pack origin.
    fn footprint(&self) -> [f32; 4];
    /// The lowest and highest ground it was last laid on (with the margin), or
    /// `None` if it has not been laid or there was no ground under it.
    fn heights(&self) -> Option<(f32, f32)>;
    /// Find the ground under it. With none, it is marked so and is not drawn.
    fn lay(&mut self, origin: [f64; 2], ground: &dyn Surface);
}

/// What `zmin`, `zmax` hold when there is no ground: an empty range. The
/// shaders draw nothing for it.
pub const NO_GROUND: (f32, f32) = (1.0, 0.0);
/// The same for a point's `z`.
pub const NO_Z: f32 = -1.0e9;

fn abs(p: [f32; 2], origin: [f64; 2]) -> [f64; 2] {
    [p[0] as f64 + origin[0], p[1] as f64 + origin[1]]
}

impl Laid for LineInst {
    fn footprint(&self) -> [f32; 4] {
        [self.a[0].min(self.b[0]), self.a[1].min(self.b[1]), self.a[0].max(self.b[0]), self.a[1].max(self.b[1])]
    }
    fn heights(&self) -> Option<(f32, f32)> {
        (self.zmin <= self.zmax).then_some((self.zmin, self.zmax))
    }
    fn lay(&mut self, origin: [f64; 2], ground: &dyn Surface) {
        if self.level != 0.0 {
            (self.zmin, self.zmax) = (self.level, self.level);
            return;
        }
        (self.zmin, self.zmax) = span(ground, along_segment(abs(self.a, origin), abs(self.b, origin))).unwrap_or(NO_GROUND);
    }
}

impl Laid for FillInst {
    fn footprint(&self) -> [f32; 4] {
        let p = self.p;
        [p[0][0].min(p[1][0]).min(p[2][0]), p[0][1].min(p[1][1]).min(p[2][1]), p[0][0].max(p[1][0]).max(p[2][0]), p[0][1].max(p[1][1]).max(p[2][1])]
    }
    fn heights(&self) -> Option<(f32, f32)> {
        (self.zmin <= self.zmax).then_some((self.zmin, self.zmax))
    }
    fn lay(&mut self, origin: [f64; 2], ground: &dyn Surface) {
        let t = [abs(self.p[0], origin), abs(self.p[1], origin), abs(self.p[2], origin)];
        (self.zmin, self.zmax) = span(ground, over_triangle(t).into_iter()).unwrap_or(NO_GROUND);
    }
}

impl Laid for PointInst {
    fn footprint(&self) -> [f32; 4] {
        [self.xy[0], self.xy[1], self.xy[0], self.xy[1]]
    }
    fn heights(&self) -> Option<(f32, f32)> {
        (self.z > NO_Z * 0.5).then_some((self.z, self.z))
    }
    fn lay(&mut self, origin: [f64; 2], ground: &dyn Surface) {
        let c = abs(self.xy, origin);
        self.z = ground.height(c[0], c[1]).map_or(NO_Z, |h| h as f32);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Draped {
    pub lines: Vec<LineInst>,
    pub fills: Vec<FillInst>,
    pub points: Vec<PointInst>,
}

/// The lowest and highest ground under a set of points, with the margin;
/// `None` when there is no ground under any of them. The surface is asked for
/// the range of their bounding box when it can say (the streamed ground can,
/// exactly, from its own tiles); otherwise the points are sampled.
fn span(ground: &dyn Surface, pts: impl Iterator<Item = [f64; 2]>) -> Option<(f32, f32)> {
    let pts: Vec<[f64; 2]> = pts.collect();
    let (mut b0, mut b1) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &pts {
        b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
        b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
    }
    if let Some((lo, hi)) = ground.range(b0[0], b0[1], b1[0], b1[1]) {
        return Some((lo as f32 - MARGIN, hi as f32 + MARGIN));
    }
    let pts = pts.into_iter();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in pts {
        if let Some(h) = ground.height(p[0], p[1]) {
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    lo.is_finite().then(|| (lo as f32 - MARGIN, hi as f32 + MARGIN))
}

fn along_segment(a: [f64; 2], b: [f64; 2]) -> impl Iterator<Item = [f64; 2]> {
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let n = ((len / STEP).ceil() as usize).clamp(1, 96);
    (0..=n).map(move |k| {
        let t = k as f64 / n as f64;
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    })
}

/// Sample points over a triangle: a lattice of its bounding box, kept where it
/// falls in or near the triangle, and its corners.
fn over_triangle(t: [[f64; 2]; 3]) -> Vec<[f64; 2]> {
    let (x0, x1) = (t[0][0].min(t[1][0]).min(t[2][0]), t[0][0].max(t[1][0]).max(t[2][0]));
    let (y0, y1) = (t[0][1].min(t[1][1]).min(t[2][1]), t[0][1].max(t[1][1]).max(t[2][1]));
    let step = ((x1 - x0).max(y1 - y0) / 12.0).max(STEP * 0.5);
    let mut out = t.to_vec();
    let e = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let area = e(t[0], t[1], t[2]);
    let (nx, ny) = (((x1 - x0) / step) as usize, ((y1 - y0) / step) as usize);
    for j in 0..=ny {
        for i in 0..=nx {
            let p = [x0 + i as f64 * step, y0 + j as f64 * step];
            // inside, with a step's slack: an edge that crosses a ridge is sampled from both sides
            let slack = step * ((x1 - x0).max(y1 - y0));
            let (a, b, c) = (e(t[0], t[1], p) * area.signum(), e(t[1], t[2], p) * area.signum(), e(t[2], t[0], p) * area.signum());
            if a >= -slack && b >= -slack && c >= -slack {
                out.push(p);
            }
        }
    }
    out
}

/// A feature's class as an instance carries it: the class in the low byte,
/// and above it the feature's own colour (`Feature::tint`, 0 for none). The
/// shaders take the two apart again.
pub fn class_word(f: &crate::vector::Feature) -> u32 {
    (f.class as u32 & 0xFF) | (f.tint & 0x00FF_FFFF) << 8
}

/// Line segments (the layer's own, or a reduced set of them: `VectorLayer::segments_at`)
/// as instances, not yet laid on any ground.
pub fn line_insts(layer: &VectorLayer, segments: &[Segment], origin: [f64; 2]) -> Vec<LineInst> {
    let rel = |p: [f64; 2]| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32];
    segments
        .iter()
        .map(|s| LineInst { a: rel(s.a), b: rel(s.b), zmin: NO_GROUND.0, zmax: NO_GROUND.1, along: s.along as f32, level: 0.0, feature: s.feature, class: class_word(&layer.features[s.feature as usize]) })
        .collect()
}

/// The same for a layer whose features have elevations of their own (`z`, one
/// a feature): a segment of one that has lies at it, and not on the ground.
pub fn level_insts(layer: &VectorLayer, segments: &[Segment], origin: [f64; 2], z: &[Option<f64>]) -> Vec<LineInst> {
    let mut out = line_insts(layer, segments, origin);
    for i in &mut out {
        i.level = z.get(i.feature as usize).copied().flatten().unwrap_or(0.0) as f32;
    }
    out
}

/// The triangles of a layer's polygons and its points as instances, not yet
/// laid on any ground.
pub fn area_insts(layer: &VectorLayer, origin: [f64; 2]) -> (Vec<FillInst>, Vec<PointInst>) {
    let rel = |p: [f64; 2]| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32];
    let mut fills = Vec::new();
    for (f, mut t) in layer.triangles() {
        // counter-clockwise, which is what the prism's faces are wound for
        if (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]) < 0.0 {
            t.swap(1, 2);
        }
        fills.push(FillInst { p: [rel(t[0]), rel(t[1]), rel(t[2])], zmin: NO_GROUND.0, zmax: NO_GROUND.1, feature: f, class: class_word(&layer.features[f as usize]) });
    }
    let mut points = Vec::new();
    for (fi, f) in layer.features.iter().enumerate() {
        if f.kind != Kind::Point {
            continue;
        }
        for p in layer.parts_of(f) {
            points.push(PointInst { xy: rel(layer.part(p)[0]), z: NO_Z, pad: 0.0, feature: fi as u32, class: class_word(f) });
        }
    }
    (fills, points)
}

fn laid<T: Laid>(mut items: Vec<T>, origin: [f64; 2], ground: &dyn Surface) -> Vec<T> {
    for i in &mut items {
        i.lay(origin, ground);
    }
    items.retain(|i| i.heights().is_some());
    items
}

/// Line segments as they are drawn on `ground`: those with ground under them.
pub fn lines(layer: &VectorLayer, segments: &[Segment], origin: [f64; 2], ground: &dyn Surface) -> Vec<LineInst> {
    laid(line_insts(layer, segments, origin), origin, ground)
}

/// A whole layer laid on `ground` at once. `origin` is the pack's; `ground`
/// gives elevations in feet (unscaled). Geometry with no ground under it
/// anywhere is left out: there is nothing for it to lie on. (The engine lays
/// a layer piece by piece instead, as it comes into view: `Laid`.)
pub fn drape(layer: &VectorLayer, origin: [f64; 2], ground: &dyn Surface) -> Draped {
    let (fills, points) = area_insts(layer, origin);
    Draped { lines: lines(layer, &layer.segments(), origin, ground), fills: laid(fills, origin, ground), points: laid(points, origin, ground) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: [f64; 2] = [6_368_100.0, 2_122_800.0];
    fn at(x: f64, y: f64) -> [f64; 2] {
        [O[0] + x, O[1] + y]
    }

    /// Level ground at 1400 ft with one 90-ft knoll 600 ft across, and nothing east of x = 2000.
    struct Knoll;
    impl Surface for Knoll {
        fn height(&self, x: f64, y: f64) -> Option<f64> {
            let (dx, dy) = (x - O[0] - 500.0, y - O[1] - 500.0);
            (x - O[0] < 2000.0).then(|| 1400.0 + (90.0 - (dx * dx + dy * dy).sqrt() * 0.3).max(0.0))
        }
    }

    #[test]
    fn a_segment_s_box_holds_the_ground_under_it() {
        let mut l = VectorLayer::default();
        l.push_line(3, "level", &[&[at(0.0, 100.0), at(900.0, 100.0)]]);
        l.push_line(0, "over the knoll", &[&[at(0.0, 500.0), at(1000.0, 500.0)]]);
        let d = drape(&l, O, &Knoll);
        assert_eq!(d.lines.len(), 2);
        let (level, over) = (d.lines[0], d.lines[1]);
        assert_eq!((level.zmin, level.zmax, level.class, level.feature), (1400.0 - MARGIN, 1400.0 + MARGIN, 3, 0));
        assert_eq!((level.a, level.b), ([0.0, 100.0], [900.0, 100.0]), "relative to the origin");
        assert!(over.zmax >= 1490.0 - 20.0 + MARGIN && over.zmin == 1400.0 - MARGIN, "a single 1,000-ft segment still finds the knoll: {}", over.zmax);
    }

    #[test]
    fn a_line_with_an_elevation_of_its_own_lies_at_it_whatever_is_under_it() {
        let mut l = VectorLayer::default();
        l.push_line(0, "1,410 ft", &[&[at(0.0, 500.0), at(1000.0, 500.0)]]);
        l.push_line(0, "on the ground", &[&[at(0.0, 100.0), at(100.0, 100.0)]]);
        l.push_line(0, "1,412 ft, out at sea", &[&[at(2500.0, 0.0), at(2600.0, 0.0)]]);
        let mut i = level_insts(&l, &l.segments(), O, &[Some(1410.0), None, Some(1412.0)]);
        for x in &mut i {
            x.lay(O, &Knoll);
        }
        assert_eq!(i.iter().map(|x| x.heights()).collect::<Vec<_>>(), [Some((1410.0, 1410.0)), Some((1400.0 - MARGIN, 1400.0 + MARGIN)), Some((1412.0, 1412.0))]);
    }

    #[test]
    fn a_triangle_s_prism_finds_a_hill_between_its_corners() {
        let mut l = VectorLayer::default();
        // corners on level ground, the knoll in the middle
        l.push_polygon(1, "lot", &[(&[at(100.0, 100.0), at(900.0, 100.0), at(500.0, 1200.0)], false)]);
        let d = drape(&l, O, &Knoll);
        assert_eq!(d.fills.len(), 1);
        let f = d.fills[0];
        assert!(f.zmax > 1400.0 + 50.0 + MARGIN, "the knoll is inside: {}", f.zmax);
        let e = (f.p[1][0] - f.p[0][0]) * (f.p[2][1] - f.p[0][1]) - (f.p[1][1] - f.p[0][1]) * (f.p[2][0] - f.p[0][0]);
        assert!(e > 0.0, "counter-clockwise");
    }

    #[test]
    fn what_has_no_ground_under_it_is_not_drawn_and_a_point_stands_on_the_ground() {
        let mut l = VectorLayer::default();
        l.push_line(0, "out at sea", &[&[at(2500.0, 0.0), at(2600.0, 50.0)]]);
        l.push_line(0, "half on", &[&[at(1900.0, 0.0), at(2100.0, 0.0)]]);
        l.push_point(2, "MW-05", at(500.0, 500.0));
        l.push_point(2, "off", at(3000.0, 0.0));
        let d = drape(&l, O, &Knoll);
        assert_eq!(d.lines.len(), 1, "the segment with ground under part of it is kept");
        assert_eq!(d.lines[0].feature, 1);
        assert_eq!(d.points.len(), 1);
        assert_eq!((d.points[0].z, d.points[0].feature, d.points[0].class), (1490.0, 2, 2));
    }
}
