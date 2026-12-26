/* The JavaScript half of the identity tests in tests/design.rs and
   tests/sections.rs.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so `designGrid`,
   `balancePad`, `sectionsSample` and the `marchOne` under the daylight line
   are the pure-JavaScript reference). The design jobs are built by the
   harness's OWN functions (rimStats, apronFor, designJobFor, PAD and the
   geometry helpers they use), cut out of test/kernels.mjs's text rather than
   restated.

   What is run:

     * the real jobs of test/kernels.mjs's `design` and `sections` sections:
       the 200-ft pad at its mean-rim elevation (contours on), the balance on
       the coarsened raster, the full-resolution confirmation at the solved
       elevation, the 300-ft alignment over bare ground, and the alignment
       over the Southern Residence with res_excbottom attached (with and
       without the two height steps);
     * small synthetic jobs over the branches: windowed grids, NoData, a
       plane pad at several directions, inward and outward slopes, the
       existing-ground kind, a concave and a degenerate footprint, the JS
       defaults (`ratio`, `iters`, `interval`, `width`, `offStep`), the
       balance out of reach, a canopy grid, a coarse ground under a fine
       design (the slope allowance) and zero crossings in the end areas;
     * Math.cos / Math.sin of `deg * Math.PI / 180` over a spread of degrees
       (to 1e307 degrees, through both of fdlibm's argument reductions),
       for the plane's direction.

   Arrays longer than LIMIT values are written as two 32-bit hashes of their
   bytes plus every STEP-th value; everything else is written whole (NaN as
   null). A real job's grids are named by the bbox `gridsFor` was asked for
   (the native side rebuilds them from the same PNGs) together with each
   window's indices and a hash of its bytes.

     node v2/crates/sbmm-kernels/tests/support/design_ref.mjs /path/to/design_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "design_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* ---- the harness's own builders, cut out of test/kernels.mjs ---- */
const K = fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8");
const cut = (from, to) => {
  const a = K.indexOf(from), b = K.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has " + from);
  return K.slice(a, b);
};
const H = new Function("T",
  cut("const dist2d = ", "const clamp = ") +
  "const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);\n" +
  cut("const MAX_NODES = ", "function secDesign()") +
  "return { rimStats, apronFor, designJobFor, PAD, MAX_NODES };")(T);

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
    const v = R[k];
    o[k] = ArrayBuffer.isView(v) ? raster(v) : v;
  }
  return o;
}
const flat = pts => { const f = new Float64Array(pts.length * 2); pts.forEach((p, i) => { f[i * 2] = p[0]; f[i * 2 + 1] = p[1]; }); return f; };
const gridOut = g => ({ x0: g.x0, y0: g.y0, cell: g.cell, w: g.w, h: g.h, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh,
                        z: Array.from(g.z, num) });
const gridRef = g => ({ x0: g.x0, y0: g.y0, cell: g.cell, w: g.w, h: g.h, i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh,
                        hash: hashes(g.z) });
const dgOut = d => d && ({ x0: d.x0, y0: d.y0, cell: d.cell, nx: d.nx, ny: d.ny, z: Array.from(d.z, num) });
/* the job's own fields, without the grids or the typed polygon */
function jobScalars(job) {
  const o = {};
  for (const k of Object.keys(job)) {
    if (k === "grids" || k === "chm" || k === "dgrid") continue;
    const v = job[k];
    o[k] = ArrayBuffer.isView(v) ? Array.from(v, num) : v;
  }
  return o;
}
/* js/sections.js regenerate: the average-end-area volumes */
function endArea(R) {
  let ceaCut = 0, ceaFill = 0;
  if (R.cutA) {
    for (let s = 0; s + 1 < R.ns; s++) {
      const L = R.sta[s + 1] - R.sta[s];
      ceaCut += (R.cutA[s] + R.cutA[s + 1]) / 2 * L;
      ceaFill += (R.fillA[s] + R.fillA[s + 1]) / 2 * L;
    }
  }
  return { cut: ceaCut, fill: ceaFill };
}

