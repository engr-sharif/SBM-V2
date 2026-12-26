/* The JavaScript half of tests/trees.rs's and tests/raster.rs's identity
   tests.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so `treeDetect`
   and `demRasterRGBA` are the pure-JavaScript reference). The terrain comes
   through test/lib/terrain.mjs (loadDem / gridSpec / subGrid / synthGrid),
   exactly as the harness's `trees` and `raster` sections build it.

   What is run:

     * trees: the harness's `secTrees` job (the e2e's 800 x 800 ft CHM window,
       minH 6, minCrown 4), the same window standalone and under other
       options, the WHOLE canopy model as tools/trees_detect.mjs `site` runs
       it, and synthetic grids (cones, plateaus, NoData, a window of a larger
       grid, a 2-ft cell, negative heights, no maxima at all);
     * raster: every job of the harness's `secRaster` (the synthetic plane
       with the coarse ramp and the 64-tooth sawtooth, aspect, the hypso
       read-backs, the windowed-vs-standalone identity, the lake's NoData),
       the app's own composites (js/analysis.js buildComposite: slope, aspect
       and hypso over dem_site at stride 2 and dem_abp at stride 1, the canopy
       model at stride 1, the app's RAMPS), and synthetic grids exercising
       each kind, strides, a window, NoData, nanColor, fractional colours and
       alphas, and a ramp too short to read (the error).

   A real grid is described (dem, bbox, pad, standalone) plus a hash of its
   bytes so the native side can prove it rebuilt the same Float32 values; a
   synthetic grid is written out whole. RGBA buffers longer than LIMIT bytes
   are written as two 32-bit hashes plus every STEP-th byte.

     node v2/crates/sbmm-kernels/tests/support/trees_ref.mjs /path/to/trees_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "trees_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

const LIMIT = 40000, STEP = 997;
function hashes(a) {
  const u8 = new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
  let h1 = 0x811c9dc5 | 0, h2 = 0x01000193 ^ 0x5bd1e995;
  for (let i = 0; i < u8.length; i++) {
    h1 = Math.imul(h1 ^ u8[i], 0x01000193);
    h2 = Math.imul(h2 ^ u8[i], 0x5bd1e995); h2 ^= h2 >>> 15;
  }
  return [h1 >>> 0, h2 >>> 0];
}
const num = v => (typeof v === "number" && !Number.isFinite(v) ? null : v);
function bytes(a) {
  if (a.length <= LIMIT) return Array.from(a);
  const sample = [];
  for (let i = 0; i < a.length; i += STEP) sample.push(a[i]);
  return { n: a.length, hash: hashes(a), sample };
}
const synthOut = g => ({ x0: g.x0, y0: g.y0, cell: g.cell, w: g.w, h: g.h, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh,
                         z: Array.from(g.z, num) });
const realOut = (g, dem, bbox, pad, standalone) => ({ dem, bbox, pad, standalone,
  i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh, w: g.w, h: g.h, x0: g.x0, y0: g.y0, cell: g.cell, zhash: hashes(g.z) });

/* ============================== trees =================================== */
const trees = [];
function runT(name, grid, gridOut, job) {
  let R, error = null;
  try { R = C.runJob("trees", Object.assign({ grid }, job)).result; }
  catch (e) { error = String(e.message); }
  const o = { name, grid: gridOut, job: Object.assign({}, job) };
  if (error) o.error = error;
  else o.result = { x: Array.from(R.x), y: Array.from(R.y), h: Array.from(R.h), area: Array.from(R.area),
                    radius: Array.from(R.radius), n: R.n, maxima: R.maxima, dropped: R.dropped, minH: num(R.minH) };
  trees.push(o);
  console.log("trees  ", name.padEnd(40), error ? "error: " + error : R.n + " trees, " + R.maxima + " maxima");
}
const chm = T.loadDem("chm");
{
  const bbox = [6371000, 2128900, 6371800, 2129700];
  const g = T.gridSpec(chm, bbox, 2);
  runT("secTrees", g, realOut(g, "chm", bbox, 2, false), { minH: 6, minCrown: 4 });
  const s = T.subGrid(chm, bbox);
  runT("secTrees window standalone (pad 0)", s, realOut(s, "chm", bbox, 0, true), { minH: 6, minCrown: 4 });
  runT("secTrees cutFrac 0.5", g, realOut(g, "chm", bbox, 2, false), { minH: 6, minCrown: 4, cutFrac: 0.5 });
  runT("secTrees minH 20, minCrown default", g, realOut(g, "chm", bbox, 2, false), { minH: 20 });
  runT("secTrees minCrown 0", g, realOut(g, "chm", bbox, 2, false), { minH: 6, minCrown: 0 });
  runT("secTrees minH 200 (no maxima)", g, realOut(g, "chm", bbox, 2, false), { minH: 200, minCrown: 4 });
  const W = T.gridSpec(chm);
  runT("whole CHM (trees_detect.mjs site)", W, realOut(W, "chm", null, 0, false), { minH: 6, minCrown: 4 });
}
{
  /* synthetic: cones of different heights and a flat-topped crown, NoData */
  const cones = [[10, 12, 30], [25, 14, 18], [18, 30, 45], [33, 33, 9], [5, 34, 12]];
  const f = (x, y, i, j) => {
    if (i >= 38 && j < 4) return NaN;                     // a NoData corner
    let v = 0;
    for (const [ci, cj, hh] of cones) v = Math.max(v, hh - 1.6 * Math.hypot(i - ci, j - cj));
    if (Math.abs(i - 28) <= 1 && Math.abs(j - 5) <= 1) v = 22;   // a 3x3 plateau
    return v;
  };
  const g = T.synthGrid(1000, 2000, 1, 40, 40, f);
  runT("synth cones", g, synthOut(g), { minH: 6, minCrown: 4 });
  runT("synth cones cutFrac 0", g, synthOut(g), { minH: 6, minCrown: 4, cutFrac: 0 });
  runT("synth cones minCrown 60", g, synthOut(g), { minH: 6, minCrown: 60 });
  runT("synth cones minH absent", g, synthOut(g), { minCrown: 4 });
  /* a window of a larger synthetic grid: i0/j0/sw/sh honoured */
  const full = T.synthGrid(1000, 2000, 1, 60, 50, (x, y, i, j) => f(x, y, i - 7, j - 5));
  const sw = 40, sh = 40, i0 = 7, j0 = 5, z = new Float32Array(sw * sh);
  for (let j = 0; j < sh; j++) for (let i = 0; i < sw; i++) z[j * sw + i] = full.z[(j0 + j) * 60 + i0 + i];
  const win = { x0: 1000, y0: 2000, cell: 1, w: 60, h: 50, i0, j0, sw, sh, z };
  runT("synth cones as a window", win, synthOut(win), { minH: 6, minCrown: 4 });
  /* a 2-ft cell: rMinC = 2, crown areas in 4-ft2 cells */
  const g2 = T.synthGrid(500, 700, 2, 40, 40, f);
  runT("synth cones 2-ft cell", g2, synthOut(g2), { minH: 6, minCrown: 4 });
  const g3 = T.synthGrid(500, 700, 0.5, 40, 40, f);
  runT("synth cones 0.5-ft cell", g3, synthOut(g3), { minH: 6, minCrown: 1 });
  /* negative heights above a negative minimum: the counting sort's bins
     below zero are not Int32Array elements and silently drop out */
  const gn = T.synthGrid(0, 0, 1, 20, 20, (x, y, i, j) => 8 - 0.9 * Math.hypot(i - 9, j - 10) - 3);
  runT("synth negative heights", gn, synthOut(gn), { minH: -5, minCrown: 1 });
  /* a flat grid: every cell is a maximum, one plateau seed survives per run */
  const gf = T.synthGrid(0, 0, 1, 12, 9, () => 10);
  runT("synth flat 10 ft", gf, synthOut(gf), { minH: 6, minCrown: 4 });
  const ge = T.synthGrid(0, 0, 1, 10, 10, () => NaN);
  runT("synth all NoData", ge, synthOut(ge), { minH: 6, minCrown: 4 });
  const gs = T.synthGrid(0, 0, 1, 7, 5, (x, y, i, j) => (i * 7 + j * 13) % 11 + 5);
  runT("synth sawtooth", gs, synthOut(gs), { minH: 6, minCrown: 1 });
}

