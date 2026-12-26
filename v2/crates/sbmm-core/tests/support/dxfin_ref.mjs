/* The JavaScript half of tests/dxfin.rs's identity test.

   js/util.js and js/dxf.js are loaded into a node vm context with the few
   globals they touch stubbed (a window, SBMM, a store, the tools' default
   colours and rebuildFeature, which only records what it is handed). The
   current app's reader is then run over:

     (a) drawings written by the current app's own exporter (buildDXF over a
         small store of a line, a closed area, a point, a text with its leader,
         a dimension, a photo, a redline and a volume, with a dataset; and
         writeEntities, the fence's section-coordinate drawing);
     (b) the drawing the rewrite writes (tests/support/dxfin_rewrite_sample.dxf,
         which a default test pins to sbmm_core::work::dxf);
     (c) hand-written release 2000 drawings: LWPOLYLINE open, closed and with
         bulges, a 3D POLYLINE, TEXT and MTEXT, CRLF, LF and CR, lower-case
         and padded codes, and a long run of corner cases;
     (d) broken files: truncated mid-entity, no ENTITIES section, a binary DXF
         sentinel, an empty file;
     (e) pseudo-random drawings: many arcs and circles (the arcs go through
         Math.cos / Math.sin) and polylines with numbers in every spelling.

   For each: parseDXF's entities, the entity types it did not read (by an
   instrumented copy of parseDXF that is first shown to return exactly what
   the real one does), and what importText does with the file — the features
   it hands rebuildFeature, or the words it refuses with. Every number is
   written as the 16 hex digits of its bits.

     node v2/crates/sbmm-core/tests/support/dxfin_ref.mjs /path/to/dxfin_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const out = process.argv[2] || path.join(process.cwd(), "dxfin_ref.json");

/* ---- the app's own modules, in a sandbox ---- */
const created = [];
const ctx = { console, Math, JSON, isFinite, isNaN, parseFloat, parseInt, String, Number, Object, Array, Map, Set, Error, RegExp, Infinity, NaN };
ctx.window = ctx;
vm.createContext(ctx);
vm.runInContext(fs.readFileSync(path.join(REPO, "js", "util.js"), "utf8"), ctx, { filename: "util.js" });
const COLORS = { line: "#FFD166", area: "#06D6A0", spot: "#EF476F", text: "#FFFFFF", dim: "#A0C4FF", photo: "#F4A261", ink: "#E63946", volume: "#118AB2" };
ctx.SBMM.tools = {
  defaultColor: t => COLORS[t] || "#FFFFFF",
  rebuildFeature: f => { created.push(JSON.parse(JSON.stringify(f))); }
};
ctx.SBMM.store = { features: [], emit() {} };
const DXF_SRC = fs.readFileSync(path.join(REPO, "js", "dxf.js"), "utf8");
vm.runInContext(DXF_SRC, ctx, { filename: "dxf.js" });
const D = ctx.SBMM.dxf;

/* parseDXF with one line added: an entity type no branch reads is counted. */
const cut = (from, to) => {
  const a = DXF_SRC.indexOf(from), b = DXF_SRC.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("js/dxf.js no longer has " + from);
  return DXF_SRC.slice(a, b);
};
const pairsSrc = cut("function pairs(txt)", "function parseDXF(txt)");
const parseSrc = cut("function parseDXF(txt)", "/* refuse rather than guess");
const TAIL = "      }\n    }\n    return out;";
if (!parseSrc.includes(TAIL)) throw new Error("parseDXF's last branch is no longer where the instrumentation expects it");
const counted = vm.runInContext(`(function (__skip) { ${pairsSrc}\n ${parseSrc.replace(TAIL, "      } else __skip(e.type);\n    }\n    return out;")}\n return parseDXF; })`, ctx);
function parseCounted(txt) {
  const skipped = [];
  const f = counted(t => { const s = skipped.find(x => x[0] === t); if (s) s[1]++; else skipped.push([t, 1]); });
  return { ents: f(txt), skipped };
}

/* ---- serialisation ---- */
const dv = new DataView(new ArrayBuffer(8));
const hx = v => { dv.setFloat64(0, v); return dv.getBigUint64(0).toString(16).padStart(16, "0"); };
const pts = p => p.map(q => [hx(q[0]), hx(q[1])]);

