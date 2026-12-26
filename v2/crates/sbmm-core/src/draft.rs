//! Drafting: the geometry of the modify tools.
//!
//! Offset, mirror, rotate, join and explode, as the current app's tools work
//! them (js/tools.js): pure functions of points, with no store and no view in
//! them, so each is tested here by arithmetic. A path is a list of points in
//! world feet; a closed one is a ring whose last point joins its first.

/// An offset of a path, and what was done to make it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offset {
    pub pts: Vec<[f64; 2]>,
    /// It crosses itself: the caller refuses it rather than keep a bow-tie.
    pub crosses: bool,
    /// Corners too sharp to mitre, cut square instead.
    pub bevels: usize,
}

fn hyp(x: f64, y: f64) -> f64 {
    x.hypot(y)
}

/// Where two lines meet: each a point and a direction. None when they are parallel.
fn meet(p1: [f64; 2], d1: [f64; 2], p2: [f64; 2], d2: [f64; 2]) -> Option<[f64; 2]> {
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((p2[0] - p1[0]) * d2[1] - (p2[1] - p1[1]) * d2[0]) / den;
    Some([p1[0] + d1[0] * t, p1[1] + d1[1] * t])
}

/// Do two segments cross, each strictly inside the other?
fn cross_properly(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// A ring's area with its sign: positive counter-clockwise.
pub fn signed_area(p: &[[f64; 2]]) -> f64 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Where a ring crosses itself, when it does so by enough to matter: then what
/// it encloses is not one number (its outline's area counts one loop against
/// the other, or twice; a count of the places inside it does not). A nick a
/// tracing leaves — the smaller loop under half a hundredth of the whole —
/// does not count. A ring of more points than [`CROSS_POINTS`] is not looked at.
pub fn crosses_itself(p: &[[f64; 2]]) -> Option<[f64; 2]> {
    let n = p.len();
    if !(4..=CROSS_POINTS).contains(&n) {
        return None;
    }
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let (x0, x1, y0, y1) = (a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1]));
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (p[j], p[(j + 1) % n]);
            if c[0].max(d[0]) < x0 || c[0].min(d[0]) > x1 || c[1].max(d[1]) < y0 || c[1].min(d[1]) > y1 || !cross_properly(a, b, c, d) {
                continue;
            }
            let Some(at) = meet(a, [b[0] - a[0], b[1] - a[1]], c, [d[0] - c[0], d[1] - c[1]]) else { continue };
            // the ring is two loops through that place, about it: coordinates are millions of feet
            let near = |q: &[f64; 2]| [q[0] - at[0], q[1] - at[1]];
            let one: Vec<[f64; 2]> = std::iter::once([0.0, 0.0]).chain(p[i + 1..=j].iter().map(near)).collect();
            let two: Vec<[f64; 2]> = std::iter::once([0.0, 0.0]).chain(p[j + 1..].iter().chain(&p[..=i]).map(near)).collect();
            let (s, t) = (signed_area(&one).abs(), signed_area(&two).abs());
            if s.min(t) > 0.005 * (s + t) {
                return Some(at);
            }
        }
    }
    None
}

/// The most points a ring is searched for crossings over: every edge is held against every other.
pub const CROSS_POINTS: usize = 4000;

