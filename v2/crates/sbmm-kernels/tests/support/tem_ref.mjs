/* The JavaScript half of the TEM identity test (tests/tem.rs, ignored unless
   SBMM_JS_REF_TEM names this script's output).

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, and none of the
   four TEM kernels has a WASM port anyway, so every run is the
   pure-JavaScript reference). The harness's own builders are cut out of
   test/kernels.mjs's text rather than restated: temAppJob (js/geophys.js
   jobFor), tiSynth (its synthetic models), tiRing (an EA water ring) and its
   pointInPoly; the viewer's own data is read out of the delivered HTML the
   way temViewer reads it.

   What is run:

     * `tem` at the app's own job (20-ft cell, 60-ft blanking, the viewer's
       metric variogram defaults x 3937/1200, the shared variogram fitted to
       the pooled experimental first) for every method — kriging with the
       shared variogram and per layer, IDW, nearest neighbour, minimum
       curvature — and the same at a 40-ft cell, with the exponential and the
       Gaussian variogram besides; and on the viewer's own data in its own
       metres and defaults (the shared variogram NOT fitted: its fixed
       defaults, every method);
     * `temmap` over the 20-ft kriged model: intervals by depth and by
       elevation (with and without a minimum cover), the top of the conductor
       and of the resistor with the blend on and off, the support; and the
       synthetic models of §18.1-18.4;
     * `temwaste` and `temseep` as js/teminterp.js builds them (§17.4), with
       their main switches the other way (the map from the TEM and from the
       borings alone; an explicit threshold and no route), and the synthetic
       cases of §17.1-17.3;
     * Math.log10, Math.pow(10, x), Math.exp and Math.hypot over the arguments
       the kernels actually hand them and a wider spread.

   The 20-ft kriged model the downstream kernels read is written as raw
   little-endian files beside the JSON (log.f32, surf.f32, mask.u8), so they
   are compared on the same bits whatever the `tem` comparison says.
   Rasters longer than LIMIT values are written as two 32-bit hashes of their
   bytes plus every STEP-th value.

     node v2/crates/sbmm-kernels/tests/support/tem_ref.mjs /path/to/tem_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const out = path.resolve(process.argv[2] || path.join(process.cwd(), "tem_ref.json"));
const OUTDIR = path.dirname(out), STEM = path.basename(out, ".json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* ---- the harness's own builders, cut out of test/kernels.mjs ---- */
const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cut = (from, to) => {
  const a = K.indexOf(from), b = K.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has " + from);
  return K.slice(a, b);
};
const H = new Function(
  cut("function pointInPoly(x, y, p)", "\n}\n") + "\n}\n" +
  "const TEM_FT = 3937 / 1200;\n" +
  cut("function temAppJob(R, opts)", "let temRan") +
  cut("function tiRing(gis, name)", "/* an independent ordinary-kriging") +
  "return { pointInPoly, temAppJob, tiRing, tiSynth, TEM_FT };")();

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
function ser(v) {
  if (ArrayBuffer.isView(v)) return raster(v);
  if (Array.isArray(v)) return v.map(ser);
  if (v && typeof v === "object") {
    const o = {};
    for (const k of Object.keys(v)) if (k !== "ms") o[k] = ser(v[k]);
    return o;
  }
  return v;
}
const files = {};
function writeRaw(key, arr) {
  const name = STEM + "." + key;
  fs.writeFileSync(path.join(OUTDIR, name), Buffer.from(arr.buffer, arr.byteOffset, arr.byteLength));
  files[key] = name;
}
/* a synthetic job, whole (its rasters as plain arrays) */
function jobJSON(job) {
  const o = {};
  for (const k of Object.keys(job)) o[k] = ArrayBuffer.isView(job[k]) ? Array.from(job[k], num) : job[k];
  return o;
}
function timed(f) { const t = process.hrtime.bigint(); const r = f(); return [r, Number(process.hrtime.bigint() - t) / 1e6]; }

