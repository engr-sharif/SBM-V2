// What is drawn and written of a pad and of cross-sections, in node: node test/earth.test.mjs
//
// The numbers are the worker's (held natively against the current app's); this
// holds what the page makes of them: a station's name, the lines put on the
// view, a station's drawing (its scale, its cut and fill, a gap where there is
// no ground), and the table. Prints PASS/FAIL lines; any FAIL exits 1.

import { staLabel, padNotes, stationNotes, commonRange, stationSvg, sectionsCsv, PLOT } from "../src/earth.ts";
import { parseXml, flat } from "./svgcheck.mjs";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

// ---- a station as a surveyor writes it (the current app's staLabel)
check(["0+00", "0+50", "1+00", "13+00", "14+00", "-0+25"].join() === [0, 50, 100, 1299.6, 1399.6, -25].map(staLabel).join(), "a station is hundreds, a plus, and feet: 1399.6 ft along is 14+00, not 13+100", [0, 50, 100, 1299.6, 1399.6, -25].map(staLabel).join(" "));

// ---- a pad on the view
const pad = {
  rows: [], note: "", z: 1382.71, cut_yd3: 2055.8, fill_yd3: 2341.6, net_yd3: -285.8, rim: { lo: 1370, hi: 1395, mean: 1382.71 }, balanced: false, cell: 1, disturbed_ft2: 60000,
  daylight: [[[0, 0], [300, 0], [300, 300], [0, 300]], [[10, 10], [12, 10], [12, 12]], [[5, 5]]],
  contours: [1379, 1380, 1381, 1385, 1382.5].map(level => ({ level, pts: [[0, level], [10, level]] })).concat([{ level: 1390, pts: [[0, 0]] }]),
};
const pn = padNotes(pad);
check(pn.lines.length === 7 && pn.lines[0].name === "daylight · pad at 1,382.7 ft" && pn.lines[1].name === "" && pn.marks.length === 0, "a pad's daylight line is named for the pad; a second loop is not named again; a line of one point is not drawn", pn.lines.map(l => l.name || "·").join(" | "));
check(pn.lines.slice(2).map(l => l.name).join() === ",1,380,,1,385,", "of the graded surface's contours every fifth foot is named with its level", pn.lines.slice(2).map(l => l.name || "·").join(" "));

check(padNotes(pad, 5, 2.5).lines[0].name === "daylight · pad at 1,382.7 ft, falling 2.5 %", "a pad that falls says so on its daylight line", padNotes(pad, 5, 2.5).lines[0].name);

// ---- sections: seven stations along a line running east, 21 offsets 10 ft apart
const N = 21, half = 100, step = 10;
const st = (sta, f, d) => ({ sta, x: 1000 + sta, y: 2000, nx: 0, ny: 1, ground: Array.from({ length: N }, (_, i) => f(i)), ...(d ? { design: Array.from({ length: N }, (_, i) => d(i)), cut_ft2: 120.04, fill_ft2: 0 } : {}) });
const S = {
  rows: [], note: "", offsets: N, off_step: step, half, total: 300, interval: 50, against: "Residential excavation bottom", cut_yd3: 50, fill_yd3: 0,
  stations: [
    st(0, i => 1400 + i * 0.5, i => 1399 + i * 0.5),
    st(50, i => (i >= 8 && i <= 10 ? null : 1410 - i), i => (i < 4 ? null : 1409 - i + (i > 15 ? 3 : 0))),
    st(100, () => null),
    st(150, i => 1400 + (i % 2) * 30),
  ],
};
const sn = stationNotes(S);
check(sn.lines.length === 4 && sn.lines[1].name === "0+50" && sn.lines[1].pts[0].join() === "1050,1900" && sn.lines[1].pts[1].join() === "1050,2100", "each station is drawn on the view as the line it was cut on, named with its station", JSON.stringify(sn.lines[1]));
const range = commonRange(S);
check(range === Math.ceil(30 * 1.15 + 1), "every drawing covers the height of the tallest station and a little air: one foot is the same in each", `${range} ft`);
check(commonRange({ ...S, stations: [st(0, () => 1400)] }) === 4 && commonRange({ ...S, stations: [st(0, () => null)] }) === 4, "flat ground, or none, still has a height to draw in");

