// What the tests of the drawings of a hole share (src/logdraw.ts): every text
// of a drawing as the box its letters fill, by the widths the drawing itself
// was laid out with; whether any two of them meet; and whether everything the
// log holds is drawn, at its own depth and at its own value.

import { parseXml, flat, allText } from "./svgcheck.mjs";
import { boxOf, meet, widthOf } from "../src/ink.ts";
import { xOn, units, horizons, PH_ACID } from "../src/logdraw.ts";

export const els = svg => flat(parseXml(svg));
export const nums = d => (d.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number);
export const near = (a, b, tol = 0.11) => Math.abs(a - b) <= tol;

const faceOf = (family, weight) => (/Inter/.test(family ?? "") ? (+(weight ?? 400) >= 600 ? "bold" : "sans") : "mono");
/** Every text of a drawing and the box it fills. One that is turned up the page has its box turned with it. */
export function texts(list) {
  const root = list[0].attrs, out = [];
  for (const e of list) {
    if (e.tag !== "text") continue;
    const a = e.attrs, size = +(a["font-size"] ?? root["font-size"] ?? 11), fam = a["font-family"] ?? root["font-family"];
    let w = 0;
    for (const k of e.el.kids) {
      if (typeof k === "string") w += widthOf(k, size, faceOf(fam, a["font-weight"]));
      else if (k.tag === "tspan") w += widthOf(allText(k), +(k.attrs["font-size"] ?? size), faceOf(k.attrs["font-family"] ?? fam, k.attrs["font-weight"] ?? a["font-weight"]));
    }
    const s = allText(e.el), an = a["text-anchor"] ?? "start", turned = /^translate\((\S+) (\S+)\) rotate\(-90\)$/.exec(a.transform ?? "");
    const b = boxOf(+(a.x ?? 0), +(a.y ?? 0), "", size, "mono", "start");
    b.x0 = an === "end" ? +(a.x ?? 0) - w : an === "middle" ? +(a.x ?? 0) - w / 2 : +(a.x ?? 0);
    b.x1 = b.x0 + w;
    out.push({ s, size, cls: a.class ?? "", el: e, box: turned ? { x0: +turned[1] + b.y0, x1: +turned[1] + b.y1, y0: +turned[2] - b.x1, y1: +turned[2] - b.x0 } : b });
  }
  return out;
}
/** The pairs of texts that are on one another, and the texts that run off the drawing's own paper. */
export function clashes(list, ts = texts(list)) {
  const hits = [], off = [], w = +list[0].attrs.width, h = +list[0].attrs.height;
  for (let i = 0; i < ts.length; i++) {
    const b = ts[i].box;
    if (b.x0 < -0.5 || b.x1 > w + 0.5 || b.y0 < -1 || b.y1 > h + 1) off.push(ts[i].s);
    for (let j = i + 1; j < ts.length; j++) if (meet(b, ts[j].box)) hits.push(`"${ts[i].s}" / "${ts[j].s}"`);
  }
  return { hits, off, n: ts.length };
}

/** Everything of a hole that is not in its drawing where it should be: nothing, when it is right.
 *  `d` is what drawLog answered. */
