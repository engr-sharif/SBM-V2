//! What an area, or the sections along a line, are compared with when it is
//! asked for by name: a surface of the pack (EA's), a pad the user has graded,
//! or heights handed over with the job in the form a pack carries a surface.
//!
//! Every comparison is the isopach kernel's, whatever it is with, and so goes
//! through its tolerance: a difference within the two rasters' height steps is
//! none, and where the ground is the coarser grid of the two, neither is one
//! within twice its slope times the cell it cannot resolve. A pad is not a
//! raster to begin with but a rule over the ground, so it is worked out at the
//! places it is compared at, and the ground is read at the same ones: neither
//! has detail the other lacks, the slope allowance is nothing, and the shallow
//! edge of a cut is counted where a pad laid out on a raster of its own would
//! be lost in it.

use super::earth::{bbox_of, job_of, PadAsk};
use super::*;
use base64::Engine as _;
use sbmm_core::work::{area_text, length_text};
use sbmm_kernels::design::{eval_pad, prepare_pad};
use sbmm_kernels::volume::DesignGrid;
use sbmm_kernels::{isopach, DesignRaster, IsopachJob, IsopachResult};

#[derive(Clone, Debug, PartialEq)]
pub enum Against {
    /// A surface of the pack, by its id.
    Listed(String),
    /// A pad as it is kept, and the name of the area it is on.
    Pad { name: String, ask: PadAsk },
    /// Heights of their own (`Surface::encode`), with what they are called and what they are.
    Given { name: String, note: String, top: Box<Surface> },
}

