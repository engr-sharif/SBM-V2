//! Layers of the user's own, in the engine, and any layer out as a file.
//!
//! A table brought in, and contours worked out, are kept by the store (as
//! edits, in the session) and drawn as layers of their own: each is put in,
//! put in again when it has changed (its revision is in the key of its
//! attributes, so nothing is rebuilt that has not), and taken out when the
//! store no longer has it — after any change to the store (`sync_own`).

use super::*;
use sbmm_core::layer::J;
use sbmm_core::layerout;
use sbmm_core::own::{self, Ask, Style};

#[wasm_bindgen]
impl Engine {
    /// What a table brought in as a layer would make, for the dialog that
    /// brings it in: `ask` is its choices as JSON (`own::Ask`), or empty for
    /// the dialog as it opens. See `sbmm_core::own::preview`.
    pub fn table_preview(&self, text: &str, ask: &str) -> String {
        let ask: Option<Ask> = if ask.trim().is_empty() { None } else { serde_json::from_str(ask).ok() };
        own::preview(text, ask.as_ref()).to_string()
    }

    /// Bring a table in as ONE layer of the user's own, as the dialog's
    /// choices say: one edit. `{"layer", "rows", "skipped"}`, or `{"why"}`.
    pub fn work_add_table(&mut self, text: &str, file: &str, ask: &str) -> String {
        let ask: Ask = serde_json::from_str(ask).unwrap_or_default();
        match own::from_table(text, file, &ask) {
            Ok((o, skipped)) => {
                let rows = o.count();
                let id = self.work.add_own(o);
                self.sync_work();
                serde_json::json!({ "layer": format!("mywork/own{id}"), "rows": rows, "skipped": skipped }).to_string()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// Keep contours the worker worked out (`job`, its answer) as ONE layer
    /// of the user's own, every `every`-th an index contour: one edit.
    /// `{"layer", "lines"}`, or `{"why"}`.
    pub fn work_add_contours(&mut self, job: &str, every: u32, name: &str) -> String {
        let v: serde_json::Value = serde_json::from_str(job).unwrap_or_default();
        match own::from_contours(&v, every, name) {
            Ok(o) => {
                let lines = o.count();
                let id = self.work.add_own(o);
                self.sync_work();
                serde_json::json!({ "layer": format!("mywork/own{id}"), "lines": lines }).to_string()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// The layers of the user's own: `[{layer, props, name, kind, count,
    /// source, style, columns: [[name, numeric]], elev}]`, in the order made.
    pub fn own_layers(&self) -> String {
        let v: Vec<serde_json::Value> = self
            .work
            .owns()
            .iter()
            .map(|o| {
                let elev = match &o.body {
                    own::Body::Table { elev_col, .. } => elev_col.clone(),
                    _ => None,
                };
                serde_json::json!({ "layer": o.layer_id(), "props": o.props_key(), "name": o.name, "kind": o.kind(), "count": o.count(), "source": o.source, "style": o.style, "columns": o.columns(), "elev": elev })
            })
            .collect();
        serde_json::Value::Array(v).to_string()
    }

    /// A layer of one's own's attributes: a row a feature, as a card and a table read them.
    pub fn own_props(&self, layer: &str) -> String {
        self.work.own_by_layer(layer).map_or("[]".into(), |o| serde_json::to_string(&o.build().props).unwrap_or_default())
    }

    /// Draw a layer of one's own otherwise (`style` as `own::Style`; `name`
    /// empty keeps its name): one edit. False if nothing changed.
    pub fn work_restyle(&mut self, layer: &str, style: &str, name: &str) -> bool {
        let Some(id) = self.work.own_by_layer(layer).map(|o| o.id) else { return false };
        let Ok(style) = serde_json::from_str::<Style>(style) else { return false };
        let done = self.work.restyle_own(id, style, Some(name));
        if done {
            self.sync_work();
        }
        done
    }

    /// Take a layer of one's own away: one edit.
    pub fn work_remove_layer(&mut self, layer: &str) -> bool {
        let Some(id) = self.work.own_by_layer(layer).map(|o| o.id) else { return false };
        let done = self.work.remove_own(id);
        if done {
            self.sync_work();
        }
        done
    }

    /// Any layer as a file: `"geojson"` (WGS84, through the site's affine),
    /// `"geojson-6418"` (State Plane feet) or `"dxf"` (release 12, State
    /// Plane feet, a CAD layer a class). `props` is the layer's attributes as
    /// the pack carries them (a JSON array, a row a feature), or empty. A
    /// layer of one's own is written from what the store keeps, with its
    /// elevations as Z. Empty when the layer's geometry has not arrived, it
    /// has none, or the pack does not say where the site is.
    pub fn layer_export(&self, id: &str, what: &str, props: &str) -> String {
        let lonlat = self.world.as_ref().and_then(|w| w.lonlat);
        let ll = lonlat.map(|l| move |x: f64, y: f64| l.of(x, y));
        let to = |decl: &sbmm_core::catalog::LayerDecl, geom: &sbmm_core::vector::VectorLayer, rows: &[J], z: &[Option<f64>]| match (what, &ll) {
            ("geojson", Some(f)) => layerout::geojson(decl, geom, rows, z, Some(f as &dyn Fn(f64, f64) -> [f64; 2])),
            ("geojson-6418", _) => layerout::geojson(decl, geom, rows, z, None),
            ("dxf", _) => layerout::dxf(decl, geom, z),
            _ => String::new(),
        };
        if let Some(o) = self.work.own_by_layer(id) {
            let l = o.build();
            return to(&l.decl, &l.geom, &l.props, &o.z_of());
        }
        let Some(i) = self.layers.find(id) else { return String::new() };
        let Some(geom) = self.layers.vector(i).filter(|v| !v.features.is_empty()) else { return String::new() };
        let rows: Vec<J> = if props.trim().is_empty() { Vec::new() } else { serde_json::from_str(props).unwrap_or_default() };
        to(&self.layers.list[i].decl, geom, &rows, &[])
    }
}

impl Engine {
    /// The store has changed: each layer of the user's own is drawn as it now is.
    pub(crate) fn sync_own(&mut self) {
        let mut keep: Vec<String> = Vec::new();
        for o in self.work.owns() {
            let id = o.layer_id();
            let key = o.props_key();
            keep.push(id.clone());
            // drawn already as it is: its key carries its revision
            if self.layers.find(&id).is_some_and(|i| self.layers.list[i].decl.props.as_deref() == Some(key.as_str())) {
                continue;
            }
            let l = o.build();
            self.layers.put_own(&self.device, &self.queue, &self.globals, &self.reach, l.decl, l.geom);
        }
        let gone: Vec<String> = self.layers.list.iter().map(|l| l.decl.id.clone()).filter(|id| id.starts_with("mywork/own") && !keep.contains(id)).collect();
        for id in gone {
            self.layers.drop_layer(&id);
        }
    }
}
