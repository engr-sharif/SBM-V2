/* The JavaScript half of tests/trace.rs's identity test.

   It runs the app's OWN host code, not a restatement of it:

     * js/storm.js is evaluated whole, with the browser furniture it touches at
       build time stubbed (Leaflet is a do-nothing proxy, the layer rows are
       empty objects), and SBMM.storm.build() runs its real index(),
       computeRims() and computeMouths() over the DEM stack test/lib/terrain.mjs
       loads;
     * js/water.js's traceRun() — and the decimate() and constants it uses — are
       cut out of the file's own text and evaluated with SBMM.compute.run
       answering synchronously from js/compute.js (pure JavaScript: the WASM core
       is never initialised, so the reference is the reference).

   Each drop is traced with the network on and off (and one with a conduit
   marked broken), and the output is written as JSON (NaN as null): the
   returned pts, the props exactly as the app stores them (rounded), and the
   raw per-window kernel results the props were assembled from.

     node v2/crates/sbmm-kernels/tests/support/trace_ref.mjs /path/to/trace_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "trace_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* ---- the page, as little of it as storm.js and traceRun touch ---- */
const nop = new Proxy(function () {}, { get: (t, k) => (k === Symbol.toPrimitive ? () => "" : nop), apply: () => nop });
const net = JSON.parse(fs.readFileSync(path.join(REPO, "data", "storm_network.json"), "utf8"));
let prefStore = {};
globalThis.window = globalThis;
globalThis.SBMM_DATA = { storm_network: net };
globalThis.L = nop;
globalThis.localStorage = { getItem: k => prefStore[k] || null, setItem: (k, v) => { prefStore[k] = v; } };
globalThis.esc = s => String(s);
globalThis.toast = msg => { globalThis.__toasts.push(msg); };
globalThis.__toasts = [];
globalThis.document = { getElementById: () => null };
T.dems();
const windows = [];
globalThis.SBMM = {
  elev: (x, y) => { const z = T.elev(x, y); return [z, ""]; },
  demAt: T.demAt,
  addLayerRow: () => ({ row: {} }),
  compute: {
    gridSpec: T.gridSpec,
    run: (kind, job) => {
      const r = C.runJob(kind, job).result;
      windows.push({ reason: r.reason, steps: r.steps, length_ft: r.length_ft, pipe_ft: r.pipe_ft,
                     n: r.n, exit: r.exit || null, zEnd_ft: r.zEnd_ft, end: Array.from(r.end),
                     conduits: (job.conduits || []).length });
      return { promise: Promise.resolve(r) };
    }
  },
  viewer3d: { isOpen: () => false }
};
vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "storm.js"), "utf8"), { filename: "storm.js" });
/* build() runs index(), computeRims() and computeMouths() first and then the
   map layers; the layers need the rest of the page and are not wanted here, so
   a throw after the model exists is expected and checked for */
try { SBMM.storm.build(); } catch (e) { /* the layer half */ }
if (!Object.keys(SBMM.storm.rims()).length || !SBMM.storm.nextOf("herman_pipe_s"))
  throw new Error("js/storm.js did not build its model");

const W = fs.readFileSync(path.join(REPO, "js", "water.js"), "utf8");
const cut = (from, to) => {
  const a = W.indexOf(from), b = W.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("js/water.js no longer has " + from);
  return W.slice(a, b);
};
const consts = ["const MIN_POND", "const PLATEAU_TOL", "const MAX_HOPS", "const HALF_FINE"]
  .map(k => { const a = W.indexOf(k); return W.slice(a, W.indexOf("\n", a)); }).join("\n");
const src = consts + "\n" + "function gridLabel(dem) { return dem.m.cell + \"-ft\"; }\n" +
  cut("  function decimate(a, n)", "  /* Run the kernel, following") +
  cut("  async function traceRun(x, y, opts)", "  /* the public entry point") +
  "\nreturn traceRun;";
const traceRun = new Function(src)();

const nodeXY = id => { const n = net.nodes.find(q => q.id === id); return [n.x, n.y]; };
const DROPS = [
  ["grate_8", nodeXY("grate_8")],
  ["frog_out", nodeXY("frog_out")],
  ["herman_wl", [6372119.56, 2127446.20]],
  ["herman_pipe_n_end", nodeXY("herman_pipe_n_end")],
  ["swale", [6371200.5, 2128674.5]],
  ["no_ground", [6370500.3, 2127000.7]],
  ["residential", [6370000.3, 2126250.7]],
  ["ne_hills", [6374800.2, 2129500.9]],
  ["north_slope", [6373000.4, 2130500.6]],
  ["site_west", [6369400.1, 2125600.3]],
];

const nanNull = v => (typeof v === "number" && Number.isNaN(v) ? null : v);
const results = {
  rims: SBMM.storm.rims(),
  mouths: SBMM.storm.mouths(),
  conduitsFor: SBMM.storm.conduitsFor([6371500, 2127000, 6374000, 2128500]),
  drops: []
};
for (const [name, xy] of DROPS) {
  for (const mode of ["on", "off", "broken"]) {
    if (mode === "broken" && name !== "grate_8") continue;
    prefStore = {};
    SBMM.storm.setEnabled(mode !== "off", true);
    if (mode === "broken") SBMM.storm.setStatus("road_drain_8_9", "broken", true);
    windows.length = 0;
    globalThis.__toasts = [];
    const R = await traceRun(xy[0], xy[1], { silent: true });
    results.drops.push({
      name, mode, x: xy[0], y: xy[1],
      pts: R ? R.pts.map(p => [nanNull(p[0]), nanNull(p[1])]) : null,
      props: R ? R.props : null,
      windows: windows.map(w => ({ ...w, zEnd_ft: nanNull(w.zEnd_ft), end: w.end.map(nanNull) })),
      toasts: globalThis.__toasts.slice()
    });
    if (mode === "broken") SBMM.storm.setStatus("road_drain_8_9", "assumed_working", true);
    const d = results.drops[results.drops.length - 1];
    console.log(name.padEnd(18), mode.padEnd(7), R ? (R.props.end.reason + " " + R.pts.length + " pts, "
      + R.props.length_ft + " ft + " + R.props.pipe_ft + " pipe, " + R.props.hops + " hops ["
      + R.props.grids + "] legs " + R.props.legs.map(l => l.id).join(",")) : "null " + d.toasts.join("; "));
  }
}
fs.writeFileSync(out, JSON.stringify(results, (k, v) => nanNull(v)));
console.log("wrote " + out);
