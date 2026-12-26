// The TEM against the borings, and the kept probes, on the page: node test/temcal.test.mjs
//
// The calibration is the worker's (tested natively against the current app's
// own code). What the page decides is small and is checked here: the
// calibration's table and its CSV; a pin read back from a made feature's
// rows (and a point that is no pin refused), its name, the one feature a pin
// is opened into the work store as; and the pins compared — the chart's
// frame, a line a pin, and the CSV. Prints PASS/FAIL lines; any FAIL exits 1.

import { calCsv, calTable, compareChart, compareCsv, compareFrame, nextPinName, pinOf, pinSession, PIN_DEPTH, PIN_ELEV } from "../src/temcal.ts";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- the calibration's table and CSV
const cal = {
  holes: [
    { id: "SB-9", native_ft: 7.5, rock_ft: null, depth_ft: 45.4, sounding: "L12_0034", sounding_ft: 11.27, med: { waste: 16.62, native: 9.4471, bedrock: null }, n: { waste: 7, native: 37, bedrock: 0 } },
    { id: "SB-10", native_ft: 0, rock_ft: 5.5, depth_ft: 126.4, sounding: "L3,x", sounding_ft: 4.9, med: { waste: null, native: 8.1, bedrock: 123.456 }, n: { waste: 0, native: 5, bedrock: 120 } },
  ],
  classes: { waste: { samples: 7, holes: 1, median: 16.6, p25: 9.9, p75: 22.4 }, native: { samples: 42, holes: 2, median: 9.56, p25: 6.68, p75: 13.13 }, bedrock: { samples: 120, holes: 1, median: 17.17, p25: 11.03, p75: 29.36 } },
  threshold: { rho: 13.80384, dir: "above", acc: 0.70337 },
  said: "2 borings inside the survey: waste reads above 13.8 Ω·m, native below it — 70 % balanced accuracy",
  rows: [], note: "", model: { method: "krig", cell: 20, blank: 60, blend: true },
};
const csv = calCsv(cal);
const lines = csv.split("\n");
check("the CSV opens with what it is, interpreted and planning-level", lines[0].startsWith("# TEM2Go resistivity") && lines[0].includes("interpreted, planning-level"));
check("a boring a row, the current app's columns, four figures, an empty cell for a class not logged", lines[1] === "boring,native_contact_ft,bedrock_top_ft,depth_ft,nearest_sounding,sounding_ft,waste_ohm_m,native_ohm_m,bedrock_ohm_m" && lines[2] === "SB-9,7.5,,45.4,L12_0034,11.27,16.62,9.447,", lines[2]);
check("a cell with a comma in it is quoted", lines[3] === 'SB-10,0,5.5,126.4,"L3,x",4.9,,8.1,123.5', lines[3]);
check("then the classes pooled", csv.includes("\nclass,holes,samples_ft,median_ohm_m,p25_ohm_m,p75_ohm_m\nwaste,1,7,16.6,9.9,22.4\nnative,2,42,9.56,6.68,13.13\nbedrock,1,120,17.17,11.03,29.36\n"));
check("and the threshold, which way round waste is, and how well it tells them apart", csv.endsWith("\nwaste_vs_native_threshold_ohm_m,13.8\nwaste_is,above\nbalanced_accuracy,0.703\n"), JSON.stringify(csv.slice(-80)));
check("and what depth alone would score, where the worker says it", calCsv({ ...cal, by_depth: { ft: 14.5, dir: "above", acc: 0.7731 } }).endsWith("balanced_accuracy,0.703\ndepth_alone_threshold_ft,14.5\nwaste_is_by_depth,above\nbalanced_accuracy_by_depth,0.773\n"));
check("with no threshold, no threshold lines", !calCsv({ ...cal, threshold: null }).includes("waste_is"));
const t = calTable(cal);
check("the card's table: a row a boring, three figures, a dash for a class not logged", (t.match(/<tr data-id=/g) || []).length === 2 && t.includes(">16.6<") && t.includes(">9.45<") && t.includes(">123<") && t.includes("<td>—</td>") && t.includes(">11<") && t.includes("<caption>median Ω·m"));

