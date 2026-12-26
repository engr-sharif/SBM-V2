// The work, kept. What the user makes is written down as it is made, in the browser's own database: it has room for
// a field day's photographs, where the small store it used to be in had room for a dozen. The last versions are kept
// too, so a morning's work cleared by mistake is there in the afternoon. A write that fails is said, and goes on being
// said until one succeeds.
//
// Two tabs on one device are two views of the same work: a tab that hears another has written reads it again.
//
// Nothing here knows what the work is: it is text, with when it was written.

export type Kept = { text: string; at: number };
/** A version that can be gone back to: when it was written, and how many things were in it. */
export type Version = { at: number; n: number };
export type State = "kept" | "failed";

/** Where the work is written. The browser's database, or (where there is none: a private window) the small store. */
export interface Shelf {
  get(key: string): Promise<Kept | null>;
  put(key: string, k: Kept): Promise<void>;
  drop(key: string): Promise<void>;
  keys(): Promise<string[]>;
}

const NOW = "now";
const V = "v:";
/** A version is laid down when this long has passed since the last, or when much was taken away at once. */
const EVERY_MS = 3 * 60 * 1000;
const MOST = 20;

/** Of what is on the shelf and what is in the small store, the one written last. */
export function latest(a: Kept | null, b: Kept | null): Kept | null {
  if (!a || !b) return a ?? b;
  return b.at > a.at ? b : a;
}

/** Whether a version is laid down before this write: the first, one after a while, or one before much is lost. */
export function layDown(last: number, now: number, before: number, after: number): boolean {
  if (!before) return false;
  return now - last >= EVERY_MS || after === 0 || after < before * 0.7;
}

/** The versions to let go of: the oldest beyond how many are kept. */
export const tooMany = (keys: readonly string[]): string[] => keys.filter(k => k.startsWith(V)).sort((a, b) => Number(b.slice(2)) - Number(a.slice(2))).slice(MOST);

/** How many things a session's text holds, without reading it all. */
export function countOf(text: string): number {
  try {
    const v = JSON.parse(text) as unknown[] | { features?: unknown[]; layers?: unknown[] };
    return Array.isArray(v) ? v.length : (v.features?.length ?? 0) + (v.layers?.length ?? 0);
  } catch { return 0; }
}

export function database(name = "sbv2"): Shelf | null {
  if (typeof indexedDB === "undefined") return null;
  let db: Promise<IDBDatabase> | null = null;
  const open = () => db ??= new Promise<IDBDatabase>((yes, no) => {
    const r = indexedDB.open(name, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("work"); };
    r.onsuccess = () => { r.result.onclose = () => { db = null; }; yes(r.result); };
    r.onerror = () => { db = null; no(r.error ?? new Error("the browser's database did not open")); };
    r.onblocked = () => { db = null; no(new Error("the browser's database is held by another tab")); };
  });
  const ask = async <T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
    const d = await open();
    return new Promise<T>((yes, no) => {
      const t = d.transaction("work", mode), r = f(t.objectStore("work"));
      // (a write is done when its transaction is, not when it was asked for: a full disk is found out at the end)
      if (mode === "readwrite") t.oncomplete = () => yes(r.result); else r.onsuccess = () => yes(r.result);
      t.onabort = t.onerror = () => no(t.error ?? r.error ?? new Error("the browser's database refused"));
    });
  };
  return {
    get: async k => (await ask<Kept | undefined>("readonly", s => s.get(k) as IDBRequest<Kept | undefined>)) ?? null,
    put: async (k, v) => { await ask("readwrite", s => s.put(v, k)); },
    drop: async k => { await ask("readwrite", s => s.delete(k)); },
    keys: async () => (await ask("readonly", s => s.getAllKeys())).map(String),
  };
}

/** The small store: the text, and when it was written (0: written before that was noted). */
export interface Small { get(): Kept | null; put(k: Kept): void; drop(): void }

