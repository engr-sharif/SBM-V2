//! The pipes under the ground, as they lie: a tube along each storm conduit,
//! and a shaft from each inlet down to it.
//!
//! WHERE A PIPE LIES IN PLAN is the network's own line. HOW DEEP is surveyed at
//! two nodes of it and nowhere else, so everywhere else it is laid by a rule,
//! and says that it is (`Pipe::depth_known`; the bands on it, its card):
//!
//! * an end that comes out of the ground — a culvert's, a flared end, an
//!   outfall — is at the ground there;
//! * a buried one has `COVER` feet over it, or lies lower: water runs down a
//!   pipe, so from one end to the other its invert never rises, and what
//!   comes into a node is no lower than what leaves it.
//!
//! A size nobody has recorded is drawn as `SIZE_FT`, and that is said too.

use serde::{Deserialize, Serialize};

/// Feet of ground over a pipe whose depth nobody has surveyed.
pub const COVER: f64 = 3.0;
/// Feet across a pipe whose size nobody has recorded is drawn.
pub const SIZE_FT: f64 = 1.5;
/// Feet between the places the ground over a pipe is asked for.
pub const STEP: f64 = 10.0;
/// Corners round a tube.
pub const SIDES: usize = 10;

/// A conduit to be laid: its line downstream first to last, and what is known of its ends.
#[derive(Clone, Debug)]
pub struct Ask {
    pub id: String,
    pub layer: String,
    pub from: String,
    pub to: String,
    pub size_ft: Option<f64>,
    pub pts: Vec<[f64; 2]>,
}

/// A node of the network: its invert where it was surveyed, whether a pipe there is open to the air, whether it is an inlet with a shaft.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: String,
    pub at: [f64; 2],
    pub invert: Option<f64>,
    pub open: bool,
    pub shaft: bool,
}

/// A pipe laid: the middle of it at each place along it, world feet.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pipe {
    pub id: String,
    pub layer: String,
    pub size_ft: f64,
    pub size_known: bool,
    pub depth_known: bool,
    /// The conduit its water goes on to, as a place in `Pipes::pipes`.
    pub next: Option<usize>,
    pub pts: Vec<[f64; 3]>,
}

/// An inlet's shaft: from the grate down to the pipe.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shaft {
    pub at: [f64; 2],
    pub top: f64,
    pub foot: f64,
    pub wide_ft: f64,
    /// The pipe it feeds, as a place in `Pipes::pipes`.
    pub into: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pipes {
    pub pipes: Vec<Pipe>,
    pub shafts: Vec<Shaft>,
}

/// A line walked at no more than `STEP` feet a stride, its own corners kept.
fn walk(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for s in pts.windows(2) {
        let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let n = (dx.hypot(dy) / STEP).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| [s[0][0] + dx * k as f64 / n as f64, s[0][1] + dy * k as f64 / n as f64]));
    }
    out.extend(pts.last());
    out
}

