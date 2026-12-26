/* The JavaScript half of tests/accum.rs's identity test.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so every kernel
   here — `accum`, the `fillDem` under it and the `drainage` map it is
   checked against — is the pure-JavaScript reference). The storm network's
   conduit list, the Clear Lake ring and the 4-ft grid are built by the
   harness's OWN functions (stormModel, drainConduits, clearLakeRing,
   decimateGrid), cut out of test/kernels.mjs's text rather than restated.

   What is run:

     * the synthetic cases of test/kernels.mjs's `accum` section (§13.1-13.6),
       each with its grid's values written out so the native side computes on
       the same Float32 bits (the planes are built with Math.cos / Math.sin);
     * the whole site at 4 ft (the field run) and at 2 ft, D8 and D-infinity,
       with the storm network and without, with the drainage map's labels
       (the §11.8 identity) and probes at the impoundment's two barrels and
       along every outlet's longest flow path;
     * Math.atan2 over a spread of arguments, for the native port of it.

   Rasters longer than LIMIT values are written as two 32-bit hashes of their
   bytes plus every STEP-th value; everything else is written whole (NaN as
   null).

     node v2/crates/sbmm-kernels/tests/support/accum_ref.mjs /path/to/accum_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "accum_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;
const AC = 43560;

/* ---- the harness's own builders, cut out of test/kernels.mjs ---- */
const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cut = (from, to) => {
  const a = K.indexOf(from), b = K.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has " + from);
  return K.slice(a, b);
};
const H = new Function("T",
  cut("function stormModel()", "/* js/water.js traceRun(), the window chain and all */") +
  cut("function drainConduits(M, grid)", "/* js/water.js traceRun(), pinned to ONE grid") +
  "return { stormModel, drainConduits, clearLakeRing, decimateGrid };")(T);

/* ---- serialisation ---- */
const LIMIT = 20000, STEP = 997;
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
function raster(a) {
  if (a.length <= LIMIT) return Array.from(a, num);
  const sample = [];
  for (let i = 0; i < a.length; i += STEP) sample.push(num(a[i]));
  return { n: a.length, hash: hashes(a), sample };
}
function ser(R) {
  const o = {};
  for (const k of Object.keys(R)) {
    if (k === "ms") continue;
    const v = R[k];
    o[k] = ArrayBuffer.isView(v) ? raster(v) : v;
  }
  return o;
}

/* ---- the synthetic cases, §13 ---- */
function accGrid(w, h, cell, f) {
  const z = new Float32Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) z[j * w + i] = f(i, j);
  return { x0: 0, y0: 0, cell, w, h, i0: 0, j0: 0, sw: w, sh: h, z };
}
const synth = [];
function runS(name, grid, job) {
  const R = C.runJob("accum", Object.assign({ grid }, job)).result;
  const jobOut = Object.assign({}, job);
  synth.push({ name, grid: { w: grid.w, h: grid.h, cell: grid.cell, z: Array.from(grid.z, num) },
               job: jobOut, result: ser(R) });
  console.log(name.padEnd(30), R.method, "max", R.maxAcc_ft2, "loops", R.loops, "streams", R.streamLinks);
}
{
  const w = 40, h = 30, cell = 10;
  for (const method of ["d8", "dinf"])
    runS("13.1 plane " + method, accGrid(w, h, cell, (i) => 100 - i * 0.5),
         { method, stride: 1, probes: [[38 * cell, 15 * cell], [20 * cell, 15 * cell]] });
}
{
  const n = 41, cell = 10;
  for (const deg of [0, 22.5, 45]) for (const method of ["dinf", "d8"]) {
    const a = deg * Math.PI / 180;
    const grid = accGrid(n, n, cell, (i, j) => 100 - (i * Math.cos(a) + j * Math.sin(a)) * 0.4);
    const probes = [];
    for (let j = 0; j < n; j++) probes.push([(n - 1) * cell, j * cell]);
    for (let i = 0; i < n - 1; i++) probes.push([i * cell, (n - 1) * cell]);
    runS("13.2 plane " + deg + " " + method, grid, { method, stride: 1, probes });
  }
}
{
  const n = 61, cell = 5;
  for (const method of ["d8", "dinf"])
    runS("13.3 cone " + method, accGrid(n, n, cell, (i, j) => 100 - Math.hypot(i - 30, j - 30) * 0.5),
         { method, stride: 1 });
}
const yGrid = () => accGrid(121, 81, 10, (i, j) => {
  const trunk = Math.abs(i - 60) * 0.5 + j * 0.15;
  const armL = Math.abs((i - 60) + (j - 40) * 0.8) * 0.5 + j * 0.15;
  const armR = Math.abs((i - 60) - (j - 40) * 0.8) * 0.5 + j * 0.15;
  return 100 + (j > 40 ? Math.min(armL, armR) : trunk);
});
for (const method of ["d8", "dinf"])
  runS("13.4 Y " + method, yGrid(), { method, stride: 1, streamThreshold_ft2: 30000 });
{
  const cell = 10;
  const grid = () => accGrid(60, 30, cell, (i, j) => {
    if (i < 24) return 100 + Math.hypot(i - 12, j - 15) * 0.4;
    if (i < 28) return 130 - (i - 24) * 0.5;
    return 120 - (i - 28) * 0.5;
  });
  const cd = [{ id: "pipe", ix: 12 * cell, iy: 15 * cell, rim: 100.0,
                ox: 40 * cell, oy: 15 * cell, next: null, outfall: false }];
  const pr = [[40 * cell, 15 * cell], [12 * cell, 15 * cell]];
  for (const method of ["d8", "dinf"]) {
    runS("13.5 pipe " + method, grid(), { method, stride: 1, conduits: cd, captureFt: 3, probes: pr });
    runS("13.5 no pipe " + method, grid(), { method, stride: 1, probes: pr });
  }
}
{
  const mk = () => accGrid(121, 81, 10, (i, j) => 100 + Math.abs(i - 60) * 0.5 + j * 0.15);
  for (const method of ["d8", "dinf"]) {
    runS("13.6 full " + method, mk(), { method, stride: 1 });
    runS("13.6 stride 4 " + method, mk(), { method, stride: 4 });
  }
}