export function wrongs(h, d, assays = [], list = els(d.svg)) {
  const out = [], say = s => out.push(`${h.id} ${s}`);
  const { top, bot, yOf, at: L } = d, last = bot >= (h.depth || h.strata_base) - 1e-6, foot = +list[0].attrs.height - 5, below = ft => ft >= top - 1e-6 && (last || ft <= bot + 1e-6), yAt = ft => Math.min(yOf(ft), foot), inside = ft => ft >= top - 1e-6 && ft <= bot + 1e-6;
  const of = cls => list.filter(e => (e.attrs.class ?? "").split(" ").includes(cls));
  const shapes = (e, tag) => { const got = []; const walk = k => { if (typeof k === "string") return; if (k.tag === tag) got.push(k); k.kids.forEach(walk); }; e.el.kids.forEach(walk); return got; };
  const count = { units: 0, horizons: 0, drives: 0, readings: 0, assays: 0 };
  const see = (name, got, want) => { if (got !== want) say(`${got} ${name}, not ${want}`); };

  // the core: each stretch where it was logged, whose it is, what it is by its symbol, and none over another
  const us = units(h).filter(u => u.base > top + 1e-9 && u.top < bot - 1e-9), gu = of("unit").filter(e => e.tag === "g");
  see("units", gu.length, us.length);
  gu.forEach((e, k) => {
    const u = us[k]; if (!u) return;
    const r = shapes(e, "rect")[0] ?? null, a = e.attrs;
    if (+a["data-top"] !== u.top || +a["data-base"] !== u.base || a["data-cls"] !== u.cls || (a["data-sym"] ?? "") !== u.sym) say(`unit ${k} is not what was logged`);
    if (!r || !near(+r.attrs.y, yOf(Math.max(top, u.top)), 0.2) || !near(+r.attrs.y + +r.attrs.height, yOf(Math.min(bot, u.base)), 0.3)) say(`the unit at ${u.top} ft is not at its depth`);
    count.units++;
  });

  // the horizons: a line at each, and its number on the ruler
  const hz = horizons(h).filter(q => inside(q.ft)), gh = of("hz");
  see("horizons", gh.length, hz.length);
  gh.forEach((e, k) => {
    const q = hz[k]; if (!q) return;
    const y = nums(shapes(e, "path")[0].attrs.d)[1];
    if (e.attrs["data-key"] !== q.key || +e.attrs["data-ft"] !== q.ft || !near(y, yOf(q.ft))) say(`${q.key} is not at ${q.ft} ft`);
    count.horizons++;
  });
  see("tags on the ruler", of("tag").length, hz.length);

  // the drives: each at its depth, the head of its stem at its count
  const drives = h.spt.filter(s => s.base > top + 1e-6 && (last || s.top < bot - 1e-6)), gs = of("spt");
  see("drives", gs.length, drives.length);
  gs.forEach((e, k) => {
    const s = drives[k]; if (!s) return;
    const r = shapes(e, "rect")[0].attrs, dot = shapes(e, "circle")[0], y = (yAt(Math.max(top, s.top)) + yAt(last ? s.base : Math.min(bot, s.base))) / 2;
    if (e.attrs["data-ref"] !== (s.ref ?? "") || !near(+r.y, yAt(Math.max(top, s.top)))) say(`drive ${s.ref} is not at ${s.top} ft`);
    if (e.attrs["data-n"] !== String(s.n ?? "")) say(`drive ${s.ref} says N ${e.attrs["data-n"]}`);
    if (s.n != null && !s.refusal && (!dot || !near(+dot.attrs.cx, xOn(L.spt, s.n)) || !near(+dot.attrs.cy, y))) say(`drive ${s.ref} is not at N ${s.n}`);
    if ((s.refusal || s.n == null) && dot) say(`drive ${s.ref} was refused and has a count`);
    count.drives++;
  });

  // the readings: pH, the penetrometer, the index tests
  const col = k => L.cols.find(c => c.key === k);
  if (col("pH")) {
    const t = h.tests.filter(q => q.key === "pH" && q.depth != null && below(q.depth)).sort((a, b) => a.depth - b.depth), g = of("ph");
    see("pH readings", g.length, t.length);
    g.forEach((e, k) => { const q = t[k]; if (q && (+e.attrs["data-ph"] !== q.value || !near(+e.attrs.cx, xOn(col("pH"), q.value)) || !near(+e.attrs.cy, yAt(q.depth), 1.1))) say(`pH ${q.value} is not at ${q.depth} ft`); count.readings++; });
    const acid = of("acid")[0].attrs;
    if (!near(+acid.x + +acid.width, xOn(col("pH"), PH_ACID), 0.2)) say("the acid ground does not end at pH 4");
  } else if (h.tests.some(t => t.key === "pH") && L.cols.length) say("no pH column");
  if (col("pp")) {
    const t = h.pen.filter(q => below(q.depth)), g = of("pen");
    see("penetrometer readings", g.length, t.length);
    g.forEach((e, k) => { const q = t[k], [x, y] = nums(e.attrs.d); if (q && (!near(x, xOn(col("pp"), q.tsf)) || !near(y + 3.8, yAt(q.depth), 1.1))) say(`${q.tsf} tsf is not at ${q.depth} ft`); count.readings++; });
  }
  // the laboratory's: each interval at its depths and its value, one under its limit said to be
  for (const c of L.cols) if (c.assay) {
    const t = c.assay.samples.filter(s => s.base > top + 1e-6 && s.top < bot - 1e-6);
    count.assays += t.length;
    const g = of("as").filter(e => { const x = nums(shapes(e, "path")[0].attrs.d)[0]; return x >= c.x0 - 0.2 && x <= c.x1 + 0.2; });
    see(`${c.assay.sym} intervals`, g.length, t.length);
    g.forEach((e, k) => {
      const s = t[k]; if (!s) return;
      const [x, ya] = nums(shapes(e, "path")[0].attrs.d);
      if (!near(x, xOn(c, s.v)) || !near(ya, yOf(Math.max(top, s.top)) + 0.5, 0.2)) say(`${c.assay.sym} ${s.said} is not where it was found`);
      if ((e.attrs["data-under"] === "1") !== s.under || (s.under && shapes(e, "rect").length)) say(`${c.assay.sym} ${s.said} is not drawn as a limit`);
    });
  }
  if (assays.length && L.cols.length && !L.cols.some(c => c.assay)) say("no laboratory column");
  return { out, count };
}
/** The rules every drawing keeps: colours in the drawing and not in a sheet, nothing written inside a title, nothing under 11 px. */
export function house(list, least = 11) {
  const out = [];
  for (const e of list) {
    if (e.tag === "text" && e.parent === "title") out.push("a text in a title");
    if (e.tag === "title" && e.parent === "text") out.push("a title in a text");
    if (e.tag === "text" && !e.attrs.fill) out.push(`no colour on "${allText(e.el)}"`);
    if (e.tag === "style") out.push("a style sheet");
    if (/^(rect|line|circle|path|polygon)$/.test(e.tag) && e.parent !== "clipPath" && !(e.attrs.fill || e.attrs.stroke)) out.push(`no colour on a ${e.tag}`);
    if (/^(text|tspan)$/.test(e.tag) && +(e.attrs["font-size"] ?? 99) < least) out.push(`"${allText(e.el)}" at ${e.attrs["font-size"]} px`);
  }
  return out;
}
