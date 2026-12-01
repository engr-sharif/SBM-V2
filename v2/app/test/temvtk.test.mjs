// The TEM model as a VTK file, in node: node test/temvtk.test.mjs
//
// The file is the current app's (js/temexport.js `vtk`, which `modelVtk`
// downloads). That file is loaded here in a vm sandbox with the model module
// (SBMM.geophys) stubbed to hand it a model, and the port must write the same
// file, byte for byte: on a small model made by hand (three layers, a mask
// with holes, a sloping ground, values missing inside the mask, a negative
// ground and a value at the edge of what the precision rounds), and on the
// real one — the current app's `tem` kernel (js/compute.js) run over
// data/tem2026.json with the app's own job (js/geophys.js jobFor, as
// test/kernels.mjs temAppJob restates it). The file's own arithmetic is read
// back as well. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { METHOD_NAME, modelVtk } from "../src/temvtk.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- the current app's writer, with the model module stubbed
const EXPORT = fs.readFileSync(path.join(ROOT, "js/temexport.js"), "utf8");
function jsVtk(R, D, method) {
  const SBMM = { geophys: { result: () => R, methodName: () => method } };
  const ctx = { SBMM, window: { SBMM_DATA: { tem2026: D } }, SBMM_DATA: { tem2026: D }, console };
  vm.createContext(ctx);
  vm.runInContext(EXPORT, ctx, { filename: "temexport.js" });
  return ctx.SBMM.temexport.vtk();
}
// where the first difference is, if there is one
const firstDiff = (a, b) => {
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return i === a.length && i === b.length ? "" : `at ${i}: ${JSON.stringify(a.slice(Math.max(0, i - 20), i + 20))} / ${JSON.stringify(b.slice(Math.max(0, i - 20), i + 20))}`;
};

// ---- a small model made by hand: 4 x 3 nodes, three layers
const nx = 4, ny = 3, nl = 3, N = nx * ny;
const surf = new Float32Array(N), mask = new Uint8Array(N), log = new Float32Array(N * nl);
for (let id = 0; id < N; id++) {
  const i = id % nx, j = Math.floor(id / nx);
  surf[id] = 1320.37 - 3.13 * i + 1.71 * j + (id === 5 ? -1400 : 0);
  mask[id] = id === 1 || id === 6 || id === 11 ? 0 : id === 7 ? 3 : 1;
  for (let l = 0; l < nl; l++) log[l * N + id] = 0.5 + 0.37 * l + 0.011 * id;
}
log[0 * N + 4] = NaN; log[2 * N + 9] = NaN; log[1 * N + 3] = Math.log10(1.00005); log[2 * N + 0] = -0.000049; log[1 * N + 10] = 4.99999;
const small = { nx, ny, nl, x0: 6370001.005, y0: 2127999.995, dx: 20, top_ft: [0, 6.5616, 15.75], bot_ft: [6.5616, 15.75, 120.3], surf, mask, log };
const R = { nx, ny, x0: small.x0, y0: small.y0, dx: small.dx, surf, mask, log };
const D = { nl, top_ft: small.top_ft, bot_ft: small.bot_ft };
const mine = modelVtk(small, METHOD_NAME.idw), theirs = jsVtk(R, D, "Inverse distance");
check("a small model made by hand is written as the current app writes it, byte for byte", mine === theirs && mine.length > 0, firstDiff(mine, theirs));

