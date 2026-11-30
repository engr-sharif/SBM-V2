// The fence module, in node: node test/fence.test.mjs
//
// The current app's own fence (js/fence.js, with js/borelogs.js for the
// columns, js/dxf.js for the writer and the formatters of js/util.js) is
// loaded in a sandbox whose ground is an analytic surface — a tilted plane
// with a ripple, and a rectangle with no ground at all, so a profile breaks —
// and the module is handed the SAME function. For each case both are asked
// for the same fence and compared: the projected holes, the ground profile,
// the correlation, the derived props, the card's rows, the CSV and the DXF
// exactly, and the SVG element by element. Then the numbers the handover file
// records for FENCE SB-9 SB-10 SB-11, and that no two texts of a drawing
// overlap. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseXml, flat, allText, sameAttrs } from "./svgcheck.mjs";
import { textBox, column, columnSvg } from "../src/borelog.ts";
import {
  derive, drawFence, fenceCsv, fenceDxf, fenceDxfEntities, fenceRows, projectHoles, groundProfile,
  spanCorrelation, indexHoles, staLabel,
} from "../src/fence.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const T0 = Date.now();
const DATA = JSON.parse(fs.readFileSync(path.join(ROOT, "data/borings_logs.json"), "utf8"));
const HOLES = DATA.holes;
const IDX = indexHoles(HOLES);
const hole = id => IDX.byId(id);

