//! What ground of each kind is made of, close to: pictures that tile, worked
//! out here from numbers (no photograph and nobody's texture), for the ground
//! to wear where the eye is nearer than the survey's camera was.
//!
//! They are SHAPES, not colours. A picture says which way each speck of ground
//! leans and how light it is against the ground round it, about a half; the
//! colour is the photograph's own, and the light falls on the lean from where
//! the sun is. Averaged over a pixel of the photograph each of them comes to
//! nothing at all, so the ground is no lighter, darker or other in colour for
//! it — and none of it says anything about THIS ground but its kind, which is
//! the land cover's.
//!
//! Two sizes of thing: what is a few inches across (`FINE_FT` to a tile) and
//! what is a foot or a few (`BROAD_FT`). Smaller copies of each are averages of
//! it, so what is finer than a pixel of the view is not drawn: it cannot glitter.

/// Pixels along a side of a picture, and the feet one covers.
pub const SIDE: usize = 512;
pub const FINE_FT: f64 = 4.0;
pub const BROAD_FT: f64 = 26.0;
/// The pictures, in their order in the array (`fabric.wgsl` has the same).
pub const NAMES: [&str; 7] = ["grass", "soil", "stones", "asphalt", "litter", "tussocks", "ground"];

/// How many copies there are of each, itself among them.
pub const SIZES: usize = SIDE.trailing_zeros() as usize + 1;

/// `picture`, one copy after another in one piece: as it is handed from where it is made to where it is drawn.
pub fn bytes(which: usize) -> Vec<u8> {
    picture(which).into_iter().flat_map(|p| p.1).collect()
}

/// A picture and each smaller copy of it, largest first: four bytes a pixel — the way it leans east and north (128 is
/// level, 1 in 1 at either end), how high it is (0 to 255, its own range), how light it is (128 is the mean).
pub fn picture(which: usize) -> Vec<(usize, Vec<u8>)> {
    let mut f = Field::new(which as u32 * 7919 + 17);
    match which {
        0 => f.grass(),
        1 => f.soil(),
        2 => f.stones(),
        3 => f.asphalt(),
        4 => f.litter(),
        5 => f.tussocks(),
        _ => f.ground(),
    }
    f.finish()
}

const N: usize = SIDE;

/// A piece of ground that meets itself at its edges: how high each pixel of it is (in pixels) and how light.
struct Field {
    h: Vec<f32>,
    t: Vec<f32>,
    seed: u32,
}

impl Field {
    fn new(seed: u32) -> Field {
        Field { h: vec![0.0; N * N], t: vec![0.5; N * N], seed }
    }
    fn dice(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let w = ((self.seed >> ((self.seed >> 28) + 4)) ^ self.seed).wrapping_mul(277_803_737);
        ((w >> 22) ^ w) as f32 / u32::MAX as f32
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.dice()
    }

    /// Noise of `cells` lumps to the tile, -1 to 1, that tiles; added with `by` to what `f` says.
    fn lumps(&mut self, cells: usize, mut f: impl FnMut(&mut f32, &mut f32, f32)) {
        let g: Vec<[f32; 2]> = (0..cells * cells).map(|_| { let a = self.dice() * std::f32::consts::TAU; [a.cos(), a.sin()] }).collect();
        let step = cells as f32 / N as f32;
        for y in 0..N {
            let v = y as f32 * step;
            let (j, fy) = (v as usize, v.fract());
            let wy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
            for x in 0..N {
                let u = x as f32 * step;
                let (i, fx) = (u as usize, u.fract());
                let wx = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
                let at = |di: usize, dj: usize| {
                    let q = g[((j + dj) % cells) * cells + (i + di) % cells];
                    q[0] * (fx - di as f32) + q[1] * (fy - dj as f32)
                };
                let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
                let n = (a + (b - a) * wx) + ((c + (d - c) * wx) - (a + (b - a) * wx)) * wy;
                let k = y * N + x;
                f(&mut self.h[k], &mut self.t[k], n * 1.5);
            }
        }
    }
    /// Lumps on lumps: from `cells` to the tile up, each size half as wide and `keep` as high as the last.
    fn rough(&mut self, cells: usize, sizes: usize, high: f32, keep: f32, tone: f32) {
        let mut a = 1.0;
        for k in 0..sizes {
            self.lumps(cells << k, |h, t, n| {
                *h += n * high * a;
                *t += n * tone * a;
            });
            a *= keep;
        }
    }

