//! What is built on the site and is not a building, for the view to stand up:
//! EA's fence lines and its power poles (its CAD, by way of
//! `data/design_gis.json`), each post and each pole on the ground the survey's
//! grids give there (`sbmm_core::standing`).
//!
//! The lines and the points stay the layers they are (`design/gis_fence`,
//! `design/gis_util`): these two add nothing EA drew, and say what is only a
//! common one — how tall a fence is, a pole the lidar did not measure, and what
//! they are made of. The wires between the poles are the lidar's (`wires`).

use crate::trees::{ground, source};
use crate::wires::{self, Span, Tops};
use crate::{Grid, R};
use sbmm_core::standing::{Fences, Poles, FENCE_FT, FROM_NONE, FROM_SITE_LIDAR, FROM_USGS_LIDAR, HELD_FT, POST_EVERY_FT};
use sbmm_core::trees::Tree;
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

/// The poles and their wires, and which of the lidar's trees they were taken for.
pub struct Power {
    pub poles: Poles,
    pub spans: Vec<Span>,
    /// The rows of the trees' table that are poles; that are a wire the lidar saw; that are a row on one sag.
    pub gone: [Vec<u32>; 3],
}

/// The table's trees on their ground.
fn on_ground(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Vec<Tree>> {
    Ok(source(repo)?.unwrap_or_default().into_iter().filter_map(|t| Some(Tree { z: ground(stack, origin, t.x, t.y)? as f32, ..t })).collect())
}

pub fn power(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Power>> {
    let Some(points) = points(repo)? else { return Ok(None) };
    let mut poles = Poles::stand(&points, |x, y| ground(stack, origin, x, y));
    if poles.list.is_empty() {
        return Ok(None);
    }
    let trees = on_ground(repo, stack, origin)?;
    let known: Vec<u32> = poles.known(trees.iter().map(|t| ([t.x, t.y], t.h as f64, t.r as f64, t.id, t.src))).into_iter().filter(|t| *t > 0).collect();
    let spans = match crate::read_canopy(repo)? {
        Some(canopy) => wires::spans(&Tops { canopy, stack, origin }, &poles, 0.0),
        None => Vec::new(),
    };
    let rest: Vec<Tree> = trees.into_iter().filter(|t| !known.contains(&t.id)).collect();
    let [on, row] = wires::taken(&rest, &poles, &spans);
    wires::hang(&mut poles, &spans);
    Ok(Some(Power { poles, spans, gone: [known, on, row] }))
}

/// The poles and the wires as the pack carries them.
pub fn poles(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Vec<u8>>> {
    Ok(power(repo, stack, origin)?.map(|p| p.poles.to_bytes(origin)))
}

/// What a chunk of fences holds, in words.
pub fn said_fences(bytes: &[u8]) -> R<String> {
    let f = Fences::from_bytes(bytes).map_err(|e| format!("{FENCES}: {e}"))?;
    let (drawn, stood) = f.lines.iter().fold((0.0, 0.0), |a, l| (a.0 + l.drawn_ft as f64, a.1 + l.stood_ft as f64));
    Ok(format!("{} fence lines, {drawn:.0} ft as drawn, {stood:.0} ft of it stands on {} posts", f.lines.len(), f.posts.len()))
}
pub fn said_poles(bytes: &[u8]) -> R<String> {
    let p = Poles::from_bytes(bytes).map_err(|e| format!("{POLES}: {e}"))?;
    let from = |k: u8| p.list.iter().filter(|p| p.from == k).count();
    let mut joined: Vec<[u16; 2]> = p.wires.iter().map(|w| w.poles).collect();
    joined.dedup();
    let ft: f64 = joined.iter().map(|w| { let at = |k: usize| p.list[w[k] as usize].p; (at(1)[0] - at(0)[0]).hypot(at(1)[1] - at(0)[1]) }).sum();
    Ok(format!("{} power poles ({} as high as the site's lidar has them, {} as the USGS's has, {} at the common 34 ft); {} wires over {} spans, {ft:.0} ft", p.list.len(), from(FROM_SITE_LIDAR), from(FROM_USGS_LIDAR), from(FROM_NONE), p.wires.len(), joined.len()))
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

/// The poles read back: each at one of EA's points, on the ground there, no
/// higher or lower than a pole is; each wire from pole to pole at the heights
/// the lidar's tops have; no span, and no tree that would be one, found along
/// the same ways moved 15, 20 and 25 ft to the side; and the bytes those a
/// second build makes.
pub fn verify_poles(repo: &Path, stack: &[Grid], origin: [f64; 2], chunk: &[u8]) -> R<String> {
    let p = Poles::from_bytes(chunk).map_err(|e| format!("{POLES}: {e}"))?;
    let src = points(repo)?.ok_or("data/design_gis.json is gone")?;
    let want: Vec<([f64; 2], f64)> = src.iter().filter_map(|q| Some((*q, ground(stack, origin, q[0], q[1])?))).collect();
    if p.list.len() != want.len() {
        return Err(format!("{POLES}: {} poles in the pack, {} of EA's points have ground", p.list.len(), want.len()));
    }
    for (k, (g, (q, z))) in p.list.iter().zip(&want).enumerate() {
        if (g.p[0] - q[0]).hypot(g.p[1] - q[1]) > 0.01 || (g.p[2] - z).abs() > 0.02 || !(20.0..=50.0).contains(&g.h) {
            return Err(format!("{POLES}: pole {k} is not EA's, on its ground and a pole's height: {g:?}"));
        }
    }
    let again = power(repo, stack, origin)?.ok_or("data/design_gis.json is gone")?;
    if again.poles.to_bytes(origin) != chunk {
        return Err(format!("{POLES}: not what the sources make"));
    }
    // two spans that meet at a pole were fitted apart: how nearly they come to it at one height
    let mut meet: Vec<f64> = Vec::new();
    for k in 0..p.list.len() {
        let ends: Vec<f64> = again.spans.iter().filter_map(|s| s.poles.iter().position(|q| *q == k).map(|e| s.end(e))).collect();
        meet.extend(ends.iter().enumerate().flat_map(|(i, a)| ends[i + 1..].iter().map(move |b| (a - b).abs())));
    }
    meet.sort_by(f64::total_cmp);
    for w in &p.wires {
        for (k, e) in [(0, w.a), (1, w.b)] {
            let q = &p.list[w.poles[k] as usize];
            if (e[0] - q.p[0]).hypot(e[1] - q.p[1]) > 4.0 || e[2] > q.p[2] + q.h as f64 - HELD_FT + 0.02 || e[2] < q.p[2] + 16.0 {
                return Err(format!("{POLES}: a wire of pole {} ends in the air: {w:?}", w.poles[k]));
            }
        }
    }
    let mut stray: (Vec<String>, usize) = (Vec::new(), 0);
    if let Some(canopy) = crate::read_canopy(repo)? {
        let tops = Tops { canopy, stack, origin };
        let trees = on_ground(repo, stack, origin)?;
        let gone: Vec<u32> = again.gone.concat();
        for aside in wires::ASIDE_FT {
            // (a way moved aside may come upon the wire of the one beside it: that is a wire)
            stray.0.extend(wires::spans(&tops, &again.poles, aside).iter().filter(|s| !s.among(&again.spans)).map(|s| format!("{aside} ft from the way between poles {} and {} ({:.0} %, {:.2} ft)", s.poles[0], s.poles[1], s.seen * 100.0, s.rms)));
            stray.1 += wires::rows(&trees, &again.poles, aside, &gone).len() + wires::tops_on(&trees, &again.spans, aside).iter().filter(|t| !gone.contains(t)).count();
        }
    }
    if stray != (Vec::new(), 0) {
        return Err(format!("{POLES}: where there is no wire a span is found {:?}, and {} trees that would be one", stray.0, stray.1));
    }
    let [seen, rms] = again.spans.iter().fold([1.0f64, 0.0], |a, s| [a[0].min(s.seen), a[1].max(s.rms)]);
    let low = p.wires.iter().map(|w| w.down).fold(0.0, f32::max);
    Ok(format!("{}, each pole at EA's point and on the grids' ground; every span seen over {:.0} % of its length or more, within {rms:.2} ft (rms) of one sag, the deepest {low:.1} ft; two that share a pole come to it {:.1} ft apart (median of {}); no other span, and no tree that would be a wire, along the same ways moved 15, 20 and 25 ft aside", said_poles(chunk)?, seen * 100.0, meet.get(meet.len() / 2).copied().unwrap_or(0.0), meet.len()))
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

    /// The poles, their wires and the trees they were taken for, from the repository's own lidar. Long unless built to be quick.
    #[test]
    fn the_wires_the_lidar_saw_are_where_the_poles_are() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        if cfg!(debug_assertions) || !repo.join("data/chm.png").exists() {
            return;
        }
        let (stack, origin) = crate::load_grids(&repo).unwrap();
        let p = power(&repo, &stack, origin).unwrap().unwrap();
        assert_eq!((p.spans.len(), p.poles.wires.len()), (16, 32));
        assert_eq!(p.gone.each_ref().map(|g| g.len()), [53, 64, 13]);
        println!("{}", verify_poles(&repo, &stack, origin, &p.poles.to_bytes(origin)).unwrap());
    }
}
