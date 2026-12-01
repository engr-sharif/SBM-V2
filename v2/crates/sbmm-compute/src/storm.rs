//! The storm network as it travels in the pack.
//!
//! The repository keeps the network as its builder wrote it
//! (`data/storm_network.json`): structures, conduits, where each was drawn or
//! surveyed. What an analysis needs is that and two things worked out from the
//! ground — the lidar at each structure, and where a pipe mouth the lidar
//! never saw meets ground it did (`Network::prepare`). Both are worked out
//! ONCE, when the pack is built, over the same rasters the pack's tiles are
//! cut from, and the network goes into the pack prepared: the chunk `storm`.

use sbmm_kernels::network::{Link, Mouth, Network, Node, CAPTURE_FT};
use sbmm_kernels::overtop::SurveyFacts;
use sbmm_kernels::Grid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The pack's key for it.
pub const CHUNK: &str = "storm";

#[derive(Serialize, Deserialize)]
struct PMouth {
    x: f64,
    y: f64,
    z: Option<f64>,
    moved_ft: Option<f64>,
    ground_ft: f64,
    unfound: bool,
}
#[derive(Serialize, Deserialize)]
struct PNode {
    id: String,
    name: String,
    kind: String,
    x: f64,
    y: f64,
    invert_ft: Option<f64>,
    rim_ft: Option<f64>,
    ground_ft: Option<f64>,
    mouth: Option<PMouth>,
}
#[derive(Serialize, Deserialize)]
struct PLink {
    id: String,
    label: String,
    from: usize,
    to: usize,
    length_ft: f64,
    size_in: Option<f64>,
    broken: bool,
    source: String,
    pts: Vec<[f64; 2]>,
}
/// What the August-2026 survey measured at the impoundment, as the
/// overtopping analysis takes it (`SurveyFacts`).
#[derive(Serialize, Deserialize)]
struct PFacts {
    water_level: Option<f64>,
    water_xy: [f64; 2],
    pipe_invert: Option<f64>,
    wall_crest: Option<f64>,
}
#[derive(Serialize, Deserialize)]
struct Packed {
    capture_ft: f64,
    nodes: Vec<PNode>,
    links: Vec<PLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    survey: Option<PFacts>,
    /// What each conduit is made of, by its place in `links` (none: not recorded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    materials: Vec<Option<String>>,
}

/// The survey's facts from its dataset (`data/datasets/ds_survey_2026.json`),
/// reduced as the current app reduces them (`js/water.js` `surveyFacts`): the
/// water-level shot, the two discharge pipes' inverts (their mean, to a
/// hundredth), and the lowest surveyed top of the sandbag wall. `None` when
/// the dataset has no water-level shot: there is then nothing to apply.
pub fn facts_from_dataset(d: &Value) -> Option<SurveyFacts> {
    let pts = d["points"].as_array()?;
    let z = |p: &Value| p["a"]["elevation"].as_f64().filter(|v| v.is_finite());
    let by = |id: &str| pts.iter().find(|p| p["id"] == id);
    let wl = by("Water Level")?;
    let inverts: Vec<f64> = ["SD PIPE N", "SD PIPE S"].iter().filter_map(|id| z(by(id)?)).collect();
    let tops: Vec<f64> = pts.iter().filter(|p| p["a"]["measure_on"].as_str().is_some_and(|s| s.to_lowercase().contains("top of sand bags"))).filter_map(z).collect();
    Some(SurveyFacts::from_shots(z(wl), [wl["x"].as_f64()?, wl["y"].as_f64()?], &inverts, &tops))
}

/// The survey's facts a packed network carries, if it carries any.
pub fn facts_in(s: &str) -> Option<SurveyFacts> {
    let p: Packed = serde_json::from_str(s).ok()?;
    p.survey.map(|f| SurveyFacts { water_level: f.water_level, water_xy: f.water_xy, pipe_invert: f.pipe_invert, wall_crest: f.wall_crest })
}

/// What a conduit is called on a card: its id in words, without the numbers
/// that tell its runs apart (`road_drain_8_9` is "road drain").
pub fn said(id: &str) -> String {
    let words: Vec<&str> = id.split('_').filter(|w| !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit())).collect();
    if words.is_empty() {
        id.to_string()
    } else {
        words.join(" ")
    }
}

