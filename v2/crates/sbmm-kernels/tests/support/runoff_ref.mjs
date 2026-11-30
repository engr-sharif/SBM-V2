/* The JavaScript half of tests/runoff.rs's identity test.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so `runoff` —
   which has no WASM port anyway — and the `drainage`, `accum` and `overtop`
   kernels that build its inputs are the pure-JavaScript reference). The
   harness's own builders are cut out of test/kernels.mjs's text rather than
   restated: the storm network, the conduit list, the Clear Lake ring, the
   water rings, the cover raster decode, the rainfall table, runoffJobFor and
   the headless stage table. `interp`, `levelFor` and `routeOne` are cut out
   of js/runoff.js's own text; they read nothing but their arguments and the
   file's two constants `AC` and `WEIR_C`, which are cut out with them.

   What is run:

     * the synthetic cases of test/kernels.mjs's `runoff` section (§12.1-12.4)
       and a handful more that reach the kernel's corners (an HSG override, a
       class with no curve number for its letter, cover values outside the
       table, an accumulation raster, an unsorted rainfall curve, no curve at
       all, a storm with no depth, a catchment with no cells);
     * the real site exactly as §12.5 builds it — the drainage map at the
       harness's own decimation, the cover raster from data/cover.png and
       data/cover.json, the rainfall from data/rainfall.json — for three
       storms (the default 25-year 24-hour, a 100-year 1-hour and a 10-year
       6-hour under the Type I distribution), each with the D8 accumulation
       raster and without it; and the first-capture catchments §12.6 routes;
     * routeOne for the three ponds the way js/runoff.js routeAll builds its
       specs (stage tables from the `overtop` kernel, through the harness's
       stageForRing, the Herman table with the August-2026 survey), Green Pond
       also with Frog Pond's routed outflow added the way routeAll chains it,
       and routeOne on synthetic tables;
     * Math.exp, Math.log and Math.pow over a spread of arguments.

   The four rasters are written as raw little-endian files beside the JSON
   (labels.i32, first.i32 — Int32; cover.u8; accum.f32 — Float32), so both
   sides compute on the same bits; the Rust side also decodes data/cover.png
   itself and requires the result to equal cover.u8.

     node v2/crates/sbmm-kernels/tests/support/runoff_ref.mjs /path/to/runoff_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const { decodePNG } = await import(pathToFileURL(path.join(REPO, "test", "lib", "png.mjs")).href);
const out = path.resolve(process.argv[2] || path.join(process.cwd(), "runoff_ref.json"));
const OUTDIR = path.dirname(out), STEM = path.basename(out, ".json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;
const AC = 43560;

/* ---- the harness's own builders, cut out of test/kernels.mjs ---- */
const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cutK = (from, to) => {
  const a = K.indexOf(from), b = K.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has " + from);
  return K.slice(a, b);
};
/* coverRasterN caches its decode in HERE/.cache; that is pointed at the
   output's own directory so nothing is written into the repo */
const H = new Function("T", "fs", "path", "REPO", "HERE", "decodePNG", "C", "AC",
  cutK("function stormModel()", "/* js/water.js traceRun(), the window chain and all */") +
  cutK("function waterRing(name)", "/* js/water.js overtop(): one job") +
  cutK("function drainConduits(M, grid)", "/* js/water.js traceRun(), pinned to ONE grid") +
  cutK("function coverRasterN()", "/* §3(f), RECORDED") +
  "return { stormModel, waterRing, drainConduits, clearLakeRing, coverRasterN, rainTable, depthFor, idfFor," +
  " runoffJobFor, stageForRing };")(T, fs, path, REPO, OUTDIR, decodePNG, C, AC);

/* ---- interp / levelFor / routeOne, cut out of js/runoff.js ---- */
const RJ = fs.readFileSync(path.join(REPO, "js", "runoff.js"), "utf8");
const cutR = (from, to) => {
  const a = RJ.indexOf(from), b = RJ.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("js/runoff.js no longer has " + from);
  return RJ.slice(a, b);
};
const lineOf = k => { const a = RJ.indexOf(k); if (a < 0) throw new Error("js/runoff.js no longer has " + k); return RJ.slice(a, RJ.indexOf("\n", a)); };
const R = new Function(lineOf("const AC = ") + "\n" + lineOf("const WEIR_C = ") + "\n" +
  cutR("  function interp(stage, level, key)", "  /* Which named water body") +
  "return { interp, levelFor, routeOne, WEIR_C };")();

