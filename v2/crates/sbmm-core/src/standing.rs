//! What is built on the site and is not a building: fences and power poles.
//!
//! WHERE they stand is EA's (its CAD: a fence is a line, a pole a point), and
//! the ground under them is the survey's. HOW TALL they are and what they are
//! made of is not surveyed: a fence is given the height, the posts and the wire
//! of a common chain-link one, a pole the crossarm of a common timber one, and
//! its height too where the lidar has not said it.
//!
//! EA drew no conductors. A wire hangs here only where the lidar saw one
//! (`sbmm-pack`'s `wires` says how that is told), at the heights it was seen
//! at: joined up without that, the poles would be a circuit nobody surveyed.
//!
//! What travels in the pack is where each post and each pole stands. The shapes
//! are made here, for the view: thin round things as RODS (a line with a
//! radius, which the view draws as a strip that faces the eye, never narrower
//! than it can show), and a pole seen from near as a small mesh.

use crate::pack::PackError;

/// A fence's height, and how far apart its posts are, feet: common ones.
pub const FENCE_FT: f64 = 4.5;
pub const POST_EVERY_FT: f64 = 8.0;
/// A pole's height above the ground, feet: a common one.
pub const POLE_FT: f64 = 34.0;
/// A post, or a pole, goes this far under the ground it stands on.
pub const UNDER_FT: f64 = 0.4;
/// A pole's radius at the ground and at its top.
pub const POLE_R: [f64; 2] = [0.52, 0.33];
/// Half a crossarm, and how far under the pole's top it is.
pub const ARM_HALF_FT: f64 = 4.0;
pub const ARM_DOWN_FT: f64 = 1.0;
/// How far out from the middle of its pole a crossarm is: it is bolted to its side.
pub const ARM_OUT: f64 = 0.5;
/// How far under a pole's top its insulators hold a wire.
pub const HELD_FT: f64 = ARM_DOWN_FT - 0.2 - 0.44;
/// How far the wires of a chain-link fence are from one another along its top: 2 inches across the mesh.
pub const MESH_FT: f64 = 0.2357;

const FENCES: &[u8; 4] = b"SBF1";
const POLES: &[u8; 4] = b"SBP2";

/// One post of a fence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    /// World feet; `p[2]` is the ground it stands on.
    pub p: [f64; 3],
    /// Feet along its fence from where that begins.
    pub along: f64,
    /// Whether wire is hung from it to the next one (not from a fence's last, nor where the survey has no ground).
    pub hung: bool,
    /// Where a run of wire ends or turns: a stouter post.
    pub stout: bool,
}

/// One of EA's fence lines, and which posts are its.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Its posts end before this one (and begin where the line before it ends).
    pub end: u32,
    /// How long EA drew it, and how much of that stands, feet.
    pub drawn_ft: f32,
    pub stood_ft: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fences {
    pub posts: Vec<Post>,
    pub lines: Vec<Line>,
}

/// Where a ray meets a fence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Met {
    /// Which of the lines.
    pub line: usize,
    /// Feet along the ray.
    pub at: f64,
    /// The place on the plan, and the fence's ground there.
    pub p: [f64; 3],
}

fn turns(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    lu < 1e-9 || lv < 1e-9 || (u[0] * v[0] + u[1] * v[1]) / (lu * lv) < 0.966
}

