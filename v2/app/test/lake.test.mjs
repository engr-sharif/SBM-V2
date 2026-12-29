// Clear Lake and the impoundment, in node: node test/lake.test.mjs
//
// What is read of pasted readings, what the wells by the shore say of the
// lake, and that what is drawn has the lowest and the highest there is in it.
// Prints PASS/FAIL lines; any FAIL exits 1.

import { readFileSync } from "node:fs";
import { CHART, exceeds, highCsv, lakeCsv, lakeLevels, levelLines, LOGGED, loggedChart, nearLevel, path, readLevels, shoreCsv, shoreSays, shoreWells, waterYear } from "../src/lake.ts";
import { dayOf, isoDay } from "../src/wells.ts";
import { parseXml } from "./svgcheck.mjs";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };
const read = f => JSON.parse(readFileSync(new URL(`../../../data/v2/${f}`, import.meta.url), "utf8"));
const gw = read("gwater.json"), rec = read("clear_lake.json"), hi = read("impoundment.json");

// ---- readings pasted in
{
  const today = dayOf(2026, 12, 28), t = (s, zero = null) => readLevels(s, zero, today);
  const a = t("Date\tH.I. Stage (feet NAVD88)\n10/28/2026\t1335.30\n2026-11-02 09:20, 1,335.18\n\n11/5/26 1335.1\n2026-11-05\t1335.12\n");
  check("a date and a level a line, as a sheet gives them: a head is passed over, a time of day too, and of two for a day the later is taken", a.not.length === 0 && a.levels.map(l => `${isoDay(l[0])} ${l[1]}`).join() === "2026-10-28 1335.3,2026-11-02 1335.18,2026-11-05 1335.12", JSON.stringify(a));
  check("a staff reading takes the elevation of its zero, and is not taken without it", t("2026-11-02 0.7").levels.length === 0 && /gauge's zero is needed/.test(t("2026-11-02 0.7").not[0]) && t("2026-11-02 0.7", 1334.49).levels[0][1] === 1335.19);
  const b = t("2026-13-40, 1335\n2027-01-04, 1335\n2026-11-02, 1435.2\n2026-11-02\n15.2.2026 1335");
  check("what is no date, not yet, no level or none it could stand at is said and left", b.levels.length === 0 && b.not.length === 5, b.not.join(" | "));
}

// ---- a day's level: that day's, or the nearest reading and its own day
{
  const v = [[100, 1], [110, 2], [200, 3]], at = (d, n = 45) => nearLevel(v, d, n)?.[0] ?? null;
  check("a day has the reading of the day, else the nearest within so many days, else none", at(110) === 110 && at(104) === 100 && at(105) === 100 && at(106) === 110 && at(60) === 100 && at(54) === null && at(155) === 110 && at(156) === 200 && at(245) === 200 && at(246) === null && nearLevel([], 1, 9) === null);
}

// ---- the lake
{
  const all = lakeLevels(rec), z = all.map(l => l[1]);
  check("the lake since 1913: 1,317.24 ft in September 1920 to 1,332.14 in February 1998", all[0][0] === dayOf(1913) && Math.min(...z) === 1317.24 && Math.max(...z) === 1332.14 && all.length > 40000, `${all.length} days`);
  const lake = gw.waters.find(w => w.name === "Clear Lake"), by = new Map(all);
  check("and the lake with the wells is the same, day for day", lake.levels.every(l => by.get(l[0]) === l[1]));
  const e = exceeds(all, dayOf(2007, 10), [1318, 1322, 1326, 1330]);
  check("how often it stands over a level falls as the level rises", e.every((r, i) => !i || r.year <= e[i - 1].year) && e[0].year > 0.99 && e[3].year < 0.02 && e.every(r => r.autumn <= r.year + 0.1), e.map(r => `${r.z} ${(r.year * 100).toFixed(0)}/${(r.autumn * 100).toFixed(0)}`).join(" "));
  const x = d => (d - all[0][0]) / 120, d = path(all, x, v => 1340 - v), ys = [...d.matchAll(/[ML][\d.-]+ ([\d.-]+)/g)].map(m => Number(m[1]));
  check("drawn at a century's width it still comes to its lowest and its highest", Math.abs(Math.max(...ys) - (1340 - 1317.24)) < 0.06 && Math.abs(Math.min(...ys) - (1340 - 1332.14)) < 0.06 && (d.match(/M/g) ?? []).length < 5, `${ys.length} points`);
  check("a table of it has a row a day, and says which are provisional", lakeCsv(rec).split("\n").length === all.length + 2 && lakeCsv(rec).includes(",provisional\n"));
}

// ---- the wells beside it
{
  const ring = JSON.parse(readFileSync(new URL("../../../data/design_gis.json", import.meta.url), "utf8"));
  const lake = ring.features.filter(f => /^Clear Lake/.test(f.properties?.name ?? f.properties?.label ?? "") || /Clear Lake/.test(JSON.stringify(f.properties ?? {}))).map(f => (f.geometry.type === "Polygon" ? f.geometry.coordinates[0] : f.geometry.coordinates[0][0])).sort((a, b) => b.length - a.length)[0];
  const s = shoreWells({ ...gw, open: [{ name: "Clear Lake", ring: lake }] }), say = shoreSays(s);
  check("the shallow wells by the shore stand over the lake: four readings in five, and one in fifty under it", say.readings > 800 && say.over / say.readings > 0.8 && say.under / say.readings < 0.03 && say.usual > 0.5 && say.usual < 1.2, JSON.stringify(say));
  check("nearest first, none past five hundred feet", s.every((w, i) => w.off <= 500 && (!i || w.off >= s[i - 1].off)) && s.length > 20, `${s.length} wells`);
  check("MW-04, by the water, follows it to a few tenths of a foot", Math.abs(s.find(w => w.well.id === "MW-04").usual) < 0.3);
  check("each reading of each leaves as a row", shoreCsv(s).split("\n").length === s.reduce((n, w) => n + w.over.length, 0) + 2);
}

// ---- the charts
{
  const lake = gw.waters.find(w => w.name === "Clear Lake").levels, high = hi.levels.map(l => [l[0], l[1]]);
  for (const [a, b] of [[dayOf(2000), dayOf(2026, 10, 26)], [dayOf(2025, 10), dayOf(2026, 10)], [dayOf(2023, 10, 23), dayOf(2026, 10, 26)]]) {
    const q = levelLines("Herman Impoundment", [{ key: "lake", name: "lake", pts: lake }, { key: "hi", name: "impoundment", pts: high }], a, b, dayOf(2026, 1), 1341.53);
    parseXml(q.svg);
    check(`the two on one axis from ${isoDay(a)}: well-formed, the pipes over both`, !/NaN|undefined/.test(q.svg) && /the discharge pipes, 1,341.53 ft/.test(q.svg) && q.svg.length < 90000 && q.y(1341.53) > CHART.t, `${q.svg.length} bytes`);
  }
  for (const k of LOGGED) { const v = k.of(hi), c = loggedChart(k.name, v, k.key === "rain", v[0][0], v.at(-1)[0], k.dp); parseXml(c.svg); check(`its ${k.name.toLowerCase()} is drawn`, !/NaN|undefined/.test(c.svg) && c.svg.length < 40000, `${v.length} days, ${c.svg.length} bytes`); }
  const wet = hi.rain.filter(l => waterYear(l[0]) === 2026).reduce((n, l) => n + l[1], 0);
  check("the rain is the weather station's: 27 inches in water year 2026", wet > 26 && wet < 28.5, wet.toFixed(1));
  check("a water year begins in October", waterYear(dayOf(2025, 9, 30)) === 2025 && waterYear(dayOf(2025, 10, 1)) === 2026);
  const csv = highCsv(high, () => "x", hi).split("\n");
  check("the impoundment leaves with what its logger read on the same day", csv.length === high.length + 2 && csv.at(-2).split(",").length === 6 && csv.at(-2).split(",")[3] !== "");
}
process.exit(bad ? 1 : 0);
