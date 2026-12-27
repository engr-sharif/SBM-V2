// The relief behind the password (src/login.ts), cut from the site's own lidar.
//
//   node v2/app/tools/relief.mjs        writes v2/app/src/login.relief.ts
//
// Two grids of heights, row 0 south, node (i, j) at (x0 + i*cell, y0 + j*cell) in State Plane feet:
//
//   site    the surveyor's 2-ft bare-earth lidar (data/dem_site), averaged; where that has no ground, the public USGS
//           elevations the app's surroundings are made of (data/world), so that the shore and the hills go on
//   world   those same USGS elevations out to the mountains across the lake
//
// Each node is a height in steps and what it is: surveyed or not, and which water. The heights are told by their
// differences from the three neighbours before them, which is nearly nothing on ground this smooth, and deflated.
// This is a picture of the site for one page. No number in the app is read from it.

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
import { decodePNG } from "../../../test/lib/png.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const at = f => path.join(ROOT, f);
const json = f => JSON.parse(fs.readFileSync(at(f), "utf8"));

// ---- what it is cut from ----
const M = json("data/dem_site.json");
const png = decodePNG(fs.readFileSync(at("data/dem_site.png")));
const dem = (i, j) => { const o = ((M.h - 1 - j) * M.w + i) * png.channels, v = png.data[o] * 256 + png.data[o + 1]; return v ? M.zmin + (v - 1) * M.step : NaN; };

const W = json("data/world/world.json");
const grid = g => {
  const b = zlib.inflateSync(fs.readFileSync(at("data/world/" + g.elev_file)));
  const v = new Uint16Array(b.buffer, b.byteOffset, b.length >> 1), { w, h } = g.nodes;
  const z = (i, j) => g.zmin + (v[Math.min(h - 1, Math.max(0, j)) * w + Math.min(w - 1, Math.max(0, i))] - 1) * g.step;
  return { ...g, w, h, z };
};
const near = grid(W.near), far = grid(W.far);
/** The mean of a grid's nodes over a square of side `s` about (x, y). */
const mean = (g, x, y, s) => {
  const r = Math.max(0, Math.round(s / g.cell / 2)), ci = Math.round((x - g.x0) / g.cell), cj = Math.round((y - g.y0) / g.cell);
  let sum = 0, n = 0;
  for (let j = cj - r; j <= cj + r; j++) for (let i = ci - r; i <= ci + r; i++) { sum += g.z(i, j); n++; }
  return sum / n;
};

const water = json("data/design_gis.json").features.filter(f => f.properties.layer === "water" && f.geometry.type === "Polygon").map(f => ({ name: f.properties.name ?? "", ring: f.geometry.coordinates[0] }));
const inside = (ring, x, y) => {
  let c = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [ax, ay] = ring[i], [bx, by] = ring[j];
    if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) c = !c;
  }
  return c;
};
const LAKE = 1, HERMAN = 2, POND = 3;
const kindOf = n => (/^Clear Lake/.test(n) ? LAKE : /^Herman/.test(n) ? HERMAN : POND);

// the lake's level, as the USGS elevations have it: the commonest height out on it
const lakeZ = (() => { const n = new Map(); for (let y = 2122000; y < 2132000; y += 100) for (let x = 6350000; x < 6366000; x += 100) { const z = Math.round(mean(near.x0 < x ? near : far, x, y, 8) * 10) / 10; n.set(z, (n.get(z) ?? 0) + 1); } return [...n].sort((a, b) => b[1] - a[1])[0][0]; })();

// ---- the two grids ----
function build(name, { x0, y0, cell, w, h, zmin, step }, node) {
  const q = new Int32Array(w * h), kind = new Uint8Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
    const [z, k] = node(x0 + i * cell, y0 + j * cell);
    q[j * w + i] = Math.max(0, Math.min(4095, Math.round((z - zmin) / step)));
    kind[j * w + i] = k;
  }
  // each height as its difference from the plane through the three before it, folded to a positive number
  const lo = new Uint8Array(w * h), hi = new Uint8Array(w * h), un = new Uint8Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
    const o = j * w + i, a = i ? q[o - 1] : 0, b = j ? q[o - w] : 0, c = i && j ? q[o - w - 1] : 0;
    const d = q[o] - (i && j ? a + b - c : a + b), f = d < 0 ? -2 * d - 1 : 2 * d;
    lo[o] = f & 255; hi[o] = f >> 8;
    un[o] = kind[o] ^ (i ? kind[o - 1] : 0);
  }
  console.log(name, w, "x", h, [lo, hi, un].map(p => zlib.deflateRawSync(p, { level: 9 }).length));
  return { head: { x0, y0, cell, w, h, zmin, step }, body: Buffer.concat([lo, hi, un]) };
}

const SITE = { x0: 6368100, y0: 2123600, cell: 20, w: 486, h: 400, zmin: 1300, step: 0.4 };
const site = build("site", SITE, (x, y) => {
  // the survey's own nodes over the square this one stands for
  let sum = 0, n = 0;
  const ci = Math.round((x - M.x0) / M.cell), cj = Math.round((y - M.y0) / M.cell), r = 4;
  for (let j = cj - r; j <= cj + r; j++) for (let i = ci - r; i <= ci + r; i++) if (i >= 0 && j >= 0 && i < M.w && j < M.h) { const z = dem(i, j); if (z === z) { sum += z; n++; } }
  const surveyed = n > 40;
  const z = surveyed ? sum / n : mean(near, x, y, 32);
  let k = 0;
  for (const f of water) if (inside(f.ring, x, y)) { k = kindOf(f.name); break; }
  if (!k && !surveyed && Math.abs(z - lakeZ) < 0.5) k = LAKE;
  return [k === LAKE ? lakeZ : z, (surveyed ? 1 : 0) | (k << 1)];
});
const WORLD = { x0: 6316000, y0: 2088000, cell: 280, w: 232, h: 210, zmin: 1300, step: 2 };
const world = build("world", WORLD, (x, y) => {
  const z = mean(x > near.x0 + 200 && x < near.x0 + 32500 && y > near.y0 + 200 && y < near.y0 + 32500 ? near : far, x, y, WORLD.cell * 0.8);
  return [z, Math.abs(z - lakeZ) < 1.2 ? LAKE << 1 : 0];
});

// ---- as one string ----
const head = { lake: lakeZ, site: site.head, world: world.head };
const packed = zlib.deflateRawSync(Buffer.concat([site.body, world.body]), { level: 9, memLevel: 9 });
const out = path.join(HERE, "../src/login.relief.ts");
fs.writeFileSync(out, `// Written by tools/relief.mjs from the site's lidar (data/dem_site) and the USGS elevations round it (data/world). Not edited by hand.
export const HEAD = ${JSON.stringify(head)};
/** Both grids, deflated: for each, the low bytes of the height differences, the high bytes, and what each node is. */
export const BODY = "${packed.toString("base64")}";
`);
console.log("lake", lakeZ, "written", (fs.statSync(out).size / 1e3).toFixed(1), "kB");
