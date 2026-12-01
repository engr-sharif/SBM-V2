//! Object snaps, and drawing at a bearing: where a point aimed near what is
//! drawn should land.
//!
//! The rules are the current app's (js/snap.js `query`, js/draw.js `resolve`):
//! every edge near the pointer offers its two ends, its midpoint, the foot of
//! the perpendicular from the sketch's last point, and the point of it nearest
//! the pointer; every two edges near the pointer offer where they cross; and a
//! point that stands for something offers itself. Each must be within reach of
//! the pointer. Of those the kind decides — a surveyed point before a vertex,
//! a vertex before a crossing, a crossing before a midpoint, then the
//! perpendicular, and the nearest point of a line last — and between two of a
//! kind, the nearer. A point held to a bearing (Shift) is the pointer brought
//! onto the nearest of the rays a fixed step apart from the last point.
//!
//! Plain arithmetic over points in world feet: no layers, no view. The engine
//! gathers what is near (`sbmm-web` `Layers::snap`) and names what was found.

/// What a point snapped to. In the order they are preferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A point that stands for something and has a name: a well, a boring, a structure.
    Point,
    /// A vertex of a line or of an outline (and a point with no name).
    End,
    /// Where two edges cross.
    Intersection,
    /// The middle of an edge.
    Midpoint,
    /// The foot of the perpendicular from the sketch's last point onto an edge.
    Perpendicular,
    /// The point of an edge nearest the pointer.
    Nearest,
}

impl Kind {
    /// Its place in the order of preference: lower is taken first.
    pub fn rank(self) -> u8 {
        match self {
            Kind::Point => 0,
            Kind::End => 1,
            Kind::Intersection => 2,
            Kind::Midpoint => 3,
            Kind::Perpendicular => 4,
            Kind::Nearest => 5,
        }
    }

    /// One word for it, as a page is told it.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Point => "point",
            Kind::End => "end",
            Kind::Intersection => "intersection",
            Kind::Midpoint => "midpoint",
            Kind::Perpendicular => "perpendicular",
            Kind::Nearest => "nearest",
        }
    }
}

/// An edge of something drawn. `of` is whose it is: a number the caller keeps
/// the meaning of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub of: u32,
}

/// A point that stands for something. One with no name is a vertex like any other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub at: [f64; 2],
    pub of: u32,
    pub named: bool,
}

/// Where to land, what kind of place it is, how far it was from the pointer,
/// and whose it is (a crossing has two owners: `with` is the other).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub at: [f64; 2],
    pub kind: Kind,
    pub distance: f64,
    pub of: u32,
    pub with: Option<u32>,
}

/// How many edges are tried against each other for a crossing: the nearest
/// this many. Under a pointer over dense linework the pairs would otherwise
/// grow with the square of what is there.
pub const CROSSING: usize = 60;

/// A foot this close to the point it was dropped from (feet) is that point: no
/// perpendicular is offered back to where the line began.
const SAME: f64 = 1e-6;

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Where along a→b the foot of the perpendicular from `p` falls: 0 at `a`, 1
/// at `b`, outside that beyond the ends. None for an edge with no length.
fn along(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    (l2 > 0.0).then(|| ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)
}

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Where two edges cross, ends included. None when they are parallel or miss.
pub fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    // parallel: the sine of the angle between them is nothing
    if den.abs() <= 1e-12 * r[0].hypot(r[1]) * s[0].hypot(s[1]) {
        return None;
    }
    let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
    let u = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den;
    let on = |v: f64| (-1e-9..=1.0 + 1e-9).contains(&v);
    (on(t) && on(u)).then(|| lerp(a, b, t))
}

