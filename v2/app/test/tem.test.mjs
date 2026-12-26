// The TEM slice's page side, in node: node test/tem.test.mjs
//
// The slice itself is the worker's (the kernels, tested natively). What the
// page decides is small and is checked here: the job a setting asks for, a
// kept setting read back (and a spoiled one refused), and a sounding's own
// model as a chart — on the soundings the repository has, and on one made by
// hand. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { BANDS, cutAt, notesOf, probeChart, jobOf, mapJobOf, mapSettingFrom, seepJobOf, seepSettingFrom, settingFrom, soundingAt, soundingChart, wasteJobOf, wasteSettingFrom } from "../src/tem.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- a setting, and the job it asks for
const def = settingFrom(null);
check("with nothing kept, the slice is the current app's own: 30 ft below ground, blended, kriged", JSON.stringify(def) === JSON.stringify({ datum: "depth", depth: 30, elev: null, blend: true, method: "krig", cut: false, rect: null, follow: true }), JSON.stringify(def));
check("a kept setting is read back", JSON.stringify(settingFrom(JSON.stringify({ datum: "elev", depth: 80, elev: 1250, blend: false, method: "idw", cut: true, rect: [10, 20, 110, 120], follow: false }))) === JSON.stringify({ datum: "elev", depth: 80, elev: 1250, blend: false, method: "idw", cut: true, rect: [10, 20, 110, 120], follow: false }));
check("a cut kept with no rectangle, or one with no area, is no cut", settingFrom(JSON.stringify({ cut: true })).cut === false && settingFrom(JSON.stringify({ cut: true, rect: [5, 5, 5, 9] })).rect === null && settingFrom(JSON.stringify({ cut: true, rect: [0, 0, "a", 9] })).cut === false);
check("the cut is not part of what is asked of the worker: moving it asks for nothing", JSON.stringify(jobOf({ ...def, cut: true, rect: [0, 0, 9, 9] })) === JSON.stringify(jobOf(def)));

// ---- where the ground is first cut open
const model = [1000, 2000, 2400, 3600];
check("the cut is a square about the middle of the view", cutAt(model, 1500, 2500, 300).join() === "1350,2350,1650,2650");
check("kept inside what the model covers, at an edge and at a corner", cutAt(model, 1010, 2500, 300).join() === "1000,2350,1300,2650" && cutAt(model, 2390, 3590, 300).join() === "2100,3300,2400,3600");
check("no wider than the model", cutAt(model, 1700, 2800, 5000).join() === "1000,2000,2400,3600");
check("and about the model's own middle when the view is somewhere else", cutAt(model, 99999, 5, 300).join() === "1550,2650,1850,2950");
const spoiled = settingFrom(JSON.stringify({ datum: "elev", depth: -4, elev: "high", blend: "yes", method: "spline" }));
check("a spoiled one falls back, value by value: a level slice with no elevation is a depth slice", JSON.stringify(spoiled) === JSON.stringify(def), JSON.stringify(spoiled));
check("and what is not JSON at all is the default", JSON.stringify(settingFrom("{nonsense")) === JSON.stringify(def) && JSON.stringify(settingFrom("null")) === JSON.stringify(def));
check("a depth slice asks for a depth, a level slice for an elevation", JSON.stringify(jobOf(def)) === JSON.stringify({ kind: "tem", method: "krig", blend: true, at: { depth: 30 } }) && JSON.stringify(jobOf({ ...def, datum: "elev", elev: 1250, method: "nn" }).at) === JSON.stringify({ elev: 1250 }) && JSON.stringify(jobOf({ ...def, datum: "elev" }).at) === JSON.stringify({ depth: 30 }), JSON.stringify(jobOf(def)));

