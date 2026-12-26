// Encoded pictures into a file, read back box by box, in node: node test/mux.test.mjs
import { mp4, webm } from "../src/mux.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const N = 75, FPS = 30;
const shots = Array.from({ length: N }, (_, i) => ({ data: Uint8Array.from({ length: 40 + (i * 37) % 300 }, (_, k) => (i * 7 + k) & 255), at: Math.round((i * 1e6) / FPS), key: i % 30 === 0 }));
const film = { width: 640, height: 360, fps: FPS, shots, avcC: Uint8Array.from([1, 0x64, 0, 0x28, 0xff, 0xe1, 0, 4, 1, 2, 3, 4, 1, 0, 2, 5, 6]) };

// ---- MP4: every box is where the one before it ends, and the tables find every picture
const HOLDS = new Set(["moov", "trak", "mdia", "minf", "stbl", "dinf", "edts"]);
function boxes(b, from = 0, to = b.length, path = "", out = new Map()) {
  const d = new DataView(b.buffer, b.byteOffset);
  while (from < to) {
    const n = d.getUint32(from), type = String.fromCharCode(...b.subarray(from + 4, from + 8));
    if (n < 8 || from + n > to) throw new Error(`${path}/${type}: ${n} at ${from} of ${to}`);
    out.set(`${path}${type}`, b.subarray(from + 8, from + n));
    if (HOLDS.has(type)) boxes(b, from + 8, from + n, `${path}${type}/`, out);
    from += n;
  }
  return out;
}
const u = (b, i) => new DataView(b.buffer, b.byteOffset).getUint32(i);
const S = "moov/trak/mdia/minf/stbl/";
const same = (file, at, want) => want.every((v, i) => file[at + i] === v);
{
  const f = mp4(film), b = boxes(f);
  check([...b.keys()].filter(k => !k.includes("/")).join() === "ftyp,moov,mdat", "an MP4 is what it is, then its tables, then its pictures: it plays before it has all come", `${f.length} bytes`);
  const sizes = b.get(S + "stsz"), n = u(sizes, 8);
  let at = u(b.get(S + "stco"), 8), ok = n === N;
  for (let i = 0; i < n; i++) { ok &&= u(sizes, 12 + i * 4) === shots[i].data.length && same(f, at, shots[i].data); at += u(sizes, 12 + i * 4); }
  check(ok && at === f.length, "its tables find every picture, byte for byte, and the last ends the file");
  const keys = b.get(S + "stss");
  check(u(keys, 4) === 3 && [0, 1, 2].every(i => u(keys, 8 + i * 4) === 1 + i * 30), "and which of them stand by themselves");
  const stts = b.get(S + "stts");
  let all = 0, count = 0;
  for (let i = 0; i < u(stts, 4); i++) { count += u(stts, 8 + i * 8); all += u(stts, 8 + i * 8) * u(stts, 12 + i * 8); }
  check(count === N && Math.abs(all / 90000 - N / FPS) < 1e-3 && u(b.get("moov/mvhd"), 16) === 2500 && !b.has(S + "ctts"), "each is shown for its thirtieth of a second: two and a half in all", `${all / 90000} s`);
  const avc1 = b.get(S + "stsd").subarray(16);
  check(new DataView(avc1.buffer, avc1.byteOffset).getUint16(24) === 640 && new DataView(avc1.buffer, avc1.byteOffset).getUint16(26) === 360 && Buffer.from(avc1).includes(Buffer.from(film.avcC)), "its size and the encoder's own header are in it");
}
{
  // an encoder that gives pictures out of the order they are shown in: decoded as they came, shown at their times
  const order = [0, 3, 1, 2, 6, 4, 5], f = mp4({ ...film, shots: order.map((k, i) => ({ ...shots[i], at: shots[k].at })) }), b = boxes(f);
  const flat = t => { const out = []; for (let i = 0; i < u(t, 4); i++) for (let k = 0; k < u(t, 8 + i * 8); k++) out.push(u(t, 12 + i * 8)); return out; };
  const lead = flat(b.get(S + "ctts")), last = flat(b.get(S + "stts")), skip = u(b.get("moov/trak/edts/elst"), 12);
  let t = 0;
  const shown = lead.map((c, i) => { const v = t + c - skip; t += last[i]; return Math.round(v / 3000); });
  check(shown.join() === order.join(), "pictures that came out of order are shown in order", shown.join());
}
let threw = "";
try { mp4({ ...film, avcC: undefined }); } catch (e) { threw = e.message; }
check(threw !== "", "without the encoder's header there is no MP4 to make", threw);

// ---- WebM: elements inside elements, each as long as it says
function els(b, from, to, holds, visit) {
  while (from < to) {
    let k = 1; while (!(b[from] & (0x80 >> (k - 1)))) k++;
    let id = 0; for (let i = 0; i < k; i++) id = id * 256 + b[from + i];
    from += k;
    let m = 1; while (!(b[from] & (0x80 >> (m - 1)))) m++;
    let n = b[from] & ((0x80 >> (m - 1)) - 1); for (let i = 1; i < m; i++) n = n * 256 + b[from + i];
    from += m;
    if (from + n > to) throw new Error(`element ${id.toString(16)} runs past its end`);
    visit(id, from, n);
    if (holds.has(id)) els(b, from, from + n, holds, visit);
    from += n;
  }
}
for (const codec of ["V_VP9", "V_VP8"]) {
  const f = webm(film, codec);
  const got = [], cues = [], cluster = [];
  let seg = 0, base = 0, dur = 0, name = "", size = [];
  const num = (at, n) => { let v = 0; for (let i = 0; i < n; i++) v = v * 256 + f[at + i]; return v; };
  els(f, 0, f.length, new Set([0x18538067, 0x1549a966, 0x1654ae6b, 0xae, 0xe0, 0x1f43b675, 0x1c53bb6b, 0xbb, 0xb7]), (id, at, n) => {
    if (id === 0x18538067) seg = at;
    if (id === 0x1f43b675) cluster.push(at);
    if (id === 0xe7) base = num(at, n);
    if (id === 0x4489) dur = new DataView(f.buffer, f.byteOffset).getFloat64(at);
    if (id === 0x86) name = String.fromCharCode(...f.subarray(at, at + n));
    if (id === 0xb0 || id === 0xba) size.push(num(at, n));
    if (id === 0xf1) cues.push(num(at, n));
    if (id === 0xa3) got.push({ t: base + num(at + 1, 2), key: f[at + 3] === 0x80, ok: same(f, at + 4, shots[got.length]?.data ?? [-1]) && n - 4 === shots[got.length].data.length });
  });
  check(got.length === N && got.every((g, i) => g.ok && g.key === shots[i].key && Math.abs(g.t - (i * 1000) / FPS) <= 0.5) && name === codec && size.join() === "640,360" && Math.abs(dur - 2500) < 1.1, `a WebM of ${codec} has every picture, byte for byte, at its time`, `${f.length} bytes, ${dur.toFixed(0)} ms`);
  // (a cue points at the cluster's own first byte: its length is four or more bytes before what is in it)
  check(cues.length === 3 && cues.every((c, i) => f[seg + c] === 0x1f && f[seg + c + 1] === 0x43 && f[seg + c + 2] === 0xb6 && f[seg + c + 3] === 0x75 && cluster[i] - (seg + c) <= 12), "and says where to begin from, at every picture that stands by itself");
}

console.log(fails ? `\n${fails} FAILED` : "\nALL PASSED");
process.exit(fails ? 1 : 0);