/* ---- serialisation ---- */
const num = v => (typeof v === "number" && !Number.isFinite(v) ? null : v);
function ser(Rs) { const o = Object.assign({}, Rs); delete o.ms; return o; }
const files = {};
function writeRaster(key, arr) {
  const name = STEM + "." + key;
  fs.writeFileSync(path.join(OUTDIR, name), Buffer.from(arr.buffer, arr.byteOffset, arr.byteLength));
  files[key] = name;
}
/* a job as JSON, its rasters named rather than inlined (`inline` writes the
   small synthetic rasters into the JSON) */
function jobJSON(job, names, inline) {
  const o = {};
  for (const k of Object.keys(job)) {
    if (k === "labels" || k === "cover" || k === "accum") {
      const r = job[k];
      if (!r || !r.data) { o[k] = null; continue; }
      o[k] = { w: r.w, h: r.h, cell: r.cell, x0: r.x0, y0: r.y0 };
      if (inline) o[k].data = Array.from(r.data, num); else o[k].file = names[k];
    } else o[k] = job[k];
  }
  return o;
}

/* ---- the synthetic cases (§12.1-12.4 and the corners) ---- */
const rain = H.rainTable();
const synth = [];
function runS(name, J) {
  const Rs = C.runJob("runoff", J).result;
  synth.push({ name, job: jobJSON(J, null, true), result: ser(Rs) });
  const c = Rs.catchments[0];
  console.log(name.padEnd(34), c ? `CN ${c.cn} Q ${c.Q_in} Tc ${c.tc_min} peak ${c.qPeak_cfs} dt ${c.hydro.dt_min}` : "-");
}
const NODATA = { id: 0, key: "nodata", cn: { C: null, D: null }, hsg: null, c: null, n_sheet: null, paved: 0 };
const fill = (A, n, v) => new A(n).fill(v);
for (const cn of [85, 70]) {
  const w = 40, h = 40, cell = 10;
  runS("12.1 CN " + cn, {
    labels: { data: fill(Int32Array, w * h, 7), w, h, cell, x0: 0, y0: 0 },
    cover: { data: fill(Uint8Array, w * h, 1), w, h, cell, x0: 0, y0: 0 },
    classes: [NODATA, { id: 1, key: "x", cn: { C: cn, D: cn }, hsg: "C", c: 0.5, n_sheet: 0.15, paved: 0 }],
    catchments: [{ label: 7, name: "synthetic", area_ft2: w * h * cell * cell, path: [] }],
    storm: { name: "P=4", P_in: 4.0, duration_h: 24, dt_min: 6, dist: rain.distributions.uniform },
    idf: [[1, 1], [24, 4]], P2_24_in: 3.3, defaultClass: 1 });
}
const twoClass = () => {
  const w = 100, h = 100, cell = 10;
  const cov = new Uint8Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) cov[j * w + i] = i < 30 ? 1 : 2;
  return { labels: { data: fill(Int32Array, w * h, 3), w, h, cell, x0: 0, y0: 0 },
           cover: { data: cov, w, h, cell, x0: 0, y0: 0 },
           classes: [NODATA, { id: 1, key: "a", cn: { C: 98, D: 98 }, hsg: "C", c: 0.95, n_sheet: 0.011, paved: 1 },
                     { id: 2, key: "b", cn: { C: 79, D: 84 }, hsg: "C", c: 0.35, n_sheet: 0.15, paved: 0 }],
           catchments: [{ label: 3, name: "two-class", area_ft2: w * h * cell * cell, path: [] }],
           storm: { name: "P=4", P_in: 4.0, duration_h: 24, dt_min: 6, dist: rain.distributions.uniform },
           idf: [[1, 1], [24, 4]], P2_24_in: 3.3, defaultClass: 2 };
};
runS("12.1b two classes", twoClass());
runS("12.1b override ring", Object.assign(twoClass(),
  { overrides: [{ ring: [[-100, -100], [3000, -100], [3000, 3000], [-100, 3000]], cls: 1 }] }));
