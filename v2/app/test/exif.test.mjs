// Where and when a photograph was taken, in node: node test/exif.test.mjs
//
// The reader is the current app's (js/field.js `readExif`), carried over. It
// is held here to what that file's own fixture says (tools/make_photo_fixture.py
// wrote it; test/e2e_field.mjs places it within 2 ft), and then to the current
// app's own function, cut out of js/field.js by name, over the fixture and
// over JPEGs assembled here byte by byte: both byte orders, every
// orientation, the four hemispheres, rationals over nothing, missing and
// half-written GPS, no EXIF, a JFIF segment first, an XMP segment, files cut
// short at every length and files with bytes spoiled at random. Every answer
// must be the JavaScript's, field by field. Prints PASS/FAIL lines; any FAIL
// exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { readExif } from "../src/exif.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- the current app's reader, cut out of js/field.js by name
const FIELD = fs.readFileSync(path.join(ROOT, "js/field.js"), "utf8");
const from = FIELD.indexOf("function readExif(u8)"), to = FIELD.indexOf("function wire()");
if (from < 0 || to < from) throw new Error("js/field.js no longer has readExif before wire");
const jsReadExif = new Function(FIELD.slice(from, to) + "\nreturn readExif;")();

// the same answer, field by field: null for null, and each value the same number
// (a negative zero included) or the same text
const KEYS = ["orientation", "taken", "lat", "lon"];
const same = (a, b) => (a === null || b === null ? a === b
  : KEYS.every(k => Object.is(a[k], b[k])) && Object.keys(a).join() === KEYS.join() && Object.keys(b).join() === KEYS.join());
const show = r => (r === null ? "null" : `${r.orientation} ${r.taken} ${r.lat} ${r.lon}`);

// ---- the fixture
const fixture = new Uint8Array(fs.readFileSync(path.join(ROOT, "test/fixtures/photo_exif.jpg")));
const fx = readExif(fixture);
check("the fixture is turned a quarter clockwise and was taken on 14 August 2026 at 09:41:07", fx && fx.orientation === 6 && fx.taken === "2026-08-14 09:41:07", show(fx));
// its position put back into State Plane through the app's own affine (the
// inverse of SBMM.toLL), within the 2 ft test/e2e_field.mjs allows
const A = JSON.parse(fs.readFileSync(path.join(ROOT, "data/affine.json"), "utf8"));
const [a, b, c] = A.lon, [d, e, f] = A.lat, det = a * e - b * d;
const sp = fx ? [(e * (fx.lon - c) - b * (fx.lat - f)) / det, (a * (fx.lat - f) - d * (fx.lon - c)) / det] : [NaN, NaN];
const perr = Math.hypot(sp[0] - 6371600, sp[1] - 2128900);
check("its GPS position is on the site, north and west, within 2 ft of the point the fixture was made for", fx && fx.lat > 38 && fx.lat < 40 && fx.lon < -122 && fx.lon > -123 && perr <= 2, `${perr.toFixed(3)} ft`);
check("and it is the current app's answer exactly", same(fx, jsReadExif(fixture)), show(jsReadExif(fixture)));

