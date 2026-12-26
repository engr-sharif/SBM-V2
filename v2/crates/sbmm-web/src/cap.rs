//! The Northwest Pit cap, in the engine: which design is in use, its layers,
//! its surface.
//!
//! The catalog declares the layers of the designs the pack carries, so their
//! rows are there from the start; the design's own file is fetched the first
//! time one of them is switched on (or its card is opened), read whole, and
//! its layers installed (`sbmm_core::capdesign`). A file someone opens is the
//! same from there on: read whole first, so that a bad one changes nothing.
//! One design is in use at a time; its layers all begin with
//! `capdesign::PREFIX`, and stand together at the end of their group.

use super::*;
use sbmm_core::capdesign::{self, Design};
use sbmm_core::catalog::DesignDecl;

pub struct Cap {
    /// The designs the pack carries, and which is in use: one of them, or a file opened (none).
    designs: Vec<DesignDecl>,
    built_in: Option<usize>,
    /// The key of the design in use (`d/cap_r8`; `d/file3` for the third file opened).
    key: String,
    /// The design itself, once its file is here.
    design: Option<Box<Design>>,
    opened: u32,
    /// How the layers of the designs that are not in use were left.
    left: HashMap<String, layers::Left>,
    pub sheet: sheet::Sheet,
}

impl Cap {
    pub fn new(sheet: sheet::Sheet) -> Cap {
        Cap { designs: Vec::new(), built_in: None, key: String::new(), design: None, opened: 0, left: HashMap::new(), sheet }
    }
    /// The design in use and its limit, inside which the ground is cleared; none until its file is here.
    pub fn cleared(&self) -> Option<(String, Vec<[f64; 2]>)> {
        Some((self.key.clone(), self.design.as_ref()?.limit()?.to_vec()))
    }
    /// The key of the file that has to be fetched before anything of the design in use can be drawn.
    pub fn lacking(&self) -> Option<&str> {
        (self.design.is_none() && self.built_in.is_some()).then_some(self.key.as_str())
    }
}

impl Engine {
    /// The box a design's places are held to: the survey's.
    fn cap_site(&self) -> Option<[f64; 4]> {
        self.world.as_ref().and_then(|w| w.extent)
    }

    /// The catalog has arrived: the first design's layers are laid, with nothing in them yet.
    pub(crate) fn cap_catalog(&mut self, designs: Vec<DesignDecl>) {
        self.cap.designs = designs;
        self.cap.built_in = (!self.cap.designs.is_empty()).then_some(0);
        self.cap.key = self.cap.designs.first().map(|d| d.chunk.clone()).unwrap_or_default();
        self.cap.design = None;
        self.cap_lay();
    }

    /// The rows of the design in use take the places of the last one's.
    fn cap_lay(&mut self) {
        self.cap.sheet.clear();
        let rows = match (&self.cap.design, self.cap.built_in) {
            (Some(d), _) => d.build(&self.cap.key).into_iter().map(|b| { let empty = b.layer.decl.chunk.is_empty(); (b.layer.decl, (!empty).then_some((b.layer.geom, b.z))) }).collect(),
            (None, Some(k)) => self.cap.designs[k].layers.iter().map(|l| (l.clone(), None)).collect(),
            (None, None) => Vec::new(),
        };
        self.layers.lay_design(&self.device, &self.queue, &self.globals, &self.reach, capdesign::PREFIX, rows, &mut self.cap.left);
        self.dirty = true;
    }

    /// The file of a design has arrived. True if it is the one in use.
    pub(crate) fn cap_file(&mut self, key: &str, bytes: &[u8]) -> Result<bool, String> {
        if self.cap.key != key || self.cap.design.is_some() {
            return Ok(false);
        }
        let d = capdesign::unpack(bytes).and_then(|t| capdesign::read(&t, self.cap_site())).map_err(|e| format!("{key}: {e}"))?;
        self.cap.design = Some(Box::new(d));
        self.cap_lay();
        Ok(true)
    }