/* ---- the data ---- */
const Rp = JSON.parse(fs.readFileSync(path.join(REPO, "data", "tem2026.json"), "utf8"));
const html = fs.readFileSync(path.join(REPO, "data", "source", "geophysics_tem2go_2026", "SBMM_TEM2Go-visualization_v1.html"), "utf8");
const D = JSON.parse(html.match(/const D = (\{.*?\});<\/script>/s)[1]);
const gis = JSON.parse(fs.readFileSync(path.join(REPO, "data", "design_gis.json"), "utf8"));
const logs = JSON.parse(fs.readFileSync(path.join(REPO, "data", "borings_logs.json"), "utf8"));
const survey = JSON.parse(fs.readFileSync(path.join(REPO, "data", "datasets", "ds_survey_2026.json"), "utf8"));
const wl = survey.points.find(p => p.id === "Water Level").a.elevation;

/* ---- tem ---- */
const tem = [];
function runTem(name, src, job) {
  const [o, ms] = timed(() => C.runJob("tem", job));
  const { x, y, z, r, ...rest } = job;
  tem.push({ name, src, ms, job: rest, result: ser(o.result) });
  console.log(name.padEnd(36), `${ms.toFixed(0)} ms, ${o.result.nx} x ${o.result.ny}, ${o.result.nodes} nodes, vg ${o.result.vg.range.toFixed(2)} / ${o.result.vg.nug} / ${o.result.vg.sill}`);
  return o.result;
}
let app = null;
for (const [m, per] of [["krig", false], ["krig", true], ["idw", false], ["nn", false], ["mc", false]]) {
  const J = H.temAppJob(Rp, { method: m });
  J.vg.per = per;
  const R = runTem(`app 20 ft ${m}${per ? " per layer" : ""}`, "app", J);
  if (m === "krig" && !per) app = R;
}
for (const [m, per, type] of [["krig", false, "sph"], ["krig", true, "sph"], ["krig", false, "exp"], ["krig", false, "gau"],
                              ["idw", false, "sph"], ["nn", false, "sph"], ["mc", false, "sph"]]) {
  const J = H.temAppJob(Rp, { method: m, cell: 40 });
  J.vg.per = per; J.vg.type = type;
  runTem(`app 40 ft ${m}${per ? " per layer" : ""} ${type}`, "app", J);
}
{
  /* the viewer's own data, units and defaults; its shared variogram fixed */
  const job0 = { x: D.e, y: D.n, z: D.z, r: D.r, nl: D.top.length, cell: 6, blank: 18,
                 vg: { type: "sph", range: 80, nug: 0.1, sill: 1, k: 16, per: false },
                 mc: { t: 0.35, it: 300 }, idw: { p: 2, k: 12 } };
  for (const m of ["krig", "idw", "nn", "mc"]) runTem(`viewer ${m}`, "viewer", { ...job0, method: m });
  runTem("viewer nn, fitted", "viewer", { ...job0, method: "nn", vg: { ...job0.vg, fit: true } });
  runTem("viewer krig, 20 neighbours, nugget 0", "viewer", { ...job0, method: "krig", vg: { ...job0.vg, k: 20, nug: 0 } });
  runTem("viewer idw p 3 k 5", "viewer", { ...job0, method: "idw", idw: { p: 3, k: 5 } });
  runTem("viewer constant", "viewer-constant", { ...job0, r: D.r.map(() => 37.5), method: "krig" });
}

/* the 20-ft kriged model the downstream kernels read */
writeRaw("log.f32", app.log);
writeRaw("surf.f32", app.surf);
writeRaw("mask.u8", app.mask);
const grid = { nx: app.nx, ny: app.ny, dx: app.dx, x0: app.x0, y0: app.y0, nl: Rp.nl, mask: app.mask, log: app.log,
               surf: app.surf, top_ft: Rp.top_ft, bot_ft: Rp.bot_ft };
const gridHead = { nx: app.nx, ny: app.ny, dx: app.dx, x0: app.x0, y0: app.y0, nl: Rp.nl };

