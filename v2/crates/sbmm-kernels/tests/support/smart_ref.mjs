/* The JavaScript half of tests/smart.rs's identity test.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so marchOne and
   traceMask under these kernels are the pure-JavaScript reference). The real
   jobs are built by the harness's OWN windowSpec() and DEF (cut out of
   test/kernels.mjs's text rather than restated), as its `smart` section
   builds them — which mirrors js/smartbound.js runWand / runCbound / runToe /
   runStands.

   What is run:

     * the four real jobs of the harness's `smart` section (the wand and the
       toe/crest at Pile 3 part 1, the contour snap on the Herman impoundment,
       the stands over the e2e's polygon of the CHM); the grids are NOT
       written out — the native side rebuilds them from the same PNGs, and a
       hash of the window's bytes here says it got the same Float32 bits;
     * synthetic jobs over small surfaces built here (the values are written
       out, so both sides compute on the same Float32 bits): windowed grids,
       NoData holes, every optional parameter present, absent, zero and
       negative, and every error the kernels raise.

   Rasters longer than LIMIT values are written as two 32-bit hashes of their
   bytes plus every STEP-th value; everything else whole (NaN as null).

     node v2/crates/sbmm-kernels/tests/support/smart_ref.mjs /path/to/smart_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "smart_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* ---- the harness's own builders, cut out of test/kernels.mjs ---- */
const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cut = (from, to) => {
  const a = K.indexOf(from), b = K.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has " + from);
  return K.slice(a, b);
};
const H = new Function("T", cut("function windowSpec(", "function secSmart()") + "return { windowSpec, DEF };")(T);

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
const num = v => (typeof v === "number" && !Number.isFinite(v) ? (Number.isNaN(v) ? null : (v > 0 ? "inf" : "-inf")) : v);
function raster(a) {
  if (a.length <= LIMIT) return Array.from(a, num);
  const sample = [];
  for (let i = 0; i < a.length; i += STEP) sample.push(num(a[i]));
  return { n: a.length, hash: hashes(a), sample };
}
function ser(v) {
  if (ArrayBuffer.isView(v)) return raster(v);
  if (Array.isArray(v)) return v.map(ser);
  if (v && typeof v === "object") { const o = {}; for (const k of Object.keys(v)) o[k] = ser(v[k]); return o; }
  return num(v);
}
const gridOut = g => ({ x0: g.x0, y0: g.y0, cell: g.cell, w: g.w, h: g.h, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh,
                        z: Array.from(g.z, v => (Number.isNaN(v) ? null : v)) });
const gridRef = (name, g) => ({ dem: name, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh, hash: hashes(g.z) });

const cases = [];
function run(name, kind, job, gridDesc) {
  let res;
  try { res = { out: ser(C.runJob(kind, job).result) }; }
  catch (e) { res = { error: String(e.message) }; }
  const j = {};
  for (const k of Object.keys(job)) if (k !== "grid") j[k] = ArrayBuffer.isView(job[k]) ? Array.from(job[k]) : job[k];
  j.grid = gridDesc;
  cases.push(Object.assign({ name, kind, job: j }, res));
  console.log("  " + name.padEnd(48) + (res.error ? "error: " + res.error : "ok"));
}