    /// Before a frame: the surface's mesh, made the first time it is drawn, and what it wears.
    pub(crate) fn cap_dress(&mut self) {
        let Some((i, _, true)) = self.layers.sheet() else {
            self.cap.sheet.shown = false;
            return;
        };
        let (Some(d), Some(w)) = (&self.cap.design, &self.world) else { return };
        if !self.cap.sheet.ready() {
            let lands = Lands(&w.sources, 1.0);
            let (corners, tris) = sbmm_core::surface::mesh(&d.top, [w.origin.x, w.origin.y], |x, y| lands.height(x, y));
            self.cap.sheet.put(&self.device, &self.queue, &corners, &tris);
        }
        // while the depth of the fill is on, the surface wears it: one colour for one depth, on the cap and through it
        let depth = self.layers.numbers(capdesign::DEPTH).filter(|(v, _)| (v.size[0] as usize, v.size[1] as usize) == (d.top.w, d.top.h));
        if let Some((v, cells)) = depth.filter(|_| !self.cap.sheet.worn) {
            let lut = v.colours();
            let mut rgba = Vec::with_capacity(cells.len() * 4);
            // (a grid's first row is its north one; the mesh's is its south one)
            for row in cells.chunks_exact(d.top.w).rev() {
                for c in row {
                    let s = v.step_of(*c as f64);
                    let [r, g, b, _] = lut[s as usize];
                    rgba.extend([r, g, b, if s == 0 { 0 } else { 255 }]);
                }
            }
            self.cap.sheet.wear(&self.queue, &rgba);
        }
        let worn = depth.is_some() && self.cap.sheet.worn;
        let l = &self.layers.list[i];
        let own = l.tints.first().map(|t| t.1.as_str()).or(l.decl.classes[0].fill.as_deref()).and_then(sbmm_core::catalog::colour).unwrap_or([59, 130, 246, 255]);
        self.cap.sheet.set(&self.queue, layers::linear(own), l.opacity, worn);
        self.cap.sheet.shown = true;
    }

    /// Where the pointer meets the top of the cap, if it does before it meets the ground: the cap is there to be seen, or its contours are.
    pub(crate) fn cap_hit(&self, o: DVec3, d: DVec3, ground: Option<DVec3>) -> Option<DVec3> {
        let c = self.cap.design.as_ref()?;
        let p = c.raycast(o, d, self.cfg.z_scale as f64)?;
        // (the ground as it is drawn, and the cap where it comes down to it, may cross by a little)
        ground.is_none_or(|g| (p - o).length() <= (g - o).length() + 3.0).then_some(p)
    }

    /// The box of the cap, for the layers of it that have no geometry of their own.
    pub(crate) fn cap_extent(&self, id: &str) -> Option<[f64; 4]> {
        (id == capdesign::SURFACE || id == capdesign::DEPTH).then_some(())?;
        self.cap.design.as_ref().map(|d| d.extent())
    }

    /// A layer of the design as a file of it is written: named as a concept in a drawing, its elevations as Z.
    pub(crate) fn cap_out(&self, i: usize, what: &str) -> Option<sbmm_core::catalog::LayerDecl> {
        let decl = &self.layers.list[i].decl;
        let d = self.cap.design.as_ref().filter(|_| decl.id.starts_with(capdesign::PREFIX))?;
        let mut out = decl.clone();
        if what == "dxf" {
            out.label = d.cad_label(&decl.id);
        }
        Some(out)
    }
}

#[wasm_bindgen]
impl Engine {
    /// The cap part built: level lifts up to an elevation, no higher anywhere than `over` feet under the top it is
    /// designed to have (the cap's own layers go on last). A level that is not a number: all of it, as designed.
    pub fn cap_built(&mut self, level: f32, over: f32) {
        self.cap.sheet.built = level.is_finite().then_some((level, over.max(0.0)));
        self.dirty = true;
    }

    /// The designs the pack carries and the one in use: `{"designs": [{"rev",
    /// "date", "title", "chunk"}], "used": which of them (null: a file that was
    /// opened), "key", "arrived": whether the design in use is here to be read}`.
    pub fn cap(&self) -> String {
        let c = &self.cap;
        serde_json::json!({
            "designs": c.designs.iter().map(|d| serde_json::json!({ "rev": d.rev, "date": d.date, "title": d.title, "chunk": d.chunk })).collect::<Vec<_>>(),
            "used": c.built_in, "key": c.key, "arrived": c.design.is_some(),
        })
        .to_string()
    }

    /// Everything the design in use says of itself (`capdesign::Design::info`); empty until its file is here.
    pub fn cap_info(&self) -> String {
        self.cap.design.as_ref().map_or(String::new(), |d| d.info().to_string())
    }

    /// Put one of the pack's designs in use, by its revision. False if the pack has none of that name.
    pub fn cap_use(&mut self, rev: &str) -> bool {
        let Some(k) = self.cap.designs.iter().position(|d| d.rev == rev) else { return false };
        if self.cap.built_in != Some(k) {
            self.cap.built_in = Some(k);
            self.cap.key = self.cap.designs[k].chunk.clone();
            self.cap.design = None;
            self.cap_lay();
        }
        true
    }