/* ---- the site ---- */
const site = T.loadDem("dem_site");
const M = H.stormModel();
const LR = H.clearLakeRing();
const full = () => T.gridSpec(site, null, 0);
const siteRuns = [];
for (const res of [4, 2]) {
  const g = res === 4 ? H.decimateGrid(full(), 2) : full();
  const cds = H.drainConduits(M, g);
  const t0 = Date.now();
  const D = C.runJob("drainage", { grid: g, conduits: cds, captureFt: 3, lakeRing: LR, stride: 1, maxPolys: 0 }).result;
  console.log(res + "-ft drainage", D.sinks.length, "outlets", (Date.now() - t0) + " ms");
  const labels = { data: D.labels, w: D.w, h: D.h, cell: D.dCell, x0: D.x0, y0: D.y0 };
  const barrels = cds.filter(c => {
    const rec = M.NET.conduits.find(q => q.id === c.id);
    const nd = rec ? M.byId[rec.from] : null;
    return !!(nd && nd.invert_ft != null);
  }).map(c => [c.ix, c.iy]);
  const pathProbes = [];
  for (const s of D.sinks) if (s.path && s.path.length >= 3) for (const p of s.path) pathProbes.push([p[0], p[1]]);
  const stride = res === 4 ? 1 : 4;
  const drain = { labels: raster(D.labels),
                  sinks: D.sinks.map(s => ({ label: s.label, id: s.id, cells: s.cells, area_ft2: s.area_ft2,
                                             pathN: s.path ? s.path.length : 0 })) };
  for (const storm of [true, false]) for (const method of ["d8", "dinf"]) {
    const job = { conduits: storm ? cds : null, captureFt: 3, method, stride,
                  labels: storm ? labels : undefined, streamThreshold_ft2: 5 * AC,
                  probes: storm ? barrels.concat(pathProbes) : barrels };
    const t1 = Date.now();
    const R = C.runJob("accum", Object.assign({ grid: g }, job)).result;
    const ms = Date.now() - t1;
    siteRuns.push({ name: res + "ft " + method + (storm ? " storm" : " bare"), res, storm, method, stride,
                    nBarrels: barrels.length, probes: job.probes, ms, result: ser(R) });
    console.log((res + "ft " + method + (storm ? " storm" : " bare")).padEnd(22), ms + " ms",
                "max", (R.maxAcc_ac).toFixed(2), "ac loops", R.loops, "flats", R.flats,
                "barrel", R.probes[0] ? (R.probes[0].acc_ac).toFixed(2) : "-");
  }
  siteRuns.push({ name: res + "ft drainage", res, drain, conduits: cds });
}

/* ---- Math.atan2 ---- */
const atan2 = [];
let s = 987654321;
const rnd = () => { s = (Math.imul(s, 1103515245) + 12345) | 0; return ((s >>> 0) / 4294967296); };
const special = [0, -0, 1, -1, 1e-300, -1e-300, 1e300, Infinity, -Infinity, 0.5, 2.4375, 0.4375, 1.1875];
for (const y of special) for (const x of special) atan2.push([y, x, Math.atan2(y, x)]);
for (let k = 0; k < 20000; k++) {
  const sc = Math.pow(10, Math.floor(rnd() * 8) - 4);
  const y = (rnd() * 2 - 1) * sc, x = (rnd() * 2 - 1) * Math.pow(10, Math.floor(rnd() * 8) - 4);
  atan2.push([y, x, Math.atan2(y, x)]);
}
const ser3 = a => a.map(t => t.map(v => (Number.isNaN(v) ? "nan" : Object.is(v, -0) ? "-0" :
  v === Infinity ? "inf" : v === -Infinity ? "-inf" : v)));

fs.writeFileSync(out, JSON.stringify({ limit: LIMIT, step: STEP, synth, site: siteRuns, atan2: ser3(atan2) },
                                     (k, v) => num(v)));
console.log("wrote " + out);
