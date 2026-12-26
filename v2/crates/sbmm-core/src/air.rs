//! The colours of a day: what the sky, the sunlight and the light of the shade
//! are with the sun at a height, what clouds do to them, and the picture the
//! clouds are cut from. The shaders take these as numbers in the frame's
//! globals and draw them (`common.wgsl`, `clouds.wgsl`).
//!
//! WITH THE SUN WHERE THE PHOTOGRAPH HAS IT none of this shows: the photograph
//! holds its own light, and the sky over it is the one it has always been shown
//! under. The day's own colours come in over the first few degrees the sun is
//! moved (`Air::moved`), so there is no step as it leaves.

use glam::Vec3;

/// The sky over the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Clouds {
    #[default]
    Clear,
    Few,
    Overcast,
    /// One layer of cloud, and rain out of it.
    Rain,
}

impl Clouds {
    pub fn named(s: &str) -> Option<Clouds> {
        match s {
            "clear" => Some(Clouds::Clear),
            "few" => Some(Clouds::Few),
            "overcast" => Some(Clouds::Overcast),
            "rain" => Some(Clouds::Rain),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Clouds::Clear => "clear",
            Clouds::Few => "few",
            Clouds::Overcast => "overcast",
            Clouds::Rain => "rain",
        }
    }
}

/// The light at one moment. Colours are light, not display values; 1 is a sheet of paper in the photograph's sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// How far this is from the photograph's own light: 0 as photographed, 1 once the sun is well away from it.
    pub moved: f32,
    /// Overhead, along the horizon away from the sun, and along it under the sun.
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub glow: Vec3,
    /// What the light that comes straight from the sun is multiplied by, and what the light of the sky is.
    pub beam: Vec3,
    pub shade: Vec3,
    /// How many times thicker than at noon the haze between here and there is.
    pub haze: f32,
    /// How thick the mist is that lies on the low ground and the lake about sunrise, 0 to 1.
    pub mist: f32,
}

struct Key(f32, [f32; 3], [f32; 3], [f32; 3], [f32; 3], [f32; 3]);

