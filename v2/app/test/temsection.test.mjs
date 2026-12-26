// The TEM model behind a fence's section, in node: node test/temsection.test.mjs
//
// The current app's own functions (js/geophys.js: bilin, layerAt, blendOf,
// layerViews, gridValue, the colour table, tRaw, tCol, colorOf, paintCanvas
// and sectionImage) are cut out of its source and run in a sandbox over a
// small model made by hand — a few nodes, a few layers, NaN inside it and an
// edge blanked — and the module is handed the same model. Then the model read
// anywhere (blend on and off), the colour of a value, and the section picture
// pixel for pixel. The current app's painter draws into a canvas; the sandbox
// hands it a stub canvas that keeps what `putImageData` was given, and those
// are the bytes compared. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { blendOf, colourOf, decodeGrid, gridValue, HYDRO, sectionLabel, sectionPixels, sectionScale, sectionSize } from "../src/temsection.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- the current app's functions, cut out of its source --------------------------
const SRC = fs.readFileSync(path.join(ROOT, "js/geophys.js"), "utf8");
const cut = (re, what) => { const m = SRC.match(re); if (!m) throw new Error(`not in js/geophys.js: ${what}`); return m[0] + "\n"; };
const fn = name => cut(new RegExp(`\\n  function ${name}\\([^)]*\\) \\{[\\s\\S]*?\\n  \\}`), name);
const one = (name, re) => cut(re, name);
const v1src = [
  one("CMAPS", /\n  const CMAPS = \{[\s\S]*?\n  \};/),
  one("PROP", /\n  const PROP = \{[\s\S]*?\n  \};/),
  one("NL", /\n  const NL = .*/),
  one("midFt", /\n  const midFt = .*/),
  one("dmax", /\n  const dmax = .*/),
  fn("layerAt"), fn("bilin"),
  "let LUT = null, lutKey = \"\";\n", fn("lut"),
  one("scale", /\n  const scale = .*/), fn("tRaw"), fn("tCol"), fn("colorOf"),
  one("supAlpha", /\n  const supAlpha = .*/), fn("paintCanvas"),
  "let views = null, viewsOf = null;\n", fn("layerViews"), fn("blendOf"), fn("gridValue"),
  one("gxOf", /\n  const gxOf = .*/),
  one("propArr", /\n  const propArr = .*/), one("toProp", /\n  const toProp = .*/),
  one("fmtV", /\n  const fmtV = [\s\S]*?;\n/),
  fn("sectionImage"),
].join("");

let lastCanvas = null;
const ctx = {
  console, Math, isFinite, Float32Array, Uint8Array, Int32Array,
  document: {
    createElement: () => {
      const cv = { width: 0, height: 0, put: null,
        getContext: () => ({ createImageData: (w, h) => ({ width: w, height: h, data: new Uint8ClampedArray(w * h * 4) }), putImageData: im => { cv.put = im; } }),
        toDataURL: () => "data:stub" };
      lastCanvas = cv;
      return cv;
    },
  },
};
vm.createContext(ctx);
vm.runInContext(`let R = null, S = null, range = null, D = null;
const data = () => D;
${v1src}
this.V1 = { set(r, s, rg, d) { R = r; S = s; range = rg; D = d; views = null; viewsOf = null; LUT = null; },
  gridValue, colorOf, sectionImage, blendOf };`, ctx);
const V1 = ctx.V1;

// ---- a model made by hand ------------------------------------------------------------
// 7 x 5 nodes at 10 ft from (1000, 2000), four layers; the east column blanked,
// two holes inside, a layer with a NaN of its own
const nx = 7, ny = 5, nl = 4, N = nx * ny;
const top_ft = [0, 5, 15, 40], bot_ft = [5, 15, 40, 90];
const log = new Float32Array(N * nl), surf = new Float32Array(N), mask = new Uint8Array(N);
for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
  const id = j * nx + i;
  const inside = i < nx - 1 && !(i === 2 && j === 3) && !(i === 4 && j === 1);
  mask[id] = inside ? 1 : 0;
  surf[id] = 1300 + 0.5 * i - 0.3 * j;
  for (let l = 0; l < nl; l++) log[l * N + id] = inside ? 0.6 + 0.35 * l + 0.08 * i - 0.05 * j + 0.1 * Math.sin(i * 1.3 + j * 0.7 + l) : NaN;
}
log[2 * N + 1 * nx + 1] = NaN; // a hole in one layer only
const b64 = a => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString("base64");
const answer = { nx, ny, x0: 1000, y0: 2000, dx: 10, nl, top_ft, bot_ft, method: "krig", surf: b64(surf), mask: b64(mask), log: b64(log) };
const M = decodeGrid(answer);
check("the worker's answer decodes to the model it was made from", M.log.length === N * nl && M.log.every((v, k) => Object.is(v, log[k]) || (isNaN(v) && isNaN(log[k]))) && M.mask.every((v, k) => v === mask[k]) && M.surf.every((v, k) => v === surf[k]));
const R1 = { nx, ny, x0: 1000, y0: 2000, dx: 10, log: M.log };
const D1 = { nl, top_ft, bot_ft };
const RANGE = [3.1, 140];
const S0 = { prop: "res", cmap: "hydro", rev: false, classes: 0, contours: true, nCont: 12 };

