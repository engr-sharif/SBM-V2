// The boring log module, in node: node test/borelog.test.mjs
// (no flag: this node strips the types when it imports a .ts file; an older
// node 22 needs --experimental-strip-types).
//
// It checks, for all 44 holes of the payload, that the card's rows, the strip
// log and the CSV are made and the SVG is well-formed; the numbers the
// handover file records, read off the payload; that no two texts of a strip
// overlap; and identity with the current app — its own module loaded in a
// sandbox and asked for the same hole — the CSV exactly, the card's rows
// exactly, the SVG element by element. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseXml, flat, allText, sameAttrs } from "./svgcheck.mjs";
import { summary, lead, stripLog, logCsv, classColor, textBox, PALETTE, columnSvg, headingBand, MONO_EM } from "../src/borelog.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const T0 = Date.now();
const DATA = JSON.parse(fs.readFileSync(path.join(ROOT, "data/borings_logs.json"), "utf8"));
const HOLES = DATA.holes;

let fails = 0;
const check = (ok, name, got = "", ref = "") => {
  if (!ok) fails++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}${ref !== "" ? `  ref ${ref}` : ""}`);
};

// ---- 1. every hole: the three outputs are made and the SVG is well-formed ---
const PORT = new Map();
{
  let ok = 0, bad = [];
  for (const h of HOLES) {
    try {
      const rows = summary(h), csv = logCsv(h), svg = stripLog(h);
      const root = parseXml(svg);
      if (root.tag !== "svg" || !rows.length || !csv.startsWith("table,")) throw new Error("empty output");
      PORT.set(h.id, { rows, csv, svg, root, els: flat(root) });
      ok++;
    } catch (e) { bad.push(`${h.id}: ${e.message}`); }
  }
  check(ok === HOLES.length && HOLES.length === 44, "every hole: summary, stripLog and logCsv run, the SVG parses", `${ok} of ${HOLES.length}`, bad.join("; "));
  // the house rules the SVG lives by
  let inTitle = 0, titleInText = 0, classColour = 0, noFill = 0;
  for (const { els } of PORT.values()) for (const e of els) {
    if (e.tag === "text" && e.parent === "title") inTitle++;
    if (e.tag === "title" && e.parent === "text") titleInText++;
    if (e.tag === "text" && !e.attrs.fill) noFill++;
    if (/^(rect|line|circle|path|polygon)$/.test(e.tag) && !(e.attrs.fill || e.attrs.stroke)) classColour++;
  }
  check(inTitle === 0 && titleInText === 0, "no <text> inside a <title> and no <title> inside a <text>", `${inTitle}, ${titleInText}`);
  check(noFill === 0 && classColour === 0, "every text and shape carries its colour as an attribute", `${noFill} texts, ${classColour} shapes without one`);
  check(PALETTE.waste === "#E0733F" && classColor("bogus") === PALETTE.unknown, "the palette: waste #E0733F, an unknown class falls back to unknown");
}

// ---- 2. the numbers the handover file records, read off the payload ---------
{
  const h = HOLES.find(x => x.id === "SB-9");
  const P = PORT.get("SB-9");
  const nc = h.contacts.native_contact;
  const row = P.rows.find(r => r[0] === "Native contact");
  const cl = P.els.find(e => e.tag === "line" && e.attrs.class === "blcontact");
  check(h.contacts.source === "remark" && row && row[1] === `${nc.toFixed(1)} ft · logger's remark`
      && cl && +cl.attrs["data-ft"] === nc && cl.attrs["data-src"] === "remark",
    "SB-9: native contact read off the payload, labelled the remark on the card and on the line",
    `${nc} ft, ${row && row[1]}, line data-src=${cl && cl.attrs["data-src"]}`);
  const label = P.els.find(e => e.tag === "text" && e.text.startsWith("native contact"));
  check(label && label.text === `native contact ${nc.toFixed(1)} ft · remark`, "SB-9: the strip's contact label says remark", label && label.text);
  const count = cls => P.els.filter(e => e.attrs.class === cls).length;
  const ph = h.tests.filter(t => t.key === "pH" && t.depth != null).length;
  check(count("blspt") === h.spt.length, "SB-9: one SPT bar per drive", count("blspt"), h.spt.length);
  check(count("blpen") === h.pen.length, "SB-9: one penetrometer mark per reading", count("blpen"), h.pen.length);
  check(count("blph") === ph, "SB-9: one pH point per reading", count("blph"), ph);
  const wat = P.els.find(e => e.attrs.class === "blwater");
  check(wat && +wat.attrs["data-ft"] === h.water.depth, "SB-9: the water symbol at the payload's level", wat && wat.attrs["data-ft"], h.water.depth);
  const sptN = P.els.filter(e => e.tag === "text" && e.attrs["text-anchor"] === "end" && e.attrs.x === "190.0").length;
  console.log(`     SB-9 as drawn: ${h.spt.length} SPT drives (${sptN} numbers printed), ${h.pen.length} penetrometer readings, ${ph} pH points, water at ${h.water.depth} ft`);

  const h7 = HOLES.find(x => x.id === "SB-7");
  const f7 = PORT.get("SB-7").rows.find(r => r[0] === "Flags");
  check(h7.contacts.flags.length === 2 && f7 && f7[1] === h7.contacts.flags.join(" · "), "SB-7: both flags named on the card", f7 && f7[1]);

  const flagged = HOLES.filter(x => x.contacts.flags.length).length;
  const carded = [...PORT.values()].filter(p => p.rows.some(r => r[0] === "Flags")).length;
  check(carded === flagged, "every hole with a disagreement says so on its card", `${carded} of ${HOLES.length}`, `${flagged} flagged in the payload`);
}