// ---- JPEGs assembled by hand
// A TIFF block: IFD0, then the Exif and GPS IFDs it points at, then the values
// too long for an entry. An entry is [tag, type, count, value] where the value
// is a number list (SHORT, LONG, RATIONAL as numerator/denominator pairs), a
// string (ASCII, with its terminator counted unless count says otherwise), or
// "exif" / "gps" for the pointer to that IFD.
const TSIZE = { 1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 7: 1, 9: 4, 10: 8 };
function tiff(le, ifds, opts = {}) {
  const order = ["ifd0", "exif", "gps"].filter(k => ifds[k]);
  const off = {}; let at = 8;
  for (const k of order) { off[k] = at; at += 2 + 12 * ifds[k].length + 4; }
  const extra = [];
  const bytesOf = (type, v) => {
    if (typeof v === "string") return [...v].map(ch => ch.charCodeAt(0)).concat([0]);
    const out = [], n = TSIZE[type] === 8 ? 4 : TSIZE[type];
    for (const x of v) for (let k = 0; k < n; k++) out.push(le ? (x >>> (8 * k)) & 255 : (x >>> (8 * (n - 1 - k))) & 255);
    return out;
  };
  const buf = [];
  const put16 = x => { if (le) buf.push(x & 255, x >>> 8 & 255); else buf.push(x >>> 8 & 255, x & 255); };
  const put32 = x => { if (le) buf.push(x & 255, x >>> 8 & 255, x >>> 16 & 255, x >>> 24 & 255); else buf.push(x >>> 24 & 255, x >>> 16 & 255, x >>> 8 & 255, x & 255); };
  buf.push(...(le ? [0x49, 0x49] : [0x4d, 0x4d])); put16(opts.magic ?? 42); put32(opts.ifd0 ?? 8);
  let dataAt = at;
  for (const k of order) {
    put16(ifds[k].length);
    for (const [tag, type, cnt0, v] of ifds[k]) {
      put16(tag); put16(type);
      if (v === "exif" || v === "gps") { put32(1); put32(off[v] + (opts.shift?.[v] ?? 0)); continue; }
      const raw = bytesOf(type, v);
      const cnt = cnt0 ?? (typeof v === "string" ? raw.length : type === 5 || type === 10 ? v.length / 2 : v.length);
      put32(cnt);
      if (raw.length <= 4) { const r = raw.concat([0, 0, 0, 0]).slice(0, 4); buf.push(...r); }
      else { put32(dataAt); extra.push(...raw); dataAt += raw.length; }
    }
    put32(0);
  }
  return buf.concat(extra);
}
const seg = (marker, payload) => [0xff, marker, (payload.length + 2) >> 8 & 255, (payload.length + 2) & 255, ...payload];
const EXIF = [0x45, 0x78, 0x69, 0x66, 0, 0];
const JFIF = seg(0xe0, [0x4a, 0x46, 0x49, 0x46, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]);
const SCAN = [0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x12, 0x34, 0xff, 0xd9];
const jpeg = (...parts) => new Uint8Array([0xff, 0xd8, ...parts.flat(), ...SCAN]);
const app1 = t => seg(0xe1, [...EXIF, ...t]);

const LAT = [38, 1, 59, 1, 123456, 10000], LON = [122, 1, 41, 1, 7, 2];
const full = (o = {}) => ({
  ifd0: [[0x0112, 3, 1, [o.orient ?? 1]], [0x8769, 4, 1, "exif"], [0x8825, 4, 1, "gps"]],
  exif: [[0x9003, 2, undefined, o.taken ?? "2026:09:04 11:22:33"]],
  gps: o.gps ?? [[1, 2, undefined, o.latRef ?? "N"], [2, 5, 3, o.lat ?? LAT], [3, 2, undefined, o.lonRef ?? "W"], [4, 5, 3, o.lon ?? LON]],
});

