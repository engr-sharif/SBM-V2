// The fence module, in node: node test/fence.test.mjs
//
// The current app's own fence (js/fence.js, with js/borelogs.js for the
// columns, js/dxf.js for the writer and the formatters of js/util.js) is
// loaded in a sandbox whose ground is an analytic surface — a tilted plane
// with a ripple, and a rectangle with no ground at all, so a profile breaks —
// and the module is handed the SAME function. For each case both are asked
// for the same fence and compared: the projected holes, the ground profile,
// the correlation, the derived props, the card's rows, the CSV and the DXF
// exactly, and the drawing's PLOT element by element — the bands, the links
// and pinch-outs, the horizons, the ground, each collar tick and each column.
//
// The drawing's WORDS are no longer the current app's, on purpose, and the
// current app's own drawing has each defect they were changed for: its
// headings are set over their collars whatever is beside them (close holes
// print theirs on each other and on each other's columns), its key and rule
// are 8 to 8.5 px, its horizon key is set on a fixed pitch its words do not
// fit, and its foot is one fixed height. So the words are checked here for
// what they must be instead: every hole named at every width, no two texts
// on each other, no heading on a neighbour's column, nothing under 10 px.
// Then the numbers the handover file records for FENCE SB-9 SB-10 SB-11.
// Prints PASS/FAIL lines; any FAIL exits 1.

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
// close holes: the line a walk through the app drew across SB-36 to SB-42, where nine holes stand within 600 ft
// (two of them 4 ft apart along it), and the same ground with a swath that takes in twelve
const [a36, a42] = [xy("SB-36"), xy("SB-42")];
const along = Math.hypot(a42[0] - a36[0], a42[1] - a36[1]), [cx, cy] = [(a42[0] - a36[0]) / along, (a42[1] - a36[1]) / along];
CASES.push({ name: "close holes, SB-36 to SB-42, 150 ft, 2x", spec: { pts: [[a36[0] - 140 * cx, a36[1] - 140 * cy], [a42[0] + 600, a42[1] + 120]], swath_ft: 150, ve: 2 } });
CASES.push({ name: "close holes, 400 ft, 2x", spec: { pts: [[a36[0] - 60 * cx, a36[1] - 60 * cy], [a42[0] + 60 * cx, a42[1] + 60 * cy]], swath_ft: 400, ve: 2 } });
CASES.push({ name: "close holes, 150 ft, 5x", spec: { pts: [[a36[0] - 60 * cx, a36[1] - 60 * cy], [a42[0] + 60 * cx, a42[1] + 60 * cy]], swath_ft: 150, ve: 5 } });
const WIDTHS = [1380, 620, 360];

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
  const walk = (el, dx, col) => {
    const m = /translate\(([-\d.]+),([-\d.]+)\)/.exec(el.attrs.transform || "");
    const ox = dx + (m ? +m[1] : 0);
    if (el.attrs.class === "fncol") col = el.attrs["data-hole"];
    if (el.tag === "text") {
      const s = allText(el);
      out.push({ s, col, b: textBox(ox + +el.attrs.x, +el.attrs.y, s, +(el.attrs["font-size"] || 9), el.attrs["text-anchor"] || null) });
    }
    for (const k of el.kids) if (typeof k !== "string") walk(k, ox, col);
  };
  walk(root, 0, null);
  return out;
}
function overlaps(root) {
  const bs = textBoxes(root), hits = [];
  for (let i = 0; i < bs.length; i++) for (let j = i + 1; j < bs.length; j++) {
    // (two holes closer along the line than a column is wide are drawn with their columns on each other — that is
    // where they are — and a symbol inside one can then lie on a symbol inside the other: not a text the drawing sets)
    if (bs[i].col && bs[j].col && bs[i].col !== bs[j].col) continue;
    const a = bs[i].b, b = bs[j].b;
    const ov = Math.min(Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0), Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0));
    if (ov > 1) hits.push(`"${bs[i].s}" / "${bs[j].s}" ${ov.toFixed(1)} px`);
  }
  return { n: bs.length, hits };
}
// The plot of a drawing: every element the correlation and the columns draw, in document order, with its y's taken
// from the top of the plot (the two drawings keep different room above it: the port's is what its headings need).
const PLOT = new Set(["fnband", "fnbandedge", "fnunit", "fnpinch", "fncorr", "fnground", "fnelevtick", "fncol"]);
const NUM = /-?\d*\.?\d+/g;
function plotOf(svg, pad) {
  const out = [];
  const up = v => (+v - pad).toFixed(2);
  const pairs = v => { let k = 0; return v.replace(NUM, n => (k++ % 2 ? up(n) : n)); };
  const norm = el => {
    const a = { ...el.attrs };
    for (const k of ["y", "y1", "y2", "cy", "data-y0"]) if (k in a) a[k] = up(a[k]);
    if ("points" in a) a.points = pairs(a.points);
    if ("d" in a) a.d = pairs(a.d);
    return a;
  };
  const take = (el, still) => {
    // (a column's own USCS symbols are checked apart: test/borelog.test.mjs says how they differ from the current app's)
    if (el.tag === "text" && el.attrs["text-anchor"] === "middle" && el.attrs["font-weight"] === "700") return;
    out.push({ tag: el.tag, attrs: still ? el.attrs : norm(el), text: el.kids.filter(k => typeof k === "string").join("") });
    for (const k of el.kids) if (typeof k !== "string") take(k, still);
  };
  const walk = el => {
    if (PLOT.has((el.attrs.class || "").split(" ")[0])) { take(el, false); return; }
    // the patterns the columns fill with (a tile's own frame: nothing in it moves with the plot)
    if (el.tag === "pattern") { take(el, true); return; }
    for (const k of el.kids) if (typeof k !== "string") walk(k);
  };
  walk(typeof svg === "string" ? parseXml(svg) : svg);
  return out;
}
function comparePlot(refSvg, refPad, mineSvg, minePad) {
  const ref = plotOf(refSvg, refPad), mine = plotOf(mineSvg, minePad);
  const diffs = [];
  for (let i = 0; i < Math.max(ref.length, mine.length) && diffs.length < 4; i++) {
    const r = ref[i], m = mine[i];
    const why = !r || !m ? "missing" : r.tag !== m.tag ? "tag" : r.text !== m.text ? `text "${r.text}" / "${m.text}"` : sameAttrs(r.attrs, m.attrs);
    if (why) diffs.push(`#${i} <${r ? r.tag : "-"}>/<${m ? m.tag : "-"}>: ${why}`);
  }
  return { n: ref.length, diffs };
}
// a column's graphic log, as boxes on the drawing: what a neighbour's heading must not be set on
function columnBoxes(root) {
  const out = [];
  for (const e of flat(root)) {
    if (e.attrs.class !== "fncol") continue;
    const dx = +/translate\(([-\d.]+),/.exec(e.attrs.transform)[1];
    for (const k of flat(e.el)) if (k.attrs.class === "blgl") out.push({ hole: e.attrs["data-hole"], x0: dx + +k.attrs.x, x1: dx + +k.attrs.x + +k.attrs.width, y0: +k.attrs.y, y1: +k.attrs.y + +k.attrs.height });
  }
  return out;
}

// ---- 1. identity, case by case -----------------------------------------------------------
const tally = { proj: 0, ground: 0, corr: 0, props: 0, rows: 0, csv: 0, dxfEnt: 0, dxf: 0, svg: 0, svgEls: 0 };
const bad = Object.fromEntries(Object.keys(tally).map(k => [k, []]));
const over = [], unnamed = [], onColumn = [], small = [], untitled = [], cutBad = [];
let drawings = 0, textsSeen = 0, leftOut = 0, flags = 0, lifted = 0, said = { all: 0, station: 0, name: 0 };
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
    const root = parseXml(dM.svg), els = flat(root);
    const cmp = comparePlot(dO.svg, dO.padTop, root, dM.padTop);
    tally.svgEls += cmp.n;
    drawings++;
    // (the height is not the current app's: the room above the plot and the foot under it are what this drawing's words need)
    const nums = ["w", "drawH", "hppf", "vppf", "zTop", "zBot", "total", "bands", "units", "pinch", "spans"];
    const numDiff = nums.filter(k => dO[k] !== dM[k]);
    if (!cmp.diffs.length && !numDiff.length && J(plain(dO.links)) === J(dM.links)) tally.svg++;
    else bad.svg.push(`${c.name} @${w}: ${[...numDiff, ...cmp.diffs.slice(0, 3)].join("; ")}`);
    const ov = overlaps(root);
    textsSeen += ov.n;
    for (const h of ov.hits) over.push(`${c.name} @${w}: ${h}`);
    // every hole is named, whatever was said beside its name
    const names = new Set(els.filter(e => e.tag === "text" && e.attrs.class === "fnhead").map(e => e.text));
    for (const q of fm.holes) if (!names.has(q.id)) unnamed.push(`${c.name} @${w}: ${q.id}`);
    for (const h of dM.heads) { if (h.how === "flag") flags++; if (h.lift) lifted++; said[h.says]++; }
    // no heading is set on a column that is not its own (at 360 px the columns themselves stand on each other:
    // a drawing that narrow is the floor, and is held only to naming every hole with no two texts on each other)
    if (w > 360) {
      const cols = columnBoxes(root);
      for (const e of els.filter(e2 => e2.tag === "text" && e2.attrs.class === "fnhead")) {
        const b = textBox(+e.attrs.x, +e.attrs.y, e.text, +e.attrs["font-size"], e.attrs["text-anchor"] || null);
        for (const k of cols) if (k.hole !== e.attrs["data-hole"] && Math.min(b.x1, k.x1) - Math.max(b.x0, k.x0) > 1 && Math.min(b.y1, k.y1) - Math.max(b.y0, k.y0) > 1) onColumn.push(`${c.name} @${w}: "${e.text}" on ${k.hole}`);
      }
    }
    for (const e of els) if (e.tag === "text" && +(e.attrs["font-size"] || 0) < 10) small.push(`${c.name} @${w}: "${e.text}" ${e.attrs["font-size"]} px`);
    // what was left out is in a <title> of the line it belongs to
    const titles = els.filter(e => e.tag === "title").map(e => allText(e.el));
    leftOut += dM.left.length;
    for (const t of dM.left) if (!titles.some(x => x.split(" · ").includes(t) || x.includes(t))) untitled.push(`${c.name} @${w}: "${t}"`);
    // the three cuts are the one drawing: they are in order, and between them they hold every text once (at one
    // width a case they are parsed, each on its own: a cut is a drawing that stands by itself)
    const texts = x => (x.match(/<text[ >]/g) ?? []).length;
    let cutOk = dM.cuts[0] < dM.cuts[1] && dM.cuts[1] < dM.h && texts(dM.parts.plot) + texts(dM.parts.axis) + texts(dM.parts.key) === texts(dM.svg);
    if (cutOk && w === 620) {
      const parts = [dM.parts.plot, dM.parts.axis, dM.parts.key].map(x => flat(parseXml(x)));
      const words = x => x.filter(e => e.tag === "text").map(e => allText(e.el));
      const axisWords = words(parts[1]);
      const stations = els.filter(e => e.tag === "text" && /^\d+\+\d\d$/.test(e.text) && !e.attrs.class).map(e => e.text);
      cutOk = J(parts.flatMap(words).sort()) === J(words(els).sort()) && stations.length > 0 && stations.every(t => axisWords.includes(t)) && parts[0].some(e => e.attrs.class === "fnground");
    }
    if (!cutOk) cutBad.push(`${c.name} @${w}`);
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
check(tally.svg === drawings, `identity: the plot element by element — bands, links, pinch-outs, horizons, ground, collar ticks, columns (${tally.svgEls} elements in ${drawings} drawings at ${WIDTHS.join(", ")} px)`,
  `${tally.svg} of ${drawings}`, bad.svg.slice(0, 4).join(" | "));
check(over.length === 0, `no two texts of a drawing overlap by more than a pixel (${textsSeen} texts, ${drawings} drawings)`,
  `${over.length} overlaps`, over.slice(0, 8).join("; "));
check(unnamed.length === 0, `every hole on a fence is named on its drawing at every width (${flags} headings set beside a leader, ${lifted} of them moved up; ${said.all} say station and offset, ${said.station} the station, ${said.name} the name alone)`,
  `${unnamed.length} not named`, unnamed.slice(0, 8).join("; "));
check(onColumn.length === 0, "no heading is set on a neighbour's column", `${onColumn.length} on a column`, onColumn.slice(0, 8).join("; "));
check(small.length === 0, "nothing in a drawing is set under 10 px", `${small.length} smaller`, small.slice(0, 8).join("; "));
check(untitled.length === 0, "every text left out is in a <title> of the line it belongs to", `${leftOut - untitled.length} of ${leftOut}`, untitled.join("; "));
check(cutBad.length === 0, "the drawing cut in three (plot, station axis, keys) is the one drawing: every text once, the stations in the axis's cut", `${drawings - cutBad.length} of ${drawings}`, cutBad.slice(0, 6).join("; "));

// ---- 2. the plate, the cut face, the keys, the backdrop hook, and no alignment -----------------
{
  const s = CASES[0].spec;
  const fo = origFence(s), fm = derive(s, IDX, groundZ);
  const plate = "rgba(11,16,19,.62)";
  const a = drawFence(fm, { w: 900, bg: plate }), b = drawFence(fm, { w: 900, bg: false }), d0 = drawFence(fm, { w: 900 });
  const ref = F.drawSvg(fo, { w: 900 });
  check(a.svg.includes(`fill="${plate}"`) && !b.svg.includes('height="' + b.h + '" fill=') && !comparePlot(ref.svg, ref.padTop, a.svg, a.padTop).diffs.length && !comparePlot(ref.svg, ref.padTop, b.svg, b.padTop).diffs.length,
    "a plate of another colour, and no plate: the plot is the same plot");
  // the wall that stands in the ground: an earth-coloured paper, not the dark plate, and the same geometry on it
  const wall = drawFence(fm, { w: 900, face: true });
  const g = s2 => flat(parseXml(s2)).filter(e => PLOT.has(e.attrs.class)).map(e => J({ ...e.attrs, "fill-opacity": undefined, stroke: e.attrs.class === "fnband" ? e.attrs.stroke : undefined }));
  check(wall.svg.includes('id="fnearth"') && wall.svg.includes('fill="url(#fnearth)"') && !wall.svg.includes('fill="#12181C"') && wall.h === d0.h && J(g(wall.svg)) === J(g(d0.svg)),
    "the section as a cut face: a paper the colour of earth in place of the plate, the same drawing on it");
  // the keys say what is on the drawing: with no hole, no class and no horizon; a horizon no hole states is said to be none
  const none = drawFence(derive(CASES.find(c => c.name === "no hole, 2x").spec, IDX, groundZ), { w: 620 });
  const keyWords = d => flat(parseXml(d.svg)).filter(e => e.tag === "text" && e.attrs.class === "fnkey").map(e => e.text);
  check(keyWords(none).length === 0 && !/mine waste|— none/.test(none.svg) && /lidar ground Jan 2024/.test(none.svg) && !/correlated/.test(none.svg),
    "a fence with no boring: its key names no class and no horizon, and its rule says only what is drawn", keyWords(none).join(" | "));
  const k3 = keyWords(d0);
  check(k3.join(" | ") === "native contact | top of bedrock | water level" && keyWords(drawFence(derive(CASES.find(c => c.name === "one hole, 50 ft, 5x").spec, IDX, groundZ), { w: 620 })).every(t => !/none/.test(t) || !hole("SB-9").contacts.bedrock_top),
    "the horizon key: each horizon the fence's holes state, by its own width", k3.join(" | "));
  // the TEM hook is not exercised against the original (it reads a model the
  // sandbox does not have); asked with no picture it says so on the rule line
  const fmT = derive({ ...s, tem: true }, IDX, groundZ);
  const d = drawFence(fmT, { w: 900, backdrop: () => null });
  check(d.svg.includes("outside the TEM survey") && !d.svg.includes("<image"), "the TEM hook: no picture, and the rule says the fence is outside the survey");
  const d2 = drawFence(fmT, { w: 900, backdrop: () => ({ url: "data:image/png;base64,AA==", covered: 0.5, label: " resistivity " }) });
  check(d2.svg.includes('class="fntem"') && d2.svg.includes("TEM resistivity behind"), "the TEM hook: a picture behind the section, named on the rule line");
  // with the picture's scale: a colour bar in the drawing, its two ends and its middle said under it
  const scale = { stops: ["#1b2a8f", "#7fd857", "#6f2a8c"], ends: ["4.00", "48.0"], mid: "13.9", what: "resistivity", unit: "Ω·m" };
  for (const w of [1380, 620, 360]) {
    const d3 = drawFence(fmT, { w, backdrop: () => ({ url: "data:image/png;base64,AA==", covered: 0.5, label: "resistivity 4.00–48.0 Ω·m", scale }) });
    const els = flat(parseXml(d3.svg)), bar = els.find(e => e.attrs.class === "fntemscale"), ticks = els.filter(e => e.attrs.class === "fntemtick");
    const stops = els.filter(e => e.tag === "stop" && e.parent === "linearGradient").map(e => e.attrs["stop-color"]);
    const xs = ticks.map(e => +e.attrs.x);
    check(!!bar && bar.attrs.fill === "url(#fntemscale)" && J(stops) === J(scale.stops) && ticks.map(e => e.text).join() === "4.00,13.9,48.0"
      && Math.abs(xs[0] - +bar.attrs.x) < 0.11 && Math.abs(xs[2] - (+bar.attrs.x + +bar.attrs.width)) < 0.11 && Math.abs(xs[1] - (+bar.attrs.x + +bar.attrs.width / 2)) < 0.11
      && +bar.attrs.x + +bar.attrs.width <= w - 46 + 0.1 && !/Ω·m behind/.test(d3.svg) && d3.parts.key.includes("fntemscale") && !overlaps(parseXml(d3.svg)).hits.length,
      `the TEM's colours are a bar in the drawing with its two ends and its middle, at ${w} px`, ticks.map(e => e.text).join(" · "));
  }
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
// element for element: the same tags in the same order, numeric attributes to 0.01, the rest and the text exactly
// (but for the USCS symbols inside a stick's graphic log, which the port sets larger and on paper: borelog.test.mjs)
const symbol = e => e.tag === "text" && e.attrs["text-anchor"] === "middle" && e.attrs["font-weight"] === "700";
function sameSvg(refSvg, mineSvg) {
  const ref = flat(parseXml(refSvg)).filter(e => !symbol(e)), mine = flat(parseXml(mineSvg)).filter(e => !symbol(e)), diffs = [];
  for (let i = 0; i < Math.max(ref.length, mine.length) && diffs.length < 3; i++) {
    const r = ref[i], m = mine[i];
    const why = !r || !m ? "missing" : r.tag !== m.tag ? "tag" : r.text !== m.text ? `text "${r.text}" / "${m.text}"` : sameAttrs(r.attrs, m.attrs);
    if (why) diffs.push(`#${i} <${r ? r.tag : "-"}>/<${m ? m.tag : "-"}>: ${why}`);
  }
  return { diffs };
}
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
    const cm = sameSvg(a, b);
    const r0 = BL.column(h, o), r1 = column(h, o);
    if (!cm.diffs.length && r0.h === r1.h && r0.top === r1.top && r0.bot === r1.bot && J(plain(r0.pairs)) === J(r1.pairs)) same++;
    else diffs.push(`${h.id} ${J(o)}: ${cm.diffs.slice(0, 2).join("; ")}`);
  }
  check(same === n, "identity: column() and columnSvg(), mini and stick, both datums, the print theme (a stick's USCS symbols apart)", `${same} of ${n}`, diffs.slice(0, 4).join(" | "));
  // the sheet tier is ported now; its element-by-element identity is in
  // test/borelog.test.mjs, here only that it draws the hole it is given
  let sheet = null;
  try { sheet = column(HOLES[0], { tier: "sheet" }); } catch { sheet = null; }
  check(!!sheet && sheet.g.includes(`data-hole="${HOLES[0].id}"`), "the sheet tier draws (its identity is checked in borelog.test.mjs)");
}