let fails = 0;
const check = (ok, name, got = "", ref = "") => {
  if (!ok) fails++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}${ref !== "" ? `  ref ${ref}` : ""}`);
};
// NaN survives as "NaN" so a sample with no ground is compared, not dropped
const J = v => JSON.stringify(v, (_k, x) => typeof x === "number" && !isFinite(x) ? String(x) : x);

// ---- the ground: a tilted plane with a ripple, and a hole in it ----------------
const NOGROUND = { x0: 6373150, x1: 6373230, y0: 2127000, y1: 2127800 };
function groundZ(x, y) {
  if (x >= NOGROUND.x0 && x <= NOGROUND.x1 && y >= NOGROUND.y0 && y <= NOGROUND.y1) return null;
  return 1360 + 0.07 * (x - 6372900) + 0.02 * (y - 2127400) + 3 * Math.sin(x / 37) * Math.cos(y / 53);
}

// ---- the current app, in a sandbox -----------------------------------------------
const util = fs.readFileSync(path.join(ROOT, "js/util.js"), "utf8");
const pick = (src, re, what) => { const m = src.match(re); if (!m) throw new Error(`not in ${what}: ${re}`); return m[0]; };
const helpers = [/const fmt = [\s\S]*?\n(?=const )/, /const fmt0 = .*\n/, /const clamp = .*\n/, /const esc = .*\n/,
  /const dist2d = .*\n/, /function lineLength\(p\) .*\n/].map(re => pick(util, re, "util.js")).join("");
const staSrc = pick(fs.readFileSync(path.join(ROOT, "js/sections.js"), "utf8"),
  /function staLabel\(s\) \{[\s\S]*?\n  \}/, "sections.js");
const ctx = { console, SBMM_DATA: { borings_logs: DATA }, toast() {}, document: { createElement: () => ({}) } };
ctx.window = ctx;
ctx.SBMM = { elev: (x, y) => { const z = groundZ(x, y); return [z == null ? NaN : z, "test"]; } };
vm.createContext(ctx);
vm.runInContext(helpers
  + fs.readFileSync(path.join(ROOT, "js/borelogs.js"), "utf8")
  + fs.readFileSync(path.join(ROOT, "js/dxf.js"), "utf8")
  + fs.readFileSync(path.join(ROOT, "js/fence.js"), "utf8")
  + `\nSBMM.sections = { staLabel: (function () { ${staSrc}; return staLabel; })() };\nthis.SBMM = SBMM;`, ctx);
const F = ctx.SBMM.fence, BL = ctx.SBMM.borelogs, DXF = ctx.SBMM.dxf;
// what crosses the sandbox comes back through JSON, so the two sides compare as plain data
const plain = v => JSON.parse(J(v));

// ---- the cases ------------------------------------------------------------------------
const xy = id => [hole(id).x, hole(id).y];
const [a9, a11] = [xy("SB-9"), xy("SB-11")];
const ux = (a11[0] - a9[0]) / Math.hypot(a11[0] - a9[0], a11[1] - a9[1]);
const uy = (a11[1] - a9[1]) / Math.hypot(a11[0] - a9[0], a11[1] - a9[1]);
const swathLine = [[a9[0] - 60 * ux, a9[1] - 60 * uy], [a11[0] + 60 * ux, a11[1] + 60 * uy]];
const thr = ["SB-9", "SB-10", "SB-11"];
const CASES = [];
for (const ve of [1, 2, 5]) CASES.push({ name: `through SB-9 SB-10 SB-11, ${ve}x`, spec: { pts: thr.map(xy), through: thr.slice(), swath_ft: 0, ve } });
for (const ve of [1, 2, 5]) CASES.push({ name: `swath 150 ft, ${ve}x`, spec: { pts: swathLine, swath_ft: 150, ve } });
CASES.push({ name: "swath 260 ft, 2x", spec: { pts: swathLine, swath_ft: 260, ve: 2 } });
CASES.push({ name: "a bend, 300 ft, 2x", spec: { pts: [[a9[0] - 60, a9[1] + 30], [xy("SB-10")[0], xy("SB-10")[1] + 80], [a11[0] + 60, a11[1] - 20]], swath_ft: 300, ve: 2 } });
CASES.push({ name: "one hole, 50 ft, 5x", spec: { pts: [[a9[0] - 100, a9[1] - 10], [a9[0] + 100, a9[1] + 10]], swath_ft: 50, ve: 5 } });
CASES.push({ name: "no hole, 2x", spec: { pts: [[a9[0], a9[1] + 6000], [a11[0], a11[1] + 6000]], swath_ft: 150, ve: 2 } });
CASES.push({ name: "through an unknown id and SB-9", spec: { pts: [[a9[0] - 100, a9[1]], [a9[0] + 100, a9[1]]], through: ["SB-999", "sb9"], swath_ft: 0, ve: 2 } });
const WIDTHS = [900, 600, 360];

const origFence = spec => {
  const f = { pts: spec.pts.map(q => q.slice()), props: { ...spec, pts: undefined } };
  delete f.props.pts;
  F.derive(f);
  return f;
};

// ---- the SVG comparison and the overlap check ------------------------------------
// every text with its absolute box: a column's texts sit inside a translate()
function textBoxes(root) {
  const out = [];
  const walk = (el, dx) => {
    const m = /translate\(([-\d.]+),([-\d.]+)\)/.exec(el.attrs.transform || "");
    const ox = dx + (m ? +m[1] : 0);
    if (el.tag === "text") {
      const s = allText(el);
      out.push({ s, b: textBox(ox + +el.attrs.x, +el.attrs.y, s, +(el.attrs["font-size"] || 9), el.attrs["text-anchor"] || null) });
    }
    for (const k of el.kids) if (typeof k !== "string") walk(k, ox);
  };
  walk(root, 0);
  return out;
}
function overlaps(root) {
  const bs = textBoxes(root), hits = [];
  for (let i = 0; i < bs.length; i++) for (let j = i + 1; j < bs.length; j++) {
    const a = bs[i].b, b = bs[j].b;
    const ov = Math.min(Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0), Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0));
    if (ov > 1) hits.push(`"${bs[i].s}" / "${bs[j].s}" ${ov.toFixed(1)} px`);
  }
  return { n: bs.length, hits };
}
// The port may leave a text out (one that would land on another) and give the
// line it belongs to a <title> carrying it; every other element must match:
// tag, numeric attributes to 0.01, every other attribute and the text exactly.
function compareSvg(refSvg, mineSvg) {
  const ref = flat(parseXml(refSvg)), mine = flat(parseXml(mineSvg));
  const titles = mine.filter(e => e.tag === "title").map(e => allText(e.el));
  const diffs = [], elided = [], unaccounted = [];
  let i = 0, j = 0, titled = 0;
  while (i < ref.length || j < mine.length) {
    const r = ref[i], m = mine[j];
    if (r && m && r.tag === m.tag && r.text === m.text && !sameAttrs(r.attrs, m.attrs)) { i++; j++; continue; }
    if (m && m.tag === "title" && m.parent === "line" && !(r && r.tag === "title")) { titled++; j++; continue; }
    if (r && r.tag === "text" && (!m || m.tag !== "text" || m.text !== r.text)) {
      elided.push(r.text);
      if (!titles.some(t => t.split(" · ").includes(r.text) || t.includes(r.text))) unaccounted.push(r.text);
      i++; continue;
    }
    diffs.push(`#${i} <${r ? r.tag : "-"}>/<${m ? m.tag : "-"}>: ${r && m ? (r.tag !== m.tag ? "tag" : r.text !== m.text ? `text "${r.text}" / "${m.text}"` : sameAttrs(r.attrs, m.attrs)) : "missing"}`);
    i++; j++;
  }
  return { n: ref.length, diffs, elided, unaccounted, titled };
}

