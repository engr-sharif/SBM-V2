//! The catalog: every layer the app can draw, declared once.
//!
//! A layer is DECLARED here and nowhere else: what it is called, which group
//! of the layer tree it sits in, whether it starts on, where its geometry is
//! in the pack, and how each of its classes is drawn. The map view, the 3D
//! view, the legend, the pick and the layer tree all read this one
//! declaration; there is no second place to keep in step.
//!
//! It travels in the pack as JSON under the key `catalog`. Colours are written
//! `#RRGGBB` or `#RRGGBBAA`; sizes and widths are screen pixels.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Catalog {
    /// The layer tree's groups, in order.
    pub groups: Vec<Group>,
    /// Layers, in the order they are listed within their group. Later layers
    /// draw over earlier ones.
    pub layers: Vec<LayerDecl>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LayerDecl {
    /// `"<group>/<name>"`, e.g. `"framework/dus"`. Stable: sessions name layers by it.
    pub id: String,
    pub group: String,
    /// A sub-heading within the group (`"Storm drainage"`), if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    pub label: String,
    /// On when the app is first opened.
    #[serde(default)]
    pub on: bool,
    /// Pack key of the geometry (an `SBV1` vector chunk), e.g. `"v/dus"`.
    pub chunk: String,
    /// Pack key of the attributes: a JSON array with one object per feature, in
    /// the chunk's feature order. Read only when a feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<String>,
    /// How each class of feature is drawn; a feature's `class` indexes this.
    pub classes: Vec<Class>,
    /// A picture laid on the ground under the layer's geometry: a drawing
    /// sheet, registered. The geometry is then what the picture is OF (its
    /// footprint), so the layer is found, named and picked like any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// Pack key of a table of trees (`"t/trees"`): the layer is those trees,
    /// standing on the ground. It has no geometry of its own (`chunk` is empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trees: Option<String>,
    /// Pack key of a mesh of things that stand on the ground (`"s/buildings"`):
    /// the layer is that mesh. It too has no geometry of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solids: Option<String>,
    /// A key prefix (`"l/"`): the feature named N has a boring log — what was
    /// logged down the hole — in the pack chunk `<prefix>N`, where it has one.
    /// Read only when the feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<String>,
    /// Pack key of a table of laboratory results (`"m/holes"`, `"m/samples"`)
    /// in which the layer's features are looked up by name, where they are in
    /// it. Read only when a feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metals: Option<String>,
    /// How strongly the layer is drawn when the app is first opened, where
    /// that is not fully (a sheet over a photograph).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// Drawn only while a screen pixel at the target is at most this many feet
    /// (a dense layer that is noise from far away).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_ft_per_px: Option<f64>,
    /// Names are drawn only while a screen pixel at the target is at most this
    /// many feet: a hundred well ids mean nothing from across the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_max_ft_per_px: Option<f64>,
    /// Which names give way to which: the greater is kept.
    #[serde(default)]
    pub label_priority: f32,
    /// Where the data came from, for the layer's information card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
}

/// A picture that lies on the ground: where it is in the pack, and where on
/// the ground. It is north up — a sheet drafted on a turned grid was turned
/// back when it was registered — and its first row is its north edge.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Picture {
    /// Pack key of the image (`"i/sheet_c103"`): a PNG, transparent where the picture has nothing.
    pub chunk: String,
    /// `[x0, y0, x1, y1]`, world feet: the outer edges of its corner pixels.
    pub rect: [f64; 4],
    /// Its size in pixels.
    pub size: [u32; 2],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Class {
    /// What the legend calls it (`"1.0 ft"`); empty when the layer has one class.
    #[serde(default)]
    pub name: String,
    /// Lines and polygon outlines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// Polygon fill colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Point symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Symbol>,
    /// Whether the feature's label is drawn on the view.
    #[serde(default)]
    pub labelled: bool,
    /// How and when this class's names are drawn, where that differs from the
    /// layer's plain names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub naming: Option<Naming>,
}

