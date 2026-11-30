// The stream: fetch what the last frame asked for, and hand it to the engine a
// little at a time.
//
// The engine never waits for data. Each drawn frame it says what it would use
// if it had it, most wanted first; this fetches a few of those at once, and
// what has arrived is uploaded at the START of a later frame under a time
// budget, so a burst of arrivals cannot make a frame late.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Transport } from "./pack.ts";

const MAX_IN_FLIGHT = 8;
const RETRY_AFTER_MS = 8000;

type Arrived = { key: string; bytes: Uint8Array; chunk?: true } | { key: string; bitmap: ImageBitmap };

/** A chunk that is not a tile of a pyramid: the catalog, a layer's geometry. */
const isChunk = (key: string) => key === "catalog" || key.startsWith("v/");

export class Stream {
  readonly net = { files: 0, bytes: 0 };
  /** Keys fetched or being fetched and not yet given to the engine; and how many are still on the wire. */
  private flying = new Set<string>();
  private fetching = 0;
  private failed = new Map<string, number>();
  private ready: Arrived[] = [];
  /** Called when a layer's geometry (or the catalog) has gone in. */
  onLayers: () => void = () => {};

  constructor(
    private engine: Engine,
    private transport: Transport,
    /** The pack's layers that are heights; every other layer is pictures. */
    private heights: ReadonlySet<string>,
    /** Ask for a frame: something arrived. */
    private kick: () => void,
  ) {}

  get inFlight(): number {
    return this.fetching;
  }
  get waiting(): number {
    return this.ready.length;
  }

  /** Fetch a chunk the engine does not ask for itself (a layer's attributes), by its pack key. */
  async fetchChunk(key: string): Promise<Uint8Array | null> {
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
    else if (this.heights.has(key.slice(0, key.indexOf("/")))) this.ready.push({ key, bytes });
    else this.ready.push({ key, bitmap: await decode(bytes) });
  }

  /** After a drawn frame: start fetching what it asked for. */
  request(): void {
    if (this.fetching >= MAX_IN_FLIGHT) return;
    const now = performance.now();
    for (const w of this.engine.wanted()) {
      if (this.fetching >= MAX_IN_FLIGHT) break;
      const cut = w.indexOf(" ");
      const key = w.slice(0, cut);
      if (this.flying.has(key) || (this.failed.get(key) ?? 0) > now) continue;
      this.flying.add(key);
      this.fetching++;
      void this.fetch(key, w.slice(cut + 1));
    }
  }

  private async fetch(key: string, name: string): Promise<void> {
    try {
      const bytes = await this.transport.get(name);
      this.net.files++;
      this.net.bytes += bytes.length;
      await this.take(key, bytes);
    } catch {
      this.failed.set(key, performance.now() + RETRY_AFTER_MS);
      this.flying.delete(key);
    }
    this.fetching--;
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
    const calm = this.engine.calm();
    const held: Arrived[] = [];
    while (this.ready.length) {
      const a = this.ready.shift()!;
      if ("chunk" in a && a.key !== "catalog" && !calm) { held.push(a); continue; }
      this.flying.delete(a.key);
      const [layer, z, x, y] = a.key.split("/") as [string, string, string, string];
      if ("chunk" in a) {
        this.engine.put_chunk(a.key, a.bytes);
        this.onLayers();
      } else if ("bytes" in a) this.engine.put_height(layer, a.bytes);
      else this.engine.put_image(layer, Number(z), Number(x), Number(y), a.bitmap);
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
