/* The JavaScript half of tests/earthworks.rs's identity tests.

   Run with the app's own code: js/design.js whole (its raster, its regenerate
   and its balance, over stubs of the page), js/tools.js's buildVolumeJob cut
   out of the file's own text, js/util.js's helpers, and js/compute.js's
   kernels loaded the way test/kernels.mjs loads them (the pure-JavaScript
   reference).

   What is written:

     * for each of the four surfaces of data/design/surfaces.json, the isopach
       against the lidar over its own footprint, as js/isopach.js `show` asks
       for it: cut, fill, cells compared, changed and left out at the edge, the
       deepest of each, and the cell it was summed at;
     * pads — level, and falling at several grades and directions, on the 1-ft
       and on the 2-ft ground, a square and a hollow footprint — at the mean of
       their rim and at the elevation that balances: the raster, the cut and
       fill, and how many nodes on the raster's own edge are still off the
       ground (where there are any the current app has cut the pad short);
     * the volume of each pad's own footprint against it, and of Lot 13's limit
       of excavation against each residential surface, as the volume card runs
       them with a design for a base.

     node v2/crates/sbmm-compute/tests/support/earthworks_ref.mjs /path/to/earthworks_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "earthworks_ref.json");
const read = f => fs.readFileSync(path.join(REPO, f), "utf8");

vm.runInThisContext(read("js/compute.js"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* a top-level declaration cut out of a file's text, by the line it opens on and
   the first line after it that closes it at the same indent */
function cut(file, open, close) {
  const src = read(file).split("\n");
  const i = src.findIndex(l => l.startsWith(open));
  if (i < 0) throw new Error(`${file}: no "${open}"`);
  const j = /[;}]$/.test(src[i].trimEnd()) ? i : src.findIndex((l, k) => k > i && l.startsWith(close));
  return src.slice(i, j + 1).join("\n");
}
const util = [
  cut("js/util.js", "const clamp", ""), cut("js/util.js", "const dist2d", ""),
  cut("js/util.js", "function polyArea", "}"), cut("js/util.js", "function polyPerimeter", "}"),
  cut("js/util.js", "function centroid", "}"), cut("js/util.js", "function samplePerimeter", "}"),
  cut("js/util.js", "const sig2", "};"), cut("js/util.js", "const fmt =", "  v.toLocaleString"),
].join("\n");

const STACK = T.dems();
const ran = [];
const SBMM = globalThis.SBMM = {
  elev: (x, y) => [T.elev(x, y), ""], demForBox: T.demForBox, demSite: STACK[STACK.length - 1], dems: STACK,
  compute: { gridsFor: T.gridsFor, run: (kind, job) => { const r = C.runJob(kind, job).result; ran.push({ kind, job, r }); return { promise: Promise.resolve(r), cancel() {} }; } },
  store: { features: [], byId: () => null, onChange() {}, onSelect() {} },
  results: { setRows() {}, appendNote() {} }, tools: { refreshBaseSelects() {}, PLANNING_NOTE: "" }, viewer3d: {}, map: null,
};
const page = { createElement: () => ({ set innerHTML(v) {}, className: "" }), getElementById: () => null };
new Function("SBMM", "SBMM_COMPUTE", "document", "toast", "$", `${util}\nconst fmt0 = v => fmt(v, 0);\n${read("js/design.js")}`)(SBMM, C, page, () => {}, () => null);
const V1 = new Function(`${util}\n${cut("js/tools.js", "  function buildVolumeJob(", "  }")}\nreturn { buildVolumeJob };`)();

/* ---- the surfaces against the lidar (js/isopach.js `show`) ---- */
const zstepGround = STACK.reduce((m, d) => Math.max(m, (d.m && d.m.step) || 0), 0);
const box = pts => { const xs = pts.map(p => p[0]), ys = pts.map(p => p[1]); return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]; };
const surfaces = [];
for (const m of T.readJSON("data/design/surfaces.json").surfaces) {
  const d = T.surfaceGridSpec(m.id, box(m.footprint));
  const grids = T.gridsFor([d.x0, d.y0, d.x0 + d.nx * d.cell, d.y0 + d.ny * d.cell]);
  const { zstep, ...dgrid } = d;
  const R = C.runJob("isopach", { dgrid, grids, poly: null, nPoly: 0, zstepDesign: zstep, zstepGround }).result;
  surfaces.push({ id: m.id, cut_yd3: R.cut_ft3 / 27, fill_yd3: R.fill_ft3 / 27, n: R.n, n_changed: R.nChanged, n_edge: R.nEdge, lo: R.lo, hi: R.hi, int_cell: R.intCell });
  console.log(`${m.id}: cut ${(R.cut_ft3 / 27).toFixed(1)} fill ${(R.fill_ft3 / 27).toFixed(1)} yd3 over ${R.n} cells of ${R.intCell} ft`);
}

