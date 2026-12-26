// What is in the ground, in node: node test/underground.test.mjs
//
// The laboratory's results as the page reads them out of data/pdi/soil_metals.json
// (which tools/build_pdi.py --check holds to the laboratory tables themselves):
// every word of every sample is on its hole's card and in the table with the
// digits and the qualifier it was written with; a non-detect is its limit and
// over nothing; a field duplicate is beside its sample and counted nowhere. And
// the words round them: what a search asks for, the scale's ticks, the count.
// Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { grouped, highest, metalAsked, METAL_NAMES, readWord, soilHtml, soilRows, wordLevel, wordSaid } from "../src/metals.ts";
import { along, countSaid, metalSaid, settingFrom, ticksOf } from "../src/underground.ts";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const SRC = JSON.parse(fs.readFileSync(path.join(ROOT, "data/pdi/soil_metals.json"), "utf8"));
const T = s => ({ units: SRC.units, symbols: SRC.symbols, levels: SRC.levels, source: SRC.sources[s], records: SRC[s] });

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  got ${got}` : ""}`); };

// ---- every word of the source, on the cards and in the table
let words = 0, dups = 0, off = [], tabled = [];
for (const s of ["pdi", "ea", "epa"]) {
  const t = T(s);
  for (const [hole, list] of Object.entries(t.records)) {
    for (const x of list) for (const row of [x[4], x[5]].filter(Boolean)) for (const w of row.split(" ")) if (w !== "-") { words++; if (!readWord(w)) off.push(`${hole} ${w}`); }
    // the card, read back: its rows in order, each cell's digits and mark
    const html = soilHtml(hole, list, t);
    const rows = [...html.matchAll(/<tr(?: class="(dup)")?[^>]*><td class="k[^>]*>([^<]*)<\/td>(.*?)<\/tr>/g)];
    const heads = [...html.matchAll(/<tr><th>ft<\/th>(.*?)<\/tr>/g)].map(m => [...m[1].matchAll(/>([A-Z][a-z]?)<\/th>/g)].map(k => k[1]));
    const want = list.flatMap(x => [x[4], x[5]].filter(Boolean));
    if (rows.length !== want.length * heads.length) { off.push(`${hole}: ${rows.length} rows`); continue; }
    heads.forEach((ks, h) => want.forEach((row, i) => {
      const cells = [...rows[h * want.length + i][3].matchAll(/<td class="([^"]*)">(.*?)<\/td>/g)];
      ks.forEach((k, c) => {
        const w = row.split(" ")[t.symbols.indexOf(k)], r = readWord(w), text = cells[c][2].replace(/<\/?sup>/g, "").replace(/&lt;/g, "<");
        const as = !r ? "—" : (r.under ? "<" : "") + grouped(w.replace(/[UJ+-]+$/, "")) + w.replace(/^[\d.]+/, "");
        if (text !== as) off.push(`${hole} ${k}: ${text} for ${w}`);
        if (r?.under && /lm(rod|pmb)/.test(cells[c][1])) off.push(`${hole} ${k}: a non-detect over a level`);
      });
    }));
    // a metal nobody reported has no column, and one that was has
    const shown = new Set(heads.flat());
    t.symbols.forEach((k, i) => { if (want.some(r => r.split(" ")[i] !== "-") !== shown.has(k)) off.push(`${hole}: ${k}`); });
  }
  const holes = Object.keys(t.records), out = soilRows(t, holes.map(name => ({ name, of: s })), "As");
  let n = 0;
  holes.forEach((name, hole) => { for (const x of t.records[name]) for (const [k, row] of [["sample", x[4]], ["field duplicate", x[5]]]) {
    if (!row) continue;
    if (k !== "sample") dups++;
    const r = out[n++];
    if (r.hole !== hole || r.row.hole !== name || r.row.kind !== k || r.row.from_ft !== x[0] || r.row.to_ft !== x[1] || r.row.sample !== x[2]) tabled.push(`${name} ${x[2]}`);
    row.split(" ").forEach((w, i) => { const v = r.row[`${t.symbols[i]} (mg/kg)`], q = r.row[`${t.symbols[i]} q`], d = w.replace(/[UJ+-]+$/, ""); if (w === "-" ? v !== null : w.includes("U") ? v !== `<${d}` : v !== Number(d)) tabled.push(`${name} ${t.symbols[i]} ${v}`); if (w !== "-" && (q !== w.slice(d.length) || r.row._written[`${t.symbols[i]} (mg/kg)`] !== (w.includes("U") ? "<" : "") + grouped(d))) tabled.push(`${name} ${q}`); });
  } });
  if (n !== out.length) tabled.push(`${out.length} rows for ${n}`);
  if (Object.keys(out[0].row)[7] !== "As (mg/kg)") tabled.push("the metal asked for is not first");
}
check(words > 27000 && !off.length, "every result of every sample is on its hole's card with its own digits and qualifier, and a non-detect is over no level", off.length ? off.slice(0, 5).join(" | ") : `${words} results`);
check(dups === 123 && !tabled.length, "and in the table, a row a sample and a row a field duplicate that says it is one", tabled.length ? tabled.slice(0, 5).join(" | ") : `${dups} duplicates`);

// ---- one word at a time
check(["9900", "1.2U", "0.10UJ", "3.1J+", "22000", "4.0J-"].map(w => { const r = readWord(w); return wordSaid(r) + r.q; }).join(" ") === "9,900 <1.2U <0.10UJ 3.1J+ 22,000 4.0J-" && [undefined, "", "-", "U", "1.2X", "1.2 3"].every(w => readWord(w) === null), "a word is read with the digits it was written with, and what is not one is not");
check(wordLevel(SRC.levels, "Hg", readWord("204")) === "pmb" && wordLevel(SRC.levels, "Hg", readWord("205")) === "rod" && wordLevel(SRC.levels, "Hg", readWord("500U")) === "" && wordLevel(SRC.levels, "Fe", readWord("90000")) === "", "a level is gone over, not met; a limit over it is not a result over it");
const mark = soilHtml("x", [[0, 2, "a", "d", SRC.symbols.map(() => "1").join(" ")], [2, 5, "b", "d", SRC.symbols.map(() => "2").join(" ")]], T("pdi"), 2);
check((mark.match(/class="at"/g) ?? []).length === 2 && /class="at" title="b · d"/.test(mark) && !/class="at" title="a/.test(mark), "the interval pointed at is marked, in both tables, and where two meet it is the lower");
const most = highest(SRC.pdi["SB-9"], 0);
check(most && !most.word.under && (SRC.pdi["SB-9"]).every(s => { const w = readWord(s[4].split(" ")[0]); return !w || w.under || w.v <= most.word.v; }) && highest([[0, 1, "a", "d", "9U"]], 0) === null, "the highest is of what was found: a hole of non-detects has none", most && wordSaid(most.word));

// ---- a search
const ask = s => { const a = metalAsked(s.split(" ")); return a && `${a.metal}:${a.rest.join(" ")}`; };
check(ask("SB-24 mercury") === "Hg:SB-24" && ask("arsenic TP70") === "As:TP70" && ask("SB-24 hg") === "Hg:SB-24" && ask("SB-24 as") === "As:SB-24" && ask("merc SB-9") === "Hg:SB-9", "a hole and a metal are asked for either way round, by name or by symbol");
check(ask("as built") === null && ask("co sample") === null && ask("mercury") === null && ask("SB-24") === null && ask("lead SB-4") === "Pb:SB-4" && ask("led x") === null, "and a word that only begins like one, or stands alone, asks for no metal");
check(SRC.symbols.every(k => METAL_NAMES[k]), "every metal there is has its name");

// ---- the scale, the count, the reading
const hg = { metal: "Hg", units: "mg/kg", level: 204, lo: 2.04, hi: 6120, under: ["#000"], over: ["#fff"] };
const near = { ...hg, level: 110 };
check(ticksOf(hg).join(" ") === "10 100 1000" && ticksOf(near).join(" ") === "10 1000" && along(hg, 2.04) === 0 && along(hg, 6120) === 1 && along(hg, 1e9) === 1 && along(hg, 0) === 0 && along(hg, 204) > 0.55 && along(hg, 204) < 0.6, "ticks at the powers of ten that are not on the level's own place, and nothing off the bar", ticksOf(hg).join(" "));
const c = { holes: 3, holes_over: 1, samples: 1200, over: 1, under_limit: 2, limit_over: 1 };
check(countSaid(c, hg) === "1 of 1,200 samples over the level, in 1 of 3 holes · 2 not detected, 1 of them at a limit over the level" && countSaid({ ...c, holes: 1, samples: 1, under_limit: 0 }, { ...hg, level: null }) === "1 sample in 1 hole", "what is over the level is counted, and the limits that are over it beside it");
const m = { metal: "Hg", word: "2200J", duplicate: null, over: true, colour: "#fff", under: false, top: 2.5, base: 5, sample: "a" };
check(metalSaid(m) === "mercury 2,200 mg/kg, over the ROD level · 2.5–5 ft" && metalSaid({ ...m, word: "0.10U", over: false }) === "mercury <0.10 mg/kg, not detected · 2.5–5 ft" && metalSaid({ ...m, word: "-", top: null, base: null }) === "mercury not sampled here", "the reading under the pointer says the result, which side of the level it is, and the interval");
const S0 = settingFrom(null);
check(S0.metal === "" && S0.see && S0.sunk && !S0.cut && S0.depth === 50 && settingFrom("{").metal === "" && settingFrom('{"metal":"Xx","depth":9000,"see":false}').metal === "" && settingFrom('{"metal":"As","depth":70,"see":false}').depth === 70 && !settingFrom('{"see":false}').see, "what the browser kept is taken where it makes sense, and nothing else");

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);
