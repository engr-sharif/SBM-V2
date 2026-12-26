//! What is built on the site and is not a building, for the view to stand up:
//! EA's fence lines and its power poles (its CAD, by way of
//! `data/design_gis.json`), each post and each pole on the ground the survey's
//! grids give there (`sbmm_core::standing`).
//!
//! The lines and the points stay the layers they are (`design/gis_fence`,
//! `design/gis_util`): these two add nothing EA drew, and say what is only a
//! common one — how tall a fence or a pole is, and what it is made of.

use crate::trees::{ground, source};
use crate::{Grid, R};
use sbmm_core::standing::{Fences, Poles, FENCE_FT, POST_EVERY_FT};
use std::path::Path;

/// The pack keys of the two.
pub const FENCES: &str = "s/fences";
pub const POLES: &str = "s/poles";

/// The features of one of EA's layers, `keep` those wanted.
fn features(repo: &Path, layer: &str, keep: impl Fn(&serde_json::Value) -> bool) -> R<Option<Vec<serde_json::Value>>> {
    let p = repo.join("data/design_gis.json");
    if !p.exists() {
        return Ok(None);
    }
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?;
    let all = g["features"].as_array().ok_or("design_gis.json has no features")?;
    Ok(Some(all.iter().filter(|f| f["properties"]["layer"] == layer && keep(f)).cloned().collect()))
}

fn xy(p: &serde_json::Value) -> Option<[f64; 2]> {
    Some([p[0].as_f64()?, p[1].as_f64()?])
}

/// EA's fence lines, as it drew them.
fn lines(repo: &Path) -> R<Option<Vec<Vec<[f64; 2]>>>> {
    Ok(features(repo, "fence", |f| f["geometry"]["type"] == "LineString")?.map(|l| l.iter().map(|f| f["geometry"]["coordinates"].as_array().map(|c| c.iter().filter_map(xy).collect()).unwrap_or_default()).collect()))
}