/// A path moved `d` feet to its right-hand side (negative: its left), edge by
/// edge, the edges mitred where they meet and cut square where the mitre
/// would run more than ten times the distance. None when nothing is left of
/// it: no edge, no distance, or a ring that has turned inside out (the current
/// app keeps a ring pushed right through itself; this does not).
pub fn offset_path(pts: &[[f64; 2]], closed: bool, d: f64) -> Option<Offset> {
    let n = pts.len();
    if n < 2 || !d.is_finite() || d == 0.0 {
        return None;
    }
    // each edge moved over: its two ends, its direction, and the corner it starts at
    struct Edge {
        a: [f64; 2],
        b: [f64; 2],
        u: [f64; 2],
    }
    let mut edges: Vec<(Edge, usize)> = Vec::new();
    for i in 0..if closed { n } else { n - 1 } {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l = hyp(ex, ey);
        if l < 1e-9 {
            continue;
        }
        let (nx, ny) = (ey / l, -ex / l);
        edges.push((Edge { a: [a[0] + nx * d, a[1] + ny * d], b: [b[0] + nx * d, b[1] + ny * d], u: [ex / l, ey / l] }, i));
    }
    let e = edges.len();
    if e == 0 {
        return None;
    }
    let mut out: Vec<[f64; 2]> = Vec::new();
    let mut bevels = 0;
    let mut joint = |out: &mut Vec<[f64; 2]>, e1: &Edge, e2: &Edge, corner: [f64; 2]| match meet(e1.a, e1.u, e2.a, e2.u) {
        Some(p) if hyp(p[0] - corner[0], p[1] - corner[1]) <= d.abs() * 10.0 => out.push(p),
        _ => {
            bevels += 1;
            out.push(e1.b);
            out.push(e2.a);
        }
    };
    if closed {
        for k in 0..e {
            joint(&mut out, &edges[(k + e - 1) % e].0, &edges[k].0, pts[edges[k].1]);
        }
    } else {
        out.push(edges[0].0.a);
        for k in 1..e {
            joint(&mut out, &edges[k - 1].0, &edges[k].0, pts[edges[k].1]);
        }
        out.push(edges[e - 1].0.b);
    }
    if out.len() < if closed { 3 } else { 2 } {
        return None;
    }
    // a ring pushed through itself comes out the other way round
    if closed && signed_area(&out).signum() != signed_area(pts).signum() {
        return None;
    }
    // An edge that comes out pointing the other way has been pushed through
    // its neighbours: a ring offset inwards by more than half its width turns
    // inside out TWICE and keeps its sense, so the sign of its area does not
    // say so. (Where a corner was cut square the edges no longer pair off one
    // to one, and the crossing test below is what there is.)
    let mut crosses = false;
    if bevels == 0 && out.len() == if closed { e } else { e + 1 } {
        let m = out.len();
        let back = (0..e).any(|k| {
            let (a, b) = (out[k], out[(k + 1) % m]);
            (b[0] - a[0]) * edges[k].0.u[0] + (b[1] - a[1]) * edges[k].0.u[1] <= 0.0
        });
        if back && closed {
            return None;
        }
        crosses = back;
    }
    let (q, m) = (&out, out.len());
    let lim = if closed { m } else { m - 1 };
    if m <= 1200 {
        'all: for i in 0..lim {
            for j in i + 2..lim {
                if closed && i == 0 && j == lim - 1 {
                    continue;
                }
                if cross_properly(q[i], q[(i + 1) % m], q[j], q[(j + 1) % m]) {
                    crosses = true;
                    break 'all;
                }
            }
        }
    }
    Some(Offset { pts: out, crosses, bevels })
}

/// Which side of a path a point is on: 1 its right-hand side, -1 its left —
/// by the edge nearest the point.
pub fn side_of(pts: &[[f64; 2]], closed: bool, q: [f64; 2]) -> f64 {
    let (mut best, mut side) = (f64::INFINITY, 1.0);
    let n = pts.len();
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (ex * ex + ey * ey).max(1e-12);
        let t = (((q[0] - a[0]) * ex + (q[1] - a[1]) * ey) / l2).clamp(0.0, 1.0);
        let dd = hyp(q[0] - (a[0] + ex * t), q[1] - (a[1] + ey * t));
        if dd < best {
            best = dd;
            let l = l2.sqrt();
            side = if (q[0] - a[0]) * (ey / l) + (q[1] - a[1]) * (-ex / l) >= 0.0 { 1.0 } else { -1.0 };
        }
    }
    side
}

/// How far a point is from a path: to its nearest edge.
pub fn distance_to(pts: &[[f64; 2]], closed: bool, q: [f64; 2]) -> f64 {
    let n = pts.len();
    let mut best = f64::INFINITY;
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (ex * ex + ey * ey).max(1e-12);
        let t = (((q[0] - a[0]) * ex + (q[1] - a[1]) * ey) / l2).clamp(0.0, 1.0);
        best = best.min(hyp(q[0] - (a[0] + ex * t), q[1] - (a[1] + ey * t)));
    }
    best
}

/// A point mirrored across the line through `a` and `b`.
pub fn reflect(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = { let v = dx * dx + dy * dy; if v == 0.0 { 1e-12 } else { v } };
    let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2;
    [2.0 * (a[0] + dx * t) - p[0], 2.0 * (a[1] + dy * t) - p[1]]
}

/// A point turned about `c` by `rad`, counter-clockwise.
pub fn rotate(p: [f64; 2], c: [f64; 2], rad: f64) -> [f64; 2] {
    let (s, co, dx, dy) = (rad.sin(), rad.cos(), p[0] - c[0], p[1] - c[1]);
    [c[0] + dx * co - dy * s, c[1] + dx * s + dy * co]
}

/// A path as its edges, each two points: what exploding it leaves.
pub fn explode(pts: &[[f64; 2]], closed: bool) -> Vec<[[f64; 2]; 2]> {
    let n = pts.len();
    (0..if closed { n } else { n.saturating_sub(1) }).map(|i| [pts[i], pts[(i + 1) % n]]).filter(|s| hyp(s[1][0] - s[0][0], s[1][1] - s[0][1]) > 1e-9).collect()
}

