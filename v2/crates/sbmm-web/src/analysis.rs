//! Areas, for the analyses.
//!
//! A quantity someone digs from is not worked out on the ground the view
//! draws, and not on the page's thread: it is a job for the worker
//! (`sbmm-compute`), on ONE of the survey's grids, node for node as surveyed.
//! What the engine knows is which features are areas, and their rings.

use super::*;
use sbmm_core::work::Kind;

impl Engine {
    /// The ring of a polygon: the user's area, or a polygon of any layer.
    fn ring_of(&self, layer: &str, feature: u32) -> Option<Vec<[f64; 2]>> {
        if layer == layers::WORK {
            return self.work.features().get(feature as usize).filter(|f| f.kind == Kind::Area).map(|f| f.pts.clone());
        }
        self.layers.find(layer).and_then(|i| self.layers.outer_ring(i, feature))
    }
}

#[wasm_bindgen]
impl Engine {
    /// Is this feature an area (something `volume` can be asked about)?
    pub fn is_area(&self, layer: &str, feature: u32) -> bool {
        self.ring_of(layer, feature).is_some_and(|r| r.len() >= 3)
    }

    /// The ring of an area, for an analysis of it: `[x, y, x, y, …]`, world feet
    /// (empty if the feature is not an area). The analysis itself is a job for
    /// the worker (`sbmm-compute`), which reads the survey's own nodes.
    pub fn ring(&self, layer: &str, feature: u32) -> Vec<f64> {
        self.ring_of(layer, feature).map(|r| r.into_iter().flatten().collect()).unwrap_or_default()
    }
}