const tcJob = area => {
  const w = 60, h = 20, cell = 10;
  const p = [];
  for (let k = 0; k <= 10; k++) p.push([k * 50, 0, 100 - 0.02 * k * 50]);
  return { labels: { data: fill(Int32Array, w * h, 5), w, h, cell, x0: 0, y0: 0 },
           cover: { data: fill(Uint8Array, w * h, 7), w, h, cell, x0: 0, y0: 0 },
           classes: [NODATA, { id: 7, key: "grass", cn: { C: 79, D: 84 }, hsg: "C", c: 0.35, n_sheet: 0.15, paved: 0 }],
           catchments: [{ label: 5, name: "500-ft path", area_ft2: area, path: p }],
           storm: { name: "P=4", P_in: 4.0, duration_h: 24, dt_min: 6, dist: rain.distributions.uniform },
           idf: [[1, 1], [24, 4]], P2_24_in: 3.3, defaultClass: 7,
           sheetMax_ft: 100, channelStart_ac: 5, minTc_min: 6 };
};
runS("12.2 500-ft path, 0.5 ac", tcJob(0.5 * AC));
runS("12.2 500-ft path, 200 ac", tcJob(200 * AC));
const uhJob = () => {
  const w = 50, h = 50, cell = 20;
  const p = [];
  for (let k = 0; k <= 20; k++) p.push([k * 200, 0, 200 - 0.03 * k * 200]);
  return { labels: { data: fill(Int32Array, w * h, 2), w, h, cell, x0: 0, y0: 0 },
           cover: { data: fill(Uint8Array, w * h, 7), w, h, cell, x0: 0, y0: 0 },
           classes: [NODATA, { id: 7, key: "grass", cn: { C: 80, D: 84 }, hsg: "C", c: 0.35, n_sheet: 0.15, paved: 0 }],
           catchments: [{ label: 2, name: "uh", area_ft2: 40 * AC, path: p }],
           storm: { name: "25-yr 24-h", P_in: 6.4, duration_h: 24, dt_min: 6, dist: rain.distributions.IA },
           idf: H.idfFor(rain, 25), P2_24_in: H.depthFor(rain, 2, 24), defaultClass: 7 };
};
runS("12.3 unit hydrograph", uhJob());
/* the corners */
{
  const w = 80, h = 60, cell = 10;
  const lab = new Int32Array(w * h), cov = new Uint8Array(w * h), acc = new Float32Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
    const k = j * w + i;
    lab[k] = i < 5 ? -1 : (i < 40 ? 11 : (j < 30 ? 12 : 99));          // 99: no catchment
    cov[k] = (i * 7 + j * 3) % 9;                                       // 0 and 8 are not classes
    acc[k] = (i % 13 === 0) ? 0 : (i * cell) * (j + 1) * 37.5;
  }
  const classes = [NODATA,
    { id: 1, key: "pave", cn: { C: 98, D: 98 }, hsg: "C", c: 0.95, n_sheet: 0.011, paved: 1 },
    { id: 2, key: "grass", cn: { C: 79, D: 84 }, hsg: "C", c: 0.35, n_sheet: 0.15, paved: 0 },
    { id: 3, key: "waste", cn: { C: 86, D: 91 }, hsg: "D", c: 0.5, n_sheet: 0.05, paved: 0 },
    { id: 4, key: "woods", cn: { C: 70, D: 77 }, hsg: null, c: null, n_sheet: 0.4, paved: 0 },
    { id: 5, key: "oddhsg", cn: { C: 75, D: 80 }, hsg: "B", c: 0.2, n_sheet: null, paved: 0 },
    { id: 7, key: "nocn", cn: null, hsg: "C", c: 0.3, paved: 0 }];
  const mkPath = (x0, y0, n, step, dz) => {
    const p = [];
    for (let k = 0; k <= n; k++) p.push([x0 + k * step, y0 + (k % 3) * 7.5, 500 - k * step * dz]);
    p.splice(4, 0, p[3].slice());                                      // a zero-length step
    return p;
  };
  const base = {
    labels: { data: lab, w, h, cell, x0: 1000, y0: 2000 },
    cover: { data: cov, w, h, cell, x0: 1000, y0: 2000 },
    accum: { data: acc, w, h, cell, x0: 1000, y0: 2000 },
    classes, hsgOf: { "2": "D", "3": "" },
    overrides: [{ ring: [[1100, 2050], [1250, 2050], [1250, 2300], [1100, 2300]], cls: 3 },
                { ring: [[1500, 2000], [1600, 2000], [1600, 2600]], cls: 1 }],
    catchments: [
      { label: 11, name: "west", kind: "lake", area_ft2: 12.5 * AC, path: mkPath(1060, 2010, 30, 11.3, 0.021) },
      { label: 12, name: "", area_ft2: null, path: mkPath(1420, 2030, 22, 13.9, 0.0002) },
      { label: 44, name: "nothing", kind: "", area_ft2: 3 * AC, path: [[1000, 2000, 10]] }],
    storm: { name: "corner storm", P_in: 3.7, duration_h: 12, dt_min: 5, distName: "I", dist: rain.distributions.I },
    idf: [[24, 6.4], [1, 1.05], [6, 3.1]], P2_24_in: 3.3, defaultClass: 2,
    sheetMax_ft: 150, channelStart_ac: 0.4, channelN: 0.05, channelR_ft: 1.7, minTc_min: 3, rationalMaxAc: 10 };
  runS("corners: accumulation", base);
  runS("corners: proxy, no cover", Object.assign({}, base, { accum: null, cover: null, hsgOf: null }));
  runS("corners: no curve, no depth", Object.assign({}, base,
    { idf: [], storm: { name: "", P_in: 0, duration_h: 1, dist: { t_h: [0], f: [0] } }, defaultClass: null }));
  runS("corners: one-point curve", Object.assign({}, base,
    { idf: [[2, 1.7]], uhShape: 4.2, storm: { P_in: 2.2, duration_h: 0.75, dt_min: 0.1 } }));
}

