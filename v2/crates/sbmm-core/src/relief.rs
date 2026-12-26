//! What the ground does to light: which of it a hill's shadow falls on, and how
//! much of the sky each place sees.
//!
//! Both are read off one grid of the whole survey (`Ground::relief`), so a hill
//! outside the view shades what is in it, and both are found by one SWEEP: the
//! grid is walked away from the sun a line at a time, each node taking from the
//! line before it how high the shadow stands there, less what the sun's slope
//! takes off it in a step. A node costs two reads whatever the shadow's length,
//! so the whole site's shadows cost milliseconds and are cast again on every
//! step of the sun being moved.

use crate::pack::TILE;
use crate::terrain::Ground;

/// Heights on a square lattice, feet, south-west first; NaN where there is no ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Relief {
    /// World feet of node 0, 0.
    pub origin: [f64; 2],
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub z: Vec<f32>,
}

/// What water mirrors is held as feet over this, so that a half float has it to a quarter of a foot; and what a place
/// with no ground is given.
pub const MIRROR_ZERO: f32 = 1700.0;
pub const MIRROR_NONE: f32 = -20_000.0;

impl Relief {
    /// What water mirrors: at each node the ground, and the top of what stands there — a crown is a dome over its
    /// tree's radius — both as feet over `MIRROR_ZERO`.
    pub fn mirror(&self, trees: &[crate::trees::Tree]) -> Vec<[f32; 2]> {
        let mut out: Vec<[f32; 2]> = self.z.iter().map(|z| if z.is_nan() { [MIRROR_NONE; 2] } else { [z - MIRROR_ZERO; 2] }).collect();
        for t in trees {
            let (i, j) = ((t.x - self.origin[0]) / self.cell, (t.y - self.origin[1]) / self.cell);
            // (a crown narrower than a cell still stands in the one it is in)
            let r = (t.r as f64 / self.cell).max(0.71);
            for y in (j - r).ceil().max(0.0) as usize..=((j + r).floor().max(0.0) as usize).min(self.h - 1) {
                for x in (i - r).ceil().max(0.0) as usize..=((i + r).floor().max(0.0) as usize).min(self.w - 1) {
                    let d = ((x as f64 - i).powi(2) + (y as f64 - j).powi(2)).sqrt() / r;
                    let m = &mut out[y * self.w + x];
                    if d < 1.0 && m[0] > MIRROR_NONE {
                        m[1] = m[1].max(m[0] + t.h * (1.0 - 0.45 * (d * d) as f32));
                    }
                }
            }
        }
        out
    }
}

/// Far under any ground: what a place no shadow reaches is given.
const NONE: f32 = -1.0e6;

impl Ground {
    /// The whole ground at level `z`, once every tile of that level is resident.
    pub fn relief(&self, z: i32) -> Option<Relief> {
        let ids: Vec<_> = self.index.tiles_at(z).collect();
        if ids.is_empty() || ids.iter().any(|&id| !self.is_resident(id)) {
            return None;
        }
        let (x0, y0) = (ids.iter().map(|t| t.x).min()?, ids.iter().map(|t| t.y).min()?);
        let (x1, y1) = (ids.iter().map(|t| t.x).max()?, ids.iter().map(|t| t.y).max()?);
        let (w, h) = (((x1 - x0 + 1) * TILE + 1) as usize, ((y1 - y0 + 1) * TILE + 1) as usize);
        let n = crate::pack::NODES as usize;
        let mut out = vec![f32::NAN; w * h];
        for id in ids {
            let data = self.nodes(id)?;
            let (bx, by) = (((id.x - x0) * TILE) as usize, ((id.y - y0) * TILE) as usize);
            for j in 0..n {
                for i in 0..n {
                    let v = data[j * n + i];
                    if v != 0 {
                        out[(by + j) * w + bx + i] = self.index.decode(v);
                    }
                }
            }
        }
        let cell = 2.0f64.powi(z);
        Some(Relief { origin: [self.index.origin[0] + (x0 * TILE) as f64 * cell, self.index.origin[1] + (y0 * TILE) as f64 * cell], cell, w, h, z: out })
    }
}