// ---- a hole on the line whose log could not be read: it stands there as that, and nothing is joined to it or across it
{
  const pts = thr.map(xy), spec = { pts, through: thr.slice(), swath_ft: 0, ve: 2 };
  const have = HOLES.filter(h => h.id !== "SB-10"), at = xy("SB-10");
  const lost = [{ id: "SB-10", x: at[0], y: at[1] }];
  const f = derive(spec, have, groundZ, lost), whole = derive(spec, HOLES, groundZ), left = derive(spec, have, groundZ);
  const say = [];
  for (const w of WIDTHS) for (const face of [false, true]) {
    const d = drawFence(f, { w, face }), root = parseXml(d.svg);
    if (d.bands || d.units || d.pinch) say.push(`${w}: ${d.bands} bands, ${d.units} units, ${d.pinch} pinch-outs`);
    if (flat(root).some(e => e.attrs.class === "fncorr" || e.attrs.class === "fnband")) say.push(`${w}: a line or a band across it`);
    if (!flat(root).some(e => e.attrs.class === "fnlost" && e.attrs["data-hole"] === "SB-10") || flat(root).some(e => e.attrs.class === "fncol" && e.attrs["data-hole"] === "SB-10")) say.push(`${w}: SB-10 is not drawn as a log not loaded`);
    if (w > 360 && !/log not loaded/.test(allText(root))) say.push(`${w}: nothing says so`);
    if (!["SB-9", "SB-10", "SB-11"].every(id => textBoxes(root).some(t => t.s === id))) say.push(`${w}: a hole is not named`);
    const o = overlaps(root).hits;
    if (o.length) say.push(`${w}: ${o[0]}`);
  }
  check(!say.length && f.holes.map(h => h.id).join() === "SB-9,SB-10,SB-11" && f.lost.join() === "SB-10" && Math.abs(f.holes[1].sta - whole.holes[1].sta) < 1e-9, "a hole whose log did not load stands at its station as that, at every width, and no band, unit or horizon is joined to it or across it", say.join(" | "));
  // (left out instead, as it was, the two others are correlated straight across it)
  check(drawFence(left).bands > 0 && left.holes.length === 2 && whole.lost === undefined, "(left out, the holes either side of it would be correlated across it)", `${drawFence(left).bands} bands`);
  const rows = Object.fromEntries(fenceRows(f)), csv = fenceCsv(f).trim().split("\n").map(l => l.split(",")), dxf = fenceDxfEntities(f);
  check(rows["Log not loaded"] === "SB-10" && rows["Class bands"] === "0 over 0 spans" && rows["Native contact"] === "2 of 2 holes" && fenceRows(whole).every(r => r[0] !== "Log not loaded"), "its card says so", J(rows));
  check(csv[0].at(-1) === "note" && csv[2][2] === "SB-10" && csv[2].at(-1) === "log not loaded" && csv[2].slice(6, -1).every(v => v === "") && csv.every(r => r.length === csv[0].length) && csv[1].at(-1) === "" && !/note/.test(fenceCsv(whole)), "its CSV has the hole at its station with no horizons and says why", csv[2].join());
  const s10 = f.holes[1].sta, crosses = dxf.entities.filter(e => /CONTACT|BEDROCK|WATER|BAND|UNITS|WASTE/.test(e.layer) && (() => { const xs = (e.pts ?? [e.a ?? e.point, e.b ?? e.point]).map(q => q[0]); return Math.min(...xs) < s10 && Math.max(...xs) > s10; })());
  check(!crosses.length && dxf.entities.some(e => e.kind === "text" && e.text === "SB-10 - log not loaded") && !dxf.entities.some(e => e.layer === "FENCE-SB-10" && e.kind === "line"), "its DXF names the hole as a log not loaded, and no line in it crosses the hole", J(crosses.slice(0, 2)));
  // two of three, and all of them
  const none = derive(spec, [], groundZ, thr.map(id => ({ id, x: xy(id)[0], y: xy(id)[1] })));
  check(none.lost.length === 3 && !drawFence(none).bands && drawFence(none).svg.length > 1000 && isFinite(none.zTop) && isFinite(none.zBot), "with no log at all the section is still the ground and where the holes are");
}

const ms = Date.now() - T0;
check(ms < 10000, "under ten seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