/* ---- the site, §12.5 / §12.6 ---- */
const site = T.loadDem("dem_site");
const M = H.stormModel();
const LR = H.clearLakeRing();
const g2 = T.gridSpec(site, null, 0);
const cds = H.drainConduits(M, g2);
let t0 = Date.now();
const D = C.runJob("drainage", { grid: T.gridSpec(site, null, 0), conduits: cds, captureFt: 3, lakeRing: LR,
                                 stride: 4, maxPolys: 60 }).result;
console.log(`drainage: ${D.sinks.length} outlets, ${D.ponds.length} ponds, ${D.w}x${D.h} at ${D.dCell} ft (${Date.now() - t0} ms)`);
const lift = p => {
  const o = [];
  for (const q of (p || [])) { const z = T.elev(q[0], q[1]); if (!Number.isNaN(z)) o.push([q[0], q[1], z]); }
  return o;
};
const cats = D.sinks.map(s => ({ label: s.label, kind: s.kind, name: s.id, area_ft2: s.area_ft2, path: lift(s.path) }));
const labels = { data: D.labels, w: D.w, h: D.h, cell: D.dCell, x0: D.x0, y0: D.y0 };
t0 = Date.now();
const AC8 = C.runJob("accum", { grid: T.gridSpec(site, null, 0), conduits: cds, captureFt: 3, method: "d8",
                                stride: 4, streamThreshold_ft2: 5 * AC }).result;
console.log(`accum: ${(AC8.maxAcc_ac).toFixed(1)} ac at the largest cell (${Date.now() - t0} ms)`);
const accR = { data: AC8.acc, w: AC8.w, h: AC8.h, cell: AC8.dCell, x0: AC8.x0, y0: AC8.y0 };
const { cover } = H.coverRasterN();
writeRaster("labels.i32", D.labels);
writeRaster("first.i32", D.first);
writeRaster("cover.u8", cover.data);
writeRaster("accum.f32", AC8.acc);
const names = { labels: files["labels.i32"], cover: files["cover.u8"], accum: files["accum.f32"] };

const site_runs = [];
const STORMS = [{ ari: 25, hours: 24, dist: "IA" }, { ari: 100, hours: 1, dist: "IA" }, { ari: 10, hours: 6, dist: "I" }];
for (const s of STORMS) for (const withAcc of [true, false]) {
  const J = H.runoffJobFor(labels, cats, Object.assign({}, s, { accum: withAcc ? accR : null }));
  t0 = Date.now();
  const Rs = C.runJob("runoff", J).result;
  const ms = Date.now() - t0;
  const name = `${s.ari}-yr ${s.hours}-h ${s.dist}` + (withAcc ? " accum" : " proxy");
  site_runs.push({ name, ms, job: jobJSON(J, names, false), result: ser(Rs),
                   ids: D.sinks.map(q => ({ label: q.label, id: q.id })) });
  console.log(name.padEnd(26), `${ms} ms, ${Rs.catchments.length} catchments, P ${Rs.storm.P_in}, site ${Rs.totals.area_ac.toFixed(2)} ac`,
              `CN ${Rs.totals.cn}, ${Rs.totals.volume_acft.toFixed(2)} ac-ft, peak ${Rs.totals.qPeak_cfs} cfs, dt ${Rs.storm.dt_min}`);
}
/* §12.6: the first-capture catchments, with the harness's one-point paths */
const firstCats = D.ponds.filter(p => p.contributing_area_ft2 > 0).map(p => ({
  label: p.label, kind: "pond", name: p.via || ("pond " + p.label), area_ft2: p.contributing_area_ft2,
  path: [[p.entry[0], p.entry[1], T.elev(p.entry[0], p.entry[1])]] }));