/// The place a point aimed at `p` snaps to, among the edges and marks given,
/// or None when nothing they offer is within `reach` of it. `from` is the
/// sketch's last point, for the perpendicular. Of two places as good as each
/// other, the one given first is taken.
pub fn best(p: [f64; 2], reach: f64, from: Option<[f64; 2]>, segs: &[Seg], marks: &[Mark]) -> Option<Snap> {
    let mut best: Option<Snap> = None;
    let mut take = |kind: Kind, at: [f64; 2], of: u32, with: Option<u32>| {
        let distance = far(at, p);
        // (a distance that is not a number is not within reach)
        if distance <= reach && best.as_ref().is_none_or(|b| kind.rank() < b.kind.rank() || (kind == b.kind && distance < b.distance)) {
            best = Some(Snap { at, kind, distance, of, with });
        }
    };
    for m in marks {
        take(if m.named { Kind::Point } else { Kind::End }, m.at, m.of, None);
    }
    // the edges near enough to cross under the pointer, with how near each is
    let mut near: Vec<(f64, usize)> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        take(Kind::End, s.a, s.of, None);
        // an edge with no length is its one vertex and nothing else
        let Some(t) = along(p, s.a, s.b) else { continue };
        take(Kind::End, s.b, s.of, None);
        take(Kind::Midpoint, lerp(s.a, s.b, 0.5), s.of, None);
        let on = lerp(s.a, s.b, t.clamp(0.0, 1.0));
        take(Kind::Nearest, on, s.of, None);
        // the true foot only: one that falls beyond an end is that end, which is a vertex already
        if let Some((f, u)) = from.and_then(|f| Some((f, along(f, s.a, s.b)?))) {
            let foot = lerp(s.a, s.b, u);
            if (0.0..=1.0).contains(&u) && far(foot, f) > SAME {
                take(Kind::Perpendicular, foot, s.of, None);
            }
        }
        let d = far(on, p);
        if d <= reach {
            near.push((d, i));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    near.truncate(CROSSING);
    for (k, &(_, i)) in near.iter().enumerate() {
        for &(_, j) in &near[k + 1..] {
            // (in the order they were given, so the answer does not turn on which edge was nearer)
            let (s, o) = if i < j { (&segs[i], &segs[j]) } else { (&segs[j], &segs[i]) };
            if let Some(x) = crossing(s.a, s.b, o.a, o.b) {
                take(Kind::Intersection, x, s.of, Some(o.of));
            }
        }
    }
    best
}

/// The step between the bearings a point is held to, degrees: the current
/// app's polar tracking (js/draw.js `POLAR_STEP`). East, north, and the 45s
/// between are all among them.
pub const POLAR_STEP: f64 = 15.0;

/// A point held to a bearing: where it is, the bearing (degrees
/// counter-clockwise from east, 0 to 360) and how far along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub at: [f64; 2],
    pub angle: f64,
    pub distance: f64,
}

/// The unit vector of a bearing, degrees counter-clockwise from east. The four
/// directions of the axes are exact, so a line drawn square shares an easting
/// or a northing with the point it left to the last bit.
pub fn heading(deg: f64) -> [f64; 2] {
    let d = deg.rem_euclid(360.0);
    if d == 0.0 {
        [1.0, 0.0]
    } else if d == 90.0 {
        [0.0, 1.0]
    } else if d == 180.0 {
        [-1.0, 0.0]
    } else if d == 270.0 {
        [0.0, -1.0]
    } else {
        let r = d.to_radians();
        [r.cos(), r.sin()]
    }
}

/// Bring `p` onto the nearest of the rays from `from` that are `step` degrees
/// apart (the first due east): the pointer's place along that ray. None when
/// the pointer is on `from` itself and has no direction, or the step is none.
pub fn polar(from: [f64; 2], p: [f64; 2], step: f64) -> Option<Held> {
    let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
    if !(step > 0.0) || !(dx.hypot(dy) > 0.0) {
        return None;
    }
    // (half a step rounds up, as the current app's Math.round does)
    let angle = ((dy.atan2(dx).to_degrees() / step + 0.5).floor() * step).rem_euclid(360.0);
    let c = heading(angle);
    let distance = dx * c[0] + dy * c[1];
    Some(Held { at: [from[0] + distance * c[0], from[1] + distance * c[1]], angle, distance: distance.abs() })
}