impl Fences {
    /// Stand a fence along `line`: a post at each of its corners and about
    /// every eight feet between them, each on its ground. Where there is none
    /// the fence breaks: it does not cross ground the survey never saw.
    pub fn line(&mut self, line: &[[f64; 2]], ground: impl Fn(f64, f64) -> Option<f64>) {
        let (mut drawn, mut stood) = (0.0, 0.0);
        let first = self.posts.len();
        let mut open = false;
        let mut put = |posts: &mut Vec<Post>, p: [f64; 2], along: f64, stout: bool| -> f64 {
            match ground(p[0], p[1]) {
                Some(z) => {
                    let mut run = 0.0;
                    if open {
                        let last = posts.last_mut().expect("a run that is open has a post");
                        last.hung = true;
                        run = (p[0] - last.p[0]).hypot(p[1] - last.p[1]);
                    }
                    posts.push(Post { p: [p[0], p[1], z], along, hung: false, stout: stout || !open });
                    open = true;
                    run
                }
                None => {
                    if let (true, Some(last)) = (open, posts.last_mut()) {
                        last.stout = true;
                    }
                    open = false;
                    0.0
                }
            }
        };
        for (i, w) in line.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            if i == 0 {
                put(&mut self.posts, a, 0.0, true);
            }
            if l < 0.01 {
                continue;
            }
            let n = (l / POST_EVERY_FT).round().max(1.0) as usize;
            for k in 1..=n {
                let u = k as f64 / n as f64;
                let corner = k == n && line.get(i + 2).is_none_or(|c| turns(a, b, *c));
                stood += put(&mut self.posts, [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u], drawn + l * u, corner);
            }
            drawn += l;
        }
        // (a post by itself, with no ground either side of it to hang wire to, is not a fence)
        let mut k = first;
        while k < self.posts.len() {
            if !self.posts[k].hung && (k == first || !self.posts[k - 1].hung) {
                self.posts.remove(k);
            } else {
                k += 1;
            }
        }
        self.lines.push(Line { end: self.posts.len() as u32, drawn_ft: drawn as f32, stood_ft: stood as f32 });
    }

    /// `SBF1`, how many posts and lines, the origin the places are counted
    /// from; then 16 bytes a post (place, and feet along — below zero where
    /// wire is hung to the next) and a byte for a stout one, and 12 a line.
    pub fn to_bytes(&self, origin: [f64; 2]) -> Vec<u8> {
        let mut out = head(FENCES, self.posts.len(), self.lines.len(), origin);
        for p in &self.posts {
            for v in [(p.p[0] - origin[0]) as f32, (p.p[1] - origin[1]) as f32, p.p[2] as f32, p.along as f32] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend(self.posts.iter().map(|p| p.hung as u8 | (p.stout as u8) << 1));
        for l in &self.lines {
            out.extend_from_slice(&l.end.to_le_bytes());
            out.extend_from_slice(&l.drawn_ft.to_le_bytes());
            out.extend_from_slice(&l.stood_ft.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Fences, PackError> {
        let (n, m, origin) = read_head(b, FENCES)?;
        if Some(b.len()) != n.checked_mul(17).and_then(|v| v.checked_add(m.checked_mul(12)?)?.checked_add(28)) {
            return Err(PackError::Corrupt("the fences' length is not their count"));
        }
        let f = |at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let posts = (0..n)
            .map(|k| {
                let (at, how) = (28 + k * 16, b[28 + n * 16 + k]);
                Post { p: [origin[0] + f(at) as f64, origin[1] + f(at + 4) as f64, f(at + 8) as f64], along: f(at + 12) as f64, hung: how & 1 == 1, stout: how & 2 == 2 }
            })
            .collect::<Vec<_>>();
        let lines = (0..m)
            .map(|k| {
                let at = 28 + n * 17 + k * 12;
                Line { end: u32::from_le_bytes(b[at..at + 4].try_into().unwrap()), drawn_ft: f(at + 4), stood_ft: f(at + 8) }
            })
            .collect::<Vec<_>>();
        if lines.windows(2).any(|w| w[0].end > w[1].end) || lines.last().map_or(0, |l| l.end as usize) != n || posts.last().is_some_and(|p| p.hung) {
            return Err(PackError::Corrupt("the fences' posts are not their lines'"));
        }
        Ok(Fences { posts, lines })
    }

    /// The bays: each post wire is hung from, with the next.
    pub fn bays(&self) -> impl Iterator<Item = (&Post, &Post)> {
        self.posts.windows(2).filter(|w| w[0].hung).map(|w| (&w[0], &w[1]))
    }

    /// The fence a ray meets first within `far` feet of its start. `d` is a
    /// unit direction; heights are stretched by `z_scale`, as the ground's are.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<Met> {
        let mut best: Option<(usize, Met)> = None;
        for (k, w) in self.posts.windows(2).enumerate().filter(|(_, w)| w[0].hung) {
            let (a, b) = (w[0].p, w[1].p);
            let e = [b[0] - a[0], b[1] - a[1]];
            // where the ray crosses the upright plane the bay is in
            let across = d[0] * e[1] - d[1] * e[0];
            if across.abs() < 1e-12 {
                continue;
            }
            let at = ((a[0] - o[0]) * e[1] - (a[1] - o[1]) * e[0]) / across;
            if !(at >= 0.0 && at <= far) || best.is_some_and(|b| at >= b.1.at) {
                continue;
            }
            let (x, y) = (o[0] + d[0] * at, o[1] + d[1] * at);
            let u = ((x - a[0]) * e[0] + (y - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let z = a[2] + (b[2] - a[2]) * u;
            if (0.0..=FENCE_FT).contains(&((o[2] + d[2] * at) / z_scale - z)) {
                best = Some((k, Met { line: 0, at, p: [x, y, z] }));
            }
        }
        best.map(|(k, m)| Met { line: self.lines.partition_point(|l| l.end as usize <= k), ..m })
    }

    /// The posts and the rails, as the view takes them: feet from `origin`.
    pub fn rods(&self, origin: [f64; 2]) -> Vec<Rod> {
        let at = |p: &Post, up: f64| [(p.p[0] - origin[0]) as f32, (p.p[1] - origin[1]) as f32, (p.p[2] + up) as f32];
        let posts = self.posts.iter().map(|p| {
            let (r, over) = if p.stout { (0.125, 0.22) } else { (0.095, 0.08) };
            Rod { a: at(p, -UNDER_FT), ra: r, b: at(p, FENCE_FT + over), rb: r, up: [-UNDER_FT as f32, (FENCE_FT + over) as f32], kind: STEEL }
        });
        let rails = self.bays().map(|(p, q)| Rod { a: at(p, FENCE_FT), ra: 0.068, b: at(q, FENCE_FT), rb: 0.068, up: [FENCE_FT as f32; 2], kind: STEEL });
        posts.chain(rails).collect()
    }

    /// The wire, bay by bay: `[x, y, ground, where its mesh begins, x, y, ground, how long the bay is]`.
    pub fn wire(&self, origin: [f64; 2]) -> Vec<[f32; 8]> {
        self.bays()
            .map(|(p, q)| {
                let l = (q.p[0] - p.p[0]).hypot(q.p[1] - p.p[1]);
                // (the mesh runs on from bay to bay: only its remainder is carried, a small number that a small number holds)
                [(p.p[0] - origin[0]) as f32, (p.p[1] - origin[1]) as f32, p.p[2] as f32, (p.along.rem_euclid(MESH_FT)) as f32, (q.p[0] - origin[0]) as f32, (q.p[1] - origin[1]) as f32, q.p[2] as f32, l as f32]
            })
            .collect()
    }
}

/// Where a pole's height is from: a common one, the site's own lidar, the public one round it.
pub const FROM_NONE: u8 = 0;
pub const FROM_SITE_LIDAR: u8 = 1;
pub const FROM_USGS_LIDAR: u8 = 2;

/// A pole: where it stands, on its ground, and the way its crossarm points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pole {
    pub p: [f64; 3],
    /// Radians, counter-clockwise from east.
    pub turn: f64,
    /// Its height above the ground, feet, and what says so.
    pub h: f32,
    pub from: u8,
}

/// A wire the lidar saw, from one pole to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// How far it hangs under the straight way in the middle, feet.
    pub down: f32,
    /// The two poles, by their places in the list.
    pub poles: [u16; 2],
    /// How much of the way between them the lidar's tops lie on its sag, and how near, feet (rms).
    pub seen: f32,
    pub rms: f32,
    /// How wide the band is that the lidar has there, feet: a wire is drawn at each edge of a wide one.
    pub band: f32,
}

impl Wire {
    /// Where it is, `w` of the way along.
    pub fn at(&self, w: f64) -> [f64; 3] {
        let m = |k: usize| self.a[k] + (self.b[k] - self.a[k]) * w;
        [m(0), m(1), m(2) - 4.0 * self.down as f64 * w * (1.0 - w)]
    }
    pub fn length(&self) -> f64 {
        (self.b[0] - self.a[0]).hypot(self.b[1] - self.a[1])
    }
    /// The straight pieces it is drawn as: about ten feet each.
    fn pieces(&self) -> usize {
        (self.length() / 10.0).ceil().clamp(1.0, 80.0) as usize
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poles {
    pub list: Vec<Pole>,
    pub wires: Vec<Wire>,
}

/// What of the poles a ray meets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hung {
    Pole(usize),
    /// Which wire, and how far along it.
    Wire(usize, f64),
}

impl Poles {
    /// Stand a pole at each point that has ground, its crossarm square to the
    /// way to the nearest other: which way a line runs is not drawn, and that
    /// is the nearest thing to it that is. Each as tall as one commonly is.
    pub fn stand(points: &[[f64; 2]], ground: impl Fn(f64, f64) -> Option<f64>) -> Poles {
        let list = points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let z = ground(p[0], p[1])?;
                let next = points.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, q)| [q[0] - p[0], q[1] - p[1]]).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
                let turn = next.map_or(0.0, |v| v[1].atan2(v[0]) + std::f64::consts::FRAC_PI_2);
                Some(Pole { p: [p[0], p[1], z], turn, h: POLE_FT as f32, from: FROM_NONE })
            })
            .collect();
        Poles { list, wires: Vec::new() }
    }

    /// Which of the lidar's trees these poles are. A canopy is found by what
    /// stands up out of the ground, and a pole stands up out of the ground: the
    /// table has most of them, as slender conifers a foot or two from EA's
    /// point and a pole's height. A power pole is never a tree: those are left
    /// out of the pack's, and say how high their pole is. `trees` is each
    /// tree's place, height, crown radius, row and survey; the answer is each
    /// pole's row, or 0.
    pub fn known(&mut self, trees: impl Iterator<Item = ([f64; 2], f64, f64, u32, u8)>) -> Vec<u32> {
        let mut near: Vec<(f64, u32)> = vec![(f64::MAX, 0); self.list.len()];
        for (at, h, r, id, src) in trees {
            for (k, p) in self.list.iter_mut().enumerate() {
                let away = (at[0] - p.p[0]).hypot(at[1] - p.p[1]);
                // (a crown that reaches wide is taken only where its very top is over the pole)
                if away < near[k].0 && away <= if r <= 6.5 { 4.6 } else { 3.0 } && (22.0..=46.0).contains(&h) {
                    near[k] = (away, id);
                    (p.h, p.from) = (h as f32, src + 1);
                }
            }
        }
        near.into_iter().map(|n| n.1).collect()
    }

    /// `SBP2`, how many poles and wires, the origin; then 24 bytes a pole
    /// (place, turn, height, where that is from) and 44 a wire (its two ends,
    /// how far it hangs, how much of it was seen, how near, how wide the band,
    /// and its two poles).
    pub fn to_bytes(&self, origin: [f64; 2]) -> Vec<u8> {
        let mut out = head(POLES, self.list.len(), self.wires.len(), origin);
        let mut put = |v: &[f32]| v.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        let at = |p: [f64; 3]| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32, p[2] as f32];
        for p in &self.list {
            put(&at(p.p));
            put(&[p.turn as f32, p.h, p.from as f32]);
        }
        for w in &self.wires {
            put(&at(w.a));
            put(&at(w.b));
            put(&[w.down, w.seen, w.rms, w.band, f32::from_bits(w.poles[0] as u32 | (w.poles[1] as u32) << 16)]);
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Poles, PackError> {
        let (n, m, origin) = read_head(b, POLES)?;
        if Some(b.len()) != n.checked_mul(24).and_then(|v| v.checked_add(m.checked_mul(44)?)?.checked_add(28)) {
            return Err(PackError::Corrupt("the poles' length is not their count"));
        }
        let f = |at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let place = |at: usize| [origin[0] + f(at) as f64, origin[1] + f(at + 4) as f64, f(at + 8) as f64];
        let list = (0..n).map(|k| 28 + k * 24).map(|at| Pole { p: place(at), turn: f(at + 12) as f64, h: f(at + 16), from: f(at + 20) as u8 }).collect();
        let wires: Vec<Wire> = (0..m)
            .map(|k| 28 + n * 24 + k * 44)
            .map(|at| {
                let of = f(at + 40).to_bits();
                Wire { a: place(at), b: place(at + 12), down: f(at + 24), seen: f(at + 28), rms: f(at + 32), band: f(at + 36), poles: [of as u16, (of >> 16) as u16] }
            })
            .collect();
        if wires.iter().any(|w| w.poles.iter().any(|p| *p as usize >= n)) {
            return Err(PackError::Corrupt("a wire hangs from no pole"));
        }
        Ok(Poles { list, wires })
    }

    /// The pole or the wire a ray meets first within `far` feet, and how far
    /// along the ray. Both are thin: a ray `reach` times its distance from one
    /// (a few pixels of the view) is on it.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64, reach: f64) -> Option<(Hung, f64)> {
        let mut best: Option<(Hung, f64)> = None;
        let mut meet = |a: [f64; 3], b: [f64; 3], r: f64, what: &dyn Fn(f64) -> Hung| {
            let (t, away, u) = nearest(o, d, a, b);
            if t >= 0.0 && t <= far && away <= r.max(reach * t) && best.is_none_or(|b| t < b.1) {
                best = Some((what(u), t));
            }
        };
        for (i, p) in self.list.iter().enumerate() {
            let (s, c) = p.turn.sin_cos();
            let at = |along: f64, up: f64| [p.p[0] + c * along, p.p[1] + s * along, (p.p[2] + up) * z_scale];
            let (h, arm) = (p.h as f64, p.h as f64 - ARM_DOWN_FT);
            meet(at(0.0, 0.0), at(0.0, h), POLE_R[0], &|_| Hung::Pole(i));
            meet(at(-ARM_HALF_FT, arm), at(ARM_HALF_FT, arm), 0.3, &|_| Hung::Pole(i));
        }
        for (i, w) in self.wires.iter().enumerate() {
            let n = w.pieces();
            let at = |k: usize| { let p = w.at(k as f64 / n as f64); [p[0], p[1], p[2] * z_scale] };
            for k in 0..n {
                meet(at(k), at(k + 1), 0.1, &|u| Hung::Wire(i, (k as f64 + u) / n as f64));
            }
        }
        best
    }

    /// The wires, as rods: pieces short enough to hang in a curve.
    pub fn wire_rods(&self, origin: [f64; 2]) -> Vec<Rod> {
        let mut out = Vec::new();
        for w in &self.wires {
            let n = w.pieces();
            let ground = |u: f64| { let z = |k: usize| self.list[w.poles[k] as usize].p[2]; z(0) + (z(1) - z(0)) * u };
            let at = |k: usize| { let u = k as f64 / n as f64; let p = w.at(u); ([(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32, p[2] as f32], (p[2] - ground(u)) as f32) };
            out.extend((0..n).map(|k| { let ((a, ua), (b, ub)) = (at(k), at(k + 1)); Rod { a, ra: WIRE_R, b, rb: WIRE_R, up: [ua, ub], kind: LINE } }));
        }
        out
    }

    /// The poles from far, as rods: a trunk and a crossarm each.
    pub fn rods(&self, origin: [f64; 2]) -> Vec<Rod> {
        self.list
            .iter()
            .flat_map(|p| {
                let (s, c) = p.turn.sin_cos();
                let at = |along: f64, out: f64, up: f64| [(p.p[0] - origin[0] + c * along - s * out) as f32, (p.p[1] - origin[1] + s * along + c * out) as f32, (p.p[2] + up) as f32];
                let h = p.h as f64;
                let arm = h - ARM_DOWN_FT;
                [
                    Rod { a: at(0.0, 0.0, -UNDER_FT), ra: POLE_R[0] as f32, b: at(0.0, 0.0, h), rb: POLE_R[1] as f32, up: [-UNDER_FT as f32, h as f32], kind: TRUNK },
                    Rod { a: at(-ARM_HALF_FT, ARM_OUT, arm), ra: 0.19, b: at(ARM_HALF_FT, ARM_OUT, arm), rb: 0.19, up: [arm as f32; 2], kind: ARM },
                ]
            })
            .collect()
    }
}

