// A well's water through time and what is in it, in node: node test/wells.test.mjs
//
// The charts are read off the tables the pack carries (data/v2, checked
// against their sources by tools/build_gwater.py --check). What they decide —
// where a reading goes, what is hollow, what a line joins, what is said of a
// trend — is checked here on cases made by hand and on every well there is.
// Prints PASS/FAIL lines; any FAIL exits 1.

import { readFileSync } from "node:fs";
import { aboutOf, analytesOf, besides, daily, chemCsv, dayOf, dayText, dotsOf, HYDRO, hydroGeom, hydrograph, inSeason, isoDay, levelAbout, levelChart, levelRows, levelsCsv, lineOf, readingText, seasonOf, spanText, standing, ticks, TREND, trend, trendGeom, trendSaid, yearTicks } from "../src/wells.ts";
import { boxOf, meet } from "../src/ink.ts";
import { parseXml } from "./svgcheck.mjs";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };
const read = f => JSON.parse(readFileSync(new URL(`../../../data/v2/${f}`, import.meta.url), "utf8"));
const gw = read("gwater.json"), chem = read("gwchem.json");
const well = id => gw.wells.find(w => w.id === id);
// (the pack puts the two surveys of the impoundment beside its gauge)
gw.known = { name: "Herman Impoundment", levels: [{ day: dayOf(2024, 1, 30), z: 1336.58, by: "the lidar, Jan 2024" }, { day: dayOf(2026, 8, 17), z: 1336.45, by: "the survey, Aug 2026" }] };
const beside = z => [{ name: "impoundment", key: "hi", pts: [[100, z], [400, z + 0.1]] }];

