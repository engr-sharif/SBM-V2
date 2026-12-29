//! Labels: which names are shown this frame, and where.
//!
//! A label is a FACT about a place: a name, anchored to a point of the world,
//! with a size on screen and a priority. Every frame the candidates are
//! projected through the one camera, the ones off the view are dropped, and
//! the rest are placed greedily — most important first, nearest first among
//! equals — each one kept only if its box touches none already kept. So
//! there is one label engine for the map and the 3D view, a name is never
//! printed over another, and what gives way is always the lesser one.
//!
//! A label that was shown last frame is preferred over an equal that was not,
//! so names do not flicker in and out as the view moves.
//!
//! A POINT's name stands beside its symbol — to the right, or failing that to
//! the left, above or below — so two wells a few feet apart can both be named.
//! A name centred on its place (a polygon's, a line's) has the one position.
//! And nothing is placed under the page's own panels: a name behind the layer
//! list is a name not shown, taking the place of one that could have been.

use crate::camera::Camera;
use glam::{DVec2, DVec3};

#[derive(Clone, Copy, Debug)]
pub struct Label {
    /// Where it is anchored: world feet, at the height the view draws (scaled).
    pub at: DVec3,
    /// Its box on screen, pixels.
    pub size: [f32; 2],
    /// 0: the box is centred on the anchor. Otherwise the box stands beside the
    /// anchor, this many pixels clear of it (a symbol's radius and a little).
    pub gap: f32,
    /// Greater is kept first.
    pub priority: f32,
    /// 0: a name of its own. Otherwise the line it is one of the names of: a line is named again only a good way along
    /// it, and no two lines are named side by side.
    pub line: u32,
}

/// A label that is shown: which one, and the centre of its box, pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub label: u32,
    pub centre: [f32; 2],
}

/// Pixels kept clear between two labels.
const PAD: f32 = 3.0;
/// Pixels between the names of two lines, and between two names of one.
const LINES_APART: f32 = 84.0;
const AGAIN: f32 = 300.0;
/// Side of the collision grid's cells, pixels.
const CELL: f32 = 96.0;

