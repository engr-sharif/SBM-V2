//! `demRasterRGBA` (`runJob` kind `"raster"`) against the current app's
//! harness section `secRaster` in `test/kernels.mjs` (call site
//! `js/analysis.js` `demRaster`), with the same numbers and tolerances. The
//! kernel returns colours, so numbers are read back out of them the way the
//! harness reads them: a black-to-white ramp fixes a value to one part in 255
//! and a 64-tooth sawtooth over the same domain is a vernier 64 times finer.
//!
//! And (ignored unless `SBMM_JS_REF_TREES` names a file) the JavaScript
//! reference identity: every raster `tests/support/trees_ref.mjs` painted,
//! compared byte for byte (whole, or by two hashes of all the bytes and a
//! sample, for the big ones).
//!
//! node v2/crates/sbmm-kernels/tests/support/trees_ref.mjs /tmp/trees_ref.json
//! SBMM_JS_REF_TREES=/tmp/trees_ref.json cargo test -p sbmm-kernels --release --test raster -- --ignored --nocapture

mod support;
#[path = "support/named.rs"]
mod named;

use named::{grid_of, hashes, raster_named, sub_grid};
use sbmm_kernels::job::grid_spec;
use sbmm_kernels::{raster, Grid, RasterJob, RasterKind};
use serde_json::Value;
use support::check;

const COARSE: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [255.0, 255.0, 255.0]];

fn sawtooth(n: usize) -> Vec<[f64; 3]> {
    (0..=n).map(|k| if k % 2 == 1 { [255.0; 3] } else { [0.0; 3] }).collect()
}

fn clamp(v: f64, a: f64, b: f64) -> f64 { if v < a { a } else if v > b { b } else { v } }

/// The harness's `vernier(rCoarse, rFine, n)`: t in [0, 1] of the kernel's
/// domain from the coarse and the sawtooth pixel.
fn vernier(rc: u8, rf: u8, n: usize) -> f64 {
    let tc = rc as f64 / 255.0;
    let nf = n as f64;
    let k = clamp((tc * nf).floor(), 0.0, nf - 1.0);
    let u_of = |kk: f64| if (kk as i64) % 2 == 1 { 1.0 - rf as f64 / 255.0 } else { rf as f64 / 255.0 };
    let t = (k + u_of(k)) / nf;
    let (mut best, mut bd) = (t, (t - tc).abs());
    for kk in [k - 1.0, k + 1.0] {
        if kk < 0.0 || kk >= nf { continue; }
        let tt = (kk + u_of(kk)) / nf;
        if (tt - tc).abs() < bd { bd = (tt - tc).abs(); best = tt; }
    }
    best
}

/// The harness's `hueOf`: RGB to hue in degrees, from the HSL definition.
fn hue_of(r: u8, g: u8, b: u8) -> f64 {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    if d < 1e-12 { return f64::NAN; }
    let mut h = if mx == r { ((g - b) / d) % 6.0 } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    h *= 60.0;
    if h < 0.0 { h + 360.0 } else { h }
}

fn job(kind: RasterKind, ramp: &[[f64; 3]], zlo: f64, zhi: f64, alpha: f64) -> RasterJob {
    RasterJob { stride: 1, alpha, kind, ramp: ramp.to_vec(), zlo, zhi, nan_color: None }
}

/// `T.synthGrid(...)`, values stored as Float32.
fn synth(x0: f64, y0: f64, cell: f64, w: usize, h: usize, f: impl Fn(f64, f64) -> f64) -> Grid {
    let mut z = vec![0f32; w * h];
    for j in 0..h { for i in 0..w { z[j * w + i] = f(x0 + i as f64 * cell, y0 + j as f64 * cell) as f32; } }
    Grid::whole(x0, y0, cell, w, h, z)
}