    /// Every pixel within `r` of a place, on this tile and over its edges: `f(dx, dy, height, tone)`.
    fn about(&mut self, x: f32, y: f32, r: f32, mut f: impl FnMut(f32, f32, &mut f32, &mut f32)) {
        for j in (y - r).floor() as i32..=(y + r).ceil() as i32 {
            for i in (x - r).floor() as i32..=(x + r).ceil() as i32 {
                let k = j.rem_euclid(N as i32) as usize * N + i.rem_euclid(N as i32) as usize;
                f(i as f32 - x, j as f32 - y, &mut self.h[k], &mut self.t[k]);
            }
        }
    }

    /// A stone `r` pixels across the middle to its edge: not round, flat-topped or tilted, sunk by `sunk` of its height
    /// in what was there. It is seen where it stands higher than that.
    fn stone(&mut self, x: f32, y: f32, r: f32, tall: f32, sunk: f32, tone: f32) {
        let base = self.h[(y as usize % N) * N + x as usize % N] - sunk * tall;
        self.stone_at(x, y, r, base, tall, tone);
    }
    /// The same, standing on a level of its own.
    fn stone_at(&mut self, x: f32, y: f32, r: f32, base: f32, tall: f32, tone: f32) {
        let (a1, a2, a3) = (self.dice() * 6.283, self.dice() * 6.283, self.dice() * 6.283);
        let (e1, e2, e3) = (self.between(0.08, 0.28), self.between(0.04, 0.14), self.between(0.02, 0.08));
        // (how far out its edge is, each way round, in 64 steps)
        let rim: [f32; 65] = std::array::from_fn(|k| {
            let a = k as f32 / 64.0 * std::f32::consts::TAU;
            r * (1.0 + e1 * (2.0 * a + a1).cos() + e2 * (3.0 * a + a2).cos() + e3 * (5.0 * a + a3).cos())
        });
        let (tx, ty) = (self.between(-0.45, 0.45), self.between(-0.45, 0.45));
        let flat = self.between(2.2, 5.0);
        self.about(x, y, r * 1.35, |dx, dy, h, t| {
            let lean = 1.0 + (tx * dx + ty * dy) / r;
            if base + tall * lean <= *h {
                return;
            }
            let u = (dy.atan2(dx) / std::f32::consts::TAU + 1.0).fract() * 64.0;
            let k = u as usize;
            let d = (dx * dx + dy * dy).sqrt() / (rim[k] + (rim[k + 1] - rim[k]) * (u - k as f32));
            if d >= 1.0 {
                return;
            }
            let z = base + tall * (1.0 - d.powf(flat)).powf(0.6) * lean;
            if z > *h {
                *h = z;
                *t = tone;
            }
        });
    }

    /// A blade or a twig from a place, `len` pixels along `a` and bending by `bend` over its length, `w` to either side.
    #[allow(clippy::too_many_arguments)]
    fn blade(&mut self, x: f32, y: f32, a: f32, len: f32, bend: f32, w: f32, z0: f32, arch: f32, tone: f32) {
        let steps = (len / (w * 0.7).max(1.0)).ceil() as usize;
        let (mut px, mut py) = (x, y);
        for s in 0..=steps {
            let u = s as f32 / steps as f32;
            let dir = a + bend * u;
            let wide = (w * (1.0 - 0.7 * u * u)).max(0.6);
            let z = z0 + arch * (u * (1.6 - u) * 1.4);
            let light = tone * (0.72 + 0.42 * u);
            self.about(px, py, wide + 0.5, |dx, dy, h, t| {
                let d = (dx * dx + dy * dy).sqrt() / wide;
                if d < 1.0 {
                    let top = z + wide * 0.8 * (1.0 - d * d);
                    if top > *h {
                        *h = top;
                        *t = light;
                    }
                }
            });
            px += dir.cos() * len / steps as f32;
            py += dir.sin() * len / steps as f32;
        }
    }

    // ---- the kinds of ground --------------------------------------------