/// What stands, by blocks of ground: a run of a list each, and the box (feet from the pack's origin) all of the run is in.
/// Thin things are drawn only where they can be made out, and that is the few blocks about the eye.
#[derive(Clone, Debug)]
pub struct Block {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub run: std::ops::Range<u32>,
}

/// Feet along a block's side.
const BLOCK_FT: f32 = 400.0;

/// Put a list in the order of its blocks. `ends` gives the two ends of one of its things.
pub fn blocks<T: Copy>(list: &mut Vec<T>, ends: impl Fn(&T) -> [[f32; 3]; 2]) -> Vec<Block> {
    let of = |t: &T| { let [a, b] = ends(t); (((a[1] + b[1]) * 0.5 / BLOCK_FT).floor() as i32, ((a[0] + b[0]) * 0.5 / BLOCK_FT).floor() as i32) };
    list.sort_by_key(of);
    let mut out: Vec<(Block, (i32, i32))> = Vec::new();
    for (k, t) in list.iter().enumerate() {
        let [a, b] = ends(t);
        let at = of(t);
        if out.last().is_none_or(|l| l.1 != at) {
            out.push((Block { lo: [f32::MAX; 3], hi: [f32::MIN; 3], run: k as u32..k as u32 }, at));
        }
        let l = &mut out.last_mut().expect("just pushed").0;
        l.run.end = k as u32 + 1;
        for i in 0..3 {
            l.lo[i] = l.lo[i].min(a[i]).min(b[i]) - if i < 2 { 0.0 } else { 0.5 };
            l.hi[i] = l.hi[i].max(a[i]).max(b[i]);
        }
    }
    out.into_iter().map(|b| b.0).collect()
}