/// A class's own rules for its names. A class may be NOTHING BUT names — no
/// stroke, fill or symbol: a place name, a note on a drawing.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Naming {
    /// Which of the page's type styles the names are set in: `""` (plain),
    /// `"lake"`, `"water"`, `"area"` or `"note"`.
    #[serde(default)]
    pub style: String,
    /// A name is drawn once the thing it names is at least this many pixels
    /// across on the view (0: whatever its size).
    #[serde(default)]
    pub min_px: f32,
    /// A name for the whole of something goes when the view is inside it: not
    /// drawn while a screen pixel at the target is less than this many feet.
    #[serde(default)]
    pub min_ft_per_px: f64,
    /// Added to the layer's `label_priority`.
    #[serde(default)]
    pub priority: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stroke {
    pub color: String,
    pub width: f32,
    /// Width of the dark edge on each side that keeps a line readable over a
    /// bright photograph; 0 for none.
    #[serde(default)]
    pub casing: f32,
    /// Dash and gap, pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<[f32; 2]>,
    /// Pixels a second that the line's pattern — its dashes, or beads of light
    /// on a solid line — runs along it, the way its points run: a line that is
    /// water moving. 0 for a line that is still. A view that does not animate
    /// draws it as the line it is.
    #[serde(default, skip_serializing_if = "still")]
    pub flow: f32,
}

fn still(flow: &f32) -> bool {
    *flow == 0.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Symbol {
    /// `circle`, `square`, `triangle`, `diamond`, `cross`, `ring`, `well`
    /// (a circle with two opposite quarters filled) or `boring` (a crossed square).
    pub shape: String,
    /// Across, pixels.
    pub size: f32,
    pub color: String,
    /// Outline colour; a dark halo is always drawn under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
}

/// `#RRGGBB` or `#RRGGBBAA` as straight (not premultiplied) sRGB bytes.
pub fn colour(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 255]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        _ => None,
    }
}

impl Catalog {
    pub fn from_json(s: &str) -> Result<Catalog, String> {
        let c: Catalog = serde_json::from_str(s).map_err(|e| e.to_string())?;
        c.check()?;
        Ok(c)
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a catalog serialises")
    }

