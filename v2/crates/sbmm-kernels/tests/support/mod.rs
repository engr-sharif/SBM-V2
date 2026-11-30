//! Test support: the repo's terrain, loaded the way `test/lib/terrain.mjs`
//! loads it (which is the way `js/dem.js` decodes it).
//!
//! `sbmm-pack` decodes the same PNGs, but it is a binary crate with no
//! library target, so the minimum decode is restated here: terrain-RGB,
//! `v = R*256 + G`, `z = zmin + (v-1)*step` computed in f64 and stored as f32,
//! `v == 0` is NoData, PNG row 0 is NORTH and the grid is SOUTH-up.

#![allow(dead_code)]

use sbmm_kernels::Grid;
use std::path::PathBuf;
use std::sync::OnceLock;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

pub fn read_json(rel: &str) -> serde_json::Value {
    let txt = std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    // python's json.dump writes a bare NaN (a run that ends on NoData)
    let txt = txt.replace("NaN", "null");
    serde_json::from_str(&txt).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn decode(name: &str) -> Grid {
    let meta = read_json(&format!("data/{name}.json"));
    let f = |k: &str| meta[k].as_f64().unwrap_or_else(|| panic!("{name}.json: {k}"));
    let (w, h) = (f("w") as usize, f("h") as usize);
    let (zmin, step) = (f("zmin"), f("step"));
    let bytes = std::fs::read(repo().join(format!("data/{name}.png"))).expect("png");
    let mut dec = png::Decoder::new(&bytes[..]);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut rd = dec.read_info().expect("png header");
    let mut buf = vec![0u8; rd.output_buffer_size()];
    let info = rd.next_frame(&mut buf).expect("png frame");
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        c => panic!("{name}.png: expected RGB/RGBA, got {c:?}"),
    };
    assert_eq!((info.width as usize, info.height as usize), (w, h), "{name}: png vs json size");
    let mut z = vec![0f32; w * h];
    for r in 0..h {
        let line = &buf[r * info.line_size..];
        let dst = (h - 1 - r) * w;
        for cx in 0..w {
            let v = line[cx * ch] as u32 * 256 + line[cx * ch + 1] as u32;
            z[dst + cx] = if v == 0 { f32::NAN } else { (zmin + (v as f64 - 1.0) * step) as f32 };
        }
    }
    Grid::whole(f("x0"), f("y0"), f("cell"), w, h, z)
}

/// The stack, finest first: `[dem_abp, dem_res, dem_site]`, decoded once per
/// test binary.
pub fn stack() -> &'static [Grid] {
    static S: OnceLock<Vec<Grid>> = OnceLock::new();
    S.get_or_init(|| ["dem_abp", "dem_res", "dem_site"].iter().map(|n| decode(n)).collect())
}

/// One whole DEM of the stack.
pub fn dem(name: &str) -> &'static Grid {
    let k = ["dem_abp", "dem_res", "dem_site"].iter().position(|n| *n == name).expect("a stack DEM");
    &stack()[k]
}

/// A design surface of `data/design/surfaces.json`, decoded the way a DEM is
/// (the same terrain-RGB, its step called `zstep`), SOUTH-up.
pub struct Surface {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    pub z: Vec<f32>,
    pub zstep: f64,
    /// The box of the manifest's footprint.
    pub bbox: [f64; 4],
}

impl Surface {
    /// The window a job is handed (`js/refsurf.js` `gridSpec(f, bbox)`): the
    /// box and one cell around it, clamped to the raster. `(x0, y0, nx, ny, z)`.
    pub fn window(&self, bbox: [f64; 4]) -> (f64, f64, usize, usize, Vec<f32>) {
        let c = self.cell;
        let i0 = (((bbox[0] - self.x0) / c).floor() as i64 - 1).max(0) as usize;
        let j0 = (((bbox[1] - self.y0) / c).floor() as i64 - 1).max(0) as usize;
        let i1 = (((bbox[2] - self.x0) / c).ceil() as i64 + 1).min(self.w as i64 - 1) as usize;
        let j1 = (((bbox[3] - self.y0) / c).ceil() as i64 + 1).min(self.h as i64 - 1) as usize;
        let (nx, ny) = (i1 - i0 + 1, j1 - j0 + 1);
        let mut z = Vec::with_capacity(nx * ny);
        for j in j0..=j1 {
            z.extend_from_slice(&self.z[j * self.w + i0..j * self.w + i0 + nx]);
        }
        (self.x0 + i0 as f64 * c, self.y0 + j0 as f64 * c, nx, ny, z)
    }
}

pub fn surface(id: &str) -> Surface {
    let m = read_json("data/design/surfaces.json");
    let s = m["surfaces"].as_array().expect("surfaces").iter()
        .find(|s| s["id"] == id).unwrap_or_else(|| panic!("no design surface {id}"));
    let r = &s["raster"];
    let f = |k: &str| r[k].as_f64().unwrap_or_else(|| panic!("{id}: raster.{k}"));
    let (w, h) = (f("w") as usize, f("h") as usize);
    let (zmin, zstep) = (f("zmin"), f("zstep"));
    let png = r["png"].as_str().expect("raster.png");
    let (pw, ph, ch, line, buf) = rgb(&repo().join("data/design").join(png));
    assert_eq!((pw, ph), (w, h), "{id}: png vs manifest size");
    let mut z = vec![0f32; w * h];
    for row in 0..h {
        let src = &buf[row * line..];
        let dst = (h - 1 - row) * w;
        for cx in 0..w {
            let v = src[cx * ch] as u32 * 256 + src[cx * ch + 1] as u32;
            z[dst + cx] = if v == 0 { f32::NAN } else { (zmin + (v as f64 - 1.0) * zstep) as f32 };
        }
    }
    let fp = pts2(&s["footprint"]);
    let bbox = fp.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    Surface { x0: f("x0"), y0: f("y0"), cell: f("step"), w, h, z, zstep, bbox }
}

/// An 8-bit RGB / RGBA PNG: `(width, height, channels, line size, bytes)`.
fn rgb(path: &std::path::Path) -> (usize, usize, usize, usize, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut dec = png::Decoder::new(&bytes[..]);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut rd = dec.read_info().expect("png header");
    let mut buf = vec![0u8; rd.output_buffer_size()];
    let info = rd.next_frame(&mut buf).expect("png frame");
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        c => panic!("{}: expected RGB/RGBA, got {c:?}", path.display()),
    };
    (info.width as usize, info.height as usize, ch, info.line_size, buf)
}

pub fn pts2(v: &serde_json::Value) -> Vec<[f64; 2]> {
    v.as_array().expect("array").iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect()
}

pub fn hypot(a: f64, b: f64) -> f64 { sbmm_kernels::geom::hypot(a, b) }

pub fn check(name: &str, got: f64, reference: f64, tol: f64) {
    let ok = (got - reference).abs() <= tol;
    println!("  {}  {:<36} {:>16.4}   ref {:>14.4}   +/- {}", if ok { "PASS" } else { "FAIL" }, name, got, reference, tol);
    assert!(ok, "{name}: got {got}, ref {reference}, tol {tol}");
}