// its own arithmetic
const lines = mine.split("\n");
check("the header says a structured grid of 4 x 3 x 3 with 36 points in double precision, and the method", lines[0] === "# vtk DataFile Version 3.0" && /; Inverse distance; EPSG:6418 ftUS/.test(lines[1]) && lines[2] === "ASCII" && lines[3] === "DATASET STRUCTURED_GRID" && lines[4] === "DIMENSIONS 4 3 3" && lines[5] === "POINTS 36 double", lines.slice(0, 6).join(" | "));
const pts = lines.slice(6, 6 + 36).map(s => s.split(" ").map(Number));
const mid2 = (120.3 + 15.75) / 2;
check("the first point is the first node of the DEEPEST layer, at its mid-depth under the ground (6370001.005 is written 6370001.00: its double is just under)", pts[0][0] === 6370001 && pts[0][1] === 2128000 && Math.abs(pts[0][2] - (surf[0] - mid2)) <= 0.005, lines[6]);
check("the elevation rises with k and the nodes run east first", pts[12][2] > pts[0][2] && pts[24][2] > pts[12][2] && pts[1][0] - pts[0][0] === 20 && pts[4][1] - pts[0][1] === 20);
check("the point data follow, five values a point", lines[42] === "POINT_DATA 36" && mine.match(/^SCALARS /gm).join() === "SCALARS ,SCALARS ,SCALARS ,SCALARS ,SCALARS " && /SCALARS valid int 1/.test(mine));
const block = name => { const k = lines.indexOf(`SCALARS ${name} ${name === "layer" || name === "valid" ? "int" : "float"} 1`); return lines.slice(k + 2, k + 2 + nl).map(r => r.split(" ")); };
const valid = block("valid"), res = block("resistivity_ohm_m"), lg = block("log10_resistivity");
check("outside the mask or where the model has no value, valid is 0, the resistivity -1 and its log10 -9", valid[2][1] === "0" && res[2][1] === "-1" && lg[2][1] === "-9" && valid[2][4] === "0" && valid[0][9] === "0" && valid[1][4] === "1" && valid[0][7] === "1", valid.map(r => r.join("")).join(" "));
check("the resistivity has five figures, the log10 four places, the layer counts from 1, deepest first", res[1][3] === "1" && lg[0][0] === "-0.0000" && res[0][0] === "0.99989" && block("layer")[0][0] === "3" && block("depth_ft")[2][0] === "3.28", `${res[1][3]} ${lg[0][0]} ${res[0][0]}`);
check("a model made of nothing is still a file of headers", modelVtk({ ...small, nx: 0, ny: 0, surf: [], mask: [], log: [] }) === jsVtk({ ...R, nx: 0, ny: 0, surf: [], mask: [], log: [] }, D, ""));

// ---- the real model
vm.runInThisContext(fs.readFileSync(path.join(ROOT, "js/compute.js"), "utf8"), { filename: "compute.js" });
const K = fs.readFileSync(path.join(ROOT, "test/kernels.mjs"), "utf8");
const a = K.indexOf("function temAppJob(R, opts)"), b = K.indexOf("let temRan", a);
if (a < 0 || b < 0) throw new Error("test/kernels.mjs no longer has temAppJob");
const temAppJob = new Function("const TEM_FT = 3937 / 1200;\n" + K.slice(a, b) + "\nreturn temAppJob;")();
const T = JSON.parse(fs.readFileSync(path.join(ROOT, "data/tem2026.json"), "utf8"));
for (const method of ["krig", "nn"]) {
  const t0 = Date.now();
  const G = globalThis.SBMM_COMPUTE.runJob("tem", temAppJob(T, { method })).result;
  const model = { nx: G.nx, ny: G.ny, nl: T.nl, x0: G.x0, y0: G.y0, dx: G.dx, top_ft: T.top_ft, bot_ft: T.bot_ft, surf: G.surf, mask: G.mask, log: G.log };
  const m = modelVtk(model, METHOD_NAME[G.method]), j = jsVtk(G, T, METHOD_NAME[G.method]);
  const n = G.nx * G.ny * T.nl, L = m.split("\n");
  const have = (L[L.indexOf("SCALARS valid int 1") + 2] ?? "").split(" ").filter(v => v === "1").length;
  check(`the real model, ${METHOD_NAME[G.method].toLowerCase()} at ${G.dx} ft, is the current app's file byte for byte (${G.nx} x ${G.ny} x ${T.nl}, ${(m.length / 1e6).toFixed(1)} MB, ${Date.now() - t0} ms)`, m === j, firstDiff(m, j));
  check(`  its header and point count are the grid's, the first point the deepest layer's, ${have} of the deepest layer's nodes valid`, L[4] === `DIMENSIONS ${G.nx} ${G.ny} ${T.nl}` && L[5] === `POINTS ${n} double` && L[6 + n] === `POINT_DATA ${n}` && Number(L[6].split(" ")[2]) === Number((G.surf[0] - (T.top_ft[T.nl - 1] + T.bot_ft[T.nl - 1]) / 2).toFixed(2)) && have > 0, L[6]);
}

process.exit(bad ? 1 : 0);
