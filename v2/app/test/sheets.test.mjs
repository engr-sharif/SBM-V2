// A drawing sheet laid out flat, in node: node test/sheets.test.mjs
// The arithmetic between a pixel of the picture, a place on the ground and a
// place in the panel; and what is drawn back over the sheet.
import { toWorld, affineAt, feetPerPixel, northUp, fit, zoomAt, overlay } from "../src/sheets.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const near = (a, b, t = 1e-9) => Math.abs(a - b) <= t;

// a plan as it is draped: 2,000 by 1,000 pixels over 1,000 by 500 ft, half a foot a pixel, north up
const S = northUp("C-000", "A plan", "i/sheet", [6370000, 2126000, 6371000, 2126500], [2000, 1000], "design/sheet_c_000");
check(feetPerPixel(S) === 0.5, "feet to a pixel is the picture's width on the ground over its width in pixels");
const nw = toWorld(S, 0, 0), se = toWorld(S, 2000, 1000), mid = toWorld(S, 1000, 500);
check(nw.join() === "6370000,2126500" && se.join() === "6371000,2126000" && mid.join() === "6370500,2126250", "a north-up picture's top-left is its north-west corner", `${nw} · ${se}`);

// a sheet drafted turned: a quarter of a foot a pixel, the plan's up 30 degrees east of north
const th = (30 * Math.PI) / 180, k = 0.25;
// (rows run down the page: a turn after a flip, so a = k cos, b = k sin, d = k sin, e = -k cos for a turn of -30 degrees)
const [c, n] = [Math.cos(-th), Math.sin(-th)];
const T = { id: "C-001", title: "Turned", set: "Final", chunk: "s/full_c_001", size: [4200, 2800], layer: null, viewports: [], affine: [k * c, k * n, 6370000, k * n, -k * c, 2127000] };
check(near(feetPerPixel(T), 0.25, 1e-12), "a turned sheet's scale is read off its affine, whatever the turn", String(feetPerPixel(T)));
const [x1, y1] = toWorld(T, 100, 0), [x0, y0] = toWorld(T, 0, 0);
check(near(Math.hypot(x1 - x0, y1 - y0), 25, 1e-6) && near(Math.atan2(y1 - y0, x1 - x0), -th, 1e-7), "a hundred pixels along a row is 25 ft along the plan's own turn");

// a sheet with two plans of the same ground: a pixel is read through the plan it falls in; the title block is nowhere
const A = [0.2, 0, 6370000, 0, -0.2, 2127000], B = [0.2, 0, 6370000 - 0.2 * 2100, 0, -0.2, 2127000];
const two = { id: "C-202", title: "Two plans", set: "Final", chunk: "s/full_c_202", size: [4200, 2800], layer: "design/sheet_c_202", affine: A, viewports: [{ name: "grading", px: [100, 100, 2000, 2600], affine: A }, { name: "planting", px: [2200, 100, 4100, 2600], affine: B }] };
const g = toWorld(two, 600, 600), pl = toWorld(two, 2700, 600);
check(g.join() === pl.join() && near(g[0], 6370120) && near(g[1], 2126880), "the same place on each of two plans is the same place on the ground", `${g} · ${pl}`);
check(affineAt(two, 2100, 600) === null && toWorld(two, 50, 2700) === null, "a pixel between the plans, or on the title block, is no place on the ground");

// a sheet of details lies nowhere
const D = { id: "C-501", title: "Details", set: "Final", chunk: "s/full_c_501", size: [4200, 2800], layer: null, affine: null, viewports: [] };
check(toWorld(D, 2000, 1000) === null && feetPerPixel(D) === 0 && overlay(D, [{ geometry: { type: "Point", coordinates: [6370000, 2127000] }, properties: {} }], 1) === "", "a sheet that lies nowhere gives no place, has no scale, and has nothing drawn over it");