// ---- a pin
const rows = [["Ground", "1,330.2 ft"], ["Easting", "6,371,000"], [PIN_DEPTH, "30"], [PIN_ELEV, "1300.25"]];
check("a pin is read back from its feature's rows: the depth it was read at, and the elevation", JSON.stringify(pinOf(rows)) === JSON.stringify({ depth: 30, elev: 1300.25 }));
check("a point that carries no depth is no pin; nor one whose depth is not a number or is above the ground", pinOf([["Ground", "1"]]) === null && pinOf([[PIN_DEPTH, "deep"]]) === null && pinOf([[PIN_DEPTH, ""]]) === null && pinOf([[PIN_DEPTH, "-4"]]) === null);
check("a pin with no elevation is still one", JSON.stringify(pinOf([[PIN_DEPTH, "12.5"]])) === JSON.stringify({ depth: 12.5, elev: null }));
check("pins are named one after the highest there is", nextPinName([]) === "TEM P1" && nextPinName(["Point 1", "TEM P2", "TEM P7", "TEM P3x"]) === "TEM P8");
const ses = JSON.parse(pinSession(6371000.5, 2128000.25, "TEM P1", 30.004, 1300.256));
check("a pin is opened into the work store as one point of the user's own, its depth and elevation two attributes", ses.length === 1 && ses[0].kind === "point" && ses[0].name === "TEM P1" && JSON.stringify(ses[0].pts) === "[[6371000.5,2128000.25]]" && JSON.stringify(ses[0].attrs) === JSON.stringify([[PIN_DEPTH, "30"], [PIN_ELEV, "1300.26"]]), JSON.stringify(ses));
check("and with no elevation, the depth alone", JSON.stringify(JSON.parse(pinSession(1, 2, "TEM P2", 4, null))[0].attrs) === JSON.stringify([[PIN_DEPTH, "4"]]));

// ---- the pins compared
const top = [0, 10, 30], bot = [10, 30, 90];
const pa = { name: "TEM P1", ink: "#E4796A", depth_ft: 12, value: 33.2, top_ft: top, bot_ft: bot, model: [11, 100, 900], x: 1, y: 2, ground_ft: 1310, near: { id: "B", dist_ft: 0 } };
const pb = { ...pa, name: "TEM P2", ink: "#7FD8C9", depth_ft: 60, value: 1000, model: [3.2, 40, 500] };
const f = compareFrame([pa, pb], 90, 300, 220);
check("the frame spans whole powers of ten round every pin's values", f.lo === 0 && f.hi === 3, `${f.lo} ${f.hi}`);
check("resistivity along a logarithm, depth down to the deepest layer's bottom", Math.abs(f.x(1) - f.L) < 1e-9 && Math.abs(f.x(1000) - (300 - f.R)) < 1e-9 && Math.abs(f.x(10) - (f.L + (300 - f.L - f.R) / 3)) < 1e-9 && f.y(0) === f.T && Math.abs(f.y(90) - (220 - f.B)) < 1e-9);
check("nothing to draw, no frame", compareFrame([{ model: [] }], 90, 300, 220) === null && compareFrame([pa], 0, 300, 220) === null);
const svg = compareChart([pa, pb], 300, 220);
check("the chart draws a line a pin, each in its colour and named", (svg.match(/<path class="pin"/g) || []).length === 2 && svg.includes('data-pin="TEM P1"') && svg.includes('stroke="#7FD8C9"') && svg.includes("<title>TEM P2</title>"));
check("each pin's depth ruled across in its colour", svg.includes("TEM P1: 12 ft") && svg.includes("TEM P2: 60 ft"));
check("a pin's line steps down each layer: three layers, six points", (/data-pin="TEM P1" d="([^"]*)"/.exec(svg)[1].match(/[ML]/g) || []).length === 6);
check("no pins, no chart", compareChart([], 300, 220) === "");
const cc = compareCsv([pa, pb]).split("\n");
check("the comparison's CSV: a column a model layer, a row a pin, its value at its depth", cc[1] === "probe,easting_ft,northing_ft,model_ground_ft,depth_ft,resistivity_at_depth,L1_0_10ft,L2_10_30ft,L3_30_90ft" && cc[2] === "TEM P1,1.00,2.00,1310.00,12.0,33.2,11,100,900" && cc[3] === "TEM P2,1.00,2.00,1310.00,60.0,1000,3.2,40,500", cc.slice(1, 4).join(" | "));

if (bad) { console.log(`${bad} FAILED`); process.exit(1); }
console.log("all passed");