// ---- 1. identity, case by case -----------------------------------------------------------
const tally = { proj: 0, ground: 0, corr: 0, props: 0, rows: 0, csv: 0, dxfEnt: 0, dxf: 0, svg: 0, svgEls: 0 };
const bad = Object.fromEntries(Object.keys(tally).map(k => [k, []]));
const over = [], elidedAll = [], unaccountedAll = [];
let drawings = 0, textsSeen = 0, titledAll = 0;
for (const c of CASES) {
  const s = c.spec;
  const fo = origFence(s);
  const fm = derive(s, IDX, groundZ);
  // projection and ground straight from the two functions
  const pO = plain(F.projectHoles(s.pts, s.swath_ft, s.through));
  const pM = plain(projectHoles(IDX, s.pts, s.swath_ft, s.through));
  if (J(pO) === J(pM) && J(pO) === J(plain(fo._fen.holes)) && J(pM) === J(plain(fm.holes))) tally.proj++; else bad.proj.push(c.name);
  const gO = plain(F.groundProfile(s.pts, s.ground_step_ft)), gM = plain(groundProfile(s.pts, groundZ, s.ground_step_ft));
  if (J(gO) === J(gM) && J(gM) === J(plain(fm.ground)) && J(gO) === J(plain(fo._fen.ground))) tally.ground++; else bad.ground.push(c.name);
  // the correlation of every neighbouring pair
  let corrOk = true;
  for (let i = 0; i + 1 < fm.holes.length; i++) {
    const a = fm.holes[i].id, b = fm.holes[i + 1].id;
    if (J(plain(F.spanCorrelation(a, b))) !== J(plain(spanCorrelation(hole(a), hole(b))))) corrOk = false;
  }
  if (corrOk) tally.corr++; else bad.corr.push(c.name);
  const scal = o => ({ zTop: o.zTop, zBot: o.zBot, gLo: o.gLo, gHi: o.gHi, total: o.total });
  const propsO = plain(fo.props), propsM = plain(fm.props);
  if (J(propsO) === J(propsM) && J(scal(fo._fen)) === J(scal(fm))) tally.props++; else bad.props.push(`${c.name}: ${J(propsO)} / ${J(propsM)}`);
  if (J(plain(F.rows(fo))) === J(fenceRows(fm))) tally.rows++; else bad.rows.push(c.name);
  if (F.csvText(fo) === fenceCsv(fm)) tally.csv++; else bad.csv.push(c.name);
  const eO = F.dxfEntities(fo), eM = fenceDxfEntities(fm);
  if (J(plain(eO)) === J(eM)) tally.dxfEnt++; else bad.dxfEnt.push(c.name);
  if (DXF.writeEntities(eO.layers, eO.entities) === fenceDxf(fm)) tally.dxf++; else bad.dxf.push(c.name);
  for (const w of WIDTHS) {
    const dO = F.drawSvg(fo, { w }), dM = drawFence(fm, { w });
    const cmp = compareSvg(dO.svg, dM.svg);
    tally.svgEls += cmp.n;
    drawings++;
    titledAll += cmp.titled;
    for (const t of cmp.elided) elidedAll.push(`${c.name} @${w}: "${t}"`);
    for (const t of cmp.unaccounted) unaccountedAll.push(`${c.name} @${w}: "${t}"`);
    const left = dM.left.slice().sort().join("|"), el = cmp.elided.slice().sort().join("|");
    if (left !== el) cmp.diffs.push(`left out ${left} / elided ${el}`);
    const nums = ["w", "h", "drawH", "hppf", "vppf", "zTop", "zBot", "total", "bands", "units", "pinch", "spans"];
    const numDiff = nums.filter(k => dO[k] !== dM[k]);
    if (!cmp.diffs.length && !numDiff.length && J(plain(dO.links)) === J(dM.links)) tally.svg++;
    else bad.svg.push(`${c.name} @${w}: ${[...numDiff, ...cmp.diffs.slice(0, 3)].join("; ")}`);
    const ov = overlaps(parseXml(dM.svg));
    textsSeen += ov.n;
    for (const h of ov.hits) over.push(`${c.name} @${w}: ${h}`);
  }
}
const N = CASES.length;
check(tally.proj === N, "identity: the projected holes (ids, stations, offsets, feet)", `${tally.proj} of ${N}`, bad.proj.join("; "));
check(tally.ground === N, "identity: the ground profile, a break where there is no ground", `${tally.ground} of ${N}`, bad.ground.join("; "));
check(tally.corr === N, "identity: the correlation of every span (bands, links, pinch-outs)", `${tally.corr} of ${N}`, bad.corr.join("; "));
check(tally.props === N, "identity: the derived props and the datum", `${tally.props} of ${N}`, bad.props.join("; "));
check(tally.rows === N, "identity: the card's rows", `${tally.rows} of ${N}`, bad.rows.join("; "));
check(tally.csv === N, "identity: the CSV, character for character", `${tally.csv} of ${N}`, bad.csv.join("; "));
check(tally.dxfEnt === N, "identity: the DXF's layers and entities", `${tally.dxfEnt} of ${N}`, bad.dxfEnt.join("; "));
check(tally.dxf === N, "identity: the DXF text, character for character", `${tally.dxf} of ${N}`, bad.dxf.join("; "));
check(tally.svg === drawings, `identity: the SVG element by element (${tally.svgEls} elements in ${drawings} drawings at ${WIDTHS.join(", ")} px)`,
  `${tally.svg} of ${drawings}`, bad.svg.slice(0, 4).join(" | "));
