//! A design surface as it travels in a pack: heights on a grid of its own,
//! kept as the steps its source raster holds (so a height read back is the
//! source's, to the bit), and a short list saying which surfaces a pack has.
//!
//! The chunk is `[b"SBZ1", w, h (u32), x0, y0, cell, zmin, zstep (f64)]` and
//! then the steps deflated: the north row first, each row as the differences
//! along it (a surface is smooth: the differences are small), their low bytes
//! and then their high bytes. Step 0 is nothing; step `v` is
//! `zmin + (v - 1) * zstep`.

use serde::{Deserialize, Serialize};

/// The four bytes a surface begins with.
pub const MAGIC: &[u8; 4] = b"SBZ1";
/// The pack key of the list of surfaces.
pub const INDEX: &str = "g/surfaces";
const HEAD: usize = 4 + 8 + 5 * 8;

/// One surface of the list: what it is and where, without its heights.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Listed {
    pub id: String,
    pub label: String,
    /// Pack key of its heights.
    pub chunk: String,
    /// `[x0, y0, x1, y1]`: the box it has heights in.
    pub bbox: [f64; 4],
    /// What kind of surface it is, for whoever reads a number worked from it.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    /// The south-west node, and the nodes' spacing.
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub zmin: f64,
    pub zstep: f64,
    /// The steps, the north row first.
    pub v: Vec<u16>,
}

impl Surface {
    /// The height at node `(i, j)`, `j` counted from the south; NaN where there is none.
    #[inline]
    pub fn z(&self, i: usize, j: usize) -> f32 {
        match self.v[(self.h - 1 - j) * self.w + i] {
            0 => f32::NAN,
            v => (self.zmin + (v as f64 - 1.0) * self.zstep) as f32,
        }
    }

    /// The nodes over a box and one round it, kept inside the surface, the
    /// south row first: `(x0, y0, nx, ny, z)`. None when the box misses it.
    pub fn window(&self, b: [f64; 4]) -> Option<(f64, f64, usize, usize, Vec<f32>)> {
        let c = self.cell;
        let i0 = (((b[0] - self.x0) / c).floor() as i64 - 1).max(0);
        let j0 = (((b[1] - self.y0) / c).floor() as i64 - 1).max(0);
        let i1 = (((b[2] - self.x0) / c).ceil() as i64 + 1).min(self.w as i64 - 1);
        let j1 = (((b[3] - self.y0) / c).ceil() as i64 + 1).min(self.h as i64 - 1);
        if i1 < i0 || j1 < j0 {
            return None;
        }
        let (i0, j0, nx, ny) = (i0 as usize, j0 as usize, (i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        let mut z = Vec::with_capacity(nx * ny);
        for j in j0..j0 + ny {
            for i in i0..i0 + nx {
                z.push(self.z(i, j));
            }
        }
        Some((self.x0 + i0 as f64 * c, self.y0 + j0 as f64 * c, nx, ny, z))
    }

    pub fn encode(&self) -> Vec<u8> {
        assert_eq!(self.v.len(), self.w * self.h, "a step a node");
        let n = self.w * self.h;
        let mut planes = vec![0u8; n * 2];
        for r in 0..self.h {
            let mut before = 0u16;
            for i in 0..self.w {
                let k = r * self.w + i;
                let d = self.v[k].wrapping_sub(before);
                before = self.v[k];
                planes[k] = d as u8;
                planes[n + k] = (d >> 8) as u8;
            }
        }
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(self.w as u32).to_le_bytes());
        out.extend_from_slice(&(self.h as u32).to_le_bytes());
        for f in [self.x0, self.y0, self.cell, self.zmin, self.zstep] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&planes, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Surface, String> {
        let head = bytes.get(..HEAD).filter(|h| &h[..4] == MAGIC).ok_or("not a surface")?;
        let u = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]) as usize;
        let f = |k: usize| f64::from_le_bytes(head[12 + k * 8..20 + k * 8].try_into().expect("eight bytes"));
        let (w, h) = (u(4), u(8));
        let n = w.checked_mul(h).filter(|n| *n > 0 && *n <= 1 << 26).ok_or("a surface of no size, or too large")?;
        let (x0, y0, cell, zmin, zstep) = (f(0), f(1), f(2), f(3), f(4));
        if ![x0, y0, cell, zmin, zstep].iter().all(|v| v.is_finite()) || !(cell > 0.0) || !(zstep > 0.0) {
            return Err("a surface with no place, no spacing or no step".into());
        }
        let planes = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[HEAD..], n * 2).map_err(|_| "a surface that does not inflate")?;
        if planes.len() != n * 2 {
            return Err("a surface that is not a step a node".into());
        }
        let mut v = vec![0u16; n];
        for r in 0..h {
            let mut before = 0u16;
            for i in 0..w {
                let k = r * w + i;
                before = before.wrapping_add(planes[k] as u16 | (planes[n + k] as u16) << 8);
                v[k] = before;
            }
        }
        Ok(Surface { x0, y0, cell, w, h, zmin, zstep, v })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Surface {
        // 4 x 3: a slope, a hole, and steps either side of a byte's edge
        Surface { x0: 100.0, y0: 200.0, cell: 1.0, w: 4, h: 3, zmin: 1300.0, zstep: 0.02, v: vec![1, 2, 3, 4, 255, 256, 0, 65535, 300, 299, 298, 1] }
    }

    #[test]
    fn a_surface_reads_back_step_for_step() {
        let s = small();
        let back = Surface::decode(&s.encode()).unwrap();
        assert_eq!(back, s);
        // the north row first; a height is the source's own arithmetic
        assert_eq!(s.z(0, 2), 1300.0);
        assert_eq!(s.z(3, 2), (1300.0 + 3.0 * 0.02) as f32);
        assert!(s.z(2, 1).is_nan());
        assert_eq!(s.z(0, 0), (1300.0 + 299.0 * 0.02) as f32);
    }

    #[test]
    fn a_window_is_the_box_and_one_round_it() {
        let s = small();
        let (x0, y0, nx, ny, z) = s.window([101.2, 200.1, 101.8, 200.9]).unwrap();
        assert_eq!((x0, y0, nx, ny), (100.0, 200.0, 4, 3));
        assert_eq!(z[0], s.z(0, 0));
        assert!(z[4 + 2].is_nan());
        // held to the surface; none where the box misses it
        assert_eq!(s.window([90.0, 190.0, 100.2, 200.2]).map(|w| (w.0, w.1, w.2, w.3)), Some((100.0, 200.0, 3, 3)));
        assert!(s.window([110.0, 200.0, 120.0, 201.0]).is_none());
    }

    #[test]
    fn what_is_not_a_surface_is_said_not_read() {
        assert!(Surface::decode(b"SBR1").is_err());
        let mut b = small().encode();
        b.truncate(b.len() - 3);
        assert!(Surface::decode(&b).is_err());
        let mut none = small();
        none.w = 0;
        none.v.clear();
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[0u8; HEAD - 4]);
        assert!(Surface::decode(&bytes).is_err());
    }
}