// ---- 3. no two texts of one strip overlap -----------------------------------
{
  let pairs = 0, texts = 0, worst = 0, hits = [];
  for (const [id, { els }] of PORT) {
    const bs = els.filter(e => e.tag === "text").map(e => ({ s: e.text, b: textBox(+e.attrs.x, +e.attrs.y, e.text, +(e.attrs["font-size"] || 9), e.attrs["text-anchor"] || null) }));
    texts += bs.length;
    for (let i = 0; i < bs.length; i++) for (let j = i + 1; j < bs.length; j++) {
      const a = bs[i].b, b = bs[j].b; pairs++;
      const ov = Math.min(Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0), Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0));
      if (ov > 0) worst = Math.max(worst, ov);
      if (ov > 1) hits.push(`${id} "${bs[i].s}" / "${bs[j].s}" ${ov.toFixed(1)} px`);
    }
  }
  check(hits.length === 0, `no two texts overlap by more than a pixel (${texts} texts, ${pairs} pairs, 44 holes)`,
    `${hits.length} overlaps, deepest shared ${worst.toFixed(2)} px`, hits.slice(0, 6).join("; "));
}

let B = null;   // the current app's module, loaded in section 4

// ---- 4. identity with the current app ---------------------------------------
{
  const util = fs.readFileSync(path.join(ROOT, "js/util.js"), "utf8");
  const pick = re => { const m = util.match(re); if (!m) throw new Error(`not in util.js: ${re}`); return m[0]; };
  // the four formatters the module reads as globals, taken from the app's own file
  const helpers = [/const fmt = [\s\S]*?\n(?=const )/, /const fmt0 = .*\n/, /const clamp = .*\n/, /const esc = .*\n/].map(pick).join("");
  let rows = null;
  const node = () => ({ dataset: {}, classList: { add() {} }, addEventListener() {}, appendChild() {}, insertAdjacentHTML() {}, querySelector: () => null, set innerHTML(_) {} });
  const ctx = {
    console, SBMM_DATA: { borings_logs: DATA },
    toast() {}, scrollIntoPane: () => null,
    document: { createElement: node },
  };
  ctx.window = ctx;
  ctx.SBMM = { results: { card: (_f, _t, r) => { rows = r; return node(); }, appendNote() {}, checkEmpty() {} } };
  vm.createContext(ctx);
  vm.runInContext(helpers + fs.readFileSync(path.join(ROOT, "js/borelogs.js"), "utf8") + "\nthis.SBMM = SBMM;", ctx);
  B = ctx.SBMM.borelogs;

  let csvSame = 0, rowSame = 0, leadSame = 0;
  const csvDiff = [], rowDiff = [], leadDiff = [];
  for (const h of HOLES) {
    const P = PORT.get(h.id);
    if (B.csvFor(h.id) === P.csv) csvSame++; else csvDiff.push(h.id);
    rows = null; B.open(h.id);
    if (JSON.stringify(rows) === JSON.stringify(P.rows)) rowSame++; else rowDiff.push(h.id);
    if (JSON.stringify(B.summaryLine(h)) === JSON.stringify(lead(h))) leadSame++; else leadDiff.push(h.id);
  }
  check(csvSame === 44, "identity: the CSV, character for character", `${csvSame} of 44`, csvDiff.join(" "));
  check(rowSame === 44, "identity: the card's rows", `${rowSame} of 44`, rowDiff.join(" "));
  check(leadSame === 44, "identity: the popup's lead lines", `${leadSame} of 44`, leadDiff.join(" "));

  // the SVG, element by element. The port may leave a text out (one that
  // overlapped another) and may give the line it belongs to a <title> carrying
  // that text; every other element must match: tag, numeric attributes to
  // 0.01, every other attribute and the text exactly.
  let compared = 0, matched = 0, elided = 0, titled = 0, holesWith = 0;
  const other = [], elidedList = [], unaccounted = [];
  for (const h of HOLES) {
    const ref = flat(parseXml(B.svgFor(h.id))), mine = PORT.get(h.id).els;
    const titles = mine.filter(e => e.tag === "title").map(e => allText(e.el));
    let i = 0, j = 0, here = 0;
    while (i < ref.length || j < mine.length) {
      const r = ref[i], m = mine[j];
      if (r && m && r.tag === m.tag && r.text === m.text && !sameAttrs(r.attrs, m.attrs)) { compared++; matched++; i++; j++; continue; }
      if (m && m.tag === "title" && m.parent === "line" && !(r && r.tag === "title")) { titled++; j++; continue; }
      if (r && r.tag === "text" && (!m || m.tag !== "text" || m.text !== r.text)) {
        compared++; elided++; here++;
        elidedList.push(`${h.id} "${r.text}"`);
        if (!titles.some(t => t.includes(r.text))) unaccounted.push(`${h.id} "${r.text}"`);
        i++; continue;
      }
      compared++;
      other.push(`${h.id} #${i}: ${r ? r.tag : "-"} / ${m ? m.tag : "-"} ${r && m ? sameAttrs(r.attrs, m.attrs) || `text "${r.text}" / "${m.text}"` : ""}`);
      i++; j++;
    }
    if (here) holesWith++;
  }
  check(other.length === 0, `identity: the SVG element by element (${compared} elements of the current app's 44 strips)`,
    `${matched} match, ${elided} texts left out, ${titled} titles added, ${other.length} other differences`, other.slice(0, 8).join("; "));
  check(unaccounted.length === 0, "every text left out is in a <title> of the port's strip", `${elided - unaccounted.length} of ${elided}`, unaccounted.join("; "));
  console.log(`     left out, ${elided} texts in ${holesWith} holes: ${elidedList.join(", ")}`);
}