// ---- a derived map's setting, and its job on the slice's grid
const mdef = mapSettingFrom(null);
check("with nothing kept, a derived map is the current app's own: the top 30 ft as its geometric mean", JSON.stringify(mapJobOf(mdef, def)) === JSON.stringify({ kind: "temmap", method: "krig", blend: true, what: "interval", datum: "depth", a: 0, b: 30, show: "rhoG" }), JSON.stringify(mapJobOf(mdef, def)));
check("the top of the conductor is looked for below 10 ohm-m from the surface, on the grid the slice is read off", JSON.stringify(mapJobOf({ ...mdef, what: "top" }, { ...def, method: "idw", blend: false })) === JSON.stringify({ kind: "temmap", method: "idw", blend: false, what: "top", thr: 10, dir: "below", from: 0, show: "depth" }));
check("an interval between elevations names them, the higher first", JSON.stringify(mapJobOf({ ...mdef, datum: "elev" }, def)).includes('"datum":"elev","a":1330,"b":1300'));
const mbad = mapSettingFrom(JSON.stringify({ what: "bottom", datum: "elev", top: 50, bot: 20, ztop: 1200, zbot: 1250, ishow: "mean", thr: -3, dir: "sideways", from: -1, tshow: "depth" }));
check("a spoiled map setting falls back value by value, and an interval kept upside down is the default's", JSON.stringify(mbad) === JSON.stringify({ ...mdef, datum: "elev" }), JSON.stringify(mbad));
check("a kept one is read back", JSON.stringify(mapSettingFrom(JSON.stringify({ ...mdef, what: "top", thr: 25, dir: "above", from: 12, tshow: "thick" }))) === JSON.stringify({ ...mdef, what: "top", thr: 25, dir: "above", from: 12, tshow: "thick" }));

// ---- the two interpretations' settings and jobs
check("with nothing kept, the base of waste is mapped by whichever way holds better and shown as its thickness", JSON.stringify(wasteJobOf(wasteSettingFrom(null), def)) === JSON.stringify({ kind: "temwaste", method: "krig", map: "auto", show: "thick" }) && JSON.stringify(wasteSettingFrom(JSON.stringify({ map: "tem", show: "se" }))) === JSON.stringify({ map: "tem", show: "se" }) && JSON.stringify(wasteSettingFrom(JSON.stringify({ map: "guess", show: 3 }))) === JSON.stringify({ map: "auto", show: "thick" }) && JSON.stringify(wasteSettingFrom("{")) === JSON.stringify({ map: "auto", show: "thick" }));
check("the conductive zones are looked for 0 to 100 ft under the impoundment's water, below the band's own most conductive tenth", JSON.stringify(seepJobOf(seepSettingFrom(null), def)) === JSON.stringify({ kind: "temseep", method: "krig", top: 0, bot: 100, thr: 0 }) && BANDS.length === 4);
check("a band and a threshold set by hand are asked for; a band there is not, or a threshold not above zero, is the default", JSON.stringify(seepJobOf(seepSettingFrom(JSON.stringify({ band: "50-150", thr: 8 })), { ...def, method: "nn" })) === JSON.stringify({ kind: "temseep", method: "nn", top: 50, bot: 150, thr: 8 }) && JSON.stringify(seepSettingFrom(JSON.stringify({ band: "9-9", thr: -1 }))) === JSON.stringify({ band: "0-100", thr: 0 }));

// ---- what an interpretation found, as notes on the view
const blank = { values: null, cells: "", have: 0, rows: [], said: "", finding: "", note: "" };
const way = notesOf({ ...blank, route: { pts: [[0, 0], [30, 40]], bottleneck: 10.04, at: [15, 20], length_ft: 951.2 } });
check("the conductive zones' way is a line named with its length, and its worst point a place named with its resistivity", way.lines.length === 1 && way.lines[0].name === "least-resistive way · 951 ft" && way.marks.length === 1 && way.marks[0].name === "its worst point · 10.0 Ω·m" && way.marks[0].x === 15, JSON.stringify(way.marks));
const prop = notesOf({ ...blank, targets: [{ x: 1, y: 2, depth_ft: 14, se_ft: 9.26 }, { x: 3, y: 4, depth_ft: 11, se_ft: 8.9 }] });
check("the base of waste's proposed borings are places, numbered, each with how unsure the map is there", prop.lines.length === 0 && prop.marks.map(m => m.name).join(" | ") === "proposed 1 · ±9.3 ft | proposed 2 · ±8.9 ft");
check("and an answer with neither has nothing to show", notesOf(blank).lines.length + notesOf(blank).marks.length === 0 && notesOf({ ...blank, route: null }).lines.length === 0);