/// The runs to draw: of the blocks in view (or, for what throws a shadow into it, wherever they are), those with any part
/// where a pixel is no more than `most` feet across. `z` is how much taller than life the view is, `h` its height in pixels.
pub fn runs(list: &[Block], view: &crate::camera::View, z: f32, h: f32, most: f32, anywhere: bool, out: &mut Vec<std::ops::Range<u32>>) {
    use glam::Vec3;
    out.clear();
    let f = view.basis[2].as_vec3();
    let px = 2.0 * view.tan_half as f32 / h;
    for b in list {
        // (a pole's height over its foot is in the box; a little is left for what is as wide as it is drawn)
        let (lo, hi) = (Vec3::new(b.lo[0] - 2.0, b.lo[1] - 2.0, b.lo[2] * z - 1.0), Vec3::new(b.hi[0] + 2.0, b.hi[1] + 2.0, b.hi[2] * z + 1.0));
        let near = if anywhere {
            (lo - view.eye_rel).max(view.eye_rel - hi).max(Vec3::ZERO).length()
        } else {
            if view.culls_aabb(lo, hi) {
                continue;
            }
            // how far along the view its nearest corner is: what a pixel's width goes by
            Vec3::new(if f.x > 0.0 { lo.x } else { hi.x }, if f.y > 0.0 { lo.y } else { hi.y }, if f.z > 0.0 { lo.z } else { hi.z }).dot(f) - view.eye_rel.dot(f)
        };
        if near * px > most {
            continue;
        }
        match out.last_mut() {
            Some(l) if l.end == b.run.start => l.end = b.run.end,
            _ => out.push(b.run.clone()),
        }
    }
}

