/* The JavaScript half of tests/js_identity.rs: the same jobs that test runs —
   a volume from four bases, contours, a drop of water with and without the
   drains, the fill and the drainage map — through js/compute.js itself (the
   pure-JavaScript reference, no WASM core installed), built the way
   test/kernels.mjs builds them. Every output goes to one JSON file, NaN as null.

     node v2/crates/sbmm-kernels/tests/support/compute_ref.mjs /path/to/compute_ref.json

   v2/identity.sh runs this and every other reference beside it. */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath, pathToFileURL } from "node:url";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..", "..");
const OUT = process.argv[2] || path.join(process.cwd(), "compute_ref.json");
const T = await import(pathToFileURL(path.join(REPO, "test/lib/terrain.mjs")).href);

vm.runInThisContext(fs.readFileSync(path.join(REPO, "js/compute.js"), "utf8"));
const C = globalThis.SBMM_COMPUTE;
if (C.wasmBackend() !== "js") throw new Error("expected the JavaScript backend");
vm.runInThisContext(fs.readFileSync(path.join(REPO, "vendor/d3-delaunay.min.js"), "utf8"));
const Delaunay = globalThis.d3.Delaunay;

const arr = a => Array.from(a, v => (Number.isNaN(v) ? null : v));
const out = {};

// ---- volume: Pile 1, built as test/kernels.mjs buildVolumeJob builds it ----
const dist2d = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
function samplePerimeter(p, step) {
  const o = [];
  for (let i = 0; i < p.length; i++) {
    const a = p[i], b = p[(i + 1) % p.length], d = dist2d(a, b), n = Math.max(1, Math.round(d / step));
    for (let k = 0; k < n; k++) o.push([a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n]);
  }
  return o;
}
function buildVolumeJob(pts, baseMode, perimMul) {
  const bxs = pts.map(p => p[0]), bys = pts.map(p => p[1]);
  const dem = T.demForBox([Math.min(...bxs), Math.min(...bys), Math.max(...bxs), Math.max(...bys)]) || T.loadDem("dem_site");
  const bboxCells = s => ((Math.max(...bxs) - Math.min(...bxs)) / s) * ((Math.max(...bys) - Math.min(...bys)) / s);
  let step = dem.m.cell;
  while (bboxCells(step) > 400000) step *= 2;
  const per = samplePerimeter(pts, Math.max(1, step * perimMul)).map(p => [p[0], p[1], T.elev(p[0], p[1])]).filter(p => !isNaN(p[2]));
  let fixedZ = null;
  if (baseMode === "lowest") fixedZ = Math.min(...per.map(p => p[2]));
  const bx0 = Math.min(...bxs), bx1 = Math.max(...bxs), by0 = Math.min(...bys), by1 = Math.max(...bys);
  const nx = Math.max(1, Math.floor((bx1 - bx0) / step)), ny = Math.max(1, Math.floor((by1 - by0) / step));
  const poly = new Float64Array(pts.length * 2);
  pts.forEach((p, i) => { poly[i * 2] = p[0]; poly[i * 2 + 1] = p[1]; });
  const perim = new Float64Array(per.length * 3);
  per.forEach((p, i) => { perim[i * 3] = p[0]; perim[i * 3 + 1] = p[1]; perim[i * 3 + 2] = p[2]; });
  let tri = null;
  if (baseMode === "tin") tri = new Uint32Array(Delaunay.from(per, p => p[0], p => p[1]).triangles);
  const grids = T.gridsFor([bx0, by0, bx1, by1]);
  return { poly, perim, tri, baseMode, fixedZ, dgrid: null, step, bx0, by0, nx, ny, grids };
}
const piles = T.readJSON("data/piles.json");
const ring = piles.find(p => p.name === "Pile 1 (Fig 2)").ring;
out.volume = {};
for (const [tag, mode, mul] of [["tin", "tin", 1], ["tin4", "tin", 4], ["plane", "plane", 1], ["lowest", "lowest", 1]]) {
  const job = buildVolumeJob(ring, mode, mul);
  const R = C.runJob("volume", job).result;
  out.volume[tag] = { perim: arr(job.perim), tri: job.tri ? Array.from(job.tri) : null,
    fill: R.fill, cut: R.cut, n: R.n, hmax: R.hmax, hmin: R.hmin, hsum: R.hsum, zmin: R.zmin, zmax: R.zmax,
    hGrid: arr(R.hGrid) };
}

