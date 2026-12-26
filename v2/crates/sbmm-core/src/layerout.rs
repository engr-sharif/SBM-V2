//! Any layer as a file: GeoJSON (State Plane feet, or WGS84 through the
//! State Plane projection) and a release-12 drawing.
//!
//! What goes out is what the layer IS: its features as the pack carries them
//! (a point, a line of one or more runs, a polygon with its holes), each with
//! its name, its class and every attribute it has — the same row its card
//! shows. A drawing has one CAD layer a class of the layer (one in all for a
//! layer of one class), named for the layer and the class, in the class's
//! colour as AutoCAD's index has it nearest; a feature with an elevation (a
//! contour's level, a table's elevation column) carries it as its Z.

use crate::catalog::{colour, LayerDecl};
use crate::layer::J;
use crate::vector::{Kind, VectorLayer};
use crate::work::dxf_document;
use serde_json::{json, Map, Value};

/// A position as a file of other programs takes it: feet to the hundredth,
/// degrees to the ninth place, and the elevation to the hundredth where there is one.
fn pos(p: [f64; 2], z: Option<f64>, to_lonlat: Option<&dyn Fn(f64, f64) -> [f64; 2]>) -> Value {
    let r = |v: f64, k: f64| (v * k).round() / k;
    let mut v = match to_lonlat {
        Some(f) => {
            let ll = f(p[0], p[1]);
            vec![json!(r(ll[0], 1e9)), json!(r(ll[1], 1e9))]
        }
        None => vec![json!(r(p[0], 100.0)), json!(r(p[1], 100.0))],
    };
    if let Some(z) = z.filter(|z| z.is_finite()) {
        v.push(json!(r(z, 100.0)));
    }
    Value::Array(v)
}

/// Ordered attributes as JSON (the order they were written in is kept).
fn value(j: &J) -> Value {
    match j {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Num(n) => Value::Number(n.clone()),
        J::Str(s) => Value::String(s.clone()),
        J::Arr(a) => Value::Array(a.iter().map(value).collect()),
        J::Obj(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), value(v))).collect()),
    }
}

/// The layer as GeoJSON: a feature a feature of the layer, in its order.
/// `props` are its attributes (none, or a row a feature); `z` its elevations
/// (none, or one a feature, each perhaps missing).
pub fn geojson(decl: &LayerDecl, geom: &VectorLayer, props: &[J], z: &[Option<f64>], to_lonlat: Option<&dyn Fn(f64, f64) -> [f64; 2]>) -> String {
    let feats: Vec<Value> = geom
        .features
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let zf = z.get(i).copied().flatten();
            let at = |p: &[f64; 2]| pos(*p, zf, to_lonlat);
            let mut p = Map::new();
            p.insert("name".into(), json!(f.label));
            p.insert("layer".into(), json!(decl.label));
            if let Some(c) = decl.classes.get(f.class as usize).filter(|c| !c.name.is_empty()) {
                p.insert("class".into(), json!(c.name));
            }
            // the layer's own attributes under their own names (never over the three above); the builder's own (`_…`) stay
            if let Some(J::Obj(o)) = props.get(i) {
                for (k, v) in o {
                    if !k.starts_with('_') && !p.contains_key(k) {
                        p.insert(k.clone(), value(v));
                    }
                }
            }
            let parts: Vec<(&[[f64; 2]], bool)> = geom.parts_of(f).iter().map(|q| (geom.part(q), q.hole)).collect();
            let geometry = match f.kind {
                Kind::Point => json!({ "type": "Point", "coordinates": at(&parts[0].0[0]) }),
                Kind::Line if parts.len() == 1 => json!({ "type": "LineString", "coordinates": parts[0].0.iter().map(at).collect::<Vec<_>>() }),
                Kind::Line => json!({ "type": "MultiLineString", "coordinates": parts.iter().map(|r| r.0.iter().map(at).collect::<Vec<_>>()).collect::<Vec<_>>() }),
                Kind::Polygon => {
                    // a polygon is its outer ring and the holes after it; another outer ring begins another polygon
                    let mut polys: Vec<Vec<Vec<Value>>> = Vec::new();
                    for (ring, hole) in &parts {
                        // a GeoJSON ring is closed: its first position again at the end
                        let r: Vec<Value> = ring.iter().chain(ring.first()).map(at).collect();
                        match polys.last_mut() {
                            Some(last) if *hole => last.push(r),
                            _ => polys.push(vec![r]),
                        }
                    }
                    if polys.len() == 1 {
                        json!({ "type": "Polygon", "coordinates": polys.pop().unwrap() })
                    } else {
                        json!({ "type": "MultiPolygon", "coordinates": polys })
                    }
                }
            };
            json!({ "type": "Feature", "properties": p, "geometry": geometry })
        })
        .collect();
    let mut fc = json!({ "type": "FeatureCollection", "name": decl.label, "features": feats });
    match to_lonlat {
        None => fc["crs"] = json!({ "type": "name", "properties": { "name": "urn:ogc:def:crs:EPSG::6418" } }),
        Some(_) => fc["note"] = json!("WGS84 (NAD83(2011) longitude and latitude, from EPSG:6418)."),
    }
    if let Some(p) = &decl.provenance {
        fc["source"] = json!(p);
    }
    serde_json::to_string_pretty(&fc).expect("GeoJSON serialises")
}