export interface Keep {
  /** Write what is here now. Quick changes one after another are one write, of the last. */
  save(text: string): void;
  /** What was here last, once it has been read; `null` when there was nothing. */
  first: Promise<Kept | null>;
  versions(): Promise<Version[]>;
  version(at: number): Promise<string | null>;
  readonly state: State;
  readonly at: number;
}

/**
 * `small` is the small store under one key: written at once (it survives a tab closed in the same breath) as long as the
 * text is small enough for it. `said` hears a change between kept and failed. `other` hears that another tab has written.
 */
export function keeper(o: { shelf: Shelf | null; small: Small; said: (s: State, why: string) => void; other: (text: string) => void; now?: () => number; channel?: BroadcastChannel | null }): Keep {
  const now = o.now ?? Date.now;
  let state: State = "kept", at = 0, laid = 0, was = "", busy = false;
  let next: Kept | null = null, inSmall = false, last = 0;
  const change = (s: State, why = "") => { if (s !== state || s === "failed") { state = s; o.said(s, why); } };
  const writeSmall = (k: Kept): boolean => {
    // (a text it has no room for is not left there half true: an old one would be taken for the latest)
    try { if (k.text.length > 1_500_000) throw new Error("large"); o.small.put(k); return true; } catch { try { o.small.drop(); } catch { /* it cannot be reached at all */ } return false; }
  };
  const run = async () => {
    if (busy) return;
    busy = true;
    while (next) {
      const k = next, small = inSmall;
      next = null;
      try {
        if (!o.shelf) throw new Error("no database");
        const [before, after] = [countOf(was), countOf(k.text)];
        if (was && was !== k.text && layDown(laid, k.at, before, after)) {
          await o.shelf.put(V + at, { text: was, at });
          laid = k.at;
          for (const old of tooMany(await o.shelf.keys())) await o.shelf.drop(old);
        }
        await o.shelf.put(NOW, k);
        change("kept");
      } catch (e) {
        if (small) change("kept"); else change("failed", e instanceof Error ? e.message : String(e));
      }
      was = k.text;
      at = k.at;
      o.channel?.postMessage(k.at);
    }
    busy = false;
  };
  const read = async (): Promise<Kept | null> => {
    let small: Kept | null = null;
    try { small = o.small.get(); } catch { /* it cannot be read */ }
    let big: Kept | null = null;
    try { big = (await o.shelf?.get(NOW)) ?? null; } catch { /* the small store is what there is */ }
    return latest(big, small);
  };
  if (o.channel) o.channel.onmessage = e => {
    if (typeof e.data !== "number" || e.data <= at || next || busy) return;
    void read().then(k => { if (k && k.at > at && !next && !busy) { was = k.text; at = k.at; o.other(k.text); } });
  };
  const first = read().then(k => {
    if (k && !at) { was = k.text; at = k.at; }
    void o.shelf?.keys().then(ks => { laid = Math.max(laid, 0, ...ks.filter(x => x.startsWith(V)).map(x => Number(x.slice(2)))); }, () => { /* none can be read */ });
    return k;
  });
  return {
    // (the small store at once: a page closed while the database is still at the last write has this one all the same)
    save(text) { next = { text, at: Math.max(now(), at + 1, last + 1) }; last = next.at; inSmall = writeSmall(next); void run(); },
    first,
    async versions() {
      const out: Version[] = [];
      try {
        for (const k of (await o.shelf?.keys() ?? []).filter(x => x.startsWith(V))) { const v = await o.shelf!.get(k); if (v) out.push({ at: v.at, n: countOf(v.text) }); }
      } catch { /* none can be read */ }
      return out.sort((a, b) => b.at - a.at);
    },
    async version(t) { try { return (await o.shelf?.get(V + t))?.text ?? null; } catch { return null; } },
    get state() { return state; },
    get at() { return at; },
  };
}
