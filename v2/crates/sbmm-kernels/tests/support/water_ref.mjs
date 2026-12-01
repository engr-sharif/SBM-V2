/* The JavaScript half of tests/catchment.rs's and tests/hydraulics.rs's
   identity tests.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so `catchment`,
   the `fillDem` under it and `hydraulics` are the pure-JavaScript reference).

   What is run:

     * `catchment` on the harness's §9.1 swale window (the reference's drop,
       cut from dem_abp with gridSpec, pad 0), on the same window as a
       standalone grid, on a 2-ft window of dem_site, and on small synthetic
       grids that exercise the branches (a pit, a plane running off the edge,
       NoData holes, a windowed grid with a non-zero origin, a flat, a
       puddle the fill has to cross, and the three refusals);
     * `hydraulics` on the harness's §14.1-14.5 jobs, on synthetic jobs for
       the corners (duplicate and integer-like ids, a branch, a cycle, a NaN
       flow, each start-energy source, every inlet refusal and option), and
       on the site's network through BOTH builders: the harness's
       pipeJobFrom (cut out of test/kernels.mjs) and the app's jobFor (cut out
       of js/pipes.js and run against a stand-in for SBMM.storm built from the
       harness's own stormModel), with and without design flows.

   Every invented input is written out; numbers that JSON cannot carry are
   written as "nan" / "inf" / "-inf" / "-0", in the inputs and the outputs.

     node v2/crates/sbmm-kernels/tests/support/water_ref.mjs /path/to/water_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "water_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cutOf = (txt, from, to) => {
  const a = txt.indexOf(from), b = txt.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("no longer found: " + from);
  return txt.slice(a, b);
};
const H = new Function("T",
  cutOf(K, "function stormModel()", "/* js/water.js traceRun(), the window chain and all */") +
  cutOf(K, "const PIPE_N = {", "/* ======================== 16. TEM") +
  "return { stormModel, pipeJobFrom };")(T);
const PJ = fs.readFileSync(path.join(REPO, "js", "pipes.js"), "utf8");

const sp = v => (typeof v !== "number" ? v : Number.isNaN(v) ? "nan" : v === Infinity ? "inf"
  : v === -Infinity ? "-inf" : Object.is(v, -0) ? "-0" : v);
const strip = R => { const o = Object.assign({}, R); delete o.ms; return o; };

