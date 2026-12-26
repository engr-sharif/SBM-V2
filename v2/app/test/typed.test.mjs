// A point typed in, read in node: node test/typed.test.mjs
//
// The forms are the current app's (js/draw.js parseTyped, js/proj.js parseCoord),
// and so is the angle: degrees counter-clockwise from east.
import { parseTyped, heading, tooFar, place, FAR_FT } from "../src/typed.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const near = (a, b, tol = 1e-9) => Math.abs(a - b) <= tol;
const pt = (r, x, y, how, tol = 1e-9) => r.ok && r.how === how && near(r.x, x, tol) && near(r.y, y, tol);
const show = r => (r.ok ? `${r.how} ${r.x}, ${r.y}` : `refused: ${r.why}`);

const E = 6371500, N = 2128900;
const from = [E, N];
// the site's own affine, near enough: a longitude and latitude to feet (what the engine's to_plane does)
const toPlane = (lon, lat) => [E + (lon + 122.6627) * 284000, N + (lat - 39.0057) * 364000];
const ctx = { from, dir: [Math.SQRT1_2, Math.SQRT1_2], toPlane };

// ---- an easting and a northing
for (const [text, x, y] of [
  ["6371500,2128900", E, N],
  ["6371500, 2128900", E, N],
  ["  6371500   2128900  ", E, N],
  ["6,371,500, 2,128,900", E, N],
  ["6,371,500,2,128,900", E, N],
  ["6,371,500.25 2,128,900.5", E + 0.25, N + 0.5],
  ["6 371 500, 2 128 900", E, N],
  ["6371500.125,2128900.875", E + 0.125, N + 0.875],
  ["E 6,371,500.00  N 2,128,900.00", E, N],
  ["6371500E 2128900N", E, N],
  ["N 2128900, E 6371500", E, N],
]) { const r = parseTyped(text, {}); check(pt(r, x, y, "absolute"), `"${text}" is the easting and northing, with no last point needed`, show(r)); }

// ---- a latitude and a longitude, either way round, through the site's affine
const ll = toPlane(-122.6627, 39.0057), ll2 = toPlane(-122.66, 39.01);
check(pt(parseTyped("39.0057, -122.6627", ctx), ll[0], ll[1], "lonlat"), "a latitude then a longitude is placed through to_plane", show(parseTyped("39.0057, -122.6627", ctx)));
check(pt(parseTyped("-122.66 39.01", ctx), ll2[0], ll2[1], "lonlat"), "a longitude then a latitude is the same place: the one beyond 90 is the longitude", show(parseTyped("-122.66 39.01", ctx)));
check(!parseTyped("39.0057, -122.6627", { toPlane: () => [] }).ok && !parseTyped("39.0057, -122.6627", {}).ok, "where the site does not say how, a latitude and longitude is refused", parseTyped("39.0057, -122.6627", {}).why);
check(pt(parseTyped("39.0, 45.0", ctx), 39, 45, "absolute"), "two numbers neither of which can only be a longitude are feet, as the current app reads them");

// ---- east and north of the last point
check(pt(parseTyped("@150,75", ctx), E + 150, N + 75, "relative"), "@150,75 is 150 ft east and 75 ft north of the last point");
check(pt(parseTyped("@ -20.5 , 3", ctx), E - 20.5, N + 3, "relative") && pt(parseTyped("@10 -4", ctx), E + 10, N - 4, "relative"), "spaces about the numbers, and a space for the comma, are let be");

