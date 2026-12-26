/* The JavaScript half of tests/pack.rs's canopy-stands identity test.

   js/compute.js is loaded the way test/kernels.mjs loads it
   (vm.runInThisContext; the WASM core is never initialised, so traceMask under
   the kernel is the pure-JavaScript reference). The canopy height model is
   decoded by test/lib/terrain.mjs (js/dem.js's own loop), and each area is run
   exactly as js/smartbound.js runStands runs it: the area's box clipped to the
   model, gridSpec(chm, box, 3), the area as the kernel's polygon, the
   settings' defaults; then each stand kept as runStands keeps it (ptsFrom, and
   its numbers rounded with toFixed). The defaults are read out of
   js/smartbound.js's own text, not restated.

     node v2/crates/sbmm-compute/tests/support/stands_ref.mjs /path/to/stands_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "stands_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

/* js/smartbound.js DEF.stands, as written there */
const SB = fs.readFileSync(path.join(REPO, "js", "smartbound.js"), "utf8");
const m1 = SB.match(/stands:\s*\{\s*thresh:\s*([\d.]+),\s*minArea:\s*([\d.]+),\s*closeR:\s*([\d.]+)\s*\}/);
if (!m1) throw new Error("js/smartbound.js no longer states DEF.stands the way this reads it");
const P = { thresh: +m1[1], minArea: +m1[2], closeR: +m1[3] };

/* js/smartbound.js ptsFrom */
function ptsFrom(coords, n) {
  const o = new Array(n);
  for (let i = 0; i < n; i++) o[i] = [coords[i * 2], coords[i * 2 + 1]];
  if (o.length > 3) {
    const a = o[0], b = o[o.length - 1];
    if (Math.abs(a[0] - b[0]) < 1e-6 && Math.abs(a[1] - b[1]) < 1e-6) o.pop();
  }
  return o;
}

const chm = T.loadDem("chm"), m = chm.m;
/* runStands, line for line, short of the store and the card */
function runStands(poly) {
  const xs = poly.map(p => p[0]), ys = poly.map(p => p[1]);
  const bbox = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  const cx0 = Math.max(bbox[0], m.x0), cy0 = Math.max(bbox[1], m.y0);
  const cx1 = Math.min(bbox[2], m.x0 + (m.w - 1) * m.cell), cy1 = Math.min(bbox[3], m.y0 + (m.h - 1) * m.cell);
  if (cx1 <= cx0 || cy1 <= cy0) return { error: "outside" };
  const g = T.gridSpec(chm, [cx0, cy0, cx1, cy1], 3);
  if (!g) return { error: "outside" };
  const flat = new Float64Array(poly.length * 2);
  poly.forEach((p, i) => { flat[i * 2] = p[0]; flat[i * 2 + 1] = p[1]; });
  const win = { i0: g.i0, j0: g.j0, sw: g.sw, sh: g.sh };
  const R = C.runJob("stands", { grid: g, poly: flat, thresh: P.thresh, minArea: P.minArea, closeR: P.closeR }).result;
  if (!R.stands.length) return { error: "none", window: win };
  const made = [];
  for (const s of R.stands) {
    const pts = ptsFrom(s.coords, s.nPts);
    if (pts.length < 3) continue;
    made.push({ pts, area_ft2: +s.cellArea.toFixed(0), area_ac: +(s.cellArea / 43560).toFixed(4),
                ring_area_ft2: +s.ringArea.toFixed(0),
                canopy_mean_ft: +s.meanH.toFixed(1), canopy_max_ft: +s.maxH.toFixed(1) });
  }
  return { window: win, stands: made, total_ac: R.totalArea / 43560, dropped: R.dropped };
}

/* three areas inside the mine window: a few hundred feet over trees, a small
   one, and one straddling the model's west edge; and one off the model */
const RINGS = [
  ["over trees, a few hundred feet across", [[6371200, 2129000], [6371700, 2129000], [6371760, 2129300], [6371450, 2129520], [6371180, 2129380]]],
  ["small", [[6371300, 2129100], [6371420, 2129100], [6371420, 2129220], [6371300, 2129220]]],
  ["straddling the model's west edge", [[6369900, 2129600], [6370400, 2129600], [6370400, 2130000], [6369900, 2130000]]],
  ["off the model", [[6368000, 2125000], [6368300, 2125000], [6368300, 2125300]]],
];
const cases = RINGS.map(([name, ring]) => {
  const r = runStands(ring);
  console.log("  " + name.padEnd(44) + (r.error ? "refused: " + r.error : r.stands.length + " stands, " + r.total_ac.toFixed(3) + " ac"));
  return Object.assign({ name, ring }, r);
});
fs.writeFileSync(out, JSON.stringify({ defaults: P, chm: m, cases }));
console.log("wrote " + out);
