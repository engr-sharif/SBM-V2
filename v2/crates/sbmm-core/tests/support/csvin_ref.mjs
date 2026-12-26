/* The JavaScript half of tests/csvin.rs's identity test.

   The CSV import of the current app is closed inside js/datasets.js's
   module function and its dialog, so the pieces are cut out of the file's
   own text by name — parseCSV, importCSV, guessColumns, detectCRS, median,
   rowsToPoints, guessDepthField, the column-name patterns, and the dialog's
   `read` and `preview` — and run in a vm sandbox beside js/proj.js (loaded
   whole, with data/affine.json as SBMM.AFF). The dialog's controls are
   stand-ins whose `value` is what the dialog opens with: the guessed column,
   or the first column where the guess found none (a <select> with nothing
   selected shows its first option), and "detect automatically". Only that
   default, and the dialog's `idField` line, are restated here.

   One thing is pinned: importCSV names a blank header "col" plus a random
   number. Math.random is fed the column's position, which is what the port
   writes.

   Every number is written as the hex of its 64 bits.

     node v2/crates/sbmm-core/tests/support/csvin_ref.mjs /path/to/csvin_ref.json */
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..", "..", "..");
const out = process.argv[2] || path.join(process.cwd(), "csvin_ref.json");

const DS = fs.readFileSync(path.join(REPO, "js", "datasets.js"), "utf8");
const PROJ = fs.readFileSync(path.join(REPO, "js", "proj.js"), "utf8");
const AFF = JSON.parse(fs.readFileSync(path.join(REPO, "data", "affine.json"), "utf8"));

/* a function's whole text, found by its name, braces matched */
function fn(name) {
  const a = DS.indexOf("function " + name + "(");
  if (a < 0) throw new Error("js/datasets.js no longer has " + name);
  let i = DS.indexOf("{", a), depth = 0;
  for (; i < DS.length; i++) {
    if (DS[i] === "{") depth++;
    else if (DS[i] === "}" && --depth === 0) return DS.slice(a, i + 1);
  }
  throw new Error("unbalanced " + name);
}
function line(start) {
  const a = DS.indexOf(start);
  if (a < 0) throw new Error("js/datasets.js no longer has " + start);
  return DS.slice(a, DS.indexOf("\n", a));
}
const READ = (() => {
  const a = DS.indexOf("const read = () => ({"), b = DS.indexOf("function preview()", a);
  if (a < 0 || b < 0) throw new Error("the dialog's read() has moved");
  return DS.slice(a, b);
})();

const ctx = vm.createContext({ console });
vm.runInContext(`
  var SBMM = { AFF: ${JSON.stringify(AFF)} };
  var toasts = [], dialogs = [], randq = [];
  Math.random = () => randq.length ? randq.shift() : 0;
  function toast(m) { toasts.push(String(m)); }
  function dialog(hdr, body, name) { dialogs.push({ hdr, body, name }); }
  function esc(s) { return String(s); }
  function fmt0(v) { return String(v); }
  ${PROJ}
  ${line("const NORTH_RE")}
  ${line("const EAST_RE")}
  ${line("const ID_RE")}
  ${line("const DEPTH_RE")}
  ${fn("parseCSV")}
  ${fn("guessColumns")}
  ${fn("detectCRS")}
  ${fn("median")}
  ${fn("rowsToPoints")}
  ${fn("guessDepthField")}
  ${fn("importCSV")}
  function runPreview(hdr, body, $) {
    ${READ}
    ${fn("preview")}
    const r = preview();
    return { pts: r.pts, crs: r.crs, bad: r.bad, map: read(), html: $("dsPreview").innerHTML };
  }
`, ctx, { filename: "datasets-cut.js" });
const J = (code) => vm.runInContext(code, ctx);
const parseCSV = J("parseCSV"), guessColumns = J("guessColumns"), importCSV = J("importCSV");
const runPreview = J("runPreview"), guessDepthField = J("guessDepthField");
const S = J("SBMM");

/* ---- serialisation ---- */
const dv = new DataView(new ArrayBuffer(8));
const hex = (v) => { dv.setFloat64(0, v); return dv.getBigUint64(0).toString(16).padStart(16, "0"); };
const attrs = (a) => Object.keys(a).map(k => [k, typeof a[k] === "number" ? { n: hex(a[k]) } : { s: a[k] }]);

/* one file through the import, the way a drop reaches the dialog and its
   "Add to map" button */
