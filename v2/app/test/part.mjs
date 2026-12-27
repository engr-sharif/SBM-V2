// A part of the browser suite (run.mjs): the same checks, in shares that can
// run side by side, or a block of them by itself.
//
//   node test/part.mjs gl 2/5                        the second of five even shares, on WebGL2
//   node test/part.mjs gl "the sun is moved|fence#2" the blocks whose headings say so (two from the second)
//   node test/part.mjs LIST                          every block, its number and its length
//
// run.mjs is one page and one long story, each block of it headed by a
// `// ----` line and leaving the view as it found it. This writes out the
// opening of that story and the blocks asked for, each held by itself — one
// that stops is a FAIL with its reason and the next still runs — and runs that
// file. The first share carries what comes before the first block: the gate on
// a browser that has never been unlocked. DIST=<folder> takes the builds from
// somewhere else than dist/.

import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const [mode = "gl", what = "1/1"] = process.argv.slice(2);
const L = fs.readFileSync(path.join(HERE, "run.mjs"), "utf8").split("\n");
const opened = L.findIndex(l => l.includes('"the opening view settles"'));
const end = L.findLastIndex(l => l.includes('"the run completed"')) - 1;
const heads = L.flatMap((l, i) => (i > opened && i < end && /^ {4}\/\/ ----/.test(l) ? [i] : []));
if (opened < 0 || end < 0 || !heads.length) throw new Error("run.mjs is not laid out as this reads it");
const blocks = heads.map((a, i) => ({ a, b: heads[i + 1] ?? end, name: L[a].replace(/^ *\/\/ -+ */, "").slice(0, 100) }));
if (mode === "LIST") { blocks.forEach((b, i) => console.log(String(i).padStart(3), String(b.b - b.a).padStart(4), b.name)); process.exit(0); }

const share = /^(\d+)\/(\d+)$/.exec(what);
let take, first = false;
if (share) {
  // even by length: a block's lines are a fair measure of its minutes
  const [i, n] = [Number(share[1]), Number(share[2])];
  if (i < 1 || i > n) throw new Error(`no share ${what}`);
  const all = end - blocks[0].a;
  take = blocks.filter(b => Math.min(n - 1, Math.floor(((b.a - blocks[0].a) / all) * n)) === i - 1);
  first = i === 1;
} else take = what.split("|").flatMap(t => {
  const [q, n = "1"] = t.split("#");
  const i = /^\d+$/.test(q) ? Number(q) : blocks.findIndex(b => L[b.a].includes(q));
  if (!blocks[i]) throw new Error(`no block says "${q}"`);
  return blocks.slice(i, i + Number(n));
});

const out = L.slice(0, blocks[0].a);
for (const b of take) {
  const name = JSON.stringify(b.name);
  out.push(`    console.log("---- " + ${name});`, "    try {", ...L.slice(b.a, b.b), `    } catch (e) { check(mode, "ran to its end: " + ${name}, false, String(e).slice(0, 400)); }`);
}
let text = [...out, ...L.slice(end)].join("\n");
const swap = (from, to) => { if (!text.includes(from)) throw new Error(`run.mjs no longer has: ${from}`); text = text.replace(from, to); };
if (!first) swap("if (!file) {\n    const cold", "if (false) {\n    const cold");
if (process.env.DIST) swap('path.resolve(HERE, "../dist")', "process.env.DIST");
const f = path.join(HERE, `_part_${process.pid}.mjs`);
fs.writeFileSync(f, text);
let r;
try { r = spawnSync(process.execPath, [f, mode], { stdio: "inherit" }); } finally { fs.rmSync(f, { force: true }); }
process.exit(r.status ?? 1);