    /// Is a file's text meant as a cap design?
    pub fn cap_is(&self, text: &str) -> bool {
        capdesign::looks_like(text)
    }

    /// Put a design file in use: read whole first, so that one that is refused
    /// changes nothing. `{"rev", "date"}`, or `{"why"}` in words.
    pub fn cap_open(&mut self, text: &str) -> String {
        match capdesign::read(text, self.cap_site()) {
            Ok(d) => {
                let said = serde_json::json!({ "rev": d.rev, "date": d.date });
                self.cap.opened += 1;
                self.cap.key = format!("d/file{}", self.cap.opened);
                self.cap.built_in = None;
                self.cap.design = Some(Box::new(d));
                self.cap_lay();
                said.to_string()
            }
            Err(why) => serde_json::json!({ "why": why }).to_string(),
        }
    }

    /// The attributes of the design's layers, for the page to keep as it keeps the pack's: `[[key, rows as JSON], …]`.
    pub fn cap_props(&self) -> js_sys::Array {
        let out = js_sys::Array::new();
        for b in self.cap.design.iter().flat_map(|d| d.build(&self.cap.key)) {
            if let Some(k) = &b.layer.decl.props {
                let row = js_sys::Array::new();
                row.push(&JsValue::from_str(k));
                row.push(&JsValue::from_str(&serde_json::to_string(&b.layer.props).unwrap_or_default()));
                out.push(&row);
            }
        }
        out
    }

    /// The top of the cap as a pack carries a surface (`Surface::encode`), for the worker; empty until it is here.
    pub fn cap_top(&self) -> Vec<u8> {
        self.cap.design.as_ref().map_or_else(Vec::new, |d| d.top.encode())
    }

    /// Its heights, the north row first, NaN where there is none.
    pub fn cap_heights(&self) -> Vec<f32> {
        let Some(t) = self.cap.design.as_ref().map(|d| &d.top) else { return Vec::new() };
        (0..t.h).rev().flat_map(|j| (0..t.w).map(move |i| t.z(i, j))).collect()
    }

    /// The outline the cap is built within: `[x, y, x, y, …]`; empty where the file has none.
    pub fn cap_limit(&self) -> Vec<f64> {
        self.cap.design.as_ref().and_then(|d| d.limit()).map(|r| r.iter().flatten().copied().collect()).unwrap_or_default()
    }

    /// What the cap is at a point of the ground: `[top of the cap, the ground
    /// under it, the fill between]`, feet; empty off the cap. (The ground is the
    /// view's, the finest in memory: what the pointer reads.)
    pub fn cap_at(&self, x: f64, y: f64) -> Vec<f64> {
        let (Some(d), Some(w)) = (&self.cap.design, &self.world) else { return Vec::new() };
        let Some(top) = d.at(x, y) else { return Vec::new() };
        let ground = Lands(&w.sources, 1.0).height(x, y).unwrap_or(f64::NAN);
        vec![top, ground, top - ground]
    }

    /// The cap under a pixel, while anything of it is on: `[x, y, top of the
    /// cap, ground, fill, 1 when the cap itself is what is seen there]`. The
    /// place is where the pointer meets the cap while its surface is drawn, and
    /// the ground's under it otherwise. Empty off the cap.
    pub fn cap_under(&self, x: f64, y: f64) -> Vec<f64> {
        let Some(w) = self.world.as_ref() else { return Vec::new() };
        if !self.layers.list.iter().any(|l| l.on && l.opacity > 0.0 && l.decl.id.starts_with(capdesign::PREFIX)) {
            return Vec::new();
        }
        let (o, d) = self.rig.cam.ray(DVec2::new(x, y), self.rig.size());
        let ground = Lands(&w.sources, self.cfg.z_scale).raycast(o, d);
        let on = self.layers.drawn(capdesign::SURFACE);
        let up = self.cap_hit(o, d, ground).filter(|_| on);
        let Some(p) = up.or(ground) else { return Vec::new() };
        let r = self.cap_at(p.x, p.y);
        if r.is_empty() {
            return r;
        }
        vec![p.x, p.y, r[0], r[1], r[2], up.is_some() as u32 as f64]
    }

    /// How many triangles the cap's surface is drawn with; -1 until it has been made, 0 while it is not drawn.
    pub fn cap_drawn(&self) -> i32 {
        if self.cap.sheet.shown { self.cap.sheet.count().map_or(-1, |n| n as i32) } else { 0 }
    }
}
