//! Which way a road runs, and where across it a place is.
//!
//! EA drew a road as its two EDGES. What the ground's shader wants, to draw a
//! road's own close-up look along the road and not across the site, is at any
//! place: how far it is from the road's middle, how wide the road is there and
//! which way it runs. That is what this map holds, on an 8-ft lattice, four
//! bytes a node: the nodes are few because the first two change evenly across
//! a road and the third hardly at all along one.
//!
//! `[across, half, way, of]`: feet right of the middle looking along `way`, a
//! quarter foot a step about 128; half its width, a quarter foot a step; the way
//! it runs, 256 steps to the HALF turn (a road has no front: which of its two
//! ways is meant is whichever is under a half turn from east); and what it is.

use crate::pack::PackError;

/// The lattice, feet.
pub const CELL_FT: f64 = 8.0;
/// What a node is of.
pub const NO_ROAD: u8 = 0;
pub const PAVED: u8 = 1;
/// A paved road with a kerb: what is beside it is a pavement and not a shoulder.
pub const KERBED: u8 = 2;
pub const GRAVEL: u8 = 3;

const MAGIC: &[u8; 4] = b"SBR1";
const STEP_FT: f64 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct Roads {
    /// The first node (south-west), world feet, and how many each way; row 0 is the SOUTH row.
    pub at: [f64; 2],
    pub w: usize,
    pub h: usize,
    pub nodes: Vec<[u8; 4]>,
}

/// A place on a road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Feet to the right of its middle, looking along `way` (radians from east, under a half turn).
    pub across: f64,
    pub half: f64,
    pub way: f64,
    pub of: u8,
}

impl Place {
    pub fn pack(&self) -> [u8; 4] {
        let q = |v: f64| (v / STEP_FT).round();
        // (a way that rounds up to the half turn is the way back, and its right is its left)
        let turn = self.way.rem_euclid(std::f64::consts::PI) / std::f64::consts::PI * 256.0;
        let (turn, across) = if turn.round() >= 256.0 { (0.0, -self.across) } else { (turn.round(), self.across) };
        [(q(across) + 128.0).clamp(0.0, 255.0) as u8, q(self.half).clamp(0.0, 255.0) as u8, turn as u8, self.of]
    }
    pub fn unpack(b: [u8; 4]) -> Option<Place> {
        (b[3] != NO_ROAD).then(|| Place { across: (b[0] as f64 - 128.0) * STEP_FT, half: b[1] as f64 * STEP_FT, way: b[2] as f64 / 256.0 * std::f64::consts::PI, of: b[3] })
    }
}

