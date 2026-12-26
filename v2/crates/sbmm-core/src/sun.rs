//! Where the sun is over the site at a date and an hour, and when it rises and
//! sets: the usual low-precision solar position (the mean longitude and anomaly,
//! the equation of the centre, the hour angle), good to a few hundredths of a
//! degree for this century.
//!
//! The hour is the site's own: Pacific time, an hour ahead from the second
//! Sunday of March to the first Sunday of November. Elevations are the sun's
//! middle, without the lift the air gives it; it rises and sets, as an almanac
//! has it, with its middle 0.833 degrees under the horizon.

/// The site, degrees north and east.
pub const SITE: [f64; 2] = [39.003, -122.663];
/// Where the sun's middle is when it is said to rise or set, degrees.
pub const RISE: f64 = -0.833;

/// Days from 1 January 2000 to a date (the proleptic Gregorian calendar).
fn days(y: i32, m: u32, d: u32) -> i64 {
    let (y, m) = (y as i64 - (m <= 2) as i64, m as i64);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 730_425
}

/// Hours the site's clock stands from UTC on a date, `minutes` after its midnight.
pub fn offset(y: i32, m: u32, d: u32, minutes: f64) -> f64 {
    // (1 January 2000 was a Saturday)
    let first_sunday = |m: u32| 1 + (1 - days(y, m, 1)).rem_euclid(7) as u32;
    let (on, off) = (first_sunday(3) + 7, first_sunday(11));
    let after = |day: u32| d > day || (d == day && minutes >= 120.0);
    let ahead = match m {
        3 => after(on),
        11 => !after(off),
        _ => m > 3 && m < 11,
    };
    if ahead { -7.0 } else { -8.0 }
}

/// The sun's declination and the equation of time (minutes) at a time in days from noon UTC, 1 January 2000.
fn orbit(n: f64) -> (f64, f64) {
    let t = n / 36_525.0;
    let mean = (280.46646 + t * (36_000.76983 + t * 0.0003032)).rem_euclid(360.0);
    let m = (357.52911 + t * (35_999.05029 - 0.0001537 * t)).to_radians();
    let e = 0.016708634 - t * 0.000042037;
    let centre = m.sin() * (1.914602 - t * 0.004817) + (2.0 * m).sin() * 0.019993 + (3.0 * m).sin() * 0.000289;
    let node = (125.04 - 1934.136 * t).to_radians();
    let long = (mean + centre - 0.00569 - 0.00478 * node.sin()).to_radians();
    let tilt = (23.439291 - 0.0130042 * t + 0.00256 * node.cos()).to_radians();
    let decl = (tilt.sin() * long.sin()).asin();
    let (y, l) = ((tilt * 0.5).tan().powi(2), mean.to_radians());
    let eq = y * (2.0 * l).sin() - 2.0 * e * m.sin() + 4.0 * e * y * m.sin() * (2.0 * l).cos() - 0.5 * y * y * (4.0 * l).sin() - 1.25 * e * e * (2.0 * m).sin();
    (decl, 4.0 * eq.to_degrees())
}

/// Days from noon UTC, 1 January 2000, at an hour of the site's clock.
fn when(y: i32, m: u32, d: u32, minutes: f64) -> f64 {
    days(y, m, d) as f64 - 0.5 + (minutes / 60.0 - offset(y, m, d, minutes)) / 24.0
}

/// The sun's compass azimuth and its elevation, degrees, `minutes` after midnight by the site's clock.
pub fn at(y: i32, m: u32, d: u32, minutes: f64) -> [f64; 2] {
    let n = when(y, m, d, minutes);
    let (decl, eq) = orbit(n);
    // minutes of true solar time, noon at 720
    let solar = (n + 0.5).rem_euclid(1.0) * 1440.0 + eq + 4.0 * SITE[1];
    let h = (solar / 4.0 - 180.0).to_radians();
    let (sl, cl) = SITE[0].to_radians().sin_cos();
    let el = (sl * decl.sin() + cl * decl.cos() * h.cos()).asin();
    let az = (-h.sin() * decl.cos()).atan2(decl.sin() * cl - decl.cos() * sl * h.cos());
    [az.to_degrees().rem_euclid(360.0), el.to_degrees()]
}

