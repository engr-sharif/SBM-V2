//! The Northwest Pit cap designs (js/capdesign.js): each design file whole, as
//! a chunk of its own, and its layers declared in the catalog.
//!
//! `data/cap_design.json` is the one in use when the app is first opened; every
//! `data/cap_design_<x>.json` beside it is another built in design, in the
//! order of their names (the current app's rule for its payloads). The file
//! travels as it is, deflated: the app reads the same text the builder read,
//! by the same reader, so there is no second form of a design to fall out of
//! step with the first. It is fetched when a row of it is first switched on.

use crate::layers::{read, J};
use crate::{Grid, R};
use sbmm_core::capdesign::{self, Design};
use sbmm_core::catalog::{Catalog, DesignDecl};
use std::fs;
use std::path::Path;

/// What a design's key begins with; its revision is the rest.
pub const KEY: &str = "d/cap_";

/// The design files there are, the first one first: `(path in the repository, its text)`.
fn files(repo: &Path) -> R<Vec<(String, String)>> {
    let mut more: Vec<String> = fs::read_dir(repo.join("data"))
        .map_err(|e| format!("data: {e}"))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("cap_design_") && n.ends_with(".json"))
        .collect();
    more.sort();
    let mut out = Vec::new();
    for n in std::iter::once("cap_design.json".to_string()).chain(more) {
        let rel = format!("data/{n}");
        if let Ok(t) = fs::read_to_string(repo.join(&rel)) {
            out.push((rel, t));
        }
    }
    Ok(out)
}

/// The box the survey's grids lie in, world feet.
fn site(stack: &[Grid], origin: [f64; 2]) -> [f64; 4] {
    let e = stack.iter().map(|g| g.extent()).fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |a, e| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])]);
    [origin[0] + e[0] as f64, origin[1] + e[1] as f64, origin[0] + e[2] as f64, origin[1] + e[3] as f64]
}

fn design(rel: &str, text: &str, site: [f64; 4]) -> R<Design> {
    capdesign::read(text, Some(site)).map_err(|e| format!("{rel}: {e}"))
}

/// The designs as the catalog declares them, and their files as chunks.
#[allow(clippy::type_complexity)]
pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<(Vec<DesignDecl>, Vec<(String, Vec<u8>)>)> {
    let (mut decls, mut chunks): (Vec<DesignDecl>, Vec<(String, Vec<u8>)>) = (Vec::new(), Vec::new());
    for (rel, text) in files(repo)? {
        let d = design(&rel, &text, site(stack, origin))?;
        let slug: String = d.rev.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let key = format!("{KEY}{slug}");
        // two files of one revision: the first is the one (the current app's rule)
        if decls.iter().any(|o| o.rev == d.rev || o.chunk == key) {
            println!("cap design: {rel} is revision {} again: left out", d.rev);
            continue;
        }
        let bytes = capdesign::pack(&text);
        println!("cap design: {rel}, {}: {} layers, {} nodes of cap from {:.2} to {:.2} ft, {} bytes as {key}", d.rev, d.layers.len(), d.nodes, d.lo, d.hi, bytes.len());
        decls.push(DesignDecl { chunk: key.clone(), rev: d.rev.clone(), date: d.date.clone(), title: d.title.clone(), layers: d.build(&key).iter().map(|b| b.decl().clone()).collect() });
        chunks.push((key, bytes));
    }
    Ok((decls, chunks))
}

/// Each design read back from the pack against the file in `data/`: the text
/// byte for byte, the layers the catalog declares against the file's own words
/// (read here with another reader), and that none is in the boot bundle.
pub fn verify(repo: &Path, stack: &[Grid], origin: [f64; 2], cat: &Catalog, file: &dyn Fn(&str) -> R<Vec<u8>>, boot: &[String]) -> R<String> {
    let mut said = Vec::new();
    let mut left: Vec<&DesignDecl> = cat.designs.iter().collect();
    for (rel, text) in files(repo)? {
        let j = read(repo, &rel)?.unwrap_or(J::Null);
        let rev = j.get("rev").s().unwrap_or("").to_string();
        let Some(k) = left.iter().position(|d| d.rev == rev) else { return Err(format!("{rel} ({rev}) is not among the pack's designs")) };
        let d = left.remove(k);
        if boot.contains(&d.chunk) {
            return Err(format!("{} is in the boot bundle", d.chunk));
        }
        let back = capdesign::unpack(&file(&d.chunk)?)?;
        if back != text {
            return Err(format!("{} is not {rel}", d.chunk));
        }
        let read = design(&rel, &back, site(stack, origin))?;
        let theirs = j.get("layers").arr();
        if d.layers.len() != theirs.len() + 2 {
            return Err(format!("{rel}: {} layers declared for {}", d.layers.len(), theirs.len()));
        }
        let mut n = 0;
        for ((l, t), b) in d.layers.iter().zip(theirs).zip(read.build(&d.chunk)) {
            let named = t.get("key").s().zip(t.get("name").s());
            let feats = t.get("features").arr();
            if named != Some((l.id.trim_start_matches(capdesign::PREFIX), l.label.as_str())) || l.on || b.layer.geom.features.len() != feats.len() || b.decl() != l {
                return Err(format!("{rel}: layer {} is not the file's", l.id));
            }
            for (f, s) in b.layer.geom.features.iter().zip(feats) {
                let mine: Vec<[f64; 2]> = b.layer.geom.parts_of(f).iter().flat_map(|p| b.layer.geom.part(p).to_vec()).collect();
                let pts: Vec<[f64; 2]> = if s.get("pt").arr().is_empty() { sbmm_core::layer::path(s.get("pts")) } else { sbmm_core::layer::xy(s.get("pt")).into_iter().collect() };
                // (a closed ring may be written with its first point again, or without)
                if mine.first() != pts.first() || mine.len().abs_diff(pts.len()) > 1 || !mine.iter().zip(&pts).all(|(a, b)| a == b) {
                    return Err(format!("{rel}: a feature of {} is not where the file has it", l.id));
                }
                n += 1;
            }
        }
        said.push(format!("{rev}: {rel} byte for byte, {} layers, {n} features, {} nodes of cap", theirs.len(), read.nodes));
    }
    if let Some(d) = left.first() {
        return Err(format!("{} has no file in data/", d.chunk));
    }
    Ok(if said.is_empty() { "none".into() } else { said.join("; ") })
}
