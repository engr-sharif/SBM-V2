// The printed boring-log sheet, in node: node test/logprint.test.mjs
// (no flag: this node strips the types when it imports a .ts file; an older
// node 22 needs --experimental-strip-types).
//
// It checks, for all 44 holes of the payload, the recorded facts of the sheet
// (43 ft a page, SB-10 on three pages, a 720-px drawing, the Letter page and
// its margins); that no two texts of any page overlap; and identity with the
// current app — js/borelogs.js, js/borewin.js and js/report.js loaded in a
// sandbox, the sheet asked for through printSheet and captured where it is
// handed to the report engine's preview — page by page (the depth ranges), the
// header text for text, each page's drawing element by element, and the whole
// document character for character; then "print all", "print area" and a set
// of made-up holes for the corners. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseXml, flat, allText, sameAttrs, barless } from "./svgcheck.mjs";
import { MONO_EM } from "../src/borelog.ts";
import { PAGE_FT, PAGE_W, PRINT_CSS, pagesOf, pageRanges, printHtml as printHtml0, areaHoles } from "../src/logprint.ts";

function printHtml(holes, opts) { return barless(printHtml0(holes, opts)); }
const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const T0 = Date.now();
const DATA = JSON.parse(fs.readFileSync(path.join(ROOT, "data/borings_logs.json"), "utf8"));
const HOLES = DATA.holes;
const DS = JSON.parse(fs.readFileSync(path.join(ROOT, "data/datasets/ds_borings2025.json"), "utf8"));
const DATE = "2026-12-01";
const MARK = "Mo Sharif - Jacobs 2026";

