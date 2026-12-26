//! The plane the site is drawn on, and the round earth under it.
//!
//! California State Plane zone 2 (EPSG:6418) is a Lambert conformal conic with
//! two standard parallels on the GRS 80 ellipsoid (Snyder, *Map Projections — A
//! Working Manual*, §15). Worked out as it is defined, both ways, it is exact:
//! the straight-line fit the current app carries (`data/affine.json`) is up to
//! 0.9 ft out at the survey's corners and more beyond them.
//!
//! Longitudes and latitudes are NAD83(2011). What a phone or a map calls WGS84
//! differs from it by the drift of the continent, a few feet at most, which no
//! phone can see; EPSG gives the two no shift, and neither does this.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

/// GRS 80, metres.
const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_222_101;
const FT: f64 = 1200.0 / 3937.0;
/// The parallels, the origin and what is added to it.
const P1: f64 = 38.0 + 20.0 / 60.0;
const P2: f64 = 39.0 + 50.0 / 60.0;
const LAT0: f64 = 37.0 + 40.0 / 60.0;
const LON0: f64 = -122.0;
/// The false easting and northing as EPSG:6418 gives them, in feet to three decimals.
const FE: f64 = 6_561_666.667;
const FN: f64 = 1_640_416.667;

fn ecc() -> f64 {
    (F * (2.0 - F)).sqrt()
}

/// Snyder's `t`: the conformal colatitude's tangent.
fn t_of(phi: f64, e: f64) -> f64 {
    let s = e * phi.sin();
    (FRAC_PI_4 - phi / 2.0).tan() / ((1.0 - s) / (1.0 + s)).powf(e / 2.0)
}

/// The cone: its constant, and the radius (feet) at `t = 1` and at the origin.
fn cone(e: f64) -> (f64, f64, f64) {
    let m = |phi: f64| phi.cos() / (1.0 - (e * phi.sin()).powi(2)).sqrt();
    let (p1, p2) = (P1.to_radians(), P2.to_radians());
    let (t1, t2) = (t_of(p1, e), t_of(p2, e));
    let n = (m(p1) / m(p2)).ln() / (t1 / t2).ln();
    let af = A / FT * m(p1) / (n * t1.powf(n));
    (n, af, af * t_of(LAT0.to_radians(), e).powf(n))
}

/// Easting and northing, US survey feet, as `[longitude, latitude]` in degrees.
pub fn to_lonlat(x: f64, y: f64) -> [f64; 2] {
    let e = ecc();
    let (n, af, r0) = cone(e);
    let (dx, dy) = (x - FE, r0 - (y - FN));
    let t = (dx.hypot(dy) / af).powf(1.0 / n);
    // the latitude is on both sides of its own equation: each round is ~150 times closer
    let mut phi = FRAC_PI_2 - 2.0 * t.atan();
    for _ in 0..8 {
        let s = e * phi.sin();
        phi = FRAC_PI_2 - 2.0 * (t * ((1.0 - s) / (1.0 + s)).powf(e / 2.0)).atan();
    }
    [LON0 + (dx.atan2(dy) / n).to_degrees(), phi.to_degrees()]
}

/// A longitude and latitude in degrees as `[easting, northing]`, US survey feet.
pub fn from_lonlat(lon: f64, lat: f64) -> [f64; 2] {
    let e = ecc();
    let (n, af, r0) = cone(e);
    let r = af * t_of(lat.to_radians(), e).powf(n);
    let th = n * (lon - LON0).to_radians();
    [FE + r * th.sin(), FN + r0 - r * th.cos()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PROJ 9's own answers for EPSG:6418 -> EPSG:6319: the survey's corners,
    /// the impoundment, the zone's origin and two places a hundred miles off.
    const PROJ: [[f64; 4]; 6] = [
        [6_368_100.0, 2_122_800.0, -122.681_037_009_799_4, 38.989_213_487_370_0],
        [6_372_119.56, 2_127_446.2, -122.667_015_247_592_4, 39.002_052_537_715_3],
        [6_377_800.0, 2_131_700.0, -122.647_133_087_415_1, 39.013_845_074_139_8],
        [6_561_666.667, 1_640_416.667, -122.0, 37.666_666_666_666_7],
        [6_400_000.0, 2_200_000.0, -122.570_509_712_152_6, 39.201_783_996_338_5],
        [6_300_000.0, 2_000_000.0, -122.916_267_074_960_0, 38.650_391_975_314_4],
    ];

    #[test]
    fn the_zone_is_proj_s_to_a_ten_thousandth_of_a_foot() {
        for [x, y, lon, lat] in PROJ {
            let ll = to_lonlat(x, y);
            // 1e-10 degree is 0.00004 ft
            assert!((ll[0] - lon).abs() < 1e-10 && (ll[1] - lat).abs() < 1e-10, "{x} {y}: {ll:?}");
            let p = from_lonlat(lon, lat);
            assert!((p[0] - x).abs() < 1e-3 && (p[1] - y).abs() < 1e-3, "{lon} {lat}: {p:?}");
            let q = from_lonlat(ll[0], ll[1]);
            assert!((q[0] - x).abs() < 1e-6 && (q[1] - y).abs() < 1e-6, "round trip: {q:?}");
        }
    }

    #[test]
    fn the_current_app_s_fit_is_within_a_foot_of_it_on_the_survey() {
        let a = crate::csvin::Affine::site();
        let mut worst = 0.0f64;
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (6_368_100.0 + 970.0 * i as f64, 2_122_800.0 + 890.0 * j as f64);
                let (lon, lat) = a.to_ll(x, y);
                let p = from_lonlat(lon, lat);
                worst = worst.max((p[0] - x).hypot(p[1] - y));
            }
        }
        assert!(worst > 0.5 && worst < 1.0, "{worst}");
    }
}
