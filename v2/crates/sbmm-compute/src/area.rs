//! What every job over an area says of the area itself, once and in the same
//! words: that its outline crosses itself (and so encloses no one area), how
//! much of it the answer was read over where that is not all of it, and that
//! part of it is water. The current app says none of the three: a volume over
//! an area half off the survey is there the volume of the half that is on it.

use super::*;
use sbmm_core::draft::crosses_itself;
use sbmm_kernels::{elev_of, point_in_poly};

/// Under this share of an area read, the answer says what share it was.
const WHOLE: f64 = 0.99;
/// Water over less of an area than this is a shoreline drawn a little differently, not water in it.
const WET: f64 = 0.01;
/// About how many places an area's shares are counted at.
const PLACES: f64 = 40_000.0;

/// Why no job can answer for an area, in words: its outline crosses itself.
pub(crate) fn refuse(ring: &[[f64; 2]]) -> Option<Step> {
    crosses_itself(ring).map(|at| Step::Fail(format!("Its outline crosses itself at E {}, N {}: what it encloses is not one area.", coord_text(at[0]), coord_text(at[1]))))
}

/// The share of an area's places that `has` answers for: places on a square
/// grid over its box, close enough together that a narrow area has its
/// thousands too. 1 for an area too thin to hold any.
pub(crate) fn share(ring: &[[f64; 2]], has: impl Fn(f64, f64) -> bool) -> f64 {
    let b = earth::bbox_of(ring);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let a = sbmm_core::draft::signed_area(&ring.iter().map(|p| [p[0] - b[0], p[1] - b[1]]).collect::<Vec<_>>()).abs();
    // spaced for the area, and never more than twenty-five times that many places over its box
    let step = (a / PLACES).max(w * h / (25.0 * PLACES)).sqrt();
    if !(step > 0.0) {
        return 1.0;
    }
    let (mut all, mut got) = (0u64, 0u64);
    for j in 0..(h / step).ceil() as usize {
        let y = b[1] + (j as f64 + 0.5) * step;
        for i in 0..(w / step).ceil() as usize {
            let x = b[0] + (i as f64 + 0.5) * step;
            if point_in_poly(x, y, ring) {
                all += 1;
                got += has(x, y) as u64;
            }
        }
    }
    if all == 0 { 1.0 } else { got as f64 / all as f64 }
}

/// Whether a raster has a value at the node nearest a place, as a question for [`share`].
pub(crate) fn nodes(x0: f64, y0: f64, cell: f64, nx: usize, ny: usize, has: impl Fn(usize, usize) -> bool) -> impl Fn(f64, f64) -> bool {
    move |x, y| {
        let (i, j) = (((x - x0) / cell).round(), ((y - y0) / cell).round());
        i >= 0.0 && j >= 0.0 && i < nx as f64 && j < ny as f64 && has(i as usize, j as usize)
    }
}

/// A share as it is said: a whole per cent, and never 0 % or 100 % of what is only nearly so.
fn per_cent(s: f64) -> String {
    match s * 100.0 {
        p if p <= 0.0 => "none".into(),
        p if p < 1.0 => "under 1 %".into(),
        p if p > 99.0 && p < 100.0 => "over 99 %".into(),
        p => format!("{p:.0} %"),
    }
}

/// The row that says an answer covers part of an area: `what` it was read off
/// (the lidar, a design surface, the canopy model) has nothing on the rest.
pub(crate) fn part_row(s: f64, what: &str) -> Option<[String; 2]> {
    (s < WHOLE).then(|| ["Counted over".to_string(), format!("{} of the area: {what} on the rest", per_cent(s))])
}

/// `part_row` for the lidar ground.
pub(crate) fn ground_row(ring: &[[f64; 2]], stack: &[Grid]) -> Option<[String; 2]> {
    part_row(share(ring, |x, y| !elev_of(stack, x, y).is_nan()), "no surveyed ground")
}

impl Host {
    /// The row that says part of an area is water EA mapped — the lidar there is the water's own surface, not
    /// the ground under it — or none. `Err` with the file to fetch first; a pack without EA's water says nothing.
    pub(crate) fn water_row(&mut self, ring: &[[f64; 2]]) -> Result<Option<[String; 2]>, Step> {
        self.drain_setup()?;
        let b = earth::bbox_of(ring);
        let near: Vec<Vec<Vec<[f64; 2]>>> = self
            .drain_setup
            .iter()
            .flatten()
            .flat_map(|d| d.get("features").arr())
            .flat_map(|f| {
                let g = f.get("geometry");
                let rings = |p: &sbmm_core::layer::J| p.arr().iter().map(sbmm_core::layer::path).collect::<Vec<_>>();
                match g.get("type").s() {
                    Some("Polygon") => vec![rings(g.get("coordinates"))],
                    Some("MultiPolygon") => g.get("coordinates").arr().iter().map(rings).collect(),
                    _ => Vec::new(),
                }
            })
            .filter(|p| p.first().is_some_and(|o| o.len() >= 3 && { let q = earth::bbox_of(o); q[0] < b[2] && q[2] > b[0] && q[1] < b[3] && q[3] > b[1] }))
            .collect();
        if near.is_empty() {
            return Ok(None);
        }
        // (in its outline, and in none of its islands)
        let s = share(ring, |x, y| near.iter().any(|p| point_in_poly(x, y, &p[0]) && !p[1..].iter().any(|h| point_in_poly(x, y, h))));
        Ok((s >= WET).then(|| ["Water".to_string(), format!("{} of the area: the lidar has its surface, not its bed", per_cent(s))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_counted_over_the_area_and_said_when_it_is_not_all_of_it() {
        let ring = [[6_371_000.0, 2_128_000.0], [6_371_100.0, 2_128_000.0], [6_371_100.0, 2_128_200.0], [6_371_000.0, 2_128_200.0]];
        // the west quarter is off
        let s = share(&ring, |x, _| x > 6_371_025.0);
        assert!((s - 0.75).abs() < 0.005, "{s}");
        assert_eq!(part_row(s, "no surveyed ground").unwrap()[1], "75 % of the area: no surveyed ground on the rest");
        assert!(part_row(share(&ring, |_, _| true), "x").is_none() && part_row(0.995, "x").is_none());
        assert_eq!((per_cent(0.0), per_cent(0.004), per_cent(0.996)), ("none".into(), "under 1 %".into(), "over 99 %".into()));
        // a strip a foot wide across a big box is counted too
        let strip = [[6_371_000.0, 2_128_000.0], [6_371_001.0, 2_128_000.0], [6_371_701.0, 2_128_700.0], [6_371_700.0, 2_128_700.0]];
        let half = share(&strip, |x, _| x < 6_371_350.5);
        assert!((half - 0.5).abs() < 0.03, "{half}");
        assert!(refuse(&ring).is_none());
        let Some(Step::Fail(why)) = refuse(&[ring[0], ring[2], ring[1], ring[3]]) else { panic!("a bow-tie") };
        assert_eq!(why, "Its outline crosses itself at E 6,371,050, N 2,128,100: what it encloses is not one area.");
    }
}