// the whole sheet in a panel, centred with a margin
const p = fit(S, 800, 600);
check(near(p.k, 0.384) && near(p.u + 800 / p.k / 2, 1000) && near(p.v + 600 / p.k / 2, 500), "the whole sheet fits the panel, centred, with a little margin", JSON.stringify(p));
const tall = fit(S, 300, 900);
check(near(tall.k, 0.144) && tall.v < 0, "in a tall panel the width decides, and the sheet sits in the middle of the height");

// zooming keeps the place under the pointer where it is
const z = zoomAt(p, 200, 150, 2, 0.01);
const before = [p.u + 200 / p.k, p.v + 150 / p.k], after = [z.u + 200 / z.k, z.v + 150 / z.k];
check(near(z.k, p.k * 2) && near(before[0], after[0], 1e-9) && near(before[1], after[1], 1e-9), "zooming about a place keeps that place of the sheet under the pointer");
check(zoomAt(p, 0, 0, 1e6, 0.01).k === 12 && zoomAt(p, 0, 0, 1e-6, 0.2).k === 0.2, "it stops at twelve screen pixels to one of the picture's, and at the least it is given");

// what was made, drawn back over the sheet in its own pixels
const feats = [
  { geometry: { type: "LineString", coordinates: [[6370000, 2126500], [6370500, 2126250]] }, properties: { name: "Distance 1", tool: "distance" } },
  { geometry: { type: "Polygon", coordinates: [[[6370100, 2126100], [6370200, 2126100], [6370200, 2126200], [6370100, 2126100]]] }, properties: { name: "Area 1", tool: "area" } },
  { geometry: { type: "Point", coordinates: [6370500, 2126250] }, properties: { name: "A <note>", tool: "text" } },
  { geometry: { type: "Point", coordinates: [6370600, 2126250] }, properties: { name: "Point 1", tool: "point" } },
  { geometry: { type: "LineString", coordinates: [[6370000, 2126000], [6370010, 2126010]] }, properties: { name: "Redline 1", tool: "redline" } },
];
const svg = overlay(S, feats, 2);
check(svg.includes('<polyline points="0.0,0.0 1000.0,500.0"') && svg.includes('<polygon points="200.0,800.0 400.0,800.0 400.0,600.0 200.0,800.0"'), "a line and an area are drawn where they are on the sheet", svg.slice(0, 90));
check(svg.includes('cx="1000.0" cy="500.0"') && svg.includes(">A &lt;note&gt;</text>") && (svg.match(/<text/g) ?? []).length === 1, "a point is a dot; words are written beside theirs, as words");
check(svg.includes('stroke="#ff4d4d" stroke-width="6.00"') && svg.includes('stroke="#e08a00" stroke-width="4.00"'), "a redline is red and a little heavier; line widths follow the zoom so they stay the same on the screen");
check(overlay(S, [], 1) === "", "nothing made, nothing drawn");
// through a turned affine and back: what is drawn is where it was clicked
let worst = 0;
for (let i = 0; i < 200; i++) {
  const u = (i * 37.3) % 4200, v = (i * 91.7) % 2800, [x, y] = toWorld(T, u, v);
  const m = /cx="([-\d.]+)" cy="([-\d.]+)"/.exec(overlay(T, [{ geometry: { type: "Point", coordinates: [x, y] }, properties: {} }], 1));
  worst = Math.max(worst, Math.abs(u - Number(m[1])), Math.abs(v - Number(m[2])));
}
check(worst <= 0.051, "a pixel of a turned sheet to the ground and back is drawn on the same pixel", `${worst.toFixed(3)} px`);
// on a sheet of two plans a feature is drawn on both, each kept to its own rectangle
const both = overlay(two, [feats[3]], 1);
check((both.match(/<circle/g) ?? []).length === 2 && (both.match(/<clipPath/g) ?? []).length === 2 && both.includes('<rect x="2200" y="100" width="1900" height="2500"/>'), "on a sheet of two plans what was made is drawn on each, kept to that plan's own rectangle");

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