// ---- a distance and an angle: counter-clockwise from east
const p45 = parseTyped("@150<45", ctx);
check(pt(p45, E + 150 * Math.cos(Math.PI / 4), N + 150 * Math.sin(Math.PI / 4), "polar") && near(Math.hypot(p45.x - E, p45.y - N), 150, 1e-8) && near(Math.atan2(p45.y - N, p45.x - E) * 180 / Math.PI, 45, 1e-8), "@150<45 is 150 ft at 45 degrees counter-clockwise from east: north-east", show(p45));
const p90 = parseTyped("@150<90", ctx), p180 = parseTyped("@80<180", ctx), p270 = parseTyped("@80<-90", ctx), p0 = parseTyped("@80<0", ctx);
check(p90.ok && p90.x === E && p90.y === N + 150 && p180.ok && p180.x === E - 80 && p180.y === N && p270.ok && p270.x === E && p270.y === N - 80 && p0.ok && p0.x === E + 80 && p0.y === N, "square is exact: @150<90 is due north to the last bit, and so west, south and east", `${show(p90)}; ${show(p180)}; ${show(p270)}`);
check(pt(parseTyped("150<45", ctx), p45.x, p45.y, "polar") && pt(parseTyped("@ 150 < 45°", ctx), p45.x, p45.y, "polar"), "the @ may be left off, and spaces and a degree sign let be");
check(pt(parseTyped("@1,500<30", ctx), E + 1500 * Math.cos(Math.PI / 6), N + 1500 * Math.sin(Math.PI / 6), "polar", 1e-8), "a distance before < may have its thousands parted: @1,500<30 is 1,500 ft", show(parseTyped("@1,500<30", ctx)));
check(JSON.stringify(heading(450)) === "[0,1]" && JSON.stringify(heading(-180)) === "[-1,0]" && near(heading(30)[0], Math.sqrt(3) / 2, 1e-15), "an angle goes round: 450 is north, -180 west");

// ---- a bare number: that far along the line to the pointer
const along = parseTyped("150", ctx), back = parseTyped("-20", ctx);
check(pt(along, E + 150 * Math.SQRT1_2, N + 150 * Math.SQRT1_2, "distance") && pt(back, E - 20 * Math.SQRT1_2, N - 20 * Math.SQRT1_2, "distance") && pt(parseTyped(".5", { from, dir: [0, 1] }), E, N + 0.5, "distance"), "a bare number is that far along the line from the last point to the pointer (a negative one, back from it)", show(along));
check(/Point the way first/.test(parseTyped("150", { from }).why ?? "") && /no last point/.test(parseTyped("150", { dir: [1, 0] }).why ?? ""), "with nowhere pointed, or no last point, a bare number is refused in words", parseTyped("150", { from }).why);

// ---- a relative form with no last point is refused, and says what to type instead
for (const text of ["@150,75", "@150<45", "150<45", "12.5"]) { const r = parseTyped(text, { dir: [1, 0] }); check(!r.ok && /no last point/.test(r.why), `"${text}" with no last point is refused in words`, show(r)); }

// ---- what is not a point
for (const text of ["", "   ", "@", "@150", "@150<", "150<", "<45", "abc", "1,2,3", "6371500;2128900x", "@150<45<10", "1..5", "--5", "SB-9 SB-10", "9 sb10 SB-11", "@1,500,000"]) { const r = parseTyped(text, ctx); check(!r.ok && r.why.length > 0, `"${text}" is not a point, and the refusal says so`, show(r)); }
check(/after @/.test(parseTyped("@150", ctx).why) && /Nothing typed/.test(parseTyped(" ", ctx).why) && /easting and northing/.test(parseTyped("abc", ctx).why), "each refusal says how a point is typed");

// ---- "1,500" alone is two numbers, as the current app reads it; a place nowhere near the site is said to be so
check(pt(parseTyped("1,500", ctx), 1, 500, "absolute"), "\"1,500\" alone is an easting and a northing (the current app's reading), not fifteen hundred feet");
const far = tooFar({ x: 150, y: 75 }, [E, N], "150, 75");
check(/miles from here: for a point from the last one, type @150,75\.$/.test(far) && far.startsWith('"150, 75" is ') && tooFar({ x: 5, y: 5 }, [E, N]).startsWith(place(5, 5)) && tooFar({ x: E + 1000, y: N - 1000 }, [E, N]) === "" && tooFar({ x: E + FAR_FT + 1, y: N }, [E, N]).endsWith("not a place on this site.") && tooFar({ x: E + FAR_FT, y: N }, [E, N]) === "", "a point thirty miles and more from the view is refused, and two small numbers are shown the form that was meant", far);
check(place(E, N + 0.125) === "E 6,371,500.00  N 2,128,900.13" || place(E, N + 0.125) === "E 6,371,500.00  N 2,128,900.12", "a place is said back as the point tool writes one", place(E, N + 0.125));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