impl Against {
    /// `{"surface": "res_excbottom"}`, `{"pad": {"ring", "z", "ratio",
    /// "grade_pct", "grade_dir"}, "name"}`, or `{"heights": base64, "name", "note"}`.
    pub fn from_json(j: &Value) -> Result<Against, String> {
        let text = |k: &str| j[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        if let Some(id) = text("surface") {
            return Ok(Against::Listed(id));
        }
        if j["pad"].is_object() {
            let ask = PadAsk::from_json(&j["pad"])?;
            if ask.z.is_none() {
                return Err("the pad has no elevation".into());
            }
            return Ok(Against::Pad { name: text("name").unwrap_or_else(|| "an area".into()), ask });
        }
        if let Some(b) = text("heights") {
            let bytes = base64::engine::general_purpose::STANDARD.decode(b).map_err(|_| "the heights are not base64")?;
            return Ok(Against::Given { name: text("name").unwrap_or_else(|| "surface".into()), note: text("note").unwrap_or_default(), top: Box::new(Surface::decode(&bytes)?) });
        }
        Err("a comparison is with a surface of the pack, a pad, or heights handed over".into())
    }
}

/// What the other side of a comparison is, in words.
#[derive(Clone, Debug)]
pub(crate) struct What {
    pub id: String,
    pub label: String,
    /// Inside a sentence: "cut to the …".
    pub said: String,
    /// As the base of a volume.
    pub base: String,
    pub note: String,
    /// The ground as it was found, not as it is to be (`Listed::check`).
    pub check: bool,
    /// The bottom of the waste (`Listed::ours`): what is over it is waste, not a design's cut.
    pub waste: bool,
    pub pad: bool,
}

impl What {
    fn of(s: &Listed) -> What {
        let said = s.said();
        What { id: s.id.clone(), label: s.label.clone(), base: if s.ours { said.clone() } else { format!("EA: {said}") }, said, note: s.note.clone(), check: s.check, waste: s.ours, pad: false }
    }
    pub(crate) fn pad(name: &str, z: f64) -> What {
        What { id: "pad".into(), label: format!("Pad on {name}"), said: format!("pad on {name}"), base: format!("pad on {name} at {} ft", ft1(z)), note: String::new(), check: false, waste: false, pad: true }
    }
    /// What is above it and below it, said of the lidar ground: to dig and to
    /// place, where it is a design; and only above and below, where it is not.
    pub(crate) fn words(&self) -> [&'static str; 2] {
        if self.check { ["above", "below"] } else if self.waste { ["waste", "below"] } else { ["cut", "fill"] }
    }
}

/// The two sides of a comparison, ready for the kernel.
pub(crate) struct Pair {
    pub d: DesignGrid,
    /// The ground: the survey's grids, or — beside a pad — what they read at the same places.
    pub grids: Vec<Grid>,
    pub zstep: [f64; 2],
    pub what: What,
}

impl Pair {
    /// The kernel's job over them. Of a ring, or of everything.
    pub fn job<'a>(&'a self, ring: Option<&'a [[f64; 2]]>) -> IsopachJob<'a> {
        let d = DesignRaster { x0: self.d.x0, y0: self.d.y0, cell: self.d.cell, nx: self.d.nx, ny: self.d.ny, z: &self.d.z };
        IsopachJob { poly: ring, ..IsopachJob::new(d, &self.grids, self.zstep[0], self.zstep[1]) }
    }
    /// The comparison inside a ring as a result carries it, beside the kernel's own answer. None where the ring holds nothing of both.
    pub fn inside(&self, ring: &[[f64; 2]]) -> Option<(IsopachResult, Value)> {
        let r = isopach(&self.job(Some(ring)));
        if r.n == 0 {
            return None;
        }
        let a = r.int_cell * r.int_cell;
        // (a place counts where the surface has a height and the ground has too)
        let on = area::nodes(self.d.x0, self.d.y0, self.d.cell, self.d.nx, self.d.ny, |i, j| !self.d.z[j * self.d.nx + i].is_nan());
        let share = area::share(ring, |x, y| on(x, y) && !sbmm_kernels::elev_of(&self.grids, x, y).is_nan());
        let v = json!({
            "share": share,
            "id": self.what.id, "label": self.what.label, "said": self.what.said, "note": self.what.note,
            "cut_yd3": r.cut_ft3 / 27.0, "fill_yd3": r.fill_ft3 / 27.0,
            "changed_ft2": r.n_changed as f64 * a, "compared_ft2": r.n as f64 * a,
            "deepest_cut_ft": -r.lo, "deepest_fill_ft": r.hi, "cell": r.int_cell,
        });
        Some((r, v))
    }
}

fn round(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// Feet beyond an area its comparison is worked out to: its edge is moved out three for the range.
const ROUND: f64 = 5.0;

impl Host {
    /// Both sides of a comparison over a box, each only as far as it reaches.
    /// `cell` is how far apart a pad is worked out; a raster has its own.
    /// `Err` with the files to fetch first, or why there is no comparison.
    pub(crate) fn pair(&mut self, with: &Against, b: [f64; 4], cell: f64) -> Result<Pair, Step> {
        let (surface, what) = match with {
            Against::Pad { name, ask } => return self.pair_pad(name, ask, b, cell),
            Against::Listed(id) => {
                self.surfaces()?;
                let Some(s) = self.surfaces.iter().flatten().find(|s| s.id == *id).cloned() else { return Err(Step::Fail(format!("this pack has no surface called {id}"))) };
                self.heights(&s.chunk)?;
                (&self.heights[&s.chunk], What::of(&s))
            }
            Against::Given { name, note, top } => (&**top, What { id: "given".into(), label: name.clone(), said: name.clone(), base: name.clone(), note: note.clone(), check: false, waste: false, pad: false }),
        };
        let bare = || Step::Fail(format!("the {} has no heights there", what.said));
        let Some((x0, y0, nx, ny, z)) = surface.window(b) else { return Err(bare()) };
        // a surface's box is wider than its heights: there it may have none
        if z.iter().all(|v| v.is_nan()) {
            return Err(bare());
        }
        let (cell, step) = (surface.cell, surface.zstep);
        // the tolerance reads the ground a ground cell either side of a node
        let reach = 2.0 * self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
        let grids = self.stack([b[0] - reach, b[1] - reach, b[2] + reach, b[3] + reach], 2).map_err(Step::Need)?;
        Ok(Pair { d: DesignGrid { x0, y0, cell, nx, ny, z }, grids, zstep: [step, self.survey.zstep()], what })
    }

    /// The ground a pad is graded on, over a box and round the pad's own edge: its slopes start from what the edge stands on.
    pub(crate) fn pad_ground(&mut self, ask: &PadAsk, b: [f64; 4]) -> Result<Vec<Grid>, Step> {
        if let Some(step) = area::refuse(&ask.ring) {
            return Err(step);
        }
        self.stack(round(b, bbox_of(&ask.ring)), 2).map_err(Step::Need)
    }

    fn pair_pad(&mut self, name: &str, ask: &PadAsk, b: [f64; 4], cell: f64) -> Result<Pair, Step> {
        let grids = self.pad_ground(ask, b)?;
        let z = ask.z.unwrap_or(f64::NAN);
        let (nx, ny) = (((b[2] - b[0]) / cell).ceil() as usize + 1, ((b[3] - b[1]) / cell).ceil() as usize + 1);
        let j = job_of(&ask.ring, ask, z, b, cell, nx, ny, &grids, 0.0);
        let pre = prepare_pad(&j);
        let mut top = vec![f32::NAN; nx * ny];
        eval_pad(&pre, &j, z, Some(&mut top));
        let ground = Grid::whole(b[0], b[1], cell, nx, ny, pre.g);
        // (the pad has no height steps of its own: it is the ground's, or a number)
        Ok(Pair { d: DesignGrid { x0: b[0], y0: b[1], cell, nx, ny, z: top }, grids: vec![ground], zstep: [0.0, self.survey.zstep()], what: What::pad(name, z) })
    }

    /// An area's volume against a base asked for by name: what is dug and
    /// placed inside it to reach a design, or — of a ground somebody else
    /// surveyed — how far the two stand apart. `step` is how finely a pad is
    /// worked out over an area this size (the other bases' own step).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn volume_against(&mut self, ring: &[[f64; 2]], with: &Against, step: f64, range: bool, map: bool, lidar: &str, water: Option<[String; 2]>, ground: Option<[String; 2]>) -> Step {
        let foot = bbox_of(ring);
        // whole steps beyond the area, so that the places compared are the middles of the cells that cover it
        let out = ((ROUND / step).ceil() + 0.5) * step;
        let pair = match self.pair(with, [foot[0] - out, foot[1] - out, foot[2] + out, foot[3] + out], step) {
            Ok(p) => p,
            Err(s) => return s,
        };
        let w = pair.what.clone();
        let Some((r, whole)) = pair.inside(ring) else { return Step::Fail(format!("the {} has no heights inside this area", w.said)) };
        if w.pad && r.n_changed == 0 {
            return Step::Fail(format!("the {} changes no ground inside this area", w.said));
        }
        let a = r.int_cell * r.int_cell;
        let (above, below, area_ft2) = (r.cut_ft3 / 27.0, r.fill_ft3 / 27.0, r.n as f64 * a);
        let yd = |v: f64| format!("{} cu yd", two_figures(v));
        let mut rows: Vec<[String; 2]> = Vec::new();
        if w.check {
            let mean = (r.cut_ft3 - r.fill_ft3) / area_ft2;
            rows.push(["Lidar standing above it".into(), yd(above)]);
            rows.push(["Lidar lying below it".into(), yd(below)]);
            rows.push(["On the whole".into(), if mean.abs() < 0.005 { "the two agree".into() } else { format!("the lidar is {:.2} ft {} it", mean.abs(), if mean > 0.0 { "above" } else { "below" }) }]);
        } else if w.waste {
            rows.push(["Waste".into(), yd(above)]);
            rows.push(["Mean thickness".into(), format!("{:.1} ft", r.cut_ft3 / area_ft2.max(1.0))]);
        } else {
            rows.push([format!("Cut to the {}", w.said), yd(above)]);
            rows.push([format!("Fill to the {}", w.said), yd(below)]);
            let net = above - below;
            rows.push(["Net".into(), if r.n_changed == 0 { "none: it is the ground as it stands".into() } else { format!("{} {}", yd(net.abs()), if net >= 0.0 { "to haul off" } else { "to bring in" }) }]);
        }
        if r.n_changed > 0 {
            let [c, f] = w.words();
            let deep: Vec<String> = [(c, -r.lo), (f, r.hi)].iter().filter(|x| x.1 > 0.0).map(|(k, v)| format!("{k} {v:.1} ft")).collect();
            rows.push(if w.waste { ["Thickest".into(), format!("{:.1} ft", -r.lo)] } else { [if w.check { "Furthest apart" } else { "Deepest" }.into(), deep.join(" · ")] });
            if !w.check && !w.waste {
                rows.push(["Ground changed".into(), format!("{} of {}", area_text(r.n_changed as f64 * a), area_text(area_ft2))]);
            }
        }
        rows.push(["Base".into(), w.base.clone()]);
        rows.extend(ground);
        rows.extend(water);
        if !w.pad {
            rows.extend(area::part_row(whole["share"].as_f64().unwrap_or(1.0), "no heights of the base").map(|r| ["Compared over".to_string(), r[1].clone()]));
        }
        let at = length_text(r.int_cell);
        let mut note = if w.check { format!("one survey of the ground against another: a check, not a quantity · {lidar} lidar, compared every {at}") } else { format!("inside this area · {lidar} lidar, compared every {at}") };
        if !w.note.is_empty() {
            note.push_str(&format!(" · {}: {}", w.said, w.note));
        }
        note.push_str(" · planning-level, 2 significant figures");
        let range_json = if range {
            let vol = |q: &[[f64; 2]]| { let r = isopach(&pair.job(Some(q))); (r.n > 0).then_some([r.cut_ft3 / 27.0, r.fill_ft3 / 27.0]) };
            volume_range(ring, &vol, w.words(), [above, below], area_ft2, Value::Null)
        } else {
            Value::Null
        };
        // the map: a design's as the isopach is said, blue where it is filled and red where it is dug; a check's as any base's
        let map_json = if map {
            let sign = if w.check { -1.0 } else { 1.0 };
            let (hi, lo) = if w.check { (-r.lo, -r.hi) } else { (r.hi, r.lo) };
            let h: Vec<f32> = r.dz.iter().map(|v| v * sign).collect();
            cut_fill_grid(&h, [r.nx, r.ny], [r.x0 - r.cell / 2.0, r.y0 - r.cell / 2.0], r.cell, hi, lo, if w.check { "ft above the base" } else { "ft, design less ground" })
        } else {
            Value::Null
        };
        // (what else it lies on is not asked about here: a comparison was named, and it is the answer)
        Step::Done(json!({
            "rows": rows, "note": note, "design": [whole],
            "fill_yd3": above, "cut_yd3": below, "net_yd3": above - below,
            "area_ft2": area_ft2, "step": r.int_cell, "grid": lidar,
            "base": { "mode": "design", "label": w.base, "z": Value::Null, "id": w.id }, "range": range_json, "map": map_json,
        }))
    }

    /// The designs of the pack an area lies on that are compared unasked
    /// (`Listed::asked`): each as `Pair::inside` says it.
    pub(crate) fn designs_under(&mut self, ring: &[[f64; 2]], foot: [f64; 4]) -> Result<Vec<Value>, Step> {
        self.surfaces()?;
        let under: Vec<Listed> = self.surfaces.iter().flatten().filter(|s| !s.asked && s.over(foot)).cloned().collect();
        for s in &under {
            self.heights(&s.chunk)?;
        }
        let mut out = Vec::new();
        for s in under {
            match self.pair(&Against::Listed(s.id), foot, 1.0) {
                Ok(p) => out.extend(p.inside(ring).map(|r| r.1)),
                // (its box is wider than its heights: the area lies on none of them)
                Err(Step::Fail(_)) => {}
                Err(step) => return Err(step),
            }
        }
        Ok(out)
    }
}

/// The rows and the words of the designs an area lies on.
pub(crate) fn say_designs(design: &[Value], rows: &mut Vec<[String; 2]>, note: &mut String) {
    for v in design {
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
        let name = v["said"].as_str().unwrap_or("design surface");
        let over = |a: f64| format!("over {} sq ft", coord_text(a.round()));
        rows.push([format!("Cut to the {name}"), if f("cut_yd3") > 0.0 { format!("{} cu yd {}", two_figures(f("cut_yd3")), over(f("changed_ft2"))) } else { "none inside it".into() }]);
        if f("fill_yd3") >= 0.05 {
            rows.push([format!("Fill to the {name}"), format!("{} cu yd", two_figures(f("fill_yd3")))]);
        }
        rows.extend(area::part_row(f("share"), "no design surface").map(|r| ["Compared over".to_string(), r[1].clone()]));
        note.push_str(&format!(" · {name}: {}, compared at {} ft", v["note"].as_str().unwrap_or(""), coord_text(f("cell"))));
    }
}