#[test]
fn sec_raster_plane() {
    // a 10 % grade facing 135 deg; dz/dx = 0.10 sin 135, dz/dy = 0.10 cos 135
    let (gg, a) = (0.10f64, 135.0f64.to_radians());
    let (gx, gy) = (gg * a.sin(), gg * a.cos());
    let plane = synth(6371000.0, 2128000.0, 1.0, 200, 200,
                      |x, y| 1400.0 + gx * (x - 6371000.0) + gy * (y - 2128000.0));
    const NT: usize = 64;
    let c = raster(&plane, &job(RasterKind::Slope, &COARSE, 0.0, 1.0, 255.0)).unwrap();
    let f = raster(&plane, &job(RasterKind::Slope, &sawtooth(NT), 0.0, 1.0, 255.0)).unwrap();
    assert_eq!((c.w, c.h), (200, 200), "raster size");
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for j in 1..c.h - 1 {
        for i in 1..c.w - 1 {
            let k = (j * c.w + i) * 4;
            let t = vernier(c.rgba[k], f.rgba[k], NT);
            let pct = (t * 45.0).to_radians().tan() * 100.0;
            lo = lo.min(pct);
            hi = hi.max(pct);
        }
    }
    check("slope, min inside the border", lo, 10.0, 0.05);
    check("slope, max inside the border", hi, 10.0, 0.05);
    let te = vernier(c.rgba[0], f.rgba[0], NT);
    let edge = (te * 45.0).to_radians().tan() * 100.0;
    println!("  corner cell (clamped): {edge:.2} %");
    assert!((edge - 10.0).abs() > 0.5, "the clamped corner differs from the interior");

    let asp = raster(&plane, &job(RasterKind::Aspect, &[], 0.0, 1.0, 255.0)).unwrap();
    let ka = ((asp.h >> 1) * asp.w + (asp.w >> 1)) * 4;
    check("aspect at the centre", hue_of(asp.rgba[ka], asp.rgba[ka + 1], asp.rgba[ka + 2]), 135.0, 0.5);
}