// a seeded generator, so a failure is the same failure next time
let seed = 12345;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const same = (a, b) => (isNaN(a) && isNaN(b)) || Math.abs(a - b) <= 1e-12;

// ---- the model anywhere ---------------------------------------------------------------
for (const blend of [true, false]) {
  V1.set(R1, { ...S0, blend }, { lo: RANGE[0], hi: RANGE[1] }, D1);
  let n = 0, worst = 0, nans = 0, miss = "";
  const depths = [0, 2.5, 4.99, 5, 9.99, 10, 12, 27.5, 39, 65, 89, 90, 120];
  for (let k = 0; k < 400; k++) {
    // off the grid now and then, onto nodes and edges now and then
    let gx = rnd() * (nx + 1) - 1, gy = rnd() * (ny + 1) - 1;
    if (k % 9 === 0) { gx = Math.round(gx); gy = Math.round(gy); }
    if (k % 13 === 0) gx = nx - 1;
    const d = k < depths.length * 4 ? depths[k % depths.length] : rnd() * 100;
    const a = V1.gridValue(R1.log, gx, gy, d), b = gridValue(M, gx, gy, d, blend);
    n++;
    if (isNaN(a)) nans++;
    if (!same(a, b)) { if (!miss) miss = `at (${gx}, ${gy}) ${d} ft: ${a} against ${b}`; worst = Infinity; }
    else if (!isNaN(a)) worst = Math.max(worst, Math.abs(a - b));
  }
  check(`the model read anywhere is the current app's, blend ${blend ? "on" : "off"}: ${n} points and depths to 1e-12 (${nans} with no value)`, worst <= 1e-12 && nans > 10 && nans < n - 50, miss);
  const bo = [0, 2.4, 2.5, 6, 10, 27.5, 30, 65, 70, 100].map(d => JSON.stringify(V1.blendOf(d)) === JSON.stringify(blendOf(M, d, blend)));
  check(`which layers a depth is read from is the current app's, blend ${blend ? "on" : "off"}`, bo.every(Boolean));
}

// ---- the colour of a value ------------------------------------------------------------
V1.set(R1, { ...S0, blend: true }, { lo: RANGE[0], hi: RANGE[1] }, D1);
let cOk = 0, cN = 0, cMiss = "";
const vals = [NaN, -1, 0, 1e-3, 1, 3.1, 3.2, 10, 39.9, 100, 140, 141, 1e4, Infinity];
for (let k = 0; k < 600; k++) vals.push(10 ** (rnd() * 3.5 - 0.5));
for (const v of vals) {
  const a = V1.colorOf(v), c = colourOf(v, RANGE), b = c ? `rgb(${c[0]},${c[1]},${c[2]})` : null;
  cN++;
  if (a === b) cOk++; else if (!cMiss) cMiss = `${v}: ${a} against ${b}`;
}
check(`the colour of a resistivity is the current app's on the slice's scale: ${cN} values`, cOk === cN, cMiss);
check("the two ends of the range are the colour map's two ends", JSON.stringify(colourOf(3.1, RANGE)) === "[27,42,143]" && JSON.stringify(colourOf(140, RANGE)) === "[111,42,140]");