const cases = [];
function run(name, text, file = "drawing.dxf") {
  const real = D.parseDXF(text);
  const { ents, skipped } = parseCounted(text);
  if (JSON.stringify(real) !== JSON.stringify(ents)) throw new Error(name + ": the instrumented parseDXF disagrees with the real one");
  created.length = 0;
  let imp;
  try {
    const n = D.importText(text, file);
    if (n !== created.length) throw new Error(name + ": importText's count is not what it created");
    imp = { features: created.map(f => ({ type: f.type, pts: pts(f.pts), name: f.name ?? null, group: f.group, text: f.props && f.props.text != null ? f.props.text : null, size: f.props && f.props.size_ft != null ? hx(f.props.size_ft) : null })) };
  } catch (e) { imp = { err: e.message }; }
  cases.push({
    name, text, file,
    entities: ents.map(o => ({ kind: o.kind, layer: o.layer, pts: pts(o.pts), text: o.text ?? null, h: o.h != null ? hx(o.h) : null })),
    skipped, import: imp
  });
}

const N = v => (Math.round(v * 1e6) / 1e6).toFixed(6);
const E = 6371000, Nn = 2129000;
const ENT = (body, end = "0\nENDSEC\n0\nEOF\n") => "0\nSECTION\n2\nENTITIES\n" + body + end;
const P = list => list.map(([c, v]) => `${c}\n${v}\n`).join("");

/* ---- (a) the current app's own exporter ---- */
{
  const feats = [
    { type: "line", group: "Haul/Road A", pts: [[E + 1.5, Nn + 2.25], [E + 100.125, Nn + 50.5], [E + 210, Nn - 4]], style: { color: "#FF8800" } },
    { type: "area", pts: [[E, Nn], [E + 50, Nn], [E + 50, Nn + 40], [E, Nn + 40]] },
    { type: "spot", pts: [[E + 12.345678, Nn + 9.87654321]] },
    { type: "text", pts: [[E + 20, Nn + 20], [E + 5, Nn + 5]], props: { text: "Stockpile\nnorth", size_ft: 12.5 } },
    { type: "dim", pts: [[E + 10, Nn + 10], [E + 73.3, Nn + 41.7]], props: { off: 6 } },
    { type: "dim", pts: [[E + 80, Nn + 10], [E + 20, Nn + 12]] },
    { type: "photo", name: "IMG_0042", pts: [[E + 30, Nn + 31]] },
    { type: "ink", pts: [[E, Nn], [E + 3, Nn + 4], [E + 9, Nn + 1]] },
    { type: "volume", group: "piles", pts: [[E + 300, Nn + 300], [E + 360, Nn + 300], [E + 330, Nn + 350], [E + 300, Nn + 300]] },
    { type: "spot", visible: false, pts: [[E, Nn]] }
  ];
  ctx.SBMM.datasets = { dxfEntities: () => [{ layer: "DS_WELLS", color: "#3366FF", points: [{ id: "MW-1", x: E + 400, y: Nn + 1 }, { id: "MW-2 deep", x: E + 410.5, y: Nn + 2.25 }] }], list: () => [1] };
  run("app exporter: buildDXF of a small store", D.buildDXF(feats), "app_drawings.dxf");
  delete ctx.SBMM.datasets;
  run("app exporter: buildDXF of one spot", D.buildDXF([{ type: "spot", pts: [[E + 0.5, Nn + 0.5]] }]), "spot");
  run("app exporter: buildDXF of nothing", D.buildDXF([]), "empty.dxf");
  run("app exporter: writeEntities in section coordinates (refused as local)", D.writeEntities(
    [{ name: "FENCE-GROUND", color: "#88CC88" }],
    [{ kind: "polyline", layer: "FENCE-GROUND", pts: [[0, 1340.5], [463.7, 1351.2], [869.19, 1348]] },
     { kind: "line", layer: "FENCE-UNITS", a: [10, 1330], b: [400, 1320] },
     { kind: "point", layer: "FENCE-HOLES", point: [463.7, 1300] },
     { kind: "text", layer: "FENCE-HOLES", point: [463.7, 1356], h: 4, text: "SB-10" }]), "fence.dxf");
  run("app exporter: writeEntities in State Plane", D.writeEntities([], [
    { kind: "polyline", layer: "A", pts: [[E, Nn], [E + 10, Nn], [E + 10, Nn + 10]], closed: true },
    { kind: "text", point: [E, Nn], text: "" }]), "sp.dxf");
}