impl Relief {
    /// How high the shadow of the ground stands over each node, feet: above
    /// zero the node is in it, that deep; below, the light clears the node by
    /// that much of what stood in its way one step before. `sun` points towards the sun.
    pub fn shade(&self, sun: [f32; 3]) -> Vec<f32> {
        let mut top = vec![NONE; self.z.len()];
        self.sweep(sun, &mut top);
        for (t, z) in top.iter_mut().zip(&self.z) {
            *t = if z.is_nan() { -200.0 } else { (*t - z).clamp(-200.0, 2000.0) };
        }
        top
    }

    /// The elevation of the shadow's top at each node (`NONE`: none).
    fn sweep(&self, sun: [f32; 3], top: &mut [f32]) {
        let flat = sun[0].hypot(sun[1]);
        if flat < 1e-4 {
            top.fill(NONE);
            return;
        }
        // the axis the light crosses faster is walked a node at a time, so what a node takes from is
        // always on the line before it, between two nodes of it
        let (dx, dy) = (-sun[0] / flat, -sun[1] / flat);
        let along_x = dx.abs() >= dy.abs();
        let (w, h) = (self.w, self.h);
        let (lines, len, major, minor) = if along_x { (w, h, dx, dy) } else { (h, w, dy, dx) };
        let slide = minor / major.abs(); // nodes across for one line on
        let drop = sun[2] / flat * self.cell as f32 / major.abs(); // what the light comes down in that step
        let at = |line: usize, k: usize| if along_x { k * w + line } else { line * w + k };
        let blocks = |v: f32| if v.is_nan() { NONE } else { v };
        for n in 0..lines {
            let line = if major > 0.0 { n } else { lines - 1 - n };
            let before = if n == 0 { None } else { Some(if major > 0.0 { line - 1 } else { line + 1 }) };
            for k in 0..len {
                let here = at(line, k);
                let Some(b) = before else {
                    top[here] = NONE;
                    continue;
                };
                let from = k as f32 - slide;
                let lo = from.floor();
                let f = from - lo;
                let one = |i: f32| {
                    if i < 0.0 || i >= len as f32 {
                        return NONE;
                    }
                    let j = at(b, i as usize);
                    blocks(self.z[j]).max(top[j])
                };
                let (a, c) = (one(lo), if f > 1e-4 { one(lo + 1.0) } else { NONE });
                // (a neighbour with nothing on it says nothing: it does not pull the other down)
                let v = if f <= 1e-4 || c <= NONE * 0.5 {
                    a
                } else if a <= NONE * 0.5 {
                    c
                } else {
                    a + (c - a) * f
                };
                top[here] = if v <= NONE * 0.5 { NONE } else { v - drop };
            }
        }
    }

    /// How much of the sky each node sees, 0 to 1: the light of an even sky,
    /// from eight sides and four heights of it, each as much of what level
    /// ground takes in. An open field is 1; the foot of a cut is about half.
    pub fn openness(&self) -> Vec<f32> {
        let mut sum = vec![0.0f32; self.z.len()];
        let mut top = vec![NONE; self.z.len()];
        // equal shares of what a level surface takes from the sky: sin squared of 1/8, 3/8, 5/8, 7/8
        for sin2 in [0.125f32, 0.375, 0.625, 0.875] {
            let (s, c) = (sin2.sqrt(), (1.0 - sin2).sqrt());
            for k in 0..8 {
                let a = (k as f32 + 0.5) * std::f32::consts::FRAC_PI_4;
                self.sweep([a.sin() * c, a.cos() * c, s], &mut top);
                for i in 0..sum.len() {
                    let deep = top[i] - self.z[i];
                    // a shadow a couple of feet deep is one; the lidar's own roughness is not
                    let t = (deep / 3.0).clamp(0.0, 1.0);
                    sum[i] += if self.z[i].is_nan() { 1.0 } else { 1.0 - t * t * (3.0 - 2.0 * t) };
                }
            }
        }
        sum.iter().map(|v| v / 32.0).collect()
    }