/// The network of `data/storm_network.json`, prepared over the whole grids
/// (finest first).
pub fn from_source(d: &Value, stack: &[Grid]) -> Result<Network, String> {
    let opt = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut nodes = Vec::new();
    for n in d["nodes"].as_array().ok_or("the network has no nodes")? {
        let (Some(x), Some(y)) = (n["x"].as_f64(), n["y"].as_f64()) else { return Err(format!("node {} has no place", n["id"])) };
        nodes.push(Node { id: text(&n["id"]), name: text(&n["name"]), kind: text(&n["kind"]), x, y, invert_ft: opt(&n["invert_ft"]), rim_ft: opt(&n["rim_ft"]), ground_ft: None, mouth: None });
    }
    let at = |id: &Value| nodes.iter().position(|n| Some(n.id.as_str()) == id.as_str()).ok_or(format!("a conduit names a node there is not: {id}"));
    let mut links = Vec::new();
    for c in d["conduits"].as_array().ok_or("the network has no conduits")? {
        let pts: Vec<[f64; 2]> = c["pts"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
        links.push(Link {
            id: text(&c["id"]),
            label: said(c["id"].as_str().unwrap_or("")),
            from: at(&c["from"])?,
            to: at(&c["to"])?,
            length_ft: c["length_ft"].as_f64().unwrap_or(f64::NAN),
            size_in: opt(&c["size_in"]),
            broken: c["status"].as_str() == Some("broken"),
            source: text(&c["source"]),
            pts,
        });
    }
    let mut n = Network { nodes, links, capture_ft: CAPTURE_FT };
    n.prepare(stack);
    Ok(n)
}

pub fn to_json(n: &Network) -> String {
    to_json_with(n, None)
}

/// What each conduit of `data/storm_network.json` is made of, in the order
/// `from_source` reads them: the pipe's material as the drawing or the survey
/// records it, none where neither does.
pub fn materials_of(d: &Value) -> Vec<Option<String>> {
    d["conduits"].as_array().map(|a| a.iter().map(|c| c["material"].as_str().filter(|m| !m.is_empty()).map(String::from)).collect()).unwrap_or_default()
}

/// The same, read back out of the packed network.
pub fn materials_in(s: &str) -> Vec<Option<String>> {
    serde_json::from_str::<Packed>(s).map(|p| p.materials).unwrap_or_default()
}

/// The network, and with it what the survey measured at the impoundment.
pub fn to_json_with(n: &Network, facts: Option<&SurveyFacts>) -> String {
    to_json_full(n, facts, &[])
}

/// The network, the survey's facts, and what each conduit is made of.
pub fn to_json_full(n: &Network, facts: Option<&SurveyFacts>, materials: &[Option<String>]) -> String {
    let p = Packed {
        materials: if materials.iter().any(|m| m.is_some()) { materials.to_vec() } else { Vec::new() },
        survey: facts.map(|f| PFacts { water_level: f.water_level, water_xy: f.water_xy, pipe_invert: f.pipe_invert, wall_crest: f.wall_crest }),
        capture_ft: n.capture_ft,
        nodes: n
            .nodes
            .iter()
            .map(|n| PNode {
                id: n.id.clone(),
                name: n.name.clone(),
                kind: n.kind.clone(),
                x: n.x,
                y: n.y,
                invert_ft: n.invert_ft,
                rim_ft: n.rim_ft,
                ground_ft: n.ground_ft,
                mouth: n.mouth.as_ref().map(|m| PMouth { x: m.x, y: m.y, z: m.z, moved_ft: m.moved_ft, ground_ft: m.ground_ft, unfound: m.unfound }),
            })
            .collect(),
        links: n.links.iter().map(|l| PLink { id: l.id.clone(), label: l.label.clone(), from: l.from, to: l.to, length_ft: l.length_ft, size_in: l.size_in, broken: l.broken, source: l.source.clone(), pts: l.pts.clone() }).collect(),
    };
    serde_json::to_string(&p).expect("a network serialises")
}

pub fn from_json(s: &str) -> Result<Network, String> {
    let p: Packed = serde_json::from_str(s).map_err(|e| e.to_string())?;
    let n = p.nodes.len();
    if p.links.iter().any(|l| l.from >= n || l.to >= n) {
        return Err("a conduit names a node there is not".into());
    }
    Ok(Network {
        capture_ft: p.capture_ft,
        nodes: p
            .nodes
            .into_iter()
            .map(|n| Node { id: n.id, name: n.name, kind: n.kind, x: n.x, y: n.y, invert_ft: n.invert_ft, rim_ft: n.rim_ft, ground_ft: n.ground_ft, mouth: n.mouth.map(|m| Mouth { x: m.x, y: m.y, z: m.z, moved_ft: m.moved_ft, ground_ft: m.ground_ft, unfound: m.unfound }) })
            .collect(),
        links: p.links.into_iter().map(|l| Link { id: l.id, label: l.label, from: l.from, to: l.to, length_ft: l.length_ft, size_in: l.size_in, broken: l.broken, source: l.source, pts: l.pts }).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conduit_is_called_by_its_id_in_words() {
        assert_eq!((said("road_drain_8_9"), said("herman_pipe_s"), said("green_outlet"), said("12")), ("road drain".to_string(), "herman pipe s".to_string(), "green outlet".to_string(), "12".to_string()));
    }

    #[test]
    fn a_network_travels_whole_and_a_bad_one_is_refused() {
        let d: Value = serde_json::from_str(r#"{"nodes":[{"id":"a","name":"A","kind":"grate","x":10,"y":10,"invert_ft":null},{"id":"b","name":"B","kind":"outfall","x":40,"y":10,"invert_ft":98.5}],
            "conduits":[{"id":"a_b_1","from":"a","to":"b","pts":[[10,10],[40,10]],"length_ft":30,"size_in":24,"source":"cad_line","status":"assumed_working"}]}"#).unwrap();
        // a plane falling east
        let g = Grid::whole(0.0, 0.0, 1.0, 60, 30, (0..60 * 30).map(|k| 110.0 - (k % 60) as f32 * 0.1).collect());
        let n = from_source(&d, &[g]).unwrap();
        assert_eq!((n.links[0].label.as_str(), n.links[0].from, n.links[0].to, n.nodes[0].ground_ft), ("a b", 0, 1, Some(109.0)));
        let back = from_json(&to_json(&n)).unwrap();
        assert_eq!(to_json(&back), to_json(&n));
        assert_eq!(back.rim_for(1), Some(98.5), "a surveyed invert is the rim");
        let bad = to_json(&n).replace("\"to\":1", "\"to\":7");
        assert!(from_json(&bad).is_err());
        let mut lost = d.clone();
        lost["conduits"][0]["to"] = "nowhere".into();
        assert!(from_source(&lost, &[]).is_err());
    }
}
