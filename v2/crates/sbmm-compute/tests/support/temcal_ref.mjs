/* The JavaScript half of the TEM calibration identity test
   (tests/pack.rs `temcal_against_the_current_app`, ignored unless
   SBMM_JS_REF_TEMCAL names this script's output).

   The model is the current app's own: js/compute.js loaded the way
   test/kernels.mjs loads it, its `tem` kernel run at the app's job
   (test/kernels.mjs temAppJob, js/geophys.js jobFor) for each way of
   gridding. The calibration is the current app's own too: `calibrate()` and
   everything it calls (`bilin`, `layerAt`, `blendOf`, `layerViews`,
   `gridValue`, `bandsOfHole`, `median`, `quant`, `nearestSounding`) are cut
   out of js/geophys.js's text rather than restated, and run over the 2025
   borings' logs as SBMM.borelogs hands them over (data/borings_logs.json).

     node v2/crates/sbmm-compute/tests/support/temcal_ref.mjs /path/to/temcal_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const out = path.resolve(process.argv[2] || path.join(process.cwd(), "temcal_ref.json"));

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js", "compute.js"), "utf8"), { filename: "compute.js" });
const C = globalThis.SBMM_COMPUTE;

const cutOf = (text, file) => (from, to) => {
  const a = text.indexOf(from), b = text.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error(`${file} no longer has ${from}`);
  return text.slice(a, b);
};
const K = cutOf(fs.readFileSync(path.join(REPO, "test", "kernels.mjs"), "utf8"), "test/kernels.mjs");
const G = cutOf(fs.readFileSync(path.join(REPO, "js", "geophys.js"), "utf8"), "js/geophys.js");
const temAppJob = new Function("const TEM_FT = 3937 / 1200;\n" + K("function temAppJob(R, opts)", "let temRan") + "return temAppJob;")();

const Rp = JSON.parse(fs.readFileSync(path.join(REPO, "data", "tem2026.json"), "utf8"));
const logs = JSON.parse(fs.readFileSync(path.join(REPO, "data", "borings_logs.json"), "utf8"));

/* the current app's calibration, cut out of its module, over one model */
const make = new Function("R", "S", "D", "SBMM",
  "const data = () => D;\n" +
  "const NL = () => data().nl;\n" +
  "const midFt = l => (data().top_ft[l] + data().bot_ft[l]) / 2;\n" +
  "const dmax = () => data().bot_ft[data().nl - 1];\n" +
  G("function layerAt(d)", "\n") + "\n" +
  G("function bilin(f, nx, ny, gx, gy)", "\n  }\n") + "\n  }\n" +
  G("let views = null, viewsOf = null;", "  /* the property at a point") +
  G("function bandsOfHole(h)", "  function calibCsv()") +
  "return calibrate;");

const runs = [];
for (const [method, blend] of [["krig", true], ["krig", false], ["idw", true]]) {
  const R = C.runJob("tem", temAppJob(Rp, { method })).result;
  R.key = method;
  const calibrate = make(R, { blend }, Rp, { borelogs: { has: () => true, holes: () => logs.holes } });
  const c = calibrate();
  runs.push({ method, blend, holes: c.holes, classes: c.classes, threshold: c.threshold });
  const m = k => c.classes[k].median;
  console.log(`${method}${blend ? "" : " (no blend)"}: ${c.holes.length} holes; waste ${m("waste")}, native ${m("native")}, bedrock ${m("bedrock")}; ` +
    (c.threshold ? `waste ${c.threshold.dir} ${c.threshold.rho} at ${c.threshold.acc}` : "no threshold"));
}
fs.writeFileSync(out, JSON.stringify({ runs }));
console.log("wrote", out);