/* ---- the real jobs of secSmart ---- */
const { windowSpec, DEF } = H;
const demName = d => ["dem_abp", "dem_res", "dem_site", "chm"].find(n => T.loadDem(n) === d);
{
  const [PX, PY] = [6371744, 2128677];
  const ws = windowSpec(PX, PY, DEF.wand.win);
  run("real: wand, Pile 3 part 1", "wand",
      { grid: ws.g, mode: "wand", r: DEF.wand.r, thresh: DEF.wand.thresh, smooth: DEF.wand.smooth,
        slopeCut: DEF.wand.slopeCut, cx: PX, cy: PY, tol: 1.0 }, gridRef(demName(ws.dem), ws.g));
  const RESID_RAMP = [[26, 52, 92], [40, 120, 190], [90, 200, 205], [235, 205, 90], [232, 110, 70]];
  run("real: wand preview, Pile 3 part 1", "wand",
      { grid: ws.g, mode: "preview", r: DEF.wand.r, thresh: DEF.wand.thresh, smooth: DEF.wand.smooth,
        ramp: RESID_RAMP, alpha: 165 }, gridRef(demName(ws.dem), ws.g));

  const [HX, HY] = [6372743, 2127834];
  const cs = windowSpec(HX, HY, DEF.cbound.win);
  run("real: cbound, Herman impoundment", "cbound",
      { grid: cs.g, cx: HX, cy: HY, level: null, smooth: DEF.cbound.smooth }, gridRef(demName(cs.dem), cs.g));

  const ts = windowSpec(PX, PY, DEF.toe.win);
  run("real: toecrest, Pile 3 part 1", "toecrest",
      { grid: ts.g, cx: PX, cy: PY, thresh: DEF.toe.thresh, smooth: DEF.toe.smooth }, gridRef(demName(ts.dem), ts.g));

  /* secSmart's stands job, restated line for line */
  const chm = T.loadDem("chm"), m = chm.m;
  const poly = [[6371200, 2129000], [6371700, 2129000], [6371700, 2129450], [6371200, 2129450]];
  const pxs = poly.map(p => p[0]), pys = poly.map(p => p[1]);
  const bb = [Math.min(...pxs), Math.min(...pys), Math.max(...pxs), Math.max(...pys)];
  const cx0 = Math.max(bb[0], m.x0), cy0 = Math.max(bb[1], m.y0);
  const cx1 = Math.min(bb[2], m.x0 + (m.w - 1) * m.cell), cy1 = Math.min(bb[3], m.y0 + (m.h - 1) * m.cell);
  const sg = T.gridSpec(chm, [cx0, cy0, cx1, cy1], 3);
  const flat = new Float64Array(poly.length * 2);
  poly.forEach((p, i) => { flat[i * 2] = p[0]; flat[i * 2 + 1] = p[1]; });
  run("real: stands, the e2e's polygon", "stands",
      { grid: sg, poly: flat, thresh: DEF.stands.thresh, minArea: DEF.stands.minArea, closeR: DEF.stands.closeR },
      gridRef("chm", sg));
}

/* ---- synthetic surfaces ---- */
let seed = 12345;
const rnd = () => { seed = (Math.imul(seed, 1103515245) + 12345) | 0; return ((seed >>> 8) & 0xffff) / 65536; };
function synth(x0, y0, cell, w, h, win, f) {
  const z = new Float32Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) z[j * w + i] = f(x0 + i * cell, y0 + j * cell, i, j);
  const full = { x0, y0, cell, w, h, i0: 0, j0: 0, sw: w, sh: h, z };
  if (!win) return full;
  const [i0, j0, sw, sh] = win, zz = new Float32Array(sw * sh);
  for (let j = 0; j < sh; j++) for (let i = 0; i < sw; i++) zz[j * sw + i] = z[(j0 + j) * w + i0 + i];
  return { x0, y0, cell, w, h, i0, j0, sw, sh, z: zz };
}
const G = (n, g) => gridOut(g);

/* the wand: a mound on a tilted plane, a steep wall to the east, a second
   mound against the wall, a hole, and noise for the smoothing to remove */