function run(name, text, fname, crs) {
  J("toasts.length = 0; dialogs.length = 0; randq.length = 0;");
  const rows = parseCSV(text);
  if (rows.length >= 2) {
    const q = J("randq");
    rows[0].forEach((h, i) => { if (!String(h).trim()) q.push((i + 0.5) / 1e4); });
  }
  importCSV(text, fname);
  const toasts = J("toasts.slice()");
  const d = J("dialogs[0]");
  const rec = { name, text, fname: fname ?? null, crs: crs || "auto", rows: rows.map(r => r.slice()) };
  if (!d) { rec.err = toasts[0] || "no dialog"; return rec; }
  const g = guessColumns(d.hdr, d.body);
  const val = {
    dsX: String(g.xi < 0 ? 0 : g.xi), dsY: String(g.yi < 0 ? 0 : g.yi), dsIdCol: String(g.ii),
    dsCrs: crs || "auto"
  };
  const els = {};
  const $ = (id) => (els[id] ||= { value: val[id], innerHTML: "" });
  const P = runPreview(d.hdr, d.body, $);
  Object.assign(rec, {
    hdr: d.hdr.slice(), nbody: d.body.length, dname: d.name,
    guess: [g.xi, g.yi, g.ii], map: [P.map.xi, P.map.yi, P.map.ii], crsOut: P.crs, bad: P.bad
  });
  if (!P.pts.length) { rec.err = "nothing to add — pick the Easting and Northing columns"; return rec; }
  const m1 = P.html.match(/<span class="(?:ok|warn|bad)">(\d+) of (\d+) land inside/);
  const m2 = P.html.match(/<br><span class="warn">(\d+) repeated ID/);
  rec.inSite = m1 ? +m1[1] : null;
  rec.dupCount = m2 ? +m2[1] : 0;
  rec.idField = P.map.ii >= 0 ? d.hdr[P.map.ii] : "ID";
  rec.depthField = guessDepthField(P.pts);
  rec.pts = P.pts.map(p => ({ id: p.id, x: hex(p.x), y: hex(p.y), a: attrs(p.a) }));
  return rec;
}

/* ---- the inputs ---- */
const cases = [];
const add = (name, text, fname, crs) => cases.push(run(name, text, fname, crs));

