// The log sheet's Compare drawing, in node: node test/logsheet.test.mjs
//
// Holes side by side on ONE elevation datum. The checks are the arithmetic of
// that datum, read back out of the drawing: each collar where its ground says,
// each horizon line ending on its two holes' own contacts, the whole set
// fitted into the room it is given, and the nearest holes first.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseXml, flat } from "./svgcheck.mjs";
import { compareSvg, units } from "../src/logdraw.ts";
import { nearest, MOST, SCALES } from "../src/logsheet.ts";
import { clashes, near, nums } from "./logcheck.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const HOLES = JSON.parse(fs.readFileSync(path.resolve(HERE, "../../../data/borings_logs.json"), "utf8")).holes;
const by = id => HOLES.find(h => h.id === id);
let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

// ---- 1. three holes at a scale: one datum, the highest ground at the top
{
  const set = ["SB-9", "SB-10", "SB-11"].map(by), ppf = 96 / SCALES[0] / 2.2;
  const c = compareSvg(set, { ppf });
  const els = flat(parseXml(c.svg));
  const top = Math.max(...set.map(h => h.elev)), deep = Math.min(...set.map(h => h.elev - h.depth));
  check(c.zTop === top + 2 && c.zBot === deep - 2 && c.ppf === ppf, "the window is the highest ground to the deepest hole, two feet clear, at the scale asked", `${c.zTop} to ${c.zBot} ft at ${c.ppf.toFixed(3)} px/ft`);
  // every collar is where its own ground is on that datum: nothing per hole is added to it
  const worst = Math.max(...c.collars.map((k, i) => Math.abs((k.y - c.collars[0].y) - (set[0].elev - set[i].elev) * ppf)));
  const high = c.collars[set.indexOf(set.find(h => h.elev === top))];
  check(worst < 1e-9 && Math.abs(high.y - c.yOf(top)) < 1e-9 && Math.abs(c.yOf(top) - c.yOf(top - 10) + 10 * ppf) < 1e-9, "each collar is drawn where its ground is: one datum for every column", `worst ${worst.toExponential(1)} px; the highest at y ${high.y.toFixed(2)}`);
  // the columns stand apart, in the order given, each named
  const who = els.filter(e => e.tag === "text" && e.attrs.class === "who").map(e => e.attrs["data-hole"]);
  const xs = c.collars.map(k => k.x);
  check(who.join() === "SB-9,SB-10,SB-11" && xs[1] - xs[0] === xs[2] - xs[1] && xs[1] - xs[0] > 92, "the columns stand in the order given, each under its own name", `${who.join(" ")} at x ${xs.join(", ")}`);
  // a horizon is joined between two holes that both met it, and ends on each one's own contact
  const y = (h, d) => c.yOf(h.elev - d);
  const want = [];
  for (let i = 0; i + 1 < set.length; i++) for (const [key, at] of [["native", h => h.contacts.native_contact], ["rock", h => h.contacts.bedrock_top], ["water", h => (h.water && h.water.encountered ? h.water.depth : null)]]) {
    const [a, b] = [at(set[i]), at(set[i + 1])];
    if (a != null && b != null) want.push({ key, y1: y(set[i], a), y2: y(set[i + 1], b) });
  }
  const drawn = els.filter(e => /^lk lk-/.test(e.attrs.class ?? "")).map(e => { const [, y1, , y2] = nums(e.attrs.d); return { key: e.attrs.class.slice(6), y1, y2 }; });
  const order = (a, b) => a.key.localeCompare(b.key) || a.y1 - b.y1;
  want.sort(order); drawn.sort(order);
  const same = want.length === drawn.length && want.every((w, i) => w.key === drawn[i].key && Math.abs(w.y1 - drawn[i].y1) < 0.06 && Math.abs(w.y2 - drawn[i].y2) < 0.06);
  check(same && want.length === c.links.length && want.some(w => w.key === "native"), "a horizon is joined between two holes that both met it, from one's contact to the other's", `${drawn.length} lines: ${drawn.map(d => d.key).join(" ")}`);
  // (SB-11 logs no bedrock: nothing is joined to it that it did not meet)
  check(by("SB-11").contacts.bedrock_top == null && !c.links.some(l => l.key === "rock" && l.to === "SB-11"), "a hole that did not reach a horizon is not joined to it");
  // and what stands at each hole is that hole: its units and its horizons at their own elevations
  const wrong = [];
  for (const g of els.filter(e => e.attrs.class === "hole")) {
    const h = by(g.attrs["data-hole"]), list = flat(g.el), us = units(h), gu = list.filter(e => e.attrs.class === "unit");
    if (gu.length !== us.length) wrong.push(`${h.id}: ${gu.length} units of ${us.length}`);
    gu.forEach((e, k) => { const q = e.el.kids.find(z => z.tag === "rect").attrs; if (!near(+q.y, y(h, us[k].top), 0.2) || e.attrs["data-cls"] !== us[k].cls) wrong.push(`${h.id} at ${us[k].top} ft`); });
    const hz = list.filter(e => e.attrs.class === "hz");
    if (hz.length !== [h.contacts.native_contact, h.contacts.bedrock_top, h.water?.encountered ? h.water.depth : null].filter(v => v != null).length || hz.some(e => !near(nums(e.attrs.d)[1], y(h, +e.attrs["data-ft"])))) wrong.push(`${h.id}: its horizons`);
  }
  check(wrong.length === 0, "each hole is its own log: every unit and horizon at its own elevation", wrong.join("; "));
  // how far apart two neighbours are is said between them
  const said = els.filter(e => e.tag === "text" && e.attrs.class === "apart").map(e => e.text);
  const apart = [0, 1].map(i => Math.round(Math.hypot(set[i + 1].x - set[i].x, set[i + 1].y - set[i].y)).toLocaleString("en-US") + " ft");
  check(said.join() === apart.join(), "the distance between two neighbours is said between them", said.join(", "));
}