check(over.length === 0, `no two texts of a drawing overlap by more than a pixel (${textsSeen} texts, ${drawings} drawings)`,
  `${over.length} overlaps`, over.join("; "));
check(unaccountedAll.length === 0, "every text left out is in a <title> of the line it belongs to",
  `${elidedAll.length - unaccountedAll.length} of ${elidedAll.length}`, unaccountedAll.join("; "));
console.log(`     left out where the current app overprints, ${elidedAll.length} texts (${titledAll} titles added):`);
for (const e of elidedAll) console.log(`       ${e}`);

// ---- 2. the plate, the backdrop hook, and no alignment -------------------------------------
{
  const s = CASES[0].spec;
  const fo = origFence(s), fm = derive(s, IDX, groundZ);
  const plate = "rgba(11,16,19,.62)";
  const a = compareSvg(F.drawSvg(fo, { w: 900, bg: plate }).svg, drawFence(fm, { w: 900, bg: plate }).svg);
  const b = compareSvg(F.drawSvg(fo, { w: 900, bg: false }).svg, drawFence(fm, { w: 900, bg: false }).svg);
  check(!a.diffs.length && !b.diffs.length, "identity: a translucent plate, and no plate", `${a.diffs.length + b.diffs.length} differences`, [...a.diffs, ...b.diffs].slice(0, 3).join("; "));
  // the TEM hook is not exercised against the original (it reads a model the
  // sandbox does not have); asked with no picture it says so on the rule line
  const fmT = derive({ ...s, tem: true }, IDX, groundZ);
  const d = drawFence(fmT, { w: 900, backdrop: () => null });
  check(d.svg.includes("outside the TEM survey") && !d.svg.includes("<image"), "the TEM hook: no picture, and the rule says the fence is outside the survey");
  const d2 = drawFence(fmT, { w: 900, backdrop: () => ({ url: "data:image/png;base64,AA==", covered: 0.5, label: " resistivity " }) });
  check(d2.svg.includes('class="fntem"') && d2.svg.includes("TEM resistivity behind"), "the TEM hook: a picture behind the section, named on the rule line");
  const short = { pts: [a9], swath_ft: 150, ve: 2 };
  check(derive(short, IDX, groundZ) === null && F.derive({ pts: [a9], props: {} }) === null
    && J(fenceRows(null)) === J(plain(F.rows({ _fen: null, props: {} }))) && fenceCsv(null) === "" && fenceDxf(null) === "",
    "an alignment of one point: no fence, the card says so, nothing to export");
}

