// The list of what has been made, as a tree — its rows, its ranges and its words — in node: node test/made.test.mjs
import { rowsOf, valueOf, between, nextFolder, idsOf, keptWords, byName, glyph, PALETTE } from "../src/made.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const m = (id, name, more = {}) => ({ id, kind: "area", name, text: "", rows: [], at: [0, 0], colour: null, hidden: false, locked: false, folder: null, class: 1, ...more });
const made = [
  m(1, "Distance 1", { kind: "distance", class: 0, text: "228.0 ft" }),
  m(2, "Pit A", { folder: "Lot 10", hidden: true }),
  m(3, "MW-1", { kind: "point", class: 2, folder: "Lot 2", text: "MW-1 · 1,380.7 ft" }),
  m(4, "Pit B", { folder: "Lot 10", hidden: true, locked: true }),
  m(5, "Fence 1", { kind: "fence", class: 4, text: "Fence 1 · 550.4 ft", folder: "lot 2" }),
];

// the rows: folders by name as a person sorts them, each with what is in it in the store's order; then the loose ones
const rows = rowsOf(made, new Set());
const keys = rows.map(r => r.key);
check(keys.join() === "f:Lot 2,m:3,f:lot 2,m:5,f:Lot 10,m:2,m:4,m:1", "folders come first, by name with numbers as numbers, each followed by what is in it; the loose features after", keys.join());
check(rows[1].i === 2 && rows[1].inside && rows.at(-1).i === 0 && !rows.at(-1).inside, "a feature's row keeps its place in the store: its feature number on the view");
const lot10 = rows.find(r => r.key === "f:Lot 10");
check(lot10.ids.join() === "2,4" && lot10.hidden && !lot10.locked && lot10.open, "a folder is hidden when everything in it is, and locked when everything in it is", JSON.stringify(lot10));
// a shut folder keeps its row and shows nothing under it; an empty one made on the page is listed with nothing in it
const shut = rowsOf(made, new Set(["Lot 10"]), ["Borrow study"]).map(r => r.key);
check(shut.join() === "f:Borrow study,f:Lot 2,m:3,f:lot 2,m:5,f:Lot 10,m:1", "a shut folder shows nothing under it, and a folder nothing is in yet is listed", shut.join());
const none = rowsOf(made, new Set(), ["Borrow study"]).find(r => r.key === "f:Borrow study");
check(none.ids.length === 0 && !none.hidden && !none.locked, "an empty folder is neither hidden nor locked");
check(["Lot 10", "lot 2", "Lot 2", "Borrow"].sort(byName).join() === "Borrow,Lot 2,lot 2,Lot 10", "names sort without regard to case, a number as a number, and the same way every time");

// what a row says a feature measures: what is written beside it on the view, less its own name
check(valueOf(made[0]) === "228.0 ft" && valueOf(made[4]) === "550.4 ft" && valueOf(made[2]) === "1,380.7 ft" && valueOf({ name: "Check this toe", text: "Check this toe", kind: "text" }) === "" && valueOf({ name: "Photo 1", text: "Photo 1", kind: "photo" }) === "", "a row's value is the feature's measure, without its name said twice; a point's its ground; words and a photograph say none");

// a range runs from one row to another, both ways, and through folders
check(between(keys, "m:3", "m:2").join() === "m:3,f:lot 2,m:5,f:Lot 10,m:2" && between(keys, "m:2", "m:3").join() === "m:3,f:lot 2,m:5,f:Lot 10,m:2" && between(keys, "gone", "m:1").join() === "m:1" && between(keys, "m:1", "gone").length === 0, "a Shift-click's range is every row between the two, whichever is first; from a row that has gone it is the row clicked");
check(idsOf(rows, ["f:Lot 10", "m:1", "m:2"]).sort().join() === "1,2,4" && idsOf(rows, ["f:Lot 2"]).join() === "3" && idsOf(rows, []).length === 0, "a folder's row stands for everything in it, and a feature is counted once");

check(nextFolder([]) === "Folder 1" && nextFolder(["Folder 1", "Borrow study", "Folder 7", "Folder x"]) === "Folder 8", "a new folder is numbered after the highest there is");
check(keptWords(made[3]) === "area · locked · hidden · in Lot 10" && keptWords(made[0]) === "distance", "a card's head says how its feature is kept, and nothing when it is kept plainly", keptWords(made[3]));

// the palette: eight, each #RRGGBB in capitals as the store keeps a colour, none twice; and every kind has a picture
check(PALETTE.length === 8 && PALETTE.every(([hex, name]) => /^#[0-9A-F]{6}$/.test(hex) && name) && new Set(PALETTE.map(p => p[0])).size === 8, "eight colours to choose from, written as the store keeps a colour");
const pics = Array.from({ length: 9 }, (_, k) => glyph(k, "#FF5A4F"));
check(pics.every(p => p.startsWith("<svg") && p.includes("#FF5A4F")) && new Set(pics).size === 9 && glyph(42, "#fff").includes("<circle"), "each of the nine kinds has a picture of its own in the feature's colour, and a kind not known is a dot");

if (fails) { console.error(`${fails} failed`); process.exit(1); }