/* ---- temmap ---- */
const temmap = [];
function runMap(name, extra) {
  const [o, ms] = timed(() => C.runJob("temmap", Object.assign({}, grid, extra)));
  const jx = Object.assign({}, extra); delete jx.x; delete jx.y;
  temmap.push({ name, ms, job: jx, soundings: !!extra.x, result: ser(o.result) });
  console.log(("temmap " + name).padEnd(44), `${ms.toFixed(0)} ms`);
}
runMap("interval 0-30 ft", { what: "interval", datum: "depth", a: 0, b: 30, minCover: 0.5 });
runMap("interval 7.3-41 ft, no minimum", { what: "interval", datum: "depth", a: 7.3, b: 41, minCover: 0 });
runMap("interval 0-200 ft, default cover", { what: "interval", datum: "depth", a: 0, b: 200 });
runMap("interval elev band", { what: "interval", datum: "elev", a: wl, b: wl - 100, minCover: 0 });
runMap("interval elev 1300-1250", { what: "interval", datum: "elev", a: 1300, b: 1250 });
runMap("top below 10, blend", { what: "top", thr: 10, dir: "below", from: 0, blend: true });
runMap("top below 10, layers", { what: "top", thr: 10, dir: "below", from: 0, blend: false });
runMap("top above 20 from 5, blend", { what: "top", thr: 20, dir: "above", from: 5, blend: true });
runMap("top above 20 from 5, layers", { what: "top", thr: 20, dir: "above", from: 5, blend: false });
runMap("top below 6 from 37.4, blend", { what: "top", thr: 6, dir: "below", from: 37.4, blend: true });
runMap("support", { what: "support", x: Rp.x, y: Rp.y });

