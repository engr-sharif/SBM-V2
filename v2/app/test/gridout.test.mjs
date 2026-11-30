// A grid out of the app, in node: node test/gridout.test.mjs
//
// The zip is parsed back here by hand and its checksums held against node's
// own; the grid is read back value for value. Prints PASS/FAIL lines; any
// FAIL exits 1.

import zlib from "node:zlib";
import { ascGrid, crc32, gridZip, PRJ, zip } from "../src/gridout.ts";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- the grid: three cells across, two down, 20 ft a cell, the north row first
const g = { rect: [1000, 2000, 1060, 2040], size: [3, 2] };
const cells = new Float32Array([1.5, NaN, 12345.678, 0.000123456789, 7, 8]);
const asc = ascGrid(g, cells);
const lines = asc.trimEnd().split("\n");
check("an ASCII grid says its size, the CENTRE of its south-west cell, its cell and what stands for nothing", lines.slice(0, 6).join("|") === "ncols        3|nrows        2|xllcenter    1010.000|yllcenter    2010.000|cellsize     20|NODATA_value -9999", lines.slice(0, 6).join("|"));
check("its first row is the north row, a cell with nothing is -9999, a value has six figures", lines[6] === "1.5 -9999 12345.7" && lines[7] === "0.000123457 7 8", `${lines[6]} / ${lines[7]}`);
check("a grid whose cells are not square, or not a cell each, is not written", ascGrid({ rect: [0, 0, 60, 60], size: [3, 2] }, cells) === null && ascGrid(g, new Float32Array(5)) === null && ascGrid({ rect: [0, 0, 0, 40], size: [3, 2] }, cells) === null);

// ---- the checksum, against node's own
const bytes = new TextEncoder().encode("The quick brown fox jumps over the lazy dog");
check("the checksum is CRC-32", crc32(bytes) === 0x414fa339 && crc32(new Uint8Array(0)) === 0 && crc32(bytes) === zlib.crc32(bytes));

// ---- the zip, parsed back
const when = new Date(2026, 10, 30, 14, 5, 6);
const z = gridZip("tem_slice_30ft", g, cells, ["Resistivity 30 ft below ground.", "Ω·m"], when);
const dv = new DataView(z.buffer);
const end = z.length - 22;
const [n, cdSize, cdOff] = [dv.getUint16(end + 10, true), dv.getUint32(end + 12, true), dv.getUint32(end + 16, true)];
check("the zip ends with a record that says three files and where their directory is", dv.getUint32(end, true) === 0x06054b50 && n === 3 && cdOff + cdSize === end);
const dec = new TextDecoder();
const files = [];
let at = cdOff;
for (let k = 0; k < n; k++) {
  const nameLen = dv.getUint16(at + 28, true), off = dv.getUint32(at + 42, true), size = dv.getUint32(at + 24, true), crc = dv.getUint32(at + 16, true);
  const name = dec.decode(z.subarray(at + 46, at + 46 + nameLen));
  const localName = dv.getUint16(off + 26, true);
  const body = z.subarray(off + 30 + localName, off + 30 + localName + size);
  files.push({ name, text: dec.decode(body), ok: dv.getUint32(off, true) === 0x04034b50 && dv.getUint16(off + 8, true) === 0 && zlib.crc32(body) === crc && dv.getUint32(off + 14, true) === crc && dv.getUint16(at + 8, true) === 0x0800 });
  at += 46 + nameLen;
}
check("each file is stored whole, its name in UTF-8, its checksum node's own", files.every(f => f.ok) && at === end, files.map(f => f.name).join(", "));
check("they are the grid, where it lies, and what it is", files.map(f => f.name).join() === "tem_slice_30ft.asc,tem_slice_30ft.prj,tem_slice_30ft_readme.txt" && files[0].text === asc && files[1].text === PRJ + "\n");
check("the readme says what the grid is, how it is laid out and when it was written", /Resistivity 30 ft below ground\./.test(files[2].text) && /Ω·m/.test(files[2].text) && /3 x 2 cells/.test(files[2].text) && /EPSG:6418/.test(files[2].text) && /Written 2026-11-30/.test(files[2].text) && /Mohammad Sharif/.test(files[2].text));
// the grid read back, value for value
const back = files[0].text.trimEnd().split("\n").slice(6).flatMap(r => r.split(" ").map(Number));
check("the grid reads back to six figures, nothing as nothing", back.every((v, i) => (Number.isNaN(cells[i]) ? v === -9999 : Math.abs(v / cells[i] - 1) < 1e-5)), back.join(" "));
check("where it lies is State Plane zone 2 in US survey feet", /Foot_US",0\.3048006096012192/.test(PRJ) && /Central_Meridian",-122\.0/.test(PRJ) && /Lambert_Conformal_Conic/.test(PRJ));
check("a grid that cannot be written is no zip; an empty zip is only its end", gridZip("x", { rect: [0, 0, 60, 60], size: [3, 2] }, cells, []) === null && zip([]).length === 22);

process.exit(bad ? 1 : 0);