let fails = 0;
const check = (ok, name, got = "", ref = "") => {
  if (!ok) fails++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}${ref !== "" ? `  ref ${ref}` : ""}`);
};

// The options the current app's surroundings would supply. The waste area is
// read off the baked dataset the way js/borelogs.js areaOf reads it (ids
// normalised the same way); the lidar ground is MADE UP, deterministically per
// hole, because the analysis DEM is not in this harness: what is under test is
// what the header does with the number, and the made-up values include one
// exactly on the surveyed ground, one a few hundredths below it (which the
// current app prints as "-0.0") and one with no ground at all.
const normId = v => {
  let s = String(v == null ? "" : v).trim().toUpperCase().replace(/\s+/g, "");
  if (/^\d+[A-Z]?$/.test(s)) s = "SB-" + s;
  return s.replace(/^SB[-_]?/, "SB-");
};
const areaOf = id => { const p = DS.points.find(q => normId(q.id) === normId(id)); return p ? (p.a["Waste area"] || null) : null; };
const lidarOf = (holes) => id => {
  const i = holes.findIndex(h => h.id === id), h = holes[i];
  if (!h || h.elev == null) return null;
  if (i % 11 === 3) return NaN;
  if (i % 11 === 5) return h.elev;
  if (i % 11 === 7) return h.elev - 0.04;
  return h.elev + ((i * 7) % 9 - 4) * 0.37;
};

// The pages of a printed document, split back into their parts.
function splitDoc(html) {
  const body = html.slice(html.indexOf("<body>") + 6, html.lastIndexOf("</body>"));
  return body.split(`<div class="pg">`).slice(1).map(p => {
    const s0 = p.indexOf("<svg"), s1 = p.indexOf("</svg>") + 6;
    return { header: p.slice(0, s0), svg: p.slice(s0, s1), rest: p.slice(s1) };
  });
}
// The facts in a header, as [label, value] pairs, plus its title-block text.
function facts(header) {
  const out = [...header.matchAll(/<div><span>(.*?)<\/span><b>(.*?)<\/b><\/div>/g)].map(m => [m[1], m[2]]);
  const t = header.match(/<h1>(.*?)<\/h1>[\s\S]*?class="sub">([\s\S]*?)<\/div>[\s\S]*?class="pgno">(.*?)<\/div>/);
  const fl = header.match(/class="flags">(.*?)<\/div>/);
  return { title: t ? [t[1], t[2].replace(/\s+/g, " "), t[3]] : null, facts: out, flags: fl ? fl[1] : null };
}

// ---- 1. the recorded facts of the sheet --------------------------------------
const PORT = new Map();
{
  let ok = 0; const bad = [];
  for (const h of HOLES) {
    try {
      const pgs = pagesOf(h, { date: DATE, area: areaOf, lidar: lidarOf(HOLES), mark: MARK });
      for (const p of pgs) { const root = parseXml(p.svg); if (root.tag !== "svg") throw new Error("not an svg"); p.els = flat(root); }
      PORT.set(h.id, pgs); ok++;
    } catch (e) { bad.push(`${h.id}: ${e.message}`); }
  }
  check(ok === 44 && HOLES.length === 44, "every hole: pagesOf runs and every page's drawing parses", `${ok} of ${HOLES.length}`, bad.join("; "));
  check(PAGE_FT === 43 && PAGE_W === 720, "43 ft a page, a 720-px drawing (js/borewin.js PAGE_FT, the sheet's svg width)");

  const sb10 = PORT.get("SB-10");
  const h10 = HOLES.find(h => h.id === "SB-10");
  check(sb10.length === 3 && sb10.map(p => `${p.from}-${p.to}`).join(" ") === `0-43 43-86 86-${h10.depth}`,
    "SB-10, the deepest hole at 126.4 ft, prints on three pages", sb10.map(p => `${p.from}-${p.to}`).join(" "));

  let wide = 0, tall = 0, pages = 0, headed = 0, numbered = 0;
  for (const [id, pgs] of PORT) pgs.forEach((p, i) => {
    pages++;
    const a = p.els[0].attrs;
    if (a.width === "720" && a.viewBox.startsWith("0 0 720 ")) wide++;
    // 30 px of headings, 19.2 px a foot, a 10 px foot
    if (Math.abs(+a.height - (30 + (p.to - p.from) * 19.2 + 10)) < 1) tall++;
    if (p.els.some(e => e.tag === "text" && e.text === "FT BGS")) headed++;
    if (p.header.includes(`page ${i + 1} of ${pgs.length}<br>1&Prime; = 5&prime;<br>${DATE}`) && p.header.includes(`<h1>Boring ${id}</h1>`)) numbered++;
  });
  const most = Math.max(...[...PORT.values()].flat().map(p => p.to - p.from));
  check(wide === pages, "every page's drawing is 720 px wide (7.5 in at 96 dpi)", `${wide} of ${pages}`);
  check(tall === pages && most <= 43, "every page's drawing is 30 + 19.2 px a foot + 10 px tall, and no page draws more than 43 ft", `${tall} of ${pages}, most ${most} ft`);
  check(headed === pages, "the column headings are drawn again on every page", `${headed} of ${pages}`);
  check(numbered === pages, "every page's header names the hole and says page i of n, 1″ = 5′ and the date", `${numbered} of ${pages}`);
  console.log(`     ${pages} pages for 44 holes: ${[...PORT].filter(([, p]) => p.length > 1).map(([id, p]) => `${id} ${p.length}`).join(", ")}, the rest one each`);

  check(PRINT_CSS.includes("@page { size: letter portrait; margin: 0.35in; }") && PRINT_CSS.includes(".pg{width:720px;")
      && PRINT_CSS.includes("page-break-after:always") && PRINT_CSS.includes(".pg:last-child{page-break-after:auto}")
      && PRINT_CSS.includes("svg{display:block;width:720px;height:auto}"),
    "the print stylesheet: Letter portrait at 0.35 in margins, a break after every page but the last, the drawing held at 720 px");

  // the header's facts for SB-10, read off the payload
  const F = facts(sb10[0].header);
  const fv = k => (F.facts.find(r => r[0] === k) || [])[1];
  check(fv("Total depth") === `${h10.depth} ft` && fv("Bedrock") === `${h10.contacts.bedrock_top.toFixed(1)} ft`
      && fv("Native contact") === `${h10.contacts.native_contact.toFixed(1)} ft`
      && fv("Groundwater") === `${h10.water.depth.toFixed(1)} ft${h10.water.perched ? " perched" : ""}`
      && F.flags === `${h10.contacts.flags.join(" · ")} — not reconciled`,
    "SB-10: total depth, bedrock, native contact, water and the flags line read off the payload", F.facts.map(r => r.join("=")).join("; "));
  // the lidar difference as the current app prints it: signed, to a tenth,
  // "-0.0" a few hundredths below the surveyed ground, "0.0" exactly on it,
  // and nothing at all where the ground is not a number
  const grounds = [...PORT.values()].map(p => facts(p[0].header).facts[0][1]);
  check(grounds.some(g => g.endsWith("(Δ lidar -0.0)")) && grounds.some(g => g.endsWith("(Δ lidar 0.0)"))
      && grounds.some(g => /\(Δ lidar \+\d/.test(g)) && grounds.some(g => !g.includes("Δ")),
    "the lidar difference: \"+\" above, \"-0.0\" just below, \"0.0\" on the ground, left out with no ground");
  check(F.facts.map(r => r[0]).join(",") === "Ground elev,Native contact,Bedrock,Groundwater,Total depth,Base elev,E / N,Lat / long,Drilled,Method,Logged / checked,Driller",
    "the header's twelve facts in the window strip's order");
  const doc = printHtml(HOLES.slice(0, 3), { date: DATE });
  check((doc.match(/class="lg"/g) || []).length === 1 && doc.lastIndexOf('class="lg"') > doc.lastIndexOf('<div class="pg">'),
    "the legend is printed once, on the last page of the document");
  check(/<div class="ft"><\/div>/.test(doc) && /waste area not assigned/.test(doc) && !/Δ lidar/.test(doc),
    "with no options: no mark in the foot, no waste area, no lidar difference — nothing invented");
  const t = printHtml([HOLES[0]]).match(/class="ft2">.*?· (\d{4}-\d\d-\d\d)</);
  check(t && t[1] === new Date().toISOString().slice(0, 10), "left out, the date is today's in UTC", t && t[1]);
}

// ---- 2. no two texts of a page overlap ----------------------------------------
// The measure of borelog.test.mjs section 5: a glyph box from the size and the
// em advance, more than half a pixel on both axes, a halo twin and anything in
// a <title> excluded.
{
  let texts = 0, n = 0; const hits = [];
  for (const [id, pgs] of PORT) for (const p of pgs) {
    n++;
    const bs = p.els.filter(e => e.tag === "text" && e.parent !== "title").map(e => {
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
        hits.push(`${id} ${p.from}-${p.to} "${a.s}" / "${b.s}"`);
    }
  }
  check(hits.length === 0, `no two texts of any page overlap (${texts} texts on ${n} pages)`, `${hits.length} overlaps`, hits.slice(0, 6).join("; "));
}

// ---- 3. identity with the current app ----------------------------------------
// The three files loaded in one sandbox, with the formatters they read as
// globals taken from js/util.js, a fake document that swallows what the report
// engine's preview builds, and a clock fixed at the test's date. The document
// is captured where printSheet hands it to SBMM.report.present.
const util = fs.readFileSync(path.join(ROOT, "js/util.js"), "utf8");
const pick = re => { const m = util.match(re); if (!m) throw new Error(`not in util.js: ${re}`); return m[0]; };
const helpers = [/const fmt = [\s\S]*?\n(?=const )/, /const fmt0 = .*\n/, /const clamp = .*\n/, /const esc = .*\n/].map(pick).join("");
const node = () => ({ dataset: {}, style: {}, classList: { add() {} }, addEventListener() {}, appendChild() {}, remove() {},
  insertAdjacentHTML() {}, querySelector: () => null, set innerHTML(_) {} });
const ctx = {
  console, SBMM_DATA: { borings_logs: DATA }, toast() {}, scrollIntoPane: () => null, download() {},
  document: { createElement: node, body: node(), addEventListener() {}, removeEventListener() {} },
};
ctx.window = ctx;
ctx.$ = () => node();
ctx.SBMM = { results: { card: () => node(), appendNote() {}, checkEmpty() {} } };
vm.createContext(ctx);
vm.runInContext(`{ const D0 = Date; Date = class extends D0 { constructor(...a) { if (a.length) super(...a); else super("${DATE}T12:00:00Z"); } }; }`, ctx);
for (const f of ["js/borelogs.js", "js/borewin.js", "js/report.js"])
  vm.runInContext((f === "js/borelogs.js" ? helpers : "") + fs.readFileSync(path.join(ROOT, f), "utf8") + "\nthis.SBMM = SBMM;", ctx, { filename: f });
const S = ctx.SBMM;
// the app's surroundings, switched on and off
const withSurroundings = (on, holes) => {
  if (on) {
    S.datasets = { byId: id => id === "borings2025" ? DS : null };
    const lid = lidarOf(holes);
    S.elev = (x, y) => { const h = holes.find(q => q.x === x && q.y === y); return [h ? lid(h.id) : NaN, "dem"]; };
    S.watermark = { text: () => MARK };
  } else { delete S.datasets; delete S.elev; delete S.watermark; }
};
// (the documents are compared with the N bars' lengths left out of both: see `barless`)
const ref = ids => { const html = S.borewin.printSheet(ids); return html === S.report.lastHTML() ? barless(html) : null; };

// one document compared page by page, header by header, element by element
function compareDocs(refHtml, myHtml, label, holes) {
  const R = splitDoc(refHtml), M = splitDoc(myHtml);
  const out = { pages: R.length, same: refHtml === myHtml, pageCount: R.length === M.length, headers: 0, facts: 0, svgs: 0, els: 0, rests: 0, first: "" };
  const note = s => { if (!out.first) out.first = `${label} ${s}`; };
  if (!out.pageCount) note(`pages ${M.length} / ${R.length}`);
  for (let i = 0; i < Math.min(R.length, M.length); i++) {
    const r = R[i], m = M[i];
    if (r.header === m.header) out.headers++; else note(`page ${i + 1} header`);
    if (JSON.stringify(facts(r.header)) === JSON.stringify(facts(m.header))) out.facts++; else note(`page ${i + 1} facts`);
    if (r.rest === m.rest) out.rests++; else note(`page ${i + 1} foot`);
    const re = flat(parseXml(r.svg)), me = flat(parseXml(m.svg));
    let ok = re.length === me.length;
    for (let j = 0; ok && j < re.length; j++) {
      const a = re[j], b = me[j];
      const d = a.tag !== b.tag ? `tag ${a.tag} / ${b.tag}` : sameAttrs(a.attrs, b.attrs) || (a.text !== b.text ? `text "${a.text}" / "${b.text}"` : "");
      if (d) { ok = false; note(`page ${i + 1} #${j} <${a.tag}> ${d}`); } else out.els++;
    }
    if (!re.length || re.length !== me.length) note(`page ${i + 1} ${me.length} / ${re.length} elements`);
    if (ok) out.svgs++;
  }
  // the depth ranges: the current app's own pagesFor, hole by hole
  out.ranges = holes.every(h => JSON.stringify(S.borewin.pagesFor(h)) === JSON.stringify(pageRanges(h)));
  if (!out.ranges) note("depth ranges");
  return out;
}
const sum = rs => rs.reduce((a, r) => ({ pages: a.pages + r.pages, headers: a.headers + r.headers, facts: a.facts + r.facts, svgs: a.svgs + r.svgs,
  els: a.els + r.els, rests: a.rests + r.rests, same: a.same + (r.same ? 1 : 0), counts: a.counts + (r.pageCount ? 1 : 0), ranges: a.ranges + (r.ranges ? 1 : 0),
  first: a.first || r.first }), { pages: 0, headers: 0, facts: 0, svgs: 0, els: 0, rests: 0, same: 0, counts: 0, ranges: 0, first: "" });