/// Its power poles.
fn points(repo: &Path) -> R<Option<Vec<[f64; 2]>>> {
    let pole = |f: &serde_json::Value| f["properties"]["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("power pole"));
    Ok(features(repo, "util", pole)?.map(|l| l.iter().filter_map(|f| xy(&f["geometry"]["coordinates"])).collect()))
}

/// The fences as the pack carries them.
pub fn fences(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Vec<u8>>> {
    let Some(lines) = lines(repo)? else { return Ok(None) };
    let mut f = Fences::default();
    for l in &lines {
        f.line(l, |x, y| ground(stack, origin, x, y));
    }
    Ok((!f.posts.is_empty()).then(|| f.to_bytes(origin)))
}

/// The poles, each with the tree of the lidar's that it is.
pub fn poles(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Vec<u8>>> {
    let Some(points) = points(repo)? else { return Ok(None) };
    let mut p = Poles::stand(&points, |x, y| ground(stack, origin, x, y));
    if let Some(t) = source(repo)? {
        p.known(t.iter().map(|t| ([t.x, t.y], t.h as f64, t.r as f64, t.id)));
    }
    Ok((!p.list.is_empty()).then(|| p.to_bytes(origin)))
}

/// What a chunk of fences holds, in words.
pub fn said_fences(bytes: &[u8]) -> R<String> {
    let f = Fences::from_bytes(bytes).map_err(|e| format!("{FENCES}: {e}"))?;
    let (drawn, stood) = f.lines.iter().fold((0.0, 0.0), |a, l| (a.0 + l.drawn_ft as f64, a.1 + l.stood_ft as f64));
    Ok(format!("{} fence lines, {drawn:.0} ft as drawn, {stood:.0} ft of it stands on {} posts", f.lines.len(), f.posts.len()))
}
pub fn said_poles(bytes: &[u8]) -> R<String> {
    let p = Poles::from_bytes(bytes).map_err(|e| format!("{POLES}: {e}"))?;
    Ok(format!("{} power poles, {} of them in the lidar's trees as well", p.list.len(), p.list.iter().filter(|p| p.tree > 0).count()))
}

/// The fences read back from the pack against EA's lines and the survey's
/// grids: every post on the line it is of, in order along it, no two further
/// apart than posts are, each on the ground there; the lines as long as EA
/// drew them; and the bytes those a second build makes.
pub fn verify_fences(repo: &Path, stack: &[Grid], origin: [f64; 2], chunk: &[u8]) -> R<String> {
    let f = Fences::from_bytes(chunk).map_err(|e| format!("{FENCES}: {e}"))?;
    let src = lines(repo)?.ok_or("data/design_gis.json is gone")?;
    if f.lines.len() != src.len() {
        return Err(format!("{FENCES}: {} lines in the pack, {} in the source", f.lines.len(), src.len()));
    }
    let (mut first, mut worst) = (0usize, 0.0f64);
    for (k, (l, s)) in f.lines.iter().zip(&src).enumerate() {
        let len: f64 = s.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        if (l.drawn_ft as f64 - len).abs() > 0.02 {
            return Err(format!("{FENCES}: line {k} is {} ft in the pack, {len:.2} in the source", l.drawn_ft));
        }
        for p in &f.posts[first..l.end as usize] {
            // where the line is that far along it
            let (mut left, mut at) = (p.along, s[s.len() - 1]);
            for w in s.windows(2) {
                let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if left <= d {
                    at = [w[0][0] + (w[1][0] - w[0][0]) * left / d.max(1e-9), w[0][1] + (w[1][1] - w[0][1]) * left / d.max(1e-9)];
                    break;
                }
                left -= d;
            }
            if (p.p[0] - at[0]).hypot(p.p[1] - at[1]) > 0.02 {
                return Err(format!("{FENCES}: a post of line {k} is off the line at {:.1} ft along", p.along));
            }
            let z = ground(stack, origin, p.p[0], p.p[1]).or_else(|| ground(stack, origin, at[0], at[1])).ok_or(format!("{FENCES}: a post of line {k} stands where the survey has no ground"))?;
            worst = worst.max((p.p[2] - z).abs());
        }
        first = l.end as usize;
    }
    if worst > 0.1 {
        return Err(format!("{FENCES}: a post stands {worst:.3} ft off the ground the grids give"));
    }
    // (a side is cut into the nearest whole number of bays: a bay is never more than half as long again)
    if let Some((a, b)) = f.bays().find(|(a, b)| b.along - a.along > POST_EVERY_FT * 1.5 + 0.01 || b.along <= a.along) {
        return Err(format!("{FENCES}: posts at {:.1} and {:.1} ft along", a.along, b.along));
    }
    if fences(repo, stack, origin)?.as_deref() != Some(chunk) {
        return Err(format!("{FENCES}: not what the sources make"));
    }
    Ok(format!("{}, each on EA's line and on the grids' ground to {worst:.3} ft; drawn {FENCE_FT} ft high", said_fences(chunk)?))
}

/// The poles read back: each at one of EA's points, on the ground there, its
/// crossarm square to the nearest other; and the bytes those a second build makes.
pub fn verify_poles(repo: &Path, stack: &[Grid], origin: [f64; 2], chunk: &[u8]) -> R<String> {
    let p = Poles::from_bytes(chunk).map_err(|e| format!("{POLES}: {e}"))?;
    let src = points(repo)?.ok_or("data/design_gis.json is gone")?;
    let want: Vec<([f64; 2], f64)> = src.iter().filter_map(|q| Some((*q, ground(stack, origin, q[0], q[1])?))).collect();
    if p.list.len() != want.len() {
        return Err(format!("{POLES}: {} poles in the pack, {} of EA's points have ground", p.list.len(), want.len()));
    }
    for (k, (g, (q, z))) in p.list.iter().zip(&want).enumerate() {
        let near = src.iter().filter(|o| *o != q).map(|o| [o[0] - q[0], o[1] - q[1]]).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1]))).unwrap_or([0.0, 1.0]);
        let square = (near[0] * g.turn.cos() + near[1] * g.turn.sin()).abs() / near[0].hypot(near[1]);
        if (g.p[0] - q[0]).hypot(g.p[1] - q[1]) > 0.01 || (g.p[2] - z).abs() > 0.02 || square > 1e-3 {
            return Err(format!("{POLES}: pole {k} is not EA's, on its ground and square to the next: {g:?}"));
        }
    }
    if poles(repo, stack, origin)?.as_deref() != Some(chunk) {
        return Err(format!("{POLES}: not what the sources make"));
    }
    Ok(format!("{}, each at EA's point and on the grids' ground", said_poles(chunk)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What EA drew, where the repository is there to be read: 90 fence lines, 39,658 ft of them, and 86 power poles
    /// among its utility points. (Where each post stands against the grids is `--verify`'s, which has them.)
    #[test]
    fn eas_fences_and_poles_are_all_there() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let (Some(l), Some(p)) = (lines(&repo).unwrap(), points(&repo).unwrap()) else { return };
        assert_eq!((l.len(), p.len()), (90, 86));
        // on ground that is everywhere, every foot of them stands, and no bay is as long as two
        let mut f = Fences::default();
        for s in &l {
            f.line(s, |_, _| Some(1000.0));
        }
        let (drawn, stood) = f.lines.iter().fold((0.0, 0.0), |a, l| (a.0 + l.drawn_ft as f64, a.1 + l.stood_ft as f64));
        assert!((drawn - 39_657.8).abs() < 0.5 && (stood - drawn).abs() < 0.5, "{drawn} {stood}");
        assert!(f.bays().all(|(a, b)| (b.p[0] - a.p[0]).hypot(b.p[1] - a.p[1]) <= POST_EVERY_FT * 1.5 + 1e-6));
    }
}