/* ============================== raster ================================== */
const rasters = [];
function runR(name, grid, gridOut, job) {
  let R, error = null;
  try { R = C.runJob("raster", Object.assign({ grid }, job)).result; }
  catch (e) { error = String(e.message); }
  const o = { name, grid: gridOut, job: Object.assign({}, job) };
  if (error) o.error = error; else o.result = { W: R.W, H: R.H, rgba: bytes(R.rgba) };
  rasters.push(o);
  console.log("raster ", name.padEnd(40), error ? "error: " + error : R.W + "x" + R.H);
}
const COARSE = [[0, 0, 0], [255, 255, 255]];
const sawtooth = n => { const s = []; for (let k = 0; k <= n; k++) s.push(k % 2 ? [255, 255, 255] : [0, 0, 0]); return s; };
const RAMPS = {
  slope: [[46, 89, 58], [122, 168, 82], [222, 199, 84], [226, 133, 62], [204, 66, 57], [131, 54, 122]],
  hypso: [[38, 84, 105], [64, 130, 109], [141, 166, 92], [216, 187, 122], [190, 138, 96], [236, 232, 227]],
  canopy: [[230, 225, 205], [140, 180, 110], [60, 130, 70], [20, 80, 45]]
};
{
  /* secRaster: the plane */
  const G = 0.10, A = 135 * Math.PI / 180, gx = G * Math.sin(A), gy = G * Math.cos(A);
  const plane = T.synthGrid(6371000, 2128000, 1, 200, 200,
    (x, y) => 1400 + gx * (x - 6371000) + gy * (y - 2128000));
  const P = synthOut(plane);
  runR("secRaster plane slope coarse", plane, P,
       { stride: 1, alpha: 255, kind: "slope", ramp: COARSE, zlo: 0, zhi: 1, nanColor: null });
  runR("secRaster plane slope sawtooth 64", plane, P,
       { stride: 1, alpha: 255, kind: "slope", ramp: sawtooth(64), zlo: 0, zhi: 1, nanColor: null });
  runR("secRaster plane aspect", plane, P,
       { stride: 1, alpha: 255, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });

  /* secRaster: hypso read-backs over the real window */
  const abp = T.loadDem("dem_abp");
  const bbox = [6371200, 2128600, 6371800, 2129200];
  const win = T.subGrid(abp, bbox);
  const WO = realOut(win, "dem_abp", bbox, 0, true);
  let wlo = Infinity, whi = -Infinity;
  for (let k = 0; k < win.z.length; k++) { const v = win.z[k]; if (!isNaN(v)) { if (v < wlo) wlo = v; if (v > whi) whi = v; } }
  const q = (whi - wlo) / 255;
  for (const [zlo, zhi, tag] of [[wlo, whi, "coarse"], [wlo - 2 * q, wlo + 2 * q, "fine min"], [whi - 2 * q, whi + 2 * q, "fine max"]])
    runR("secRaster hypso " + tag, win, WO, { stride: 1, alpha: 255, kind: "hypso", ramp: COARSE, zlo, zhi, nanColor: null });
  runR("secRaster slope standalone", win, WO,
       { stride: 1, alpha: 255, kind: "slope", ramp: COARSE, zlo: 0, zhi: 1, nanColor: null });
  const winSpec = T.gridSpec(abp, bbox, 0);
  runR("secRaster slope windowed spec", winSpec, realOut(winSpec, "dem_abp", bbox, 0, false),
       { stride: 1, alpha: 255, kind: "slope", ramp: COARSE, zlo: 0, zhi: 1, nanColor: null });
  runR("windowed spec aspect stride 3", winSpec, realOut(winSpec, "dem_abp", bbox, 0, false),
       { stride: 3, alpha: 200, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });

  /* secRaster: NoData stays transparent */
  const site = T.loadDem("dem_site");
  const lbox = [6368900, 2125200, 6369500, 2125800];
  const lake = T.subGrid(site, lbox);
  runR("secRaster lake hypso", lake, realOut(lake, "dem_site", lbox, 0, true),
       { stride: 1, alpha: 200, kind: "hypso", ramp: COARSE, zlo: 1300, zhi: 1400, nanColor: null });
  runR("lake slope nanColor", lake, realOut(lake, "dem_site", lbox, 0, true),
       { stride: 1, alpha: 200, kind: "slope", ramp: RAMPS.slope, zlo: 0, zhi: 1, nanColor: [12.5, 13.5, 260] });

  /* the app's composites (js/analysis.js buildComposite + specFor, demRaster) */
  let slo = Infinity, shi = -Infinity;
  for (let k = 0; k < site.z.length; k++) { const v = site.z[k]; if (!isNaN(v)) { if (v < slo) slo = v; if (v > shi) shi = v; } }
  const gS = T.gridSpec(site), gA = T.gridSpec(abp), gC = T.gridSpec(chm);
  const oS = realOut(gS, "dem_site", null, 0, false), oA = realOut(gA, "dem_abp", null, 0, false);
  runR("app slope dem_site stride 2", gS, oS, { stride: 2, alpha: 200, kind: "slope", ramp: RAMPS.slope, zlo: 0, zhi: 1, nanColor: null });
  runR("app slope dem_abp", gA, oA, { stride: 1, alpha: 200, kind: "slope", ramp: RAMPS.slope, zlo: 0, zhi: 1, nanColor: null });
  runR("app aspect dem_site stride 2", gS, oS, { stride: 2, alpha: 200, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });
  runR("app aspect dem_abp", gA, oA, { stride: 1, alpha: 200, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });
  runR("app hypso dem_site stride 2", gS, oS, { stride: 2, alpha: 200, kind: "hypso", ramp: RAMPS.hypso, zlo: slo, zhi: shi, nanColor: null });
  runR("app hypso dem_abp", gA, oA, { stride: 1, alpha: 200, kind: "hypso", ramp: RAMPS.hypso, zlo: slo, zhi: shi, nanColor: null });
  runR("app canopy chm", gC, realOut(gC, "chm", null, 0, false),
       { stride: 1, alpha: 200, kind: "canopy", ramp: RAMPS.canopy, zlo: 0, zhi: 1, nanColor: null });
}
{
  /* synthetic: a bumpy surface with a NoData patch, shipped as a window */
  const fw = 37, fh = 29;
  const fz = (i, j) => (i > 20 && i < 26 && j > 8 && j < 13) ? NaN
    : 1300 + 3 * Math.sin(i * 0.37) * Math.cos(j * 0.23) + 0.8 * i - 0.35 * j + ((i * 31 + j * 17) % 7) * 0.11;
  const full = T.synthGrid(100, 200, 1.5, fw, fh, (x, y, i, j) => fz(i, j));
  const FO = synthOut(full);
  const i0 = 4, j0 = 3, sw = 29, sh = 23, z = new Float32Array(sw * sh);
  for (let j = 0; j < sh; j++) for (let i = 0; i < sw; i++) z[j * sw + i] = full.z[(j0 + j) * fw + i0 + i];
  const win = { x0: 100, y0: 200, cell: 1.5, w: fw, h: fh, i0, j0, sw, sh, z };
  const WO = synthOut(win);
  const r3 = [[0, 0, 0], [255, 128, 1], [17.5, 300, -20]];
  for (const [g, o, tag] of [[full, FO, "whole"], [win, WO, "window"]])
    for (const stride of [1, 2, 5, 0]) {
      runR(`synth ${tag} slope s${stride}`, g, o, { stride, alpha: 255, kind: "slope", ramp: r3, zlo: 0, zhi: 1, nanColor: [10.5, 11.5, 12.49] });
      runR(`synth ${tag} aspect s${stride}`, g, o, { stride, alpha: 127.5, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });
      runR(`synth ${tag} hypso s${stride}`, g, o, { stride, alpha: 128.5, kind: "hypso", ramp: RAMPS.hypso, zlo: 1295, zhi: 1335, nanColor: [1, 2, 3] });
      runR(`synth ${tag} canopy s${stride}`, g, o, { stride, alpha: 300, kind: "canopy", ramp: r3, zlo: 0, zhi: 1, nanColor: null });
    }
  /* canopy heights straddling the 2-ft floor */
  const cg = T.synthGrid(0, 0, 1, 23, 7, (x, y, i, j) => (i === 3 && j === 2) ? NaN : i * 5 - 3 + j * 0.25);
  runR("synth canopy floor", cg, synthOut(cg), { stride: 1, alpha: 200, kind: "canopy", ramp: RAMPS.canopy, zlo: 0, zhi: 1, nanColor: null });
  /* hypso with zlo == zhi (the 1e-9 span), outside the domain on both sides */
  runR("synth hypso degenerate span", full, FO, { stride: 1, alpha: 200, kind: "hypso", ramp: COARSE, zlo: 1310, zhi: 1310, nanColor: null });
  /* alpha absent: undefined stores 0 */
  runR("synth slope alpha absent", full, FO, { stride: 1, kind: "slope", ramp: COARSE, zlo: 0, zhi: 1, nanColor: null });
  /* a ramp too short to read: the JavaScript throws at the first pixel */
  runR("synth slope one-stop ramp", full, FO, { stride: 1, alpha: 200, kind: "slope", ramp: [[1, 2, 3]], zlo: 0, zhi: 1, nanColor: null });
  /* a one-node window, and a one-row one */
  const one = { x0: 100, y0: 200, cell: 1.5, w: fw, h: fh, i0: 10, j0: 10, sw: 1, sh: 1, z: new Float32Array([full.z[10 * fw + 10]]) };
  runR("synth one-node window slope", one, synthOut(one), { stride: 1, alpha: 200, kind: "slope", ramp: COARSE, zlo: 0, zhi: 1, nanColor: [9, 9, 9] });
  /* a steep plane in every direction for aspect's quadrants */
  const cone = T.synthGrid(0, 0, 1, 31, 31, (x, y, i, j) => 100 - Math.hypot(i - 15, j - 15) * 0.8);
  runR("synth cone aspect", cone, synthOut(cone), { stride: 1, alpha: 255, kind: "aspect", ramp: null, zlo: 0, zhi: 1, nanColor: null });
  runR("synth cone slope sawtooth", cone, synthOut(cone), { stride: 1, alpha: 255, kind: "slope", ramp: sawtooth(64), zlo: 0, zhi: 1, nanColor: null });
}

fs.writeFileSync(out, JSON.stringify({ trees, rasters }));
console.log("wrote", out, trees.length, "tree cases,", rasters.length, "raster cases");
