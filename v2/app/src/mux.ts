// Encoded pictures into a file: MP4 for H.264, WebM for VP8 and VP9.
//
// The browser's encoder gives a picture's bytes, when it is shown and whether
// it stands by itself; a player wants them in a container that says so. Both
// kinds are written here, whole, once every picture is in: one video track, no
// sound. Nothing here touches the page, so it runs in node too
// (test/mux.test.mjs), where the files are read back box by box.

/** One encoded picture, in the order the encoder gave them: when it is shown, microseconds. */
export type Shot = { data: Uint8Array; at: number; key: boolean };
export type Film = { width: number; height: number; fps: number; shots: Shot[]; /** H.264's own header (`avcC`), as the encoder describes itself. */ avcC?: Uint8Array | undefined };

export function join(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}
const ascii = (s: string) => Uint8Array.from(s, c => c.charCodeAt(0));

// ---- MP4 --------------------------------------------------------------------

const u32 = (...v: number[]) => { const b = new Uint8Array(v.length * 4), d = new DataView(b.buffer); v.forEach((x, i) => d.setUint32(i * 4, x >>> 0)); return b; };
const u16 = (...v: number[]) => { const b = new Uint8Array(v.length * 2), d = new DataView(b.buffer); v.forEach((x, i) => d.setUint16(i * 2, x)); return b; };
const box = (type: string, ...parts: Uint8Array[]) => { const body = join(parts); return join([u32(body.length + 8), ascii(type), body]); };
/** A box with a version and flags before what is in it. */
const full = (type: string, flags: number, ...parts: Uint8Array[]) => box(type, u32(flags), ...parts);
/** Runs of the same number: `[how many, which]`. */
const runs = (v: number[]) => { const out: [number, number][] = []; for (const x of v) { const l = out.at(-1); if (l && l[1] === x) l[0]++; else out.push([1, x]); } return out; };
const MATRIX = u32(0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000);

/** The pictures as an MP4 that plays as it downloads: what it is comes first, the pictures after. */
export function mp4(f: Film): Uint8Array {
  if (!f.avcC?.length) throw new Error("no H.264 header");
  const n = f.shots.length, SCALE = 90000;
  // shown in the order of their times, decoded in the order they came: a picture that leans on a later one is shown after it is decoded
  const tick = (us: number) => Math.round((us * SCALE) / 1e6);
  const shown = f.shots.map(s => tick(s.at)), sorted = [...shown].sort((a, b) => a - b);
  const last = Math.round(SCALE / f.fps);
  const lasts = sorted.map((t, i) => (i + 1 < n ? sorted[i + 1]! - t : last));
  const ahead = Math.max(0, ...shown.map((t, i) => sorted[i]! - t));
  const leads = shown.map((t, i) => t - sorted[i]! + ahead);
  const all = lasts.reduce((a, b) => a + b, 0), ms = Math.round((all / SCALE) * 1000);
  const table = (type: string, rows: number[][]) => full(type, 0, u32(rows.length, ...rows.flat()));
  const size = f.shots.reduce((k, s) => k + s.data.length, 0);
  const moov = (first: number) => {
    const avc1 = box("avc1", new Uint8Array(6), u16(1), new Uint8Array(16), u16(f.width, f.height), u32(0x480000, 0x480000, 0), u16(1), new Uint8Array(32), u16(24, 0xffff),
      box("avcC", f.avcC!),
      // (709, as a picture of a screen is; and not the whole range, as encoders give it)
      box("colr", ascii("nclx"), u16(1, 1, 1), new Uint8Array([0])));
    const stbl = box("stbl",
      full("stsd", 0, u32(1), avc1),
      table("stts", runs(lasts)),
      ...(leads.some(v => v !== 0) ? [table("ctts", runs(leads))] : []),
      full("stss", 0, u32(f.shots.filter(s => s.key).length, ...f.shots.flatMap((s, i) => (s.key ? [i + 1] : [])))),
      full("stsc", 0, u32(1, 1, n, 1)),
      full("stsz", 0, u32(0, n, ...f.shots.map(s => s.data.length))),
      full("stco", 0, u32(1, first)));
    const minf = box("minf", full("vmhd", 1, new Uint8Array(8)), box("dinf", full("dref", 0, u32(1), full("url ", 1))), stbl);
    const mdia = box("mdia", full("mdhd", 0, u32(0, 0, SCALE, all), u16(0x55c4, 0)), full("hdlr", 0, u32(0), ascii("vide"), new Uint8Array(12), ascii("Video\0")), minf);
    const trak = box("trak", full("tkhd", 3, u32(0, 0, 1, 0, ms), new Uint8Array(16), MATRIX, u32(f.width * 65536, f.height * 65536)),
      ...(ahead ? [box("edts", full("elst", 0, u32(1, ms, ahead, 0x10000)))] : []), mdia);
    return box("moov", full("mvhd", 0, u32(0, 0, 1000, ms, 0x10000), u16(0x100, 0), new Uint8Array(8), MATRIX, new Uint8Array(24), u32(2)), trak);
  };
  const head = box("ftyp", ascii("isom"), u32(0x200), ascii("isomiso2avc1mp41"));
  // (how long it is does not depend on where it says the pictures begin)
  const m = moov(head.length + moov(0).length + 8);
  return join([head, m, u32(size + 8), ascii("mdat"), ...f.shots.map(s => s.data)]);
}