/* ---- (b) the rewrite's own drawing ---- */
{
  let t = fs.readFileSync(path.join(HERE, "dxfin_rewrite_sample.dxf"), "utf8");
  if (!t.includes("\r")) t = t.replace(/\n/g, "\r\n");   // work::dxf writes CRLF
  run("rewrite: work::dxf sample", t, "work.dxf");
  run("rewrite: work::dxf sample, LF", t.replace(/\r\n/g, "\n"), "work.dxf");
}

/* ---- (c) hand-written release 2000 drawings ---- */
const R2000 = (body) => P([[0, "SECTION"], [2, "HEADER"], [9, "$ACADVER"], [1, "AC1015"], [9, "$INSUNITS"], [70, 2], [0, "ENDSEC"],
  [0, "SECTION"], [2, "TABLES"], [0, "TABLE"], [2, "LAYER"], [0, "LAYER"], [2, "EX-TOPO"], [70, 0], [0, "ENDTAB"], [0, "ENDSEC"],
  [0, "SECTION"], [2, "BLOCKS"], [0, "BLOCK"], [8, "0"], [2, "TREE"], [0, "LINE"], [8, "0"], [10, 0], [20, 0], [11, 1], [21, 1], [0, "ENDBLK"], [0, "ENDSEC"],
  [0, "SECTION"], [2, "ENTITIES"]]) + body + P([[0, "ENDSEC"], [0, "OBJECTS"], [0, "EOF"]]);
{
  const lw = P([[0, "LWPOLYLINE"], [5, "2F"], [100, "AcDbEntity"], [8, "EX-TOPO"], [100, "AcDbPolyline"], [90, 3], [70, 0], [43, 0.0],
    [10, E + 0.1], [20, Nn + 0.2], [10, E + 30.3], [20, Nn + 40.4], [10, E + 61.0], [20, Nn + 0.5]]);
  const lwc = P([[0, "LWPOLYLINE"], [8, "LIMIT"], [90, 4], [70, 1], [10, E], [20, Nn], [42, 0], [10, E + 20], [20, Nn], [10, E + 20], [20, Nn + 20], [42, 0], [10, E], [20, Nn + 20]]);
  const lwp = P([[0, "LWPOLYLINE"], [8, "PLINEGEN"], [70, 129], [10, E + 5], [20, Nn + 5], [10, E + 6], [20, Nn + 7], [10, E + 9]]);
  const p3 = P([[0, "POLYLINE"], [8, "3D"], [66, 1], [10, 0], [20, 0], [30, 0], [70, 8],
    [0, "VERTEX"], [8, "3D"], [10, E + 1], [20, Nn + 1], [30, 1340.25], [70, 32],
    [0, "VERTEX"], [8, "3D"], [10, E + 11], [20, Nn + 21], [30, 1345.5], [70, 32],
    [0, "VERTEX"], [8, "3D"], [10, E + 31], [20, Nn + 1], [30, 1338], [70, 32], [0, "SEQEND"], [8, "3D"]]);
  const pc = P([[0, "POLYLINE"], [8, "C"], [66, 1], [70, 9], [0, "VERTEX"], [10, E], [20, Nn], [42, 0], [0, "VERTEX"], [10, E + 9], [20, Nn], [0, "VERTEX"], [10, E + 9], [20, Nn + 9], [0, "VERTEX"], [10, E + 0.0004], [20, Nn + 0.0003], [0, "SEQEND"]]);
  const tx = P([[0, "TEXT"], [8, "ANNO"], [10, E + 7], [20, Nn + 8], [30, 0], [40, 2.5], [1, "  MW-05  "], [50, 30], [72, 1], [11, E + 9], [21, Nn + 9]]);
  const mt = P([[0, "MTEXT"], [8, "ANNO"], [10, E + 70], [20, Nn + 80], [40, 0], [41, 100], [71, 1],
    [3, "first chunk that is not read "], [1, "{\\fArial|b1|i0|c0|p34;Excavate\\Pto\\P1 ft} \\C1;depth\\ and {more}"]]);
  run("R2000, CRLF: LWPOLYLINE open / closed with bulges / plinegen, 3D POLYLINE, closed POLYLINE, TEXT, MTEXT, a block",
    R2000(lw + lwc + lwp + p3 + pc + tx + mt).replace(/\n/g, "\r\n"), "plan.v2.dxf");
  run("R2000, LF", R2000(lw + lwc + p3 + tx + mt), "plan");
  run("R2000, CR", R2000(lw + tx).replace(/\n/g, "\r"), "plan.");
  run("R2000, mixed endings", R2000(lw + pc).replace(/\n/g, (m, i) => (i % 3 === 0 ? "\r\n" : i % 3 === 1 ? "\n" : "\r")), "");
  /* codes padded and in lower case, values with stray blanks */
  run("padded codes, lower-case names", "  0\r\nsection\r\n  0\r\nSECTION\r\n  2\r\nentities\r\n  0\r\nline\r\n  8\r\n  Road  \r\n 10\r\n  " + (E + 1) + "  \r\n 20\r\n\t" + (Nn + 2) + "\r\n 11\r\n" + (E + 3) + "\r\n 21\r\n" + (Nn + 4) + "\r\n  0\r\nENDSEC\r\n  0\r\nEOF\r\n", "pad.dxf");
}