/// Place the candidates for one frame. `shown` says which were shown last
/// frame (empty the first time); at most `most` are kept; `blocked` are boxes
/// of the view nothing may be placed in (`[x0, y0, x1, y1]`, pixels).
pub fn place(labels: &[Label], cam: &Camera, size: DVec2, shown: &[bool], most: usize, blocked: &[[f32; 4]]) -> Vec<Placed> {
    struct Cand {
        i: u32,
        /// The anchor on screen.
        p: [f32; 2],
        rank: f32,
        depth: f64,
    }
    let f = cam.basis()[2];
    let eye = cam.eye();
    let mut cands: Vec<Cand> = Vec::new();
    for (i, l) in labels.iter().enumerate() {
        let (p, front) = cam.project(l.at, size);
        if !front {
            continue;
        }
        let p = [p.x as f32, p.y as f32];
        // the anchor itself on the view (its box is tested where it is tried)
        if p[0] < 0.0 || p[1] < 0.0 || p[0] > size.x as f32 || p[1] > size.y as f32 {
            continue;
        }
        let kept = shown.get(i).copied().unwrap_or(false);
        cands.push(Cand { i: i as u32, p, rank: l.priority + if kept { 0.5 } else { 0.0 }, depth: (l.at - eye).dot(f) });
    }
    cands.sort_by(|a, b| b.rank.total_cmp(&a.rank).then(a.depth.total_cmp(&b.depth)).then(a.i.cmp(&b.i)));

    let (gw, gh) = ((size.x as f32 / CELL) as usize + 1, (size.y as f32 / CELL) as usize + 1);
    let mut grid: Vec<Vec<[f32; 4]>> = vec![Vec::new(); gw * gh];
    let cells = |b: &[f32; 4]| {
        let (i0, j0) = (((b[0] / CELL).max(0.0) as usize).min(gw - 1), ((b[1] / CELL).max(0.0) as usize).min(gh - 1));
        (i0, j0, ((b[2] / CELL).max(0.0) as usize).min(gw - 1), ((b[3] / CELL).max(0.0) as usize).min(gh - 1))
    };
    let add = |grid: &mut Vec<Vec<[f32; 4]>>, b: [f32; 4]| {
        let (i0, j0, i1, j1) = cells(&b);
        for j in j0..=j1 {
            for i in i0..=i1 {
                grid[j * gw + i].push(b);
            }
        }
    };
    for b in blocked {
        add(&mut grid, *b);
    }
    let mut lines: Vec<(u32, [f32; 2])> = Vec::new();
    let mut out = Vec::new();
    for c in cands {
        if out.len() >= most {
            break;
        }
        let l = &labels[c.i as usize];
        if l.line > 0 && lines.iter().any(|(n, q)| (q[0] - c.p[0]).hypot(q[1] - c.p[1]) < if *n == l.line { AGAIN } else { LINES_APART }) {
            continue;
        }
        let (hw, hh) = (l.size[0] * 0.5, l.size[1] * 0.5);
        // where it may stand, in the order tried
        let beside = [[hw + l.gap, 0.0], [-hw - l.gap, 0.0], [0.0, -hh - l.gap], [0.0, hh + l.gap]];
        let tries: &[[f32; 2]] = if l.gap > 0.0 { &beside } else { &[[0.0, 0.0]] };
        for t in tries {
            let centre = [c.p[0] + t[0], c.p[1] + t[1]];
            // wholly on the view: half a name at the edge of the screen says nothing
            if centre[0] - hw < 0.0 || centre[1] - hh < 0.0 || centre[0] + hw > size.x as f32 || centre[1] + hh > size.y as f32 {
                continue;
            }
            let b = [centre[0] - hw - PAD, centre[1] - hh - PAD, centre[0] + hw + PAD, centre[1] + hh + PAD];
            let (i0, j0, i1, j1) = cells(&b);
            let clear = (j0..=j1).all(|j| (i0..=i1).all(|i| grid[j * gw + i].iter().all(|o| !(b[0] < o[2] && o[0] < b[2] && b[1] < o[3] && o[1] < b[3]))));
            if clear {
                add(&mut grid, b);
                if l.line > 0 {
                    lines.push((l.line, c.p));
                }
                out.push(Placed { label: c.i, centre });
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    const SIZE: DVec2 = DVec2::new(1440.0, 900.0);
    fn cam() -> Camera {
        Camera { target: DVec3::new(5000.0, 5000.0, 100.0), azimuth: 0.0, elevation: FRAC_PI_2, range: 1000.0, aspect: 1.6, viewport_h: 900.0 }
    }
    fn label(x: f64, y: f64, priority: f32) -> Label {
        Label { at: DVec3::new(x, y, 100.0), size: [60.0, 14.0], gap: 0.0, priority, line: 0 }
    }

    #[test]
    fn the_more_important_of_two_that_touch_is_kept_and_both_when_they_do_not() {
        let c = cam();
        let ft = c.ft_per_px(); // feet to a pixel at the target
        // 20 px apart: their 60-px boxes touch
        let near = [label(5000.0, 5000.0, 1.0), label(5000.0 + 20.0 * ft, 5000.0, 2.0)];
        assert_eq!(place(&near, &c, SIZE, &[], 100, &[]).iter().map(|p| p.label).collect::<Vec<_>>(), vec![1]);
        // 80 px apart: both
        let far = [label(5000.0, 5000.0, 1.0), label(5000.0 + 80.0 * ft, 5000.0, 2.0)];
        let p = place(&far, &c, SIZE, &[], 100, &[]);
        assert_eq!(p.len(), 2);
        assert!((p[1].centre[0] - 720.0).abs() < 0.01 && (p[1].centre[1] - 450.0).abs() < 0.01, "the target's label is at the centre: {:?}", p[1]);
        assert!((p[0].centre[0] - 800.0).abs() < 0.01, "and 80 px to its right: {:?}", p[0]);
    }

    #[test]
    fn what_was_shown_stays_shown_among_equals_and_the_count_is_capped() {
        let c = cam();
        let ft = c.ft_per_px();
        let two = [label(5000.0, 5000.0, 1.0), label(5000.0 + 20.0 * ft, 5000.0, 1.0)];
        assert_eq!(place(&two, &c, SIZE, &[], 100, &[])[0].label, 0, "equal: the lower index, every time");
        assert_eq!(place(&two, &c, SIZE, &[false, true], 100, &[])[0].label, 1, "but not against one already on screen");
        let many: Vec<Label> = (0..40).map(|k| label(4000.0 + k as f64 * 90.0 * ft / 2.0, 5000.0 + (k % 7) as f64 * 40.0 * ft, 1.0)).collect();
        assert_eq!(place(&many, &c, SIZE, &[], 5, &[]).len(), 5);
    }

    #[test]
    fn a_label_off_the_view_or_behind_the_eye_is_dropped_and_none_overlap() {
        let mut c = cam();
        let ft = c.ft_per_px();
        let l = [label(5000.0 + 715.0 * ft, 5000.0, 1.0), label(5000.0 + 5000.0 * ft, 5000.0, 9.0)];
        assert!(place(&l, &c, SIZE, &[], 100, &[]).is_empty(), "one hangs off the right edge, one is far off it");
        // tilted, with a crowd: whatever is kept, no two boxes touch
        c.elevation = 0.5;
        let crowd: Vec<Label> = (0..400).map(|k| label(4600.0 + (k % 20) as f64 * 37.0, 4700.0 + (k / 20) as f64 * 41.0, (k % 5) as f32)).collect();
        let p = place(&crowd, &c, SIZE, &[], 1000, &[]);
        assert!(p.len() > 10);
        for (a, pa) in p.iter().enumerate() {
            for pb in &p[a + 1..] {
                assert!((pa.centre[0] - pb.centre[0]).abs() >= 60.0 || (pa.centre[1] - pb.centre[1]).abs() >= 14.0, "{pa:?} and {pb:?} overlap");
            }
        }
        let behind = [label(5000.0, 3000.0, 1.0)];
        c.elevation = 0.1;
        c.range = 200.0;
        assert!(place(&behind, &c, SIZE, &[], 100, &[]).is_empty());
    }

    #[test]
    fn a_point_s_name_stands_beside_it_where_there_is_room_and_nothing_goes_under_a_panel() {
        let c = cam();
        let ft = c.ft_per_px();
        let well = |x: f64, y: f64| Label { at: DVec3::new(x, y, 100.0), size: [60.0, 14.0], gap: 8.0, priority: 1.0, line: 0 };
        // one well: its name to the right, clear of the symbol
        let p = place(&[well(5000.0, 5000.0)], &c, SIZE, &[], 100, &[]);
        assert_eq!(p[0].centre, [720.0 + 30.0 + 8.0, 450.0]);
        // two wells 10 px apart: the second cannot go right (the first's name is there), so it goes left
        let p = place(&[well(5000.0, 5000.0), well(5000.0 - 10.0 * ft, 5000.0)], &c, SIZE, &[], 100, &[]);
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].centre, [710.0 - 30.0 - 8.0, 450.0]);
        // a panel over the right-hand side: the name goes left of its well
        let p = place(&[well(5000.0, 5000.0)], &c, SIZE, &[], 100, &[[725.0, 0.0, 1440.0, 900.0]]);
        assert_eq!(p[0].centre, [720.0 - 30.0 - 8.0, 450.0]);
        // a panel over all of it: not shown
        assert!(place(&[well(5000.0, 5000.0), label(5000.0, 5000.0, 5.0)], &c, SIZE, &[], 100, &[[0.0, 0.0, 1440.0, 900.0]]).is_empty());
        // at the right edge of the view the name turns to the left
        let p = place(&[well(5000.0 + 700.0 * ft, 5000.0)], &c, SIZE, &[], 100, &[]);
        assert!((p[0].centre[0] - (1420.0 - 38.0)).abs() < 0.01, "{:?}", p[0]);
    }
}