/* ================================ real jobs ============================== */
const real = {};
{
  const PAD = H.PAD;
  const st = H.rimStats(PAD);
  const padZ0 = +st.mean.toFixed(2);
  const built = H.designJobFor(PAD, { kind: "pad", ratio: 3, side: "out", padZ: padZ0, showContours: true, contourInterval: 1 });
  /* designJobFor asks gridsFor([bx0, by0, bx1, by1]); the box is recomputed
     the way it computes it, so the native side can ask for the same grids */
  const xs = PAD.map(p => p[0]), ys = PAD.map(p => p[1]);
  const boxFor = (pr) => {
    const ap = H.apronFor(PAD, pr.padZ, pr.ratio || 3, pr.kind, pr.gradePct);
    return [Math.min(...xs) - ap, Math.min(...ys) - ap, Math.max(...xs) + ap, Math.max(...ys) + ap];
  };
  let t0 = Date.now();
  const R = C.runJob("design", built.job).result;
  console.log("design", built.job.nx + "x" + built.job.ny, "@", built.job.cell, "cut", (R.cut / 27).toFixed(1),
              "fill", (R.fill / 27).toFixed(1), "loops", R.dlOffsets.length - 1, (Date.now() - t0) + " ms");
  real.rim = st;
  real.padZ0 = padZ0;
  real.design = { job: jobScalars(built.job), bbox: boxFor({ kind: "pad", ratio: 3, padZ: padZ0 }),
                  grids: built.job.grids.map(gridRef), result: ser(R) };

  const bb = H.designJobFor(PAD, { kind: "pad", ratio: 3, side: "out", padZ: padZ0, showContours: false });
  const j = bb.job;
  let coarse = 1;
  while ((j.nx / coarse) * (j.ny / coarse) > 90000) coarse *= 2;
  if (coarse > 1) {
    j.cell *= coarse;
    j.nx = Math.max(4, Math.floor(j.nx / coarse));
    j.ny = Math.max(4, Math.floor(j.ny / coarse));
  }
  j.targetNet_ft3 = 0;
  j.zLo = st.lo - Math.abs(st.hi - st.lo) - 60;
  j.zHi = st.hi + Math.abs(st.hi - st.lo) + 60;
  j.iters = 40;
  t0 = Date.now();
  const B = C.runJob("balance", j).result;
  console.log("balance", j.nx + "x" + j.ny, "@", j.cell, "z", B.z, B.iters, "iters", (Date.now() - t0) + " ms");
  real.balance = { job: jobScalars(j), bbox: boxFor({ kind: "pad", ratio: 3, padZ: padZ0 }),
                   grids: j.grids.map(gridRef), result: ser(B) };

  const padZc = +B.z.toFixed(2);
  const conf = H.designJobFor(PAD, { kind: "pad", ratio: 3, side: "out", padZ: padZc, showContours: false });
  t0 = Date.now();
  const CR = C.runJob("design", conf.job).result;
  console.log("confirmation", "cut", (CR.cut / 27).toFixed(1), "fill", (CR.fill / 27).toFixed(1), (Date.now() - t0) + " ms");
  real.confirm = { job: jobScalars(conf.job), bbox: boxFor({ kind: "pad", ratio: 3, padZ: padZc }),
                   grids: conf.job.grids.map(gridRef), result: ser(CR) };
}
{
  const a = [[6371300, 2128700], [6371300 + 300 * Math.cos(0.6), 2128700 + 300 * Math.sin(0.6)]];
  const align = new Float64Array([a[0][0], a[0][1], a[1][0], a[1][1]]);
  const width = 200, half = width / 2, interval = 50, offStep = 2;
  const xs = a.map(p => p[0]), ys = a.map(p => p[1]);
  const bbox = [Math.min(...xs) - half, Math.min(...ys) - half, Math.max(...xs) + half, Math.max(...ys) + half];
  const grids = T.gridsFor(bbox);
  const job = { align, interval, width, offStep, grids, dgrid: null, chm: null };
  const R = C.runJob("sections", job).result;
  real.sections = { job: jobScalars(job), bbox, grids: grids.map(gridRef), result: ser(R), endArea: endArea(R) };

  const b = [[6370000, 2126140], [6370300, 2126140]];
  const bAlign = new Float64Array([b[0][0], b[0][1], b[1][0], b[1][1]]);
  const bbox2 = [b[0][0] - half, b[0][1] - half, b[1][0] + half, b[1][1] + half];
  const dgrid = T.surfaceGridSpec("res_excbottom", bbox2);
  const zstepGround = T.dems().reduce((mx, d) => Math.max(mx, (d.m && d.m.step) || 0), 0);
  const g2 = T.gridsFor(bbox2);
  const secJob = { align: bAlign, interval, width, offStep, grids: g2, dgrid, chm: null,
                   zstepDesign: dgrid.zstep || 0, zstepGround };
  const R2 = C.runJob("sections", secJob).result;
  const R3 = C.runJob("sections", { ...secJob, zstepDesign: 0, zstepGround: 0 }).result;
  const dRef = { x0: dgrid.x0, y0: dgrid.y0, cell: dgrid.cell, nx: dgrid.nx, ny: dgrid.ny, zstep: dgrid.zstep, hash: hashes(dgrid.z) };
  real.sectionsDesign = { job: jobScalars(secJob), bbox: bbox2, grids: g2.map(gridRef), dgrid: dRef,
                          result: ser(R2), endArea: endArea(R2) };
  real.sectionsRaw = { job: jobScalars({ ...secJob, zstepDesign: 0, zstepGround: 0 }), bbox: bbox2,
                       result: ser(R3), endArea: endArea(R3) };
  console.log("sections", R.ns + "x" + R.no, "with res_excbottom cut", R2.cutA.reduce((p, q) => p + q, 0).toFixed(2),
              "fill", R2.fillA.reduce((p, q) => p + q, 0).toFixed(4));
}