    /// Grass that has been rained on and walked over: blades lying every way, a patch of them more one way than another.
    fn grass(&mut self) {
        self.rough(5, 5, 5.0, 0.55, 0.05);
        for t in &mut self.t {
            *t -= 0.22;
        }
        let lay: Vec<f32> = (0..36).map(|_| self.dice() * 6.283).collect();
        for k in 0..6200 {
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let own = lay[(y as usize * 6 / N) * 6 + x as usize * 6 / N];
            let a = own + self.between(-1.5, 1.5) * (0.4 + self.dice());
            let u = k as f32 / 6200.0;
            let (len, bend, w) = (self.between(22.0, 78.0), self.between(-1.3, 1.3), self.between(0.9, 1.9));
            let (z, arch, tone) = (u * 10.0 + self.between(-3.0, 3.0), self.between(0.0, 6.0), 0.34 + 0.20 * u + self.between(-0.12, 0.20));
            self.blade(x, y, a, len, bend, w, z, arch, tone);
        }
    }

    /// Bare earth: crumbs on lumps, a few pebbles in it.
    fn soil(&mut self) {
        self.rough(4, 7, 9.0, 0.56, 0.05);
        for k in 0..5200 {
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let r = 1.2 + 5.0 * self.dice().powi(3) + if k % 60 == 0 { 5.0 } else { 0.0 };
            let (sunk, tone) = (self.between(0.35, 0.8), self.between(0.40, 0.62));
            self.stone(x, y, r, r * 0.9, sunk, tone);
        }
    }

    /// Broken rock: every size from the largest a man would kick to grit, the large ones first and the small on and between them.
    fn stones(&mut self) {
        self.rough(4, 7, 8.0, 0.55, 0.04);
        // (each stands on the ground as it was, not on the stone that got there first: a small one is seen between the large, not on them)
        let bed = self.h.clone();
        let n = 4600;
        for k in 0..n {
            let u = k as f32 / n as f32;
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let r = (24.0 * (1.0 - u).powi(14) + 7.5 * (1.0 - u).powi(2) + 1.4) * self.between(0.7, 1.2);
            let (tall, tone) = (r * self.between(0.55, 1.0), self.between(0.30, 0.72));
            let up = bed[(y as usize % N) * N + x as usize % N] + self.between(-0.45, 0.15) * tall;
            self.stone_at(x, y, r, up, tall, tone);
        }
        // (broken faces, not river stones)
        self.lumps(64, |h, _, n| *h += n * 1.1);
        self.lumps(170, |h, t, n| { *h += n * 0.5; *t += n * 0.05; });
    }

    /// Asphalt: stones a quarter of an inch to half an inch, set level in black, worn to one height.
    fn asphalt(&mut self) {
        self.rough(6, 4, 2.0, 0.6, 0.03);
        for t in &mut self.t {
            *t -= 0.10;
        }
        let bed = self.h.clone();
        for _ in 0..15000 {
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let r = self.between(1.4, 4.4);
            let tone = if self.dice() < 0.14 { self.between(0.62, 0.86) } else { self.between(0.36, 0.60) };
            let up = bed[(y as usize % N) * N + x as usize % N] - self.between(0.3, 0.9);
            self.stone_at(x, y, r, up, 1.7, tone);
        }
    }

    /// What lies under trees: leaves, duff and twigs.
    fn litter(&mut self) {
        self.rough(5, 6, 7.0, 0.55, 0.05);
        for t in &mut self.t {
            *t -= 0.12;
        }
        for k in 0..2600 {
            let (x, y, a) = (self.dice() * N as f32, self.dice() * N as f32, self.dice() * 6.283);
            let u = k as f32 / 2600.0;
            let (long, wide) = (self.between(6.0, 17.0), self.between(0.35, 0.60));
            let (tone, z, tip) = (self.between(0.34, 0.68), u * 9.0 + self.between(-2.0, 2.0), self.between(-0.35, 0.35));
            let (c, s) = (a.cos(), a.sin());
            self.about(x, y, long, |dx, dy, h, t| {
                let (p, q) = ((dx * c + dy * s) / long, (-dx * s + dy * c) / (long * wide));
                // pointed at both ends, folded along its middle
                let edge = q.abs() / (1.0 - p * p).max(1e-3);
                if p.abs() < 1.0 && edge < 1.0 {
                    let top = z + 2.2 * q.abs() + tip * p * long * 0.5;
                    if top > *h {
                        *h = top;
                        *t = tone * (0.92 + 0.10 * (1.0 - edge));
                    }
                }
            });
        }
        for _ in 0..150 {
            let (x, y, a) = (self.dice() * N as f32, self.dice() * N as f32, self.dice() * 6.283);
            let (len, bend, w, tone) = (self.between(40.0, 150.0), self.between(-0.7, 0.7), self.between(0.9, 2.4), self.between(0.36, 0.66));
            self.blade(x, y, a, len, bend, w, 8.0, 3.0, tone);
        }
    }