const q = (v) => {
  const s = String(v);
  return /[",\n\r]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s;
};
const files = fs.readdirSync(path.join(REPO, "data", "datasets")).filter(f => /^ds_.*\.json$/.test(f)).sort();
for (const f of files) {
  const ds = JSON.parse(fs.readFileSync(path.join(REPO, "data", "datasets", f), "utf8"));
  const keys = [];
  for (const p of ds.points) for (const k in (p.a || {})) if (!keys.includes(k)) keys.push(k);
  const rowOf = (p, c1, c2) => [q(p.id), q(c1), q(c2), ...keys.map(k => q(p.a && p.a[k] != null ? p.a[k] : ""))].join(",");
  const sp = ["ID,Easting,Northing," + keys.map(q).join(",")]
    .concat(ds.points.map(p => rowOf(p, p.x, p.y))).join("\n");
  add(f + " as State Plane", sp, f.replace(/\.json$/, ".csv"));
  const ll = ["Location,Latitude,Longitude," + keys.map(q).join(",")]
    .concat(ds.points.map(p => { const [lon, lat] = S.toLL(p.x, p.y); return rowOf(p, lat, lon); })).join("\r\n") + "\r\n";
  add(f + " as latitude/longitude", ll, f.replace(/\.json$/, "_ll.csv"));
  const ll2 = ["Name,Lon,Lat," + keys.map(q).join(",")]
    .concat(ds.points.map(p => { const [lon, lat] = S.toLL(p.x, p.y); return rowOf(p, lon, lat); })).join("\n");
  add(f + " as longitude/latitude", ll2, "x.y.csv");
}

const P1 = [["MW-1", 6371817.1, 2127870.4, 1339.5, 10], ["MW-2", 6373457.4, 2129534.4, 1350.87, 12.5],
            ["MW-3", 6371394.7, 2127518.7, 1341.2, 8]];
const spellings = [
  ["Easting", "Northing", "ID", "Elev", "Depth"], ["X", "Y", "Name", "Z", "Total depth"],
  ["E", "N", "Location", "Elevation", "TD"], ["east", "north", "loc_id", "elev_ft", "Bottom depth (ft)"],
  ["SP_X", "SP_Y", "well_id", "Ground elev", "Boring Depth"], ["x_ft", "y_ft", "Station", "z", "depth_ft"],
  ["SPX_FT", "spy_ft", "Sample", "Elev (ft)", "Screen depth"], ["Easting ", " Northing", " ID ", "Elevation", "Water depth"],
  ["EASTING", "NORTHING", "LABEL", "ELEV", "DEPTH"], ["Longitude", "Latitude", "Point", "Elev", "TotalDepth"],
];
for (const h of spellings) {
  const ll = /lon/i.test(h[0]);
  add("header " + h.join("/"), [h.join(",")].concat(P1.map(p => {
    const c = ll ? S.toLL(p[1], p[2]) : [p[1], p[2]];
    return [c[0], c[1], p[0], p[3], p[4]].join(",");
  })).join("\n"));
}
add("northing before easting by name", "ID,Northing,Easting\nA,2127870.4,6371817.1\nB,2129534.4,6373457.4");
add("unnamed columns, found by magnitude", "A,B,C,D\nw1,2127870.4,6371817.1,7\nw2,2129534.4,6373457.4,8\nw3,2127518.7,6371394.7,9");
add("unnamed degrees, found by magnitude", "col a,col b,col c\nw1,39.0012,-122.6631\nw2,39.0031,-122.6602\nw3,39.0022,-122.6619");
add("easting named, northing by magnitude (the same column)", "ID,X,Other,Third\na,6371817.1,2127870.4,5\nb,6373457.4,2129534.4,6");
add("northing named, easting by magnitude", "ID,Y,Q\na,2127870.4,6371817.1\nb,2129534.4,6373457.4");
add("X/Y holding lat/long", "ID,X,Y\nA,39.0012,-122.6631\nB,39.0031,-122.6602");
add("Y/X holding long/lat", "ID,Y,X\nA,-122.6631,39.0012\nB,-122.6602,39.0031");
add("swapped lat/long in one row", "ID,Lat,Lon\nA,39.0012,-122.6631\nB,-122.6602,39.0031\nC,39.0022,-122.6619");
add("northing before easting in State Plane rows", "ID,Easting,Northing\nA,2127870.4,6371817.1\nB,6373457.4,2129534.4");
add("semicolon delimiter", "ID;Easting;Northing\nA;6371817.1;2127870.4\nB;6373457.4;2129534.4");
add("semicolon delimiter, decimal commas", "ID;Easting;Northing\nA;6371817,1;2127870,4\nB;6373457,4;2129534,4");
add("tab delimiter", "ID\tEasting\tNorthing\nA\t6371817.1\t2127870.4\nB\t6373457.4\t2129534.4");
add("quoted fields with commas and doubled quotes",
  'ID,Easting,Northing,Note\n"MW-1, deep",6371817.1,2127870.4,"said ""dry"", then wet"\n"MW-2",6373457.4,2129534.4,"line one\nline two"');
add("a quote opening mid-field", 'ID,Easting,Northing,Note\nA,6371817.1,2127870.4,ab"c,d"e\nB,6373457.4,2129534.4,x');
add("an unclosed quote", 'ID,Easting,Northing,Note\nA,6371817.1,2127870.4,"open\nB,6373457.4,2129534.4,x');
add("a byte-order mark", "﻿ID,Easting,Northing\nA,6371817.1,2127870.4\nB,6373457.4,2129534.4");
add("a byte-order mark and CRLF", "﻿Easting,Northing\r\n6371817.1,2127870.4\r\n6373457.4,2129534.4\r\n");
add("blank lines and whitespace lines", "\n\nID,Easting,Northing\n\n  \t \nA,6371817.1,2127870.4\n,,\n\nB,6373457.4,2129534.4\n\n");
add("degrees-minutes-seconds", 'ID,Lat,Lon\nA,"39°00\'04.3""N","122°39\'47.2""W"\nB,39 00 11.2,-122 39 36.7');
add("decimal degrees with hemisphere letters", "ID,Lat,Lon\nA,39.0012N,122.6631W\nB,39.0031N,122.6602W");
add("missing and non-numeric coordinates",
  "ID,Easting,Northing,Z\nA,6371817.1,2127870.4,1\nB,,2129534.4,2\nC,6371394.7,n/a,3\nD,6373457.4\nE,abc,def,5\nF,6371000.5ft,2128000.25 ft,6\nG,0x10,1e6,7");
add("duplicate ids", "ID,Easting,Northing\nA,6371817.1,2127870.4\nA,6373457.4,2129534.4\nB,6371394.7,2127518.7\nB,6371394.7,2127518.7\nA,6371000,2128000");
add("missing ids", "ID,Easting,Northing\n,6371817.1,2127870.4\n  ,6373457.4,2129534.4\nC,6371394.7,2127518.7\n,6371000,2128000");
add("no id column at all", "Easting,Northing,Z\n6371817.1,2127870.4,1\n6373457.4,2129534.4,2");
add("id found as the first text column", "Easting,Northing,Z,Kind,Tag\n6371817.1,2127870.4,1,well,t1\n6373457.4,2129534.4,2,boring,t2");
add("an empty file", "");
add("whitespace only", "  \n\t\n");
add("a header only", "ID,Easting,Northing\n");
add("a header only, CRLF and blank rows", "ID,Easting,Northing\r\n\r\n,,\r\n");
add("blank header cells", "ID,,Easting,Northing,\nA,x1,6371817.1,2127870.4,y1\nB,x2,6373457.4,2129534.4,y2");
add("attribute names that are array indices",
  "ID,Easting,Northing,zeta,2023,10,007,alpha,4294967295,4294967294,1\nA,6371817.1,2127870.4,z,a,b,c,d,e,f,g");
add("a repeated column name", "ID,Easting,Northing,Note,Depth,Note\nA,6371817.1,2127870.4,first,5,second\nB,6373457.4,2129534.4,,6,only");
add("a column called __proto__", "ID,Easting,Northing,__proto__,constructor,toString\nA,6371817.1,2127870.4,p,c,t");
add("attribute typing",
  "ID,Easting,Northing,a,b,c,d,e,f,g,h,i,j,k,l\nA,6371817.1,2127870.4,1e3,+5,-.5,5.,1998-03-01,1.2.3,-,e,1E-2, 7 ,0x1f,Infinity\nB,6373457.4,2129534.4,1e999,-0,00012,.e5,1e,3e+2,--1,12ft,NaN,1_0,٣,  ");
add("short and long rows", "ID,Easting,Northing,A,B\nP,6371817.1,2127870.4\nQ,6373457.4,2129534.4,1,2,3,4\nR,6371394.7");
add("infinite coordinates", "ID,Easting,Northing\nA,Infinity,2127870.4\nB,6373457.4,2129534.4\nC,1e999,2128000");
add("rounding ties at the cent",
  "ID,Easting,Northing\nA,6371817.125,2127870.375\nB,6373457.625,2129534.875\nC,6371000.005,2128000.015\nD,6371000.004999,2128000.0050001");
add("negative and small numbers", "ID,X,Y\nA,-6371817.1,-2127870.4\nB,6371817.1,2127870.4\nC,-0.001,-0.004");
add("fewer than five rows with numbers", "A,B,C\nx,1,2\ny,3,4");
add("one data row", "Easting,Northing\n6371817.1,2127870.4");
add("one data row, unnamed", "P,Q\n6371817.1,2127870.4");
add("a numeric header row", "6371817.1,2127870.4\n6373457.4,2129534.4\n6371394.7,2127518.7");
add("non-ASCII header letters", "ID,EAſTING,Northing,Easting\nA,1,2127870.4,6371817.1");
add("forty rows and more", ["ID,P,Q"].concat(Array.from({ length: 60 },
  (_, i) => i < 45 ? `r${i},x,y` : `r${i},${6371000 + i * 3.33},${2128000 + i * 7.77}`)).join("\n"));
add("only numbers after row forty", ["P,Q"].concat(Array.from({ length: 50 },
  (_, i) => i < 40 ? `,` : `${6371000 + i},${2128000 + i}`)).join("\n"));
add("depth names",
  "ID,Easting,Northing,Screen depth,Water depth,Elev depth,Max Total  Depth (ft),tdx,Depth\nA,6371817.1,2127870.4,1,2,3,4,5,6");
add("depth name with a letter before it", "ID,Easting,Northing,subdepth,TD\nA,6371817.1,2127870.4,1,2");
add("an attribute in no row's first fifty", ["ID,Easting,Northing,Late depth"].concat(Array.from({ length: 55 },
  (_, i) => `p${i},${6371000 + i},${2128000 + i},${i >= 52 ? 9 : ""}`)).join("\n"));
for (const f of [null, "", "wells.csv", "my.wells.csv", "noext", "trailing.", ".hidden", "a.b."]) {
  add("file name " + JSON.stringify(f), "Easting,Northing\n6371817.1,2127870.4", f === null ? undefined : f);
}
for (const c of ["sp", "wgs84"]) {
  add("coordinates forced to " + c + " (State Plane rows)", "ID,Easting,Northing\nA,6371817.1,2127870.4\nB,6373457.4,2129534.4", "f.csv", c);
  add("coordinates forced to " + c + " (degree rows)", "ID,Lat,Lon\nA,39.0012,-122.6631\nB,39.0031,-122.6602", "f.csv", c);
}
add("degrees and feet mixed, auto", "ID,X,Y\nA,39.0012,-122.6631\nB,6371817.1,2127870.4\nC,6373457.4,2129534.4");
add("small numbers that are neither", "ID,X,Y\nA,500,600\nB,700,800");

/* ---- the number readers and the go-to box ---- */
const strings = ["", " ", "0", "-0", "+0", "12", "12.5", " 12.5 ", "\t12", "12ft", "1e3", "1E3", "1e", "1e+", "1e-2x", ".5", "5.",
  ".", "-.", "+.e1", ".e1", "-5.e3x", "Infinity", "-Infinity", "+Infinity", "Infinityx", "infinity", "inf", "nan", "NaN",
  "0x10", "0X1f", "-0x10", "0x", "0o17", "0b101", "0b2", "1_000", "1,5", "1 5", " 12 ", "﻿7", " 7",
  "\u00857", "٣", "1e999", "-1e999", "1e-400", "00012", "0.1", "0.30000000000000004", "123456789012345678901234567890",
  "9007199254740993", "6371817.1", "2127870.40", "--1", "+-1", "1.2.3", "12abc", "e5", "-", "+"];
const rnd = (() => { let s = 0x2545f491; return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return (s >>> 0) / 4294967296; }; })();
const fixed = [0, -0, 0.005, 0.015, 0.025, 1.005, 1.125, 1.375, 2.625, -2.625, 0.875, -0.001, -0.004, -0.005, 1e20, 1e21, 1.5e21,
  123.456, 6371817.125, 2127870.375, 6371817.1, 2127870.4, 0.1, 0.07, 1e-7, -1e-7, 99.995, 99.985, 9.995, 0.125,
  Infinity, -Infinity, 4503599627370495.5, 1125899906842624.125];