/// Lines joined end to end where their ends meet within `tol`: beginning with
/// the first, each of the others is taken (turned round if need be) while one
/// of them ends where the growing line does. Answers the joined line and which
/// of the lines went into it (the first always does). A line that closes on
/// itself stops taking more.
pub fn join(lines: &[Vec<[f64; 2]>], tol: f64) -> (Vec<[f64; 2]>, Vec<usize>) {
    let Some(first) = lines.first() else { return (Vec::new(), Vec::new()) };
    let near = |a: [f64; 2], b: [f64; 2]| hyp(a[0] - b[0], a[1] - b[1]) <= tol;
    let (mut out, mut used) = (first.clone(), vec![0usize]);
    loop {
        if out.len() > 2 && near(out[0], out[out.len() - 1]) {
            break;
        }
        let (head, tail) = (out[0], out[out.len() - 1]);
        // the nearest end among those not yet taken: (line, its end joins our tail?, it is turned round?)
        let mut found: Option<(usize, bool, bool, f64)> = None;
        for (k, l) in lines.iter().enumerate().filter(|(k, l)| !used.contains(k) && l.len() >= 2) {
            let (a, b) = (l[0], l[l.len() - 1]);
            for (at_tail, turned, d) in [(true, false, hyp(tail[0] - a[0], tail[1] - a[1])), (true, true, hyp(tail[0] - b[0], tail[1] - b[1])), (false, false, hyp(head[0] - b[0], head[1] - b[1])), (false, true, hyp(head[0] - a[0], head[1] - a[1]))] {
                if d <= tol && found.is_none_or(|f| d < f.3) {
                    found = Some((k, at_tail, turned, d));
                }
            }
        }
        let Some((k, at_tail, turned, _)) = found else { break };
        let mut l = lines[k].clone();
        if turned {
            l.reverse();
        }
        if at_tail {
            // (the shared point is kept once)
            out.extend_from_slice(&l[1..]);
        } else {
            l.pop();
            l.extend_from_slice(&out);
            out = l;
        }
        used.push(k);
    }
    (out, used)
}

/// A dimension as it is drawn: the measured line set `off` feet to its
/// right-hand side (negative: its left), the two witness lines out to it and a
/// little past, and a tick across each end. Each is a line of two points.
pub fn dimension(a: [f64; 2], b: [f64; 2], off: f64, tick: f64) -> Vec<[[f64; 2]; 2]> {
    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
    let l = hyp(ex, ey);
    if l < 1e-9 {
        return Vec::new();
    }
    let (ux, uy, nx, ny) = (ex / l, ey / l, ey / l, -ex / l);
    let (a2, b2) = ([a[0] + nx * off, a[1] + ny * off], [b[0] + nx * off, b[1] + ny * off]);
    let mut out = vec![[a2, b2]];
    // witness lines: only where the dimension stands off the points it measures
    if off.abs() > 1e-9 {
        let past = tick * off.signum();
        out.push([a, [a2[0] + nx * past, a2[1] + ny * past]]);
        out.push([b, [b2[0] + nx * past, b2[1] + ny * past]]);
    }
    // a tick across each end, slanted as a drafter's is
    let (tx, ty) = ((ux + nx) * tick * 0.5, (uy + ny) * tick * 0.5);
    out.push([[a2[0] - tx, a2[1] - ty], [a2[0] + tx, a2[1] + ty]]);
    out.push([[b2[0] - tx, b2[1] - ty], [b2[0] + tx, b2[1] + ty]]);
    out
}