// ---- contours: the cone, and the mine-area window of the 2-ft site grid ----
const cone = T.synthGrid(0, 0, 1, 801, 801, (x, y) => {
  const d = Math.hypot(x - 400.5, y - 400.5);
  return d <= 400 ? 100 - 100 * d / 400 : NaN;
});
const pack = R => ({ levels: arr(R.levels), offsets: Array.from(R.offsets), coords: arr(R.coords), truncated: R.truncated });
out.contours = { cone: pack(C.runJob("contours", { grid: cone, interval: 10, stride: 1, maxPts: 500000 }).result) };
const site = T.loadDem("dem_site"), abp = T.loadDem("dem_abp");
const mineBox = [abp.m.x0, abp.m.y0, abp.m.x0 + (abp.m.w - 1) * abp.m.cell, abp.m.y0 + (abp.m.h - 1) * abp.m.cell];
const mineWin = T.gridSpec(site, mineBox, 0);
out.contours.mine = pack(C.runJob("contours", { grid: mineWin, interval: 10, stride: 5, maxPts: 500000 }).result);
// a 2-ft interval over the same window at stride 1: many more levels and lines
out.contours.mine2 = pack(C.runJob("contours", { grid: mineWin, interval: 2, stride: 1, maxPts: 2000000 }).result);

// ---- flowpath ----
const packFp = R => ({ pts: arr(R.pts), n: R.n, length_ft: R.length_ft, lengthRaw_ft: R.lengthRaw_ft,
  fall_ft: Number.isNaN(R.fall_ft) ? null : R.fall_ft, reason: R.reason, end: arr(R.end),
  zEnd_ft: R.zEnd_ft, exit: R.exit, steps: R.steps, pipe_ft: R.pipe_ft,
  legs: R.legs.map(l => ({ id: l.id, seg: l.seg, at: l.at, length_ft: l.length_ft, from: l.from, to: l.to })),
  ponds: R.ponds.map(p => ({ level: p.level, depth_ft: p.depth_ft, cells: p.cells, area_ft2: p.area_ft2,
    volume_ft3: p.volume_ft3, entry: p.entry, outlet: p.outlet, via: p.via,
    rings: p.rings })) });
const D = T.readJSON("test/fixtures/drop_ref.json").swale.drop;
const swale = T.gridSpec(abp, [D[0] - 700, D[1] - 700, D[0] + 700, D[1] + 700], 0);
out.flowpath = {
  swale: packFp(C.runJob("flowpath", { grid: swale, x: D[0] - 0.5, y: D[1] - 0.5 }).result),
  swaleRaw: packFp(C.runJob("flowpath", { grid: swale, x: D[0] - 0.5, y: D[1] - 0.5, simplifyFt: 0 }).result),
  chain: packFp(C.runJob("flowpath", { grid: swale, x: 6371600 - 0.5, y: 2128900 - 0.5 }).result),
};
// the Herman impoundment ring, as a blocked water body
const gis = T.readJSON("data/design_gis.json");
const hring = gis.features.find(f => f.properties && f.properties.layer === "water" && f.properties.name === "Herman Impoundment").geometry.coordinates[0];
const rxs = hring.map(p => p[0]), rys = hring.map(p => p[1]);
const herman = T.gridSpec(site, [Math.min(...rxs) - 800, Math.min(...rys) - 800, Math.max(...rxs) + 800, Math.max(...rys) + 800], 0);
const href = T.readJSON("test/fixtures/herman_ref.json");
out.flowpath.route = packFp(C.runJob("flowpath", { grid: herman, x: href.primary.next[0], y: href.primary.next[1], blockRing: hring }).result);