// ---- 5. the sheet tier of the column renderer and the heading band ---------
// The port's columnSvg against the current app's own, for every hole, element
// by element: the same tags in the same order, numeric attributes to 0.01,
// every other attribute and the text exactly. Nothing may be left out here —
// the sheet tier elides through its lanes in both, identically.
{
  const same = (refSvg, mySvg) => {
    const ref = flat(parseXml(refSvg)), mine = flat(parseXml(mySvg));
    const n = Math.max(ref.length, mine.length);
    for (let i = 0; i < n; i++) {
      const r = ref[i], m = mine[i];
      if (!r || !m || r.tag !== m.tag) return { n: i, diff: `#${i}: ${r ? r.tag : "-"} / ${m ? m.tag : "-"}` };
      const a = sameAttrs(r.attrs, m.attrs);
      if (a) return { n: i, diff: `#${i} <${r.tag}> ${a}` };
      if (r.text !== m.text) return { n: i, diff: `#${i} <${r.tag}> text "${r.text}" / "${m.text}"` };
    }
    return { n, diff: "" };
  };
  const SETS = [
    { tier: "sheet", w: 560 }, { tier: "sheet", w: 900 }, { tier: "sheet", w: 1240 },
    { tier: "sheet", w: 1240, datum: "elev" },
    { tier: "sheet", w: 720, print: true, top: 0, bot: 43, ppf: 19.2 },
    { tier: "sheet", w: 900, headings: false, padTop: 30 },
  ];
  for (const opts of SETS) {
    let holes = 0, els = 0, first = "";
    for (const h of HOLES) {
      let r;
      try { r = same(B.columnSvg(h, { ...opts }), columnSvg(h, { ...opts })); }
      catch (e) { r = { n: 0, diff: `threw ${e.message}` }; }
      els += r.n;
      if (!r.diff) holes++; else if (!first) first = `${h.id} ${r.diff}`;
    }
    check(holes === HOLES.length, `sheet identity ${JSON.stringify(opts)}: ${holes} of ${HOLES.length} holes, ${els} elements agree`,
      first ? "first difference" : "", first);
  }
  // the sheet with its headings in the top margin
  {
    let holes = 0, els = 0, first = "";
    for (const h of HOLES) {
      const opts = { tier: "sheet", w: 1240, headings: true };
      const r = same(B.columnSvg(h, { ...opts }), columnSvg(h, { ...opts }));
      els += r.n; if (!r.diff) holes++; else if (!first) first = `${h.id} ${r.diff}`;
    }
    check(holes === HOLES.length, `sheet identity {"tier":"sheet","w":1240,"headings":true}: ${holes} of ${HOLES.length} holes, ${els} elements agree`,
      first ? "first difference" : "", first);
  }
  // the mini and stick tiers stay what they were: the same string, byte for byte
  {
    let ok = 0, n = 0, first = "";
    for (const h of HOLES) for (const opts of [{ tier: "mini" }, { tier: "stick" }, { tier: "stick", datum: "elev", zTop: h.elev + 5, zBot: h.elev - 60 }]) {
      n++;
      if (B.columnSvg(h, { ...opts }) === columnSvg(h, { ...opts })) ok++; else if (!first) first = `${h.id} ${opts.tier}${opts.datum ? " elev" : ""}`;
    }
    check(ok === n, `mini and stick tiers, byte for byte: ${ok} of ${n} (44 holes x mini, stick, stick on an elevation window)`, first ? "first difference" : "", first);
  }
  // the heading band
  {
    let ok = 0, n = 0, els = 0, first = "";
    for (const w of [560, 720, 900, 1240]) for (const datum of ["depth", "elev"]) for (const print of [false, true]) {
      n++;
      const a = B.headingBand(w, { datum, print }), b = headingBand(w, { datum, print });
      const r = same(a.svg, b.svg);
      els += r.n;
      if (!r.diff && a.w === b.w && a.h === b.h) ok++; else if (!first) first = `w ${w} ${datum}${print ? " print" : ""} ${r.diff || `size ${b.w}x${b.h} / ${a.w}x${a.h}`}`;
    }
    check(ok === n, `heading band identity: ${ok} of ${n} (widths 560/720/900/1240, both datums, screen and print), ${els} elements agree`,
      first ? "first difference" : "", first);
  }
  // no two texts of a sheet overlap: a glyph box from the size and the em
  // advance (0.58 em for the sans descriptions and remarks, 0.62 for the
  // monospace, plus any letter-spacing), more than half a pixel on both axes,
  // a halo twin (the same string within 1.5 px) and anything in a <title>
  // excluded
  for (const w of [560, 1240]) {
    let texts = 0, hits = [];
    for (const h of HOLES) {
      const bs = flat(parseXml(columnSvg(h, { tier: "sheet", w, headings: true }))).filter(e => e.tag === "text" && e.parent !== "title").map(e => {
        const s = allText(e.el), size = +(e.attrs["font-size"] || 9);
        const em = (/SBMM Inter/.test(e.attrs.style || "") ? 0.58 : MONO_EM) + (e.attrs["letter-spacing"] ? parseFloat(e.attrs["letter-spacing"]) : 0);
        const wd = [...s].length * size * em, x = +e.attrs.x, y = +e.attrs.y, an = e.attrs["text-anchor"];
        const x0 = an === "end" ? x - wd : an === "middle" ? x - wd / 2 : x;
        return { s, x, y, x0, x1: x0 + wd, y0: y - 0.8 * size, y1: y + 0.2 * size };
      });
      texts += bs.length;
      for (let i = 0; i < bs.length; i++) for (let j = i + 1; j < bs.length; j++) {
        const a = bs[i], b = bs[j];
        if (a.s === b.s && Math.abs(a.x - b.x) < 1.5 && Math.abs(a.y - b.y) < 1.5) continue;
        if (Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > 0.5 && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > 0.5)
          hits.push(`${h.id} "${a.s}" / "${b.s}"`);
      }
    }
    check(hits.length === 0, `no two texts of a sheet overlap at w ${w} (${texts} texts, 44 holes, headings drawn)`,
      `${hits.length} overlaps`, hits.slice(0, 6).join("; "));
  }
}

const ms = Date.now() - T0;
check(ms < 10000, "under ten seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
