// The relief behind the password (src/login.relief.ts), in node: node test/login.test.mjs
//
// It is told in a page's own few lines of inflate and by differences, so what comes out of it is checked against the
// survey it was cut from: the same ground, in the same place, and water where the lake is.

import fs from "node:fs";
import zlib from "node:zlib";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { decodePNG } from "../../../test/lib/png.mjs";
import { LANDING, inflate, relief } from "../src/login.scene.ts";
import { BODY, HEAD } from "../src/login.relief.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

// the page's inflate against node's, over each kind of block there is
const text = Buffer.from("the lake, the pit, the lake again; ".repeat(400)), noise = Buffer.from(Array.from({ length: 70000 }, (_, i) => (i * 7919 * (i ^ 31)) & 255));
for (const [name, from, opts] of [["with its own tables", text, { level: 9 }], ["with the fixed ones", text, { strategy: zlib.constants.Z_FIXED }], ["stored", noise, { level: 0 }], ["hard to press", noise, { level: 9 }]])
  check(Buffer.compare(Buffer.from(inflate(zlib.deflateRawSync(from, opts), from.length)), from) === 0, `what was deflated comes back, ${name}`);
const packed = Buffer.from(BODY, "base64"), whole = zlib.inflateRawSync(packed);
check(Buffer.compare(Buffer.from(inflate(packed, whole.length)), whole) === 0, "and the relief's own");
check(BODY.length < 200e3, "it is a small part of the page", `${(BODY.length / 1e3).toFixed(0)} kB`);

const t0 = performance.now(), { site, world } = relief(BODY), ms = performance.now() - t0;
check(site.z.length === HEAD.site.w * HEAD.site.h && world.z.length === HEAD.world.w * HEAD.world.h, "both grids are whole", `${ms.toFixed(0)} ms`);

// the ground, against the survey's own nodes (each of these stands for a 20-ft square: on a slope they differ by what is in it)
const M = JSON.parse(fs.readFileSync(path.join(ROOT, "data/dem_site.json"), "utf8")), png = decodePNG(fs.readFileSync(path.join(ROOT, "data/dem_site.png")));
const off = [];
let surveyed = 0;
for (let j = 3; j < HEAD.site.h - 3; j += 7) for (let i = 3; i < HEAD.site.w - 3; i += 7) {
  const o = j * HEAD.site.w + i;
  if (!(site.what[o] & 1) || site.what[o] >> 1) continue;
  const x = HEAD.site.x0 + i * HEAD.site.cell, y = HEAD.site.y0 + j * HEAD.site.cell, c = Math.round((x - M.x0) / M.cell), r = M.h - 1 - Math.round((y - M.y0) / M.cell), p = (r * M.w + c) * png.channels, v = png.data[p] * 256 + png.data[p + 1];
  surveyed++;
  if (v) off.push(Math.abs(M.zmin + (v - 1) * M.step - (site.z[o] + HEAD.lake)));
}
off.sort((a, b) => a - b);
check(surveyed > 1500 && off[off.length >> 1] < 0.5 && off[Math.floor(off.length * 0.95)] < 4, "it is the survey's ground, where the survey has it", `${surveyed} places: median ${off[off.length >> 1].toFixed(2)} ft, 95th ${off[Math.floor(off.length * 0.95)].toFixed(2)} ft`);
const at = (f, x, y) => Math.round((y - f.head.y0) / f.head.cell) * f.head.w + Math.round((x - f.head.x0) / f.head.cell);
check(site.what[at(site, 6372800, 2127830)] >> 1 === 2, "the impoundment is water");
check(world.what[at(world, 6366000, 2127500)] >> 1 === 1 && Math.abs(world.z[at(world, 6366000, 2127500)]) < 1.5, "the lake is water, and level with nought");
let top = 0, where = 0;
for (let i = 0; i < world.z.length; i++) if (world.z[i] > top) { const y = world.head.y0 + Math.floor(i / world.head.w) * world.head.cell; if (y > 2108000 && y < 2125000) { top = world.z[i]; where = world.head.x0 + (i % world.head.w) * world.head.cell; } }
check(top > 2700 && where < 6352000, "Mount Konocti stands across it", `${Math.round(top + HEAD.lake)} ft, ${Math.round((6372800 - where) / 5280 * 10) / 10} mi west`);
// the scene comes down exactly where the app is waiting: two files, one place
const close = /CLOSE: Pose = \{ x: (\d+), y: (\d+), az: (\d+), el: (\d+), range: (\d+) \}/.exec(fs.readFileSync(new URL("../src/views.ts", import.meta.url), "utf8"))?.slice(1).map(Number);
check(close?.join() === [LANDING.x, LANDING.y, LANDING.az, LANDING.el, LANDING.range].join(), "the way down ends where the app's first view waits", close?.join(", "));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