/** The texts of a drawing as the boxes their letters fill at 11 px, and the pairs of them that lie over one another. */
const clashes = svg => {
  const [, W, H] = /viewBox="0 0 ([\d.]+) ([\d.]+)"/.exec(svg).map(Number);
  const t = [...svg.matchAll(/<text([^>]*)>([^<]*)<\/text>/g)].filter(m => m[2]).map(m => {
    const at = k => Number(new RegExp(` ${k}="([-\\d.]+)"`).exec(m[1])?.[1]), a = /text-anchor="(\w+)"/.exec(m[1])?.[1];
    // (what is named is in the words' face, and every number in the numbers')
    return { s: m[2], ...boxOf(at("x"), at("y"), m[2], 11, /class="(rf|gn|ln|u)\b/.test(m[1]) ? "sans" : "mono", a) };
  });
  const out = t.filter(p => p.x0 < -1 || p.x1 > W + 1 || p.y0 < -1 || p.y1 > H + 1).map(p => `off: ${p.s}`);
  t.forEach((p, i) => t.slice(i + 1).forEach(q => { if (meet(p, q)) out.push(`${p.s}|${q.s}`); }));
  return out;
};

// ---- dates
check("a day is said and written as the calendar has it", dayText(dayOf(2025, 9, 29)) === "29 Sep 2025" && isoDay(dayOf(2000, 2, 9)) === "2000-02-09");
check("a round's days are said once each", spanText(dayOf(2025, 9, 29), dayOf(2025, 10, 2)) === "29 Sep – 2 Oct 2025" && spanText(dayOf(2011, 3, 1), dayOf(2011, 3, 4)) === "1 – 4 Mar 2011" && spanText(dayOf(2000, 1, 5), dayOf(2000, 1, 5)) === "5 Jan 2000" && spanText(dayOf(2003, 12, 30), dayOf(2004, 1, 2)) === "30 Dec 2003 – 2 Jan 2004");
check("an axis is marked at round numbers", ticks(1320.4, 1331, 4).join() === "1322,1324,1326,1328,1330" || ticks(1320.4, 1331, 4).every(v => v % 5 === 0), ticks(1320.4, 1331, 4).join());
check("and a run of years at whole ones", yearTicks(dayOf(1999, 6, 1), dayOf(2025, 10, 1)).join() === "2000,2005,2010,2015,2020,2025");

// ---- the level about a date
const w0 = { id: "T-1", x: 0, y: 0, ground: 100, toc: 102, depth: 30, top: 10, bot: 20, levels: [[100, 12, 90, 0, 0], [200, null, null, 1, 0], [300, 10, 92, 0, 0], [303, 10.5, 91.5, 0, 0], [2000, 9, 93, 0, 0]] };
check("a round's own reading is the level on it, the later of two", levelAbout(w0, 298, 305).z === 91.5);
check("else the nearest within 120 days, and none beyond", levelAbout(w0, 150, 160).z === 90 && levelAbout(w0, 900, 901) === null && levelAbout(w0, 200, 200, 0) === null);
check("how the site stands is the middle well's own departure", standing([{ ...w0, levels: Array.from({ length: 9 }, (_, i) => [i * 100, 1, 50 + i, 0, 0]) }], [[800, 800], [0, 0], [5000, 5000]]).join() === "4,-4,");

// ---- the hydrograph
{
  const g = hydroGeom(w0), s = hydrograph(w0, [], 250);
  parseXml(s);
  check("a higher level is higher on the chart, on the plot and at the pipe", g.y(93) < g.y(90) && g.Y(100) < g.Y(70) && Math.abs(g.Y(g.Z0) - (HYDRO.h - HYDRO.b)) < 1e-9 && Math.abs(g.Y(g.Z1) - HYDRO.t) < 1e-9);
  check("the line joins readings and breaks at a dry one and across years without any", /class="ln" d="M[^M]*M[^M]*M[^M]*"/.test(s), /class="ln" d="([^"]*)"/.exec(s)[1]);
  check("every level is a mark, and a dry visit another, at the foot", (s.match(/class="pt"/g) ?? []).length === 4 && (s.match(/class="dry"/g) ?? []).length === 1);
  check("a reading is said with its level, its depth and who read it", readingText(w0, w0.levels[0], ["EA"]) === "11 Apr 1970 · 90.00 ft · 10.0 ft below ground · EA" && /dry/.test(readingText(w0, w0.levels[1], ["EA"])));
  check("a water beside it is drawn where it does not flatten the well's own, and left out where it would", /impoundment/.test(hydrograph(w0, beside(95))) && !/impoundment/.test(hydrograph(w0, beside(160))));
  const k = hydrograph(w0, [], null, [0, 4000]), at = [...k.matchAll(/class="pt" cx="([\d.]+)"/g)].map(m => Number(m[1]));
  check("kept to other days, it is drawn on those", at.every(v => v > HYDRO.l && v <= HYDRO.l + (HYDRO.w - HYDRO.l - HYDRO.r) * 0.5 + 0.1), at.join());
  check("a well with no visit has no chart", hydrograph({ ...w0, levels: [] }) === "");
}
{
  let drawn = 0, over = [];
  for (const w of gw.wells) {
    if (!w.levels.length) { if (hydrograph(w)) bad++; continue; }
    const s = hydrograph(w, besides(gw, w.levels[0][0], w.levels.at(-1)[0]), dayOf(2025, 9, 30));
    parseXml(s);
    drawn++;
    if (/NaN|Infinity/.test(s)) over.push(`${w.id} NaN`);
    if ((s.match(/class="pt"/g) ?? []).length !== w.levels.filter(l => l[2] !== null).length) over.push(`${w.id} marks`);
    for (const c of clashes(s)) over.push(`${w.id} ${c}`);
  }
  check("every well's chart is well-formed, has a mark a level, and no two of its words lie over one another", over.length === 0 && drawn > 85, `${drawn} drawn; ${over.slice(0, 6).join("; ")}`);
}
{
  const r = levelRows(well("MW-13"));
  check("a card's rows: the last level and its day, the range, the readings, the screen", r.length === 4 && /ft down$/.test(r[0][1]) && r[3][0] === "Screen", JSON.stringify(r[0]));
}
{
  const csv = levelsCsv(gw.wells, gw.sources).trim().split("\n");
  check("the levels leave as a row a reading", csv.length - 1 === gw.wells.reduce((n, w) => n + w.levels.length, 0) && csv[0].split(",").length === 10, `${csv.length - 1} rows`);
}

// ---- the waters beside them
{
  const hi = gw.waters.find(w => w.name === "Herman Impoundment"), lake = gw.waters.find(w => w.name === "Clear Lake"), pit = gw.waters.find(w => w.name === "Northwest Pit");
  const r = w => [Math.min(...w.levels.map(l => l[1])), Math.max(...w.levels.map(l => l[1]))];
  check("the pit's staff reads upwards from its zero, 1,325.24 ft, and says that no survey of it is on record", r(pit)[0] > 1325.24 && pit.levels.length === 12 && /zero not surveyed/.test(pit.note), `${r(pit)}`);
  check("the impoundment is the same water by hand and by both its loggers: 1,334 to 1,341 ft, always over the lake and never at the pipes that let it out", r(hi)[0] > 1334.3 && r(hi)[1] < 1341.53 && hi.bys.length === 3 && [0, 1, 2].every(k => hi.levels.filter(l => l[2] === k).length > 100) && (() => { const at = new Map(lake.levels); return hi.levels.every(l => l[1] - at.get(l[0]) > 5); })(), `${r(hi)}, ${hi.levels.length} levels; the lake ${r(lake)}`);
  check("its logger stands at the level surveyed on 17 August 2026, and within half a foot of the lidar's of 30 January 2024", gw.known.levels.every((k, i) => Math.abs(hi.levels.find(l => l[0] === k.day)[1] - k.z) < [0.5, 0.02][i]));
  const b = besides(gw, dayOf(2000), dayOf(2025, 12, 31));
  check("beside a well a water is a month's middle reading", b.length === 2 && b.every(q => q.pts.every((p, i) => !i || p[0] - q.pts[i - 1][0] > 0)) && b.every(q => q.pts.length < 330) && aboutOf(b)[0] > 1334, b.map(q => `${q.name} ${q.pts.length}`).join());
  for (const w of [hi, lake]) { const c = levelChart(w.name, w.levels, w === hi ? gw.known.levels : []); parseXml(c.svg); check(`${w.name}'s own chart is well-formed and small`, c.svg.length < 60000 && !/NaN/.test(c.svg) && clashes(c.svg).length === 0, `${c.svg.length} bytes`); }
}

// ---- the chemistry
{
  const c = {
    sources: ["S"], levels: { site: { name: "L", of: "", at: { 0: 2 } }, mcl: { name: "MCL", of: "", at: { 0: 2 } } }, analytes: [{ name: "Mercury", sym: "Hg", unit: "µg/L", group: "Metals" }],
    samples: [["A", 100, "low flow"], ["A", 400, "low flow"], ["A", 700, "low flow"], ["A", 700, "low flow", true], ["A", 700, "purge"], ["B", 700, "low flow"]].map(([site, day, how, dup]) => ({ site, day, how, ...(dup ? { dup } : {}), src: 0, codes: ["X"] })),
    results: [[0, 0, 0, 1, "", 0, 0], [0, 0, 1, 0.2, "U", 1, 0], [1, 0, 0, 3, "J", 0, 0], [2, 0, 0, 5, "", 0, 0], [3, 0, 0, 5.2, "", 0, 0], [4, 0, 0, 40, "", 0, 0], [2, 0, 1, 9, "R", 0, 0], [5, 0, 0, 7, "", 0, 0]], ions: [],
  };
  const { dots, rejected } = dotsOf(c, "A", 0);
  check("a site has its own results, in order of day; a rejected one is counted and not drawn", dots.length === 6 && rejected === 1 && dots.every((d, i) => !i || d.day >= dots[i - 1].day));
  check("the line is the routine samples': no duplicate, no purge", lineOf(dots, 0).map(d => d.v).join() === "1,3,5" && lineOf(dots, 1).length === 1);
  const s = trend(c, "A", 0);
  parseXml(s);
  check("a non-detect is hollow, at its limit, with the way it goes", /class="m ds nd"/.test(s) && /class="lt ds"/.test(s) && (s.match(/class="m [^"]*nd/g) ?? []).length === 1);
  check("a purge is a square, a duplicate faint", /<rect class="m tt"/.test(s) && /class="m tt dup"/.test(s));
  check("two levels that are one are said once", /SBMM level and MCL 2/.test(s) && (s.match(/class="lv /g) ?? []).length === 1);
  check("values over more than thirty times are on a log scale", trendGeom(dots, [2]).log && / · log</.test(s));
  check("what is said: the rounds, how many over the level, how many under their limit", trendSaid(c, "A", 0) === "total 1, 3, 5 µg/L · 2 of 3 days over the level · 1 rejected at validation, not shown", trendSaid(c, "A", 0));
}
// ---- the seasons: against the table made when the data were first read (out/scribe_hg_level.csv), which --check holds the source to
{
  const hg = chem.analytes.findIndex(a => a.name === "Mercury"), of = id => dotsOf(chem, id, hg).dots;
  const med = q => { const v = q.map(d => d.v).sort((a, b) => a - b), n = v.length; return (v[(n - 1) >> 1] + v[n >> 1]) / 2; };
  const want = { HP14: [26, 16, 233.5, 4, 22.9], "MW-02": [22, 14, 66.9, 5, 13.5], "MW-13": [15, 9, 154, 4, 12.45], "MW-05": [18, 12, 192.5, 3, 180], "MW-06": [10, 5, 11.5, 2, 38.8] };
  const off = Object.entries(want).filter(([id, [n, sn, sm, an, am]]) => { const d = of(id), sp = daily(d, 1, "spring"), au = daily(d, 1, "autumn"); return Math.abs(daily(d, 1).length - n) > 1 || sp.length !== sn || Math.abs(med(sp) - sm) > 0.06 || au.length !== an || Math.abs(med(au) - am) > 0.06; });
  check("dissolved mercury's springs and autumns are as first worked out, at five wells", off.length === 0, JSON.stringify(off));
  check("a season is the months it says", inSeason(dayOf(2005, 3, 1), "spring") && inSeason(dayOf(2005, 6, 30), "spring") && !inSeason(dayOf(2005, 7, 1), "spring") && inSeason(dayOf(2005, 9, 1), "autumn") && inSeason(dayOf(2005, 12, 31), "autumn"));
  const d = of("MW-13");
  check("MW-13's rounds are joined in the spring, and what is said is of springs alone", seasonOf(d) === "spring" && /^dissolved in spring [\d.,]+ \(2000\) … [\d.,]+ \(2023\) µg\/L · median of 9 springs 154, of 4 autumns 12\.\d+ · /.test(trendSaid(chem, "MW-13", hg, "spring")), trendSaid(chem, "MW-13", hg, "spring"));
  const s = trend(chem, "MW-13", hg, "spring"), line = f => (new RegExp(`class="tl ${f}" d="([^"]*)"`).exec(s)?.[1].match(/[ML]/g) ?? []).length;
  check("the two fractions are two lines, each of its own springs", line("ds") === daily(d, 1, "spring").length && line("tt") === (daily(d, 0, "spring").length > 1 ? daily(d, 0, "spring").length : 0) && d.some(q => !q.diss), `${line("ds")} dissolved, ${line("tt")} total`);
  check("mercury reported in ng/L is on the one scale", chem.analytes.filter(a => a.name === "Mercury").length === 1 && chem.analytes[hg].unit === "µg/L");
  check("the strongest of the runoff is HIPR-5's, December 2015", (() => { const m = dotsOf(chem, "HIPR-5", hg).dots.filter(q => !q.diss).sort((a, b) => b.v - a.v)[0]; return m.v === 14800 && isoDay(m.day).startsWith("2015-12"); })());
}
{
  const metals = chem.analytes.flatMap((a, i) => (a.group === "Metals" || a.group === "Major ions" || a.group === "Field readings" ? [i] : [])), over = [];
  let n = 0;
  for (const site of new Set(chem.samples.map(s => s.site))) for (const { i } of analytesOf(chem, site)) {
    if (!metals.includes(i)) continue;
    const season = seasonOf(dotsOf(chem, site, i).dots), s = trend(chem, site, i, season);
    if (!s) continue;
    n++;
    parseXml(s);
    if (/NaN|Infinity/.test(s)) over.push(`${site} ${i} NaN`);
    const { dots } = dotsOf(chem, site, i), g = trendGeom(dots, []);
    if (dots.some(d => g.x(d.day) < TREND.l - 0.1 || g.x(d.day) > TREND.w - TREND.r + 0.1 || g.y(d.v) < TREND.t - 0.1 || g.y(d.v) > TREND.h - TREND.b + 0.1)) over.push(`${site} ${chem.analytes[i].name} outside`);
    for (const c of clashes(s)) over.push(`${site} ${chem.analytes[i].name} ${c}`);
  }
  check("every metal, ion and reading of every water: well-formed, inside its plot, no words over one another", over.length === 0 && n > 1500, `${n} drawn; ${over.length}: ${over.slice(0, 6).join("; ")}`);
}
{
  const csv = chemCsv(chem).trim().split("\n");
  check("the results leave as a row a result", csv.length - 1 === chem.results.length, `${csv.length - 1} rows`);
  check("and a well's alone as its own", chemCsv(chem, new Set(["MW-13"])).trim().split("\n").slice(1).every(l => l.startsWith("MW-13,")));
}
const text = JSON.stringify([gw, chem, read("ds_water_samples.json")]);
check("no cultural, tissue or parcel record is in either table", !/tissue|tule|cultural|archaeolog|parcel|colony|wetland/i.test(text));

console.log(bad ? `${bad} FAILED` : "all passed");
process.exit(bad ? 1 : 0);
