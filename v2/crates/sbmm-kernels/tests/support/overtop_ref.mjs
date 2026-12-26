/* The JavaScript half of tests/overtop.rs's identity test.

   Two halves, both run with the app's own code:

     * the KERNEL: js/compute.js loaded the way test/kernels.mjs loads it
       (vm.runInThisContext; the WASM core is never initialised, so this is
       the pure-JavaScript reference), running the jobs test/kernels.mjs's
       `water` (§9.2, §10) and `water3d` (§4) sections run, each recorded with
       the job it was given so the native side can rebuild it exactly;
     * the HOST: js/water.js's overtop() — its window, its retry and its job
       building — cut out of the file's own text, together with surveyFacts()
       and the helpers it calls, over js/storm.js's real conduitsFor(); with
       SBMM.compute.run answering synchronously from js/compute.js.

   Every result is written as JSON (NaN as null). The rim band is written
   sparse ([index, value] for every cell that has one) and the spill mask as
   the list of its set cells — both are complete, and a dense copy of a
   two-million-cell raster per job would be hundreds of megabytes.

     node v2/crates/sbmm-kernels/tests/support/overtop_ref.mjs /path/to/overtop_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "overtop_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;
const STACK = T.dems();
const demIx = d => STACK.indexOf(d);

const nanNull = v => (typeof v === "number" && !Number.isFinite(v) ? null : v);
function ser(R) {
  const o = Object.assign({}, R);
  if (R.band) {
    const sp = [];
    for (let i = 0; i < R.band.v.length; i++) if (!Number.isNaN(R.band.v[i])) sp.push([i, R.band.v[i]]);
    o.band = Object.assign({}, R.band, { v: sp, n: R.band.v.length });
  }
  if (R.spillMask) {
    const on = [];
    for (let i = 0; i < R.spillMask.v.length; i++) if (R.spillMask.v[i]) on.push(i);
    o.spillMask = Object.assign({}, R.spillMask, { v: on, n: R.spillMask.v.length });
  }
  return o;
}

/* ---- the storm network, through js/storm.js itself (as trace_ref.mjs) ---- */
const nop = new Proxy(function () {}, { get: (t, k) => (k === Symbol.toPrimitive ? () => "" : nop), apply: () => nop });
const net = JSON.parse(fs.readFileSync(path.join(REPO, "data", "storm_network.json"), "utf8"));
const survey = JSON.parse(fs.readFileSync(path.join(REPO, "data", "datasets", "ds_survey_2026.json"), "utf8"));
let prefStore = {};
globalThis.window = globalThis;
globalThis.SBMM_DATA = { storm_network: net, datasets: [survey] };
globalThis.L = nop;
globalThis.localStorage = { getItem: k => prefStore[k] || null, setItem: (k, v) => { prefStore[k] = v; } };
globalThis.esc = s => String(s);
globalThis.toast = msg => { globalThis.__toasts.push(msg); };
globalThis.__toasts = [];
globalThis.document = { getElementById: () => null };
const jobs = [];
globalThis.SBMM = {
  elev: (x, y) => { const z = T.elev(x, y); return [z, ""]; },
  demAt: T.demAt,
  demForBox: T.demForBox,
  demSite: STACK[STACK.length - 1],
  addLayerRow: () => ({ row: {} }),
  compute: {
    gridSpec: T.gridSpec,
    run: (kind, job) => {
      jobs.push({ kind, i0: job.grid.i0, j0: job.grid.j0, sw: job.grid.sw, sh: job.grid.sh, cell: job.grid.cell,
                  w: job.grid.w, h: job.grid.h, conduits: job.conduits || null,
                  z0Override: job.z0Override == null ? null : job.z0Override, levels: job.levels || null });
      const r = C.runJob(kind, job).result;
      return { promise: Promise.resolve(r) };
    }
  },
  viewer3d: { isOpen: () => false }
};
vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "storm.js"), "utf8"), { filename: "storm.js" });
try { SBMM.storm.build(); } catch (e) { /* the layer half needs the page */ }
if (!Object.keys(SBMM.storm.rims()).length) throw new Error("js/storm.js did not build its model");

/* ---- the host code, cut out of js/water.js ---- */
const W = fs.readFileSync(path.join(REPO, "js", "water.js"), "utf8");
const cut = (from, to) => {
  const a = W.indexOf(from), b = W.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("js/water.js no longer has " + from);
  return W.slice(a, b);
};
const consts = ["const PLATEAU_TOL", "const RIM_RANGE", "const LEVEL_STEP"]
  .map(k => { const a = W.indexOf(k); return W.slice(a, W.indexOf("\n", a)); }).join("\n");
const hostSrc = consts + "\nfunction clearOvertop() {}\n" +
  cut("  function bboxOf(ring)", "\n  }\n") + "\n  }\n" +
  cut("  function ringContains(ring, x, y)", "  /* a conduit's short human name") +
  cut("  async function overtop(spec)", "    if (!R) return null;") +
  "    return { R, bbox, pad, facts, dem };\n  }\n" +
  "return { overtop, surveyFacts };";
const H = new Function(hostSrc)();