const cases = [["the fixture", fixture]];
for (const le of [false, true]) {
  const E = le ? "little-endian" : "big-endian";
  cases.push([`${E}, everything`, jpeg(app1(tiff(le, full())))]);
  for (let o = 0; o <= 9; o++) cases.push([`${E}, orientation ${o}`, jpeg(app1(tiff(le, full({ orient: o }))))]);
  for (const [ns, ew] of [["N", "E"], ["S", "E"], ["N", "W"], ["S", "W"], ["s", "w"], ["", ""], ["South", "West"], ["X", "Y"]])
    cases.push([`${E}, ${ns || "no"} / ${ew || "no"} hemisphere letters`, jpeg(app1(tiff(le, full({ latRef: ns, lonRef: ew }))))]);
  cases.push([`${E}, rationals over zero`, jpeg(app1(tiff(le, full({ lat: [38, 0, 59, 1, 5, 0], lon: [0, 0, 0, 0, 0, 0] }))))]);
  cases.push([`${E}, zero latitude in the south`, jpeg(app1(tiff(le, full({ lat: [0, 1, 0, 1, 0, 1], latRef: "S" }))))]);
  cases.push([`${E}, rationals of the largest numerator`, jpeg(app1(tiff(le, full({ lat: [0xffffffff, 1, 0xffffffff, 3, 1, 0xffffffff] }))))]);
  cases.push([`${E}, no GPS block`, jpeg(app1(tiff(le, { ifd0: [[0x0112, 3, 1, [3]], [0x8769, 4, 1, "exif"]], exif: full().exif })))]);
  cases.push([`${E}, GPS with a latitude and no longitude`, jpeg(app1(tiff(le, full({ gps: [[1, 2, undefined, "N"], [2, 5, 3, LAT]] }))))]);
  cases.push([`${E}, GPS latitude of two values`, jpeg(app1(tiff(le, full({ gps: [[2, 5, 2, LAT.slice(0, 4)], [4, 5, 3, LON]] }))))]);
  cases.push([`${E}, GPS with no hemisphere letters`, jpeg(app1(tiff(le, full({ gps: [[2, 5, 3, LAT], [4, 5, 3, LON]] }))))]);
  cases.push([`${E}, only IFD0`, jpeg(app1(tiff(le, { ifd0: [[0x0112, 3, 1, [8]]] })))]);
  cases.push([`${E}, an empty IFD0`, jpeg(app1(tiff(le, { ifd0: [] })))]);
  cases.push([`${E}, the date as DateTime only`, jpeg(app1(tiff(le, { ifd0: [[0x8769, 4, 1, "exif"]], exif: [[0x0132, 2, undefined, "2025:01:02 03:04:05"]] })))]);
  cases.push([`${E}, DateTime then DateTimeOriginal`, jpeg(app1(tiff(le, { ifd0: [[0x8769, 4, 1, "exif"]], exif: [[0x0132, 2, undefined, "2025:01:02 03:04:05"], [0x9003, 2, undefined, "2026:09:04T11:22:33"]] })))]);
  cases.push([`${E}, DateTimeOriginal then DateTime`, jpeg(app1(tiff(le, { ifd0: [[0x8769, 4, 1, "exif"]], exif: [[0x9003, 2, undefined, "2026:09:04 11:22:33"], [0x0132, 2, undefined, "2025:01:02 03:04:05"]] })))]);
  cases.push([`${E}, a date not in EXIF's form`, jpeg(app1(tiff(le, full({ taken: "  14 Aug 2026  " }))))]);
  cases.push([`${E}, an empty date`, jpeg(app1(tiff(le, full({ taken: "" }))))]);
  cases.push([`${E}, a short date that fits in its entry`, jpeg(app1(tiff(le, full({ taken: "abc" }))))]);
  cases.push([`${E}, a date counted past its terminator`, jpeg(app1(tiff(le, { ifd0: [[0x8769, 4, 1, "exif"]], exif: [[0x9003, 2, 400, "2026:09:04 11:22:33"]] })))]);
  cases.push([`${E}, an orientation of an unknown type`, jpeg(app1(tiff(le, { ifd0: [[0x0112, 99, 1, [5, 0]]] })))]);
  cases.push([`${E}, a TIFF that is not 42`, jpeg(app1(tiff(le, full(), { magic: 43 })))]);
  cases.push([`${E}, IFD0 past the end`, jpeg(app1(tiff(le, full(), { ifd0: 100000 })))]);
  cases.push([`${E}, the GPS pointer past the end`, jpeg(app1(tiff(le, full(), { shift: { gps: 100000 } })))]);
  cases.push([`${E}, the GPS pointer just short of the end`, jpeg(app1(tiff(le, full(), { shift: { gps: 30 } })))]);
  cases.push([`${E}, a JFIF segment before the EXIF`, jpeg(JFIF, app1(tiff(le, full())))]);
  cases.push([`${E}, an XMP segment before the EXIF`, jpeg(seg(0xe1, [...new TextEncoder().encode("http://ns.adobe.com/xap/1.0/\0<x/>")]), app1(tiff(le, full({ orient: 7 }))))]);
}
cases.push(["an XMP segment and no EXIF", jpeg(seg(0xe1, [...new TextEncoder().encode("http://ns.adobe.com/xap/1.0/\0<x/>")]))]);
cases.push(["a JFIF segment and no EXIF", jpeg(JFIF)]);
cases.push(["no segments at all", jpeg()]);
cases.push(["a TIFF header that is neither II nor MM", jpeg(seg(0xe1, [...EXIF, 0x41, 0x41, 0, 42, 0, 0, 0, 8, 0, 0]))]);
cases.push(["an APP1 that says Exif and stops", new Uint8Array([0xff, 0xd8, 0xff, 0xe1, 0, 8, ...EXIF])]);
cases.push(["a segment whose length is under two", new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 1, 0, 0, 0, 0])]);
cases.push(["padding, restart markers and a stray byte before the EXIF", new Uint8Array([0xff, 0xd8, 0x00, 0xff, 0xd0, 0xff, 0x01, 0xff, 0xd8, ...app1(tiff(true, full({ orient: 2 }))), ...SCAN])]);
cases.push(["a PNG", new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13])]);
cases.push(["nothing", new Uint8Array(0)]);
cases.push(["three bytes of a JPEG", new Uint8Array([0xff, 0xd8, 0xff])]);
cases.push(["just the start of a JPEG", new Uint8Array([0xff, 0xd8, 0xff, 0xd9])]);
{
  // inside a larger buffer, at an odd offset
  const inner = jpeg(app1(tiff(true, full({ orient: 5 }))));
  const outer = new Uint8Array(inner.length + 7);
  outer.set(inner, 3);
  cases.push(["a view three bytes into a larger buffer", outer.subarray(3, 3 + inner.length)]);
}

