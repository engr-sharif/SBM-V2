//! The data pack: what the engine streams.
//!
//! A pack is a set of CHUNKS, each addressed by a key (`"h/1/7/12"`) and named
//! on disk by a hash of its own bytes, so a chunk never changes under its name
//! and can be cached for ever. A MANIFEST lists every chunk; a BOOT BUNDLE
//! carries the manifest and the coarse chunks the first frame needs in one
//! file. The same bytes travel two ways — fetched over HTTP, or wrapped in a
//! script for a folder opened from disk — and nothing above this file knows
//! which.
//!
//! THE TILE LATTICE is the survey's. A level `z` has cells of `2^z` feet (z may
//! be negative for imagery finer than a foot); a tile is 256 cells a side;
//! tile `(x, y)` of level `z` has its south-west corner at
//! `origin + (x, y) * 256 * 2^z`. A HEIGHT tile holds 257 x 257 NODES — it
//! includes its north and east edges, which are its neighbours' south and west
//! edges — so a tile can be drawn alone with no seam.
//!
//! THE HEIGHT RULE: a node's value, at every level, is what the analysis reads
//! at that point (`SBMM.elev`: the first grid of the stack with data there).
//! Levels are therefore decimations of one another by construction, which is
//! what the level-of-detail morph relies on, and "what is drawn is what is
//! analysed" is a property of the data rather than a promise.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TILE: u32 = 256;
/// Nodes along the side of a height tile.
pub const NODES: u32 = TILE + 1;
/// A height tile is drawn as 4 x 4 nodes of the level-of-detail tree.
pub const SUB: u32 = 4;
pub const SUB_CELLS: u32 = TILE / SUB;

pub const HEIGHT_MAGIC: &[u8; 4] = b"SBH1";
pub const BUNDLE_MAGIC: &[u8; 4] = b"SBPK";

#[derive(Debug, PartialEq, Eq)]
pub enum PackError {
    Truncated,
    BadMagic,
    Corrupt(&'static str),
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackError::Truncated => write!(f, "pack data is truncated"),
            PackError::BadMagic => write!(f, "not a pack chunk of this kind"),
            PackError::Corrupt(w) => write!(f, "pack data is corrupt: {w}"),
        }
    }
}

impl std::error::Error for PackError {}

/// What the level-of-detail tree needs to know about one of a tile's 16 nodes
/// without decoding it: its elevation range, and whether every one of its
/// 65 x 65 nodes has data (a node that is not `full` is not refined into).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubInfo {
    pub min: u16,
    pub max: u16,
    pub full: bool,
    pub any: bool,
}

/// One height tile: `NODES * NODES` quantised values, row 0 = SOUTH.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightTile {
    pub z: i32,
    pub x: u32,
    pub y: u32,
    pub zmin: f32,
    pub step: f32,
    pub sub: [SubInfo; (SUB * SUB) as usize],
    pub data: Vec<u16>,
}

impl HeightTile {
    pub fn new(z: i32, x: u32, y: u32, zmin: f32, step: f32, data: Vec<u16>) -> Self {
        assert_eq!(data.len(), (NODES * NODES) as usize);
        let mut sub = [SubInfo::default(); (SUB * SUB) as usize];
        for sj in 0..SUB {
            for si in 0..SUB {
                let (mut lo, mut hi, mut full, mut any) = (u16::MAX, 0u16, true, false);
                for j in sj * SUB_CELLS..=(sj + 1) * SUB_CELLS {
                    let row = (j * NODES) as usize;
                    for i in si * SUB_CELLS..=(si + 1) * SUB_CELLS {
                        let v = data[row + i as usize];
                        if v == 0 {
                            full = false;
                        } else {
                            any = true;
                            lo = lo.min(v);
                            hi = hi.max(v);
                        }
                    }
                }
                sub[(sj * SUB + si) as usize] = SubInfo { min: if any { lo } else { 0 }, max: hi, full, any };
            }
        }
        HeightTile { z, x, y, zmin, step, sub, data }
    }

    /// True when no node of the tile has data.
    pub fn is_empty(&self) -> bool {
        self.sub.iter().all(|s| !s.any)
    }

    #[inline]
    pub fn at(&self, i: u32, j: u32) -> u16 {
        self.data[(j * NODES + i) as usize]
    }