for (const on of [true, false]) {
  withSurroundings(on, HOLES);
  const opts = on ? { date: DATE, area: areaOf, lidar: lidarOf(HOLES), mark: MARK } : { date: DATE };
  const rs = HOLES.map(h => compareDocs(ref([h.id]), printHtml([h], opts), h.id, [h]));
  const t = sum(rs);
  const what = on ? "with the waste area, the lidar ground and the watermark" : "with none of the app's surroundings";
  check(t.counts === 44 && t.ranges === 44, `identity ${what}: the number of pages and each page's depth range, 44 holes`, `${t.counts} counts, ${t.ranges} range lists of 44`, t.first);
  check(t.headers === t.pages && t.facts === t.pages, `identity ${what}: every page's header, text for text (${t.pages} pages)`, `${t.headers} headers, ${t.facts} fact lists`, t.first);
  check(t.svgs === t.pages, `identity ${what}: every page's drawing element by element (${t.els} elements on ${t.pages} pages)`, `${t.svgs} of ${t.pages}`, t.first);
  check(t.rests === t.pages && t.same === 44, `identity ${what}: the legend and the foot, and the whole document character for character`, `${t.rests} feet, ${t.same} of 44 documents`, t.first);
}

// "print all" (every hole, in the payload's id order, as one document) and
// "print area" (every hole of a waste area). printArea itself reads the log
// window's current hole, which needs the window open, so the area lists are
// taken from the current app's areas(), as printArea takes them, and compared
// with the port's areaHoles for every hole; then each area is printed.
{
  withSurroundings(true, HOLES);
  const opts = { date: DATE, area: areaOf, lidar: lidarOf(HOLES), mark: MARK };
  const ids = S.borelogs.ids();
  const r = compareDocs(ref(ids), printHtml(ids.map(id => HOLES.find(h => h.id === id)), opts), "print all", HOLES);
  check(r.same && r.svgs === r.pages && r.headers === r.pages, `print all: ${r.pages} pages in one document, identical`, `${r.svgs} drawings, ${r.headers} headers`, r.first);
  const areas = S.borelogs.areas();
  let listed = 0; const off = [];
  for (const h of HOLES) {
    const a = S.borelogs.areaOf(h.id);
    const refIds = a ? (areas.get(a) || [h.id]) : [h.id];
    const mine = areaHoles(HOLES, h.id, areaOf).map(q => q.id);
    if (JSON.stringify(refIds) === JSON.stringify(mine)) listed++; else off.push(h.id);
  }
  check(listed === 44, "print area: the holes printed with each hole, as the current app lists them", `${listed} of 44`, off.join(" "));
  let same = 0, n = 0; const bad = [];
  for (const [a, list] of areas) {
    if (a === "not assigned") continue;
    n++;
    if (ref(list) === printHtml(list.map(id => HOLES.find(h => h.id === id)), opts)) same++; else bad.push(a);
  }
  check(same === n && n > 0, `print area: each of the ${n} waste areas printed as one document, identical`, `${same} of ${n}`, bad.join("; "));
  console.log(`     waste areas: ${[...areas].map(([a, l]) => `${a} (${l.length})`).join(", ")}`);
}

