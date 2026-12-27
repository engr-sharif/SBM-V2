// The layers panel's working rules, in node: sets of layers and the way back, the order of a heading's rows, what a
// legend says, the trees' line. node test/presets.test.mjs
import { SETS, bySet, byOwn, alone, usual, step, stands, back, nowIs, unusual, readOwn, readSteps, moves, plain } from "../src/presets.ts";
import { heading, ordered, moved, readOrders } from "../src/roworder.ts";
import { says, shownClasses } from "../src/legendcard.ts";
import { readLeast, rowSaid, formsSaid, total } from "../src/treeinv.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

// a small site: two groups of the project's, and the user's own
const site = () => [
  ["base/place_names", 1], ["base/trees", 1], ["base/buildings", 1], ["base/fences", 1], ["base/poles", 1],
  ["framework/dus", 1], ["framework/piles", 1], ["framework/storm_cad", 0], ["framework/accum_streams", 0],
  ["design/gis_exc", 0], ["design/gis_lots", 0], ["design/gis_water", 0, 0.7],
  ["invest/samples", 0], ["invest/soil_borings_2025_geotech_44", 0], ["invest/survey_survey_pipe", 0],
  ["mywork/features", 1], ["mywork/own_7", 1],
].map(([id, on, o = 1]) => ({ id, group: id.split("/")[0], label: `${id.split("/")[1]} (12)`, on: !!on, opacity: o, usual: [on, o] }));
const put = (rows, m) => rows.map(l => { const x = m.find(y => y.id === l.id); return x ? { ...l, on: x.on, opacity: x.opacity } : l; });
const on = rows => rows.filter(l => l.on).map(l => l.id).join();
const has = name => SETS.find(s => s.name === name).has;

const start = site();
const water = put(start, bySet(start, has("Water")));
check(on(water) === "base/place_names,framework/storm_cad,framework/accum_streams,design/gis_water,invest/survey_survey_pipe,mywork/features,mywork/own_7", "a set has exactly its rule's layers on, and leaves what the user has made as it was", on(water));
const off = start.map(l => (l.group === "mywork" ? { ...l, on: false } : l));
check(SETS.every(s => put(off, bySet(off, s.has)).filter(l => l.group === "mywork").every(l => !l.on)) && SETS.every(s => put(start, bySet(start, s.has)).filter(l => l.group === "mywork").every(l => l.on)), "no set touches My work, on or off");
check(new Set(SETS.map(s => s.name)).size === SETS.length && on(put(start, bySet(start, has("Just the photograph")))) === "mywork/features,mywork/own_7", "the photograph alone is nothing over the ground");
check(nowIs(water, []) === "Water" && nowIs(start, []) === null && nowIs(water, [{ name: "Mine", on: Object.fromEntries(water.filter(l => l.on && l.group !== "mywork").map(l => [l.id, 1])) }]) === "Mine", "what is on is recognised as a set, one's own first");

// back: exactly what was changed, and only while the switches stand as it left them
const s1 = step("Water", start, bySet(start, has("Water")));
check(stands(s1, water) && !stands(s1, start) && on(put(water, back(s1, water))) === on(start), "Back puts the switches exactly as they were");
const byHand = put(water, [{ id: "invest/samples", on: true, opacity: 1 }]);
check(!stands(s1, byHand), "a switch moved by hand since, and there is no way back to offer");
check(stands(s1, [...water, { id: "mywork/own_9", group: "mywork", label: "new", on: true, opacity: 1, usual: [1, 1] }]) && stands(s1, water.filter(l => l.id !== "mywork/own_7")), "a layer that has come since, or gone, does not take the way back with it");
const only = alone(water, "framework/storm_cad", false), s2 = step("Only storm", water, only), just = put(water, only);
check(on(just) === "base/place_names,framework/storm_cad,design/gis_water,invest/survey_survey_pipe,mywork/features,mywork/own_7", "one layer alone puts the rest of its group off, and nothing else", on(just));
const undone = put(just, back(s2, just));
check(on(undone) === on(water) && stands(s1, undone) && on(put(undone, back(s1, undone))) === on(start), "steps are taken back one at a time, the last first");
check(on(put(water, alone(water, "framework/storm_cad", true))) === "framework/storm_cad,mywork/features,mywork/own_7", "alone of everything: the project's other layers off, what the user has made left");
check(on(put(start, alone(start, "mywork/own_7", false))).endsWith("framework/piles,mywork/own_7") && alone(just, "framework/storm_cad", false).length === 0 && alone(start, "no/such", true).length === 0, "one of the user's own alone in My work; a layer already alone, or not there, moves nothing");
const lit = put(start, alone(start, "invest/samples", false));
check(on(lit).includes("invest/samples"), "a layer that was off is put on to be shown alone");

