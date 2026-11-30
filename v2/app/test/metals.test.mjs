// The lab metals module, in node: node test/metals.test.mjs
//
// For every record of data/lab_metals.json — 77 holes, 140 sample locations —
// the current app's own module (js/labmetals.js, loaded in a sandbox) and this
// app's are asked for the same record and must answer with the same string.
// Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { holeHtml, sampleHtml, level, maxOf, fmtV } from "../src/metals.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const DATA = JSON.parse(fs.readFileSync(path.join(ROOT, "data/lab_metals.json"), "utf8"));

let fails = 0;
const check = (ok, name, got = "", ref = "") => {
  if (!ok) fails++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}${ref !== "" ? `  ref ${ref}` : ""}`);
};

// the current app's module, as it runs in a page
const box = { window: { SBMM_DATA: { lab_metals: DATA } }, SBMM: {}, SBMM_DATA: { lab_metals: DATA } };
vm.createContext(box);
vm.runInContext(fs.readFileSync(path.join(ROOT, "js/labmetals.js"), "utf8"), box);
const REF = box.SBMM.labMetals;

const holes = Object.keys(DATA.holes), samples = Object.keys(DATA.samples);
check(holes.length === 77 && samples.length === 140, "the source has 77 holes and 140 sample locations", `${holes.length}, ${samples.length}`);

const differ = (ids, mine, theirs) => ids.filter(id => mine(id) !== theirs(id));
const dh = differ(holes, id => holeHtml(id, DATA.holes[id], DATA.levels), id => REF.holeHTML(id));
check(dh.length === 0, "every hole's table is the current app's, character for character", dh.slice(0, 5).join(" "));
const ds = differ(samples, id => sampleHtml(id, DATA.samples[id], DATA.levels), id => REF.sampleHTML(id));
check(ds.length === 0, "every sample location's table is the current app's, character for character", ds.slice(0, 5).join(" "));

// the levels, and the highest value down a hole
let worst = 0;
for (const id of holes) for (const sym of ["Hg", "As", "Sb", "Tl", "Pb"]) {
  if (maxOf(DATA.holes[id], sym) !== REF.maxOf(id, sym)) worst++;
  for (const iv of DATA.holes[id].intervals) if (level(DATA.levels, sym, iv.m[sym]) !== REF.level(sym, iv.m[sym])) worst++;
}
check(worst === 0, "the level each value is over, and the highest of each metal down each hole, agree");

// what the handover file records, read off the tables
const rod = DATA.levels.ROD;
check(rod.Hg === 204 && rod.As === 6.1 && rod.Sb === 51 && rod.Tl === 1.3, "the ROD levels are the laboratory table's", JSON.stringify(rod));
const sb1 = holeHtml("SB-1", DATA.holes["SB-1"], DATA.levels);
check(/<td class="k mono">0–2\.5<\/td><td class="v mono lmpmb">150<\/td><td class="v mono lmrod">11<\/td>/.test(sb1), "SB-1's first interval: Hg 150 is over the PMB's 58 and under the ROD's 204, As 11 over the ROD's 6.1");
// a non-detect shows its detection limit, never a blank and never zero
const nd = samples.find(id => { const s = DATA.samples[id]; return ["Hg", "As", "Sb", "Tl"].some(k => s.m[k] == null && s.dl?.[k] != null); });
check(!!nd && /<td class="v mono"><[\d.,]+(<sup>|<\/td>)/.test(sampleHtml(nd, DATA.samples[nd], DATA.levels)), "a non-detect shows its detection limit, with its qualifier", nd ?? "none in the table");
check(fmtV(null) === "—" && fmtV(1234.5) === "1,235" && fmtV(32000) === "32,000" && fmtV(12.34) === "12.3" && fmtV(0.0384) === "0.038" && fmtV(6.1) === "6.1", "numbers are written as the table writes them");
// the exceedance lists are the table's own
const lists = samples.filter(id => { const s = DATA.samples[id], h = sampleHtml(id, s, DATA.levels); return (s.rod?.length ?? 0) > 0 !== h.includes('class="lmex"') && !(s.pmb?.length); });
check(lists.length === 0, "a location that exceeds says so with the table's own lists", lists.slice(0, 3).join(" "));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