// ---- 3. the numbers the handover file records for FENCE SB-9 SB-10 SB-11 --------------------
{
  const fm = derive({ pts: thr.map(xy), through: thr.slice(), swath_ft: 0, ve: 2 }, IDX, groundZ);
  const sta = fm.holes.map(q => q.sta.toFixed(2)).join(" / "), off = fm.holes.map(q => q.off.toFixed(2)).join(" / ");
  check(fm.holes.map(q => q.id).join() === "SB-9,SB-10,SB-11" && sta === "0.00 / 463.70 / 869.19",
    "SB-9 SB-10 SB-11: stations 0 / 463.70 / 869.19 ft", sta);
  check(fm.holes.every(q => Math.abs(q.off) < 1e-9), "SB-9 SB-10 SB-11: offsets 0", off);
  const d = drawFence(fm);
  check(d.bands === 5 && d.spans === 2 && !hole("SB-11").contacts.bedrock_top, "SB-9 SB-10 SB-11: 5 class bands over 2 spans, SB-11 logs no bedrock", `${d.bands} over ${d.spans}`);
  check(d.units === 9, "SB-9 SB-10 SB-11: 9 unit links", d.units);
  const spans = [...d.svg.matchAll(/class="fnspan"[^>]*>([^<]*)</g)].map(m => m[1]).join(" / ");
  check(spans === "464 ft / 405 ft", "SB-9 SB-10 SB-11: the spans printed at 464 and 405 ft", spans);
  // every column on the drawing starts at the same y and lands on its own datum
  const cols = [...d.svg.matchAll(/class="fncol" data-hole="([^"]+)" data-y0="([-\d.]+)" data-elev="([-\d.]+)"/g)];
  const worst = Math.max(...cols.map(m => Math.abs(+m[2] - d.yOf(+m[3]))));
  check(cols.length === 3 && worst < 0.01, "one datum: each column's ground lands where zTop puts it", `worst ${worst.toFixed(4)} px`);
  check(staLabel(1399.6) === "14+00" && staLabel(99.5) === "1+00", "stationing rounds to the foot before it splits", `${staLabel(1399.6)}, ${staLabel(99.5)}`);
}

// ---- 4. the column renderer, against the original's, beyond what the fence asks -----------
{
  let same = 0, n = 0;
  const diffs = [];
  for (const h of HOLES) for (const o of [
    { tier: "stick" }, { tier: "stick", datum: "elev" }, { tier: "stick", print: true, w: 110, ppf: 4 },
    { tier: "stick", datum: "elev", zTop: h.elev + 12, zBot: h.elev - 40, padTop: 30 },
    { tier: "mini" }, { tier: "mini", axes: true, datum: "elev" },
  ]) {
    n++;
    const a = BL.columnSvg(h, o), b = columnSvg(h, o);
    const cm = compareSvg(a, b);
    const r0 = BL.column(h, o), r1 = column(h, o);
    if (!cm.diffs.length && r0.h === r1.h && r0.top === r1.top && r0.bot === r1.bot && J(plain(r0.pairs)) === J(r1.pairs)) same++;
    else diffs.push(`${h.id} ${J(o)}: ${cm.diffs.slice(0, 2).join("; ")}`);
  }
  check(same === n, "identity: column() and columnSvg(), mini and stick, both datums, the print theme", `${same} of ${n}`, diffs.slice(0, 4).join(" | "));
  // the sheet tier is ported now; its element-by-element identity is in
  // test/borelog.test.mjs, here only that it draws the hole it is given
  let sheet = null;
  try { sheet = column(HOLES[0], { tier: "sheet" }); } catch { sheet = null; }
  check(!!sheet && sheet.g.includes(`data-hole="${HOLES[0].id}"`), "the sheet tier draws (its identity is checked in borelog.test.mjs)");
}

const ms = Date.now() - T0;
check(ms < 10000, "under ten seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
