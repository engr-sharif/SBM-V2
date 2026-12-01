// Where and when a photograph was taken, out of its own EXIF block.
//
// The current app's small reader (js/field.js `readExif` / `readTiff` /
// `normDate`), carried over line for line: it reads exactly three things out
// of a JPEG's APP1 segment — the orientation (IFD0 tag 0x0112), the date taken
// (the Exif IFD's DateTimeOriginal 0x9003, or DateTime 0x0132 before it) and
// the GPS IFD's latitude and longitude with their hemisphere letters — and
// skips anything else. A file that is not a JPEG, has no EXIF APP1 before the
// image data, is cut short, or has a TIFF header that is not II or MM answers
// null rather than throwing.

/**
 * What a photograph says about itself, as the current app holds it: the
 * orientation (1 when it says nothing), the date as "YYYY-MM-DD hh:mm:ss"
 * (or the text as written when it is not in EXIF's own form), and the
 * position in degrees, negative south and west. A value the file does not
 * carry is null, as the current app has it.
 */
export type Exif = { orientation: number; taken: string | null; lat: number | null; lon: number | null };

/** EXIF writes "2026:09:04 11:22:33"; everything else in the app writes ISO. */
function normDate(s: string): string | null {
  if (!s) return null;
  const m = /^(\d{4}):(\d{2}):(\d{2})[ T](\d{2}:\d{2}:\d{2})/.exec(s);
  return m ? `${m[1]}-${m[2]}-${m[3]} ${m[4]}` : s;
}

/** The bytes a value of each TIFF type takes; a type it does not know is taken as one byte. */
const SIZE: Record<number, number> = { 1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8 };

function readTiff(u8: Uint8Array, base: number): Exif | null {
  if (base + 8 > u8.length) return null;
  const le = u8[base] === 0x49 && u8[base + 1] === 0x49;
  const be = u8[base] === 0x4d && u8[base + 1] === 0x4d;
  if (!le && !be) return null;
  const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  const u16 = (o: number) => dv.getUint16(o, le);
  const u32 = (o: number) => dv.getUint32(o, le);
  if (u16(base + 2) !== 42) return null;
  const ifd0 = base + u32(base + 4);
  const out: Exif = { orientation: 1, taken: null, lat: null, lon: null };

  // A value that fits in four bytes sits in the entry itself; a longer one is
  // at an offset from the start of the TIFF header.
  const entries = (off: number, fn: (tag: number, type: number, cnt: number, at: number) => void) => {
    if (off + 2 > u8.length) return;
    const n = u16(off);
    for (let k = 0; k < n; k++) {
      const e = off + 2 + k * 12;
      if (e + 12 > u8.length) return;
      const tag = u16(e), type = u16(e + 2), cnt = u32(e + 4);
      const bytes = (SIZE[type] || 1) * cnt;
      const at = bytes <= 4 ? e + 8 : base + u32(e + 8);
      fn(tag, type, cnt, at);
    }
  };
  const ascii = (at: number, cnt: number) => {
    let s = "";
    for (let k = 0; k < cnt && at + k < u8.length; k++) {
      const c = u8[at + k]!;
      if (!c) break;
      s += String.fromCharCode(c);
    }
    return s.trim();
  };
  // A rational over a zero denominator reads as nothing.
  const rat = (at: number) => {
    const num = u32(at), den = u32(at + 4);
    return den ? num / den : 0;
  };
  const dms = (at: number, cnt: number): number | null => {
    if (cnt < 3) return null;
    return rat(at) + rat(at + 8) / 60 + rat(at + 16) / 3600;
  };

  let exifOff = 0, gpsOff = 0;
  entries(ifd0, (tag, _type, _cnt, at) => {
    if (tag === 0x0112) out.orientation = u16(at) || 1;
    else if (tag === 0x8769) exifOff = base + u32(at);
    else if (tag === 0x8825) gpsOff = base + u32(at);
  });
  if (exifOff) entries(exifOff, (tag, _type, cnt, at) => {
    if (tag === 0x9003 || (tag === 0x0132 && !out.taken)) out.taken = normDate(ascii(at, cnt));
  });
  if (gpsOff) {
    let latRef = "N", lonRef = "E", lat: number | null = null, lon: number | null = null;
    entries(gpsOff, (tag, _type, cnt, at) => {
      if (tag === 1) latRef = ascii(at, cnt) || "N";
      else if (tag === 2) lat = dms(at, cnt);
      else if (tag === 3) lonRef = ascii(at, cnt) || "E";
      else if (tag === 4) lon = dms(at, cnt);
    });
    if (lat != null && lon != null) {
      out.lat = /S/i.test(latRef) ? -lat : lat;
      out.lon = /W/i.test(lonRef) ? -lon : lon;
    }
  }
  return out;
}

/**
 * The orientation, the date taken and the GPS position a JPEG carries; null
 * where it has no EXIF block the reader understands. A read that runs off the
 * end of the file anywhere (a pointer past it) is null as a whole, as the
 * current app has it.
 */
export function readExif(u8: Uint8Array): Exif | null {
  try {
    if (!u8 || u8.length < 4 || u8[0] !== 0xff || u8[1] !== 0xd8) return null; // not a JPEG
    let i = 2;
    while (i + 4 <= u8.length) {
      if (u8[i] !== 0xff) { i++; continue; }
      const marker = u8[i + 1]!;
      if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) { i += 2; continue; }
      if (marker === 0xda || marker === 0xd9) return null; // image data: no APP1
      const len = (u8[i + 2]! << 8) | u8[i + 3]!;
      if (len < 2) return null;
      if (marker === 0xe1 && i + 4 + 6 <= u8.length
          && u8[i + 4] === 0x45 && u8[i + 5] === 0x78 && u8[i + 6] === 0x69 && u8[i + 7] === 0x66)
        return readTiff(u8, i + 10); // "Exif" and two bytes, then the TIFF header
      i += 2 + len;
    }
    return null;
  } catch {
    return null;
  }
}
