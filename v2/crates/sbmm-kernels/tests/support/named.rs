//! Any terrain-RGB raster of `data/` by name (`dem_abp`, `dem_site`, `chm`,
//! …), decoded the way `test/lib/terrain.mjs` `loadDem` decodes it, and the
//! harness's `subGrid`; plus the two byte hashes the reference generators
//! write. Used by `tests/trees.rs` and `tests/raster.rs` (the canopy model is
//! not one of `support::stack()`'s three DEMs).

#![allow(dead_code)]

use sbmm_kernels::job::grid_spec;
use sbmm_kernels::Grid;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

fn decode(name: &str) -> Grid {
    let txt = std::fs::read_to_string(repo().join(format!("data/{name}.json"))).expect("raster json");
    let meta: serde_json::Value = serde_json::from_str(&txt).expect("raster json");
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

/// A raster of `data/` by name, decoded once per test binary.
pub fn raster_named(name: &str) -> &'static Grid {
    static M: OnceLock<Mutex<HashMap<String, &'static Grid>>> = OnceLock::new();
    let m = M.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = m.lock().unwrap();
    if let Some(r) = g.get(name) { return r; }
    let leaked: &'static Grid = Box::leak(Box::new(decode(name)));
    g.insert(name.to_string(), leaked);
    leaked
}

/// `T.subGrid(dem, bbox)`: the pad-0 window as a standalone grid.
pub fn sub_grid(dem: &Grid, bbox: [f64; 4]) -> Grid {
    grid_spec(dem, Some(bbox), 0).expect("window inside the raster").standalone()
}

/// The two 32-bit hashes the reference generators take of a buffer's bytes.
pub fn hashes(bytes: &[u8]) -> [u32; 2] {
    let (mut h1, mut h2) = (0x811c9dc5u32, 0x01000193u32 ^ 0x5bd1e995u32);
    for &b in bytes {
        h1 = (h1 ^ b as u32).wrapping_mul(0x01000193);
        h2 = (h2 ^ b as u32).wrapping_mul(0x5bd1e995);
        h2 ^= h2 >> 15;
    }
    [h1, h2]
}

pub fn f32_bytes(z: &[f32]) -> Vec<u8> { z.iter().flat_map(|v| v.to_le_bytes()).collect() }

/// A grid as a reference file describes it: written out whole (`z`), or a
/// real raster cut by `gridSpec` (`dem`, `bbox`, `pad`, `standalone`), whose
/// bytes must hash to what the JavaScript cut.
pub fn grid_of(v: &serde_json::Value) -> Grid {
    let n = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("grid.{k}"));
    if let Some(z) = v["z"].as_array() {
        let z: Vec<f32> = z.iter().map(|x| x.as_f64().map_or(f32::NAN, |f| f as f32)).collect();
        return Grid { x0: n("x0"), y0: n("y0"), cell: n("cell"), w: n("w") as usize, h: n("h") as usize,
                      i0: n("i0") as usize, j0: n("j0") as usize, sw: n("sw") as usize, sh: n("sh") as usize, z };
    }
    let dem = raster_named(v["dem"].as_str().expect("grid.dem"));
    let bbox = v["bbox"].as_array().map(|b| [b[0].as_f64().unwrap(), b[1].as_f64().unwrap(),
                                             b[2].as_f64().unwrap(), b[3].as_f64().unwrap()]);
    let mut g = grid_spec(dem, bbox, n("pad") as i64).expect("grid spec");
    if v["standalone"].as_bool().unwrap_or(false) { g = g.standalone(); }
    for (k, got) in [("i0", g.i0), ("j0", g.j0), ("sw", g.sw), ("sh", g.sh), ("w", g.w), ("h", g.h)] {
        assert_eq!(got, n(k) as usize, "grid.{k}");
    }
    for (k, got) in [("x0", g.x0), ("y0", g.y0), ("cell", g.cell)] { assert_eq!(got.to_bits(), n(k).to_bits(), "grid.{k}"); }
    let want = [v["zhash"][0].as_u64().unwrap() as u32, v["zhash"][1].as_u64().unwrap() as u32];
    assert_eq!(hashes(&f32_bytes(&g.z)), want, "grid bytes differ from the JavaScript's");
    g
}