const L = (x1, y1, x2, y2, lay = "L") => P([[0, "LINE"], [8, lay], [10, x1], [20, y1], [11, x2], [21, y2]]);
const pt = (x, y, lay = "P") => P([[0, "POINT"], [8, lay], [10, x], [20, y]]);

/* ---- the corner cases ---- */
{
  run("a stray line resyncs the pairs", ENT("0\nPOINT\nstray\n8\nS\n10\n" + (E + 1) + "\n20\n" + (Nn + 1) + "\n"), "s");
  run("a code written as -0, +10, 10abc, 1.5e1 and 0x0A", ENT("-0\nPOINT\n+8\nX\n10abc\n" + (E + 5) + "\n20\n" + (Nn + 6) + "\n-0\nLINE\n10\n" + E + "\n1.5e1\n9\n20\n" + Nn + "\n11\n" + (E + 2) + "\n21\n" + (Nn + 3) + "\n0x0A\nignored\n"), "c");
  run("a byte-order mark and Unicode blanks", "﻿0\nSECTION\n2\n ENTITIES \n0\nPOINT\n8\n　Lay \n10\n " + (E + 1) + "\n20\n" + (Nn + 2) + "\n0\nPOINT\n8\n\u0085NEL\u0085\n10\n" + (E + 1) + "\n20\n" + (Nn + 2) + "\n0\nENDSEC\n0\nEOF\n", "u");
  run("numbers in every spelling", ENT(
    pt(E + "ft", Nn + ".25e0xyz") + pt("+" + E + ".", "  " + Nn + "e") + pt(E + "e0", Nn + "E+0") + pt(".5e7", "2.129e6") +
    pt("Infinity", Nn) + pt(E, "-Infinityx") + pt("6371000.1234567890123456789", "2129000.000000000000000000001") + pt("0x611D58", Nn) + pt("", Nn) + pt("-" + E, "-" + Nn)), "n");
  run("the closed flag read as parseInt does", ENT(
    P([[0, "LWPOLYLINE"], [8, "a"], [70, "  1"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "b"], [70, "3.7"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "c"], [70, "-1"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "d"], [70, "4294967297"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "e"], [70, "9007199254740993"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "f"], [70, "x1"], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) +
    P([[0, "LWPOLYLINE"], [8, "g"], [70, 1], [70, 0], [10, E], [20, Nn], [10, E + 9], [20, Nn + 0.0005]]) +
    P([[0, "POLYLINE"], [8, "h"], [70, "1e3"], [0, "VERTEX"], [10, E], [20, Nn], [0, "VERTEX"], [10, E + 9], [20, Nn], [0, "VERTEX"], [10, E + 9], [20, Nn + 9]])), "flags.dxf");
  run("sections: entities outside ENTITIES, a lower-case section name, SECTION in lower case, EOF early", P([
    [0, "SECTION"], [2, "BLOCKS"], [0, "POINT"], [10, E], [20, Nn], [0, "ENDSEC"],
    [0, "SECTION"], [2, "entities"], [0, "POINT"], [8, "in"], [10, E + 1], [20, Nn + 1],
    [0, "section"], [0, "POINT"], [8, "after lower-case section"], [10, E + 2], [20, Nn + 2],
    [0, "ENDSEC"], [0, "POINT"], [8, "between"], [10, E + 3], [20, Nn + 3],
    [0, "SECTION"], [0, "POINT"], [8, "SECTION with no name yet"], [10, E + 4], [20, Nn + 4], [2, "ENTITIES"],
    [0, "POINT"], [8, "named by its own code 2"], [10, E + 5], [20, Nn + 5],
    [0, "SECTION"], [2, "ENTITIES"], [0, "POINT"], [8, "x"], [10, E + 6], [20, Nn + 6],
    [0, "EOF"], [0, "POINT"], [8, "after EOF"], [10, E + 7], [20, Nn + 7]]), "sec.dxf");
  run("polylines: no SEQEND, a stray VERTEX and SEQEND, a vertex with no coordinates, one vertex", ENT(
    P([[0, "VERTEX"], [10, E], [20, Nn], [0, "SEQEND"]]) +
    P([[0, "POLYLINE"], [8, "noend"], [0, "VERTEX"], [10, E], [20, Nn], [0, "VERTEX"], [10, E + 5], [20, Nn + 5]]) + L(E, Nn, E + 1, Nn + 1) +
    P([[0, "POLYLINE"], [8, "bad"], [0, "VERTEX"], [10, E], [20, Nn], [0, "VERTEX"], [20, Nn + 5], [0, "SEQEND"]]) +
    P([[0, "POLYLINE"], [8, "one"], [0, "VERTEX"], [10, E], [20, Nn], [0, "SEQEND"], [0, "SEQEND"]]) +
    P([[0, "POLYLINE"], [8, "mesh"], [70, 64], [0, "VERTEX"], [10, E], [20, Nn], [70, 192], [0, "VERTEX"], [10, E + 3], [20, Nn + 3], [70, 192], [0, "VERTEX"], [10, 0], [20, 0], [70, 128], [71, 1], [72, 2], [0, "SEQEND"]])), "poly.dxf");
  run("lwpolylines: unequal 10s and 20s, one vertex, an elevation", ENT(
    P([[0, "LWPOLYLINE"], [8, "a"], [10, E], [10, E + 1], [10, E + 2], [20, Nn], [20, Nn + 1], [38, 1340]]) +
    P([[0, "LWPOLYLINE"], [8, "b"], [10, E], [20, Nn]]) +
    P([[0, "LWPOLYLINE"], [8, "c"], [10, E], [20, Nn], [10, "x"], [20, Nn]])), "lw.dxf");
  run("texts: formatting codes, an empty string, height 0 and missing, a backslash with no semicolon, no code 1", ENT(
    P([[0, "TEXT"], [8, "t"], [10, E], [20, Nn], [1, "\\Lunder\\l;lined"], [40, -3]]) +
    P([[0, "TEXT"], [8, "t"], [10, E], [20, Nn], [1, "   "], [40, "0"]]) +
    P([[0, "TEXT"], [8, "t"], [10, E], [20, Nn], [1, "a \\\\P; b \\9x; c \\Hnosemi"]]) +
    P([[0, "MTEXT"], [10, E + 1], [20, Nn + 1], [1, "{}{\\A1;}"], [1, "second code 1"]]) +
    P([[0, "TEXT"], [8, "t"], [10, E], [1, "no y"]]) +
    P([[0, "TEXT"], [10, E], [20, Nn]])), "text.dxf");
  run("circles and arcs", ENT(
    P([[0, "CIRCLE"], [8, "c"], [10, E + 50], [20, Nn + 50], [40, 12.5]]) +
    P([[0, "CIRCLE"], [8, "zero"], [10, E], [20, Nn], [40, 0]]) +
    P([[0, "CIRCLE"], [8, "neg"], [10, E], [20, Nn], [40, -2]]) +
    P([[0, "CIRCLE"], [8, "nocentre"], [40, 2]]) +
    P([[0, "ARC"], [8, "a"], [10, E], [20, Nn], [40, 30], [50, 350], [51, 10]]) +
    P([[0, "ARC"], [8, "full"], [10, E], [20, Nn], [40, 30], [50, 45], [51, 45]]) +
    P([[0, "ARC"], [8, "noangles"], [10, E], [20, Nn], [40, 30]]) +
    P([[0, "ARC"], [8, "big sweep"], [10, E], [20, Nn], [40, 30], [50, -720], [51, 0]]) +
    P([[0, "ARC"], [8, "tiny"], [10, E], [20, Nn], [40, 30], [50, 0], [51, 0.001]]) +
    P([[0, "ARC"], [8, "far angles"], [10, E], [20, Nn], [40, 30], [50, 1e8], [51, 1e8 + 77.7]]) +
    P([[0, "ARC"], [8, "farther"], [10, E], [20, Nn], [40, 30], [50, 3.3e15], [51, 3.3e15 + 90]]) +
    P([[0, "ARC"], [8, "turns"], [10, E], [20, Nn], [40, 30], [50, 100000], [51, 3]]) +
    P([[0, "ARC"], [8, "inf end"], [10, E], [20, Nn], [40, 30], [50, 0], [51, "Infinity"]]) +
    P([[0, "ARC"], [8, "inf both"], [10, E], [20, Nn], [40, 30], [50, "Infinity"], [51, "Infinity"]])), "arcs.dxf");
  run("only an arc with no points: no usable geometry", ENT(P([[0, "ARC"], [10, E], [20, Nn], [40, 30], [50, "Infinity"], [51, "Infinity"]])), "a");
  run("entities the reader does not read are counted", ENT(
    P([[0, "INSERT"], [8, "x"], [2, "TREE"], [10, E], [20, Nn]]) + P([[0, "HATCH"], [8, "x"], [10, E], [20, Nn]]) +
    P([[0, "DIMENSION"]]) + P([[0, "INSERT"]]) + P([[0, "3DFACE"]]) + P([[0, "solid"]]) + pt(E, Nn) + P([[0, "SPLINE"], [10, E], [20, Nn]]) + P([[0, "insert"]])), "skip.dxf");
  run("rings: a closing point dropped, a two-point ring, a ring closed within a hair", ENT(
    P([[0, "LWPOLYLINE"], [8, "closed by a repeat"], [70, 1], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9], [10, E], [20, Nn]]) +
    P([[0, "LWPOLYLINE"], [8, "two"], [70, 1], [10, E], [20, Nn], [10, E + 9], [20, Nn]]) +
    P([[0, "LWPOLYLINE"], [8, "three, one a repeat"], [70, 1], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 0.0007], [20, Nn + 0.0007]]) +
    P([[0, "LWPOLYLINE"], [8, "just over"], [70, 1], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9], [10, E + 0.001], [20, Nn]]) +
    P([[0, "LWPOLYLINE"], [8, "0"], [70, 0], [10, E], [20, Nn], [10, E], [20, Nn]])), "rings.dxf");
}

