// The boring log module, in node: node test/borelog.test.mjs
// (no flag: this node strips the types when it imports a .ts file; an older
// node 22 needs --experimental-strip-types).
//
// It checks, for all 44 holes of the payload, that the card's rows, its log
// and the CSV are made and the SVG is well-formed; the numbers the handover
// file records, read off the payload; what the card's log shows of each hole
// and where; and identity with the current app — its own module loaded in a
// sandbox and asked for the same hole — the CSV exactly, the card's rows and
// lead lines exactly. (The drawing is this app's own, src/logdraw.ts; that no
// two of its texts meet at any width is test/logdraw.test.mjs.) Prints
// PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseXml, flat, allText } from "./svgcheck.mjs";
import { clashes, wrongs, house, near, nums } from "./logcheck.mjs";
import { summary, lead, logCsv, classColor, PALETTE } from "../src/borelog.ts";
import { drawLog, cardScale, horizons } from "../src/logdraw.ts";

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
      const rows = summary(h), csv = logCsv(h), d = drawLog(h, { w: 356, ppf: cardScale(h.depth), card: true }), svg = d.svg;
      const root = parseXml(svg);
      if (root.tag !== "svg" || !rows.length || !csv.startsWith("table,")) throw new Error("empty output");
      PORT.set(h.id, { rows, csv, svg, d, root, els: flat(root) });
      ok++;
    } catch (e) { bad.push(`${h.id}: ${e.message}`); }
  }
  check(ok === HOLES.length && HOLES.length === 44, "every hole: summary, the card's log and logCsv run, the SVG parses", `${ok} of ${HOLES.length}`, bad.join("; "));
  // the house rules the SVG lives by
  const broken = new Set();
  for (const { els } of PORT.values()) for (const q of house(els)) broken.add(q);
  check(broken.size === 0, "every text and shape carries its colour as an attribute, no text is inside a title, none is under 11 px", `${broken.size}`, [...broken].slice(0, 4).join("; "));
  check(PALETTE.waste === "#E0733F" && classColor("bogus") === PALETTE.unknown, "the palette: waste #E0733F, an unknown class falls back to unknown");
}

// ---- 2. the numbers the handover file records, read off the payload ---------
{
  const h = HOLES.find(x => x.id === "SB-9");
  const P = PORT.get("SB-9");
  const nc = h.contacts.native_contact;
  const row = P.rows.find(r => r[0] === "Native contact");
  const cl = P.els.find(e => e.attrs.class === "hz" && e.attrs["data-key"] === "native"), title = cl && allText(cl.el);
  check(h.contacts.source === "remark" && row && row[1] === `${nc.toFixed(1)} ft · logger's remark`
      && cl && +cl.attrs["data-ft"] === nc && /logger's remark/.test(title),
    "SB-9: native contact read off the payload, labelled the remark on the card and on the line",
    `${nc} ft, ${row && row[1]}, line "${title}"`);
  // the contact has its depth on the ruler, as a tag, and its name at the end of its line, both level with it
  const tag = P.els.filter(e => e.tag === "text" && (e.attrs.class === "tag" || e.attrs.class === "hzw") && Math.abs(+e.attrs.y - P.d.yOf(nc) - 4) < 1).map(e => e.text);
  check(tag.join(" ") === `${nc.toFixed(1)} Native`, "SB-9: the log names the native contact at the end of its line, and its depth on the ruler", tag.join(" "));
  const count = cls => P.els.filter(e => e.attrs.class === cls).length;
  const ph = h.tests.filter(t => t.key === "pH" && t.depth != null).length;
  check(count("spt") === h.spt.length, "SB-9: one drive drawn per drive", count("spt"), h.spt.length);
  check(count("ph") === ph, "SB-9: one pH point per reading", count("ph"), ph);
  // (the penetrometer has no axis on a card's width: it is on the sheet, and the cursor reads it)
  const sheet = flat(parseXml(drawLog(h, { w: 1100, ppf: 9.6 }).svg)).filter(e => e.attrs.class === "pen").length;
  check(sheet === h.pen.length, "SB-9: one penetrometer mark per reading, on the sheet", sheet, h.pen.length);
  const wat = P.els.find(e => e.attrs.class === "level");
  check(wat && +wat.attrs["data-ft"] === h.water.depth && near(nums(wat.attrs.d)[1] + 9, P.d.yOf(h.water.depth), 0.2), "SB-9: the water symbol at the payload's level", wat && wat.attrs["data-ft"], h.water.depth);
  const sptN = count("n");
  console.log(`     SB-9 as drawn: ${h.spt.length} SPT drives (${sptN} numbers printed), ${h.pen.length} penetrometer readings, ${ph} pH points, water at ${h.water.depth} ft`);

  const h7 = HOLES.find(x => x.id === "SB-7");
  const f7 = PORT.get("SB-7").rows.find(r => r[0] === "Flags");
  check(h7.contacts.flags.length === 2 && f7 && f7[1] === h7.contacts.flags.join(" · "), "SB-7: both flags named on the card", f7 && f7[1]);

  const flagged = HOLES.filter(x => x.contacts.flags.length).length;
  const carded = [...PORT.values()].filter(p => p.rows.some(r => r[0] === "Flags")).length;
  check(carded === flagged, "every hole with a disagreement says so on its card", `${carded} of ${HOLES.length}`, `${flagged} flagged in the payload`);
}

// ---- 3. what the card's log shows of each hole, and where ---------------------
// Everything logged at its depth; each horizon said; its words beside the columns and never over what was measured; and
// the logger's contact and the strata's both there where they differ, each as itself.
{
  const bad = [], hits = [], over = [];
  let said = 0, want = 0, two = 0;
  for (const h of HOLES) {
    const { d, els } = PORT.get(h.id), c = clashes(els);
    bad.push(...wrongs(h, d, [], els).out);
    hits.push(...[...c.hits, ...c.off].map(s => `${h.id} ${s}`));
    const hz = horizons(h), tags = els.filter(e => e.attrs.class === "tag").map(e => e.text), names = els.filter(e => e.attrs.class === "hzw");
    want += hz.length;
    said += hz.filter(q => tags.includes(q.ft.toFixed(1)) && names.some(e => e.text === q.word)).length;
    for (const e of names) if (+e.attrs.x < d.at.right) over.push(`${h.id} "${e.text}"`);
    const [a, b] = [h.contacts.native_contact, h.contacts.waste_base_strata];
    if (a != null && b != null && Math.abs(a - b) > 0.01) { two++; if (!hz.some(q => q.key === "native" && q.ft === a) || !hz.some(q => q.key === "strata" && q.ft === b)) bad.push(`${h.id}: the two statements of the contact are not both drawn`); }
  }
  check(bad.length === 0, "the card's log: every unit, horizon, drive and pH reading of 44 holes at its own depth", `${bad.length} not`, bad.slice(0, 6).join("; "));
  check(said === want && over.length === 0 && two > 10, `every horizon is said, by name beside the columns and by depth on the ruler (${want}; in ${two} holes the logger and the strata differ and both are drawn)`, `${said} of ${want}, ${over.length} over the columns`, over.slice(0, 6).join("; "));
  check(hits.length === 0, "no two texts of a card's log meet, and none runs off it", `${hits.length}`, hits.slice(0, 6).join("; "));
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
}

const ms = Date.now() - T0;
check(ms < 10000, "under ten seconds", `${ms} ms`);
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