for (let i = 0; i < 4000; i++) {
  const k = rnd();
  if (i % 4 === 0) fixed.push(Math.round(rnd() * 1e9) / 8 * (rnd() < 0.5 ? -1 : 1));
  else if (i % 4 === 1) fixed.push(6.3e6 + k * 1e5);
  else if (i % 4 === 2) fixed.push((k - 0.5) * Math.pow(10, Math.floor(rnd() * 24) - 4));
  else fixed.push(Math.round(k * 1e7) / 1000 + 0.005);
}
const coords = ["39.0012, -122.6631", "-122.6631 39.0012", "39.0012;-122.6631", "6371817.1 2127870.4", "2127870.4,6371817.1",
  "  6371817.1 ,  2127870.4  ", "1, 2", "", "5", ",5,6", "5,6,", "100000 200000", "200000,100000", "39°00'04\" -122°39'47\"",
  "39 00 04 N, 122 39 47 W", "abc 39.0 x -122.6", "0x10 0x20", "Infinity 1e6", "1e6 Infinity", "91 45", "45 91", "-91 -45",
  "90 180", "180 90", "6371817.1,,2127870.4", "lat 39.0012 lon -122.6631", " 39.0012　-122.6631", "1e5 1e5",
  "100001 100002", "6000001 2127870.4", "2127870.4 6000001", "39.0012,-122.6631,1342"];
