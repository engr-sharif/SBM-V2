//! Every shader module the engine makes, put together as it puts them, read,
//! checked, and turned into what WebGL2 is given: two files that use one name,
//! or a line one of the two graphics would refuse, fail here and not in a
//! browser. The modules are read out of the engine's own source.

use naga::{back::glsl, front::wgsl, valid::*};
use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn every_shader_the_engine_makes_is_one_both_graphics_take() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sbmm-web/src");
    let files: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
    let of = |ext: &str| files.iter().filter(|p| p.extension().is_some_and(|e| e == ext)).cloned().collect::<Vec<_>>();
    let (mut used, mut bad) = (BTreeSet::new(), Vec::new());
    let read = |n: &str| fs::read_to_string(dir.join(n)).unwrap();
    // those that are not one `concat!`: a file alone, and two with the round pipes' own file and the holes' numbers put before them
    let numbers = format!("\nconst MIN_FT: f32 = {:?};\nconst MIN_PX: f32 = {:?};\n", sbmm_core::columns::MIN_FT as f32, sbmm_core::columns::MIN_PX as f32);
    let mut modules = vec![(vec!["post.wgsl".to_string()], read("post.wgsl"))];
    for own in ["columns.wgsl", "wells.wgsl"] {
        modules.push((vec!["common.wgsl".into(), "round.wgsl".into(), own.into()], format!("{}\n{}{numbers}{}", read("common.wgsl"), read("round.wgsl"), read(own))));
    }
    for rs in of("rs") {
        let text = fs::read_to_string(&rs).unwrap();
        for part in text.split("concat!(include_str!(").skip(1) {
            let mut names: Vec<String> = part.split("))").next().unwrap().split('"').skip(1).step_by(2).map(String::from).collect();
            names.retain(|n| n.ends_with(".wgsl"));
            let src: String = names.iter().map(|n| read(n)).collect();
            modules.push((names, src));
        }
    }
    // the ground's is made without its parts as well, for a renderer in software: with each left out, and with all of them
    let (names, whole) = modules.iter().find(|m| m.0.last().is_some_and(|n| n == "terrain.wgsl")).cloned().expect("the ground's shader");
    let parts: Vec<&str> = whole.lines().filter_map(|l| l.strip_prefix("const ")?.split_once(": bool = true;").map(|p| p.0)).collect();
    assert_eq!(parts, ["FINE", "SKIES", "YEARS", "RAINS", "CASTS", "CUTS", "READS"]);
    let off = |src: String, p: &str| src.replace(&format!("const {p}: bool = true;"), &format!("const {p}: bool = false;"));
    for p in &parts {
        modules.push(([names.clone(), vec![format!("(no {p})")]].concat(), off(whole.clone(), p)));
    }
    modules.push(([names, vec!["(bare)".into()]].concat(), parts.iter().fold(whole.clone(), |s, p| off(s, p))));
    for (names, src) in modules {
        used.extend(names.iter().cloned());
        let label = names.join(" + ");
        let m = match wgsl::parse_str(&src) {
            Ok(m) => m,
            Err(e) => { bad.push(format!("{label}\n{}", e.emit_to_string(&src))); continue }
        };
        let info = match Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&m) {
            Ok(i) => i,
            Err(e) => { bad.push(format!("{label}\n{}", e.emit_to_string(&src))); continue }
        };
        // a fragment of WebGL2 is promised sixteen textures and no more
        let textures = |ep: usize| m.global_variables.iter().filter(|(h, v)| matches!(m.types[v.ty].inner, naga::TypeInner::Image { .. }) && !info.get_entry_point(ep)[*h].is_empty()).count();
        for (k, ep) in m.entry_points.iter().enumerate() {
            if textures(k) > 16 {
                bad.push(format!("{label}: {} reads {} textures", ep.name, textures(k)));
            }
            let o = glsl::Options { version: glsl::Version::Embedded { version: 300, is_webgl: true }, ..Default::default() };
            let p = glsl::PipelineOptions { shader_stage: ep.stage, entry_point: ep.name.clone(), multiview: None };
            let mut out = String::new();
            if let Err(e) = glsl::Writer::new(&mut out, &m, &info, &o, &p, naga::proc::BoundsCheckPolicies::default()).and_then(|mut w| w.write()) {
                bad.push(format!("{label}: {} — {e}", ep.name));
            }
        }
    }
    let missed: Vec<_> = of("wgsl").iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).filter(|n| !used.contains(n)).collect();
    assert!(missed.is_empty(), "no module was found that uses {missed:?}");
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}