/* ============================== synthetic jobs ============================ */
/* a whole grid, or a window of one (i0/j0/sw/sh) */
function synth(x0, y0, cell, w, h, f, win) {
  const g = T.synthGrid(x0, y0, cell, w, h, f);
  if (!win) return g;
  const [i0, j0, sw, sh] = win;
  const z = new Float32Array(sw * sh);
  for (let j = 0; j < sh; j++) for (let i = 0; i < sw; i++) z[j * sw + i] = g.z[(j0 + j) * w + i0 + i];
  return { x0, y0, cell, w, h, i0, j0, sw, sh, z };
}
const hill = (x, y) => 100 + 0.08 * x - 0.05 * y + 6 * Math.exp(-((x - 120) ** 2 + (y - 90) ** 2) / 1800);
const holey = (x, y) => ((x - 40) ** 2 + (y - 150) ** 2 < 120) ? NaN : hill(x, y);

const synthDesign = [], synthBalance = [], synthSections = [];
function runD(name, grids, job) {
  const j = Object.assign({ grids }, job);
  const R = C.runJob("design", j).result;
  synthDesign.push({ name, grids: grids.map(gridOut), job: jobScalars(j), result: ser(R) });
  console.log(name.padEnd(34), "cut", R.cut.toFixed(1), "fill", R.fill.toFixed(1), "loops", R.dlOffsets.length - 1,
              "dropped", R.dlDropped, "contours", R.cLevels.length);
}
function runB(name, grids, job) {
  const j = Object.assign({ grids }, job);
  let R, err = null;
  try { R = C.runJob("balance", j).result; } catch (e) { err = String(e.message); }
  synthBalance.push({ name, grids: grids.map(gridOut), job: jobScalars(j), result: R ? ser(R) : null, error: err });
  console.log(name.padEnd(34), err ? "throws " + err : (R.ok ? "z " + R.z + " in " + R.iters : R.reason));
}
function runS(name, grids, job, extra) {
  const j = Object.assign({ grids }, job);
  let R, err = null;
  try { R = C.runJob("sections", j).result; } catch (e) { err = String(e.message); }
  synthSections.push({ name, grids: grids.map(gridOut), chm: j.chm ? j.chm.map(gridOut) : null,
                       dgrid: dgOut(j.dgrid), job: jobScalars(j), result: R ? ser(R) : null,
                       endArea: R ? endArea(R) : null, error: err });
  console.log(name.padEnd(34), err ? "throws " + err : R.ns + "x" + R.no + (R.cutA ? " cut " + R.cutA.reduce((p, q) => p + q, 0).toFixed(3)
              + " fill " + R.fillA.reduce((p, q) => p + q, 0).toFixed(3) : ""));
  void extra;
}