const first = { data: D.first, w: D.w, h: D.h, cell: D.dCell, x0: D.x0, y0: D.y0 };
{
  const J = H.runoffJobFor(first, firstCats, { ari: 25, hours: 24, accum: accR });
  t0 = Date.now();
  const RF = C.runJob("runoff", J).result;
  const ms = Date.now() - t0;
  site_runs.push({ name: "first capture 25-yr 24-h", ms, first: true,
                   job: jobJSON(J, Object.assign({}, names, { labels: files["first.i32"] }), false), result: ser(RF) });
  console.log("first capture".padEnd(26), `${ms} ms, ${RF.catchments.length} catchments`);
  var RFirst = RF;
}

/* ---- routeOne: the three ponds, the way routeAll builds the spec ---- */
const routes = [];
function routeCase(name, spec, extra) {
  const t1 = process.hrtime.bigint();
  const rr = R.routeOne(spec);
  const ms = Number(process.hrtime.bigint() - t1) / 1e6;
  routes.push(Object.assign({ name, spec, ms, result: rr }, extra || {}));
  console.log(("route " + name).padEnd(34), `peak ${rr.peakLevel} ft, out ${rr.peakOut_cfs} cfs, ${rr.overtops ? "overtops" : rr.throughConduit ? "through conduit" : "contained"}, balance ${rr.balance_pct} %`);
  return rr;
}
const PONDS = [
  ["Herman Impoundment", "herman_pipe_s", { z0Override: 1336.45, levels: [1341.55, 1343.54] }],
  ["Frog Pond", "pond_culvert", {}],
  ["Green Pond", "green_outlet", {}]
];
const pondRuns = {};
for (const [nm, via, opt] of PONDS) {
  const S = H.stageForRing(M, H.waterRing(nm), nm, opt);
  const p = D.ponds.find(q => q.via === via);
  const c = p ? RFirst.catchments.find(q => q.label === p.label) : null;
  if (!c) throw new Error("no inflow for " + nm);
  const cl = S.conduitSpill ? (S.conduitSpill.stageLevel != null ? S.conduitSpill.stageLevel : S.conduitSpill.level) : null;
  const cluster = (S.clusters && S.clusters.length) ? S.clusters[0] : null;
  const spec = { name: nm, stage: S.stage, rimLevel: S.primary.level,
                 weirLen: cluster ? Math.max(S.cell, cluster.cells * S.cell) : S.cell,
                 conduitLevel: cl, conduitId: S.conduitSpill ? S.conduitSpill.id : null,
                 inflow: c.hydro.q.slice(), dtMin: c.hydro.dt_min };
  pondRuns[via] = { spec, pond: p, rr: routeCase(nm, spec, { via, firstLabel: c.label }) };
}
/* routeAll's chain: a pond whose conduit discharges inside another routed
   pond hands that pond its routed outflow, reconstructed from the stage
   series exactly as routeAll writes it */