/* §18.1-18.4's synthetic models, whole */
const synthMap = [];
{
  let seed = 20260511;
  const rnd = () => (seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296;
  const runS = (name, job, extra) => {
    const o = C.runJob("temmap", Object.assign({}, job, extra)).result;
    synthMap.push({ name, job: jobJSON(Object.assign({}, job, extra)), result: ser(o) });
  };
  const j1 = H.tiSynth(12, 10, 10, 8, null, (ix, iy, l) => l < 4 ? 2 : 1);
  runS("18.1 two materials", j1, { what: "interval", datum: "depth", a: 10, b: 30 });
  runS("18.1 one material", j1, { what: "interval", datum: "depth", a: 0, b: 20 });
  const rj = H.tiSynth(20, 16, 10, 10, null, () => 0.3 + 2.2 * rnd());
  runS("18.1 random", rj, { what: "interval", datum: "depth", a: 7, b: 41 });
  const j2 = H.tiSynth(30, 6, 10, 8, null, () => 0.3 + 2.2 * rnd());
  const N2 = j2.nx * j2.ny, surf = new Float32Array(N2);
  for (let id = 0; id < N2; id++) surf[id] = 500 + (id % j2.nx);
  runS("18.2 elevation band", j2, { what: "interval", datum: "elev", a: 485, b: 465, surf, minCover: 0.5 });
  runS("18.2 no minimum", j2, { what: "interval", datum: "elev", a: 485, b: 465, surf, minCover: 0 });
  const j3 = H.tiSynth(24, 5, 10, 8, (ix) => 6 + ix * 1.25);
  runS("18.3 layered", j3, { what: "top", thr: 30, dir: "below", from: 0, blend: false });
  runS("18.3 blended", j3, { what: "top", thr: 30, dir: "below", from: 0, blend: true });
  const sw = H.tiSynth(6, 4, 10, 8, null, (ix, iy, l) => l === 2 || l === 3 ? 1 : 2);
  runS("18.3 sandwich", sw, { what: "top", thr: 30, dir: "below", blend: false });
  runS("18.3 from inside", sw, { what: "top", thr: 30, dir: "below", from: 12, blend: false });
  runS("18.3 resistor", sw, { what: "top", thr: 30, dir: "above", blend: false });
  runS("18.3 resistor from 12", sw, { what: "top", thr: 30, dir: "above", from: 12, blend: false });
  runS("18.3 never", sw, { what: "top", thr: 5, dir: "below", blend: true });
  runS("18.3 blended sandwich", sw, { what: "top", thr: 30, dir: "below", blend: true });
  runS("18.3 resistor blended from 12", sw, { what: "top", thr: 30, dir: "above", from: 12, blend: true });
  runS("18.3 elevation", sw, { what: "top", thr: 30, dir: "below", blend: false, surf: new Float32Array(24).fill(800) });
  const cutJ = Object.assign({}, sw, { log: Float32Array.from(sw.log) });
  cutJ.log[3 * 24 + 5] = NaN;
  runS("18.3 record cut", cutJ, { what: "top", thr: 30, dir: "below", blend: false });
  runS("18.3 record cut, blended", cutJ, { what: "top", thr: 30, dir: "below", blend: true });
  const rj2 = H.tiSynth(20, 16, 10, 10, null, () => 0.3 + 2.2 * rnd());
  runS("18.3 random 10", rj2, { what: "top", thr: 10, dir: "below", blend: true });
  runS("18.3 random 20", rj2, { what: "top", thr: 20, dir: "below", blend: true });
  const j4 = H.tiSynth(9, 7, 10, 2, null, () => 1);
  j4.mask[0] = 0;
  runS("18.4 support", j4, { what: "support", x: [1020, 1060, 1020, 1023], y: [2010, 2010, 2050, 2010] });
}

/* ---- temwaste / temseep, the site (§17.4) ---- */
const R = app;
const water = gis.features.filter(f => (f.properties || {}).layer === "water" && f.geometry && f.geometry.type === "Polygon")
  .map(f => f.geometry.coordinates[0]);
const dry = new Uint8Array(R.mask);
for (let iy = 0; iy < R.ny; iy++) for (let ix = 0; ix < R.nx; ix++) {
  const id = iy * R.nx + ix;
  if (dry[id] && water.some(r => H.pointInPoly(R.x0 + ix * R.dx, R.y0 + iy * R.dx, r))) dry[id] = 0;
}
const pad = 400, x1 = R.x0 + (R.nx - 1) * R.dx, y1 = R.y0 + (R.ny - 1) * R.dx;
const holes = logs.holes.filter(h => h.contacts && h.contacts.native_contact != null && Number.isFinite(h.x)
  && h.x >= R.x0 - pad && h.x <= x1 + pad && h.y >= R.y0 - pad && h.y <= y1 + pad)
  .map(h => ({ id: h.id, x: h.x, y: h.y, d: +h.contacts.native_contact }));
writeRaw("dry.u8", dry);
const temwaste = [];
function runW(name, extra, j) {
  const job = Object.assign({}, j || Object.assign({}, grid, { mask: dry }), extra);
  const [o, ms] = timed(() => C.runJob("temwaste", job));
  const jx = Object.assign({}, extra);
  temwaste.push({ name, ms, job: jx, result: ser(o.result) });
  const W = o.result;
  console.log(("temwaste " + name).padEnd(44), `${ms.toFixed(0)} ms, ${W.method}, borings ${W.cv.borings && W.cv.borings.rmse.toFixed(2)} tem ${W.cv.tem && W.cv.tem.rmse.toFixed(2)} mean ${W.cv.mean.rmse.toFixed(2)}`);
}
runW("app (auto)", { holes, method: "auto", breakFt: 60, targets: 5, spacing: 200 });
runW("tem", { holes, method: "tem", breakFt: 60, targets: 5, spacing: 200 });
runW("borings, no targets", { holes, method: "borings", breakFt: 60, targets: 0, spacing: 200 });
runW("auto, gain 0.01, break 40, two ranges", { holes, method: "auto", breakFt: 40, targets: 3, spacing: 350, gain: 0.01,
                                                ranges: [200, 900], nugs: [0, 0.4] });
const HR = H.tiRing(gis, "Herman Impoundment"), LR = H.tiRing(gis, "Clear Lake"), N = R.nx * R.ny;
const srcM = new Uint8Array(N), dstM = new Uint8Array(N);
for (let iy = 0; iy < R.ny; iy++) for (let ix = 0; ix < R.nx; ix++) {
  const id = iy * R.nx + ix, x = R.x0 + ix * R.dx, y = R.y0 + iy * R.dx;
  if (!R.mask[id]) continue;
  if (H.pointInPoly(x, y, HR)) srcM[id] = 1;
  if (H.pointInPoly(x, y, LR)) dstM[id] = 1;
}
writeRaw("src.u8", srcM);
writeRaw("dst.u8", dstM);
const temseep = [];
function runSp(name, extra, masks) {
  const job = Object.assign({}, grid, extra, masks ? { src: srcM, dst: dstM } : {});
  const [o, ms] = timed(() => C.runJob("temseep", job));
  temseep.push({ name, ms, job: extra, masks: !!masks, result: ser(o.result) });
  const S = o.result;
  console.log(("temseep " + name).padEnd(44), `${ms.toFixed(0)} ms, thr ${S.thr.toFixed(3)}, ${S.route ? "bottleneck " + S.route.bottleneck.toFixed(3) + ", " + S.route.length_ft.toFixed(1) + " ft" : "no route"}, ${S.linkedZones} zones`);
  return S;
}
const S0 = runSp("app band", { zTop: wl, zBot: wl - 100, thr: 0, thrPct: 0.1 }, true);
runSp("thr 8", { zTop: wl, zBot: wl - 100, thr: 8, thrPct: 0.1 }, true);
runSp("just over the bottleneck", { zTop: wl, zBot: wl - 100, thr: S0.route.bottleneck * 1.0001 }, true);
runSp("no route, pct 0.25", { zTop: wl - 20, zBot: wl - 60, thr: 0, thrPct: 0.25 }, false);

/* §17.1-17.3's synthetic cases, whole */
const synthW = [], synthS = [];
{
  const job = H.tiSynth(30, 24, 10, 16, (ix) => 12 + ix * 1.5);
  const hs = [];
  for (const [ix, iy] of [[2, 3], [7, 18], [12, 6], [16, 20], [21, 10], [26, 4], [27, 19], [4, 12], [14, 13], [23, 15]])
    hs.push({ id: "H" + ix + "_" + iy, x: job.x0 + ix * job.dx, y: job.y0 + iy * job.dx, d: 0 });
  const first = C.runJob("temwaste", Object.assign({}, job, { holes: hs, method: "tem", targets: 0 })).result;
  synthW.push({ name: "17.1 first pass", job: jobJSON(Object.assign({}, job, { holes: hs.map(h => ({ ...h })), method: "tem", targets: 0 })), result: ser(first) });
  for (let i = 0; i < hs.length; i++) hs[i].d = 3 + 0.5 * first.holes[i].s;
  const W = C.runJob("temwaste", Object.assign({}, job, { holes: hs, method: "auto", targets: 3 })).result;
  synthW.push({ name: "17.1 auto", job: jobJSON(Object.assign({}, job, { holes: hs, method: "auto", targets: 3 })), result: ser(W) });
  const j2 = H.tiSynth(26, 26, 10, 12, (ix, iy) => 20 + 5 * Math.sin(ix / 4) + iy * 0.3);
  const pts = [[1, 2], [5, 20], [9, 9], [13, 3], [17, 22], [21, 12], [24, 5], [3, 14], [12, 16], [19, 7], [8, 24]];
  const depths = [4, 18, 9, 22, 12, 7, 15, 25, 3, 11, 16];
  const h2 = pts.map(([ix, iy], i) => ({ id: "B" + i, x: j2.x0 + ix * j2.dx, y: j2.y0 + iy * j2.dx, d: depths[i] }));
  h2.push({ id: "out", x: j2.x0 - 300, y: j2.y0 + 40, d: 9 }, { id: "nod", x: j2.x0 + 30, y: j2.y0 + 30, d: NaN });
  for (const method of ["borings", "auto", "tem"]) {
    const jj = Object.assign({}, j2, { holes: h2, method, targets: 2 });
    synthW.push({ name: "17.2 " + method, job: jobJSON(jj), result: ser(C.runJob("temwaste", jj).result) });
  }
  const uni = H.tiSynth(20, 12, 10, 40, () => 0, () => 1);
  const NU = uni.nx * uni.ny, surf = new Float32Array(NU).fill(500), src = new Uint8Array(NU), dst = new Uint8Array(NU);
  for (let iy = 0; iy < uni.ny; iy++) { src[iy * uni.nx] = 1; dst[iy * uni.nx + uni.nx - 1] = 1; }
  const runS = (name, jj) => synthS.push({ name, job: jobJSON(jj), result: ser(C.runJob("temseep", jj).result) });
  runS("17.3 uniform", Object.assign({}, uni, { surf, zTop: 480, zBot: 400, src, dst }));
  const ch = H.tiSynth(20, 12, 10, 40, () => 0, (ix, iy) => iy === 6 ? (ix === 9 ? Math.log10(5) : Math.log10(2)) : Math.log10(20));
  for (const thr of [3, 6, 0]) runS("17.3 channel thr " + thr, Object.assign({}, ch, { surf, zTop: 480, zBot: 400, src, dst, thr }));
}

/* ---- Math.log10, Math.pow(10, x), Math.exp, Math.hypot ---- */
const trans = [];
{
  let s = 20261130;
  const rnd = () => { s = (Math.imul(s, 1103515245) + 12345) | 0; return (s >>> 0) / 4294967296; };
  for (const v of Rp.r) trans.push(["log10", Math.max(v, 1e-3), null, Math.log10(Math.max(v, 1e-3))]);
  for (let k = 0; k < 60000; k++) {
    const x = rnd() * Math.pow(10, Math.floor(rnd() * 16) - 8) * 10;
    trans.push(["log10", x, null, Math.log10(x)]);
    const v = rnd() * 4 - 0.5;
    trans.push(["pow10", 10, v, Math.pow(10, v)]);
    const e = -(rnd() * 3) * Math.pow(10, Math.floor(rnd() * 4) - 2);
    trans.push(["exp", e, null, Math.exp(e)]);
    const a = (rnd() - 0.5) * Math.pow(10, Math.floor(rnd() * 6)), b = (rnd() - 0.5) * Math.pow(10, Math.floor(rnd() * 6));
    trans.push(["hypot", a, b, Math.hypot(a, b)]);
  }
  for (let i = 0; i < Rp.n; i += 3) for (let j = i + 1; j < Rp.n; j += 11)
    trans.push(["hypot", Rp.x[i] - Rp.x[j], Rp.y[i] - Rp.y[j], Math.hypot(Rp.x[i] - Rp.x[j], Rp.y[i] - Rp.y[j])]);
  for (let k = 0; k < app.log.length; k += 7) if (app.log[k] === app.log[k])
    trans.push(["pow10", 10, app.log[k], Math.pow(10, app.log[k])]);
  for (const x of [0, 1, 10, 100, 1e-3, 0.1, 1e-310, 1e300, 2, 30, 6.324])
    trans.push(["log10", x, null, Math.log10(x)]);
}
const sp = v => (v == null ? null : Number.isNaN(v) ? "nan" : Object.is(v, -0) ? "-0" :
  v === Infinity ? "inf" : v === -Infinity ? "-inf" : v);
fs.writeFileSync(out, JSON.stringify({ limit: LIMIT, step: STEP, files, wl, grid: gridHead, holes, tem, temmap, synthMap,
                                       temwaste, temseep, synthW, synthS, trans: trans.map(t => t.map(sp)) },
                                     (k, v) => num(v)));
console.log("wrote " + out + " (" + (fs.statSync(out).size / 1e6).toFixed(1) + " MB)");