/* ---- pads ---- */
const sq = (x, y, a) => [[x - a, y - a], [x + a, y - a], [x + a, y + a], [x - a, y + a]];
const ell = (x, y, a) => [[x - a, y - a], [x + a, y - a], [x + a, y], [x, y], [x, y + a], [x - a, y + a]];
const PADS = [
  { name: "level", ring: sq(6371400, 2129100, 100), props: { kind: "pad" } },
  { name: "2 % up to the east", ring: sq(6371400, 2129100, 100), props: { kind: "plane", gradePct: 2, gradeDirDeg: 0 } },
  { name: "4.5 % up towards 215", ring: sq(6371400, 2129100, 100), props: { kind: "plane", gradePct: 4.5, gradeDirDeg: 215 } },
  { name: "3 % up to the north, 2:1", ring: ell(6371400, 2129100, 100), props: { kind: "plane", gradePct: 3, gradeDirDeg: 90, ratio: 2 } },
  { name: "on the 2-ft ground", ring: sq(6373500, 2129300, 80), props: { kind: "plane", gradePct: 1.5, gradeDirDeg: 330 } },
  { name: "among the lots", ring: sq(6370730, 2129540, 60), props: { kind: "plane", gradePct: 2.5, gradeDirDeg: 120 } },
];
const DEFAULTS = { ratio: 3, side: "out", gradePct: 0, gradeDirDeg: 0, contourInterval: 1, showContours: false, drape3d: true };
const pads = [];
/* what one run of the kernel came to, and whether the raster held all of it */
function said({ job, r }) {
  let edge = 0;
  for (let j = 0; j < r.ny; j++) for (let i = 0; i < r.nx; i++) {
    if (i && j && i < r.nx - 1 && j < r.ny - 1) continue;
    const g = T.elev(r.x0 + i * r.cell, r.y0 + j * r.cell);
    const z = r.z[j * r.nx + i];
    if (!Number.isNaN(g) && !Number.isNaN(z) && Math.abs(z - g) > 0.1) edge++;
  }
  return { z: job.padZ, cut_yd3: r.cut / 27, fill_yd3: r.fill / 27, zmin: r.zmin, zmax: r.zmax, nx: r.nx, ny: r.ny, cell: r.cell, x0: r.x0, y0: r.y0, edge };
}
const vol = (ring, f) => {
  const b = V1.buildVolumeJob({ pts: ring, props: {} }, { baseMode: "design", designId: f });
  const R = C.runJob("volume", b.job).result;
  return { above_yd3: R.fill / 27, below_yd3: R.cut / 27, step: b.step, n: R.n };
};
for (const p of PADS) {
  const f = { type: "surface", name: p.name, pts: p.ring, visible: false, props: { ...DEFAULTS, ...p.props }, card: { isConnected: true, querySelector: () => null, appendChild() {} } };
  ran.length = 0;
  await SBMM.design.regenerate(f);
  const mean = said(ran.at(-1)), own = vol(p.ring, f);
  ran.length = 0;
  await SBMM.design.balance(f);
  const bal = ran.find(r => r.kind === "balance").r;
  const at0 = said(ran.at(-1)), own0 = vol(p.ring, f);
  pads.push({ name: p.name, ring: p.ring, ratio: f.props.ratio, grade_pct: f.props.kind === "plane" ? f.props.gradePct : 0, grade_dir_v1: f.props.gradeDirDeg,
    mean, own, balanced: { ...at0, iters: bal.iters, solved: bal.z }, own_balanced: own0 });
  console.log(`${p.name}: at ${mean.z} cut ${mean.cut_yd3.toFixed(1)} fill ${mean.fill_yd3.toFixed(1)}; balanced at ${at0.z} ${at0.cut_yd3.toFixed(1)}/${at0.fill_yd3.toFixed(1)}; ${mean.edge}/${at0.edge} edge nodes off the ground; ${mean.cell} ft; its own footprint ${own.above_yd3.toFixed(1)}/${own.below_yd3.toFixed(1)}`);
}

/* ---- an area against EA's surfaces ---- */
const lot = T.readJSON("data/design_gis.json").features.find(f => f.properties.layer === "exc" && f.properties.area === "Lot 13").geometry.coordinates[0].map(p => [p[0], p[1]]);
SBMM.refSurf = { gridSpec: (f, b) => { const { zstep, ...d } = T.surfaceGridSpec(f.props.refId, b); return d; } };
const lots = ["res_excbottom", "res_finish"].map(id => ({ id, ring: lot, ...vol(lot, { type: "surface", props: { ref: true, refId: id } }) }));
for (const l of lots) console.log(`Lot 13 against ${l.id}: ${l.above_yd3.toFixed(1)} above, ${l.below_yd3.toFixed(1)} below`);

fs.writeFileSync(out, JSON.stringify({ surfaces, pads, lots }, null, 1));
console.log(`wrote ${out}`);