const sq = (cx, cy, h) => flat([[cx - h, cy - h], [cx + h, cy - h], [cx + h, cy + h], [cx - h, cy + h]]);
const L = flat([[60, 50], [170, 50], [170, 100], [110, 100], [110, 150], [60, 150]]);
const base = (over) => Object.assign({ kind: "pad", padZ: 104, ratio: 3, side: "out", gradePct: 0, gradeDirDeg: 0,
                                       anchorX: 120, anchorY: 100, x0: 0, y0: 0, cell: 2, nx: 121, ny: 101,
                                       contourInterval: 0 }, over);
{
  const G = [synth(0, 0, 2, 121, 101, hill)];
  const W = [synth(-20, -10, 2, 140, 120, hill, [10, 5, 121, 101])];
  const N = [synth(0, 0, 2, 121, 101, holey)];
  runD("pad out", G, base({ poly: sq(120, 100, 30), contourInterval: 1 }));
  runD("pad out, windowed grid", W, base({ poly: sq(120, 100, 30), contourInterval: 1 }));
  runD("pad out, NoData hole", N, base({ poly: sq(50, 140, 25), contourInterval: 0.5 }));
  runD("pad in", G, base({ poly: sq(120, 100, 40), side: "in", padZ: 101, contourInterval: 2 }));
  runD("pad in, high pad", G, base({ poly: L, side: "in", padZ: 115 }));
  runD("concave L out", G, base({ poly: L, padZ: 108, contourInterval: 1 }));
  for (const deg of [0, 30, 90, 135, 200, 271.5, -45])
    runD("plane " + deg + " deg out", G, base({ poly: sq(110, 90, 30), kind: "plane", gradePct: 3.5, gradeDirDeg: deg,
                                              contourInterval: 1 }));
  runD("plane in", G, base({ poly: L, kind: "plane", side: "in", gradePct: -2, gradeDirDeg: 60, padZ: 106 }));
  runD("existing", G, base({ poly: sq(120, 100, 30), kind: "existing", contourInterval: 1 }));
  runD("ratio 0 -> 3, ci undefined", G, base({ poly: sq(120, 100, 20), ratio: 0, contourInterval: undefined }));
  runD("ratio 1.5, grade undefined", G, base({ poly: sq(120, 100, 20), ratio: 1.5, kind: "plane",
                                               gradePct: undefined, gradeDirDeg: undefined }));
  runD("footprint at the ground's edge", G, base({ poly: sq(10, 10, 15), padZ: 95, x0: -40, y0: -40, nx: 61, ny: 61 }));
  runD("duplicate vertex", G, base({ poly: flat([[90, 70], [150, 70], [150, 70], [150, 130], [90, 130]]) }));
  runD("two-vertex footprint", G, base({ poly: flat([[90, 70], [150, 130]]) }));
  runD("empty footprint", G, base({ poly: new Float64Array(0) }));
  runD("all NoData", [synth(0, 0, 2, 21, 21, () => NaN)], base({ poly: sq(20, 20, 8), nx: 21, ny: 21, contourInterval: 1 }));
  runD("dense contours (break)", G, base({ poly: sq(120, 100, 30), padZ: 90, contourInterval: 0.01 }));
  runD("fine cell, small specks", [synth(0, 0, 0.5, 241, 241, (x, y) => 50 + 0.3 * Math.sin(x * 1.7) * Math.cos(y * 1.3))],
       base({ poly: sq(60, 60, 20), padZ: 50, cell: 0.5, nx: 241, ny: 241, anchorX: 60, anchorY: 60 }));

  runB("balance out", G, base({ poly: sq(120, 100, 30), targetNet_ft3: 0, zLo: 80, zHi: 130, iters: 40 }));
  runB("balance target, iters undefined", G, base({ poly: sq(120, 100, 30), targetNet_ft3: 20000, zLo: 80, zHi: 130 }));
  runB("balance 5 iters", G, base({ poly: L, targetNet_ft3: -5000, zLo: 70, zHi: 140, iters: 5 }));
  runB("balance plane in", G, base({ poly: L, kind: "plane", side: "in", gradePct: 2, gradeDirDeg: 120,
                                     targetNet_ft3: 0, zLo: 80, zHi: 130, iters: 30 }));
  runB("balance windowed", W, base({ poly: sq(120, 100, 30), targetNet_ft3: 0, zLo: 80, zHi: 130 }));
  runB("balance out of reach", G, base({ poly: sq(120, 100, 30), targetNet_ft3: 1e12, zLo: 80, zHi: 130 }));
  runB("balance zLo undefined", G, base({ poly: sq(120, 100, 30), targetNet_ft3: 0, zHi: 130 }));
  runB("balance negative iters", G, base({ poly: sq(120, 100, 30), targetNet_ft3: 0, zLo: 80, zHi: 130, iters: -3 }));
}
{
  const G1 = [synth(0, 0, 1, 241, 201, hill)];
  const G2 = [synth(0, 0, 2, 121, 101, hill)];
  const W = [synth(-20, -10, 2, 140, 120, holey, [10, 5, 121, 101]), synth(-100, -100, 4, 120, 120, hill)];
  /* a design 1.5 ft under the hill with a raised pad, a NoData strip and a cell of 1 */
  const dgrid = (() => {
    const nx = 181, ny = 151, x0 = 20.5, y0 = 15.25, cell = 1;
    const z = new Float32Array(nx * ny);
    for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
      const x = x0 + i * cell, y = y0 + j * cell;
      z[j * nx + i] = (x > 140 && x < 146) ? NaN : (Math.abs(x - 100) < 25 && Math.abs(y - 90) < 25 ? hill(x, y) + 2.2 : hill(x, y) - 1.5);
    }
    return { x0, y0, cell, nx, ny, z };
  })();
  const chm = [synth(0, 0, 1, 241, 201, (x, y) => (x + y) % 37 < 20 ? 15 + 0.1 * x : NaN)];
  const al = flat([[30, 40], [120, 60], [120, 60], [200, 160], [190, 175]]);
  runS("bare, multi-segment", G2, { align: al, interval: 20, width: 60, offStep: 1.5, dgrid: null, chm: null });
  runS("defaults", G2, { align: al, interval: 0, width: undefined, offStep: -1, dgrid: null, chm: null });
  runS("canopy", G1, { align: al, interval: 25, width: 40, offStep: 2, dgrid: null, chm });
  runS("canopy empty list", G1, { align: al, interval: 25, width: 40, offStep: 2, dgrid: null, chm: [] });
  runS("design, fine ground", G1, { align: al, interval: 15, width: 80, offStep: 2, dgrid, chm: null,
                                    zstepDesign: 0.02, zstepGround: 0.02 });
  runS("design, coarse ground", G2, { align: al, interval: 15, width: 80, offStep: 2, dgrid, chm: null,
                                      zstepDesign: 0.02, zstepGround: 0.02 });
  runS("design, windowed + NoData", W, { align: al, interval: 15, width: 120, offStep: 3, dgrid, chm,
                                         zstepDesign: 0.01 });
  runS("design, no steps", G2, { align: al, interval: 33, width: 80, offStep: 2.5, dgrid, chm: null });
  runS("design cell 0 -> 1", G2, { align: flat([[60, 60], [150, 120]]), interval: 10, width: 50, offStep: 1,
                                   dgrid: Object.assign({}, dgrid, { cell: 0 }), chm: null, zstepDesign: 0.02 });
  runS("zero-length alignment", G2, { align: flat([[80, 80], [80, 80]]), interval: 10, width: 20, offStep: 2, dgrid, chm: null });
  runS("one vertex", G2, { align: flat([[80, 80]]), interval: 10, width: 20, offStep: 2, dgrid: null, chm: null });
}