/// A drawn stroke with fewer points: those farther than `tol` from the line
/// through their neighbours are kept (Douglas-Peucker). A stroke that closes
/// on itself is split at the point farthest from its start first, so a drawn
/// loop does not collapse to a line.
pub fn simplify(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut spans = vec![(0usize, n - 1)];
    if hyp(pts[0][0] - pts[n - 1][0], pts[0][1] - pts[n - 1][1]) <= tol {
        let far = (1..n - 1).max_by(|&i, &j| hyp(pts[i][0] - pts[0][0], pts[i][1] - pts[0][1]).total_cmp(&hyp(pts[j][0] - pts[0][0], pts[j][1] - pts[0][1]))).unwrap();
        keep[far] = true;
        spans = vec![(0, far), (far, n - 1)];
    }
    while let Some((i, j)) = spans.pop() {
        if j <= i + 1 {
            continue;
        }
        let (a, b) = (pts[i], pts[j]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ex * ex + ey * ey;
        let (mut worst, mut at) = (0.0, i);
        for k in i + 1..j {
            let p = pts[k];
            let d = if l2 < 1e-18 { hyp(p[0] - a[0], p[1] - a[1]) } else { ((p[0] - a[0]) * ey - (p[1] - a[1]) * ex).abs() / l2.sqrt() };
            if d > worst {
                (worst, at) = (d, k);
            }
        }
        if worst > tol {
            keep[at] = true;
            spans.push((i, at));
            spans.push((at, j));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        hyp(a[0] - b[0], a[1] - b[1]) < 1e-9
    }

    #[test]
    fn a_ring_that_crosses_itself_is_found_and_a_nick_in_one_is_not() {
        let o = |p: &[[f64; 2]]| -> Vec<[f64; 2]> { p.iter().map(|q| [q[0] + 6_371_000.0, q[1] + 2_128_000.0]).collect() };
        // a bow-tie of two equal loops: its outline's area is nothing at all, and half the square is inside it
        let tie = o(&[[0.0, 0.0], [100.0, 100.0], [100.0, 0.0], [0.0, 100.0]]);
        assert!(signed_area(&tie).abs() < 1e-3);
        let at = crosses_itself(&tie).unwrap();
        assert!((at[0] - 6_371_050.0).abs() < 1e-6 && (at[1] - 2_128_050.0).abs() < 1e-6, "{at:?}");
        // a loop inside, the same way round: its outline counts it twice
        assert!(crosses_itself(&o(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [40.0, 100.0], [40.0, 40.0], [70.0, 40.0], [70.0, 70.0], [0.0, 70.0]])).is_some());
        // a plain ring, a notched one, and one whose last edge turns back over its first by a foot
        assert_eq!(crosses_itself(&o(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]])), None);
        assert_eq!(crosses_itself(&o(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [50.0, 10.0], [0.0, 100.0]])), None);
        assert_eq!(crosses_itself(&o(&[[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0], [1.0, -1.0]])), None);
    }

    #[test]
    fn a_square_offset_is_a_square_that_much_larger_or_smaller() {
        // counter-clockwise: its right-hand side is outside
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let out = offset_path(&sq, true, 2.0).unwrap();
        assert_eq!((out.pts.len(), out.bevels, out.crosses), (4, 0, false));
        assert!((signed_area(&out.pts) - 14.0 * 14.0).abs() < 1e-9);
        assert!(close(out.pts[0], [-2.0, -2.0]) && close(out.pts[2], [12.0, 12.0]));
        let inn = offset_path(&sq, true, -2.0).unwrap();
        assert!((signed_area(&inn.pts) - 36.0).abs() < 1e-9);
        // pushed in past its middle it turns inside out: nothing is left of it
        assert_eq!(offset_path(&sq, true, -6.0), None);
        // no distance, or nothing to move
        assert_eq!(offset_path(&sq, true, 0.0), None);
        assert_eq!(offset_path(&[[1.0, 1.0]], false, 2.0), None);
        // which side a point is on, and how far off
        assert_eq!((side_of(&sq, true, [5.0, -3.0]), side_of(&sq, true, [5.0, 3.0])), (1.0, -1.0));
        assert!((distance_to(&sq, true, [5.0, -3.0]) - 3.0).abs() < 1e-12 && (distance_to(&sq, false, [-4.0, 5.0]) - hyp(4.0, 5.0)).abs() < 1e-12);
    }

    #[test]
    fn an_open_line_keeps_its_ends_square_and_a_spike_is_bevelled() {
        // an L: east 10, then north 10; offset 1 to the right (south, then east)
        let l = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let r = offset_path(&l, false, 1.0).unwrap();
        assert_eq!(r.pts.len(), 3);
        assert!(close(r.pts[0], [0.0, -1.0]) && close(r.pts[1], [11.0, -1.0]) && close(r.pts[2], [11.0, 10.0]));
        // a hairpin: the mitre would run far past ten times the distance, so the corner is cut square
        let spike = [[0.0, 0.0], [100.0, 0.0], [0.0, 1.0]];
        let b = offset_path(&spike, false, 1.0).unwrap();
        assert_eq!((b.bevels, b.pts.len()), (1, 4));
        // a line doubled back near itself, offset by more than the gap: the offset crosses itself, and says so
        let zig = [[0.0, 0.0], [10.0, 0.0], [10.0, 1.0], [0.0, 1.0], [0.0, 2.0], [10.0, 2.0]];
        assert!(offset_path(&zig, false, 3.0).unwrap().crosses);
        assert!(!offset_path(&zig, false, 0.2).unwrap().crosses);
    }

    #[test]
    fn a_mirror_and_a_turn_are_what_they_say() {
        // across the line y = x
        assert!(close(reflect([3.0, 1.0], [0.0, 0.0], [5.0, 5.0]), [1.0, 3.0]));
        // twice is back where it was
        let p = [7.25, -3.5];
        assert!(close(reflect(reflect(p, [1.0, 2.0], [4.0, 9.0]), [1.0, 2.0], [4.0, 9.0]), p));
        // a quarter turn about a point, counter-clockwise
        assert!(close(rotate([2.0, 0.0], [1.0, 0.0], std::f64::consts::FRAC_PI_2), [1.0, 1.0]));
        // lengths are kept
        let (a, b) = ([3.0, 4.0], [10.0, -2.0]);
        let (ra, rb) = (rotate(a, [5.0, 5.0], 1.1), rotate(b, [5.0, 5.0], 1.1));
        assert!((hyp(ra[0] - rb[0], ra[1] - rb[1]) - hyp(a[0] - b[0], a[1] - b[1])).abs() < 1e-12);
    }

    #[test]
    fn lines_join_where_their_ends_meet_and_a_shape_explodes_into_its_edges() {
        let a = vec![[0.0, 0.0], [10.0, 0.0]];
        let b = vec![[20.0, 5.0], [10.0, 0.02]]; // drawn the other way, ending 0.02 ft from a's end
        let c = vec![[20.0, 5.0], [30.0, 5.0]];
        let far = vec![[100.0, 100.0], [110.0, 100.0]];
        let (line, used) = join(&[a.clone(), far.clone(), c.clone(), b.clone()], 0.1);
        assert_eq!(used, vec![0, 3, 2]);
        assert_eq!(line, vec![[0.0, 0.0], [10.0, 0.0], [20.0, 5.0], [30.0, 5.0]]);
        // one that meets the START is put in front
        let before = vec![[-5.0, -5.0], [0.0, 0.0]];
        let (line, used) = join(&[a.clone(), before], 0.1);
        assert_eq!((line, used), (vec![[-5.0, -5.0], [0.0, 0.0], [10.0, 0.0]], vec![0, 1]));
        // nothing near: only itself
        assert_eq!(join(&[a.clone(), far], 0.1).1, vec![0]);
        // a triangle and an L, as edges
        let tri = [[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]];
        assert_eq!(explode(&tri, true).len(), 3);
        assert_eq!(explode(&tri, false), vec![[tri[0], tri[1]], [tri[1], tri[2]]]);
        assert_eq!(explode(&[[1.0, 1.0], [1.0, 1.0]], false).len(), 0);
    }

    #[test]
    fn a_dimension_stands_off_its_points_with_witness_lines_and_ticks() {
        // east 10, set 3 to the right (south)
        let d = dimension([0.0, 0.0], [10.0, 0.0], 3.0, 1.0);
        assert_eq!(d.len(), 5);
        assert_eq!(d[0], [[0.0, -3.0], [10.0, -3.0]]);
        // witness lines from the points to a tick's length past the dimension line
        assert_eq!((d[1], d[2]), ([[0.0, 0.0], [0.0, -4.0]], [[10.0, 0.0], [10.0, -4.0]]));
        // on the points themselves there are no witness lines: the line and two ticks
        assert_eq!(dimension([0.0, 0.0], [10.0, 0.0], 0.0, 1.0).len(), 3);
        assert!(dimension([1.0, 1.0], [1.0, 1.0], 2.0, 1.0).is_empty());
    }

    #[test]
    fn a_stroke_keeps_its_corners_and_a_loop_stays_a_loop() {
        // a wobbling line east with one real corner
        let mut s: Vec<[f64; 2]> = (0..=20).map(|i| [i as f64, if i % 2 == 0 { 0.0 } else { 0.05 }]).collect();
        s.extend((1..=10).map(|j| [20.0, j as f64]));
        let got = simplify(&s, 0.2);
        assert_eq!(got, vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0]]);
        // a circle drawn round to where it began is still round
        let ring: Vec<[f64; 2]> = (0..=72).map(|k| { let a = k as f64 / 72.0 * std::f64::consts::TAU; [50.0 * a.cos(), 50.0 * a.sin()] }).collect();
        let r = simplify(&ring, 0.5);
        assert!(r.len() >= 12 && r.len() < 73, "{} points", r.len());
        let open: Vec<[f64; 2]> = r[..r.len() - 1].to_vec();
        assert!((signed_area(&open).abs() - std::f64::consts::PI * 2500.0).abs() < 0.03 * std::f64::consts::PI * 2500.0);
    }
}
