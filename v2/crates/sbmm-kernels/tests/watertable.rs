//! The water table: which wells it is held to, the surface through them, and
//! its leave-one-out error — against arithmetic that can be checked by hand,
//! against the same system solved again without the shortcut, and on the
//! site's own readings.

use sbmm_kernels::watertable::*;

fn well(x: f64, y: f64, top: f64, foot: f64) -> Well {
    Well { x, y, top: Some(top), foot: Some(foot) }
}

#[test]
fn a_well_is_of_the_shallow_unit_by_its_screen_and_the_water_in_it() {
    let w = [well(0.0, 0.0, 90.0, 80.0), well(0.0, 0.0, 74.9, 60.0), Well { x: 0.0, y: 0.0, top: None, foot: None }, well(0.0, 0.0, 90.0, 80.0)];
    let u = unit(&w, &[Some(100.0), Some(100.0), Some(100.0), None]);
    assert_eq!(u[0], None);
    assert!(matches!(u[1], Some(Out::Deep(d)) if (d - 25.1).abs() < 1e-9));
    assert_eq!((u[2], u[3]), (Some(Out::NoScreen), Some(Out::NoScreen)));
}

#[test]
fn a_round_uses_the_shallowest_screen_of_a_nest_that_has_water_in_it() {
    // a nest of two, a well by itself, and one whose water is at the foot of its screen
    let w = [well(0.0, 0.0, 90.0, 80.0), well(10.0, 0.0, 70.0, 60.0), well(500.0, 0.0, 90.0, 80.0), well(900.0, 0.0, 90.0, 80.0)];
    let u = vec![None; 4];
    let said = choose(&w, &u, &[Some(85.0), Some(84.0), Some(86.0), Some(80.9)]);
    assert_eq!(said, vec![Some(None), Some(Some(Out::Nested(0))), Some(None), Some(Some(Out::Sump))]);
    // the shallow one dry: the deeper one stands for the nest
    let said = choose(&w, &u, &[None, Some(84.0), Some(86.0), Some(81.5)]);
    assert_eq!(said, vec![None, Some(None), Some(None), Some(None)]);
    // the shallow one at the foot of its screen: the same
    assert_eq!(choose(&w, &u, &[Some(80.5), Some(79.0), None, None])[..2], [Some(Some(Out::Sump)), Some(None)]);
    // water that stands far over the deeper screen's is perched, and the deeper one is used
    let said = choose(&w, &u, &[Some(88.0), Some(65.0), None, None]);
    assert_eq!(said[1], Some(None));
    assert!(matches!(said[0], Some(Some(Out::Perched(1, d))) if (d - 23.0).abs() < 1e-9));
}

/// A small lattice of wells with levels on a gentle slope and a mound.
fn field() -> Vec<Held> {
    let mut v = Vec::new();
    for i in 0..5 {
        for j in 0..4 {
            let (x, y) = (i as f64 * 310.0 + (j as f64 * 37.0) % 90.0, j as f64 * 280.0 + (i as f64 * 53.0) % 70.0);
            v.push(Held { x, y, z: 1330.0 + x * 0.01 - y * 0.004 + 6.0 * (-((x - 600.0).powi(2) + (y - 400.0).powi(2)) / 9.0e4).exp() });
        }
    }
    v
}

#[test]
fn the_surface_passes_the_wells_and_a_level_table_is_level() {
    let h = field();
    // read at a lattice whose nodes are the wells, one well a lattice
    for q in &h {
        let t = surface(&h, h.len(), Lattice { x0: q.x, y0: q.y, cell: 1.0, nx: 1, ny: 1 }, 50.0).unwrap();
        assert!((t.z[0] as f64 - q.z).abs() < 0.6, "{} for {}", t.z[0], q.z);
        assert!(t.near[0] == 0.0 && t.inside[0]);
    }
    let flat: Vec<Held> = h.iter().map(|q| Held { z: 1330.25, ..*q }).collect();
    let t = surface(&flat, flat.len(), Lattice { x0: -500.0, y0: -500.0, cell: 100.0, nx: 25, ny: 20 }, 200.0).unwrap();
    assert!(t.z.iter().all(|z| (*z - 1330.25).abs() < 1e-3));
}