/* ---- Math.cos / Math.sin of a direction in degrees ---- */
const trig = [];
let s0 = 13579;
const rnd0 = () => { s0 = (Math.imul(s0, 1103515245) + 12345) | 0; return ((s0 >>> 0) / 4294967296); };
for (let d = -720; d <= 720; d += 0.25) {
  const a = d * Math.PI / 180;
  trig.push([d, Math.cos(a), Math.sin(a)]);
}
for (let k = -4000; k <= 4000; k++) {
  const d = k * 45 * (k % 7 === 0 ? 1001 : 1);
  const a = d * Math.PI / 180;
  trig.push([d, Math.cos(a), Math.sin(a)]);
}
for (let k = 0; k < 4000; k++) {
  const d = (rnd0() * 2 - 1) * Math.pow(10, 7 + rnd0() * 300);
  const a = d * Math.PI / 180;
  trig.push([d, Math.cos(a), Math.sin(a)]);
}
for (const d of [0, -0, 1e-12, -1e-9, 1e-300, 89.99999999, 90, 270, 360])
  trig.push([d, Math.cos(d * Math.PI / 180), Math.sin(d * Math.PI / 180)]);
let s = 24681357;
const rnd = () => { s = (Math.imul(s, 1103515245) + 12345) | 0; return ((s >>> 0) / 4294967296); };
for (let k = 0; k < 20000; k++) {
  const d = (rnd() * 2 - 1) * Math.pow(10, Math.floor(rnd() * 10) - 2);
  const a = d * Math.PI / 180;
  trig.push([d, Math.cos(a), Math.sin(a)]);
}

fs.writeFileSync(out, JSON.stringify({ limit: LIMIT, step: STEP, real,
                                       synth: { design: synthDesign, balance: synthBalance, sections: synthSections },
                                       trig }, (k, v) => num(v)));
console.log("wrote " + out);