/* ---- (d) broken files, and the refusals ---- */
{
  const good = ENT(P([[0, "LWPOLYLINE"], [8, "a"], [70, 1], [10, E], [20, Nn], [10, E + 9], [20, Nn], [10, E + 9], [20, Nn + 9]]) + P([[0, "TEXT"], [10, E], [20, Nn], [1, "x"]]));
  run("truncated mid-entity", good.slice(0, good.indexOf("20\n" + (Nn + 9))), "t.dxf");
  run("truncated mid-number", good.slice(0, good.indexOf(String(E + 9)) + 4), "t.dxf");
  run("truncated after a code", good.slice(0, good.indexOf("TEXT") + 5) + "10\n", "t.dxf");
  run("no ENTITIES section", P([[0, "SECTION"], [2, "HEADER"], [9, "$ACADVER"], [1, "AC1015"], [0, "ENDSEC"], [0, "SECTION"], [2, "BLOCKS"], [0, "LINE"], [10, E], [20, Nn], [11, E + 1], [21, Nn], [0, "ENDSEC"], [0, "EOF"]]), "x.dxf");
  run("a binary DXF sentinel", "AutoCAD Binary DXF\r\n\u001a\u0000\u0000\u0000SECTION\u0000\u0002HEADER\u0000\u0009$ACADVER\u0000\u0001AC1015\u0000", "b.dxf");
  run("an empty file", "", "e.dxf");
  run("only blanks", "\r\n\r\n   \n", "e.dxf");
  run("only an EOF", "0\nEOF\n", "e.dxf");
  run("latitude and longitude", ENT(P([[0, "LINE"], [10, -122.6625], [20, 39.0035], [11, -122.661], [21, 39.0040]])), "ll.dxf");
  run("latitude and longitude, a tie for toFixed", ENT(pt(1.0625, 0.0005) + pt(-179.9995, 89.99949999999999)), "ll.dxf");
  run("latitude and longitude, two exact ties for toFixed", ENT(pt(1.0625, 0.0625) + pt(-0.5, -0.0005)), "ll.dxf");
  run("local model coordinates", ENT(L(1234.5, 99999.4, 5, 6)), "loc.dxf");
  run("local x with a huge y", ENT(L(1234.5, 3e9, 5, 6)), "loc.dxf");
  run("x under 180, y over 90", ENT(L(100, 1e30, 5, 6)), "loc.dxf");
  run("metres, perhaps", ENT(L(E, Nn, 2.5e7, 1e6)), "m.dxf");
  run("out of range in y", ENT(L(E, Nn, E, 123456789012345680000)), "m.dxf");
  run("out of range, the largest double", ENT(L(E, Nn, 1.7976931348623157e308, 1)), "m.dxf");
  run("just State Plane", ENT(L(1e5, 0, 2e7, 2e7)), "edge.dxf");
}

