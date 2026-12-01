// The report sheet and where a photograph goes, in node: node test/report.test.mjs
import { reportHtml, REPORT_CSS } from "../src/report.ts";
import { placeOf, LONG_SIDE } from "../src/photo.ts";
import { parseXml, flat } from "./svgcheck.mjs";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const items = [
  { name: "Area 1", kind: "area", rows: [["Area", "0.379 ac"], ["", "16,528 sq ft"], ["Perimeter", "518.3 ft"]] },
  { name: "A <b>bold</b> & \"quoted\" name", kind: "text", rows: [["Text", "5 < 6 & 7 > 2"]] },
  { name: "Photo 1", kind: "photo", rows: [["Taken", "2026-08-14 09:41:07"], ["Blank", ""]], img: "data:image/jpeg;base64,AAAA" },
  { name: "Thing", kind: "gizmo", rows: [] },
];
const doc = reportHtml({ title: "SBMM — field notes", date: "2026-12-01", by: "Mohammad Sharif", figure: "data:image/jpeg;base64,BBBB", caption: "The view, looking north", items });
check(doc.startsWith("<!doctype html>") && doc.includes("<title>SBMM — field notes</title>") && doc.includes(REPORT_CSS), "the sheet is a whole document with its own styles");
check(/@page \{ size: letter portrait; margin: 0\.5in; \}/.test(REPORT_CSS) && /break-inside: avoid/.test(REPORT_CSS), "it prints on Letter, and a feature is not split across two pages");
const body = doc.slice(doc.indexOf("<body>") + 6, doc.indexOf("</body>"));
const well = parseXml(`<div>${body.replace(/<img ([^>]*)>/g, "<img $1/>").replace(/<br>/g, "<br/>")}</div>`);
const count = t => (body.match(new RegExp(`<${t}[ >]`, "g")) ?? []).length;
check(!!well && flat(well).length > 20 && count("section") === 4 && count("figure") === 1 && body.indexOf("<figure>") < body.indexOf("<section>"), "the view first, then a section a feature, and the whole of it well-formed", `${count("section")} sections`);
check(doc.includes("A &lt;b&gt;bold&lt;/b&gt; &amp; &quot;quoted&quot; name") && doc.includes("5 &lt; 6 &amp; 7 &gt; 2") && !doc.includes("<b>bold</b>"), "a name or a value is written, never read as markup");
check(doc.includes("<span>Area</span>") && doc.includes("<span>Photograph</span>") && doc.includes("<span>gizmo</span>"), "each says what kind of thing it is; a kind it has no word for is said as it is");
check((doc.match(/<tr>/g) ?? []).length === 3 + 1 + 1 && !doc.includes("Blank"), "a row with nothing to say is left out", `${(doc.match(/<tr>/g) ?? []).length} rows`);
check(doc.includes('<img src="data:image/jpeg;base64,AAAA" alt="">') && doc.includes("Mohammad Sharif<br>2026-12-01"), "a photograph is printed with its feature; the title block says who and when");
check(/4 features · coordinates in State Plane feet \(EPSG:6418\)/.test(doc) && /planning-level, 2 significant figures/.test(doc), "the foot says what the numbers are in, and that volumes are planning-level");
const none = reportHtml({ title: "t", date: "d", items: [] });
check(none.includes("Nothing has been made yet.") && !none.includes("<figure>") && /0 features/.test(none), "a sheet of nothing says so, with no figure and no title block name");

// ---- where a photograph goes: its own tag, then the device, then the view
const plane = (lon, lat) => (lon < -100 ? [6371000 + (lon + 122.67) * 1e5, 2129000 + (lat - 39) * 1e5] : []);
const p1 = placeOf({ lat: 39.006, lon: -122.669 }, plane, [1, 2], [3, 4]);
check(p1.source === "exif" && Math.abs(p1.x - 6371100) < 1e-6 && Math.abs(p1.y - 2129600) < 1e-6, "a picture with a GPS tag goes where the tag says", JSON.stringify(p1));
check(placeOf({ lat: null, lon: null }, plane, [1, 2], [3, 4]).source === "device" && placeOf(null, plane, null, [3, 4]).source === "tap", "with no tag it goes where the device is; with no device, where the view is looking");
check(placeOf({ lat: 39, lon: 10 }, plane, null, [3, 4]).source === "tap" && placeOf({ lat: NaN, lon: -122 }, plane, null, [3, 4]).source === "tap", "a tag that cannot be put on the site is not trusted");
check(placeOf(null, plane, null, null) === null && placeOf(null, plane, [], [NaN, 1]) === null, "with nowhere to put it, nothing is made");
check(LONG_SIDE === 1600, "a kept picture's long side is 1,600 pixels at most");

// what the layers on the view say stands before what was made, and a sheet of that alone is not "nothing made"
{
  const tem = { name: "Base of waste", kind: "tem", rows: [["Finding", "The TEM does not earn its place"], ["Note", ""]] };
  const d = reportHtml({ title: "t", date: "2026-12-01", items, says: [tem] });
  check(d.indexOf("Base of waste") > 0 && d.indexOf("Base of waste") < d.indexOf(items[0].name) && d.includes("<span>TEM geophysics</span>") && !d.includes(">Note<"), "what the TEM's layers on the view say is on the sheet before what was made, under its own kind; a row with nothing to say is left off");
  const only = reportHtml({ title: "t", date: "2026-12-01", items: [], says: [tem] });
  check(!only.includes("Nothing has been made yet") && reportHtml({ title: "t", date: "2026-12-01", items: [] }).includes("Nothing has been made yet") && /0 features/.test(only), "a sheet of that alone does not say nothing was made; the foot still counts features");
}

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
