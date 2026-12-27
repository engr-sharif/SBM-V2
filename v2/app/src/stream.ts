// The stream: fetch what the last frame asked for, and hand it to the engine a
// little at a time.
//
// The engine never waits for data. Each drawn frame it says what it would use
// if it had it, most wanted first; this fetches a few of those at once, and
// what has arrived is uploaded at the START of a later frame under a time
// budget, so a burst of arrivals cannot make a frame late.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Transport } from "./pack.ts";
import { LoadError, once, type Kind, type Trouble } from "./load.ts";

const MAX_IN_FLIGHT = 8;
/** Asking for a file takes the page most of a millisecond: so many are begun in one frame of a movement, and the rest in the next. */
const PER_FRAME = 3;
/** How long something that failed waits before it is asked for again: longer each time, and never for ever. */
const WAITS_MS = [1500, 4000, 10_000, 20_000, 40_000];
/** A failure is put right by itself, or it is said: how many times in a row it has to happen to be said. */
const SAID_AFTER = 2;
/** So many failures of the connection in a row, and nothing more is asked for until the first of them is due again. */
const DOWN_AFTER = 3;

type Arrived = { key: string; bytes: Uint8Array; chunk?: true } | { key: string; bitmap: ImageBitmap } | { key: string; picture: ImageBitmap[]; chunk: true };

/** A chunk that is not a tile of a pyramid: the catalog, a layer's geometry, the table of trees, the buildings' mesh, the fences and the poles, the holes' columns, what the laboratory found down them, a surface under the ground, a design's file. */
const isChunk = (key: string) => key === "catalog" || key.startsWith("v/") || key.startsWith("t/") || key.startsWith("s/") || key.startsWith("r/") || key.startsWith("c/") || key.startsWith("d/") || key.startsWith("m/") || key.startsWith("g/");
/** A layer's picture: a drawing sheet that lies on the ground. */
const isPicture = (key: string) => key.startsWith("i/");

export class Stream {
  readonly net = { files: 0, bytes: 0 };
  /** Keys fetched or being fetched and not yet given to the engine; and how many are still on the wire. */
  private flying = new Set<string>();
  private fetching = 0;
  /** What was asked for and did not come: when it is asked for again, how often it has failed, and what of. */
  private failed = new Map<string, { until: number; tries: number; kind: Kind }>();
  private waker: ReturnType<typeof setTimeout> | undefined;
  /** Failures of the connection since anything last came. */
  private downs = 0;
  /** Nothing is asked for until then; and how many times running it has been put off. */
  private hold = 0;
  private holds = 0;
  private ready: Arrived[] = [];
  /** Called when a layer's geometry (or the catalog) has gone in. */
  onLayers: () => void = () => {};
  /** Called when what did not load is no longer what it was. */
  onTrouble: () => void = () => {};

  private engine: Engine;
  private transport: Transport;
  /** The pack's layers that are heights; every other layer is pictures. */
  private heights: ReadonlySet<string>;
  /** Ask for a frame: something arrived. */
  private kick: () => void;

  constructor(engine: Engine, transport: Transport, heights: ReadonlySet<string>, kick: () => void) {
    this.engine = engine;
    this.transport = transport;
    this.heights = heights;
    this.kick = kick;
  }

  get inFlight(): number {
    return this.fetching;
  }
  get waiting(): number {
    return this.ready.length;
  }

  /** Chunks the page has in place of the pack's: a layer worked out again has attributes of its own. */
  private own = new Map<string, Uint8Array>();
  /** Put bytes in the place of a chunk of the pack, or (null) let the pack's own back. */
  replace(key: string, bytes: Uint8Array | null): void {
    if (bytes) this.own.set(key, bytes); else this.own.delete(key);
    this.parsed.forget(key);
  }

  private parsed = once(async (key: string): Promise<unknown> => {
    const bytes = await this.fetchChunk(key);
    if (!bytes) return null;
    try { return JSON.parse(new TextDecoder().decode(bytes)); } catch { throw new LoadError("spoiled"); }
  });
  /** A chunk that is a table of something, read once for everyone who asks for it: null where the pack has none, a
   *  `LoadError` where it did not come — and then it is asked for again the next time. */
  json<T>(key: string): Promise<T | null> { return this.parsed.get(key) as Promise<T | null>; }