    /// Serialise. `level` is the deflate effort, 1..=10.
    pub fn to_bytes(&self, level: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(96 + self.data.len());
        out.extend_from_slice(HEIGHT_MAGIC);
        out.extend_from_slice(&self.z.to_le_bytes());
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.y.to_le_bytes());
        out.extend_from_slice(&self.zmin.to_le_bytes());
        out.extend_from_slice(&self.step.to_le_bytes());
        for s in &self.sub {
            out.extend_from_slice(&s.min.to_le_bytes());
            out.extend_from_slice(&s.max.to_le_bytes());
            out.push(s.full as u8 | (s.any as u8) << 1);
        }
        let body = miniz_oxide::deflate::compress_to_vec(&predict(&self.data), level);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    /// Read only the header: where the tile is and its 16 ranges.
    pub fn header(b: &[u8]) -> Result<HeightTile, PackError> {
        let mut r = Reader(b);
        if r.take(4)? != HEIGHT_MAGIC {
            return Err(PackError::BadMagic);
        }
        let z = r.i32()?;
        let x = r.u32()?;
        let y = r.u32()?;
        let zmin = f32::from_le_bytes(r.take(4)?.try_into().unwrap());
        let step = f32::from_le_bytes(r.take(4)?.try_into().unwrap());
        let mut sub = [SubInfo::default(); (SUB * SUB) as usize];
        for s in sub.iter_mut() {
            let min = r.u16()?;
            let max = r.u16()?;
            let f = r.take(1)?[0];
            *s = SubInfo { min, max, full: f & 1 != 0, any: f & 2 != 0 };
        }
        Ok(HeightTile { z, x, y, zmin, step, sub, data: Vec::new() })
    }

    pub fn from_bytes(b: &[u8]) -> Result<HeightTile, PackError> {
        let mut t = Self::header(b)?;
        let mut r = Reader(&b[HEADER_LEN..]);
        let n = r.u32()? as usize;
        let body = r.take(n)?;
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(body, (NODES * NODES * 2) as usize).map_err(|_| PackError::Corrupt("height tile does not inflate"))?;
        if raw.len() != (NODES * NODES * 2) as usize {
            return Err(PackError::Corrupt("height tile has the wrong size"));
        }
        t.data = unpredict(&raw);
        Ok(t)
    }
}

const HEADER_LEN: usize = 4 + 4 + 4 + 4 + 4 + 4 + (SUB * SUB) as usize * 5;

/// Residuals against the node to the west (the node to the south for the first
/// column), zig-zagged, low bytes then high bytes: smooth ground becomes long
/// runs of small numbers, and the two byte planes compress far better apart.
fn predict(d: &[u16]) -> Vec<u8> {
    let n = NODES as usize;
    let mut out = vec![0u8; n * n * 2];
    let (lo, hi) = out.split_at_mut(n * n);
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let p = if i > 0 { d[k - 1] } else if j > 0 { d[k - n] } else { 0 };
            let r = d[k].wrapping_sub(p) as i16;
            let zz = ((r << 1) ^ (r >> 15)) as u16;
            lo[k] = zz as u8;
            hi[k] = (zz >> 8) as u8;
        }
    }
    out
}