    /// A field of grass a few yards across: clumps, and the thin places between them.
    fn tussocks(&mut self) {
        self.rough(5, 6, 9.0, 0.60, 0.07);
        for _ in 0..1500 {
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let r = 3.5 + 20.0 * self.dice().powi(2);
            let (tall, lean) = (r * self.between(0.18, 0.42), [self.between(-0.5, 0.5), self.between(-0.5, 0.5)]);
            let own = self.between(0.0, 0.13);
            self.about(x, y, r, |dx, dy, h, t| {
                let d = ((dx - lean[0] * r * 0.4).powi(2) + (dy - lean[1] * r * 0.4).powi(2)).sqrt() / (r * 0.8);
                if d < 1.0 {
                    let up = (1.0 - d * d).powi(2);
                    *h += tall * up;
                    *t += own * up - 0.03 * (1.0 - up);
                }
            });
        }
        // the blades of it, as fine as this picture goes
        self.lumps(128, |h, t, n| { *h += n * 0.9; *t += n * 0.07; });
    }

    /// Bare ground a few yards across: humps, wash, and rocks lying about on it.
    fn ground(&mut self) {
        self.rough(3, 8, 20.0, 0.52, 0.06);
        for _ in 0..1500 {
            let (x, y) = (self.dice() * N as f32, self.dice() * N as f32);
            let r = 1.2 + 8.5 * self.dice().powi(5);
            let (sunk, tone) = (self.between(0.35, 0.75), self.between(0.36, 0.66));
            self.stone(x, y, r, r * 0.8, sunk, tone);
        }
    }

    /// The picture and its smaller copies.
    fn finish(mut self) -> Vec<(usize, Vec<u8>)> {
        // what lies lower than the ground round it has less of the sky: darker, by how deep it lies
        let round = blurred(&self.h, 6);
        let deep: Vec<f32> = self.h.iter().zip(&round).map(|(h, r)| h - r).collect();
        let spread = (deep.iter().map(|v| v * v).sum::<f32>() / deep.len() as f32).sqrt().max(1e-3);
        for (t, d) in self.t.iter_mut().zip(&deep) {
            *t += 0.075 * (d / spread).clamp(-2.2, 1.2);
        }
        // about a half, all over the tile and not only on the whole: a patch of it that was darker than another would be seen to repeat
        let wide = blurred(&self.t, 70);
        for (t, w) in self.t.iter_mut().zip(&wide) {
            *t += 0.5 - w;
        }
        let mean = self.t.iter().sum::<f32>() / self.t.len() as f32;
        let (lo, hi) = self.h.iter().fold((f32::MAX, f32::MIN), |m, h| (m.0.min(*h), m.1.max(*h)));
        let mut px: Vec<[f32; 4]> = (0..N * N)
            .map(|k| {
                let (x, y) = (k % N, k / N);
                let at = |i: usize, j: usize| self.h[(j % N) * N + i % N];
                let (dx, dy) = ((at(x + 1, y) - at(x + N - 1, y)) * 0.5, (at(x, y + 1) - at(x, y + N - 1)) * 0.5);
                // (as steep as 1 in 1 and no steeper, let up to by degrees)
                let l = 1.0 / (1.0 + dx * dx + dy * dy).sqrt();
                [0.5 + 0.5 * dx * l, 0.5 + 0.5 * dy * l, (self.h[k] - lo) / (hi - lo).max(1e-3), self.t[k] - mean + 0.5]
            })
            .collect();
        // (let up to unevenly, the leans no longer come to nothing: they are made to again)
        for c in [0, 1] {
            let m = px.iter().map(|p| p[c]).sum::<f32>() / px.len() as f32;
            px.iter_mut().for_each(|p| p[c] += 0.5 - m);
        }
        let mut out = Vec::new();
        let mut side = N;
        loop {
            // (0.5 is 127.5: a byte cannot say it, and 128 all over would be a lean. Half the pixels take the one below)
            out.push((side, px.iter().enumerate().flat_map(|(k, p)| p.map(|v| (v * 255.0 + if (k ^ (k / side)) & 1 == 0 { 0.25 } else { 0.75 }).clamp(0.0, 255.0) as u8)).collect()));
            if side == 1 {
                return out;
            }
            let half = side / 2;
            px = (0..half * half)
                .map(|k| {
                    let (x, y) = (k % half * 2, k / half * 2);
                    let q = [px[y * side + x], px[y * side + x + 1], px[(y + 1) * side + x], px[(y + 1) * side + x + 1]];
                    [0, 1, 2, 3].map(|c| (q[0][c] + q[1][c] + q[2][c] + q[3][c]) * 0.25)
                })
                .collect();
            side = half;
        }
    }
}

