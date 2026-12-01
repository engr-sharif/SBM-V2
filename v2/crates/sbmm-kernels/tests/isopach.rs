//! The isopach against the JavaScript's own numbers for EA's residential
//! excavation bottom (`test/kernels.mjs` `secIsopach`, and the kernel run in
//! node over the same job), and against small grounds where the answer is
//! arithmetic.

mod support;

use sbmm_kernels::{isopach, DesignRaster, Grid, IsopachJob};
use support::{check, stack, surface};

/// The checksum the JavaScript run was recorded with: over the picture's
/// values in order, `h = (imul(h, 31) + round(v * 1e4)) | 0`.
fn hash(dz: &[f32]) -> (usize, i32) {
    let (mut n, mut h) = (0usize, 0i32);
    for v in dz.iter().filter(|v| !v.is_nan()) {
        n += 1;
        h = h.wrapping_mul(31).wrapping_add((*v as f64 * 1e4 + 0.5).floor() as i32);
    }
    (n, h)
}

#[test]
fn the_residential_excavation_is_the_javascripts_to_the_cell() {
    let s = surface("res_excbottom");
    let (x0, y0, nx, ny, z) = s.window(s.bbox);
    assert_eq!((x0, y0, nx, ny), (6369978.0, 2126135.0, 1377, 4150), "the window the app hands the job");
    let grids = stack();
    let zstep_ground = 0.02;
    let d = DesignRaster { x0, y0, cell: s.cell, nx, ny, z: &z };
    let job = IsopachJob::new(d, grids, s.zstep, zstep_ground);
    let r = isopach(&job);

    println!("isopach — res_excbottom {nx}x{ny} @ {} ft", s.cell);
    // recorded from js/compute.js isopachGrid over this job
    check("cut ft3", r.cut_ft3, 204014.177734375, 1e-6);
    check("cut yd3 (kernels.mjs: 7,556.1 +/- 0.5 %)", r.cut_ft3 / 27.0, 7556.1, 0.05);
    assert_eq!(r.fill_ft3, 0.0, "all cut by construction");
    assert_eq!((r.n, r.n_changed, r.n_edge), (642_710, 203_975, 13_021));
    assert_eq!(r.changed_box, Some([6369979.0, 2126136.0, 6371353.0, 2130283.0]));
    check("deepest cut ft", r.lo, -1.0120849609375, 1e-9);
    assert_eq!(r.hi, 0.0);
    assert_eq!((r.int_cell, r.step, r.cell, r.nx, r.ny), (1.0, 4, 4.0, 344, 1037));
    assert_eq!(hash(&r.dz), (12_742, 513_320_926), "the picture at the display budget");

    // a larger budget: the same sum, a finer picture
    let fine = isopach(&IsopachJob { max_cells: 2_000_000.0, ..job.clone() });
    assert_eq!(fine.cut_ft3, r.cut_ft3);
    assert_eq!((fine.step, fine.nx, fine.ny), (2, 688, 2075));
    assert_eq!(hash(&fine.dz), (50_947, 671_942_673));
}

/// A level ground at `z` on a grid of `cell`, `n` nodes a side, from (0, 0).
fn ground(cell: f64, n: usize, f: impl Fn(f64, f64) -> f64) -> Grid {
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            z[j * n + i] = f(i as f64 * cell, j as f64 * cell) as f32;
        }
    }
    Grid::whole(0.0, 0.0, cell, n, n, z)
}

#[test]
fn a_pit_and_a_pad_are_their_own_volumes() {
    // level ground at 100 ft; the design is the ground but for a 10 x 10 ft
    // pit 2 ft deep and a 5 x 4 ft pad 0.5 ft high
    let g = [ground(1.0, 41, |_, _| 100.0)];
    let n = 40usize;
    let mut z = vec![100f32; n * n];
    for j in 10..20 {
        for i in 10..20 {
            z[j * n + i] = 98.0;
        }
    }
    for j in 30..34 {
        for i in 5..10 {
            z[j * n + i] = 100.5;
        }
    }
    let d = DesignRaster { x0: 0.0, y0: 0.0, cell: 1.0, nx: n, ny: n, z: &z };
    let job = IsopachJob::new(d, &g, 0.02, 0.02);
    let r = isopach(&job);
    assert_eq!((r.cut_ft3, r.fill_ft3), (200.0, 10.0));
    assert_eq!((r.lo, r.hi), (-2.0, 0.5));
    assert_eq!(r.n_changed, 120);
    assert_eq!(r.n_edge, 4 * (n - 1), "the raster's own outer ring");
    assert_eq!(r.n, (n - 2) * (n - 2));
    assert_eq!(r.changed_box, Some([5.0, 10.0, 19.0, 33.0]));
    // unchanged ground is not drawn; the pit and the pad are
    assert_eq!(r.dz.iter().filter(|v| !v.is_nan()).count(), 120);
    assert_eq!(r.dz[15 * n + 15], -2.0);
    assert_eq!(r.dz[31 * n + 7], 0.5);

    // inside a ring, only what is in it
    let ring = [[8.5, 8.5], [21.5, 8.5], [21.5, 21.5], [8.5, 21.5]];
    let inside = isopach(&IsopachJob { poly: Some(&ring), ..job.clone() });
    assert_eq!((inside.cut_ft3, inside.fill_ft3, inside.n), (200.0, 0.0, 13 * 13));
}

#[test]
fn a_difference_within_the_two_steps_is_none() {
    let g = [ground(1.0, 21, |_, _| 50.0)];
    let n = 20usize;
    let mut z = vec![50.03f32; n * n]; // 0.03 over a tolerance of 0.04
    z[10 * n + 10] = 50.05; // and one node 0.05 over
    let d = DesignRaster { x0: 0.0, y0: 0.0, cell: 1.0, nx: n, ny: n, z: &z };
    let r = isopach(&IsopachJob::new(d, &g, 0.02, 0.02));
    assert_eq!(r.n_changed, 1);
    assert!((r.fill_ft3 - 0.05).abs() < 1e-5, "fill {}", r.fill_ft3);
}

#[test]
fn a_coarser_ground_is_allowed_its_slope_and_a_fine_one_is_not() {
    // a 20 % slope; the design is the same slope 0.3 ft lower, on a 1-ft raster
    let slope = |x: f64, _y: f64| 100.0 + 0.2 * x;
    let n = 30usize;
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            z[j * n + i] = (slope(i as f64, j as f64) - 0.3) as f32;
        }
    }
    let d = DesignRaster { x0: 0.0, y0: 0.0, cell: 1.0, nx: n, ny: n, z: &z };
    // on a 1-ft ground the allowance is the steps alone: every cell is cut
    let fine = [ground(1.0, 31, slope)];
    let a = isopach(&IsopachJob::new(d, &fine, 0.02, 0.02));
    assert_eq!(a.n_changed, a.n);
    assert!((a.cut_ft3 - 0.3 * a.n as f64).abs() < 1e-2);
    // on a 2-ft ground it is 0.04 + 2 x 0.2 x (2 - 1) = 0.44 ft, wherever the
    // slope can be measured (one ground cell in from each side): no change there
    let coarse = [ground(2.0, 16, slope)];
    let b = isopach(&IsopachJob::new(d, &coarse, 0.02, 0.02));
    assert!(b.n_changed < b.n / 4, "{} of {} changed", b.n_changed, b.n);
    assert!(b.n_changed > 0, "where the slope cannot be measured the allowance is the steps");
}
