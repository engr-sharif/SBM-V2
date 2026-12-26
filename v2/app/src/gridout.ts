// A grid out of the app, for a GIS.
//
// A layer of worked-out numbers (a TEM slice, a derived map) leaves as ONE
// zip of three files: `<name>.asc`, an ESRI ASCII grid; `<name>.prj`, which
// says where it lies (an .asc cannot, and one without its .prj is a raster
// nobody can place); and `<name>_readme.txt`, which says what it is — an .asc
// cannot carry a comment either. One file, because two downloads from one
// click are what a browser blocks. The zip is written here: stored, not
// squeezed, forty lines and no library, and it works from a folder on disk.

/** NAD83(2011) / California zone 2, US survey feet (EPSG:6418), as ESRI writes it. */
export const PRJ =
  'PROJCS["NAD_1983_2011_StatePlane_California_II_FIPS_0402_Ft_US",' +
  'GEOGCS["GCS_NAD_1983_2011",DATUM["D_NAD_1983_2011",SPHEROID["GRS_1980",6378137.0,298.257222101]],' +
  'PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Lambert_Conformal_Conic"],' +
  'PARAMETER["False_Easting",6561666.666666666],PARAMETER["False_Northing",1640416.666666667],' +
  'PARAMETER["Central_Meridian",-122.0],PARAMETER["Standard_Parallel_1",38.33333333333334],' +
  'PARAMETER["Standard_Parallel_2",39.83333333333334],PARAMETER["Latitude_Of_Origin",37.66666666666666],' +
  'UNIT["Foot_US",0.3048006096012192]]';

const NODATA = -9999;

/** Where a grid lies and how big it is: the outer edges of its corner cells, world feet; cells across and down. */
export type Lies = { rect: [number, number, number, number]; size: [number, number] };

/**
 * A grid as an ESRI ASCII grid. Its nodes are cell CENTRES (`xllcenter`,
 * `yllcenter`), the file's first row is the NORTH row — as the cells are
 * kept here — a cell that holds nothing is -9999, and a value is written to
 * six significant figures. None if the cells are not square, or not a cell
 * each.
 */
export function ascGrid(g: Lies, cells: ArrayLike<number>): string | null {
  const [w, h] = g.size;
  const [dx, dy] = [(g.rect[2] - g.rect[0]) / w, (g.rect[3] - g.rect[1]) / h];
  if (!(w > 0 && h > 0) || cells.length !== w * h || !(dx > 0) || Math.abs(dx - dy) > 1e-6 * dx) return null;
  const num = (v: number) => String(Number(v.toPrecision(6)));
  let out = `ncols        ${w}\nnrows        ${h}\nxllcenter    ${(g.rect[0] + dx / 2).toFixed(3)}\nyllcenter    ${(g.rect[1] + dy / 2).toFixed(3)}\ncellsize     ${num(dx)}\nNODATA_value ${NODATA}\n`;
  for (let j = 0; j < h; j++) {
    const row: string[] = [];
    for (let i = 0; i < w; i++) { const v = cells[j * w + i]!; row.push(Number.isFinite(v) ? num(v) : String(NODATA)); }
    out += row.join(" ") + "\n";
  }
  return out;
}

let table: Uint32Array | null = null;
/** CRC-32, as a zip wants it. */
export function crc32(b: Uint8Array): number {
  if (!table) {
    table = new Uint32Array(256);
    for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; table[n] = c >>> 0; }
  }
  let c = 0xffffffff;
  for (let i = 0; i < b.length; i++) c = table[(c ^ b[i]!) & 0xff]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** Files of text as one zip: stored (method 0), names in UTF-8. */
export function zip(files: { name: string; text: string }[], now = new Date()): Uint8Array {
  const enc = new TextEncoder();
  const time = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
  const date = ((now.getFullYear() - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
  const parts: Uint8Array[] = [], central: Uint8Array[] = [];
  let off = 0;
  for (const f of files) {
    const name = enc.encode(f.name), body = enc.encode(f.text), crc = crc32(body);
    const h = new DataView(new ArrayBuffer(30));
    h.setUint32(0, 0x04034b50, true); h.setUint16(4, 20, true); h.setUint16(6, 0x0800, true); h.setUint16(8, 0, true);
    h.setUint16(10, time, true); h.setUint16(12, date, true); h.setUint32(14, crc, true);
    h.setUint32(18, body.length, true); h.setUint32(22, body.length, true); h.setUint16(26, name.length, true); h.setUint16(28, 0, true);
    parts.push(new Uint8Array(h.buffer), name, body);
    const c = new DataView(new ArrayBuffer(46));
    c.setUint32(0, 0x02014b50, true); c.setUint16(4, 20, true); c.setUint16(6, 20, true); c.setUint16(8, 0x0800, true); c.setUint16(10, 0, true);
    c.setUint16(12, time, true); c.setUint16(14, date, true); c.setUint32(16, crc, true);
    c.setUint32(20, body.length, true); c.setUint32(24, body.length, true); c.setUint16(28, name.length, true);
    c.setUint32(42, off, true);
    central.push(new Uint8Array(c.buffer), name);
    off += 30 + name.length + body.length;
  }
  const size = central.reduce((n, p) => n + p.length, 0);
  const e = new DataView(new ArrayBuffer(22));
  e.setUint32(0, 0x06054b50, true); e.setUint16(8, files.length, true); e.setUint16(10, files.length, true);
  e.setUint32(12, size, true); e.setUint32(16, off, true);
  const all = parts.concat(central, [new Uint8Array(e.buffer)]);
  const out = new Uint8Array(all.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of all) { out.set(p, o); o += p.length; }
  return out;
}

/** A grid with its projection and what it is, as one zip; none if it is not a grid a GIS takes. */
export function gridZip(name: string, g: Lies, cells: ArrayLike<number>, about: string[], now = new Date()): Uint8Array | null {
  const asc = ascGrid(g, cells);
  if (!asc) return null;
  const readme = [`${name}.asc`, "", ...about, "", `Grid: ${g.size[0]} x ${g.size[1]} cells; nodes are cell centres; the first row is the north row; ${NODATA} where there is no value.`, "Coordinates: NAD83(2011) California State Plane zone 2, US survey feet (EPSG:6418); see the .prj.", `Written ${now.toISOString().slice(0, 10)}. Author: Mohammad Sharif.`, ""].join("\n");
  return zip([{ name: `${name}.asc`, text: asc }, { name: `${name}.prj`, text: PRJ + "\n" }, { name: `${name}_readme.txt`, text: readme }], now);
}
