// A table as a layer, any layer as a file, contours at any interval — the page's own arithmetic, in node:
// node test/dataset.test.mjs
import { previewLine, isOwn, SHAPES } from "../src/dataset.ts";
import { fileStem, fileName } from "../src/layerout.ts";
import { viewBox, intervalOf } from "../src/contours.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

// ---- what the dialog says of a table
const fine = previewLine({ header: [], rows: [], points: 34, skipped: 0, crs: "sp", in_site: 34, duplicates: [] });
check(!fine.bad && fine.text === "34 points read as State Plane feet", "a table every row of which has a place on the site: how many, and how they were read", fine.text);
const mixed = previewLine({ header: [], rows: [], points: 12, skipped: 1, crs: "ll", in_site: 10, duplicates: ["MW-1", "MW-2"] });
check(!mixed.bad && mixed.text === "12 points read as latitude and longitude · 1 row without coordinates left out · 10 of 12 on the site · 2 ids repeated (MW-1, …)", "what was left out, what is off the site and the ids repeated are each said", mixed.text);
const bad = previewLine({ header: [], rows: [], why: "None of its 3 points is on the site." });
check(bad.bad && bad.text === "None of its 3 points is on the site.", "a refusal is the engine's own words, and marked as one");
check(isOwn("mywork/own12") && !isOwn("mywork/features") && !isOwn("framework/dus"), "a layer of one's own is told by its id");
check(SHAPES.length === 8 && SHAPES.every(([v, t]) => v && t), "the eight symbols the engine draws, each named");

// ---- a layer's file names (the engine's own `file_stem`)
check(fileStem("Monitoring wells (88)") === "monitoring_wells_88" && fileStem("Hg (mg/kg) · pits") === "hg_mg_kg_pits" && fileStem("···") === "layer", "a layer's file is named for its label in plain characters");
check(fileName("Decision units", "dxf") === "decision_units_stateplane.dxf" && fileName("Decision units", "geojson") === "decision_units_wgs84.geojson" && fileName("Decision units", "geojson-6418") === "decision_units_stateplane_6418.geojson", "each kind of file says what it is in its name");

// ---- contours: the view's ground, and the interval typed
const hits = [[6371000, 2129000, 1340], [6371500, 2129000, 1341], [6371000, 2129400, 1339], [6371500, 2129400, 1338], null, [6371200, 2129100]];
const b = viewBox(hits);
check(!!b && b.join() === "6371000,2129000,6371500,2129400", "the view's box is the ground under the points of the canvas that land on some", JSON.stringify(b));
check(viewBox([null, null, [1, 2], [3, 4], null]) === null, "too little ground under the view: no box");
check(intervalOf("10") === 10 && intervalOf(" 2.5 ft") === 2.5 && intervalOf("0.25") === 0.25 && intervalOf("500'") === 500, "an interval is read in feet, with or without its unit");
check(intervalOf("0.1") === null && intervalOf("501") === null && intervalOf("ten") === null && intervalOf("") === null, "an interval under a quarter foot, over 500 ft or not a number is refused");

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