  /** Fetch a chunk the engine does not ask for itself (a layer's attributes), by its pack key. */
  async fetchChunk(key: string): Promise<Uint8Array | null> {
    const mine = this.own.get(key);
    if (mine) return mine;
    const name = this.engine.chunk_name(key);
    if (!name) return null;
    const bytes = await this.transport.get(name);
    this.net.files++;
    this.net.bytes += bytes.length;
    return bytes;
  }

  /** A chunk in hand (the boot bundle's): decode and queue it like any other. */
  async take(key: string, bytes: Uint8Array): Promise<void> {
    if (isChunk(key)) this.ready.push({ key, bytes, chunk: true });
    else if (isPicture(key)) this.ready.push({ key, picture: await decodePicture(bytes), chunk: true });
    else if (this.heights.has(key.slice(0, key.indexOf("/")))) this.ready.push({ key, bytes });
    else this.ready.push({ key, bitmap: await decode(bytes) });
  }

  /** More was asked for by the last frame than one frame begins: the next one, drawn or not, goes on with it. */
  owes = false;
  /** After a drawn frame: start fetching what it asked for. */
  request(): void {
    this.owes = false;
    if (this.fetching >= MAX_IN_FLIGHT) return;
    const now = performance.now();
    const wanted = this.engine.wanted();
    if (this.failed.size) {
      // what failed and is wanted no longer (its layer put away, the view gone elsewhere) is no trouble to anyone
      const still = new Set(wanted.map(w => w.slice(0, w.indexOf(" "))));
      let gone = 0;
      for (const key of [...this.failed.keys()]) if (!still.has(key) && !this.flying.has(key)) { this.failed.delete(key); gone++; }
      if (gone) this.onTrouble();
    }
    if (this.hold > now) { this.wake(); return; }
    let begun = 0;
    const most = this.engine.calm() ? MAX_IN_FLIGHT : PER_FRAME;
    for (const w of wanted) {
      if (this.fetching >= MAX_IN_FLIGHT) break;
      // (something more is due at the next frame, which this asks for: a view at rest may have none of its own)
      if (begun >= most) { this.owes = true; this.kick(); break; }
      const cut = w.indexOf(" ");
      const key = w.slice(0, cut);
      if (this.flying.has(key) || (this.failed.get(key)?.until ?? 0) > now) continue;
      this.flying.add(key);
      this.fetching++;
      begun++;
      void this.fetch(key, w.slice(cut + 1));
    }
    this.wake();
  }

  /** Ask again for all that did not load, now. */
  again(): void {
    for (const f of this.failed.values()) f.until = 0;
    this.hold = this.holds = this.downs = 0;
    this.request();
  }

  /** What of the view did not load, and has not put itself right. */
  trouble(): Trouble {
    const bad = [...this.failed].filter(([, f]) => f.tries >= SAID_AFTER);
    const layers = bad.filter(([key]) => isChunk(key) || isPicture(key)).length;
    const off = typeof navigator !== "undefined" && navigator.onLine === false;
    return { layers, ground: bad.length - layers, away: bad.length > 0 && (off || bad.every(([, f]) => f.kind === "away")) };
  }

  /** A view at rest draws no frame, and it is a drawn frame that asks: so when a wait ends, this asks. */
  private wake(): void {
    clearTimeout(this.waker);
    if (!this.failed.size) return;
    const now = performance.now();
    const due = Math.max(this.hold, Math.min(...[...this.failed].filter(([key]) => !this.flying.has(key)).map(([, f]) => f.until)));
    if (Number.isFinite(due)) this.waker = setTimeout(() => this.request(), Math.max(0, due - now) + 5);
  }

  private fault(key: string, e: unknown): void {
    const kind = e instanceof LoadError ? e.kind : "spoiled";
    const tries = (this.failed.get(key)?.tries ?? 0) + 1;
    const wait = WAITS_MS[Math.min(tries, WAITS_MS.length) - 1]!;
    this.failed.set(key, { until: performance.now() + wait, tries, kind });
    this.flying.delete(key);
    if (kind === "away" && ++this.downs >= DOWN_AFTER && this.hold <= performance.now()) this.hold = performance.now() + WAITS_MS[Math.min(this.holds++, WAITS_MS.length - 1)]!;
    this.wake();
    this.onTrouble();
  }
  /** Something came: the connection is there. If it had been gone, what failed for the want of it is due now. */
  private came(): void {
    if (this.downs >= DOWN_AFTER) for (const f of this.failed.values()) if (f.kind === "away") f.until = 0;
    this.hold = this.holds = this.downs = 0;
  }

