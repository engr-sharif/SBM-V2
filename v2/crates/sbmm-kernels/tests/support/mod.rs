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