/// Where a ray from `o` along the unit `d` comes nearest the segment `a`–`b`: how far along the ray, how near, and how much of the segment along.
fn nearest(o: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64, f64) {
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (e, w) = (sub(b, a), sub(o, a));
    let (ee, de, dw, ew) = (dot(e, e), dot(d, e), dot(d, w), dot(e, w));
    let den = ee - de * de;
    let u = if den > 1e-12 { ((ew - de * dw) / den).clamp(0.0, 1.0) } else { 0.0 };
    let q = [a[0] + e[0] * u, a[1] + e[1] * u, a[2] + e[2] * u];
    let t = dot(sub(q, o), d).max(0.0);
    let v = sub([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t], q);
    (t, dot(v, v).sqrt(), u)
}

/// What a rod is made of.
pub const STEEL: f32 = 0.0;
/// A pole's trunk and its crossarm: drawn as rods only from too far to see their shape.
pub const TRUNK: f32 = 1.0;
pub const ARM: f32 = 2.0;
/// A wire between two poles, and its radius: three quarters of an inch across.
pub const LINE: f32 = 3.0;
const WIRE_R: f32 = 0.031;

/// A round thing thin enough to be a line: its two ends (feet from the pack's
/// origin), its radius at each, and how far each end is above the ground.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rod {
    pub a: [f32; 3],
    pub ra: f32,
    pub b: [f32; 3],
    pub rb: f32,
    pub up: [f32; 2],
    pub kind: f32,
}

impl Rod {
    pub fn floats(&self) -> [f32; 11] {
        [self.a[0], self.a[1], self.a[2], self.ra, self.b[0], self.b[1], self.b[2], self.rb, self.up[0], self.up[1], self.kind]
    }
}

fn head(magic: &[u8; 4], n: usize, m: usize, origin: [f64; 2]) -> Vec<u8> {
    let mut out = Vec::with_capacity(28 + n * 17 + m * 12);
    out.extend_from_slice(magic);
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(m as u32).to_le_bytes());
    out.extend_from_slice(&origin[0].to_le_bytes());
    out.extend_from_slice(&origin[1].to_le_bytes());
    out
}

fn read_head(b: &[u8], magic: &[u8; 4]) -> Result<(usize, usize, [f64; 2]), PackError> {
    if b.len() < 28 {
        return Err(PackError::Truncated);
    }
    if &b[..4] != magic {
        return Err(PackError::BadMagic);
    }
    let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    Ok((u(4), u(8), [f64::from_le_bytes(b[12..20].try_into().unwrap()), f64::from_le_bytes(b[20..28].try_into().unwrap())]))
}

// ------------------------------------------------------------- a pole's own shape

/// What a corner of the pole's mesh is made of.
pub const WOOD: f32 = 0.0;
pub const SAWN: f32 = 1.0;
pub const GLAZE: f32 = 2.0;
pub const IRON: f32 = 3.0;