// how strongly: a set of one's own is as it was kept, and Back gives a strength back only where it was changed
const mine = { name: "Mine", on: { "design/gis_water": 0.4, "framework/dus": 1, "gone/layer": 1 } };
const m = byOwn(start, mine), as = put(start, m);
check(as.find(l => l.id === "design/gis_water").opacity === 0.4 && on(as) === "framework/dus,design/gis_water,mywork/features,mywork/own_7", "one's own set comes back as strongly as it was kept; a layer no longer here is passed over", on(as));
const again = put(as, back(step("Mine", start, m), as));
check(JSON.stringify(again) === JSON.stringify(start), "and Back gives the strengths back with the switches");
const faded = put(water, [{ id: "base/place_names", on: true, opacity: 0.5 }]);
check(put(faded, back(s1, faded)).find(l => l.id === "base/place_names").opacity === 0.5, "a strength set by hand meanwhile is kept through Back");

// the usual
check(unusual(start) === "" && unusual(water) === "4 layers on beyond the usual, 6 of the usual off", "the line says how what is shown differs from the usual, and nothing when it does not", unusual(water));
check(unusual(put(start, [{ id: "framework/dus", on: false, opacity: 1 }])) === "1 of the usual layers off" && unusual(put(start, [{ id: "framework/dus", on: true, opacity: 0.3 }])) === "1 layer at another strength" && unusual(start.map(l => (l.id === "mywork/own_7" ? { ...l, on: false } : l))) === "", "one off, one faint; what the user has made is not counted");
const u = put(faded, usual(faded));
check(unusual(u) === "" && moves(start, () => null).length === 0, "back to the usual is the usual, strengths and all");

check(readOwn("nope").length === 0 && readOwn('[{"name":"A","on":{"x":0.5,"y":0,"z":7}},{"on":{}},3]').map(s => JSON.stringify(s)).join() === '{"name":"A","on":{"x":0.5,"z":1}}' && readSteps('{"a":1}').length === 0 && readSteps(JSON.stringify([s1, { name: "x" }])).length === 1, "what is kept is read back, and what cannot be read is none");
check(plain("Monitoring wells (95)") === "Monitoring wells" && plain("Block symbols (survey points, furniture) (15,045)") === "Block symbols (survey points, furniture)" && plain("C-110 · Lot 31 (90 %)") === "C-110 · Lot 31 (90 %)", "a name is said without its count, and with everything else in it");

// the order of a heading's rows
const ship = ["a", "b", "c", "d"];
check(ordered(ship, undefined).join("") === "abcd" && ordered(ship, ["c", "a", "b", "d"]).join("") === "cabd", "rows are listed as shipped until they are ordered");
check(ordered(["a", "b", "x", "c", "d"], ["c", "b", "gone", "a", "d", "c"]).join("") === "cbxad" && ordered(["n", "a", "b"], ["b", "a"]).join("") === "nba", "a layer that has come since stands beside the one it follows as shipped; one that has gone is passed over");
check(moved(ship, "d", "b").join("") === "adbc" && moved(ship, "a", null).join("") === "bcda" && moved(ship, "a", "a").join("") === "abcd" && moved(ship, "z", "a").join("") === "abcd", "a row is stood before another, or last");
check(heading({ id: "invest/water_table", label: "x" }) === "levels/table" && heading({ id: "invest/tem_slice", label: "x" }) !== heading({ id: "invest/water_table", label: "x" }) && JSON.stringify(readOrders('{"h":["a","b"],"i":["a"],"j":3}')) === '{"h":["a","b"]}' && JSON.stringify(readOrders("[")) === "{}", "orders are kept a heading at a time");

// the legend: what a layer that is on has to say
const L = o => ({ id: "x/y", label: "Y", on: true, opacity: 1, classes: [{ name: "", stroke: { color: "#fff", width: 1 } }], away: [], tints: [], picture: null, trees: null, solids: null, worked: null, values: null, ...o });
check(says(L({})) === "classes" && says(L({ on: false })) === null && says(L({ opacity: 0 })) === null, "a layer that is drawn says its classes");
check(says(L({ picture: true })) === null && says(L({ trees: 5 })) === null && says(L({ solids: 5 })) === null && says(L({ id: "mywork/features" })) === null && says(L({ classes: [{ name: "Water", naming: { style: "water" } }] })) === null, "a sheet, the trees, the roofs, the names and what was made say nothing there");
check(says(L({ values: { arrived: false, names: [] } })) === null && says(L({ values: { arrived: true, names: [] } })) === "scale" && says(L({ values: { arrived: true, names: ["Grass", "Paved"] } })) === "classes" && says(L({ worked: "tem" })) === null && says(L({ worked: "tem", values: { arrived: true, names: [] } })) === "scale", "a layer of values says its scale once it has it, one of kinds its kinds");
const two = L({ classes: [{ name: "a", fill: "#fff" }, { name: "b", fill: "#000" }], away: [0] });
check(shownClasses(two).join() === "1" && says(L({ ...two, away: [0, 1] })) === null, "a class put away is not in it; with all of them away the layer is not");

// the trees' line
const S = { least: 40, trees: 24310, tallest: 121.4, shown: [1200, 640, 0] };
check(rowSaid(S) === "≥ 40 ft · 1,840" && rowSaid({ ...S, least: 0 }) === "24,310" && total(S) === 1840 && formsSaid(S) === "1,200 broadleaf · 640 conifer · 0 brush", "the Trees row says the least height while there is one", rowSaid(S));
check([null, "", "x", "-4", "0", "4000"].every(v => readLeast(v) === 0) && readLeast("40") === 40, "a least height that is not one is none");

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);
