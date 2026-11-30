//! The host against the REAL pack on disk (`v2/pack`, from `sbmm-pack`): a
//! job is stepped, the files it asks for are read from the pack's folder and
//! handed over, and the answer is held against the survey's own rasters read
//! straight from the repository. With no pack built the tests say so and pass:
//! CI runs them after it has built one.

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use sbmm_compute::{Host, Step};
use std::path::PathBuf;

fn pack() -> Option<PathBuf> {
    let p = support::repo().join("v2/pack/http");
    if p.join("boot.bin").exists() {
        Some(p)
    } else {
        eprintln!("no pack at {}: build it (cargo run --release -p sbmm-pack -- .. pack <date>) to run this", p.display());
        None
    }
}

fn host(pack: &PathBuf) -> Host {
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let manifest = entries.iter().find(|e| e.0 == "manifest").expect("the bundle opens with the manifest").1;
    Host::new(std::str::from_utf8(manifest).unwrap()).unwrap()
}

/// Step a job to its end, fetching what it asks for. Answers the result and how many files it took.
fn run(h: &mut Host, pack: &PathBuf, job: &str) -> (serde_json::Value, usize) {
    let id = h.start(job).unwrap();
    let mut files = 0;
    for _ in 0..10_000 {
        match h.step(id) {
            Step::Need(names) => {
                assert!(!names.is_empty(), "a step that needs nothing must not say it needs something");
                for n in names {
                    h.put(&n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap();
                    files += 1;
                }
            }
            Step::More => {}
            Step::Done(v) => {
                h.end(id);
                return (v, files);
            }
            Step::Fail(why) => panic!("{job}: {why}"),
        }
    }
    panic!("{job}: never finished");
}

#[test]
fn the_elevation_at_a_point_is_the_survey_s_own() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let stack = support::stack();
    // a point with ground on each grid alone: the 1-ft mine grid, the 1-ft residential grid
    // west of it, and the 2-ft site grid outside both
    let only = |name: &str, others: &[&str]| -> (f64, f64) {
        let g = support::dem(name);
        (0..g.h as i64 - 1)
            .step_by(97)
            .flat_map(|j| (0..g.w as i64 - 1).step_by(89).map(move |i| (i, j)))
            .map(|(i, j)| (g.x0 + (i as f64 + 0.3) * g.cell, g.y0 + (j as f64 + 0.7) * g.cell))
            .find(|&(x, y)| g.at(x, y).is_finite() && others.iter().all(|o| !support::dem(o).inside(x, y)))
            .unwrap_or_else(|| panic!("no ground on {name} alone"))
    };
    for (name, others, cell) in [("dem_abp", &[][..], 1.0), ("dem_res", &["dem_abp"][..], 1.0), ("dem_site", &["dem_abp", "dem_res"][..], 2.0)] {
        let (x, y) = only(name, others);
        let (r, files) = run(&mut h, &pack, &format!(r#"{{"kind":"elev","x":{x},"y":{y}}}"#));
        let want = sbmm_kernels::job::elev(stack, x, y);
        assert!((r["z"].as_f64().unwrap() - want).abs() < 1e-6, "{name} at {x},{y}: {} against the raster's {want}", r["z"]);
        assert_eq!(r["cell"].as_f64().unwrap(), cell, "{name} at {x},{y}: read off the finest grid with ground there");
        assert!((1..=12).contains(&files), "{files} files for one point");
    }
    let (r, _) = run(&mut h, &pack, r#"{"kind":"elev","x":6360000.0,"y":2120000.0}"#);
    assert!(r["z"].is_null(), "off the survey there is no elevation: {r}");
    // asked again, the tiles are in hand: nothing is fetched
    let (x, y) = only("dem_abp", &[]);
    let (_, files) = run(&mut h, &pack, &format!(r#"{{"kind":"elev","x":{x},"y":{y}}}"#));
    assert_eq!(files, 0);
}

#[test]
fn a_job_that_is_not_one_is_refused_by_name() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    assert!(h.start(r#"{"kind":"tea"}"#).unwrap_err().contains("no such job"));
    assert!(h.start(r#"{"kind":"elev","x":1}"#).unwrap_err().contains("no y"));
    assert_eq!(h.step(99), Step::Fail("no such job".into()));
}