#[test]
fn sec_raster_real() {
    // hypso over a real 600 x 600 ft window of dem_abp
    let abp = raster_named("dem_abp");
    let bbox = [6371200.0, 2128600.0, 6371800.0, 2129200.0];
    let win = sub_grid(abp, bbox);
    let (mut wlo, mut whi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &v in &win.z { if !v.is_nan() { wlo = wlo.min(v as f64); whi = whi.max(v as f64); } }
    let read_back = |zlo: f64, zhi: f64| {
        let r = raster(&win, &job(RasterKind::Hypso, &COARSE, zlo, zhi, 255.0)).unwrap();
        let (mut mn, mut mx) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in 0..r.w * r.h {
            if r.rgba[p * 4 + 3] == 0 { continue; }
            let z = zlo + (r.rgba[p * 4] as f64 / 255.0) * (zhi - zlo);
            mn = mn.min(z);
            mx = mx.max(z);
        }
        (mn, mx)
    };
    let q = (whi - wlo) / 255.0;
    let (c0, c1) = read_back(wlo, whi);
    let (f0, _) = read_back(c0 - 2.0 * q, c0 + 2.0 * q);
    let (_, f1) = read_back(c1 - 2.0 * q, c1 + 2.0 * q);
    let step = 0.02; // dem_abp.json "step"
    check("hypso min = window z min", f0, wlo, step);
    check("hypso max = window z max", f1, whi, step);

    // the same window as a WINDOW of dem_abp paints the same bytes
    let spec = grid_spec(abp, Some(bbox), 0).unwrap();
    let ra = raster(&win, &job(RasterKind::Slope, &COARSE, 0.0, 1.0, 255.0)).unwrap();
    let rb = raster(&spec, &job(RasterKind::Slope, &COARSE, 0.0, 1.0, 255.0)).unwrap();
    assert_eq!((ra.w, ra.h), (rb.w, rb.h));
    let off = ra.rgba.iter().zip(&rb.rgba).filter(|(a, b)| a != b).count();
    println!("  windowed spec = standalone sub-grid (slope): {off} bytes differ ({}x{} from window {}/{})",
             rb.w, rb.h, spec.i0, spec.j0);
    assert_eq!(off, 0);

    // NoData stays transparent
    let site = raster_named("dem_site");
    let lake = sub_grid(site, [6368900.0, 2125200.0, 6369500.0, 2125800.0]);
    let lr = raster(&lake, &job(RasterKind::Hypso, &COARSE, 1300.0, 1400.0, 200.0)).unwrap();
    let nan = lake.z.iter().filter(|v| v.is_nan()).count();
    let opaque = (0..lr.w * lr.h).filter(|&p| lr.rgba[p * 4 + 3] != 0).count();
    println!("  NoData stays transparent: {} transparent, {nan} NoData cells", lr.w * lr.h - opaque);
    assert_eq!(lr.w * lr.h - opaque, nan);
}

// ---------------------------------------------------------------- identity ---

fn kind_of(s: &str) -> RasterKind {
    match s { "slope" => RasterKind::Slope, "aspect" => RasterKind::Aspect, "hypso" => RasterKind::Hypso, _ => RasterKind::Canopy }
}
fn rgb_of(v: &Value) -> [f64; 3] { [v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap()] }

fn job_of(v: &Value) -> RasterJob {
    let nf = |k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    RasterJob {
        stride: v["stride"].as_u64().unwrap_or(0) as usize,
        alpha: nf("alpha"),
        kind: kind_of(v["kind"].as_str().unwrap()),
        ramp: v["ramp"].as_array().map_or(Vec::new(), |a| a.iter().map(rgb_of).collect()),
        zlo: nf("zlo"),
        zhi: nf("zhi"),
        nan_color: if v["nanColor"].is_array() { Some(rgb_of(&v["nanColor"])) } else { None },
    }
}

/// The bytes against what the generator wrote: whole, or hashes and a
/// sample. Returns (bytes compared, first difference).
fn same_bytes(rust: &[u8], js: &Value) -> (usize, Option<String>) {
    if let Some(a) = js.as_array() {
        if a.len() != rust.len() { return (0, Some(format!("length rust {} js {}", rust.len(), a.len()))); }
        for (i, (r, j)) in rust.iter().zip(a).enumerate() {
            if *r as u64 != j.as_u64().unwrap() { return (i, Some(format!("byte {i}: rust {r} js {j}"))); }
        }
        return (rust.len(), None);
    }
    let n = js["n"].as_u64().unwrap() as usize;
    if n != rust.len() { return (0, Some(format!("length rust {} js {n}", rust.len()))); }
    for (q, j) in js["sample"].as_array().unwrap().iter().enumerate() {
        let i = q * 997;
        if rust[i] as u64 != j.as_u64().unwrap() { return (q, Some(format!("byte {i}: rust {} js {j}", rust[i]))); }
    }
    let want = [js["hash"][0].as_u64().unwrap() as u32, js["hash"][1].as_u64().unwrap() as u32];
    let got = hashes(rust);
    if got != want { return (0, Some(format!("hashes rust {got:?} js {want:?}"))); }
    (rust.len(), None)
}

#[test]
#[ignore = "needs SBMM_JS_REF_TREES: the output of tests/support/trees_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_TREES").expect("set SBMM_JS_REF_TREES");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("reference file")).expect("json");
    let cases = doc["rasters"].as_array().expect("rasters");
    let (mut total, mut failed) = (0usize, 0usize);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let g = grid_of(&case["grid"]);
        let got = raster(&g, &job_of(&case["job"]));
        let (n, bad) = match (&got, case.get("error")) {
            (Err(_), Some(_)) => (1, None),
            (Ok(r), None) => {
                let res = &case["result"];
                if r.w as u64 != res["W"].as_u64().unwrap() || r.h as u64 != res["H"].as_u64().unwrap() {
                    (0, Some(format!("size rust {}x{} js {}x{}", r.w, r.h, res["W"], res["H"])))
                } else { same_bytes(&r.rgba, &res["rgba"]) }
            }
            (Ok(_), Some(js)) => (0, Some(format!("rust succeeded, js threw {js}"))),
            (Err(e), None) => (0, Some(format!("rust failed ({}), js succeeded", e.0))),
        };
        total += n;
        println!("  {}  {:<40} {:>9} bytes{}", if bad.is_none() { "SAME" } else { "DIFF" }, name, n,
                 match &got { Ok(r) => format!(", {}x{}", r.w, r.h), Err(_) => ", error (both)".into() });
        if let Some(b) = bad { println!("      {b}"); failed += 1; }
    }
    println!("raster identity: {} cases, {} bytes, {} cases differ", cases.len(), total, failed);
    assert_eq!(failed, 0);
}
