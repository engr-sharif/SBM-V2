// A coordinate typed where a place is looked for, in node: node test/goto.test.mjs
import fs from "node:fs";
import { parseCoord, resolve, said } from "../src/goto.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
/** Every text of a list reads as it should: the ones that do not are named. */
const each = (list, f, name) => { const bad = list.filter(t => !f(t)); check(bad.length === 0, name, bad.map(t => `"${t}" → ${JSON.stringify(parseCoord(t))}`).join(" | ")); };
const plane = (t, x, y) => { const p = parseCoord(t); return !!p && p.kind === "plane" && p.x === x && p.y === y; };
const ll = (t, lon, lat) => { const p = parseCoord(t); return !!p && p.kind === "lonlat" && Math.abs(p.lon - lon) < 1e-12 && Math.abs(p.lat - lat) < 1e-12; };

// ---- State Plane feet
each(["6371500, 2129300", "6371500,2129300", "6371500 2129300", " 6371500 ;2129300 ", "6371500\t2129300", "6371500 , 2129300"], t => plane(t, 6371500, 2129300), "an easting and a northing are read whatever stands between them: a comma, a space, a semicolon");
each(["2129300, 6371500", "N 2129300 E 6371500", "2129300 N 6371500 E", "northing 2129300 easting 6371500", "Y=2129300 X=6371500"], t => plane(t, 6371500, 2129300), "the northing first is the same place: the easting is the one over six million, or the one a letter says");
each(["6,371,500 2,129,300", "6,371,500, 2,129,300", "6,371,500,2,129,300", "E 6,371,500 ft, N 2,129,300 ft", "6371500ft 2129300ft", "E6371500 N2129300", "6371500 usft, 2129300 usft"], t => plane(t, 6371500, 2129300), "thousands written with commas, the units and the letters E and N are read through");
check(plane("6371500.25, 2129300.5", 6371500.25, 2129300.5), "parts of a foot are kept");

// ---- latitude and longitude
each(["39.0057, -122.6627", "39.0057 -122.6627", "39.0057;-122.6627", "-122.6627, 39.0057", "39.0057°, −122.6627°", "lat 39.0057 lon -122.6627", "39.0057 N 122.6627 W", "39.0057N, 122.6627W", "N 39.0057 W 122.6627", "W 122.6627 N 39.0057", "long -122.6627, lat 39.0057"], t => ll(t, -122.6627, 39.0057), "a latitude and a longitude are read in either order, with a minus or a letter for west, with or without the degree sign");
check(ll("39.0057, 122.6627", 122.6627, 39.0057) && ll("39.0057 S 122.6627 E", 122.6627, -39.0057), "a longitude is not made west unless it says so (the site decides that, below)");

// ---- what is not a coordinate
each(["", " ", "mw-05", "SB-9 10", "sb-9", "lot 25 106", "6371500", "6371500 2129300 100", "39.0057", "12 34", "45 60", "c-106", "1e7 2e6", "6371500 abc", "E 6371500 E 2129300", "N 39 N 122", "200 300", "39.0057 N 122.6627 W extra", "-6371500 2129300 W", "100,200", "91 95", "E N", "6371500 N 2129300 N"], t => parseCoord(t) === null, "a name, one number, three numbers, two numbers that are neither feet nor degrees, or two letters that say the same: not a coordinate");
check(parseCoord("6371500 w 2129300") === null && parseCoord("S 6371500 2129300") === null, "feet have no west or south");

// ---- as feet on the site: through the site's own affine (the current app's data/affine.json, turned round)
const A = JSON.parse(fs.readFileSync(new URL("../../../data/affine.json", import.meta.url), "utf8"));
const toPlane = (lon, lat) => { const [a, b, c] = A.lon, [d, e, f] = A.lat; const det = a * e - b * d; return [((lon - c) * e - b * (lat - f)) / det, (a * (lat - f) - (lon - c) * d) / det]; };
const BOX = [6366700, 2123600, 6376400, 2132500];
const on = resolve(parseCoord("39.0057, -122.6627"), toPlane, BOX);
const back = on && [A.lon[0] * on.x + A.lon[1] * on.y + A.lon[2], A.lat[0] * on.x + A.lat[1] * on.y + A.lat[2]];
check(!!on && on.inside && Math.abs(back[0] + 122.6627) < 1e-9 && Math.abs(back[1] - 39.0057) < 1e-9, "a latitude and longitude on the site come out as feet on the site: the affine takes them back to what was typed", on && said(on.x, on.y));
const west = resolve(parseCoord("39.0057, 122.6627"), toPlane, BOX);
check(!!west && west.inside && west.place.kind === "lonlat" && west.place.lon === -122.6627 && Math.abs(west.x - on.x) < 1e-6, "a longitude typed without its minus is taken as west when only that puts it on the site");
const far = resolve(parseCoord("25, 106"), toPlane, BOX);
check(!!far && !far.inside && far.place.lon === 106, "and is left as typed when neither way is on the site: it is said to be outside, not moved");
const p = resolve(parseCoord("6371500, 2129300"), () => [], BOX), out = resolve(parseCoord("6471500, 2129300"), () => [], BOX);
check(!!p && p.inside && p.x === 6371500 && p.y === 2129300 && !!out && !out.inside, "feet inside the surveyed box are a place to go to; feet outside it are said to be outside");
check(resolve(parseCoord("39.0057, -122.6627"), () => [], BOX) === null, "with no affine a latitude and longitude cannot be placed, and that is said");
check(resolve(parseCoord("6471500, 2129300"), () => [], null)?.inside === true, "a pack that does not say where the surveyed ground ends holds nothing back");
check(said(6371500, 2129300) === "E 6,371,500 N 2,129,300" && said(6371500.26, 2129300.5) === "E 6,371,500.3 N 2,129,300.5", "a place is said as it is read on the status line", said(6371500.26, 2129300.5));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