    /// What a builder must get right: ids unique and in a known group, every
    /// colour a colour, every layer with at least one class that draws something.
    pub fn check(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for l in &self.layers {
            if !seen.insert(&l.id) {
                return Err(format!("layer {} is declared twice", l.id));
            }
            if !self.groups.iter().any(|g| g.id == l.group) || !l.id.starts_with(&format!("{}/", l.group)) {
                return Err(format!("layer {} is not in a declared group", l.id));
            }
            if l.classes.is_empty() {
                return Err(format!("layer {} has no class", l.id));
            }
            if let Some(p) = &l.picture {
                if !p.chunk.starts_with("i/") || !(p.rect[2] > p.rect[0] && p.rect[3] > p.rect[1]) || p.size.contains(&0) {
                    return Err(format!("layer {}: its picture has no key under i/, no extent, or no size", l.id));
                }
            }
            if l.trees.as_ref().is_some_and(|t| !t.starts_with("t/")) || l.solids.as_ref().is_some_and(|t| !t.starts_with("s/")) || (l.chunk.is_empty() && l.trees.is_none() && l.solids.is_none()) {
                return Err(format!("layer {}: a layer has geometry (`chunk`), or is a table of trees under t/, or a mesh under s/", l.id));
            }
            if l.logs.as_ref().is_some_and(|k| !k.starts_with("l/")) {
                return Err(format!("layer {}: its features' logs have keys under l/", l.id));
            }
            if l.metals.as_ref().is_some_and(|k| !k.starts_with("m/")) {
                return Err(format!("layer {}: its table of laboratory results has a key under m/", l.id));
            }
            if l.opacity.is_some_and(|o| !(o > 0.0 && o <= 1.0)) {
                return Err(format!("layer {}: an opacity is more than 0 and at most 1", l.id));
            }
            for c in &l.classes {
                let cols = c.stroke.iter().map(|s| &s.color).chain(c.fill.iter()).chain(c.point.iter().flat_map(|p| std::iter::once(&p.color).chain(p.outline.iter())));
                let mut any = false;
                for col in cols {
                    any = true;
                    if colour(col).is_none() {
                        return Err(format!("layer {}: {col:?} is not a colour", l.id));
                    }
                }
                // a class that is only names draws no geometry, and that is allowed
                if !any && !c.labelled {
                    return Err(format!("layer {}: class {:?} draws nothing", l.id, c.name));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Catalog {
        Catalog {
            groups: vec![Group { id: "framework".into(), label: "Site framework".into() }],
            layers: vec![LayerDecl {
                id: "framework/dus".into(),
                group: "framework".into(),
                sub: None,
                label: "Decision units".into(),
                on: true,
                chunk: "v/dus".into(),
                props: Some("p/dus".into()),
                classes: vec![Class { name: String::new(), stroke: Some(Stroke { color: "#FFD23F".into(), width: 2.0, casing: 1.0, dash: None, flow: 0.0 }), fill: Some("#FFD23F1A".into()), point: None, labelled: true, naming: None }],
                picture: None,
                trees: None,
                solids: None,
                logs: None,
                metals: None,
                opacity: None,
                max_ft_per_px: None,
                label_max_ft_per_px: None,
                label_priority: 0.0,
                provenance: Some("ABP memo".into()),
            }],
        }
    }

    #[test]
    fn a_catalog_round_trips_and_absent_options_stay_out_of_the_json() {
        let c = sample();
        let j = c.to_json();
        assert_eq!(Catalog::from_json(&j).unwrap(), c);
        assert!(!j.contains("dash") && !j.contains("\"max_ft_per_px") && !j.contains("label_max") && !j.contains("\"sub\"") && !j.contains("naming") && !j.contains("flow") && !j.contains("logs"));
        // a line that is water moving, and features with logs, say so and come back the same
        let mut w = sample();
        w.layers[0].classes[0].stroke.as_mut().unwrap().flow = 30.0;
        w.layers[0].logs = Some("l/".into());
        let j = w.to_json();
        assert!(j.contains("\"flow\":30") && j.contains("\"logs\":\"l/\""));
        assert_eq!(Catalog::from_json(&j).unwrap(), w);
        w.layers[0].logs = Some("p/".into());
        assert!(w.check().is_err());
    }

    #[test]
    fn colours_parse_and_bad_declarations_are_named() {
        assert_eq!(colour("#FFD23F"), Some([255, 210, 63, 255]));
        assert_eq!(colour("#00000080"), Some([0, 0, 0, 128]));
        assert_eq!(colour("red"), None);
        let mut c = sample();
        c.layers[0].classes[0].fill = Some("yellow".into());
        assert!(c.check().unwrap_err().contains("not a colour"));
        let mut c = sample();
        c.layers.push(c.layers[0].clone());
        assert!(c.check().unwrap_err().contains("twice"));
        let mut c = sample();
        c.layers[0].group = "nowhere".into();
        assert!(c.check().unwrap_err().contains("group"));
        let mut c = sample();
        c.layers[0].classes[0] = Class::default();
        assert!(c.check().unwrap_err().contains("draws nothing"));
        // but a class that is only names is a class: a place name, a note on a drawing
        c.layers[0].classes[0] = Class { labelled: true, naming: Some(Naming { style: "water".into(), min_px: 40.0, ..Default::default() }), ..Default::default() };
        c.check().unwrap();
        assert_eq!(Catalog::from_json(&c.to_json()).unwrap(), c);
    }
}