/// A pole seen from near, about its own foot, its crossarm along x, as high as one commonly is (the view lifts what is
/// at its top to where a pole's own is): a tapered
/// trunk, the arm bolted to its side with two flat braces, and an insulator on
/// a pin at four places along it. Corners as `[place, facing, what of]`,
/// three a triangle, each counter-clockwise from outside.
pub fn pole_mesh() -> Vec<[f32; 7]> {
    let mut out: Vec<[f32; 7]> = Vec::new();
    type V = [f64; 3];
    let mut tri = |p: [V; 3], n: [V; 3], what: f32| {
        for k in 0..3 {
            out.push([p[k][0] as f32, p[k][1] as f32, p[k][2] as f32, n[k][0] as f32, n[k][1] as f32, n[k][2] as f32, what]);
        }
    };
    // a shape turned about an upright through (x, y): radii at heights, from the bottom up, closed at the top
    let mut turned = |x: f64, y: f64, prof: &[[f64; 2]], sides: usize, what: f32| {
        let dir = |k: usize| { let a = (k % sides) as f64 / sides as f64 * std::f64::consts::TAU; [a.cos(), a.sin()] };
        let at = |k: usize, p: [f64; 2]| { let d = dir(k); [x + d[0] * p[0], y + d[1] * p[0], p[1]] };
        for w in prof.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            let l = (hi[1] - lo[1]).hypot(lo[0] - hi[0]).max(1e-9);
            let (out, up) = ((hi[1] - lo[1]) / l, (lo[0] - hi[0]) / l);
            for k in 0..sides {
                let n = |k: usize| { let d = dir(k); [d[0] * out, d[1] * out, up] };
                tri([at(k, lo), at(k + 1, lo), at(k + 1, hi)], [n(k), n(k + 1), n(k + 1)], what);
                tri([at(k, lo), at(k + 1, hi), at(k, hi)], [n(k), n(k + 1), n(k)], what);
            }
        }
        let top = prof[prof.len() - 1];
        for k in 1..sides - 1 {
            tri([at(0, top), at(k, top), at(k + 1, top)], [[0.0, 0.0, 1.0]; 3], what);
        }
    };
    turned(0.0, 0.0, &[[POLE_R[0], -UNDER_FT], [POLE_R[1], POLE_FT - 0.12], [POLE_R[1] * 0.8, POLE_FT]], 10, WOOD);
    let arm = POLE_FT - ARM_DOWN_FT;
    let (thick, deep) = (0.15, 0.2);
    for x in [-3.7, -1.7, 1.7, 3.7] {
        let z = arm + deep;
        turned(x, ARM_OUT, &[[0.045, z - 0.02], [0.045, z + 0.22]], 5, IRON);
        turned(x, ARM_OUT, &[[0.05, z + 0.2], [0.2, z + 0.27], [0.12, z + 0.38], [0.17, z + 0.44], [0.09, z + 0.62]], 8, GLAZE);
    }
    // a bar of four sides from one place to another: `side` and `up` are half of what it is across
    let mut bar = |a: V, b: V, side: V, up: V, what: f32| {
        let c = |e: V, s: f64, u: f64| [0, 1, 2].map(|k| e[k] + side[k] * s + up[k] * u);
        let unit = |v: V| { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); v.map(|c| c / l) };
        let neg = |v: V| v.map(|c| -c);
        let along = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
        // (side, up, along) is right-handed for every bar below
        let mut quad = |q: [V; 4], n: V| {
            tri([q[0], q[1], q[2]], [n; 3], what);
            tri([q[0], q[2], q[3]], [n; 3], what);
        };
        quad([c(a, 1.0, -1.0), c(a, 1.0, 1.0), c(b, 1.0, 1.0), c(b, 1.0, -1.0)], unit(side));
        quad([c(a, -1.0, 1.0), c(a, -1.0, -1.0), c(b, -1.0, -1.0), c(b, -1.0, 1.0)], neg(unit(side)));
        quad([c(a, 1.0, 1.0), c(a, -1.0, 1.0), c(b, -1.0, 1.0), c(b, 1.0, 1.0)], unit(up));
        quad([c(a, -1.0, -1.0), c(a, 1.0, -1.0), c(b, 1.0, -1.0), c(b, -1.0, -1.0)], neg(unit(up)));
        quad([c(b, -1.0, -1.0), c(b, 1.0, -1.0), c(b, 1.0, 1.0), c(b, -1.0, 1.0)], along);
        quad([c(a, 1.0, -1.0), c(a, -1.0, -1.0), c(a, -1.0, 1.0), c(a, 1.0, 1.0)], neg(along));
    };
    bar([-ARM_HALF_FT, ARM_OUT, arm], [ARM_HALF_FT, ARM_OUT, arm], [0.0, thick, 0.0], [0.0, 0.0, deep], SAWN);
    for s in [-1.0, 1.0] {
        // a brace from two feet out along the arm down to the trunk, flat to it
        let (a, b): (V, V) = ([s * 0.1, ARM_OUT - 0.12, arm - 1.9], [s * 2.1, ARM_OUT - 0.12, arm - 0.1]);
        let l = (b[0] - a[0]).hypot(b[2] - a[2]);
        let (dx, dz) = ((b[0] - a[0]) / l, (b[2] - a[2]) / l);
        // side = y, up = along x side
        bar(a, b, [0.0, 0.03, 0.0], [-dz * 0.07, 0.0, dx * 0.07], IRON);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_can_be_made_out_is_in_a_run_that_is_drawn() {
        use crate::camera::Camera;
        use glam::DVec3;
        // things all over a square mile, on rolling ground
        let mut list: Vec<[f32; 3]> = (0..4000).map(|k| { let (x, y) = ((k * 7919 % 5280) as f32, (k * 104_729 % 5280) as f32); [x, y, 1350.0 + 40.0 * (x / 900.0).sin()] }).collect();
        let was = list.len();
        let b = blocks(&mut list, |p| [*p, [p[0], p[1], p[2] + 5.0]]);
        assert_eq!(b.iter().map(|b| b.run.len()).sum::<usize>(), was);
        assert!(b.windows(2).all(|w| w[0].run.end == w[1].run.start));
        let mut out = Vec::new();
        for (az, el, range) in [(0.3, 0.15, 300.0), (2.0, 0.5, 900.0), (4.0, 1.5, 2000.0), (5.0, 0.05, 80.0)] {
            let cam = Camera { target: DVec3::new(2600.0, 2500.0, 1360.0 * 1.5), azimuth: az, elevation: el, range, aspect: 1.6, viewport_h: 900.0 };
            let v = cam.view(DVec3::ZERO);
            let (z, most) = (1.5f32, 0.8f32);
            runs(&b, &v, z, 900.0, most, false, &mut out);
            let drawn = |k: u32| out.iter().any(|r| r.contains(&k));
            let mut seen = 0;
            for (k, p) in list.iter().enumerate() {
                let at = glam::Vec4::new(p[0], p[1], p[2] * z, 1.0);
                let depth = (at.truncate() - v.eye_rel).dot(v.basis[2].as_vec3());
                if v.planes.iter().all(|q| q.dot(at) > 0.0) && depth * 2.0 * v.tan_half as f32 / 900.0 < most {
                    seen += 1;
                    assert!(drawn(k as u32), "{k} is in view and not drawn");
                }
            }
            assert!(seen > 0 || range > 1500.0, "{range}");
            assert!((out.iter().map(|r| r.len()).sum::<usize>()) < was, "all of it is drawn from {range} ft");
        }
    }

    use super::*;

    #[test]
    fn a_fence_stands_on_its_ground_and_breaks_where_there_is_none() {
        // 100 ft east then 50 north, over ground that climbs a tenth, with none between x = 40 and x = 60
        let ground = |x: f64, _y: f64| (!(40.5..59.5).contains(&x)).then_some(1000.0 + x * 0.1);
        let mut f = Fences::default();
        f.line(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]], ground);
        // 100 ft is 13 bays (12.5 rounds up) of 7.69 ft, 50 ft is 6
        let bay = 100.0 / 13.0;
        assert_eq!(f.lines.len(), 1);
        assert!((f.lines[0].drawn_ft - 150.0).abs() < 1e-4);
        assert!(f.posts.iter().all(|p| (p.p[2] - ground(p.p[0], p.p[1]).unwrap()).abs() < 1e-9));
        // posts at 0..5 bays (38.5 ft), none at 46.2 and 53.8, then from 61.5 ft on
        let xs: Vec<f64> = f.posts.iter().filter(|p| p.p[1] == 0.0).map(|p| p.p[0]).collect();
        let want: Vec<f64> = (0..=13).map(|k| k as f64 * bay).filter(|x| !(40.5..59.5).contains(x)).collect();
        assert!(xs.len() == want.len() && xs.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-9), "{xs:?}");
        // the wire stops either side of the hole, and both its ends are stout, as the corner and the two ends are
        assert_eq!(f.bays().count(), 5 + 5 + 6);
        assert!((f.lines[0].stood_ft as f64 - (10.0 * bay + 50.0)).abs() < 1e-3);
        let stout: Vec<f64> = f.posts.iter().filter(|p| p.stout).map(|p| p.along).collect();
        assert!(stout.len() == 5 && [0.0, 5.0 * bay, 8.0 * bay, 100.0, 150.0].iter().zip(&stout).all(|(a, b)| (a - b).abs() < 1e-9), "{stout:?}");
        // a second line begins afresh: no wire between the two; a line with no ground stands nowhere
        f.line(&[[0.0, 20.0], [16.0, 20.0]], ground);
        f.line(&[[45.0, 20.0], [55.0, 20.0]], ground);
        assert_eq!((f.lines.len(), f.bays().count()), (3, 18));
        assert_eq!((f.lines[2].end, f.lines[2].stood_ft), (f.lines[1].end, 0.0));
        // a post with nothing either side of it is not a fence
        let mut lone = Fences::default();
        lone.line(&[[0.0, 0.0], [16.0, 0.0]], |x, _| (x > 7.0 && x < 9.0).then_some(5.0));
        assert_eq!((lone.posts.len(), lone.lines.len()), (0, 1));
        // it travels, and what does not add up is refused
        let o = [-5000.0, 300.0];
        let b = f.to_bytes(o);
        let back = Fences::from_bytes(&b).unwrap();
        assert_eq!(back.lines, f.lines);
        assert!(back.posts.iter().zip(&f.posts).all(|(a, b)| (0..3).all(|k| (a.p[k] - b.p[k]).abs() < 1e-3) && (a.along - b.along).abs() < 1e-3 && a.hung == b.hung && a.stout == b.stout));
        assert!(Fences::from_bytes(&b[..b.len() - 1]).is_err() && Fences::from_bytes(b"SBF1").is_err() && Poles::from_bytes(&b).is_err());
        // a post and its rails for the view: each post from under its ground to over the rail, a rail a bay
        let rods = f.rods([0.0, 0.0]);
        assert_eq!(rods.len(), f.posts.len() + 18);
        assert!(rods[..f.posts.len()].iter().zip(&f.posts).all(|(r, p)| (r.a[2] as f64 - (p.p[2] - UNDER_FT)).abs() < 1e-3 && r.b[2] as f64 > p.p[2] + FENCE_FT && r.a[0] == r.b[0]));
        // the wire's mesh runs on from bay to bay
        let w = f.wire([0.0, 0.0]);
        assert_eq!(w.len(), 18);
        assert!(w[..5].windows(2).all(|p| { let d = (p[0][3] + p[0][7] - p[1][3]) as f64 / MESH_FT; (d - d.round()).abs() < 1e-3 }));
    }

    #[test]
    fn a_ray_meets_the_fence_in_front_and_says_which() {
        let mut f = Fences::default();
        f.line(&[[0.0, 0.0], [0.0, 40.0]], |_, _| Some(100.0));
        f.line(&[[30.0, 0.0], [30.0, 40.0]], |_, _| Some(100.0));
        let east = f.pick([-50.0, 11.0, 102.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(east.line, 0);
        assert!((east.at - 50.0).abs() < 1e-9 && (east.p[1] - 11.0).abs() < 1e-9 && east.p[2] == 100.0);
        assert_eq!(f.pick([20.0, 11.0, 102.0], [1.0, 0.0, 0.0], 1.0, 1e4).map(|m| m.line), Some(1));
        // over it, under it, past its end, too far, along it
        for (o, d, far) in [([-50.0, 11.0, 104.6], [1.0, 0.0, 0.0], 1e4), ([-50.0, 11.0, 99.9], [1.0, 0.0, 0.0], 1e4), ([-50.0, 41.0, 102.0], [1.0, 0.0, 0.0], 1e4), ([-50.0, 11.0, 102.0], [1.0, 0.0, 0.0], 49.0), ([0.0, -5.0, 102.0], [0.0, 1.0, 0.0], 1e4)] {
            assert_eq!(f.pick(o, d, 1.0, far), None, "{o:?}");
        }
        assert!(f.pick([-50.0, 11.0, 204.0], [1.0, 0.0, 0.0], 2.0, 1e4).is_some());
    }

    #[test]
    fn a_poles_crossarm_is_square_to_the_nearest_other() {
        let at = [[0.0, 0.0], [100.0, 0.0], [100.0, 300.0], [900.0, 900.0]];
        let mut p = Poles::stand(&at, |x, _| (x < 500.0).then_some(50.0 + x * 0.01));
        // the trees that are poles: the nearest of a pole's height; not a shrub beside it, nor an oak four feet off
        let trees = [([0.5, 0.0], 8.0, 2.0, 1, 0), ([2.0, 0.0], 33.0, 5.0, 2, 0), ([1.0, 0.0], 36.0, 12.0, 3, 0), ([100.0, 4.0], 40.0, 12.0, 4, 0), ([100.0, 296.0], 31.0, 3.0, 5, 1)];
        assert_eq!(p.known(trees.into_iter()), [3, 0, 5]);
        // and each is as high as that says; one it says nothing of as high as they commonly are
        assert_eq!(p.list.iter().map(|p| (p.h, p.from)).collect::<Vec<_>>(), [(36.0, FROM_SITE_LIDAR), (POLE_FT as f32, FROM_NONE), (31.0, FROM_USGS_LIDAR)]);
        assert_eq!(p.list.len(), 3);
        // the first looks along x, so its arm is along y; the third's nearest is the second, along y
        let arm = |k: usize| [p.list[k].turn.cos().abs(), p.list[k].turn.sin().abs()];
        assert!(arm(0)[0] < 1e-9 && arm(1)[0] < 1e-9 && arm(2)[1] < 1e-9);
        // a wire from the first to the second, 10 ft lower in the middle than the straight way
        p.wires.push(Wire { a: [0.0, 1.0, 84.0], b: [100.0, 1.0, 82.0], down: 10.0, poles: [0, 1], seen: 1.0, rms: 0.2, band: 6.0 });
        let back = Poles::from_bytes(&p.to_bytes([-7.0, 3.0])).unwrap();
        assert!(back.list.iter().zip(&p.list).all(|(a, b)| (0..3).all(|k| (a.p[k] - b.p[k]).abs() < 1e-3) && (a.turn - b.turn).abs() < 1e-6 && a.h == b.h && a.from == b.from));
        assert!(back.wires.len() == 1 && back.wires[0].poles == [0, 1] && back.wires[0].down == 10.0 && (0..3).all(|k| (back.wires[0].b[k] - p.wires[0].b[k]).abs() < 1e-3));
        assert!(Poles::from_bytes(&p.to_bytes([0.0, 0.0])[..60]).is_err());
        // its rods stand on its ground and are as tall as a pole
        let r = p.rods([0.0, 0.0]);
        assert!(r.len() == 6 && (r[0].b[2] as f64 - 86.0).abs() < 1e-4 && r[0].a[2] < 50.0);
        let w = p.wire_rods([0.0, 0.0]);
        assert!(w.len() == 10 && w.windows(2).all(|p| p[0].b == p[1].a) && (w[5].a[2] - 73.0).abs() < 1e-3 && (w[5].up[0] - 22.5).abs() < 1e-3);
        // pointed at: the trunk, the arm, and a few pixels beside it from far
        let q = |o: [f64; 3], d: [f64; 3], reach: f64| p.pick(o, d, 1.0, 1e4, reach).map(|h| h.0);
        assert_eq!(q([-40.0, 0.1, 60.0], [1.0, 0.0, 0.0], 0.0), Some(Hung::Pole(0)));
        assert_eq!(q([-40.0, 3.0, 86.0 - ARM_DOWN_FT], [1.0, 0.0, 0.0], 0.0), Some(Hung::Pole(0)));
        assert_eq!(q([-40.0, 3.0, 60.0], [1.0, 0.0, 0.0], 0.0), None);
        assert_eq!(q([-400.0, 3.0, 60.0], [1.0, 0.0, 0.0], 0.01), Some(Hung::Pole(0)));
        assert!(matches!(q([50.0, -40.0, 73.0], [0.0, 1.0, 0.0], 0.0), Some(Hung::Wire(0, w)) if (w - 0.5).abs() < 1e-6));
        assert_eq!(q([50.0, -40.0, 83.0], [0.0, 1.0, 0.0], 0.0), None);
        assert_eq!(p.pick([-40.0, 0.0, 60.0], [1.0, 0.0, 0.0], 1.0, 30.0, 0.0), None);
    }

    #[test]
    fn every_face_of_a_pole_looks_out() {
        let m = pole_mesh();
        assert!(m.len() % 3 == 0 && m.len() < 1500, "{} corners", m.len());
        let mut holds = 0.0;
        for t in m.chunks_exact(3) {
            let p = |k: usize| [t[k][0] as f64, t[k][1] as f64, t[k][2] as f64];
            let (a, b, c) = (p(0), p(1), p(2));
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            for k in 0..3 {
                assert!(n[0] * t[k][3] as f64 + n[1] * t[k][4] as f64 + n[2] * t[k][5] as f64 > 0.0, "{t:?}");
            }
            holds += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0;
        }
        // a cone of ten sides, an arm and what is on it (the turned shapes are open underneath)
        assert!(holds > 15.0 && holds < 30.0, "{holds}");
        let (lo, hi) = m.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v[2]), a.1.max(v[2])));
        assert!((lo + UNDER_FT as f32).abs() < 1e-6 && (hi as f64 - POLE_FT).abs() < 1e-6);
        assert!(m.iter().all(|v| v[0].abs() <= ARM_HALF_FT as f32 + 1e-4));
    }
}