// ---- WebM -------------------------------------------------------------------

/** A length as Matroska writes one: as few bytes as hold it. */
const vint = (n: number): Uint8Array => {
  let k = 1;
  while (n >= 2 ** (7 * k) - 1) k++;
  const b = new Uint8Array(k);
  for (let i = k - 1, v = n; i >= 0; i--) { b[i] = v % 256; v = Math.floor(v / 256); }
  b[0]! |= 1 << (8 - k);
  return b;
};
const uint = (n: number): Uint8Array => { const b: number[] = []; do { b.unshift(n % 256); n = Math.floor(n / 256); } while (n > 0); return new Uint8Array(b); };
const hex = (id: number): Uint8Array => uint(id);
const el = (id: number, ...parts: Uint8Array[]): Uint8Array => { const body = join(parts); return join([hex(id), vint(body.length), body]); };
const f64 = (v: number) => { const b = new Uint8Array(8); new DataView(b.buffer).setFloat64(0, v); return b; };

/** The pictures as a WebM that can be wound through: a cluster at every picture that stands by itself, and where each is. */
export function webm(f: Film, codec: "V_VP8" | "V_VP9"): Uint8Array {
  const from = f.shots[0]?.at ?? 0, ms = (us: number) => Math.round((us - from) / 1000);
  const seconds = ms(f.shots.at(-1)?.at ?? from) + 1000 / f.fps;
  const clusters: { at: number; parts: Uint8Array[] }[] = [];
  for (const s of f.shots) {
    const t = ms(s.at);
    // (a picture's time is kept from its cluster's in sixteen bits)
    if (s.key || !clusters.length || t - clusters.at(-1)!.at > 30000) clusters.push({ at: t, parts: [el(0xe7, uint(t))] });
    const c = clusters.at(-1)!, d = t - c.at;
    c.parts.push(join([hex(0xa3), vint(s.data.length + 4), new Uint8Array([0x81, (d >> 8) & 255, d & 255, s.key ? 0x80 : 0]), s.data]));
  }
  const info = el(0x1549a966, el(0x2ad7b1, uint(1_000_000)), el(0x4489, f64(seconds)), el(0x4d80, ascii("SBMM Site Explorer")), el(0x5741, ascii("SBMM Site Explorer")));
  const tracks = el(0x1654ae6b, el(0xae, el(0xd7, uint(1)), el(0x73c5, uint(1)), el(0x9c, uint(0)), el(0x83, uint(1)), el(0x86, ascii(codec)), el(0x23e383, uint(Math.round(1e9 / f.fps))),
    el(0xe0, el(0xb0, uint(f.width)), el(0xba, uint(f.height)), el(0x55b0, el(0x55b1, uint(1)), el(0x55b9, uint(1)), el(0x55ba, uint(1)), el(0x55bb, uint(1))))));
  const bodies = clusters.map(c => el(0x1f43b675, ...c.parts));
  let at = info.length + tracks.length;
  const cues = el(0x1c53bb6b, ...bodies.map((b, i) => { const q = el(0xbb, el(0xb3, uint(clusters[i]!.at)), el(0xb7, el(0xf7, uint(1)), el(0xf1, uint(at)))); at += b.length; return q; }));
  const head = el(0x1a45dfa3, el(0x4286, uint(1)), el(0x42f7, uint(1)), el(0x42f2, uint(4)), el(0x42f3, uint(8)), el(0x4282, ascii("webm")), el(0x4287, uint(4)), el(0x4285, uint(2)));
  return join([head, el(0x18538067, info, tracks, ...bodies, cues)]);
}