/* ---- (e) pseudo-random drawings ---- */
{
  let s = 0x9e3779b9;
  const rnd = () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296; };
  const spell = v => {
    const k = Math.floor(rnd() * 6);
    if (k === 0) return String(v);
    if (k === 1) return v.toFixed(6);
    if (k === 2) return v.toExponential(9);
    if (k === 3) return "  " + v.toPrecision(12) + " ";
    if (k === 4) return "+" + v.toFixed(3);
    return N(v);
  };
  let body = "";
  for (let i = 0; i < 400; i++) {
    const cx = E - 3000 + rnd() * 6000, cy = Nn - 3000 + rnd() * 6000, r = rnd() < 0.05 ? rnd() * 1e-3 : rnd() * 400;
    const a0 = (rnd() - 0.5) * 1440, a1 = rnd() < 0.1 ? a0 : (rnd() - 0.5) * 1440;
    if (rnd() < 0.3) body += P([[0, "CIRCLE"], [8, "C" + (i % 7)], [10, spell(cx)], [20, spell(cy)], [40, spell(r)]]);
    else body += P([[0, "ARC"], [8, "A" + (i % 5)], [10, spell(cx)], [20, spell(cy)], [40, spell(r)], [50, spell(a0)], [51, spell(a1)]]);
  }
  run("random arcs and circles", ENT(body).replace(/\n/g, "\r\n"), "arcs.dxf");
  body = "";
  for (let i = 0; i < 150; i++) {
    const n = 2 + Math.floor(rnd() * 30), lw = rnd() < 0.5, closed = rnd() < 0.4;
    let x = E + (rnd() - 0.5) * 8000, y = Nn + (rnd() - 0.5) * 8000;
    const vs = [];
    for (let k = 0; k < n; k++) { x += (rnd() - 0.5) * 50; y += (rnd() - 0.5) * 50; vs.push([x, y]); }
    if (closed && rnd() < 0.5) vs.push(vs[0].slice());
    if (lw) body += P([[0, "LWPOLYLINE"], [8, "LW" + (i % 3)], [90, vs.length], [70, closed ? 1 : 0], ...vs.flatMap(v => [[10, spell(v[0])], [20, spell(v[1])], ...(rnd() < 0.2 ? [[42, spell((rnd() - 0.5) * 0)]] : [])])]);
    else body += P([[0, "POLYLINE"], [8, "PL" + (i % 3)], [66, 1], [70, closed ? 1 : 8], ...vs.flatMap(v => [[0, "VERTEX"], [8, "PL"], [10, spell(v[0])], [20, spell(v[1])], [30, spell(1300 + rnd() * 80)]]), [0, "SEQEND"]]);
    if (rnd() < 0.2) body += P([[0, "TEXT"], [8, "T"], [10, spell(x)], [20, spell(y)], [40, spell(rnd() * 10)], [1, "Label " + i + (rnd() < 0.3 ? "\\P;x{y}" : "")]]);
  }
  run("random polylines and texts", ENT(body), "lines.dxf");
}

fs.writeFileSync(out, JSON.stringify({ cases }));
console.log(`wrote ${cases.length} cases, ${cases.reduce((a, c) => a + c.entities.length, 0)} entities, to ${out}`);