/// Lay the network in the ground. A conduit with no ground under an end of it is left out (it cannot be put anywhere).
pub fn lay(asks: &[Ask], nodes: &[Node], ground: impl Fn(f64, f64) -> Option<f64>) -> Pipes {
    let node = |id: &str| nodes.iter().find(|n| n.id == id);
    let mut invert: std::collections::BTreeMap<String, f64> = nodes.iter().filter_map(|n| Some((n.id.clone(), n.invert?))).collect();
    let mut done: Vec<Option<Vec<[f64; 3]>>> = vec![None; asks.len()];
    let mut left: Vec<usize> = (0..asks.len()).collect();
    while !left.is_empty() {
        // the one whose water comes from no pipe still to be laid (a ring, which water has not, is broken where it is met)
        let k = left.iter().position(|&k| !left.iter().any(|&q| q != k && asks[q].to == asks[k].from)).unwrap_or(0);
        let a = &asks[left.remove(k)];
        let i = asks.iter().position(|q| std::ptr::eq(q, a)).unwrap_or(0);
        let d = a.size_ft.unwrap_or(SIZE_FT);
        let line = walk(&a.pts);
        // where the survey has no ground, the ground is what it was last along the line
        let mut over: Vec<f64> = Vec::new();
        let first = line.iter().find_map(|p| ground(p[0], p[1]));
        for p in &line {
            match ground(p[0], p[1]).or(over.last().copied()).or(first) {
                Some(g) => over.push(g),
                None => break,
            }
        }
        if over.len() < line.len() || line.len() < 2 {
            continue;
        }
        let open = |id: &str| node(id).is_none_or(|n| n.open);
        let last = line.len() - 1;
        let start = invert.get(&a.from).copied().unwrap_or(over[0] - if open(&a.from) { 0.0 } else { COVER + d });
        let known = [node(&a.from), node(&a.to)].map(|n| n.and_then(|n| n.invert));
        let mut z = vec![start; line.len()];
        let culvert = open(&a.from) && open(&a.to) && known[0].is_none();
        let end = known[1].unwrap_or(if open(&a.to) { over[last] } else { over[last] - COVER - d });
        let end = end.min(start);
        if culvert {
            // straight from one side to the other
            for (k, v) in z.iter_mut().enumerate() {
                *v = start + (end - start) * k as f64 / last as f64;
            }
        } else {
            for k in 1..=last {
                z[k] = z[k - 1].min(over[k] - COVER - d);
            }
            // it comes out where it comes out: the last of it is brought up no higher than it was, and down to the end it has
            let foot = if open(&a.to) { end } else { z[last].min(end) };
            for k in (0..=last).rev() {
                if z[k] >= foot {
                    break;
                }
                z[k] = foot;
            }
            z[last] = foot;
        }
        if !open(&a.to) {
            let e = invert.entry(a.to.clone()).or_insert(z[last]);
            *e = e.min(z[last]);
        }
        done[i] = Some(line.iter().zip(&z).map(|(p, z)| [p[0], p[1], z + d / 2.0]).collect());
    }
    let place: Vec<Option<usize>> = done.iter().scan(0, |n, d| Some(d.as_ref().map(|_| { *n += 1; *n - 1 }))).collect();
    let mut out = Pipes::default();
    for (i, pts) in done.into_iter().enumerate() {
        let (a, Some(pts)) = (&asks[i], pts) else { continue };
        let next = asks.iter().enumerate().find(|(q, b)| b.from == a.to && place[*q].is_some()).and_then(|(q, _)| place[q]);
        let known = |id: &str| node(id).is_some_and(|n| n.invert.is_some());
        out.pipes.push(Pipe { id: a.id.clone(), layer: a.layer.clone(), size_ft: a.size_ft.unwrap_or(SIZE_FT), size_known: a.size_ft.is_some(), depth_known: known(&a.from) && known(&a.to), next, pts });
    }
    for n in nodes.iter().filter(|n| n.shaft) {
        let Some(top) = ground(n.at[0], n.at[1]) else { continue };
        let Some(into) = asks.iter().enumerate().find(|(q, a)| a.from == n.id && place[*q].is_some()).and_then(|(q, _)| place[q]) else { continue };
        let p = &out.pipes[into];
        let foot = p.pts[0][2] - p.size_ft / 2.0;
        if foot < top - 0.5 {
            out.shafts.push(Shaft { at: n.at, top, foot, wide_ft: 2.5, into });
        }
    }
    out
}

/// A corner of the tubes as the shader takes it: the place on the pipe's middle line, which way it stands off it, the way the pipe runs, how far along it is, its radius, and which pipe.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub struct Corner {
    pub at: [f32; 3],
    pub off: [f32; 3],
    pub run: [f32; 3],
    pub far: f32,
    pub r: f32,
    /// The pipe's number, and in bits 8.. what it is: 1 = its depth is assumed, 2 = a shaft.
    pub which: u32,
}

