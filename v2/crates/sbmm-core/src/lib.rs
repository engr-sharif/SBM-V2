//! sbmm-core — everything in the engine that is not a GPU call.
//!
//! This crate has no browser, no GPU and no I/O in it. It is plain arithmetic over
//! plain data, so every rule in it is tested natively with `cargo test` in
//! milliseconds — the level-of-detail selection, the camera, the data formats and
//! (as they are moved over) the compute kernels.
//!
//! Units: the world is NAD83(2011) California State Plane zone 2, US survey feet
//! (EPSG:6418), x = easting, y = northing, z = elevation. World coordinates are
//! `f64`; anything handed to a GPU is `f32` RELATIVE TO AN ORIGIN, because an
//! easting of 6.37 million feet has half a foot of resolution in an `f32`.

pub mod air;
pub mod batch;
pub mod camera;
pub mod capdesign;
pub mod catalog;
pub mod columns;
pub mod crew;
pub mod csvin;
pub mod draft;
pub mod dxfin;
pub mod drape;
pub mod fabric;
pub mod labels;
pub mod layer;
pub mod layerout;
pub mod metals;
pub mod order;
pub mod meadow;
pub mod pack;
pub mod pages;
pub mod past;
pub mod pipes;
pub mod ponds;
pub mod plane;
pub mod relief;
pub mod rig;
pub mod snap;
pub mod solids;
pub mod roads;
pub mod standing;
pub mod still;
pub mod surface;
pub mod sun;
pub mod survey;
pub mod trees;
pub mod terrain;
pub mod tour;
pub mod vector;
pub mod walk;
pub mod wells;
pub mod work;

pub use glam;
pub use work::own;