/* ======================== catchment ======================== */
const catch_ = [];
function gridOut(g) {
  return { x0: g.x0, y0: g.y0, cell: g.cell, w: g.w, h: g.h, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh,
           z: Array.from(g.z) };
}
function runC(name, grid, x, y, opts) {
  let result = null, error = null;
  try { result = strip(C.runJob("catchment", { grid, x, y }).result); }
  catch (e) { error = e.message; }
  const rec = { name, x, y, result, error };
  if (opts && opts.real) rec.real = opts.real; else rec.grid = gridOut(grid);
  catch_.push(rec);
  console.log(name.padEnd(34), error ? "ERROR " + error
    : result.cells + " cells, edge " + result.touchesEdge + ", rings " + result.rings.length);
}
function synthGrid(w, h, cell, f, x0 = 0, y0 = 0) {
  const z = new Float32Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) z[j * w + i] = f(i, j);
  return { x0, y0, cell, w, h, i0: 0, j0: 0, sw: w, sh: h, z };
}
/* the real windows */
{
  const dref = T.readJSON("test/fixtures/drop_ref.json").swale;
  const abp = T.loadDem("dem_abp");
  const D = dref.drop;
  const swale = T.gridSpec(abp, [D[0] - 700, D[1] - 700, D[0] + 700, D[1] + 700], 0);
  const dx = D[0] - swale.cell / 2, dy = D[1] - swale.cell / 2;
  runC("swale (harness §9.1)", swale, dx, dy,
       { real: { dem: "dem_abp", bbox: [D[0] - 700, D[1] - 700, D[0] + 700, D[1] + 700], pad: 0 } });
  const sub = { x0: swale.x0 + swale.i0 * swale.cell, y0: swale.y0 + swale.j0 * swale.cell, cell: swale.cell,
                w: swale.sw, h: swale.sh, i0: 0, j0: 0, sw: swale.sw, sh: swale.sh, z: swale.z };
  runC("swale as a standalone grid", sub, dx, dy,
       { real: { dem: "dem_abp", bbox: [D[0] - 700, D[1] - 700, D[0] + 700, D[1] + 700], pad: 0, standalone: true } });
  const site = T.loadDem("dem_site");
  const sb = [6372600, 2127600, 6374000, 2129000];
  const sg = T.gridSpec(site, sb, 0);
  runC("dem_site 2-ft window", sg, 6373300, 2128300, { real: { dem: "dem_site", bbox: sb, pad: 0 } });
  runC("dem_site window, a point outside", sg, 6371000, 2128300, { real: { dem: "dem_site", bbox: sb, pad: 0 } });
}
/* synthetic */
runC("cone pit (fills flat)", synthGrid(41, 41, 5, (i, j) => 100 + Math.hypot(i - 20, j - 20) * 0.5), 100, 100);
runC("valley to the south edge", synthGrid(41, 31, 5, (i, j) => 100 + Math.abs(i - 20) * 0.4 + j * 0.3 + Math.sin(i * j * 0.05) * 0.2), 100, 0);
runC("valley, a tributary drop", synthGrid(41, 31, 5, (i, j) => 100 + Math.abs(i - 20) * 0.4 + j * 0.3 + Math.sin(i * j * 0.05) * 0.2), 100, 60);
runC("cone pit, off-centre drop", synthGrid(41, 41, 5, (i, j) => 100 + Math.hypot(i - 20, j - 20) * 0.5), 61.2, 140.4);
runC("plane off the edge", synthGrid(30, 20, 10, (i, j) => 100 - i * 0.3 + Math.abs(j - 10) * 0.1), 290, 100);
runC("plane, a mid-slope drop", synthGrid(30, 20, 10, (i, j) => 100 - i * 0.3 + Math.abs(j - 10) * 0.1), 150, 100);
runC("nodata holes", synthGrid(40, 40, 2, (i, j) => {
  if ((i - 12) * (i - 12) + (j - 25) * (j - 25) < 20) return NaN;
  if (i === 0 || j === 39) return NaN;
  return 50 + Math.abs(i - 20) * 0.3 + j * 0.2 + Math.sin(i * 0.7) * 0.2;
}), 40, 0);
{
  /* a window of a bigger synthetic grid, with a non-zero origin */
  const W = 60, Hh = 50, cell = 3, X0 = 6370000.5, Y0 = 2127000.25;
  const full = (i, j) => 200 + Math.abs(i - 35) * 0.3 + j * 0.25 + Math.cos(i * 0.4) * Math.sin(j * 0.3) * 0.6;
  const i0 = 11, j0 = 7, sw = 40, sh = 33, z = new Float32Array(sw * sh);
  for (let j = 0; j < sh; j++) for (let i = 0; i < sw; i++) z[j * sw + i] = full(i0 + i, j0 + j);
  const g = { x0: X0, y0: Y0, cell, w: W, h: Hh, i0, j0, sw, sh, z };
  runC("windowed grid", g, X0 + 35 * cell, Y0 + j0 * cell);
  runC("windowed grid, standalone", { x0: X0 + i0 * cell, y0: Y0 + j0 * cell, cell, w: sw, h: sh,
        i0: 0, j0: 0, sw, sh, z }, X0 + 35 * cell, Y0 + j0 * cell);
  runC("windowed grid, a ridge drop", g, X0 + 20 * cell, Y0 + 30 * cell);
}
runC("flat", synthGrid(12, 9, 1, () => 10), 5, 4);
runC("puddle on a slope", synthGrid(50, 30, 4, (i, j) => {
  let z = 100 - i * 0.2 + Math.abs(j - 15) * 0.15;
  if (Math.hypot(i - 25, j - 15) < 5) z -= 1.5;
  return z;
}), 196, 60);
runC("one row", synthGrid(20, 1, 1, i => 20 - i), 19, 0);
runC("refused: outside", synthGrid(10, 10, 1, (i, j) => i + j), -0.6, 3);
runC("refused: outside high", synthGrid(10, 10, 1, (i, j) => i + j), 3, 9.5);
runC("rounding at the half", synthGrid(10, 10, 1, (i, j) => i + j), 3.5, 2.5);
runC("refused: NoData", synthGrid(10, 10, 1, (i, j) => (i === 4 && j === 4 ? NaN : i + j)), 4.2, 3.9);
runC("refused: NaN point", synthGrid(10, 10, 1, (i, j) => i + j), NaN, 3);

