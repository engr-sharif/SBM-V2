//! Shared by tests/design.rs and tests/sections.rs: reading
//! `design_ref.mjs`'s output and comparing a native result with it, value by
//! value (the same comparison tests/accum.rs makes).

#![allow(dead_code)]

use sbmm_kernels::Grid;
use serde_json::{json, Value};

#[derive(Default)]
pub struct Cmp { pub max: f64, pub diff: usize, pub n: usize, pub first: Vec<String> }

impl Cmp {
    pub fn num(&mut self, path: &str, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) || (a == 0.0 && b == 0.0) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        if d.is_nan() || d > self.max { self.max = if d.is_nan() { f64::INFINITY } else { d }; }
        if self.first.len() < 12 { self.first.push(format!("{path}: rust {a:?} js {b:?}")); }
    }
    pub fn bad(&mut self, path: &str, what: String) {
        self.n += 1;
        self.diff += 1;
        self.max = f64::INFINITY;
        if self.first.len() < 12 { self.first.push(format!("{path}: {what}")); }
    }
    /// Walk two JSON trees; a key absent on one side counts as null, and a
    /// number is compared by its bits.
    pub fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        match (a, b) {
            (Value::Null, Value::Null) => { self.n += 1; }
            (Value::Number(_), Value::Number(_)) => self.num(path, a.as_f64().unwrap(), b.as_f64().unwrap()),
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort(); keys.dedup();
                for k in keys {
                    self.walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() { self.bad(path, format!("length {} vs {}", x.len(), y.len())); return; }
                for (i, (p, q)) in x.iter().zip(y).enumerate() { self.walk(&format!("{path}[{i}]"), p, q); }
            }
            _ => { self.n += 1; if a != b { self.bad(path, format!("rust {a} js {b}")); } }
        }
    }
    pub fn add(&mut self, o: Cmp) { self.n += o.n; self.diff += o.diff; self.max = self.max.max(o.max); self.first.extend(o.first); }
    pub fn report(&self, what: &str) {
        println!("  {:<40} {:>10} values, {:>4} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

pub fn f(v: f64) -> Value { if v.is_finite() { json!(v) } else { Value::Null } }

/// The two 32-bit hashes `design_ref.mjs` takes of an array's bytes.
pub fn hashes(bytes: &[u8]) -> [u32; 2] {
    let (mut h1, mut h2) = (0x811c9dc5u32, 0x01000193u32 ^ 0x5bd1e995u32);
    for &b in bytes {
        h1 = (h1 ^ b as u32).wrapping_mul(0x01000193);
        h2 = (h2 ^ b as u32).wrapping_mul(0x5bd1e995);
        h2 ^= h2 >> 15;
    }
    [h1, h2]
}

/// An array the way `raster()` writes it: whole, or hashes and a sample.
pub fn raster(vals: &[f64], bytes: &[u8], limit: usize, step: usize) -> Value {
    if vals.len() <= limit { return Value::Array(vals.iter().map(|&v| f(v)).collect()); }
    let sample: Vec<Value> = vals.iter().step_by(step).map(|&v| f(v)).collect();
    json!({ "n": vals.len(), "hash": hashes(bytes), "sample": sample })
}
pub fn r32(v: &[f32], limit: usize, step: usize) -> Value {
    let vals: Vec<f64> = v.iter().map(|&x| x as f64).collect();
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    raster(&vals, &bytes, limit, step)
}
pub fn r64(v: &[f64], limit: usize, step: usize) -> Value {
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    raster(v, &bytes, limit, step)
}
pub fn ru32(v: &[u32], limit: usize, step: usize) -> Value {
    let vals: Vec<f64> = v.iter().map(|&x| x as f64).collect();
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    raster(&vals, &bytes, limit, step)
}

/// A number of a JSON job; absent or null is `undefined`, i.e. NaN.
pub fn n(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(f64::NAN) }
pub fn nums(v: &Value) -> Vec<f64> { v.as_array().map_or(Vec::new(), |a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()) }
pub fn pairs(v: &Value) -> Vec<[f64; 2]> { nums(v).chunks(2).map(|c| [c[0], *c.get(1).unwrap_or(&f64::NAN)]).collect() }
pub fn f32s(v: &Value) -> Vec<f32> { nums(v).into_iter().map(|x| x as f32).collect() }

/// A grid written whole by `gridOut`.
pub fn grid_of(v: &Value) -> Grid {
    let u = |k: &str| v[k].as_u64().unwrap() as usize;
    Grid { x0: n(v, "x0"), y0: n(v, "y0"), cell: n(v, "cell"), w: u("w"), h: u("h"), i0: u("i0"), j0: u("j0"),
           sw: u("sw"), sh: u("sh"), z: f32s(&v["z"]) }
}

/// A grid against the `gridRef` the JavaScript wrote for it.
pub fn grid_ref(c: &mut Cmp, path: &str, g: &Grid, v: &Value) {
    let bytes: Vec<u8> = g.z.iter().flat_map(|x| x.to_le_bytes()).collect();
    let mine = json!({ "x0": f(g.x0), "y0": f(g.y0), "cell": f(g.cell), "w": g.w, "h": g.h, "i0": g.i0, "j0": g.j0,
                       "sw": g.sw, "sh": g.sh, "hash": hashes(&bytes) });
    c.walk(path, &mine, v);
}