// the §6.8 drop with the storm network: the first window of js/water.js
// traceRun, the conduit list as test/kernels.mjs stormModel builds it
const NET = T.readJSON("data/storm_network.json");
const byId = Object.fromEntries(NET.nodes.map(n => [n.id, n]));
const rims = {};
for (const n of NET.nodes) { const z = T.elev(n.x, n.y); rims[n.id] = Number.isNaN(z) ? null : +z.toFixed(2); }
const nextOf = {};
for (const c of NET.conduits) { const nx = NET.conduits.find(q => q.from === c.to && q.id !== c.id); nextOf[c.id] = nx ? nx.id : null; }
const rimFor = id => byId[id].invert_ft != null ? byId[id].invert_ft : rims[id];
const mouths = {};
for (const n of NET.nodes) {
  if (n.invert_ft == null) continue;
  const dem = T.demAt(n.x, n.y); if (!dem) continue;
  const gz = dem.at(n.x, n.y);
  if (Number.isNaN(gz) || gz <= n.invert_ft + 1e-9) continue;
  const m = dem.m, cell = m.cell, rc = Math.ceil(30 / cell);
  const i0 = Math.round((n.x - m.x0) / cell), j0 = Math.round((n.y - m.y0) / cell);
  let best = null, bd = Infinity;
  for (let j = j0 - rc; j <= j0 + rc; j++) {
    if (j < 0 || j >= m.h) continue;
    for (let i = i0 - rc; i <= i0 + rc; i++) {
      if (i < 0 || i >= m.w) continue;
      const z = dem.atGrid(i, j);
      if (Number.isNaN(z) || z > n.invert_ft) continue;
      const x = m.x0 + i * cell, y = m.y0 + j * cell, d = Math.hypot(x - n.x, y - n.y);
      if (d > 30 || d >= bd) continue;
      bd = d; best = { x, y, moved: +d.toFixed(1) };
    }
  }
  mouths[n.id] = best || { x: n.x, y: n.y, moved: null };
}
const WL = [6372119.56, 2127446.20];
const wdem = T.demAt(WL[0], WL[1]);
const half = wdem.m.cell <= 1.0 ? 700 : 1400;
const win = [WL[0] - half, WL[1] - half, WL[0] + half, WL[1] + half];
const wgrid = T.gridSpec(wdem, win, 0);
const cds = NET.conduits.filter(c => { const a = byId[c.from]; return a.x >= win[0] && a.x <= win[2] && a.y >= win[1] && a.y <= win[3]; })
  .map(c => { const a = byId[c.from], mo = mouths[c.from], use = (mo && mo.moved != null) ? mo : null;
    return { id: c.id, ix: use ? use.x : a.x, iy: use ? use.y : a.y, rim: rimFor(c.from), ox: byId[c.to].x, oy: byId[c.to].y, len: c.length_ft, next: nextOf[c.id] }; });
out.flowpath.storm = packFp(C.runJob("flowpath", { grid: wgrid, x: WL[0], y: WL[1], conduits: cds, captureFt: 3 }).result);
out.flowpath.stormJob = { dem: wdem === abp ? "dem_abp" : (wdem === site ? "dem_site" : "dem_res"), win, x: WL[0], y: WL[1], conduits: cds };

// ---- fill over the Herman window, without sinks
{
  const F = C.fillDem(herman.z, herman.sw, herman.sh);
  // a digest rather than 2 M values: the sum and the count of each class
  let s = 0, nn = 0; for (const v of F) if (!Number.isNaN(v)) { s += v; nn++; }
  out.fill = { sum: s, count: nn, sample: arr(F.subarray(1000000, 1000200)) };
}

// ---- drainage over the Herman window ----
{
  const t0 = Date.now();
  const R = C.runJob("drainage", { grid: herman }).result;
  out.drainage = { ms: Date.now() - t0, surveyed: R.surveyedCells, pondsTotal: R.pondsTotal, loops: R.loops,
    flats: R.flats, pondSinks: R.pondSinks, labels: Array.from(R.labels), first: Array.from(R.first),
    sinks: R.sinks.map(s => ({ label: s.label, kind: s.kind, cells: s.cells, x: s.x, y: s.y, longest_ft: s.longest_ft,
      rings: s.rings, path: s.path })),
    ponds: R.ponds.map(p => ({ label: p.label, id: p.id, level: p.level, cells: p.cells, volume_ft3: p.volume_ft3,
      contributing_cells: p.contributing_cells, rings: p.rings, contributing_rings: p.contributing_rings })) };
}
fs.writeFileSync(OUT, JSON.stringify(out));
console.log("wrote", OUT, (fs.statSync(OUT).size / 1e6).toFixed(1), "MB");