/// AutoCAD's colour index nearest a colour: the nine fixed colours of the
/// index, which every program reads the same.
pub fn aci(hex: &str) -> u8 {
    const ACI: [(u8, [i32; 3]); 9] = [(1, [255, 0, 0]), (2, [255, 255, 0]), (3, [0, 255, 0]), (4, [0, 255, 255]), (5, [0, 0, 255]), (6, [255, 0, 255]), (7, [255, 255, 255]), (8, [128, 128, 128]), (9, [192, 192, 192])];
    let Some(c) = colour(hex) else { return 7 };
    let (r, g, b) = (c[0] as i32, c[1] as i32, c[2] as i32);
    // a colour with little saturation is a grey or white; otherwise its hue decides
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn < 40 {
        return if mx > 210 { 7 } else if mx > 150 { 9 } else { 8 };
    }
    ACI.iter().take(6).min_by_key(|(_, q)| {
        // compared as directions of colour, so a pale blue is still blue
        let s = |v: i32, lo: i32, hi: i32| (v - lo) * 255 / (hi - lo).max(1);
        let (a, b2, c2) = (s(r, mn, mx), s(g, mn, mx), s(b, mn, mx));
        (a - q[0]).pow(2) + (b2 - q[1]).pow(2) + (c2 - q[2]).pow(2)
    }).map_or(7, |q| q.0)
}

/// A CAD layer's name: capitals, digits, `-` and `_`, 31 characters at most.
pub fn cad_name(s: &str) -> String {
    let mut out: String = s.to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let t: String = out.trim_matches('_').chars().take(31).collect();
    if t.is_empty() { "LAYER".into() } else { t }
}