const WX = 1000, WY = 2000;
const wandF = (x, y, i, j) => {
  if (i >= 20 && i < 26 && j >= 70 && j < 78) return NaN;
  const lx = x - WX, ly = y - WY;
  let z = 100 + 0.02 * lx + 0.01 * ly;
  z += 4 * Math.exp(-((lx - 90) ** 2 + (ly - 80) ** 2) / (2 * 15 * 15));
  z += 2.5 * Math.exp(-((lx - 175) ** 2 + (ly - 150) ** 2) / (2 * 8 * 8));
  if (lx > 190) z += (lx - 190) * 0.6;
  return z + (rnd() - 0.5) * 0.2;
};
const gw = synth(WX, WY, 2, 120, 110, [8, 6, 96, 90], wandF);
const gwFull = { x0: WX + 16, y0: WY + 12, cell: 2, w: 96, h: 90, i0: 0, j0: 0, sw: 96, sh: 90, z: gw.z };
const gwd = G("wand", gw);
const mc = [WX + 90, WY + 80];
const base = { mode: "wand", r: 20, thresh: 0.75 };
const W = (name, extra, g, gd) => run("wand: " + name, "wand", Object.assign({ grid: g || gw }, base, extra), gd || gwd);
W("defaults, click on the mound", { cx: mc[0], cy: mc[1] });
W("the same on a standalone grid", { cx: mc[0], cy: mc[1] }, gwFull, G("wf", gwFull));
W("smooth 0, slopeCut .3, lag 6, tol .5", { cx: mc[0], cy: mc[1], smooth: 0, slopeCut: 0.3, slopeLag: 6, tol: 0.5 });
W("slopeCut 0 (no slope test), tol 0", { cx: mc[0], cy: mc[1], slopeCut: 0, tol: 0 });
W("slopeCut -1", { cx: mc[0], cy: mc[1], slopeCut: -1 });
W("slopeCut .05 (the wall and more)", { cx: mc[0], cy: mc[1], slopeCut: 0.05, smooth: 6 });
W("slopeLag 0, smooth 3", { cx: mc[0], cy: mc[1], slopeLag: 0, smooth: 3 });
W("the mound by the wall", { cx: WX + 175, cy: WY + 150, smooth: 4 });
W("the mound by the wall, slopeCut 0", { cx: WX + 175, cy: WY + 150, smooth: 4, slopeCut: 0 });
W("r 17 (8.5 cells), thresh .5", { cx: mc[0], cy: mc[1], r: 17, thresh: 0.5 });
W("click on the flank (the nudge)", { cx: mc[0] + 22, cy: mc[1] + 3 });
W("click on flat ground: no mound", { cx: WX + 40, cy: WY + 150 });
W("click on open ground: no mound", { cx: WX + 60, cy: WY + 40, smooth: 0 });
W("open ground, slopeCut 0: no mound, not steep", { cx: WX + 60, cy: WY + 40, smooth: 0, slopeCut: 0 });
W("click on the wall: no mound, steep", { cx: WX + 205, cy: WY + 60, slopeCut: 0.3, smooth: 0 });
W("click outside the window", { cx: WX + 2, cy: WY + 50 });
W("click on the hole", { cx: WX + 44, cy: WY + 146 });
W("r absent", { cx: mc[0], cy: mc[1], r: undefined });
W("thresh 3 (the peak alone)", { cx: mc[0], cy: mc[1], thresh: 3, smooth: 0 });
W("a big disc touching the edge", { cx: mc[0], cy: mc[1], r: 60, thresh: 0.3, slopeCut: 0 });
const RAMP = [[26, 52, 92], [40, 120, 190], [90, 200, 205], [235, 205, 90], [232, 110, 70]];
W("preview, defaults", { mode: "preview", ramp: RAMP });
W("preview, alpha 200, thresh .5, smooth 0", { mode: "preview", ramp: [[0, 0, 0], [10.5, 255, 300]], alpha: 200, thresh: 0.5, smooth: 0 });
W("preview, alpha 49.5", { mode: "preview", ramp: RAMP, alpha: 49.5 });