// ---- the section picture --------------------------------------------------------------
// a ground profile across the model and out past its blanked east edge, with a
// break in it (no ground) and a sample off the grid altogether
const profile = n => {
  const out = [];
  for (let k = 0; k < n; k++) {
    const s = k / (n - 1);
    const x = 995 + s * 75, y = 2004 + s * 30;
    const z = k % 17 === 5 ? NaN : 1302 + 4 * Math.sin(s * 5);
    out.push({ sta: s * 80, x, y, z });
  }
  return out;
};
const cases = [
  { name: "a short profile, blended", g: profile(37), zTop: 1310, zBot: 1180, blend: true },
  { name: "a short profile, layer by layer", g: profile(37), zTop: 1310, zBot: 1180, blend: false },
  { name: "a long profile (more samples than columns)", g: profile(700), zTop: 1320, zBot: 1150, blend: true },
  { name: "a window that ends above the deepest layer", g: profile(90), zTop: 1306, zBot: 1260, blend: true },
];
for (const c of cases) {
  V1.set(R1, { ...S0, blend: c.blend }, { lo: RANGE[0], hi: RANGE[1] }, D1);
  lastCanvas = null;
  const ref = V1.sectionImage(c.g, c.zTop, c.zBot);
  const { w, h } = sectionSize(c.g);
  const got = sectionPixels(M, c.g, c.zTop, c.zBot, w, h, { blend: c.blend, range: RANGE });
  const put = lastCanvas && lastCanvas.put;
  let diff = -1, opaque = 0, clear = 0;
  if (put && got && got.rgba && put.width === got.w && put.height === got.h) {
    diff = 0;
    for (let i = 0; i < got.rgba.length; i++) if (got.rgba[i] !== put.data[i]) diff++;
    for (let i = 3; i < got.rgba.length; i += 4) got.rgba[i] ? opaque++ : clear++;
  }
  check(`${c.name}: pixel for pixel the current app's (${got?.w} x ${got?.h})`, diff === 0 && opaque > 100 && clear > 100, `differing bytes ${diff}, opaque ${opaque}, transparent ${clear}`);
  check(`${c.name}: the share of columns the model reaches is the current app's`, ref && got && ref.covered === got.covered && got.covered > 0 && got.covered < 1, `${ref?.covered} against ${got?.covered}`);
  check(`${c.name}: the label is the current app's`, ref && ref.label.trim() === sectionLabel(RANGE), `${ref?.label} against ${sectionLabel(RANGE)}`);
}
// outside the model, and what is no section at all
V1.set(R1, { ...S0, blend: true }, { lo: RANGE[0], hi: RANGE[1] }, D1);
const away = profile(20).map(q => ({ ...q, x: q.x + 5000 }));
const r1 = V1.sectionImage(away, 1310, 1200), g1 = sectionPixels(M, away, 1310, 1200, 20, 220, { blend: true, range: RANGE });
check("a fence outside the model: no picture and nothing covered, as the current app says", r1 && r1.url === null && r1.covered === 0 && g1 && g1.rgba === null && g1.covered === 0);
check("a profile of one sample, or a window upside down, is no section, as the current app says", V1.sectionImage(profile(1), 1310, 1200) === null && sectionPixels(M, profile(1), 1310, 1200, 2, 220, { blend: true, range: RANGE }) === null && V1.sectionImage(profile(10), 1200, 1310) === null && sectionPixels(M, profile(10), 1200, 1310, 10, 220, { blend: true, range: RANGE }) === null);
check("the size is the current app's: a column a sample, 480 at most, 220 rows", JSON.stringify(sectionSize(profile(37))) === '{"w":37,"h":220}' && JSON.stringify(sectionSize(profile(700))) === '{"w":480,"h":220}');

// the scale the drawing sets under the section: the picture's own colours, and the value its middle colour is
{
  const sc = sectionScale([4, 48]), mid = Math.sqrt(4 * 48);
  // (a colour of the 256-step table against a stop of the map: within a step of each channel)
  const near = (c, hex) => c.every((v, i) => Math.abs(v - parseInt(hex.slice(1 + i * 2, 3 + i * 2), 16)) <= 2);
  const [a, m, b] = [colourOf(4, [4, 48]), colourOf(mid, [4, 48]), colourOf(48, [4, 48])];
  check("the scale under a section: the slice's colours end to end, its two ends and the value at its middle (the geometric mean of a log scale)",
    sc.stops === HYDRO && sc.ends.join() === "4.00,48.0" && sc.mid === "13.9" && sc.unit === "Ω·m" && near(a, HYDRO[0]) && near(b, HYDRO.at(-1)) && near(m, HYDRO[5]), `${sc.ends[0]} · ${sc.mid} · ${sc.ends[1]} ${sc.unit}; the middle colour ${m}`);
}

console.log(bad ? `${bad} failed` : "all passed");
process.exit(bad ? 1 : 0);