/* ======================== hydraulics ======================== */
const hyd = [];
function runH(name, job) {
  const R = strip(C.runJob("hydraulics", job).result);
  hyd.push({ name, job, result: R });
  console.log(name.padEnd(34), R.totalConduits + " conduits, " + R.unknownConduits + " unknown, "
    + R.inlets.length + " inlets, " + R.chains.length + " chains");
}
/* §14.1 */
{
  const cases = [[24, 0.012, 0.005], [18, 0.013, 0.01], [36, 0.024, 0.002]];
  runH("14.1 Manning", { conduits: cases.map((c, k) => ({
    id: "c" + k, from: "a" + k, to: "b" + k, length_ft: 100,
    diameter_in: c[0], n: c[1], slope: c[2] })), nodes: [] });
}
runH("14.2 nothing is invented", { conduits: [
  { id: "no_d", from: "a", to: "b", length_ft: 100, diameter_in: null, n: 0.012, slope: 0.01 },
  { id: "no_s", from: "b", to: "c", length_ft: 100, diameter_in: 24, n: 0.012, slope: null },
  { id: "no_n", from: "c", to: "d", length_ft: 100, diameter_in: 24, n: null, slope: 0.01 },
  { id: "flat", from: "d", to: "e", length_ft: 100, diameter_in: 24, n: 0.012, slope: 0,
    slope_provisional: true, slope_source: "rim" }
], nodes: [] });
runH("14.3 HGL/EGL closes", {
  conduits: [
    { id: "upper", from: "n1", to: "n2", length_ft: 200, diameter_in: 24, n: 0.012,
      slope: 0.005, inflow_cfs: 12, next: "lower" },
    { id: "lower", from: "n2", to: "out", length_ft: 400, diameter_in: 24, n: 0.012,
      slope: 0.004, inflow_cfs: 15, next: null }
  ],
  nodes: [{ id: "n1", rim_ft: 1360, invert_ft: 1350 },
          { id: "n2", rim_ft: 1352, invert_ft: 1349 },
          { id: "out", rim_ft: 1340, invert_ft: 1338 }],
  tailwater_ft: 1339, entranceK: 0.5
});
runH("14.4 surcharge", {
  conduits: [{ id: "small", from: "n1", to: "out", length_ft: 400, diameter_in: 12,
               n: 0.013, slope: 0.002, inflow_cfs: 40, next: null }],
  nodes: [{ id: "n1", rim_ft: 1345, invert_ft: 1341 }, { id: "out", rim_ft: 1340 }],
  tailwater_ft: 1341
});
{
  const grate = { P_ft: 6, A_ft2: 2, length_ft: 2 };
  runH("14.5 grate inlets", { conduits: [], nodes: [], inlets: [
    { id: "shallow", form: "sag", grate, depth_ft: 0.4 },
    { id: "deep", form: "sag", grate, depth_ft: 1.2 },
    { id: "nosize", form: "sag", grate: null, depth_ft: 0.4 },
    { id: "road", form: "ongrade", grate, V_fps: 4, V0_fps: 3, Sx: 0.02, E0: 0.7, Q_cfs: 3 }
  ] });
  runH("14.5 slow gutter", { conduits: [], nodes: [], inlets: [
    { id: "slow", form: "ongrade", grate, V_fps: 2, V0_fps: 3, Sx: 0.02, E0: 1, Q_cfs: 3 }] });
}
/* the corners */
runH("a branch, three tails, start sources", {
  conduits: [
    { id: "b1", from: "u1", to: "j", length_ft: 150, diameter_in: 18, n: 0.013, slope: 0.01, inflow_cfs: 4, next: "trunk" },
    { id: "b2", from: "u2", to: "j", length_ft: 90, diameter_in: 15, n: 0.013, slope: 0.02, inflow_cfs: 3.333, next: "trunk" },
    { id: "trunk", from: "j", to: "o", length_ft: 300, diameter_in: 24, n: 0.012, slope: 0.006, inflow_cfs: 7.333, next: null },
    { id: "lone_inv", from: "p", to: "q", length_ft: 50, diameter_in: 12, n: 0.024, slope: 0.03, inflow_cfs: 1.1 },
    { id: "lone_rim", from: "r", to: "s", length_ft: 0, diameter_in: 12, n: 0.024, slope: 0.03, inflow_cfs: 1.1 },
    { id: "lone_none", from: "t", to: "nowhere", length_ft: 75, diameter_in: 10, n: 0.013, slope: 0.01, inflow_cfs: 0.8 },
    { id: "ghost_next", from: "a", to: "b", length_ft: 40, diameter_in: 12, n: 0.013, slope: 0.01, next: "missing" }
  ],
  nodes: [{ id: "u1", rim_ft: 1300.5 }, { id: "u2", rim_ft: 1290.25 }, { id: "j", rim_ft: 1288, invert_ft: 1281.4 },
          { id: "o", rim_ft: 1280, invert_ft: 1275.55 }, { id: "q", invert_ft: 1100.123, rim_ft: 1105 },
          { id: "s", rim_ft: 999.87654 }, { id: "p", rim_ft: 1101 }, { id: "r", rim_ft: NaN }],
  entranceK: 0
});
runH("duplicates, integer-like ids, a cycle", {
  conduits: [
    { id: "7", from: "10", to: "2", length_ft: 100, diameter_in: 24, n: 0.012, slope: 0.004, inflow_cfs: 9, next: "x" },
    { id: "x", from: "2", to: "z9", length_ft: 120, diameter_in: 30, n: 0.012, slope: 0.003, inflow_cfs: 11 },
    { id: "x", from: "2", to: "1", length_ft: 130, diameter_in: 36, n: 0.013, slope: 0.002, inflow_cfs: 12.5 },
    { id: "cyc1", from: "c1", to: "c2", length_ft: 10, diameter_in: 12, n: 0.013, slope: 0.01, inflow_cfs: 1, next: "cyc2" },
    { id: "cyc2", from: "c2", to: "c1", length_ft: 10, diameter_in: 12, n: 0.013, slope: 0.01, inflow_cfs: 1, next: "cyc1" },
    { id: "nanq", from: "00", to: "01", length_ft: null, diameter_in: 12, n: 0.013, slope: 0.01, inflow_cfs: NaN },
    { id: "neg", from: "a", to: "b", length_ft: 60, diameter_in: 12, n: 0.013, slope: -0.02, inflow_cfs: 2,
      material: "", slope_source: "" },
    { id: "inf", from: "a", to: "b", length_ft: 60, diameter_in: 0, n: -1, slope: Infinity, material: "RCP" },
    { id: "big", from: "4294967295", to: "4294967294", length_ft: 1e3, diameter_in: 48, n: 0.012, slope: 0.001,
      inflow_cfs: 1e-7 }
  ],
  nodes: [{ id: "10", rim_ft: 1210.444 }, { id: "2", rim_ft: 1205, invert_ft: 1199 }, { id: "z9", rim_ft: 1190 },
          { id: "1", rim_ft: 1188.8 }, { id: "c1", rim_ft: 5 }, { id: "00", rim_ft: 20 }, { id: "01", rim_ft: 19 },
          { id: "4294967294", rim_ft: 7 }, { id: "4294967295", rim_ft: 8 }],
  tailwater_ft: null, entranceK: 1.25
});
runH("an absurd flow and a tailwater", {
  conduits: [{ id: "c", from: "a", to: "b", length_ft: 500, diameter_in: 8, n: 0.011, slope: 0.0005,
               inflow_cfs: 25, next: null }],
  nodes: [{ id: "a", rim_ft: 1003.2 }, { id: "b", rim_ft: 990 }],
  tailwater_ft: 1001.7777
});
{
  const g = { P_ft: 4.5, A_ft2: 1.6, length_ft: 3 };
  runH("every inlet branch", { conduits: [], nodes: [], inlets: [
    { id: "sag_dflt", grate: g, depth_ft: 0.75 },
    { id: "sag_empty_form", form: "", grate: g, depth_ft: 2 },
    { id: "sag_coeffs", form: "sag", grate: g, depth_ft: 0.33, Cw: 2.3, Co: 0.6, node: "n" },
    { id: "sag_no_depth", form: "sag", grate: g },
    { id: "sag_zero_depth", form: "sag", grate: g, depth_ft: 0 },
    { id: "zero_area", form: "sag", grate: { P_ft: 4, A_ft2: 0 }, depth_ft: 1 },
    { id: "no_P", form: "sag", grate: { A_ft2: 1 }, depth_ft: 1 },
    { id: "og_Lft", form: "ongrade", grate: { P_ft: 4, A_ft2: 1 }, L_ft: 2.5, V_fps: 5.5, Sx: 0.03, E0: 0.55, Q_cfs: 2.2 },
    { id: "og_fast", form: "on grade", grate: g, V_fps: 20, V0_fps: 1, Sx: 0.015, E0: 0.8, Q_cfs: 6 },
    { id: "og_noV0", form: "x", grate: g, V_fps: 3.3, Sx: 0.04, E0: 0.4, Q_cfs: 1.7 },
    { id: "og_noE0", form: "ongrade", grate: g, V_fps: 3, Sx: 0.04, Q_cfs: 1 },
    { id: "og_noQ", form: "ongrade", grate: g, V_fps: 3, Sx: 0.04, E0: 0.5 },
    { id: "og_noL", form: "ongrade", grate: { P_ft: 4, A_ft2: 1, length_ft: 0 }, V_fps: 3, Sx: 0.04, E0: 0.5, Q_cfs: 1 },
    { id: "og_noSx", form: "ongrade", grate: g, V_fps: 3, E0: 0.5, Q_cfs: 1 }
  ] });
}
runH("an empty job", {});