/* the contour snap: a bowl with a pit in it, noise, a hole, windowed */
const BX = 5000, BY = 7000;
seed = 777;
const gb = synth(BX, BY, 2, 100, 90, [5, 4, 88, 80], (x, y, i, j) => {
  if (i >= 70 && i < 75 && j >= 20 && j < 26) return NaN;
  const lx = x - BX - 95, ly = y - BY - 85;
  let z = 50 + (lx * lx + ly * ly) / 400;
  z -= 3 * Math.exp(-((lx + 40) ** 2 + (ly - 30) ** 2) / (2 * 6 * 6));
  return z + (rnd() - 0.5) * 0.1;
});
const gbd = G("bowl", gb);
const B = (name, extra) => run("cbound: " + name, "cbound", Object.assign({ grid: gb, cx: BX + 95, cy: BY + 85 }, extra), gbd);
B("auto level at the bowl centre", { level: null });
B("level 55", { level: 55 });
B("level 60, smooth 0, tol .5", { level: 60, smooth: 0, tol: 0.5 });
B("auto, levelEps 1, smooth 6", { levelEps: 1, smooth: 6 });
B("auto, levelEps 0", { levelEps: 0 });
B("level 54.5, a click outside every ring", { level: 54.5, cx: BX + 180, cy: BY + 150 });
B("click in the pit, auto", { cx: BX + 55, cy: BY + 115 });
B("level 1000: nothing", { level: 1000 });
B("level 70: open lines only", { level: 72 });
B("click on the hole", { cx: BX + 145, cy: BY + 46 });
B("click outside the grid", { cx: BX - 50, cy: BY });

/* toe / crest: a flat-topped cone on flat ground */
const TX = 3000, TY = 4000;
seed = 99;
const gt = synth(TX, TY, 2, 90, 90, [3, 2, 84, 86], (x, y) => {
  const r = Math.hypot(x - TX - 90, y - TY - 92);
  return 200 + Math.max(0, Math.min(10, (60 - r) * 0.25)) + (rnd() - 0.5) * 0.05;
});
const gtd = G("cone", gt);
const Tc = (name, extra) => run("toecrest: " + name, "toecrest", Object.assign({ grid: gt, cx: TX + 90, cy: TY + 92 - 58, thresh: 0.15 }, extra), gtd);
Tc("defaults, at the toe", {});
Tc("smooth 0, lag 2, tol .5", { smooth: 0, lag: 2, tol: 0.5 });
Tc("lag 0, at the crest", { lag: 0, cy: TY + 92 - 22 });
Tc("thresh .05, smooth 4", { thresh: 0.05, smooth: 4 });
Tc("thresh 5: never crosses", { thresh: 5 });
Tc("click far away", { cx: TX + 170, cy: TY + 170, tol: 0 });

/* stands: crowns of a canopy model, a hole, windowed */
const SX = 8000, SY = 9000;
seed = 4242;
const crowns = [];
for (let k = 0; k < 22; k++) crowns.push([rnd() * 140, rnd() * 120, 8 + rnd() * 50, 3 + rnd() * 9]);
const gs = synth(SX, SY, 1, 150, 130, [4, 3, 140, 122], (x, y, i, j) => {
  if (i >= 60 && i < 68 && j >= 40 && j < 44) return NaN;
  const lx = x - SX, ly = y - SY;
  let h = 0;
  for (const c of crowns) {
    const d = Math.hypot(lx - c[0], ly - c[1]);
    if (d < c[3]) h = Math.max(h, c[2] * (1 - (d / c[3]) ** 2));
  }
  if (rnd() < 0.04) h = 0;                       // the max-return CHM's one-cell gaps
  return h;
});
const gsd = G("chm", gs);
const tri = [SX + 10, SY + 10, SX + 130, SY + 20, SX + 60, SY + 115];
const S = (name, extra) => run("stands: " + name, "stands", Object.assign({ grid: gs, thresh: 6, minArea: 40 }, extra), gsd);
S("no polygon, defaults", {});
S("a triangle", { poly: tri });
S("a short polygon (ignored)", { poly: [SX, SY, SX + 50, SY + 50] });
S("closeR 0", { closeR: 0 });
S("closeR 1.5, tol .5", { closeR: 1.5, tol: 0.5 });
S("closeR 2.4, minArea 0", { closeR: 2.4, minArea: 0 });
S("minArea 400, thresh 20", { minArea: 400, thresh: 20 });
S("minArea absent", { minArea: undefined });
S("thresh absent", { thresh: undefined, minArea: 10 });
S("thresh 100: nothing", { thresh: 100 });

fs.writeFileSync(out, JSON.stringify({ limit: LIMIT, step: STEP, cases }));
console.log("wrote " + out + " (" + cases.length + " cases)");