/// When the sun rises, stands highest and sets on a date: minutes after midnight by the site's clock.
pub fn day(y: i32, m: u32, d: u32) -> [f64; 3] {
    let lat = SITE[0].to_radians();
    let mut out = [420.0, 720.0, 1080.0];
    // each found from the sun as it is at the last answer: three times over is to the second
    for (k, t) in out.iter_mut().enumerate() {
        for _ in 0..3 {
            let (decl, eq) = orbit(when(y, m, d, *t));
            let noon = 720.0 - 4.0 * SITE[1] - eq + 60.0 * offset(y, m, d, *t);
            let c = (RISE.to_radians().sin() - lat.sin() * decl.sin()) / (lat.cos() * decl.cos());
            *t = noon + (k as f64 - 1.0) * 4.0 * c.clamp(-1.0, 1.0).acos().to_degrees();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ephemeris's answers (VSOP 87, no air): year, month, day, minutes, azimuth, elevation.
    const KNOWN: [(i32, u32, u32, f64, f64, f64); 12] = [
        (2026, 6, 21, 420.0, 69.61, 12.21),
        (2026, 6, 21, 794.0, 181.24, 74.43),
        (2026, 6, 21, 1110.0, 282.65, 22.46),
        (2026, 12, 21, 480.0, 125.48, 4.71),
        (2026, 12, 21, 730.0, 180.29, 27.56),
        (2026, 12, 21, 990.0, 236.54, 2.75),
        (2026, 3, 20, 540.0, 106.69, 19.55),
        (2026, 3, 20, 1080.0, 257.58, 15.13),
        (2024, 1, 30, 720.0, 173.21, 33.09),
        (2026, 3, 8, 480.0, 99.78, 4.48),
        (2026, 11, 1, 480.0, 121.87, 13.53),
        (2030, 9, 1, 630.0, 119.91, 42.57),
    ];

    #[test]
    fn the_sun_is_where_an_ephemeris_has_it() {
        for (y, m, d, t, az, el) in KNOWN {
            let [a, e] = at(y, m, d, t);
            assert!((a - az).abs() < 0.08 && (e - el).abs() < 0.03, "{y}-{m}-{d} {t}: {a:.2} {e:.2}, not {az} {el}");
        }
    }

    #[test]
    fn it_rises_and_sets_when_an_ephemeris_has_it() {
        for ((y, m, d), rise, set) in [((2026, 6, 21), 345.2, 1239.8), ((2026, 12, 21), 446.0, 1011.7), ((2026, 3, 20), 433.8, 1162.8), ((2024, 1, 30), 439.1, 1049.1), ((2026, 3, 8), 452.4, 1150.8), ((2026, 11, 1), 398.3, 1029.7)] {
            let [r, n, s] = day(y, m, d);
            assert!((r - rise).abs() < 0.5 && (s - set).abs() < 0.5, "{y}-{m}-{d}: {r:.1} {s:.1}, not {rise} {set}");
            for t in [r, s] {
                assert!((at(y, m, d, t)[1] - RISE).abs() < 0.02);
            }
            let top = at(y, m, d, n);
            assert!((top[0] - 180.0).abs() < 0.1 && top[1] >= at(y, m, d, n - 5.0)[1] && top[1] >= at(y, m, d, n + 5.0)[1]);
        }
    }

    #[test]
    fn the_clock_goes_forward_and_back_on_its_sundays() {
        for (y, m, d, before, after) in [(2026, 3, 8, -8.0, -7.0), (2026, 11, 1, -7.0, -8.0), (2024, 3, 10, -8.0, -7.0), (2027, 11, 7, -7.0, -8.0)] {
            assert_eq!((offset(y, m, d, 60.0), offset(y, m, d, 240.0)), (before, after), "{y}-{m}-{d}");
            assert_eq!((offset(y, m, d - (d > 1) as u32, 60.0), offset(y, m, d + 1, 60.0)), (before, after));
        }
        assert_eq!((offset(2026, 1, 15, 720.0), offset(2026, 7, 4, 720.0)), (-8.0, -7.0));
        assert_eq!((days(2000, 1, 1), days(2000, 3, 1), days(2026, 12, 26)), (0, 60, 9856));
    }
}