/* the site's network, through both builders */
const M = H.stormModel();
const NET = M.NET;
const jobPJ = H.pipeJobFrom(NET, M, null);
runH("site: harness pipeJobFrom", jobPJ);
function appJobFor(flows, brokenIds) {
  const SBMM = {
    storm: {
      data: () => NET, rims: () => M.rims,
      node: id => M.byId[id] || null,
      statusOf: id => (brokenIds.includes(id) ? "broken"
        : (NET.conduits.find(c => c.id === id) || {}).status || "assumed_working"),
      nextOf: id => {
        const c = NET.conduits.find(q => q.id === id);
        const nx = c && NET.conduits.find(q => q.from === c.to && q.id !== c.id);
        return nx ? nx.id : null;
      }
    }
  };
  const src = cutOf(PJ, "const PIPE_N = {", "const COL_OK") + cutOf(PJ, "function jobFor(flows) {", "async function run(");
  return new Function("SBMM", src + "return jobFor;")(SBMM)(flows);
}
const jobApp = appJobFor(null, []);
runH("site: app jobFor, no storm", jobApp);
/* invented design flows: every conduit gets one, some zero, one broken */
const flows = {}, brokenIds = ["road_drain_10_11", "herman_main_n"];
NET.conduits.forEach((c, k) => { flows[c.id] = k % 5 === 0 ? 0 : 0.37 + k * 1.913; });
const jobAppQ = appJobFor(flows, brokenIds);
runH("site: app jobFor, design flows", jobAppQ);
/* the same network with the two Jacobs pipes' far ends surveyed too, so a
   real (invert) slope and the provisional-flag paths are exercised */
{
  const J = JSON.parse(JSON.stringify(jobApp));
  for (const c of J.conduits) if (c.diameter_in == null) { c.diameter_in = 18; c.n = 0.013; }
  for (const c of J.conduits) c.inflow_cfs = 3.5;
  runH("site: app job, sizes filled", J);
}

fs.writeFileSync(out, JSON.stringify({
  catchment: catch_, hydraulics: hyd,
  site: { flows, broken: brokenIds, jobHarness: jobPJ, jobApp, jobAppQ }
}, (k, v) => sp(v)));
console.log("wrote " + out);