/// The day, by the sun's height: the zenith, the horizon, the horizon under the sun, sunlight, shade.
const DAY: [Key; 10] = [
    Key(-14.0, [0.0035, 0.0075, 0.024], [0.012, 0.019, 0.044], [0.018, 0.021, 0.040], [0.0, 0.0, 0.0], [0.20, 0.27, 0.48]),
    Key(-8.0, [0.008, 0.019, 0.064], [0.034, 0.048, 0.100], [0.120, 0.066, 0.068], [0.0, 0.0, 0.0], [0.29, 0.36, 0.60]),
    Key(-4.0, [0.018, 0.045, 0.145], [0.092, 0.118, 0.205], [0.430, 0.205, 0.125], [0.0, 0.0, 0.0], [0.47, 0.53, 0.80]),
    Key(-0.8, [0.034, 0.085, 0.240], [0.215, 0.250, 0.350], [0.880, 0.420, 0.185], [0.0, 0.0, 0.0], [0.70, 0.75, 1.01]),
    Key(2.0, [0.044, 0.114, 0.310], [0.320, 0.370, 0.465], [1.040, 0.560, 0.235], [0.95, 0.55, 0.26], [0.83, 0.87, 1.10]),
    Key(6.0, [0.055, 0.145, 0.385], [0.420, 0.500, 0.610], [1.040, 0.710, 0.390], [1.18, 0.83, 0.49], [0.88, 0.95, 1.16]),
    Key(12.0, [0.064, 0.168, 0.440], [0.500, 0.610, 0.730], [0.980, 0.790, 0.580], [1.14, 0.95, 0.71], [0.91, 0.98, 1.13]),
    Key(22.0, [0.070, 0.182, 0.470], [0.550, 0.685, 0.820], [0.800, 0.795, 0.770], [1.06, 0.99, 0.89], [0.95, 1.00, 1.07]),
    Key(33.0, [0.072, 0.190, 0.490], [0.580, 0.715, 0.855], [0.680, 0.765, 0.850], [1.00, 1.00, 1.00], [1.00, 1.00, 1.00]),
    Key(90.0, [0.062, 0.178, 0.490], [0.580, 0.725, 0.880], [0.640, 0.760, 0.890], [1.00, 1.00, 1.00], [1.00, 1.00, 1.00]),
];

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Air {
    /// The light with the sun towards `sun` (a unit vector; under the horizon after it has set), the photograph's sun
    /// being towards `photo`. `cover`: how much of the sky is under cloud, 0 to 1.
    pub fn of(sun: Vec3, photo: Vec3, cover: f32) -> Air {
        let el = sun.z.clamp(-1.0, 1.0).asin().to_degrees();
        let k = DAY.windows(2).position(|w| el < w[1].0).unwrap_or(DAY.len() - 2);
        let (a, b) = (&DAY[k], &DAY[k + 1]);
        let t = ((el - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        let of = |p: [f32; 3], q: [f32; 3]| Vec3::from(p).lerp(Vec3::from(q), t);
        let away = (sun - photo).length();
        // (a chord of a fifth is a turn of twelve degrees)
        let moved = if away <= 1e-4 { 0.0 } else { smooth(0.0, 0.2, away) };
        let mut air = Air { moved, zenith: of(a.1, b.1), horizon: of(a.2, b.2), glow: of(a.3, b.3), beam: of(a.4, b.4), shade: of(a.5, b.5), haze: 1.0, mist: 0.0 };
        // a layer of cloud is lit by all of the sky and lets a little of the sun through, evenly
        if cover > 0.0 {
            let day = air.horizon.dot(Vec3::new(0.3, 0.55, 0.15));
            let grey = |v: f32| Vec3::new(0.93, 1.0, 1.08) * v * day;
            air.zenith = air.zenith.lerp(grey(0.62), cover);
            air.horizon = air.horizon.lerp(grey(0.98), cover);
            air.glow = air.glow.lerp(grey(1.08), cover * 0.9);
            air.beam = air.beam.lerp(Vec3::splat(0.22 * air.beam.y), cover);
            air.shade = air.shade.lerp(Vec3::new(1.20, 1.25, 1.30) * (0.4 + 0.6 * smooth(-4.0, 20.0, el)), cover);
        }
        // the light on the ground is the photograph's until the sun has left it
        air.beam = Vec3::ONE.lerp(air.beam, moved);
        air.shade = Vec3::ONE.lerp(air.shade, moved);
        // the air is thickest at first light and clear by the middle of the morning; a little of it comes back in the evening
        let low = 1.0 - smooth(1.0, 24.0, el.max(0.0));
        let east = 0.5 + 0.5 * smooth(-0.3, 0.3, sun.x);
        air.haze = 1.0 + moved * (low * 2.4 * east + 0.6 * cover);
        // and in the last of the night, in the still air, mist gathers over the water: the sun takes it off in an hour or so
        air.mist = moved * smooth(-10.0, -2.0, el) * (1.0 - smooth(4.0, 17.0, el)) * smooth(-0.1, 0.4, sun.x);
        air
    }
}

/// The side of the picture clouds are cut from, pixels.
pub const SIDE: usize = 256;

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Even noise, 0 to 1, `n` lumps across the picture, whose edges meet.
fn lumps(u: f32, v: f32, n: i32, seed: u32) -> f32 {
    let (x, y) = (u * n as f32, v * n as f32);
    let (i, j) = (x.floor(), y.floor());
    let f = |a: f32| a * a * a * (a * (a * 6.0 - 15.0) + 10.0);
    let (fx, fy) = (x - i, y - j);
    let slope = |di: i32, dj: i32| {
        let a = hash((i as i32 + di).rem_euclid(n), (j as i32 + dj).rem_euclid(n), seed) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        a.cos() * (fx - di as f32) + a.sin() * (fy - dj as f32)
    };
    let (sx, sy) = (f(fx), f(fy));
    let (a, b) = (slope(0, 0) + (slope(1, 0) - slope(0, 0)) * sx, slope(0, 1) + (slope(1, 1) - slope(0, 1)) * sx);
    0.5 + (a + (b - a) * sy) * 0.70
}

/// Rounded heads, 0 to 1, `n` of them across the picture: 1 in the middle of one, 0 between them.
fn heads(u: f32, v: f32, n: i32, seed: u32) -> f32 {
    let (x, y) = (u * n as f32, v * n as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let mut near = 9.0f32;
    for dj in -1..=1 {
        for di in -1..=1 {
            let h = hash((i + di).rem_euclid(n), (j + dj).rem_euclid(n), seed);
            let (px, py) = ((i + di) as f32 + (h & 0xffff) as f32 / 65535.0, (j + dj) as f32 + (h >> 16) as f32 / 65535.0);
            near = near.min((px - x).powi(2) + (py - y).powi(2));
        }
    }
    1.0 - near.sqrt().min(1.0)
}

/// The picture clouds are cut from, and the same at a half, a quarter … of its size: two numbers a pixel, 0 to 255 —
/// how much cloud there is over a place, and the billows on it. Its edges meet, so it covers a sky however wide.
pub fn cloud_picture() -> Vec<Vec<u8>> {
    let n = SIDE;
    let mut top = vec![[0.0f32; 2]; n * n];
    let (mut lo, mut hi) = ([9.0f32; 2], [-9.0f32; 2]);
    for j in 0..n {
        for i in 0..n {
            let (u, v) = ((i as f32 + 0.5) / n as f32, (j as f32 + 0.5) / n as f32);
            let broad = lumps(u, v, 5, 1) * 0.60 + lumps(u, v, 11, 2) * 0.28 + lumps(u, v, 23, 3) * 0.12;
            let round = heads(u, v, 9, 4) * 0.55 + heads(u, v, 19, 5) * 0.30 + heads(u, v, 39, 6) * 0.15;
            let fine = heads(u, v, 8, 7) * 0.50 + heads(u, v, 17, 8) * 0.28 + heads(u, v, 35, 9) * 0.15 + lumps(u, v, 60, 10) * 0.07;
            let p = [broad * 0.72 + round * 0.28, fine];
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            top[j * n + i] = p;
        }
    }
    let mut out = Vec::new();
    let mut level: Vec<[f32; 2]> = top.iter().map(|p| [(p[0] - lo[0]) / (hi[0] - lo[0]), (p[1] - lo[1]) / (hi[1] - lo[1])]).collect();
    let mut side = n;
    loop {
        out.push(level.iter().flat_map(|p| [(p[0] * 255.0).round() as u8, (p[1] * 255.0).round() as u8]).collect());
        if side == 1 {
            return out;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|k| {
                let (i, j) = (k % half * 2, k / half * 2);
                let at = |x: usize, y: usize| level[y * side + x];
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
                [(a[0] + b[0] + c[0] + d[0]) * 0.25, (a[1] + b[1] + c[1] + d[1]) * 0.25]
            })
            .collect();
        side = half;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towards(az: f32, el: f32) -> Vec3 {
        let (a, e) = (az.to_radians(), el.to_radians());
        Vec3::new(a.sin() * e.cos(), a.cos() * e.cos(), e.sin())
    }
    fn light(az: f32, el: f32) -> Air {
        Air::of(towards(az, el), towards(180.0, 33.0), 0.0)
    }

    #[test]
    fn as_photographed_nothing_is_tinted_whatever_the_clouds() {
        for cover in [0.0, 1.0] {
            let a = Air::of(towards(180.0, 33.0), towards(180.0, 33.0), cover);
            assert_eq!((a.moved, a.beam, a.shade, a.haze, a.mist), (0.0, Vec3::ONE, Vec3::ONE, 1.0, 0.0));
        }
        // and there is no step as the sun leaves
        let near = light(181.0, 33.0);
        assert!(near.moved > 0.0 && near.moved < 0.03, "{}", near.moved);
        assert_eq!(light(200.0, 33.0).moved, 1.0);
    }

    #[test]
    fn a_low_sun_is_warm_and_its_shade_cool() {
        let (low, high) = (light(95.0, 6.0), light(140.0, 50.0));
        assert!(low.beam.x > low.beam.y && low.beam.y > low.beam.z && low.shade.z > low.shade.x);
        assert!((high.beam - Vec3::ONE).length() < 1e-6 && (high.shade - Vec3::ONE).length() < 1e-6);
        assert!(low.glow.x > 1.3 * low.glow.z && high.zenith.z > 4.0 * high.zenith.x);
        assert!(low.haze > light(265.0, 6.0).haze && light(265.0, 6.0).haze > high.haze);
        // mist is the morning's: none in the evening, and none once the sun is up
        assert!(light(110.0, 1.0).mist > 0.95 && light(250.0, 1.0).mist == 0.0 && light(130.0, 20.0).mist == 0.0);
        // after it has set nothing comes straight from it
        assert_eq!(light(300.0, -2.0).beam, Vec3::ZERO);
    }

    #[test]
    fn the_day_darkens_evenly_to_night() {
        let bright = |a: &Air| a.zenith.y + a.horizon.y;
        let mut was = bright(&light(280.0, 40.0));
        for t in 1..110 {
            let now = bright(&light(280.0, 40.0 - t as f32 * 0.5));
            assert!(now <= was + 0.002 && was - now < 0.05, "at {}: {was} then {now}", 40.0 - t as f32 * 0.5);
            was = now;
        }
        assert!(was > 0.0 && was < 0.05);
    }

    #[test]
    fn the_clouds_picture_meets_itself_and_uses_its_whole_range() {
        let p = cloud_picture();
        assert_eq!((p.len(), p[0].len(), p[8].len()), (9, SIDE * SIDE * 2, 2));
        for k in 0..2 {
            let at = |i: usize, j: usize| p[0][(j * SIDE + i) * 2 + k] as i32;
            let (mut seam, mut inside) = (0, 0);
            for t in 0..SIDE {
                seam += (at(0, t) - at(SIDE - 1, t)).abs() + (at(t, 0) - at(t, SIDE - 1)).abs();
                inside += (at(100, t) - at(101, t)).abs() + (at(t, 100) - at(t, 101)).abs();
            }
            assert!(seam < inside * 2, "{seam} against {inside}");
            let all: Vec<u8> = p[0].iter().skip(k).step_by(2).copied().collect();
            assert_eq!((*all.iter().min().unwrap(), *all.iter().max().unwrap()), (0, 255));
        }
    }
}