// Made-up holes for the corners the payload does not reach: a depth of exactly
// one and two pages, no depth at all, no surveyed ground, no lat/long, one day
// of drilling, no water record, water not encountered, no methods, no flags,
// and characters the HTML has to escape in the names.
{
  const base = HOLES.find(h => h.id === "SB-9");
  let nx = 0;
  const mk = (id, ch) => ({ ...structuredClone(base), id, x: base.x + 10 * ++nx, ...ch });
  const SYN = [
    mk("SB-901", { depth: 43 }),
    mk("SB-902", { depth: 86 }),
    mk("SB-903", { depth: 0 }),
    mk("SB-904", { elev: null }),
    mk("SB-905", { lat: null, lon: null, date_end: base.date_start }),
    mk("SB-906", { water: null, methods: [], contacts: { ...base.contacts, flags: [] } }),
    mk("SB-907", { water: { ...base.water, encountered: false }, logger: "O'Neil & <Sons>", checked_by: "", method_words: "" }),
    mk("SB-908", { depth: 43.04, contacts: { ...base.contacts, native_contact: null, bedrock_top: null } }),
  ];
  ctx.SBMM_DATA = { borings_logs: { ...DATA, holes: SYN } };
  vm.runInContext("window.SBMM_DATA = SBMM_DATA;", ctx);
  withSurroundings(true, SYN);
  const opts = { date: DATE, area: areaOf, lidar: lidarOf(SYN), mark: MARK };
  const rs = SYN.map(h => { try { return compareDocs(ref([h.id]), printHtml([h], opts), h.id, [h]); } catch (e) { return { pages: 0, first: `${h.id} threw ${e.message}` }; } });
  const t = sum(rs);
  check(t.same === SYN.length && t.svgs === t.pages && t.headers === t.pages && t.counts === SYN.length && t.ranges === SYN.length,
    `made-up corner holes: ${SYN.length} documents, ${t.pages} pages, identical`, `${t.same} documents, ${t.svgs} drawings, ${t.headers} headers`, t.first);
  const r3 = pageRanges(SYN[2]);
  check(pageRanges(SYN[0]).length === 1 && pageRanges(SYN[1]).length === 2 && r3.length === 1 && r3[0][0] === 0 && r3[0][1] === 0 && pageRanges(SYN[7]).length === 2,
    "a hole of exactly 43 ft is one page, 86 ft two, 43.04 ft two, and a hole with no depth one page from 0 to 0");
  ctx.SBMM_DATA = { borings_logs: DATA };
  vm.runInContext("window.SBMM_DATA = SBMM_DATA;", ctx);
}

const ms = Date.now() - T0;
check(ms < 30000, "under thirty seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