let agree = 0;
const differ = [];
for (const [name, u8] of cases) {
  const mine = readExif(u8), theirs = jsReadExif(u8);
  if (same(mine, theirs)) agree++; else differ.push(`${name}: ${show(mine)} / ${show(theirs)}`);
}
check(`every JPEG assembled by hand reads as the current app reads it (${cases.length} files)`, differ.length === 0 && agree === cases.length, differ.slice(0, 3).join(" | "));

// a few answers stated, so a change on both sides at once does not pass
const r = (u8) => readExif(u8);
const be = r(jpeg(app1(tiff(false, full({ orient: 3 }))))), leR = r(jpeg(app1(tiff(true, full({ orient: 8, latRef: "S", lonRef: "E" })))));
const want = 38 + 59 / 60 + 12.3456 / 3600, wantLon = 122 + 41 / 60 + 3.5 / 3600;
check("both byte orders read the orientation, the date and degrees-minutes-seconds, west negative", be.orientation === 3 && be.taken === "2026-09-04 11:22:33" && be.lat === want && be.lon === -wantLon && leR.orientation === 8 && leR.lat === -want && leR.lon === wantLon, `${show(be)} / ${show(leR)}`);
check("a rational over zero reads as nothing, not as no position", (() => { const z = r(jpeg(app1(tiff(true, full({ lat: [38, 0, 59, 1, 5, 0], lon: [0, 0, 0, 0, 0, 0] }))))); return z.lat === 59 / 60 && Object.is(z.lon, -0); })());
check("an orientation of zero is 1, as is no orientation", r(jpeg(app1(tiff(true, full({ orient: 0 }))))).orientation === 1 && r(jpeg(app1(tiff(true, { ifd0: [] })))).orientation === 1);
check("no GPS block, or half of one, is no position; the rest is still read", (() => { const n = r(jpeg(app1(tiff(false, full({ gps: [[2, 5, 3, LAT]] }))))); return n.lat === null && n.lon === null && n.taken === "2026-09-04 11:22:33"; })());
check("not a JPEG, no EXIF, an XMP segment only, or a header that is not II/MM is no answer", [cases.find(c => c[0] === "a PNG"), cases.find(c => c[0] === "no segments at all"), cases.find(c => c[0] === "an XMP segment and no EXIF"), cases.find(c => c[0] === "a TIFF header that is neither II nor MM")].every(c => r(c[1]) === null));
{
  const t = tiff(true, full({ orient: 6 }));
  const cut = new Uint8Array([0xff, 0xd8, ...app1(t.slice(0, t.length - 8))]);
  const far = r(jpeg(app1(tiff(true, full({ orient: 6 }), { shift: { gps: 100000 } }))));
  check("a GPS block past the end of the file is skipped; a value read past it is no answer as a whole, the orientation included", far.orientation === 6 && far.lat === null && r(cut) === null && jsReadExif(cut) === null && r(jpeg(app1(tiff(true, full({ orient: 6 }), { ifd0: 100000 })))).orientation === 1);
}

// ---- the fixture cut short at every length
const cuts = [];
for (let n = 0; n <= Math.min(fixture.length, 600); n++) cuts.push(n);
for (let n = 600; n < fixture.length; n += 997) cuts.push(n);
let cutBad = 0, cutNull = 0, cutFirst = "";
for (const n of cuts) {
  const u8 = fixture.subarray(0, n), mine = readExif(u8), theirs = jsReadExif(u8);
  if (mine === null) cutNull++;
  if (!same(mine, theirs)) { cutBad++; cutFirst ||= `${n}: ${show(mine)} / ${show(theirs)}`; }
}
check(`the fixture cut short at ${cuts.length} lengths reads as the current app reads it (${cutNull} of them no answer)`, cutBad === 0, cutFirst);

// ---- bytes spoiled at random, in the first 400 (the EXIF block and round it)
let seed = 20261201;
const rnd = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296);
let fuzzBad = 0, fuzzFirst = "", fuzzNull = 0;
const TRIES = 4000;
for (let t = 0; t < TRIES; t++) {
  const u8 = fixture.slice(0, 2000);
  const k = 1 + Math.floor(rnd() * 4);
  for (let j = 0; j < k; j++) u8[Math.floor(rnd() * 400)] = Math.floor(rnd() * 256);
  const mine = readExif(u8), theirs = jsReadExif(u8);
  if (mine === null) fuzzNull++;
  if (!same(mine, theirs)) { fuzzBad++; fuzzFirst ||= `${t}: ${show(mine)} / ${show(theirs)}`; }
}
check(`${TRIES} copies with bytes spoiled at random read as the current app reads them (${fuzzNull} of them no answer)`, fuzzBad === 0, fuzzFirst);

process.exit(bad ? 1 : 0);