  private async fetch(key: string, name: string): Promise<void> {
    try {
      const bytes = await this.transport.get(name);
      this.net.files++;
      this.net.bytes += bytes.length;
      await this.take(key, bytes);
      this.fetching--;
      this.came();
    } catch (e) {
      this.fetching--;
      this.fault(key, e);
    }
    // a frame that finds nothing new is not drawn, and so asks for nothing: what else is due is asked for here
    if (this.failed.size) this.request();
    // what has arrived stays "in flight" until the engine has it (`feed`): the
    // engine goes on asking for it until then, and it must not be fetched twice
    this.kick();
  }

  /** Before a frame: upload what has arrived, for at most `budgetMs`. True if anything went in.
   *  A tile goes in in a millisecond; a layer's geometry can take a hundred, so it
   *  waits for a moment when the view is at rest (`Engine.calm`) — a late frame is
   *  only seen while something moves. */
  feed(budgetMs: number): boolean {
    const t0 = performance.now();
    let fed = false;
    const calm = this.engine.calm(), resting = this.engine.resting();
    const held: Arrived[] = [];
    while (this.ready.length) {
      const a = this.ready.shift()!;
      // (what the ground is, and which way its roads run, is a twentieth of a second's work that nobody is waiting for)
      if ("chunk" in a && a.key !== "catalog" && (!calm || (!resting && a.key.startsWith("r/")))) { held.push(a); continue; }
      this.flying.delete(a.key);
      const [layer, z, x, y] = a.key.split("/") as [string, string, string, string];
      try {
        if ("picture" in a) this.engine.put_picture(a.key, a.picture);
        else if ("chunk" in a) this.engine.put_chunk(a.key, a.bytes);
        else if ("bytes" in a) this.engine.put_height(layer, a.bytes);
        else this.engine.put_image(layer, Number(z), Number(x), Number(y), a.bitmap);
      } catch (e) {
        // bytes the engine cannot read did not arrive whole: they are asked for again, like any that did not come
        // (an engine that has itself given out is another matter, and is told as it was)
        if (e instanceof WebAssembly.RuntimeError) throw e;
        this.fault(a.key, new LoadError("spoiled"));
        continue;
      }
      if (this.failed.delete(a.key)) this.onTrouble();
      if ("chunk" in a) this.onLayers();
      fed = true;
      if (performance.now() - t0 > budgetMs) break;
    }
    this.ready.unshift(...held);
    return fed;
  }
}

function decode(bytes: Uint8Array): Promise<ImageBitmap> {
  return createImageBitmap(new Blob([bytes as BlobPart], { type: "image/jpeg" }), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
}

/** A picture and each smaller copy of it, largest first, down to a few pixels: what the
 *  engine filters between when the picture is seen from far off.
 *
 *  Each is handed over with its colour already multiplied by its alpha, so that a
 *  transparent edge takes no colour from the nothing beside it when it is filtered. That
 *  is done HERE, to the numbers: a bitmap the browser itself calls premultiplied is one
 *  WebGL2 will not take and WebGPU would quietly undo, so the engine is given a plain
 *  bitmap whose numbers are the premultiplied ones. */
async function decodePicture(bytes: Uint8Array): Promise<ImageBitmap[]> {
  const plain = { premultiplyAlpha: "none", colorSpaceConversion: "none" } as const;
  let from = await createImageBitmap(new Blob([bytes as BlobPart], { type: "image/png" }), { colorSpaceConversion: "none" });
  const [w, h] = [from.width, from.height];
  const g = new OffscreenCanvas(w, h).getContext("2d", { willReadFrequently: true })!;
  g.imageSmoothingQuality = "high";
  const out: ImageBitmap[] = [];
  for (let k = 0; k < 12; k++) {
    const [lw, lh] = [Math.max(1, w >> k), Math.max(1, h >> k)];
    // each level from the one before it: a halving at a time is the average a smaller copy should be
    g.clearRect(0, 0, lw, lh);
    g.drawImage(from, 0, 0, lw, lh);
    from.close();
    const img = g.getImageData(0, 0, lw, lh);
    from = await createImageBitmap(img, plain);
    const d = img.data;
    for (let i = 0; i < d.length; i += 4) {
      const a = d[i + 3]!;
      if (a === 255) continue;
      d[i] = (d[i]! * a + 127) / 255;
      d[i + 1] = (d[i + 1]! * a + 127) / 255;
      d[i + 2] = (d[i + 2]! * a + 127) / 255;
    }
    out.push(await createImageBitmap(img, plain));
    if (lw <= 4 || lh <= 4) break;
  }
  from.close();
  return out;
}