impl Roads {
    /// The road at a place, as the shader has it: mixed between the nodes round it that are of the same road as the
    /// nearest (made of the same, and running its way), each taken the same way round.
    pub fn read(&self, x: f64, y: f64) -> Option<Place> {
        let (fx, fy) = ((x - self.at[0]) / CELL_FT, (y - self.at[1]) / CELL_FT);
        let node = |i: i64, j: i64| (i >= 0 && j >= 0 && i < self.w as i64 && j < self.h as i64).then(|| Place::unpack(self.nodes[j as usize * self.w + i as usize])).flatten();
        let first = node(fx.round() as i64, fy.round() as i64)?;
        let dir = [first.way.cos(), first.way.sin()];
        let (i, j) = (fx.floor(), fy.floor());
        let mut sum = [0.0; 5];
        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let Some(p) = node(i as i64 + di, j as i64 + dj).filter(|p| p.of == first.of) else { continue };
            let (u, v) = (fx - i, fy - j);
            let k = (if di == 1 { u } else { 1.0 - u }) * (if dj == 1 { v } else { 1.0 - v });
            let turn = p.way.cos() * dir[0] + p.way.sin() * dir[1];
            if turn.abs() < 0.8 {
                continue;
            }
            let s = turn.signum();
            for (a, b) in sum.iter_mut().zip([1.0, p.across * s, p.half, p.way.cos() * s, p.way.sin() * s]) {
                *a += b * k;
            }
        }
        (sum[0] > 0.0).then(|| Place { across: sum[1] / sum[0], half: sum[2] / sum[0], way: sum[4].atan2(sum[3]), of: first.of })
    }

    /// `SBR1`, the size, the first node; then row by row how many runs of nodes
    /// are of a road, and each run: where it begins, how many, and those.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(self.w as u32).to_le_bytes());
        out.extend_from_slice(&(self.h as u32).to_le_bytes());
        self.at.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        for row in self.nodes.chunks_exact(self.w.max(1)) {
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for i in (0..row.len()).filter(|i| row[*i][3] != NO_ROAD) {
                match runs.last_mut() {
                    Some(r) if r.0 + r.1 == i => r.1 += 1,
                    _ => runs.push((i, 1)),
                }
            }
            out.extend_from_slice(&(runs.len() as u16).to_le_bytes());
            for (i, n) in runs {
                out.extend_from_slice(&(i as u16).to_le_bytes());
                out.extend_from_slice(&(n as u16).to_le_bytes());
                out.extend(row[i..i + n].iter().flatten());
            }
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Roads, PackError> {
        if b.len() < 28 {
            return Err(PackError::Truncated);
        }
        if &b[..4] != MAGIC {
            return Err(PackError::BadMagic);
        }
        let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let f = |at: usize| f64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let (w, h) = (u(4), u(8));
        if w > 8192 || h > 8192 {
            return Err(PackError::Corrupt("the roads' map is larger than a map is"));
        }
        let mut nodes = vec![[0u8; 4]; w * h];
        let mut at = 28;
        let mut two = || -> Result<usize, PackError> {
            let v = b.get(at..at + 2).ok_or(PackError::Truncated)?;
            at += 2;
            Ok(u16::from_le_bytes([v[0], v[1]]) as usize)
        };
        for j in 0..h {
            for _ in 0..two()? {
                let (i, n) = (two()?, two()?);
                if i + n > w {
                    return Err(PackError::Corrupt("a run of road goes past its row"));
                }
                for k in i..i + n {
                    let (p, q) = (two()?.to_le_bytes(), two()?.to_le_bytes());
                    nodes[j * w + k] = [p[0], p[1], q[0], q[1]];
                }
            }
        }
        if at != b.len() {
            return Err(PackError::Corrupt("there is more after the last row of roads"));
        }
        Ok(Roads { at: [f(12), f(20)], w, h, nodes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_a_road_is_read_back_between_the_nodes() {
        // a road 24 ft wide running at 30 degrees through (100, 100), and at 178, across the turn where a way is its own way back
        for deg in [30.0f64, 90.0, 178.5, 179.8] {
            let (s, c) = deg.to_radians().sin_cos();
            let across = |x: f64, y: f64| (x - 100.0) * s - (y - 100.0) * c;
            let (w, h) = (26, 26);
            let nodes = (0..w * h).map(|k| { let a = across((k % w) as f64 * CELL_FT, (k / w) as f64 * CELL_FT); if a.abs() < 22.0 { Place { across: a, half: 12.0, way: deg.to_radians(), of: PAVED }.pack() } else { [0; 4] } }).collect();
            let r = Roads { at: [0.0, 0.0], w, h, nodes };
            for (x, y) in [(100.0, 100.0), (103.3, 97.1), (110.9, 100.2), (95.0, 104.0)] {
                let p = r.read(x, y).unwrap();
                // (its right may be its left: the whole of it is one road all the same)
                assert!((p.across.abs() - across(x, y).abs()).abs() < 0.2 && p.half == 12.0 && p.of == PAVED, "{deg} {x} {y}: {p:?} {}", across(x, y));
            }
            assert_eq!(r.read(100.0 + 60.0 * s, 100.0 - 60.0 * c), None);
            let b = r.to_bytes();
            assert_eq!(Roads::from_bytes(&b).unwrap(), r);
            assert!(Roads::from_bytes(&b[..b.len() - 1]).is_err() && Roads::from_bytes(&b[..9]).is_err());
        }
    }
}