// ---- 2. the whole set in the room there is: the scale is the ceiling
{
  const ids = ["SB-9", "SB-10", "SB-11", "SB-7", "SB-1", "SB-2"].filter(by);
  const set = ids.map(by);
  const c = compareSvg(set, { ppf: 96 / 5 / 2.2, room: 420 });
  check(c.h <= 421 && c.ppf < 96 / 5 / 2.2 && c.collars.length === set.length && set.length <= MOST, "six holes are fitted into the room they are given, at a smaller scale than was asked", `${c.w} x ${c.h} at ${c.ppf.toFixed(2)} px/ft`);
  const tall = compareSvg(set.slice(0, 2), { ppf: 2, room: 5000 });
  check(tall.ppf === 2, "with room to spare the scale asked is the scale drawn");
  // well-formed, and nothing drawn outside it
  const els = flat(parseXml(c.svg));
  const out = els.filter(e => e.tag === "text" && (+e.attrs.x < 0 || +e.attrs.x > c.w || +e.attrs.y < 0 || +e.attrs.y > c.h)).length;
  check(els.length > 50 && out === 0, "the drawing parses and no text is placed outside it", `${els.length} elements`);
}

// ---- 2b. the scale said is the scale drawn; and the drawing's words can be read
{
  const sets = [["SB-9", "SB-8", "SB-7", "SB-10"], ["SB-9", "SB-10"], ["SB-36", "SB-37", "SB-40", "SB-45", "SB-39", "SB-46"], ["SB-1", "SB-2"]].map(ids => ids.map(by).filter(Boolean));
  const asked = [{ ppf: 96 / 5, room: 700 }, { ppf: 96 / 5, room: 320 }, { ppf: 96 / 5 }, { ppf: 96 / 10 }, { ppf: 96 / 20 }];
  let n = 0, texts = 0;
  const wrong = [], small = [], over = [];
  for (const set of sets) for (const o of asked) {
    n++;
    const c = compareSvg(set, o);
    const root = parseXml(c.svg), els = flat(root);
    // the scale in the drawing's foot is what a ruler on the drawing reads: 96 px to the inch, c.ppf px to the foot
    const scale = els.find(e => e.tag === "text" && e.attrs.class === "scale")?.text ?? "";
    const ft = +(/^1 in = ([\d.]+) ft/.exec(scale)?.[1] ?? NaN);
    const zs = els.filter(e => e.attrs.class === "z").map(e => [+e.attrs["data-z"], +e.attrs.y]), [p, q] = [zs[0], zs[zs.length - 1]];
    const drawn = (p[1] - q[1]) / (q[0] - p[0]);
    if (!(Math.abs(ft - 96 / c.ppf) <= (ft >= 10 ? 0.5 : 0.05) + 1e-9) || !(Math.abs(drawn - c.ppf) <= 0.02) || Math.abs(c.ft_per_in - 96 / c.ppf) > 1e-9 || (!o.room && Math.abs(c.ppf - o.ppf) > 1e-12))
      wrong.push(`${set.map(h => h.id).join(" ")} ${JSON.stringify(o)}: says ${ft}, drawn ${(96 / drawn).toFixed(2)}`);
    // every text: none under 11 px, none on another, none off the drawing
    for (const e of els) if (/^(text|tspan)$/.test(e.tag) && +(e.attrs["font-size"] ?? 11) < 11) small.push(`"${e.text}" ${e.attrs["font-size"]} px`);
    const k = clashes(els);
    texts += k.n;
    over.push(...[...k.hits, ...k.off].map(q2 => `${set.map(h => h.id).join(" ")} ${JSON.stringify(o)}: ${q2}`));
  }
  check(wrong.length === 0, `the scale a comparison says in its foot is the scale it is drawn at — fitted to a room or at 1 in = 5, 10 and 20 ft (${n} drawings)`, wrong.slice(0, 3).join("; "));
  check(small.length === 0 && over.length === 0, `no text of a comparison is under 11 px, and no two are on each other (${texts} texts)`, [...small, ...over].slice(0, 5).join("; "));
}

// ---- 3. the nearest holes, itself first
{
  const n = nearest("SB-9", HOLES, 4), me = by("SB-9");
  const d = n.map(id => Math.hypot(by(id).x - me.x, by(id).y - me.y));
  const rest = HOLES.filter(h => !n.includes(h.id)).map(h => Math.hypot(h.x - me.x, h.y - me.y));
  check(n[0] === "SB-9" && n.length === 4 && d.every((v, i) => i === 0 || v >= d[i - 1]) && Math.min(...rest) >= d[3], "Compare opens on a hole and the three nearest it, nearest first", `${n.join(" ")} · ${d.slice(1).map(v => Math.round(v)).join(", ")} ft`);
  check(nearest("nope", HOLES, 4).length === 0, "a hole that is not there has no neighbours");
}

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