for (const via of Object.keys(pondRuns)) {
  const cd = M.NET.conduits.find(q => q.id === via);
  const to = cd ? M.byId[cd.to] : null;
  if (!to) continue;
  for (const via2 of Object.keys(pondRuns)) {
    if (via2 === via) continue;
    const rings = pondRuns[via2].pond.rings || [];
    if (!rings.some(r => pip(to.x, to.y, r))) continue;
    const up = pondRuns[via], rr = up.rr, base = up.spec.inflow;
    const series = [];
    let O = 0;
    for (let i = 0; i < rr.series.length; i++) {
      const lv = rr.series[i];
      O = (rr.rimLevel != null && lv > rr.rimLevel)
        ? R.WEIR_C * Math.max(1, rr.weirLen) * Math.pow(lv - rr.rimLevel, 1.5) : 0;
      if (rr.conduitLevel != null && lv >= rr.conduitLevel) O += base[i + 1] || 0;
      series.push(O);
    }
    const dn = pondRuns[via2].spec;
    const inflow = dn.inflow.slice();
    for (let i = 0; i < inflow.length; i++) inflow[i] += (series[i] || 0);
    routeCase(dn.name + " + " + up.spec.name + " routed", Object.assign({}, dn, { inflow }), { chained: [via, via2] });
    break;
  }
}
function pip(x, y, p) {
  let inn = false;
  for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
    const xi = p[i][0], yi = p[i][1], xj = p[j][0], yj = p[j][1];
    if (((yi > y) !== (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi)) inn = !inn;
  }
  return inn;
}
/* §12.4 and the corners of routeOne */
{
  const A0 = 10000, stage = [];
  for (let k = 0; k <= 480; k++) stage.push({ level: k * 0.25, area_ft2: A0, storage_ft3: k * 0.25 * A0 });
  const inflow = [];
  for (let i = 0; i <= 240; i++) inflow.push(i < 60 ? i * 0.5 : Math.max(0, 30 - (i - 60) * 0.25));
  const sp = o => Object.assign({ name: "prism", stage, rimLevel: 999, weirLen: 20, conduitLevel: null, conduitId: null,
                                  inflow, dtMin: 6 }, o);
  routeCase("12.4 dry", sp({}));
  routeCase("12.4 wet", sp({ rimLevel: 4 }));
  routeCase("12.4 conduit", sp({ conduitLevel: 2, conduitId: "pipe" }));
  routeCase("no rim, conduit, weir 0.3", sp({ rimLevel: null, conduitLevel: 3.3, conduitId: "c", weirLen: 0.3 }));
  const small = [{ level: 1300, area_ft2: 400, storage_ft3: 0 }, { level: 1301, area_ft2: 900, storage_ft3: 650 },
                 { level: 1301, area_ft2: 950, storage_ft3: 650 }, { level: 1302.5, area_ft2: 2000, storage_ft3: 2800 }];
  const big = inflow.map(v => v * 3.7);
  routeCase("above the table", sp({ stage: small, rimLevel: 1302.2, weirLen: 0.5, inflow: big, dtMin: 2.5 }));
  routeCase("one inflow value", sp({ inflow: [5] }));
  routeCase("no inflow", sp({ inflow: [] }));
}

/* ---- Math.exp, Math.log, Math.pow ---- */
const trans = [];
{
  let s = 20261130;
  const rnd = () => { s = (Math.imul(s, 1103515245) + 12345) | 0; return (s >>> 0) / 4294967296; };
  for (let k = 0; k < 60000; k++) {
    const x = rnd() * Math.pow(10, Math.floor(rnd() * 14) - 7) * 10;
    trans.push(["log", x, null, Math.log(x)]);
    const e = (rnd() * 2 - 1) * Math.pow(10, Math.floor(rnd() * 5) - 2) * 7;
    trans.push(["exp", e, null, Math.exp(e)]);
    const ys = [0.8, 0.5, 0.4, 2 / 3, 1.5, 3.6969, rnd() * 6 - 3];
    const y = ys[k % ys.length];
    trans.push(["pow", x, y, Math.pow(x, y)]);
  }
  for (let k = 0; k < 40000; k++) {          // the unit hydrograph's own arguments
    const u = rnd() * 6;
    trans.push(["pow", u, 3.6969, Math.pow(u, 3.6969)]);
    trans.push(["exp", 3.6969 * (1 - u), null, Math.exp(3.6969 * (1 - u))]);
  }
  for (const x of [0, 1, 2, Math.E, 0.5, 1e-310, 1e300, 709.7, -745.2, 1e-9, 24, 6, 1 / 60])
    trans.push(["log", x, null, Math.log(x)], ["exp", x, null, Math.exp(x)], ["pow", x, 1.5, Math.pow(x, 1.5)]);
}

const sp = v => (v == null ? null : Number.isNaN(v) ? "nan" : Object.is(v, -0) ? "-0" :
  v === Infinity ? "inf" : v === -Infinity ? "-inf" : v);
fs.writeFileSync(out, JSON.stringify({ files, synth, site: site_runs, routes, trans: trans.map(t => t.map(sp)),
                                       recorded: { first_ids: D.ponds.map(p => ({ label: p.label, via: p.via || null })) } },
                                     (k, v) => num(v)));
console.log("wrote " + out + " (" + (fs.statSync(out).size / 1e6).toFixed(1) + " MB)");