#[test]
fn the_surface_is_the_kriging_system_solved_again_node_by_node() {
    // the same predictor written the long way: solve for the weights at a place, then weigh the levels
    let h = field();
    let n = h.len();
    let c = |d: f64| if d < 1e-6 { 1.0 } else { (1.0 - NUGGET) * (-3.0 * d / RANGE_FT).exp() };
    let read = |x: f64, y: f64, of: &[Held]| {
        let n = of.len();
        let mut m = vec![vec![0.0; n + 2]; n + 1];
        for i in 0..n {
            for j in 0..n {
                m[i][j] = c((of[i].x - of[j].x).hypot(of[i].y - of[j].y));
            }
            m[i][n] = 1.0;
            m[n][i] = 1.0;
            m[i][n + 1] = c((of[i].x - x).hypot(of[i].y - y).max(1e-3));
        }
        m[n][n + 1] = 1.0;
        for k in 0..=n {
            let p = (k..=n).max_by(|a, b| m[*a][k].abs().total_cmp(&m[*b][k].abs())).unwrap();
            m.swap(k, p);
            for r in 0..=n {
                if r != k {
                    let f = m[r][k] / m[k][k];
                    for q in k..n + 2 {
                        m[r][q] -= f * m[k][q];
                    }
                }
            }
        }
        (0..n).map(|i| m[i][n + 1] / m[i][i] * of[i].z).sum::<f64>()
    };
    let at = Lattice { x0: -100.0, y0: -80.0, cell: 170.0, nx: 9, ny: 7 };
    let t = surface(&h, n, at, 120.0).unwrap();
    for j in 0..at.ny {
        for i in 0..at.nx {
            let want = read(at.x0 + i as f64 * at.cell, at.y0 + j as f64 * at.cell, &h);
            assert!((t.z[j * at.nx + i] as f64 - want).abs() < 2e-3, "{} {want}", t.z[j * at.nx + i]);
        }
    }
    // and each well left out is each well left out
    let quick = leave_one_out(&h, n).unwrap();
    for i in 0..n {
        let rest: Vec<Held> = h.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, q)| *q).collect();
        let long = read(h[i].x, h[i].y, &rest) - h[i].z;
        assert!((quick[i] - long).abs() < 1e-6, "{i}: {} {long}", quick[i]);
    }
}

#[test]
fn it_is_drawn_inside_the_wells_hull_and_the_margin_and_no_further() {
    let h = [[0.0, 0.0], [1000.0, 0.0], [1000.0, 800.0], [0.0, 800.0], [500.0, 400.0]].map(|p| Held { x: p[0], y: p[1], z: 10.0 });
    let at = Lattice { x0: -400.0, y0: -400.0, cell: 50.0, nx: 37, ny: 33 };
    let t = surface(&h, 5, at, 200.0).unwrap();
    for j in 0..at.ny {
        for i in 0..at.nx {
            let (x, y) = (at.x0 + i as f64 * 50.0, at.y0 + j as f64 * 50.0);
            let (dx, dy) = ((x - 1000.0f64).max(-x).max(0.0), (y - 800.0f64).max(-y).max(0.0));
            assert_eq!(t.inside[j * at.nx + i], dx.hypot(dy) <= 200.0, "{x} {y}");
        }
    }
    assert_eq!(hull(&h.map(|q| [q.x, q.y])).len(), 4);
    // open water holds the surface and widens nothing
    let mut more = h.to_vec();
    more.push(Held { x: 1900.0, y: 400.0, z: 12.0 });
    let u = surface(&more, 5, at, 200.0).unwrap();
    assert_eq!(u.inside, t.inside);
    assert_eq!(u.near, t.near);
    assert!(u.z[16 * 37 + 27] > 10.05, "it is pulled up towards the water");
    assert!(surface(&h[..3], 3, at, 200.0).is_none() && surface(&more, 2, at, 200.0).is_none());
}

#[test]
fn the_error_is_said_in_three_numbers() {
    let e = error(&[1.0, -2.0, 3.0, -4.0, 0.0]).unwrap();
    assert!((e[0] - 2.0).abs() < 1e-12 && (e[1] - 3.6).abs() < 1e-12 && (e[2] - 6f64.sqrt()).abs() < 1e-12);
    assert!(error(&[]).is_none());
    assert_eq!((median(&[3.0, 1.0, 2.0]), median(&[4.0, 1.0]), median(&[])), (Some(2.0), Some(2.5), None));
}

