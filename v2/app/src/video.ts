// The view as a video: a tour, or the view turning once, drawn picture by
// picture and saved as a file.
//
// Where the browser will encode pictures for a page (WebCodecs) the film is
// made at its own pace and not the machine's: each picture is a thirtieth of a
// second on from the last, is drawn when every tile it needs is in, and is
// encoded when it is finished. A machine that takes a second to a picture makes
// the same film as one that takes ten milliseconds. H.264 in an MP4 where it is
// to be had, since that is what every player and every slide deck opens; else
// VP9 or VP8 in a WebM. Where the browser only records what is on a canvas as it
// happens (MediaRecorder), it is recorded as it happens. Where it does neither,
// that is said.
//
// Every picture is signed in its corner as a saved picture is, by the same hand
// (`o.sign`), and carries what the tour says over it.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { type Film, type Shot, mp4, webm } from "./mux.ts";

export const FPS = 30;
/** Pictures' sizes: a film is as wide as a screen it will be shown on, whatever the window is. */
export const SIZES: Record<string, [number, number]> = { "1080p": [1920, 1080], "720p": [1280, 720] };
/** A picture waits this long for what it needs before it is taken as it is, ms. */
const PATIENCE = 8000;

export type Shoot = {
  size: [number, number];
  seconds: number;
  /** Put the view where it is at `t` seconds. */
  at(t: number): void;
  /** Draw on a finished picture: what is said over it, whose it is. `k` is its pixels to one of the page's. */
  sign(g: CanvasRenderingContext2D, w: number, h: number, t: number): void;
  /** How it is going: seconds of it done, and about how many are left to wait. */
  told(done: number, left: number): void;
};
export type Shot2 = { blob: Blob; kind: "mp4" | "webm"; how: string };
export type Studio = { canvas: HTMLCanvasElement; engine: Engine; stream: Stream; /** Take the view from the page's own loop, or give it back at the page's own size. */ hold(on: boolean): void };

type Codec = { config: VideoEncoderConfig; kind: "mp4" | "webm"; id: "avc" | "V_VP9" | "V_VP8"; how: string };

/** What the browser will encode at this size, the best first. */
export async function codecFor(w: number, h: number): Promise<Codec | null> {
  if (typeof VideoEncoder === "undefined" || typeof VideoFrame === "undefined") return null;
  // about a tenth of a bit to a pixel: a photograph moving slowly, and thin lines over it
  const base = { width: w, height: h, framerate: FPS, bitrate: Math.round(w * h * FPS * 0.16), latencyMode: "quality" as const };
  const tries: Codec[] = [
    ...["avc1.640033", "avc1.640028", "avc1.4d0028", "avc1.42002a"].map((codec): Codec => ({ config: { ...base, codec, avc: { format: "avc" } }, kind: "mp4", id: "avc", how: "H.264" })),
    { config: { ...base, codec: "vp09.00.41.08" }, kind: "webm", id: "V_VP9", how: "VP9" },
    { config: { ...base, codec: "vp8" }, kind: "webm", id: "V_VP8", how: "VP8" },
  ];
  for (const t of tries) try { if ((await VideoEncoder.isConfigSupported(t.config)).supported) return t; } catch { /* not that one */ }
  return null;
}
const RECORDS = ["video/mp4;codecs=avc1.640028", "video/mp4;codecs=avc1", "video/mp4", "video/webm;codecs=vp9", "video/webm;codecs=vp8", "video/webm"];
const recorded = (): string => (typeof MediaRecorder === "undefined" || typeof HTMLCanvasElement.prototype.captureStream !== "function" ? "" : RECORDS.find(t => MediaRecorder.isTypeSupported(t)) ?? "");

/** Whether this browser can save a video at all. */
export const films = (): boolean => (typeof VideoEncoder !== "undefined" && typeof VideoFrame !== "undefined") || recorded() !== "";

/** Let the page breathe, without a timer's four milliseconds (or a hidden tab's thousand). */
const breath = (() => { const c = new MessageChannel(); let next: (() => void)[] = []; c.port1.onmessage = () => { const n = next; next = []; for (const f of n) f(); }; return () => new Promise<void>(r => { next.push(r); c.port2.postMessage(0); }); })();