fn unpredict(raw: &[u8]) -> Vec<u16> {
    let n = NODES as usize;
    let (lo, hi) = raw.split_at(n * n);
    let mut d = vec![0u16; n * n];
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let zz = lo[k] as u16 | (hi[k] as u16) << 8;
            let r = ((zz >> 1) as i16) ^ -((zz & 1) as i16);
            let p = if i > 0 { d[k - 1] } else if j > 0 { d[k - n] } else { 0 };
            d[k] = p.wrapping_add(r as u16);
        }
    }
    d
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], PackError> {
        if self.0.len() < n {
            return Err(PackError::Truncated);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> Result<u16, PackError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, PackError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, PackError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

// ---------------------------------------------------------------- manifest

/// The key of a tile chunk: `"<layer>/<z>/<x>/<y>"`.
pub fn tile_key(layer: &str, z: i32, x: u32, y: u32) -> String {
    format!("{layer}/{z}/{x}/{y}")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub version: u32,
    pub built: String,
    /// World position of the lattice's south-west corner, feet.
    pub origin: [f64; 2],
    pub tile: u32,
    pub layers: BTreeMap<String, Layer>,
    /// Keys carried in the boot bundle.
    pub boot: Vec<String>,
    /// Free text: where the data came from.
    pub source: String,
    /// Chunks that are not tiles of a pyramid, by key: the catalog, a vector
    /// layer's geometry (`v/dus`), its attributes (`p/dus`). `[bytes, name]`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub chunks: BTreeMap<String, (u32, String)>,
    /// The box that holds every surveyed node: `[x0, y0, x1, y1]`, world feet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 4]>,
    /// The survey's own grids, finest first, in the order an analysis prefers
    /// them: a quantity is worked out on ONE grid, the finest that covers its
    /// whole footprint, never half on one and half on another.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<SourceGrid>,
    /// World feet to WGS84 by the site's own affine (good to about a foot
    /// across it): `lon = a[0] x + a[1] y + a[2]`, and the same for `lat`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lonlat: Option<LonLat>,
    /// The still water of the site, for the view to draw as water.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pools: Vec<Pool>,
}

/// A body of still water: its outline, world feet, and the level the lidar has its surface at.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pool {
    pub name: String,
    pub level: f64,
    pub ring: Vec<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LonLat {
    pub lon: [f64; 3],
    pub lat: [f64; 3],
}

impl LonLat {
    pub fn of(&self, x: f64, y: f64) -> [f64; 2] {
        [self.lon[0] * x + self.lon[1] * y + self.lon[2], self.lat[0] * x + self.lat[1] * y + self.lat[2]]
    }
    /// The other way: the world feet of a longitude and latitude. `None` if
    /// the affine cannot be turned round (it is not one of a real place).
    pub fn back(&self, lon: f64, lat: f64) -> Option<[f64; 2]> {
        let det = self.lon[0] * self.lat[1] - self.lon[1] * self.lat[0];
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let (u, v) = (lon - self.lon[2], lat - self.lat[2]);
        Some([(u * self.lat[1] - v * self.lon[1]) / det, (v * self.lon[0] - u * self.lat[0]) / det])
    }
}

/// Where one of the survey's grids is: its south-west node (world feet), its
/// node spacing and how many nodes it has each way.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceGrid {
    pub name: String,
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: u32,
    pub h: u32,
    /// How its heights were written: `z = zmin + (v - 1) * step`, in the
    /// numbers the survey's own raster gives (a tile's are these rounded to
    /// single precision, which is enough to draw with and one bit short of
    /// what an analysis of the raster itself would read).
    #[serde(default)]
    pub zmin: f64,
    #[serde(default)]
    pub step: f64,
}

impl SourceGrid {
    /// Is the box `[x0, y0, x1, y1]` wholly within the grid's nodes?
    pub fn covers(&self, b: [f64; 4]) -> bool {
        b[0] >= self.x0 && b[1] >= self.y0 && b[2] <= self.x0 + (self.w - 1) as f64 * self.cell && b[3] <= self.y0 + (self.h - 1) as f64 * self.cell
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    /// `"height"` or `"image"`.
    pub kind: String,
    /// For images: the media type of a chunk (`"image/jpeg"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// For heights: `z = zmin + (v - 1) * step`.
    #[serde(default)]
    pub zmin: f32,
    #[serde(default)]
    pub step: f32,
    /// Level -> its tiles. A level is `partial` when it exists only over part
    /// of the ground the next coarser level covers.
    pub levels: BTreeMap<i32, Level>,
    /// The south-west corner of THIS layer's lattice, when it is not the
    /// pack's: a layer that reaches beyond the survey starts further out. It
    /// differs from the pack's origin by a whole number of the layer's
    /// coarsest tiles, so the two lattices share their nodes at every level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<[f64; 2]>,
    /// For heights: ground at or below this elevation is open water.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Level {
    pub cell: f64,
    pub partial: bool,
    /// `[x, y, bytes, hash]` per tile.
    pub tiles: Vec<TileRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TileRef(pub u32, pub u32, pub u32, pub String);

impl Manifest {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a manifest serialises")
    }
    pub fn from_json(s: &str) -> Result<Manifest, PackError> {
        serde_json::from_str(s).map_err(|_| PackError::Corrupt("manifest is not valid"))
    }
}

// ------------------------------------------------------------------ bundle

/// Several chunks in one file: magic, count, then per chunk a key and its
/// bytes, each length-prefixed. Read in place, nothing is copied.
pub fn write_bundle(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(BUNDLE_MAGIC);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (k, v) in entries {
        out.extend_from_slice(&(k.len() as u32).to_le_bytes());
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(&(v.len() as u32).to_le_bytes());
        out.extend_from_slice(v);
    }
    out
}

pub fn read_bundle(b: &[u8]) -> Result<Vec<(&str, &[u8])>, PackError> {
    let mut r = Reader(b);
    if r.take(4)? != BUNDLE_MAGIC {
        return Err(PackError::BadMagic);
    }
    let n = r.u32()? as usize;
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let kl = r.u32()? as usize;
        let k = std::str::from_utf8(r.take(kl)?).map_err(|_| PackError::Corrupt("bundle key is not text"))?;
        let vl = r.u32()? as usize;
        out.push((k, r.take(vl)?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(seed: u32, holes: bool) -> HeightTile {
        let n = NODES;
        let mut d = Vec::with_capacity((n * n) as usize);
        for j in 0..n {
            for i in 0..n {
                let z = 800.0 + 300.0 * ((i + seed) as f32 * 0.021).sin() * ((j * 3 + seed) as f32 * 0.008).cos();
                let v = (1.0 + z / 0.02) as u16;
                d.push(if holes && i > 200 && j < 40 { 0 } else { v });
            }
        }
        HeightTile::new(1, 7, 12, 1325.0, 0.02, d)
    }

    #[test]
    fn a_height_tile_survives_its_own_encoding_exactly() {
        for (s, holes) in [(0, false), (91, true)] {
            let t = tile(s, holes);
            let b = t.to_bytes(8);
            assert_eq!(HeightTile::from_bytes(&b).unwrap(), t);
            assert!(b.len() < (NODES * NODES * 2) as usize / 2, "smooth ground should at least halve: {}", b.len());
        }
    }

    #[test]
    fn the_header_alone_gives_the_ranges() {
        let t = tile(5, true);
        let h = HeightTile::header(&t.to_bytes(6)).unwrap();
        assert_eq!((h.z, h.x, h.y), (1, 7, 12));
        assert_eq!(h.sub, t.sub);
        assert!(h.data.is_empty());
        // the hole is in the south-east: that node is not full, the north-west one is
        assert!(!t.sub[3].full && t.sub[12].full);
        for (k, s) in t.sub.iter().enumerate() {
            let (si, sj) = (k as u32 % SUB, k as u32 / SUB);
            for j in sj * SUB_CELLS..=(sj + 1) * SUB_CELLS {
                for i in si * SUB_CELLS..=(si + 1) * SUB_CELLS {
                    let v = t.at(i, j);
                    assert!(v == 0 || (v >= s.min && v <= s.max));
                }
            }
        }
    }

    #[test]
    fn damaged_data_is_an_error_not_a_panic() {
        let b = tile(1, false).to_bytes(6);
        assert_eq!(HeightTile::from_bytes(&b[..40]).unwrap_err(), PackError::Truncated);
        assert_eq!(HeightTile::from_bytes(b"nope").unwrap_err(), PackError::BadMagic);
        let mut c = b.clone();
        let n = c.len();
        c.truncate(n - 20);
        assert!(HeightTile::from_bytes(&c).is_err());
    }

    #[test]
    fn the_site_s_affine_goes_both_ways() {
        // the site's own numbers (data/affine.json)
        let a = LonLat { lon: [3.5188424862220665e-06, -2.5714242642962612e-08, -145.0347945912267], lat: [2.0064627311761502e-08, 2.7457258664091595e-06, 33.0328138127181] };
        for p in [[6_372_000.0, 2_129_000.0], [6_369_890.0, 2_126_050.0], [6_379_000.0, 2_134_000.0]] {
            let [lon, lat] = a.of(p[0], p[1]);
            assert!((-122.70..-122.62).contains(&lon) && (38.98..39.03).contains(&lat), "{lon} {lat}");
            let q = a.back(lon, lat).unwrap();
            assert!((q[0] - p[0]).abs() < 1e-3 && (q[1] - p[1]).abs() < 1e-3, "{q:?}");
        }
        assert_eq!(LonLat { lon: [1.0, 2.0, 0.0], lat: [2.0, 4.0, 0.0] }.back(1.0, 1.0), None);
    }

    #[test]
    fn a_bundle_round_trips() {
        let e = vec![("manifest".to_string(), b"{}".to_vec()), ("h/6/0/0".to_string(), vec![1, 2, 3, 4, 5])];
        let b = write_bundle(&e);
        let r = read_bundle(&b).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[1], ("h/6/0/0", &[1u8, 2, 3, 4, 5][..]));
        assert!(read_bundle(&b[..b.len() - 2]).is_err());
    }

    #[test]
    fn a_manifest_round_trips_as_json() {
        let mut m = Manifest { version: 1, built: "2026-11-30".into(), origin: [6368100.0, 2122800.0], tile: 256, layers: BTreeMap::new(), boot: vec!["h/6/0/0".into()], source: "test".into(), chunks: BTreeMap::new(), extent: Some([6368100.0, 2122800.0, 6377800.0, 2131700.0]), grids: Vec::new(), lonlat: None, pools: Vec::new() };
        let mut lv = BTreeMap::new();
        lv.insert(-1, Level { cell: 0.5, partial: true, tiles: vec![TileRef(3, 4, 1200, "abcd".into())] });
        m.layers.insert("ortho".into(), Layer { kind: "image".into(), mime: Some("image/jpeg".into()), zmin: 0.0, step: 0.0, levels: lv, origin: None, water: None });
        assert_eq!(Manifest::from_json(&m.to_json()).unwrap(), m);
    }
}
