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
import { summary, lead, stripLog, logCsv, classColor, textBox, PALETTE } from "../src/borelog.ts";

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

// ---- a small XML reader: throws on anything that is not well-formed --------
const ENT = /&(?:amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/y;
function unent(s) {
  return s.replace(/&(amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/g, (_, e) =>
    ({ amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" })[e]
    ?? String.fromCodePoint(e[1] === "x" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10)));
}
function checkText(s, at) {
  for (let i = s.indexOf("&"); i >= 0; i = s.indexOf("&", i + 1)) {
    ENT.lastIndex = i;
    if (!ENT.test(s)) throw new Error(`bad entity at ${at + i}`);
  }
  if (s.includes("<")) throw new Error(`stray < at ${at}`);
}
/** -> the root element: { tag, attrs, kids: [element | string] } */
function parseXml(src) {
  let i = 0;
  const stack = [{ tag: "#doc", attrs: {}, kids: [] }];
  const NAME = /[A-Za-z_:][\w:.-]*/y;
  while (i < src.length) {
    const lt = src.indexOf("<", i);
    const chunk = lt < 0 ? src.slice(i) : src.slice(i, lt);
    if (chunk) { checkText(chunk, i); if (stack.length === 1 && chunk.trim()) throw new Error("text outside the root"); stack.at(-1).kids.push(unent(chunk)); }
    if (lt < 0) break;
    i = lt;
    if (src.startsWith("</", i)) {
      NAME.lastIndex = i + 2;
      const m = NAME.exec(src);
      if (!m || src[NAME.lastIndex] !== ">") throw new Error(`bad close tag at ${i}`);
      const top = stack.pop();
      if (!top || top.tag !== m[0]) throw new Error(`</${m[0]}> closes <${top && top.tag}> at ${i}`);
      i = NAME.lastIndex + 1;
      continue;
    }
    NAME.lastIndex = i + 1;
    const m = NAME.exec(src);
    if (!m) throw new Error(`bad tag at ${i}`);
    const el = { tag: m[0], attrs: {}, kids: [] };
    let j = NAME.lastIndex;
    for (;;) {
      const ws = /\s*/y; ws.lastIndex = j; ws.exec(src); const had = ws.lastIndex > j; j = ws.lastIndex;
      if (src.startsWith("/>", j)) { j += 2; stack.at(-1).kids.push(el); break; }
      if (src[j] === ">") { j += 1; stack.at(-1).kids.push(el); stack.push(el); break; }
      if (!had) throw new Error(`attribute without a space at ${j}`);
      NAME.lastIndex = j;
      const a = NAME.exec(src);
      if (!a || src[NAME.lastIndex] !== "=" || src[NAME.lastIndex + 1] !== '"') throw new Error(`bad attribute at ${j}`);
      const end = src.indexOf('"', NAME.lastIndex + 2);
      if (end < 0) throw new Error(`unterminated attribute at ${j}`);
      const v = src.slice(NAME.lastIndex + 2, end);
      checkText(v, NAME.lastIndex + 2);
      if (a[0] in el.attrs) throw new Error(`duplicate attribute ${a[0]} at ${j}`);
      el.attrs[a[0]] = unent(v);
      j = end + 1;
    }
    i = j;
  }
  if (stack.length !== 1) throw new Error(`<${stack.at(-1).tag}> never closed`);
  const roots = stack[0].kids.filter(k => typeof k !== "string");
  if (roots.length !== 1) throw new Error(`${roots.length} root elements`);
  return roots[0];
}
/** every element in document order, with its own text and its parent's tag */
function flat(root) {
  const out = [];
  const walk = (el, parent) => {
    out.push({ tag: el.tag, attrs: el.attrs, text: el.kids.filter(k => typeof k === "string").join(""), parent, el });
    for (const k of el.kids) if (typeof k !== "string") walk(k, el.tag);
  };
  walk(root, null);
  return out;
}
const allText = el => el.kids.map(k => typeof k === "string" ? k : allText(k)).join("");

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
  const B = ctx.SBMM.borelogs;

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
  const num = v => v !== "" && /^-?\d*\.?\d+$/.test(v);
  const sameAttrs = (a, b) => {
    const ka = Object.keys(a).sort(), kb = Object.keys(b).sort();
    if (ka.join() !== kb.join()) return `attributes ${ka.join(",")} / ${kb.join(",")}`;
    for (const k of ka) {
      if (num(a[k]) && num(b[k])) { if (Math.abs(+a[k] - +b[k]) > 0.01) return `${k} ${a[k]} / ${b[k]}`; }
      else if (a[k] !== b[k]) return `${k} "${a[k]}" / "${b[k]}"`;
    }
    return "";
  };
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

const ms = Date.now() - T0;
check(ms < 10000, "under ten seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