    /// `values` of this lattice, read at the nodes of another (between nodes evenly; the nearest edge beyond it).
    pub fn onto(&self, values: &[f32], to: &Relief) -> Vec<f32> {
        let mut out = Vec::with_capacity(to.w * to.h);
        for j in 0..to.h {
            let y = ((to.origin[1] + j as f64 * to.cell - self.origin[1]) / self.cell).clamp(0.0, (self.h - 1) as f64);
            let (j0, fy) = (y.floor() as usize, y.fract() as f32);
            let j1 = (j0 + 1).min(self.h - 1);
            for i in 0..to.w {
                let x = ((to.origin[0] + i as f64 * to.cell - self.origin[0]) / self.cell).clamp(0.0, (self.w - 1) as f64);
                let (i0, fx) = (x.floor() as usize, x.fract() as f32);
                let i1 = (i0 + 1).min(self.w - 1);
                let v = |i: usize, j: usize| values[j * self.w + i];
                let a = v(i0, j0) + (v(i1, j0) - v(i0, j0)) * fx;
                let b = v(i0, j1) + (v(i1, j1) - v(i0, j1)) * fx;
                out.push(a + (b - a) * fy);
            }
        }
        out
    }
}

/// A number as sixteen bits of float: what a texture the GPU can filter anywhere is made of.
pub fn half(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = (b >> 16 & 0x8000) as u16;
    let e = (b >> 23 & 0xff) as i32 - 112;
    let m = b >> 13 & 0x3ff;
    if e <= 0 {
        return sign; // smaller than anything a light is measured in
    }
    if e >= 31 {
        return sign | 0x7bff;
    }
    sign | (e as u16) << 10 | m as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: usize, h: usize, cell: f64) -> Relief {
        Relief { origin: [0.0, 0.0], cell, w, h, z: vec![100.0; w * h] }
    }
    /// Towards a sun at a compass bearing and a height, degrees.
    fn sun(az: f32, el: f32) -> [f32; 3] {
        let (a, e) = (az.to_radians(), el.to_radians());
        [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()]
    }

    #[test]
    fn a_wall_casts_a_shadow_as_long_as_its_height_over_the_suns_slope() {
        // a wall 40 ft high running north-south, the sun due west at 45 degrees: 40 ft of shadow to the east
        let mut r = flat(101, 41, 2.0);
        for j in 0..41 {
            r.z[j * 101 + 50] = 140.0;
        }
        let s = r.shade(sun(270.0, 45.0));
        let row = 20 * 101;
        for k in 1..50 {
            let feet = k as f32 * 2.0;
            assert!((s[row + 50 + k] - if k < 20 { 40.0 - feet } else { s[row + 50 + k] }).abs() < 1e-3, "{k}");
            assert_eq!(s[row + 50 + k] > 1e-3, feet < 40.0, "{feet} ft east of the wall: {}", s[row + 50 + k]);
        }
        assert!((1..50).all(|k| s[row + 50 - k] <= 0.0), "nothing on the side the sun is on");
        // half as high a sun, by its slope: twice the length
        let s = r.shade([-(0.8f32.sqrt()), 0.0, 0.2f32.sqrt()]);
        assert!(s[row + 50 + 39] > 0.0 && s[row + 50 + 41] <= 0.0);
    }

    #[test]
    fn a_shadow_falls_away_from_the_sun_whichever_way_it_shines() {
        // a post in the middle; from every bearing the shadow's far end is where the sun's line comes down
        let (n, c) = (81usize, 40isize);
        for az in (0..360).step_by(15) {
            let mut r = flat(n, n, 1.0);
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1), (-1, -1), (1, -1), (-1, 1)] {
                r.z[((c + j) * n as isize + c + i) as usize] = 120.0;
            }
            let d = sun(az as f32, 45.0);
            let s = r.shade(d);
            let at = |far: f32| {
                let (x, y) = (c as f32 - d[0] / 0.70711 * far, c as f32 - d[1] / 0.70711 * far);
                s[y.round() as usize * n + x.round() as usize]
            };
            assert!(at(10.0) > 5.0, "{az}: in the shadow at half its length, {}", at(10.0));
            assert!(at(26.0) <= 0.0, "{az}: past its end, {}", at(26.0));
            assert!(at(-10.0) <= 0.0, "{az}: towards the sun, {}", at(-10.0));
        }
    }

    #[test]
    fn level_ground_is_in_no_shadow_and_sees_the_whole_sky() {
        let r = flat(40, 30, 8.0);
        assert!(r.shade(sun(123.0, 4.0)).iter().all(|v| *v <= 0.0));
        assert!(r.shade(sun(0.0, 90.0)).iter().all(|v| *v <= 0.0), "a sun overhead");
        assert!(r.openness().iter().all(|v| (*v - 1.0).abs() < 1e-6));
    }

    #[test]
    fn the_foot_of_a_cliff_sees_about_half_the_sky_and_its_top_all_of_it() {
        let mut r = flat(121, 121, 4.0);
        for j in 0..121 {
            for i in 60..121 {
                r.z[j * 121 + i] = 400.0;
            }
        }
        let o = r.openness();
        let (foot, away, top) = (o[60 * 121 + 59], o[60 * 121 + 5], o[60 * 121 + 90]);
        assert!((0.4..0.62).contains(&foot), "{foot}");
        assert!(away > foot + 0.1 && top > 0.999, "{away} {top}");
    }

    #[test]
    fn ground_that_is_not_there_neither_casts_nor_breaks_a_shadow() {
        let mut r = flat(60, 9, 2.0);
        for j in 0..9 {
            r.z[j * 60 + 10] = 160.0;
            for i in 15..20 {
                r.z[j * 60 + i] = f32::NAN;
            }
        }
        let s = r.shade(sun(270.0, 45.0));
        assert!(s.iter().all(|v| v.is_finite()));
        assert!((s[4 * 60 + 25] - 30.0).abs() < 1e-3, "the wall's shadow carries over the gap: {}", s[4 * 60 + 25]);
    }

    #[test]
    fn values_are_read_between_the_nodes_of_a_coarser_lattice() {
        let a = Relief { origin: [0.0, 0.0], cell: 2.0, w: 3, h: 2, z: vec![0.0; 6] };
        let b = Relief { origin: [0.0, 0.0], cell: 1.0, w: 5, h: 3, z: vec![0.0; 15] };
        let v = a.onto(&[0.0, 2.0, 4.0, 10.0, 12.0, 14.0], &b);
        assert_eq!(v, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0]);
    }

    #[test]
    fn sixteen_bit_floats_are_what_they_were_to_a_part_in_a_thousand() {
        for v in [0.0f32, 1.0, -2.5, 0.333, 199.7, -200.0, 1999.0, 0.01] {
            let h = half(v);
            let (s, e, m) = (h >> 15, (h >> 10 & 31) as i32, (h & 1023) as f32);
            let back = if e == 0 { 0.0 } else { (1.0 + m / 1024.0) * 2.0f32.powi(e - 15) } * if s == 1 { -1.0 } else { 1.0 };
            assert!((back - v).abs() <= v.abs() * 0.001, "{v} -> {back}");
        }
    }

    #[test]
    fn water_mirrors_the_ground_and_the_trees_that_stand_on_it() {
        let mut r = Relief { origin: [1000.0, 2000.0], cell: 16.0, w: 9, h: 7, z: vec![1400.0; 63] };
        r.z[0] = f32::NAN;
        let tree = |x, y, h, rad| crate::trees::Tree { x, y, z: 1400.0, h, r: rad, form: 0, tint: [0; 3], src: 0, id: 1 };
        let m = r.mirror(&[tree(1064.0, 2048.0, 60.0, 20.0), tree(1100.0, 2010.0, 30.0, 3.0), tree(1.0, 1.0, 50.0, 10.0), tree(1000.0, 2000.0, 50.0, 10.0)]);
        assert_eq!(m[0], [MIRROR_NONE; 2], "nothing stands where there is no ground");
        assert_eq!(m[3 * 9 + 4], [-300.0, -240.0], "over its stem, the tree's own height");
        let beside = m[3 * 9 + 5];
        assert!(beside[0] == -300.0 && beside[1] > -275.0 && beside[1] < -250.0, "a crown is a dome: {beside:?}");
        assert_eq!(m[3 * 9 + 6], [-300.0; 2], "and ends");
        assert_eq!(m.iter().filter(|m| m[1] > m[0]).count(), 7, "five nodes under the one crown and two under the other");
    }
}
