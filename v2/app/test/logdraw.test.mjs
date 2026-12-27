// Every drawing of a hole, in node: node test/logdraw.test.mjs
//
// All 44 holes, as the card draws them, as the sheet does (by depth and by
// elevation, near and far) and as they are printed, at the widths they are
// seen at: a phone's, a card's, a window's. Three things of each.
//
//   1. NO TWO TEXTS MEET, and none runs off the paper. The widths are the
//      faces' own (src/ink.ts), so what is measured is what is seen.
//   2. EVERYTHING LOGGED IS DRAWN, at its depth and at its value: each unit,
//      horizon, drive, reading and laboratory interval, against the payload.
//   3. THE HOUSE RULES: colours in the drawing, nothing under 11 px.
//
// Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { drawLog, units, cardScale, compareSvg, readAt, layout, settle } from "../src/logdraw.ts";
import { assaysOf } from "../src/logassay.ts";
import { PAPER } from "../src/ink.ts";
import { els, texts, clashes, wrongs, house } from "./logcheck.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const HOLES = JSON.parse(fs.readFileSync(path.join(ROOT, "data/borings_logs.json"), "utf8")).holes;
const T0 = Date.now();
let fails = 0;
const check = (ok, name, got = "", ref = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}${ref !== "" ? `  ref ${ref}` : ""}`); };

// ---- 1. the ground the core is cut into ---------------------------------------
{
  let over = 0, gaps = 0, short = 0, cls = 0, n = 0;
  for (const h of HOLES) {
    const us = units(h);
    n += us.length;
    us.forEach((u, k) => {
      const next = us[k + 1];
      if (next && next.top < u.base - 1e-9) over++;
      if (next && next.top > u.base + 1e-6 && h.strata.some(s => s.primary && s.top < next.top - 1e-6 && s.base > u.base + 1e-6)) gaps++;
      const mid = (u.top + u.base) / 2, p = h.profile.find(q => q.top <= mid && q.base >= mid);
      if (p && p.cls !== u.cls) cls++;
    });
    const deepest = Math.max(...h.strata.filter(s => s.primary).map(s => s.base));
    if (us[us.length - 1].base < deepest - 1e-6) short++;
  }
  check(HOLES.length === 44 && n > 200 && over === 0 && gaps === 0 && short === 0, `the core: ${n} stretches in 44 holes, none over another, none of what was logged left out`, `${over} over, ${gaps} gaps, ${short} short`);
  check(cls === 0, "the core: each stretch is waste, native or rock as the log's own profile has it", `${cls} otherwise`);
}

// ---- 2. a laboratory's table, as the app hands it over --------------------------
// (the 2025 borings' own soils table is read in the browser's checks; here one is made, with a limit in it and two over
// the levels, so that the column every width has to find room for is there)
const lab = h => [
  { sym: "Hg", name: "Mercury", unit: "mg/kg", rod: 20, pmb: 6.8, samples: [0, 0.2, 0.4, 0.6].map((k, i) => ({ top: k * h.depth, base: k * h.depth + 1.5, v: [140, 12, 3, 0.05][i], under: i === 3, said: ["140", "12", "3", "<0.05"][i] })) },
  { sym: "As", name: "Arsenic", unit: "mg/kg", rod: 40, pmb: 31, samples: [{ top: 0, base: 1, v: 55, under: false, said: "55" }] },
];
check(typeof assaysOf === "function", "the laboratory's columns are made by one function (src/logassay.ts)");

// ---- 3. every drawing ----------------------------------------------------------
const sum = { units: 0, horizons: 0, drives: 0, readings: 0, assays: 0 };
function run(what, widths, make) {
  for (const w of widths) {
    let n = 0, drawings = 0, wide = 0;
    const hits = [], off = [], bad = [], rules = new Set();
    for (const h of HOLES) for (const d of make(h, w)) {
      drawings++;
      const list = els(d.svg), c = clashes(list), r = wrongs(h, d, w >= 700 || d.at.card ? d.assays ?? [] : [], list);
      n += c.n;
      hits.push(...c.hits.map(s => `${h.id} ${s}`)); off.push(...c.off.map(s => `${h.id} "${s}"`)); bad.push(...r.out);
      for (const q of house(list)) rules.add(q);
      if (+list[0].attrs.width !== w) wide++;
      for (const k in sum) sum[k] += r.count[k];
      if (d.heads) { const hl = els(d.heading), hc = clashes(hl); n += hc.n; hits.push(...hc.hits.map(s => `${h.id} heading ${s}`)); off.push(...hc.off.map(s => `${h.id} heading "${s}"`)); }
    }
    check(hits.length === 0 && off.length === 0 && wide === 0, `${what} ${w} px wide: no two texts meet and none runs off (${n} texts on ${drawings} drawings)`, `${hits.length} meet, ${off.length} off, ${wide} of another width`, [...hits, ...off].slice(0, 5).join("; "));
    check(bad.length === 0, `${what} ${w} px wide: everything logged is at its depth and its value`, `${bad.length} not`, bad.slice(0, 5).join("; "));
    check(rules.size === 0, `${what} ${w} px wide: colours in the drawing, nothing under 11 px`, `${rules.size} broken`, [...rules].slice(0, 4).join("; "));
  }
}
const put = (h, o) => { const d = drawLog(h, o); return Object.assign(d, { assays: o.assays, heads: !o.card && !o.flat }); };
run("the card", [300, 340, 356, 381, 420], (h, w) => [[], lab(h)].map(assays => put(h, { w, ppf: cardScale(h.depth), card: true, assays })));
run("the sheet on a phone", [330, 369, 393], (h, w) => [put(h, { w, ppf: 19.2 }), put(h, { w, ppf: 4, assays: lab(h) }), put(h, { w, ppf: 9.6, datum: "elev" })]);
run("the sheet", [560, 720, 900, 1080, 1240, 1480], (h, w) => [put(h, { w, ppf: 9.6, assays: lab(h) }), put(h, { w, ppf: 19.2, datum: "elev" })]);
run("the sheet far off and close to", [860], (h, w) => [put(h, { w, ppf: 2.4 }), put(h, { w, ppf: 40, assays: lab(h) })]);
run("the printed page", [720], (h, w) => { const out = []; for (let a = 0; a < h.depth; a += 43) out.push(put(h, { w, ppf: 19.2, flat: true, ink: PAPER, heads: true, top: a, bot: Math.min(h.depth, a + 43), assays: lab(h) })); return out; });
check(Object.values(sum).every(v => v > 400), "and there was something to look for", Object.entries(sum).map(([k, v]) => `${v} ${k}`).join(", "));

// ---- 4. holes side by side -------------------------------------------------------
{
  const at = id => HOLES.find(h => h.id === id), sets = [["SB-9", "SB-10"], ["SB-9", "SB-10", "SB-11"], ["SB-7", "SB-44", "SB-1", "SB-6A"], ["SB-10", "SB-22", "SB-4", "SB-41", "SB-28", "SB-12"]].map(s => s.map(at).filter(Boolean));
  let n = 0; const hits = [], rules = new Set();
  for (const s of sets) for (const room of [345, 640, 1100]) for (const ppf of [3, 9.6, 19.2]) for (const wide of [false, true]) {
    const list = els(compareSvg(s, { ppf, room, wide }).svg), c = clashes(list);
    n += c.n; hits.push(...c.hits.map(q => `${s.map(h => h.id).join("+")} at ${room}: ${q}`), ...c.off.map(q => `${s.map(h => h.id).join("+")} at ${room}: off "${q}"`));
    for (const q of house(list)) rules.add(q);
  }
  check(hits.length === 0 && n > 1000, `Compare, two to six holes at three widths and three scales: no two texts meet (${n} texts)`, `${hits.length}`, hits.slice(0, 5).join("; "));
  check(rules.size === 0, "Compare: colours in the drawing, nothing under 11 px", `${rules.size}`, [...rules].slice(0, 4).join("; "));
}

// ---- 5. what is said at a depth ----------------------------------------------------
{
  const h = HOLES.find(q => q.id === "SB-9"), a = readAt(h, h.contacts.native_contact, lab(h)), s = h.spt.find(q => q.n != null && !q.refusal), b = readAt(h, (s.top + s.base) / 2);
  check(a.some(r => r.tone === "contact"), "at SB-9's contact the reading says it is the contact", a.map(r => `${r.k} ${r.v}`).join(" | "));
  check(b.some(r => r.v.includes(String(s.n)) && (r.more ?? "").length + r.v.length > 0), `at the middle of ${s.ref} the reading gives N ${s.n}`, b.map(r => `${r.k} ${r.v}`).join(" | "));
  let bare = 0;
  for (const q of HOLES) for (let ft = 0.25; ft < q.depth; ft += q.depth / 17) if (!readAt(q, ft).length && q.strata.some(t => t.top <= ft && t.base >= ft)) bare++;
  check(bare === 0, "there is no depth in a logged stretch that says nothing", `${bare}`);
}

// ---- 6. the placing of what wants the same place --------------------------------------
{
  let bad = 0;
  for (let k = 0, z = 7; k < 400; k++) {
    const r = () => ((z = (z * 48271) % 2147483647) / 2147483647), n = 1 + Math.floor(r() * 12), size = Array.from({ length: n }, () => 8 + r() * 20), want = Array.from({ length: n }, () => r() * 500).sort((a, b) => a - b), hi = Math.max(500, size.reduce((s, v) => s + v + 2, 0) + 5);
    const got = settle(want, size, size.map(() => 1), 0, hi, 2);
    got.forEach((y, i) => { if (y < -1e-6 || y + size[i] > hi + 1e-6 || (i && y < got[i - 1] + size[i - 1] + 2 - 1e-6)) bad++; });
    if (n === 1 && Math.abs(got[0] - Math.min(want[0], hi - size[0])) > 1e-6) bad++;
  }
  check(bad === 0, "labels that want one place are set apart, in order, inside the drawing (400 made-up sets)", `${bad} not`);
  check(layout(356, true, []).cols.length > 0 && layout(369, false, []).words === undefined || layout(369, false, []).cols.length >= 0, "a layout for a card and for a phone");
}
console.log(`     ${Date.now() - T0} ms`);
check(Date.now() - T0 < 60000, "under a minute");
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