/// The layer as a release-12 drawing in State Plane feet: a CAD layer a class
/// (`<LAYER>-<CLASS>`, or `<LAYER>` for a layer of one class); a point as a
/// POINT with its name beside it, a line's run as an open POLYLINE, a ring
/// as a closed one. A feature with an elevation has it as its Z (the
/// POLYLINE's elevation and each vertex's). Empty when there is nothing to draw.
pub fn dxf(decl: &LayerDecl, geom: &VectorLayer, z: &[Option<f64>]) -> String {
    if geom.features.is_empty() {
        return String::new();
    }
    let n = |v: f64| format!("{v:.6}");
    let base = cad_name(&decl.label.replace(|c: char| c == '(' || c == ')', ""));
    // a CAD layer a class, each name once: two classes whose names come out the same are numbered
    let one = decl.classes.len() <= 1;
    let mut names: Vec<String> = Vec::new();
    for (k, c) in decl.classes.iter().enumerate() {
        let mut name = if one || c.name.is_empty() { if one { base.clone() } else { cad_name(&format!("{base}-{}", k + 1)) } } else { cad_name(&format!("{base}-{}", c.name)) };
        let mut m = 2;
        while names.contains(&name) {
            name = cad_name(&format!("{}-{m}", name.chars().take(28).collect::<String>()));
            m += 1;
        }
        names.push(name);
    }
    if names.is_empty() {
        names.push(base.clone());
    }
    let colours: Vec<u8> = decl.classes.iter().map(|c| aci(c.stroke.as_ref().map(|s| s.color.as_str()).or(c.point.as_ref().map(|p| p.color.as_str())).or(c.fill.as_deref()).unwrap_or("#FFFFFF"))).collect();
    let mut used = vec![false; names.len()];
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut ent: Vec<String> = Vec::new();
    for (i, f) in geom.features.iter().enumerate() {
        let k = (f.class as usize).min(names.len() - 1);
        used[k] = true;
        let l = names[k].clone();
        let zf = z.get(i).copied().flatten().filter(|v| v.is_finite());
        let zs = n(zf.unwrap_or(0.0));
        for q in geom.parts_of(f) {
            let pts = geom.part(q);
            for p in pts {
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
            match f.kind {
                Kind::Point => {
                    let p = pts[0];
                    ent.extend(["0".into(), "POINT".into(), "8".into(), l.clone(), "10".into(), n(p[0]), "20".into(), n(p[1]), "30".into(), zs.clone()]);
                    if !f.label.is_empty() {
                        let text: String = f.label.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                        ent.extend(["0".into(), "TEXT".into(), "8".into(), l.clone(), "10".into(), n(p[0] + 3.0), "20".into(), n(p[1] + 3.0), "30".into(), zs.clone(), "40".into(), n(6.0), "1".into(), text, "50".into(), n(0.0)]);
                    }
                }
                Kind::Line | Kind::Polygon => {
                    let closed = f.kind == Kind::Polygon;
                    ent.extend(["0", "POLYLINE", "8", &l, "66", "1", "70", if closed { "1" } else { "0" }, "10", "0.0", "20", "0.0", "30", &zs].map(String::from));
                    for p in pts {
                        ent.extend(["0".into(), "VERTEX".into(), "8".into(), l.clone(), "10".into(), n(p[0]), "20".into(), n(p[1]), "30".into(), zs.clone()]);
                    }
                    ent.extend(["0", "SEQEND", "8", &l].map(String::from));
                }
            }
        }
    }
    let layers: Vec<(String, u8)> = names.iter().enumerate().filter(|(k, _)| used[*k]).map(|(k, nm)| (nm.clone(), colours.get(k).copied().unwrap_or(7))).collect();
    dxf_document(&layers, lo, hi, ent)
}

/// A file name for a layer: its label in plain characters.
pub fn file_stem(label: &str) -> String {
    let s: String = label.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '_' }).collect();
    let s = s.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_");
    if s.is_empty() { "layer".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxfin::{read, EntityKind};
    use crate::layer::{class, num, obj, st, stroke, Layer};

    /// A classed layer: two kinds of line, a polygon with a hole, a point.
    fn sample() -> Layer {
        let mut l = Layer::new("framework/demo", None, "Demo lines (4)", true, vec![class("ditch", stroke("#4FC3F7", 1.0, 2.0, 0.0, None), None, None), class("fence", stroke("#FF0000", 1.0, 2.0, 0.0, None), None, None), class("lot", stroke("#FFFF00", 1.0, 1.0, 0.0, None), Some("#FFFF0022".into()), None)], Some("made for a test".into()));
        l.line(0, "D-1", &[vec![[6371000.0, 2129000.0], [6371100.0, 2129050.0], [6371200.0, 2129000.0]]], obj(vec![("id", st("D-1")), ("depth_ft", num(2.5))]));
        l.line(1, "F-1", &[vec![[6371000.0, 2129100.0], [6371100.0, 2129100.0]], vec![[6371150.0, 2129100.0], [6371250.0, 2129100.0]]], obj(vec![("id", st("F-1"))]));
        let outer = vec![[6371300.0, 2129000.0], [6371400.0, 2129000.0], [6371400.0, 2129100.0], [6371300.0, 2129100.0]];
        let hole = vec![[6371330.0, 2129030.0], [6371370.0, 2129030.0], [6371370.0, 2129070.0]];
        l.polygon(2, "Lot 9", &[(outer, false), (hole, true)], obj(vec![("lot", num(9.0)), ("_x", num(1.0))]));
        l.line(0, "", &[vec![[6371000.0, 2129200.0], [6371050.0, 2129210.0]]], obj(vec![]));
        l
    }

    #[test]
    fn a_classed_layer_leaves_as_geojson_with_its_attributes() {
        let l = sample();
        let g: Value = serde_json::from_str(&geojson(&l.decl, &l.geom, &l.props, &[], None)).unwrap();
        let f = g["features"].as_array().unwrap();
        assert_eq!(f.len(), 4);
        assert_eq!(g["crs"]["properties"]["name"], "urn:ogc:def:crs:EPSG::6418");
        assert_eq!(f[0]["properties"]["name"], "D-1");
        assert_eq!(f[0]["properties"]["class"], "ditch");
        assert_eq!(f[0]["properties"]["depth_ft"], 2.5);
        assert_eq!(f[1]["geometry"]["type"], "MultiLineString");
        assert_eq!(f[2]["geometry"]["type"], "Polygon");
        assert_eq!(f[2]["geometry"]["coordinates"].as_array().unwrap().len(), 2, "outer ring and hole");
        assert_eq!(f[2]["geometry"]["coordinates"][0].as_array().unwrap().len(), 5, "a ring is closed");
        assert!(f[2]["properties"].get("_x").is_none());
        // longitude and latitude: degrees, and the note says so
        let ll = |x: f64, y: f64| [-122.0 + (x - 6.37e6) * 1e-6, 39.0 + (y - 2.13e6) * 1e-6];
        let w: Value = serde_json::from_str(&geojson(&l.decl, &l.geom, &l.props, &[], Some(&ll))).unwrap();
        let c = &w["features"][0]["geometry"]["coordinates"][0];
        assert!(c[0].as_f64().unwrap() < -121.0 && c[1].as_f64().unwrap() > 38.0 && w["crs"].is_null());
        // with an elevation each position has three numbers
        let z: Value = serde_json::from_str(&geojson(&l.decl, &l.geom, &l.props, &[Some(1340.0), None, None, None], None)).unwrap();
        assert_eq!(z["features"][0]["geometry"]["coordinates"][0].as_array().unwrap().len(), 3);
        assert_eq!(z["features"][1]["geometry"]["coordinates"][0][0].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_classed_layer_leaves_as_a_drawing_that_reads_back() {
        let l = sample();
        let text = dxf(&l.decl, &l.geom, &[Some(1340.0)]);
        let d = read(&text).unwrap();
        let on = |layer: &str, kind: EntityKind| d.entities.iter().filter(|e| e.layer == layer && e.kind == kind).count();
        assert_eq!(on("DEMO_LINES_4-DITCH", EntityKind::Line), 2);
        assert_eq!(on("DEMO_LINES_4-FENCE", EntityKind::Line), 2, "a line of two runs is two polylines");
        assert_eq!(on("DEMO_LINES_4-LOT", EntityKind::Ring), 2, "the outer ring and the hole");
        assert_eq!(d.entities.len(), 6);
        assert!(text.contains("\r\n8\r\nDEMO_LINES_4-DITCH\r\n10\r\n6371000.000000\r\n20\r\n2129000.000000\r\n30\r\n1340.000000"), "the contour's level is each vertex's Z");
        // the layer table names the three with their colours
        for (name, c) in [("DEMO_LINES_4-DITCH", 4), ("DEMO_LINES_4-FENCE", 1), ("DEMO_LINES_4-LOT", 2)] {
            assert!(text.contains(&format!("LAYER\r\n2\r\n{name}\r\n70\r\n0\r\n62\r\n{c}\r\n")), "{name} in colour {c}");
        }
        assert_eq!(aci("#ABD9E9"), 4);
        assert_eq!(aci("#8A949B"), 9);
        assert_eq!(cad_name("Hg (mg/kg) · pits"), "HG_MG_KG_PITS");
        assert_eq!(file_stem("Monitoring wells (88)"), "monitoring_wells_88");
    }
}
