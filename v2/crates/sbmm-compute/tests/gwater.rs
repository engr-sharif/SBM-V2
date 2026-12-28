//! The water table against the real pack: the rounds there are, and the
//! surface of one held against the source's own readings, read here again.

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use base64::Engine as _;
use sbmm_compute::{Host, Step};
use serde_json::Value;

fn answer(jobs: &[&str]) -> Option<Vec<Result<Value, String>>> {
    let p = support::repo().join("v2/pack/http");
    let boot = std::fs::read(p.join("boot.bin")).ok()?;
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let mut h = Host::new(std::str::from_utf8(entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap()).unwrap();
    Some(
        jobs.iter()
            .map(|job| {
                let id = h.start(job).unwrap();
                loop {
                    match h.step(id) {
                        Step::Need(names) => names.iter().for_each(|n| h.put(n, &std::fs::read(p.join(format!("{n}.bin"))).unwrap()).unwrap()),
                        Step::More => {}
                        Step::Done(v) => return Ok(v),
                        Step::Fail(why) => return Err(why),
                    }
                }
            })
            .collect(),
    )
}

/// The source: the wells with their readings, as the script in `tools/` wrote them.
fn source() -> Value {
    serde_json::from_str(&std::fs::read_to_string(support::repo().join("data/v2/gwater.json")).unwrap()).unwrap()
}

#[test]
fn the_rounds_and_a_surface_are_the_readings_of_the_source() {
    let Some(a) = answer(&[r#"{"kind":"gwater"}"#]) else {
        eprintln!("no pack: skipped");
        return;
    };
    let all = a[0].as_ref().unwrap();
    let rounds = all["rounds"].as_array().unwrap();
    assert_eq!((rounds.len(), all["least"].as_u64(), all["of"].as_u64()), (62, Some(25), Some(135)));
    assert!(rounds.iter().all(|r| r["used"].as_u64().unwrap() >= 25 && r["used"].as_u64() <= r["read"].as_u64() && r["error"][0].as_f64().unwrap() < 3.0));
    let last = rounds.last().unwrap();
    // 29 September to 2 October 2025: seventy-four wells with a level, the most of any
    assert_eq!((last["from"].as_i64(), last["to"].as_i64(), last["read"].as_u64()), (Some(20360), Some(20363), Some(74)));

    let k = last["round"].as_u64().unwrap();
    let r = answer(&[&format!(r#"{{"kind":"gwater","round":{k}}}"#), r#"{"kind":"gwater","round":0}"#, r#"{"kind":"gwater","round":9999}"#]).unwrap();
    assert!(r[1].as_ref().unwrap_err().contains("25 are needed"), "{:?}", r[1]);
    assert!(r[2].is_err());
    let t = r[0].as_ref().unwrap();
    let src = source();
    let wells = src["wells"].as_array().unwrap();
    let (nx, ny) = (all["lattice"]["nx"].as_u64().unwrap() as usize, all["lattice"]["ny"].as_u64().unwrap() as usize);
    let (x0, y0, cell) = (all["lattice"]["x0"].as_f64().unwrap(), all["lattice"]["y0"].as_f64().unwrap(), all["lattice"]["cell"].as_f64().unwrap());
    let b64 = &base64::engine::general_purpose::STANDARD;
    let z: Vec<f32> = b64.decode(t["z"].as_str().unwrap()).unwrap().chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    let fade = b64.decode(t["fade"].as_str().unwrap()).unwrap();
    assert_eq!((z.len(), fade.len()), (nx * ny, nx * ny));
    // every level it is held to is the reading of that well on those days, and the surface at the well is that level
    let (mut worst, mut far) = (0.0f64, 0);
    for (i, level) in t["used"].as_array().unwrap().iter().zip(t["level"].as_array().unwrap()) {
        let w = &wells[i.as_u64().unwrap() as usize];
        let read = w["levels"].as_array().unwrap().iter().rfind(|l| (20360..=20363).contains(&l[0].as_i64().unwrap()) && l[2].is_number()).unwrap();
        assert_eq!(read[2], *level, "{}", w["id"]);
        let (i, j) = (((w["x"].as_f64().unwrap() - x0) / cell).round() as usize, ((w["y"].as_f64().unwrap() - y0) / cell).round() as usize);
        let off = (z[j * nx + i] as f64 - level.as_f64().unwrap()).abs();
        worst = worst.max(off);
        far += (off > 1.0) as usize;
        assert!(fade[j * nx + i] > 200, "{} is on the surface", w["id"]);
    }
    assert!(worst < 3.0 && far <= 4, "the surface is {worst:.2} ft off a well, more than a foot at {far}");
    // the impoundment is held to its logger and the lake to its gauge, each at a level it was read to stand at about those days
    let held = |n: &str| t["held"].as_array().unwrap().iter().find(|h| h["name"] == n).unwrap()["z"].as_f64().unwrap();
    assert_eq!(t["held"].as_array().unwrap().len(), 2);
    assert!((held("Herman Impoundment") - 1336.02).abs() < 0.03 && (held("Clear Lake") - 1323.82).abs() < 0.03, "{}", t["held"]);
    // the water goes to the lake: the wells by the shore stand over it, and what leaves the impoundment comes to it. The
    // overview says the same of the round as the round does
    let over = rounds.last().unwrap();
    let beside: Vec<f64> = t["beside"].as_array().unwrap().iter().map(|b| b[1].as_f64().unwrap()).collect();
    assert!(beside.len() >= 12 && beside.iter().filter(|b| **b > 0.16).count() * 5 >= beside.len() * 4, "{beside:?}");
    assert_eq!((over["lake"].as_f64(), over["hi"].as_f64(), over["shore"].as_u64()), (Some(held("Clear Lake")), Some(held("Herman Impoundment")), Some(beside.len() as u64)));
    let ways = t["flow"]["ways"].as_array().unwrap();
    let from_rim: Vec<&Value> = ways.iter().filter(|w| w["rim"] == true).collect();
    assert!(from_rim.len() >= 3 && from_rim.iter().any(|w| w["to"] == "Clear Lake"), "{} ways, {} from the impoundment", ways.len(), from_rim.len());
    for w in ways {
        let p: Vec<[f64; 3]> = w["p"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap()]).collect();
        assert!(p.len() > 1 && p.windows(2).all(|q| q[1][2] <= q[0][2] + 0.011), "a way goes up: {w}");
    }
    // a level of the impoundment handed over with a job, for a round it was not read on, is what that round is held to;
    // and it is gone with the next job that has none
    let blank = rounds.iter().find(|r| r["hi"].is_null()).expect("December 2007: it was not read from August to January");
    let (n, d) = (blank["round"].as_u64().unwrap(), blank["from"].as_i64().unwrap());
    let r = answer(&[&format!(r#"{{"kind":"gwater","round":{n},"read":[[{d},1337.25]]}}"#), &format!(r#"{{"kind":"gwater","round":{n}}}"#)]).unwrap();
    let high = |t: &Result<Value, String>| t.as_ref().unwrap()["held"].as_array().unwrap().iter().find(|h| h["name"] == "Herman Impoundment").map(|h| (h["z"].as_f64().unwrap(), h["by"].as_str().unwrap().to_string()));
    assert_eq!((high(&r[0]), high(&r[1])), (Some((1337.25, "a reading added on this computer".into())), None));
    let mut by = std::collections::HashMap::new();
    for r in rounds.iter().step_by(6) {
        let (k, a, b) = (r["round"].as_u64().unwrap(), r["from"].as_i64().unwrap(), r["to"].as_i64().unwrap());
        let old = answer(&[&format!(r#"{{"kind":"gwater","round":{k}}}"#)]).unwrap();
        let old = old[0].as_ref().unwrap();
        for h in old["held"].as_array().unwrap() {
            *by.entry(h["name"].as_str().unwrap().to_string()).or_insert(0) += 1;
            let w = src["waters"].as_array().unwrap().iter().find(|w| w["name"] == h["name"]).unwrap();
            let near: Vec<f64> = w["levels"].as_array().unwrap().iter().filter(|l| (a - 62..=b + 62).contains(&l[0].as_i64().unwrap())).map(|l| l[1].as_f64().unwrap()).collect();
            let (lo, hi) = near.iter().fold((f64::MAX, f64::MIN), |(p, q), v| (p.min(*v), q.max(*v)));
            let z = h["z"].as_f64().unwrap();
            assert!(near.is_empty() || (z >= lo - 0.006 && z <= hi + 0.006), "{h} on {a}: {lo} to {hi}");
        }
    }
    assert!(by["Clear Lake"] >= 5 && by["Herman Impoundment"] >= 4, "{by:?}");
    // nothing over the ground, nothing under open water, nothing far from a well
    let ground = sbmm_core::surface::Surface::decode(&{
        let p = support::repo().join("v2/pack/http");
        let boot = std::fs::read(p.join("boot.bin")).unwrap();
        let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
        let m = sbmm_core::pack::Manifest::from_json(std::str::from_utf8(entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap()).unwrap();
        std::fs::read(p.join(format!("{}.bin", m.chunks["g/gwground"].1))).unwrap()
    })
    .unwrap();
    for j in 0..ny {
        for i in 0..nx {
            let g = ground.z(i, j);
            assert!(g.is_nan() || z[j * nx + i] <= g + 1e-3);
            assert!(fade[j * nx + i] == 0 || !g.is_nan());
        }
    }
    let at = |x: f64, y: f64| fade[((y - y0) / cell).round() as usize * nx + ((x - x0) / cell).round() as usize];
    assert_eq!(at(6_372_350.0, 2_127_650.0), 0, "the impoundment");
    // the contours named are contours: the surface there is that level
    let marks = t["marks"].as_array().unwrap();
    assert!(marks.len() >= 6);
    for m in marks {
        let (fx, fy) = ((m[0].as_f64().unwrap() - x0) / cell, (m[1].as_f64().unwrap() - y0) / cell);
        let (i, j) = (fx as usize, fy as usize);
        let q = |a: usize, b: usize| z[b * nx + a] as f64;
        let (u, v) = (fx - i as f64, fy - j as f64);
        let here = (q(i, j) * (1.0 - u) + q(i + 1, j) * u) * (1.0 - v) + (q(i, j + 1) * (1.0 - u) + q(i + 1, j + 1) * u) * v;
        assert!((here - m[2].as_f64().unwrap()).abs() < 1.2, "{m}: {here}");
    }
    eprintln!("{} · {} · marks {}", t["rows"], t["error_without"], marks.len());
}

/// What the surfaces say of the way the water goes, round by round: printed, to be looked at.
#[test]
#[ignore]
fn the_way_it_goes() {
    let Some(a) = answer(&[r#"{"kind":"gwater"}"#]) else { return };
    let rounds: Vec<u64> = a[0].as_ref().unwrap()["rounds"].as_array().unwrap().iter().map(|r| r["round"].as_u64().unwrap()).collect();
    let jobs: Vec<String> = rounds.iter().map(|k| format!(r#"{{"kind":"gwater","round":{k}}}"#)).collect();
    for t in answer(&jobs.iter().map(String::as_str).collect::<Vec<_>>()).unwrap() {
        let t = t.unwrap();
        let day = |k: &str| t[k].as_i64().unwrap();
        println!("{} share {:.2} rim {} ways {} beside {} held {} to {}", 1970.0 + day("from") as f64 / 365.25, t["flow"]["lake_share"].as_f64().unwrap_or(-1.0), t["flow"]["rim"], t["flow"]["ways"].as_array().unwrap().len(), t["beside"].as_array().unwrap().iter().map(|b| format!("{:.1}", b[1].as_f64().unwrap())).collect::<Vec<_>>().join(","), t["held"].as_array().unwrap().iter().map(|h| format!("{} {}", h["name"].as_str().unwrap().split(' ').next().unwrap(), h["z"])).collect::<Vec<_>>().join(" "), t["flow"]["to"]);
    }
}