const svg0 = stationSvg(S.stations[0], S, range);
const x0 = parseXml(svg0), els0 = flat(x0);
const one = (els, cls) => els.filter(e => e.attrs?.class === cls);
const nums = d => [...d.matchAll(/-?\d+(?:\.\d+)?/g)].map(Number);
const g0 = nums(one(els0, "ground")[0].attrs.d);
check(x0.attrs.width === String(PLOT.w) && x0.attrs["data-sta"] === "0" && g0.length === N * 2 && g0[0] === PLOT.left && g0.at(-2) === PLOT.w - PLOT.right, "a station's drawing is its ground from the left offset to the right, across the plot", `${g0[0]} to ${g0.at(-2)} px`);
// ten feet of rise across it: the ground's two ends differ by 10 ft at the common scale
const pxPerFt = (PLOT.h - PLOT.top - PLOT.bottom) / range;
check(Math.abs((g0[1] - g0.at(-1)) - 10 * pxPerFt) < 0.11, "ten feet of rise is ten feet at the drawing's scale", `${(g0[1] - g0.at(-1)).toFixed(1)} px for ${(10 * pxPerFt).toFixed(1)}`);
check(one(els0, "cut").length === 1 && one(els0, "fill").length === 0 && (one(els0, "cut")[0].attrs.d.match(/Z/g) ?? []).length === N - 1 && one(els0, "design").length === 1, "the cut between ground and design is shaded strip by strip, and there is no fill where the ground is above the design everywhere");
check(svg0.includes(">0+00<") && svg0.includes(">cut 120.0 sq ft<") && svg0.includes(">-100<") && svg0.includes(">100<"), "it is named with its station and its end area, with offsets along its foot");

const svg1 = stationSvg(S.stations[1], S, range), els1 = flat(parseXml(svg1));
const d1 = one(els1, "ground")[0].attrs.d;
check((d1.match(/M/g) ?? []).length === 2 && (one(els1, "design")[0].attrs.d.match(/M/g) ?? []).length === 1, "where there is no ground the line stops and starts again: nothing is drawn across the gap", `${(d1.match(/M/g) ?? []).length} runs`);
check(one(els1, "cut").length === 1 && one(els1, "fill").length === 1, "cut where the ground is above the design, fill where it is under, in the one drawing");
// a strip needs both lines at both of its ends: 20 strips, less those that touch a gap
const strips = (one(els1, "cut")[0].attrs.d.match(/Z/g) ?? []).length + (one(els1, "fill")[0].attrs.d.match(/Z/g) ?? []).length;
check(strips === 20 - 4 - 4, "no strip is shaded across a gap in either line", `${strips} strips`);
const svg2 = stationSvg(S.stations[2], S, range);
check(svg2.includes("no ground here") && !svg2.includes('class="ground"') && parseXml(svg2).attrs["data-sta"] === "100", "a station off the surveyed ground says so and draws nothing");
for (const [k, s] of [svg0, svg1, svg2, stationSvg(S.stations[3], S, range)].entries()) {
  const els = flat(parseXml(s));
  const bad = els.filter(e => e.attrs?.d && /NaN|undefined|Infinity/.test(e.attrs.d)).length + (/(NaN|undefined)/.test(s) ? 1 : 0);
  if (bad) check(false, `drawing ${k} is made of numbers`, s.slice(0, 200));
}
check(true, "every drawing parses and is made of numbers");

// ---- the table
const csv = sectionsCsv(S).split("\n");
check(csv[0] === "station,station_ft,offset_ft,easting_ft,northing_ft,ground_ft,design_ft" && csv.length === 1 + 4 * N + 1, "the table is a row an offset of a station, with the design where any station has one", `${csv.length - 2} rows`);
check(csv[1] === "0+00,0.00,-100.0,1000.00,1900.00,1400.00,1399.00" && csv[1 + N + 8] === "0+50,50.00,-20.0,1050.00,1980.00,,1401.00" && csv[1 + 2 * N] === "1+00,100.00,-100.0,1100.00,1900.00,,", "an offset is placed on the ground; a gap is an empty cell, not a zero", csv[1 + N + 8]);
check(sectionsCsv({ ...S, stations: [S.stations[3]] }).split("\n")[0] === "station,station_ft,offset_ft,easting_ft,northing_ft,ground_ft", "sections of bare ground have no design column");

// ---- against another survey of the ground: nothing is cut or filled, it stands above or below
const check2 = { ...S, words: ["above", "below"], stations: [{ ...S.stations[0], fill_ft2: 3.2 }] };
check(stationSvg(check2.stations[0], check2, range).includes(">above 120.0 · below 3.2 sq ft<"), "a station against another survey says how far the lidar is above and below it, not cut and fill");
check(sectionsCsv(check2).startsWith("station,station_ft,offset_ft,easting_ft,northing_ft,ground_ft,survey_ft\n"), "and its column is a survey's");

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