#[cfg(test)]
mod tests {
    use super::*;

    // (the site's own corner of the State Plane: the arithmetic is held where it is used)
    const O: [f64; 2] = [6_371_500.0, 2_129_300.0];
    fn at(x: f64, y: f64) -> [f64; 2] {
        [O[0] + x, O[1] + y]
    }
    fn seg(a: [f64; 2], b: [f64; 2], of: u32) -> Seg {
        Seg { a, b, of }
    }
    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        far(a, b) < 1e-7
    }

    #[test]
    fn an_edge_offers_its_ends_its_middle_and_the_point_nearest_the_pointer() {
        let s = [seg(at(0.0, 0.0), at(100.0, 0.0), 7)];
        // near an end: the end, exactly
        let e = best(at(98.0, 1.5), 5.0, None, &s, &[]).unwrap();
        assert_eq!((e.kind, e.at, e.of, e.with), (Kind::End, at(100.0, 0.0), 7, None));
        assert!((e.distance - 2.0f64.hypot(1.5)).abs() < 1e-9);
        // near the middle: the middle, though the point right under the pointer is nearer
        let m = best(at(52.0, 3.0), 5.0, None, &s, &[]).unwrap();
        assert_eq!((m.kind, m.at), (Kind::Midpoint, at(50.0, 0.0)));
        // anywhere else along it: the foot of the pointer on the edge
        let n = best(at(20.0, -3.0), 5.0, None, &s, &[]).unwrap();
        assert_eq!(n.kind, Kind::Nearest);
        assert!(close(n.at, at(20.0, 0.0)) && (n.distance - 3.0).abs() < 1e-9);
        // beyond its end, and out of reach of the end: nothing
        assert_eq!(best(at(106.0, 0.0), 5.0, None, &s, &[]), None);
        // nothing in reach, and nothing to snap to
        assert_eq!(best(at(50.0, 5.01), 5.0, None, &s, &[]), None);
        assert_eq!(best(at(50.0, 0.0), 5.0, None, &[], &[]), None);
    }

    #[test]
    fn two_edges_offer_where_they_cross_and_a_vertex_there_is_taken_first() {
        let cross = [seg(at(0.0, 0.0), at(100.0, 100.0), 1), seg(at(0.0, 80.0), at(100.0, 20.0), 2)];
        let x = best(at(51.0, 49.0), 4.0, None, &cross, &[]).unwrap();
        // y = x meets y = 80 - 0.6 x at x = 50
        assert_eq!((x.kind, x.of, x.with), (Kind::Intersection, 1, Some(2)));
        assert!(close(x.at, at(50.0, 50.0)), "{:?}", x.at);
        // the midpoint of the first is the same place here: the crossing is what is said
        assert!(close(lerp(cross[0].a, cross[0].b, 0.5), x.at));
        // whichever was given first is the owner, however near each is
        let back = [cross[1], cross[0]];
        let y = best(at(51.0, 49.0), 4.0, None, &back, &[]).unwrap();
        assert_eq!((y.kind, y.of, y.with), (Kind::Intersection, 2, Some(1)));
        // a corner of one outline is where two of its edges meet: it is a vertex first
        let corner = [seg(at(0.0, 0.0), at(40.0, 0.0), 3), seg(at(40.0, 0.0), at(40.0, 40.0), 3)];
        let c = best(at(39.0, 1.0), 4.0, None, &corner, &[]).unwrap();
        assert_eq!((c.kind, c.at), (Kind::End, at(40.0, 0.0)));
        // edges that would cross if they were longer do not; nor do parallel ones, nor one laid along another
        assert_eq!(crossing(at(0.0, 0.0), at(10.0, 0.0), at(20.0, -5.0), at(20.0, 5.0)), None);
        assert_eq!(crossing(at(0.0, 0.0), at(10.0, 0.0), at(0.0, 1.0), at(10.0, 1.0)), None);
        assert_eq!(crossing(at(0.0, 0.0), at(10.0, 0.0), at(5.0, 0.0), at(15.0, 0.0)), None);
        // a crossing out of the pointer's reach is not offered, though both edges are in reach
        let wide = [seg(at(0.0, 0.0), at(100.0, 2.0), 1), seg(at(0.0, 2.0), at(100.0, 0.0), 2)];
        let w = best(at(10.0, 1.0), 3.0, None, &wide, &[]).unwrap();
        assert_eq!(w.kind, Kind::Nearest);
    }

    #[test]
    fn the_perpendicular_is_dropped_from_the_last_point_and_only_onto_the_edge_itself() {
        let s = [seg(at(0.0, 0.0), at(100.0, 0.0), 4)];
        // from a point off the line, with the pointer near the foot
        let from = at(30.0, 40.0);
        let p = best(at(31.5, 1.0), 5.0, Some(from), &s, &[]).unwrap();
        assert_eq!((p.kind, p.of), (Kind::Perpendicular, 4));
        assert!(close(p.at, at(30.0, 0.0)));
        // with no last point there is none: the nearest point of the edge is what is left
        assert_eq!(best(at(31.5, 1.0), 5.0, None, &s, &[]).unwrap().kind, Kind::Nearest);
        // a foot beyond the end of the edge is not on it
        let off = best(at(97.0, 1.0), 2.0, Some(at(130.0, 40.0)), &s, &[]).unwrap();
        assert_eq!(off.kind, Kind::Nearest);
        // a line begun ON the edge is not sent back to where it began
        let on = best(at(31.0, 0.5), 5.0, Some(at(30.0, 0.0)), &s, &[]).unwrap();
        assert_eq!(on.kind, Kind::Nearest);
        assert!(close(on.at, at(31.0, 0.0)));
        // the middle is still taken before the perpendicular
        let mid = best(at(49.0, 1.0), 5.0, Some(at(48.0, 40.0)), &s, &[]).unwrap();
        assert_eq!(mid.kind, Kind::Midpoint);
    }

    #[test]
    fn a_named_point_is_taken_before_a_vertex_and_the_nearer_of_two_of_a_kind() {
        let s = [seg(at(0.0, 0.0), at(100.0, 0.0), 1)];
        let well = [Mark { at: at(3.0, 2.0), of: 9, named: true }];
        // the vertex is nearer; the well is what a measurement is to
        let w = best(at(1.0, 0.5), 5.0, None, &s, &well).unwrap();
        assert_eq!((w.kind, w.at, w.of), (Kind::Point, at(3.0, 2.0), 9));
        // a point with no name is a vertex among vertices: the nearer wins
        let bare = [Mark { at: at(3.0, 2.0), of: 9, named: false }];
        let v = best(at(1.0, 0.5), 5.0, None, &s, &bare).unwrap();
        assert_eq!((v.kind, v.at, v.of), (Kind::End, at(0.0, 0.0), 1));
        // two vertices exactly as far: the one given first
        let two = [seg(at(-2.0, 0.0), at(-50.0, 0.0), 5), seg(at(2.0, 0.0), at(50.0, 0.0), 6)];
        let t = best(at(0.0, 0.0), 5.0, None, &two, &[]).unwrap();
        assert_eq!((t.kind, t.at, t.of), (Kind::End, at(-2.0, 0.0), 5));
        // the order of preference, as the current app has it
        let order = [Kind::Point, Kind::End, Kind::Intersection, Kind::Midpoint, Kind::Perpendicular, Kind::Nearest];
        assert!(order.windows(2).all(|w| w[0].rank() < w[1].rank()));
        assert_eq!(order.map(Kind::word).join(" "), "point end intersection midpoint perpendicular nearest");
    }

    #[test]
    fn an_edge_with_no_length_is_a_vertex_and_numbers_that_are_not_are_passed_over() {
        let dot = [seg(at(10.0, 10.0), at(10.0, 10.0), 2)];
        let d = best(at(11.0, 10.0), 3.0, Some(at(0.0, 0.0)), &dot, &[]).unwrap();
        assert_eq!((d.kind, d.at), (Kind::End, at(10.0, 10.0)));
        // an edge with a vertex that is not a number offers nothing, and does not stop the others
        let bad = [seg([f64::NAN, O[1]], at(10.0, 0.0), 1), seg(at(0.0, 5.0), at(20.0, 5.0), 3)];
        let b = best(at(6.0, 4.0), 3.0, None, &bad, &[]).unwrap();
        assert_eq!((b.kind, b.of), (Kind::Nearest, 3));
        // no reach at all: only what the pointer is exactly on
        assert_eq!(best(at(5.0, 5.0), 0.0, None, &bad, &[]).map(|s| s.kind), Some(Kind::Nearest));
        assert_eq!(best(at(5.0, 5.1), 0.0, None, &bad, &[]), None);
    }

    #[test]
    fn many_edges_under_the_pointer_cross_only_among_the_nearest() {
        // a fan of 200 edges through one point, and one across them all
        let mut segs: Vec<Seg> = (0..200).map(|k| { let a = heading(k as f64 * 0.9); seg(at(-50.0 * a[0], -50.0 * a[1]), at(50.0 * a[0], 50.0 * a[1]), k) }).collect();
        segs.push(seg(at(-50.0, 30.0), at(50.0, 30.0), 999));
        // at the hub every edge is in reach: the crossing is found among the sixty nearest
        let hub = best(at(0.3, 0.2), 2.0, None, &segs, &[]).unwrap();
        assert_eq!(hub.kind, Kind::Intersection);
        assert!(close(hub.at, at(0.0, 0.0)));
        // out on the cross-line, where one spoke meets it
        let spoke = heading(90.0);
        let out = best(at(30.0 * spoke[0] + 0.1, 30.0 + 0.3), 2.0, None, &segs, &[]).unwrap();
        assert_eq!((out.kind, out.with), (Kind::Intersection, Some(999)));
        assert!(close(out.at, at(0.0, 30.0)));
    }

    #[test]
    fn a_point_is_held_to_the_nearest_bearing_a_step_apart() {
        let from = at(0.0, 0.0);
        // 43.5 degrees is nearest 45: the pointer's place along that ray
        let p = at(100.0, 95.0);
        let h = polar(from, p, POLAR_STEP).unwrap();
        assert_eq!(h.angle, 45.0);
        let (dx, dy) = (h.at[0] - from[0], h.at[1] - from[1]);
        assert!((dy.atan2(dx).to_degrees() - 45.0).abs() < 1e-8 && (dx.hypot(dy) - h.distance).abs() < 1e-8);
        assert!((h.distance - 195.0 / 2.0f64.sqrt()).abs() < 1e-9, "the pointer projected onto the ray: {}", h.distance);
        // square is exact: due north of the point it left, to the last bit
        let n = polar(from, at(3.0, 80.0), POLAR_STEP).unwrap();
        assert_eq!((n.angle, n.at), (90.0, at(0.0, 80.0)));
        let w = polar(from, at(-80.0, -3.0), POLAR_STEP).unwrap();
        assert_eq!((w.angle, w.at), (180.0, at(-80.0, 0.0)));
        let s = polar(from, at(1.0, -80.0), POLAR_STEP).unwrap();
        assert_eq!((s.angle, s.at), (270.0, at(0.0, -80.0)));
        // every step of fifteen degrees is one of them, and the bearing is said from 0 to 360
        for k in 0..24 {
            let a = k as f64 * 15.0;
            let d = heading(a + 4.0);
            assert_eq!(polar(from, at(60.0 * d[0], 60.0 * d[1]), POLAR_STEP).unwrap().angle, a, "{a}");
        }
        // a step of ninety is drawing square
        assert_eq!(polar(from, at(100.0, 95.0), 90.0).map(|h| (h.angle, h.at)), Some((0.0, at(100.0, 0.0))));
        // no direction, or no step
        assert_eq!(polar(from, from, POLAR_STEP), None);
        assert_eq!(polar(from, p, 0.0), None);
    }
}