/// The mean of the square of pixels `r` either way about each, on a tile that meets itself.
fn blurred(v: &[f32], r: usize) -> Vec<f32> {
    let w = 1.0 / (2 * r + 1) as f32;
    let run = |get: &dyn Fn(usize) -> f32, put: &mut dyn FnMut(usize, f32)| {
        let mut s: f32 = (0..=2 * r).map(|k| get((k + N - r) % N)).sum();
        for k in 0..N {
            put(k, s * w);
            s += get((k + r + 1) % N) - get((k + N - r) % N);
        }
    };
    let mut a = vec![0.0; N * N];
    for y in 0..N {
        run(&|k| v[y * N + k], &mut |k, s| a[y * N + k] = s);
    }
    let mut b = vec![0.0; N * N];
    for x in 0..N {
        run(&|k| a[k * N + x], &mut |k, s| b[k * N + x] = s);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_nothing_on_the_whole_and_has_no_edge() {
        for which in 0..NAMES.len() {
            let p = picture(which);
            assert_eq!(p.len(), 10);
            assert!(p.iter().all(|(s, b)| b.len() == s * s * 4));
            let big = &p[0].1;
            let mean = |c: usize| big.iter().skip(c).step_by(4).map(|v| *v as f64).sum::<f64>() / (SIDE * SIDE) as f64;
            for c in [0, 1, 3] {
                assert!((mean(c) - 127.5).abs() < 0.6, "{}: channel {c} is {} on the mean", NAMES[which], mean(c));
            }
            // it is not flat, and it is not noise from black to white
            let sd = |c: usize| (big.iter().skip(c).step_by(4).map(|v| (*v as f64 - 127.5).powi(2)).sum::<f64>() / (SIDE * SIDE) as f64).sqrt();
            assert!(sd(3) > 8.0 && sd(3) < 45.0, "{}: tone {}", NAMES[which], sd(3));
            assert!(sd(0) > 10.0 && (sd(0) / sd(1) - 1.0).abs() < 0.35, "{}: leans {} {}", NAMES[which], sd(0), sd(1));
            // the step over the tile's edge is like a step anywhere in it
            let at = |x: usize, y: usize| big[(y * SIDE + x) * 4 + 3] as f64;
            let step = |x: usize| (0..SIDE).map(|y| (at(x, y) - at((x + 1) % SIDE, y)).abs()).sum::<f64>() / SIDE as f64;
            let within = (0..SIDE - 1).map(step).sum::<f64>() / (SIDE - 1) as f64;
            assert!(step(SIDE - 1) < within * 1.6 + 1.0, "{}: {} over the edge, {within} within", NAMES[which], step(SIDE - 1));
            // made smaller it comes to nothing by degrees
            let rest = |k: usize| p[k].1.iter().skip(3).step_by(4).map(|v| (*v as f64 - 127.5).abs()).fold(0.0, f64::max);
            assert!(rest(9) < 1.1 && rest(7) < 16.0, "{}: {} {}", NAMES[which], rest(7), rest(9));
        }
    }
}