// ---- a sounding made by hand: three layers, 20 / 5 / 200 ohm-m
const m = { n: 2, nl: 3, id: ["A", "B<1>"], x: [0, 10], y: [0, 0], z: [1300, 1310], top_ft: [0, 10, 30], bot_ft: [10, 30, 90], r: [20, 5, 200, 7, 7, 7], unit: "ohm-m" };
check("a sounding's model at a depth is its layer's: the layer whose bottom is below it", [0, 9.9, 10, 29, 30, 90].map(d => soundingAt(m, 0, d)).join() === "20,20,5,5,200,200" && soundingAt(m, 0, -1) === null && soundingAt(m, 0, 90.1) === null);
check("blended, as a slice is, it is part of each of the two layers whose middles the depth lies between, in the logarithm", soundingAt(m, 0, 3, true) === 20 && Math.abs(soundingAt(m, 0, 12.5, true) - 10) < 1e-9 && Math.abs(soundingAt(m, 0, 40, true) - 10 ** ((Math.log10(5) + Math.log10(200)) / 2)) < 1e-9 && soundingAt(m, 0, 80, true) === 200 && soundingAt(m, 0, 91, true) === null);
const svg = soundingChart(m, 0, 300, 190, 20);
const d = /<path d="([^"]+)"/.exec(svg)?.[1] ?? "";
const pts = [...d.matchAll(/[ML]([\d.]+) ([\d.]+)/g)].map(p => [Number(p[1]), Number(p[2])]);
check("its chart is a step a layer: down each layer at its resistivity, across at each boundary", pts.length === 6 && pts[0][0] === pts[1][0] && pts[2][0] === pts[3][0] && pts[4][0] === pts[5][0] && pts[1][1] === pts[2][1] && pts[3][1] === pts[4][1] && pts[2][0] < pts[0][0] && pts[4][0] > pts[0][0] && pts[0][1] < pts[5][1], d);
check("on a logarithm of whole powers of ten round what it reads (1 to 1,000 here), with the slice's depth ruled across", />1<\/text>/.test(svg) && />1000<\/text>/.test(svg) && !/>10000<\/text>/.test(svg) && /<line class="at"/.test(svg));
check("a mark outside the model is not drawn, nor is none", !/class="at"/.test(soundingChart(m, 0, 300, 190, 120)) && !/class="at"/.test(soundingChart(m, 0, 300, 190, null)) && !/class="at"/.test(soundingChart(m, 0, 300, 190, -2)));
check("a sounding of one resistivity still has an axis, and its name is escaped", soundingChart(m, 1, 300, 190, null).includes("B&lt;1&gt;") && />1<\/text>/.test(soundingChart(m, 1, 300, 190, null)) && />10<\/text>/.test(soundingChart(m, 1, 300, 190, null)));
check("and a sounding that is not there is nothing", soundingChart(m, 5, 300, 190, null) === "");

// ---- a probe's chart: the model down a point over what the nearest sounding measured
const probe = { x: 0, y: 0, ground_ft: 1300, depth_ft: 20, value: 6, layer: 1, profile: { top_ft: m.top_ft, bot_ft: m.bot_ft, model: [18, 6, 150], sounding: [20, 5, 200] }, near: { id: "A", feature: 0, dist_ft: 12.4, value: 5 }, boring: null, rows: [], note: "" };
const pc = probeChart(probe, 300, 190);
check("a probe's chart is two lines of steps, the measured one under the interpolated, with the slice ruled across", (pc.match(/<path /g) ?? []).length === 2 && pc.indexOf("what was measured") < pc.indexOf("interpolated") && /<line class="at"/.test(pc) && pc.includes("A, 12 ft away"));
check("and with a line that is not a layer a value it is nothing", probeChart({ ...probe, profile: { ...probe.profile, model: [1, 2] } }, 300, 190) === "");

// ---- the repository's own soundings
const src = path.resolve(HERE, "../../../data/tem2026.json");
if (fs.existsSync(src)) {
  const t = JSON.parse(fs.readFileSync(src, "utf8"));
  let made = 0, finite = true;
  for (let k = 0; k < t.n; k++) {
    const s = soundingChart(t, k, 300, 190, 30);
    if (s.includes("<path ") && (s.match(/[ML][\d.]+ [\d.]+/g) ?? []).length === t.nl * 2) made++;
    if (/NaN|Infinity/.test(s)) finite = false;
  }
  check("every sounding of the survey makes a chart of its own layers, with no number that is not one", made === t.n && finite, `${made} of ${t.n}`);
  check("a sounding at 30 ft reads its seventh layer", soundingAt(t, 500, 30) === t.r[500 * t.nl + 6], `${soundingAt(t, 500, 30)} ohm-m at ${t.id[500]}`);
} else console.log("(no data/tem2026.json here: the survey's own soundings are not read)");

process.exit(bad ? 1 : 0);