/** Make the film. Null if it was called off; throws, in words, if it cannot be made. `off()` says it has been called off. */
export async function shoot(st: Studio, o: Shoot, off: () => boolean, realtime = false): Promise<Shot2 | null> {
  const { canvas, engine, stream } = st;
  const [w, h] = o.size;
  const codec = realtime ? null : await codecFor(w, h);
  const mime = codec ? "" : recorded();
  if (!codec && !mime) throw new Error("This browser cannot save a video. A current Chrome, Edge, Firefox or Safari can.");
  const film = document.createElement("canvas");
  film.width = w;
  film.height = h;
  const samples = (JSON.parse(engine.quality()) as { stills: number }).stills;
  // (where the graphics are software's, a picture kept with them is fetched back for the encoder through all that is
  // waiting to be drawn: it is kept in memory there)
  const g = film.getContext("2d", { alpha: false, willReadFrequently: samples === 1 })!;
  const ratio = canvas.width / Math.max(1, canvas.clientWidth);
  st.hold(true);
  const began = performance.now();
  // the page's clock goes on from where it is, a picture at a time
  const clock = performance.now();
  try {
    canvas.width = w;
    canvas.height = h;
    // (names and lines are the size they are on this screen, on a view of the film's own size)
    engine.resize(w / ratio, h / ratio, ratio);
    // no panel stands over a film
    engine.set_obstacles(new Float32Array());
    engine.set_stills(samples > 1 ? 4 : 1);
    /** `ready`: the view as it is was drawn a moment ago, in this same turn of the page's. */
    const draw = (t: number, now: number, ready = false) => {
      // (moving water is never at rest: there is one picture of it at a time)
      if (engine.flowing()) { if (!ready) { engine.redraw(); engine.frame(now); } } else if (!ready || samples > 1) engine.finish(now, 1);
      g.drawImage(canvas, 0, 0, w, h);
      o.sign(g, w, h, t);
    };
    const told = (t: number) => { const spent = (performance.now() - began) / 1000; o.told(t, t > 0.4 ? (spent / t) * (o.seconds - t) : NaN); };
    if (codec) {
      const n = Math.max(1, Math.round(o.seconds * FPS)), shots: Shot[] = [];
      let avcC: Uint8Array | undefined, bad = "";
      const enc = new VideoEncoder({
        output: (c, meta) => {
          const data = new Uint8Array(c.byteLength);
          c.copyTo(data);
          shots.push({ data, at: c.timestamp, key: c.type === "key" });
          const d = meta?.decoderConfig?.description;
          if (d && !avcC) avcC = d instanceof ArrayBuffer ? new Uint8Array(d.slice(0)) : new Uint8Array((d as ArrayBufferView).buffer.slice((d as ArrayBufferView).byteOffset, (d as ArrayBufferView).byteOffset + (d as ArrayBufferView).byteLength) as ArrayBuffer);
        },
        error: e => { bad = e.message; },
      });
      try {
        enc.configure(codec.config);
        for (let i = 0; i < n; i++) {
          const t = i / FPS, now = clock + t * 1000, t0 = performance.now();
          o.at(t);
          let ready = false, again = false;
          // what this picture needs that is not here is waited for: nothing in a film sharpens as one looks at it
          for (let round = 0; ; round++) {
            const s = engine.frame(now);
            stream.request();
            if (!s[8] && !s[10] && !stream.inFlight && !stream.waiting) {
              // (the first picture is of the finest ground there is under it, which has only now come)
              if (i === 0 && !again) { again = true; o.at(0); continue; }
              ready = s[11] === 1;
              break;
            }
            // (nothing is coming that was not there: what is wanted cannot be had, and the picture is taken without it)
            if (off() || bad || round > 24 || performance.now() - t0 > PATIENCE || (!stream.inFlight && !stream.waiting && !s[10])) break;
            // all that this frame asked for is fetched before the next is drawn: on a slow machine it is the drawing that costs
            while (stream.inFlight && !off() && performance.now() - t0 < PATIENCE) { await new Promise(r => setTimeout(r, 4)); stream.request(); }
            stream.feed(Infinity);
            await breath();
          }
          if (off()) return null;
          if (bad) throw new Error(`The browser stopped encoding: ${bad}`);
          draw(t, now, ready);
          const f = new VideoFrame(film, { timestamp: Math.round((i * 1e6) / FPS), duration: Math.round(1e6 / FPS) });
          enc.encode(f, { keyFrame: i % (FPS * 2) === 0 });
          f.close();
          told(t);
          await breath();
          while (enc.encodeQueueSize > 3 && !bad && !off()) await new Promise(r => setTimeout(r, 2));
        }
        await enc.flush();
        if (bad) throw new Error(`The browser stopped encoding: ${bad}`);
      } finally { if (enc.state !== "closed") enc.close(); }
      const f: Film = { width: w, height: h, fps: FPS, shots, avcC };
      const bytes = codec.id === "avc" ? mp4(f) : webm(f, codec.id);
      return { blob: new Blob([bytes as BlobPart], { type: `video/${codec.kind}` }), kind: codec.kind, how: codec.how };
    }
    // as it happens: the machine's own pace is the film's
    const track = film.captureStream(FPS), rec = new MediaRecorder(track, { mimeType: mime, videoBitsPerSecond: Math.round(w * h * FPS * 0.16) });
    const parts: Blob[] = [];
    rec.ondataavailable = e => { if (e.data.size) parts.push(e.data); };
    const over = new Promise<void>((yes, no) => { rec.onstop = () => yes(); rec.onerror = () => no(new Error("The browser stopped recording.")); });
    o.at(0);
    draw(0, clock);
    rec.start(1000);
    const t0 = performance.now();
    for (;;) {
      const now = await new Promise<number>(r => requestAnimationFrame(r)), t = Math.min(o.seconds, Math.max(0, now - t0) / 1000);
      if (off()) { rec.stop(); await over; return null; }
      o.at(t);
      stream.feed(3);
      draw(t, now);
      stream.request();
      o.told(t, o.seconds - t);
      if (t >= o.seconds) break;
    }
    // (on a slow machine the first picture can take as long as the whole film, and the recorder have none of it yet: the
    // last is held before it until it has)
    for (const until = performance.now() + PATIENCE; !parts.length && performance.now() < until && !off();) {
      draw(o.seconds, performance.now());
      await new Promise(r => setTimeout(r, 60));
      rec.requestData();
    }
    rec.stop();
    await over;
    if (off()) return null;
    if (!parts.length) throw new Error("The browser recorded nothing: this machine is too slow for a video.");
    for (const k of track.getTracks()) k.stop();
    const kind = /mp4/.test(mime) ? "mp4" : "webm";
    return { blob: new Blob(parts, { type: `video/${kind}` }), kind, how: "as it happened" };
  } finally {
    engine.set_stills(samples);
    st.hold(false);
  }
}
