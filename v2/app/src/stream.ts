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

type Arrived = { key: string; bytes: Uint8Array } | { key: string; bitmap: ImageBitmap };

export class Stream {
  readonly net = { files: 0, bytes: 0 };
  private flying = new Set<string>();
  private failed = new Map<string, number>();
  private ready: Arrived[] = [];

  constructor(
    private engine: Engine,
    private transport: Transport,
    /** The pack's layers that are heights; every other layer is pictures. */
    private heights: ReadonlySet<string>,
    /** Ask for a frame: something arrived. */
    private kick: () => void,
  ) {}

  get inFlight(): number {
    return this.flying.size;
  }
  get waiting(): number {
    return this.ready.length;
  }

  /** A chunk in hand (the boot bundle's): decode and queue it like any other. */
  async take(key: string, bytes: Uint8Array): Promise<void> {
    if (this.heights.has(key.slice(0, key.indexOf("/")))) this.ready.push({ key, bytes });
    else this.ready.push({ key, bitmap: await decode(bytes) });
  }

  /** After a drawn frame: start fetching what it asked for. */
  request(): void {
    if (this.flying.size >= MAX_IN_FLIGHT) return;
    const now = performance.now();
    for (const w of this.engine.wanted()) {
      if (this.flying.size >= MAX_IN_FLIGHT) break;
      const cut = w.indexOf(" ");
      const key = w.slice(0, cut);
      if (this.flying.has(key) || (this.failed.get(key) ?? 0) > now) continue;
      this.flying.add(key);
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
    }
    this.flying.delete(key);
    this.kick();
  }

  /** Before a frame: upload what has arrived, for at most `budgetMs`. True if anything went in. */
  feed(budgetMs: number): boolean {
    const t0 = performance.now();
    let fed = false;
    while (this.ready.length) {
      const a = this.ready.shift()!;
      const [layer, z, x, y] = a.key.split("/") as [string, string, string, string];
      if ("bytes" in a) this.engine.put_height(layer, a.bytes);
      else this.engine.put_image(layer, Number(z), Number(x), Number(y), a.bitmap);
      fed = true;
      if (performance.now() - t0 > budgetMs) break;
    }
    return fed;
  }
}

function decode(bytes: Uint8Array): Promise<ImageBitmap> {
  return createImageBitmap(new Blob([bytes as BlobPart], { type: "image/jpeg" }), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
}
