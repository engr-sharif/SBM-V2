/* The JavaScript half of tests/pack.rs's volume identity test.

   Run with the app's own code: js/tools.js's buildVolumeJob, baseLabel and
   RANGE_METHODS cut out of the file's own text (so the job is the one the
   card builds, base by base, and the range is the one its "range" button
   runs), over js/util.js's samplePerimeter / polyArea / sig2, the vendored
   d3-delaunay, and js/compute.js's volume kernel loaded the way
   test/kernels.mjs loads it (the pure-JavaScript reference).

   For two areas — Pile 1 as traced from Fig 2 (the golden number) and Lot 13's
   limit of excavation — it writes each base's fill and cut, the card's
   printed numbers and base label, the five range methods and their low /
   best / high, and a checksum of the cut/fill grid (its cells, and their sum).

     node v2/crates/sbmm-compute/tests/support/volume_ref.mjs /path/to/volume_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const T = await import(pathToFileURL(path.join(REPO, "test", "lib", "terrain.mjs")).href);
const out = process.argv[2] || path.join(process.cwd(), "volume_ref.json");

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;
vm.runInThisContext(fs.readFileSync(path.join(REPO, "vendor", "d3-delaunay.min.js"), "utf8"), { filename: "d3-delaunay.min.js" });

/* a top-level declaration cut out of a file's text, by the line it opens on and
   the first line after it that closes it at the same indent */
function cut(file, open, close) {
  const src = fs.readFileSync(path.join(REPO, file), "utf8").split("\n");
  const i = src.findIndex(l => l.startsWith(open));
  if (i < 0) throw new Error(`${file}: no "${open}"`);
  // a declaration on one line closes on it
  const j = src[i].trimEnd().endsWith(";") ? i : src.findIndex((l, k) => k > i && l.startsWith(close));
  return src.slice(i, j + 1).join("\n");
}
const utilSrc = [
  cut("js/util.js", "const dist2d", ""),
  cut("js/util.js", "function polyArea", "}"),
  cut("js/util.js", "function samplePerimeter", "}"),
  cut("js/util.js", "const sig2", "};"),
  cut("js/util.js", "const fmt =", "  v.toLocaleString"),
].join("\n");
const toolsSrc = [
  cut("js/tools.js", "  function buildVolumeJob(", "  }"),
  cut("js/tools.js", "  function baseLabel(", "  }"),
  cut("js/tools.js", "  const RANGE_METHODS", "  ];"),
].join("\n");

const STACK = T.dems();
globalThis.SBMM = {
  elev: (x, y) => [T.elev(x, y), ""],
  demForBox: T.demForBox,
  demSite: STACK[STACK.length - 1],
  compute: { gridsFor: T.gridsFor },
};
const V1 = new Function(`${utilSrc}\n${toolsSrc}\nreturn { buildVolumeJob, baseLabel, RANGE_METHODS, sig2 };`)();

function run(pts, opts) {
  const f = { pts, props: {} };
  const built = V1.buildVolumeJob(f, opts);
  if (!built) return null;
  const R = C.runJob("volume", built.job).result;
  let n = 0, sum = 0;
  for (const h of R.hGrid) if (!Number.isNaN(h)) { n++; sum += h; }
  const fill = R.fill / 27, cut = R.cut / 27;
  return {
    opts, fill_yd3: fill, cut_yd3: cut, net_yd3: fill - cut,
    printed: [V1.sig2(fill), V1.sig2(cut), V1.sig2(fill - cut)],
    label: V1.baseLabel(built.baseMode, built.fixedZ),
    fixed_z: built.fixedZ == null ? null : built.fixedZ,
    step: built.step, nx: built.nx, ny: built.ny, cells: n, h_sum: sum, hmax: R.hmax, hmin: R.hmin,
  };
}

const piles = T.readJSON("data/piles.json");
const gis = T.readJSON("data/design_gis.json");
const areas = [
  { name: "Pile 1 (Fig 2)", ring: piles.find(p => p.name === "Pile 1 (Fig 2)").ring },
  { name: "Lot 13 limit of excavation", ring: gis.features.find(f => f.properties.layer === "exc" && f.properties.area === "Lot 13").geometry.coordinates[0] },
];
const res = [];
for (const a of areas) {
  const pts = a.ring.map(p => [p[0], p[1]]);
  const tin = run(pts, { baseMode: "tin" });
  // a fixed base at the mean of its edge (some ground above it, some below), and one 50 ft over all of it
  const zs = pts.map(p => T.elev(p[0], p[1])).filter(z => !Number.isNaN(z));
  const mid = Math.round(zs.reduce((s, z) => s + z, 0) / zs.length);
  const over = Math.ceil(Math.max(...zs)) + 50;
  const bases = {
    tin,
    plane: run(pts, { baseMode: "plane" }),
    lowest: run(pts, { baseMode: "lowest" }),
    fixed_mid: run(pts, { baseMode: "fixed", fixedZ: mid }),
    fixed_over: run(pts, { baseMode: "fixed", fixedZ: over }),
  };
  const methods = V1.RANGE_METHODS.map(m => ({ ...run(pts, m.opts), label: m.label, best: !!m.best })).filter(m => Number.isFinite(m.fill_yd3));
  const fills = methods.map(m => m.fill_yd3);
  const best = (methods.find(m => m.best) || methods[0]).fill_yd3;
  res.push({
    name: a.name, ring: pts, bases, fixed: { mid, over },
    range: { methods, low_yd3: Math.min(...fills), best_yd3: best, high_yd3: Math.max(...fills), printed: [V1.sig2(Math.min(...fills)), V1.sig2(best), V1.sig2(Math.max(...fills))] },
  });
  console.log(`${a.name}: ${Object.entries(bases).map(([k, b]) => `${k} ${b.fill_yd3.toFixed(1)}/${b.cut_yd3.toFixed(1)}`).join(" · ")} · range ${res.at(-1).range.printed.join(" / ")}`);
}
fs.writeFileSync(out, JSON.stringify({ areas: res }, null, 1));
console.log(`wrote ${out}`);
