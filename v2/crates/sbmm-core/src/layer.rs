//! A map layer as it goes into the pack, and the ordered JSON its attributes
//! are written in.
//!
//! These lived in the pack's builder (`sbmm-pack/src/layers.rs`) and moved here
//! so that a layer can also be built in the worker (`sbmm-compute`'s
//! drainage map, worked out again for a storm network in another state) and
//! come out byte for byte as the pack writes it. The pack re-exports them, so
//! nothing there changed but where they are defined.

use crate::catalog::{Class, LayerDecl, Stroke, Symbol};
use crate::vector::VectorLayer;
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------ ordered JSON

/// JSON that keeps an object's keys in the order the file wrote them.
/// `serde_json::Value` sorts them, and the order is part of what a popup shows
/// (a dataset's lead attributes, say); switching on serde_json's
/// `preserve_order` would change the type for every crate in the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

static NULL: J = J::Null;

impl J {
    pub fn get(&self, k: &str) -> &J {
        match self {
            J::Obj(v) => v.iter().find(|e| e.0 == k).map(|e| &e.1).unwrap_or(&NULL),
            _ => &NULL,
        }
    }
    pub fn at(&self, i: usize) -> &J {
        match self {
            J::Arr(v) => v.get(i).unwrap_or(&NULL),
            _ => &NULL,
        }
    }
    pub fn arr(&self) -> &[J] {
        match self {
            J::Arr(v) => v,
            _ => &[],
        }
    }
    pub fn f(&self) -> Option<f64> {
        match self {
            J::Num(n) => n.as_f64(),
            _ => None,
        }
    }
    pub fn s(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }
    /// JavaScript's truthiness, which is what the app's `p.x || y` tests mean.
    pub fn truthy(&self) -> bool {
        match self {
            J::Null => false,
            J::Bool(b) => *b,
            J::Num(n) => n.as_f64().is_some_and(|v| v != 0.0),
            J::Str(s) => !s.is_empty(),
            _ => true,
        }
    }
    /// The object without the given keys (geometry, mostly).
    pub fn without(&self, drop: &[&str]) -> J {
        match self {
            J::Obj(v) => J::Obj(v.iter().filter(|e| !drop.contains(&e.0.as_str())).cloned().collect()),
            o => o.clone(),
        }
    }
    pub fn entries(&self) -> &[(String, J)] {
        match self {
            J::Obj(v) => v,
            _ => &[],
        }
    }
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<J, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = J;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<J, E> {
                Ok(J::Null)
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<J, E> {
                Ok(J::Null)
            }
            fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<J, E> {
                Ok(J::Bool(b))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<J, E> {
                Ok(J::Num(v.into()))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<J, E> {
                Ok(J::Num(v.into()))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<J, E> {
                serde_json::Number::from_f64(v).map(J::Num).ok_or_else(|| E::custom("a number that is not finite"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<J, E> {
                Ok(J::Str(v.to_string()))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<J, E> {
                Ok(J::Str(v))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut v = Vec::new();
                while let Some(x) = a.next_element()? {
                    v.push(x);
                }
                Ok(J::Arr(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<J, A::Error> {
                let mut v = Vec::new();
                while let Some((k, x)) = a.next_entry::<String, J>()? {
                    v.push((k, x));
                }
                Ok(J::Obj(v))
            }
        }
        d.deserialize_any(V)
    }
}

impl Serialize for J {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            J::Null => s.serialize_unit(),
            J::Bool(b) => s.serialize_bool(*b),
            J::Num(n) => n.serialize(s),
            J::Str(v) => s.serialize_str(v),
            J::Arr(v) => s.collect_seq(v),
            J::Obj(v) => {
                let mut m = s.serialize_map(Some(v.len()))?;
                for (k, x) in v {
                    m.serialize_entry(k, x)?;
                }
                m.end()
            }
        }
    }
}

pub fn obj(entries: Vec<(&str, J)>) -> J {
    J::Obj(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
/// A number as the app would hold it: a whole number is written without ".0".
pub fn num(v: f64) -> J {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        return J::Num((v as i64).into());
    }
    serde_json::Number::from_f64(v).map(J::Num).unwrap_or(J::Null)
}
pub fn st(s: &str) -> J {
    J::Str(s.to_string())
}

pub fn xy(j: &J) -> Option<[f64; 2]> {
    Some([j.at(0).f()?, j.at(1).f()?])
}
pub fn path(j: &J) -> Vec<[f64; 2]> {
    j.arr().iter().filter_map(xy).collect()
}

/// A number as JavaScript's `String(n)` writes it, for the labels the app
/// builds by template (`${lv} ft`, the depth key `name|area`).
pub fn js_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

// ------------------------------------------------------------ style helpers

/// `#RRGGBB`, or `#RRGGBBAA` when the app draws it with an opacity under 1.
pub fn col(hex: &str, alpha: f64) -> String {
    let h = hex.trim_start_matches('#').to_uppercase();
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 255 {
        format!("#{h}")
    } else {
        format!("#{h}{a:02X}")
    }
}
pub fn stroke(color: &str, opacity: f64, width: f32, casing: f32, dash: Option<[f32; 2]>) -> Option<Stroke> {
    Some(Stroke { color: col(color, opacity), width, casing, dash, flow: 0.0 })
}
pub fn class(name: &str, stroke: Option<Stroke>, fill: Option<String>, point: Option<Symbol>) -> Class {
    Class { name: name.into(), stroke, fill, point, labelled: false, naming: None }
}

/// One layer as it goes into the pack.
pub struct Layer {
    pub decl: LayerDecl,
    pub geom: VectorLayer,
    pub props: Vec<J>,
    /// The bytes of the layer's picture, when it has one (`decl.picture`).
    pub picture: Option<Vec<u8>>,
    /// Chunks that belong to single features of the layer (`decl.logs`): `(key, bytes)`.
    pub more: Vec<(String, Vec<u8>)>,
}

impl Layer {
    pub fn new(id: &str, sub: Option<&str>, label: &str, on: bool, classes: Vec<Class>, provenance: Option<String>) -> Layer {
        let (group, name) = id.split_once('/').expect("a layer id is group/name");
        Layer {
            decl: LayerDecl {
                id: id.into(),
                group: group.into(),
                sub: sub.map(|s| s.to_string()),
                label: label.into(),
                on,
                chunk: format!("v/{name}"),
                props: Some(format!("p/{name}")),
                classes,
                picture: None,
                trees: None,
                solids: None,
                sheet: None,
                level: None,
                logs: None,
                metals: None,
                columns: None,
                under: None,
                values: None,
                model: None,
                worked: None,
                opacity: None,
                max_ft_per_px: None,
                label_max_ft_per_px: None,
                label_priority: 0.0,
                provenance,
            },
            geom: VectorLayer::default(),
            props: Vec::new(),
            picture: None,
            more: Vec::new(),
        }
    }
    /// Add a feature and its attributes together, so the two arrays cannot fall
    /// out of step: a feature the vector layer refuses (too few vertices) takes
    /// no attribute row with it.
    pub fn point(&mut self, class: u16, label: &str, at: [f64; 2], p: J) {
        let n = self.geom.features.len();
        self.geom.push_point(class, label, at);
        if self.geom.features.len() > n {
            self.props.push(p);
        }
    }
    pub fn line(&mut self, class: u16, label: &str, runs: &[Vec<[f64; 2]>], p: J) {
        let n = self.geom.features.len();
        let r: Vec<&[[f64; 2]]> = runs.iter().map(|r| &r[..]).collect();
        self.geom.push_line(class, label, &r);
        if self.geom.features.len() > n {
            self.props.push(p);
        }
    }
    pub fn polygon(&mut self, class: u16, label: &str, rings: &[(Vec<[f64; 2]>, bool)], p: J) {
        let n = self.geom.features.len();
        let r: Vec<(&[[f64; 2]], bool)> = rings.iter().map(|(r, h)| (&r[..], *h)).collect();
        self.geom.push_polygon(class, label, &r);
        if self.geom.features.len() > n {
            self.props.push(p);
        }
    }
}