/// The tubes and the shafts as one mesh, relative to `origin`, open at their ends (a pipe is); two triangles a side a stride.
pub fn mesh(p: &Pipes, origin: [f64; 2]) -> (Vec<Corner>, Vec<u32>) {
    let (mut v, mut t) = (Vec::new(), Vec::new());
    let mut tube = |pts: &[[f64; 3]], r: f64, which: u32| {
        let base = v.len() as u32;
        let dir = |a: [f64; 3], b: [f64; 3]| {
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
            d.map(|c| c / l)
        };
        let mut far = 0.0;
        for (k, at) in pts.iter().enumerate() {
            let a = if k > 0 { dir(pts[k - 1], *at) } else { dir(*at, pts[1]) };
            let b = if k + 1 < pts.len() { dir(*at, pts[k + 1]) } else { a };
            if k > 0 {
                far += (0..3).map(|c| (at[c] - pts[k - 1][c]).powi(2)).sum::<f64>().sqrt();
            }
            let run = dir([0.0; 3], [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
            // across it, level; and up from that (a shaft stands: any way across will do)
            let flat = run[0].hypot(run[1]);
            let side = if flat > 1e-6 { [-run[1] / flat, run[0] / flat, 0.0] } else { [1.0, 0.0, 0.0] };
            let up = [side[1] * run[2] - side[2] * run[1], side[2] * run[0] - side[0] * run[2], side[0] * run[1] - side[1] * run[0]].map(|c| -c);
            for s in 0..SIDES {
                let (sn, cs) = (std::f64::consts::TAU * s as f64 / SIDES as f64).sin_cos();
                let off = [0, 1, 2].map(|c| (side[c] * cs + up[c] * sn) as f32);
                v.push(Corner { at: [(at[0] - origin[0]) as f32, (at[1] - origin[1]) as f32, at[2] as f32], off, run: run.map(|c| c as f32), far: far as f32, r: r as f32, which });
            }
        }
        for k in 0..pts.len() as u32 - 1 {
            for s in 0..SIDES as u32 {
                let q = (s + 1) % SIDES as u32;
                let (a, b) = (base + k * SIDES as u32, base + (k + 1) * SIDES as u32);
                t.extend([a + s, b + q, b + s, a + s, a + q, b + q]);
            }
        }
    };
    for (i, q) in p.pipes.iter().enumerate() {
        tube(&q.pts, q.size_ft / 2.0, i as u32 | ((!q.depth_known) as u32) << 8);
    }
    for s in &p.shafts {
        tube(&[[s.at[0], s.at[1], s.top], [s.at[0], s.at[1], s.foot]], s.wide_ft / 2.0, s.into as u32 | 2 << 8);
    }
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: &str, from: &str, to: &str, size: Option<f64>, pts: &[[f64; 2]]) -> Ask {
        Ask { id: id.into(), layer: "l".into(), from: from.into(), to: to.into(), size_ft: size, pts: pts.to_vec() }
    }
    fn node(id: &str, at: [f64; 2], invert: Option<f64>, open: bool, shaft: bool) -> Node {
        Node { id: id.into(), at, invert, open, shaft }
    }
    /// Ground falling a foot in ten to the east, with a hump at x = 150.
    fn hill(x: f64, _: f64) -> Option<f64> {
        (x >= 0.0).then(|| 100.0 - x / 10.0 + if (120.0..180.0).contains(&x) { 8.0 } else { 0.0 })
    }

    #[test]
    fn a_buried_line_falls_all_the_way() {
        let nodes = [node("a", [0.0, 0.0], None, false, true), node("b", [100.0, 0.0], None, false, true), node("out", [300.0, 0.0], None, true, false)];
        // (given out of order: what is upstream is laid first)
        let p = lay(&[ask("two", "b", "out", Some(2.0), &[[100.0, 0.0], [300.0, 0.0]]), ask("one", "a", "b", None, &[[0.0, 0.0], [100.0, 0.0]])], &nodes, hill);
        let (two, one) = (&p.pipes[0], &p.pipes[1]);
        assert_eq!((one.next, two.next, one.size_known, two.size_known, one.depth_known), (Some(0), None, false, true, false));
        for q in [one, two] {
            let low = |i: usize| q.pts[i][2] - q.size_ft / 2.0;
            assert!((1..q.pts.len()).all(|i| low(i) <= low(i - 1) + 1e-9), "{}: water runs down it", q.id);
        }
        // the first has its cover over it; the second starts no higher than the first ends, whatever its own size asks
        assert!((one.pts[0][2] + 0.75 - (100.0 - 3.0)).abs() < 1e-9);
        assert!(two.pts[0][2] - 1.0 <= one.pts.last().unwrap()[2] - 0.75 + 1e-9);
        // under the hump it does not climb, and it comes out at the ground
        assert!(two.pts.iter().all(|q| q[2] <= hill(q[0], 0.0).unwrap() + 1.0 + 1e-9));
        assert!((two.pts.last().unwrap()[2] - 1.0 - 70.0).abs() < 1e-9);
        // a shaft from each inlet to its pipe
        assert_eq!(p.shafts.len(), 2);
        assert!(p.shafts.iter().all(|s| s.top - s.foot > 3.0));
    }

    #[test]
    fn surveyed_ends_are_where_they_were_surveyed() {
        let nodes = [node("a", [10.0, 0.0], Some(91.57), false, false), node("b", [26.0, 0.0], Some(91.2), false, false)];
        let p = lay(&[ask("p", "a", "b", Some(2.0), &[[10.0, 0.0], [26.0, 0.0]])], &nodes, hill);
        assert!(p.pipes[0].depth_known);
        assert!((p.pipes[0].pts[0][2] - 92.57).abs() < 1e-9 && (p.pipes[0].pts.last().unwrap()[2] - 92.2).abs() < 1e-9);
    }

    #[test]
    fn a_culvert_goes_straight_under() {
        let nodes = [node("u", [110.0, 0.0], None, true, false), node("d", [190.0, 0.0], None, true, false)];
        let p = lay(&[ask("c", "u", "d", None, &[[110.0, 0.0], [190.0, 0.0]])], &nodes, hill);
        let q = &p.pipes[0].pts;
        assert!((q[0][2] - 0.75 - 89.0).abs() < 1e-9 && (q.last().unwrap()[2] - 0.75 - 81.0).abs() < 1e-9);
        assert!((q[4][2] - (q[0][2] + q.last().unwrap()[2]) / 2.0).abs() < 1e-9);
        // off the survey altogether it is nowhere
        assert!(lay(&[ask("c", "u", "d", None, &[[-50.0, 0.0], [-20.0, 0.0]])], &nodes, hill).pipes.is_empty());
    }

    #[test]
    fn the_tubes_look_outward() {
        let p = Pipes { pipes: vec![Pipe { id: "p".into(), layer: "l".into(), size_ft: 2.0, size_known: true, depth_known: true, next: None, pts: vec![[0.0, 0.0, 5.0], [10.0, 0.0, 4.0], [20.0, 10.0, 3.0]] }], shafts: vec![Shaft { at: [5.0, 5.0], top: 9.0, foot: 4.0, wide_ft: 2.5, into: 0 }] };
        let (v, t) = mesh(&p, [0.0, 0.0]);
        assert_eq!((v.len(), t.len()), (SIDES * 5, SIDES * 6 * 3));
        for k in t.chunks_exact(3) {
            let at = |i: u32| { let c = v[i as usize]; [0, 1, 2].map(|q| c.at[q] + c.off[q] * c.r) };
            let (a, b, c) = (at(k[0]), at(k[1]), at(k[2]));
            let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let off = v[k[0] as usize].off;
            assert!(n[0] * off[0] + n[1] * off[1] + n[2] * off[2] > 0.0, "a side faces away from the middle of its pipe");
        }
        assert!((v.last().unwrap().which, v[0].which) == (2 << 8, 0));
    }
}