const pf = strings.map(s => [s, hex(parseFloat(s)), hex(Number(s))]);
const tf = fixed.map(v => [hex(v), hex(+v.toFixed(2))]);
const pc = coords.map(s => { const r = S.parseCoord(s); return [s, r ? [hex(r[0]), hex(r[1])] : null]; });
const ll = [];
for (let i = 0; i < 500; i++) {
  const x = 6.36e6 + rnd() * 3e4, y = 2.12e6 + rnd() * 2e4;
  const [lon, lat] = S.toLL(x, y), [bx, by] = S.fromLL(lon, lat);
  ll.push([hex(x), hex(y), hex(lon), hex(lat), hex(bx), hex(by)]);
}
const depthKeys = ["Total depth (ft)", "TD", "td", "Depth", "depth_ft", "Bottom depth", "Boring Depth", "Total  depth",
  "Total depth", "totaldepth", "subdepth", "depths", "Screen depth", "Water depth", "Elev depth", "TDS", "Max_TD",
  "Depth to water", "ſdepth", "Kdepth", "BOTTOMDEPTH", "x-depth-y", "Total depth　", "1 td", "tdepth"];
const depth = depthKeys.map(k => [k, guessDepthField([{ a: { [k]: 1 } }])]);

fs.writeFileSync(out, JSON.stringify({
  affine: { lon: AFF.lon.map(hex), lat: AFF.lat.map(hex) },
  cases, parse: pf, fixed: tf, coord: pc, ll, depth
}));
console.log(`wrote ${out}: ${cases.length} files, ${pf.length} strings, ${tf.length} roundings, ${pc.length} go-to entries, ${ll.length} affine pairs, ${depth.length} depth names`);