/// The site: its wells and readings as the repository has them.
type Site = (Vec<String>, Vec<Well>, Vec<Vec<(i64, f64)>>, Vec<(i64, i64)>);
fn site() -> Option<Site> {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/v2/gwater.json");
    let Ok(text) = std::fs::read_to_string(p) else {
        eprintln!("no {p}: skipped");
        return None;
    };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let (mut ids, mut wells, mut levels) = (Vec::new(), Vec::new(), Vec::new());
    for w in v["wells"].as_array().unwrap() {
        let g = w["ground"].as_f64();
        let at = |k: &str| Some(g? - w[k].as_f64()?);
        ids.push(w["id"].as_str().unwrap().to_string());
        wells.push(Well { x: w["x"].as_f64().unwrap(), y: w["y"].as_f64().unwrap(), top: at("top"), foot: at("bot") });
        levels.push(w["levels"].as_array().unwrap().iter().filter_map(|l| Some((l[0].as_i64()?, l[2].as_f64()?))).collect());
    }
    let rounds = v["rounds"].as_array().unwrap().iter().map(|r| (r[0].as_i64().unwrap(), r[1].as_i64().unwrap())).collect();
    Some((ids, wells, levels, rounds))
}

#[test]
fn on_the_site_the_shallow_unit_stands_apart_and_a_round_reads_its_own_wells_to_a_foot_or_two() {
    let Some((ids, wells, levels, rounds)) = site() else { return };
    let usual: Vec<Option<f64>> = levels.iter().map(|l| median(&l.iter().map(|q| q.1).collect::<Vec<_>>())).collect();
    let u = unit(&wells, &usual);
    // the rule falls in a gap: no screen begins between 24 and 36 ft below the water
    let mut deep: Vec<f64> = wells.iter().zip(&usual).filter_map(|(w, z)| Some((*z)? - w.top?)).collect();
    deep.sort_by(f64::total_cmp);
    let gap = deep.windows(2).find(|p| p[0] <= DEEP_FT && p[1] > DEEP_FT).unwrap();
    assert!(gap[0] < 24.0 && gap[1] > 36.0, "{gap:?}");
    let of = |id: &str| ids.iter().position(|i| i == id).unwrap();
    for id in ["MW-13", "MW-06", "MW-24S", "MW-31S", "MW-31D", "PZ-42", "PW-37"] {
        assert_eq!(u[of(id)], None, "{id}");
    }
    for id in ["MW-03D", "MW-11I", "MW-17D", "MW-20D", "SB-8D", "MW-16I", "MW-37"] {
        assert!(matches!(u[of(id)], Some(Out::Deep(_))), "{id}");
    }
    let (mut n, mut pooled, mut worst) = (0, Vec::new(), 0.0f64);
    let mut last = 0;
    for (a, b) in &rounds {
        let level: Vec<Option<f64>> = levels.iter().map(|l| l.iter().rfind(|q| q.0 >= *a && q.0 <= *b).map(|q| q.1)).collect();
        let said = choose(&wells, &u, &level);
        let held: Vec<Held> = (0..wells.len()).filter(|i| said[*i] == Some(None)).map(|i| Held { x: wells[i].x, y: wells[i].y, z: level[i].unwrap() }).collect();
        // whatever the round, the hill's shallow water is not in the same surface as the deeper screen beside it
        if level[of("MW-31S")].is_some() && level[of("MW-31D")].is_some() {
            assert!(!(said[of("MW-31S")] == Some(None) && said[of("MW-31D")] == Some(None)));
        }
        if held.len() < LEAST {
            continue;
        }
        n += 1;
        last = held.len();
        let e = leave_one_out(&held, held.len()).unwrap();
        worst = worst.max(error(&e).unwrap()[0]);
        pooled.extend(e);
    }
    let e = error(&pooled).unwrap();
    eprintln!("{n} rounds; pooled leave-one-out: half within {:.2} ft, nine in ten within {:.2}, rms {:.2}; the last round {last} wells", e[0], e[1], e[2]);
    // recorded from the first run: the rounds there are, and how well they read themselves
    assert_eq!((n, last), (62, 52));
    assert!(e[0] < 1.25 && e[2] < 9.0 && worst < 3.0, "{e:?} {worst}");
}