/* ---- the rings, as test/kernels.mjs reads them ---- */
const gis = JSON.parse(fs.readFileSync(path.join(REPO, "data", "design_gis.json"), "utf8"));
const waterRing = name => {
  const f = gis.features.find(x => x.properties && x.properties.layer === "water" && x.properties.name === name);
  return f.geometry.coordinates[0].map(q => [q[0], q[1]]);
};
const herman = waterRing("Herman Impoundment");
const bboxOf = r => r.reduce((a, p) => [Math.min(a[0], p[0]), Math.min(a[1], p[1]),
                                         Math.max(a[2], p[0]), Math.max(a[3], p[1])], [1e12, 1e12, -1e12, -1e12]);
const pad8 = r => { const b = bboxOf(r); return [b[0] - 800, b[1] - 800, b[2] + 800, b[3] + 800]; };

/* ---- the kernel jobs ---- */
const kernel = [];
function runK(name, dem, bbox, job) {
  const grid = T.gridSpec(dem, bbox, 0);
  const R = C.runJob("overtop", Object.assign({ grid }, job)).result;
  kernel.push({ name, dem: demIx(dem), bbox, job, result: ser(R) });
  console.log(name.padEnd(28), R.reason, R.primary ? R.primary.level : "-", R.conduitSpill ? R.conduitSpill.id : "-",
              R.stage.length + " rows");
}
const site = STACK[STACK.length - 1];
const hb = pad8(herman);
const ctr = herman.reduce((a, p) => [a[0] + p[0] / herman.length, a[1] + p[1] / herman.length], [0, 0]);
runK("herman_lidar", site, hb, { seedRing: herman });
runK("herman_point", site, hb, { seedPoint: ctr });
runK("noseed", site, hb, { seedRing: [[0, 0], [1, 0], [1, 1]] });
runK("herman_survey", site, hb, { seedRing: herman, z0Override: 1336.45, levels: [1341.55, 1343.54] });
const base = { plateauTol: 0.3, rimRange: 3, levelStep: 0.25, maxClusters: 12 };
for (const [nm, ring, extra] of [["frog", waterRing("Frog Pond"), {}], ["green", waterRing("Green Pond"), {}],
                                 ["herman3d", herman, { z0Override: 1336.45, levels: [1341.55, 1343.54] }]]) {
  const bbox = pad8(ring), dem = T.demForBox(bbox) || site;
  const cds = SBMM.storm.conduitsFor(bbox);
  runK(nm + "_rim", dem, bbox, Object.assign({ seedRing: ring }, base, extra));
  runK(nm + "_conduits", dem, bbox, Object.assign({ seedRing: ring, conduits: cds, captureFt: 3 }, base, extra));
}
{
  const bbox = pad8(herman), dem = T.demForBox(bbox) || site;
  runK("herman_empty", dem, bbox, Object.assign({ seedRing: herman, conduits: [], captureFt: 3 }, base));
}

/* ---- the host runs ---- */
const host = [];
async function runH(name, spec, setup) {
  /* storm.js keeps its switches in memory as well as in storage: put every
     one back before each run */
  prefStore = {};
  SBMM.storm.setEnabled(true, true);
  for (const id of ["herman_pipe_s"]) SBMM.storm.setStatus(id, "assumed_working", true);
  if (setup) setup();
  jobs.length = 0;
  globalThis.__toasts = [];
  const r = await H.overtop(spec);
  host.push({ name, spec, result: r ? ser(r.R) : null, bbox: r ? r.bbox : null, pad: r ? r.pad : null,
              dem: r ? demIx(r.dem) : null, facts: r ? r.facts : null, jobs: jobs.slice(),
              toasts: globalThis.__toasts.slice() });
  console.log(name.padEnd(28), r ? r.R.reason + " pad " + r.pad + " jobs " + jobs.length
              + " dem " + demIx(r.dem) + " spill " + (r.R.conduitSpill ? r.R.conduitSpill.id : "-") : "null");
}
await runH("host_herman", { ring: herman, name: "Herman" });
await runH("host_herman_off", { ring: herman, name: "Herman", storm: false, survey: false });
await runH("host_herman_broken", { ring: herman, name: "Herman" },
           () => SBMM.storm.setStatus("herman_pipe_s", "broken", true));
await runH("host_herman_switch_off", { ring: herman, name: "Herman" }, () => SBMM.storm.setEnabled(false, true));
await runH("host_frog", { ring: waterRing("Frog Pond"), name: "Frog Pond" });
await runH("host_green", { ring: waterRing("Green Pond"), name: "Green Pond" });
await runH("host_nwpit", { ring: waterRing("Northwest Pit"), name: "Northwest Pit" });
await runH("host_terminal", { ring: waterRing("Terminal Pond"), name: "Terminal Pond" });
await runH("host_point", { point: ctr, name: "Herman (point)" });

SBMM.storm.setStatus("herman_pipe_s", "assumed_working", true);
SBMM.storm.setEnabled(true, true);
const results = { kernel, host, conduitsFor: SBMM.storm.conduitsFor(hb), facts: H.surveyFacts(herman) };
fs.writeFileSync(out, JSON.stringify(results, (k, v) => nanNull(v)));
console.log("wrote " + out);
