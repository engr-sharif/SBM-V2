// Where the data pack comes from.
//
// One pack, two transports. A hosted app fetches chunks over HTTP. A folder
// opened from disk cannot fetch anything, so there each chunk is a script that
// hands its bytes to `__sbpk`: the one way to load data that works over file://.

import { fetchOk, LoadError } from "./load.ts";

export interface Transport {
  readonly kind: "http" | "script";
  boot(): Promise<Uint8Array>;
  get(name: string): Promise<Uint8Array>;
}

export function httpTransport(base: string): Transport {
  const get = async (file: string): Promise<Uint8Array> => (await fetchOk(base + file)).bytes;
  return { kind: "http", boot: () => get("boot.bin"), get: name => get(name + ".bin") };
}

export function fromBase64(b64: string): Uint8Array {
  const s = atob(b64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

type Waiter = { resolve: (b: Uint8Array) => void; reject: (e: Error) => void };

export function scriptTransport(base: string): Transport {
  const waiting = new Map<string, Waiter>();
  (globalThis as { __sbpk?: (name: string, b64: string) => void }).__sbpk = (name, b64) => {
    const w = waiting.get(name);
    if (!w) return;
    waiting.delete(name);
    w.resolve(fromBase64(b64));
  };
  // Chunks are named by their content, so two tiles that are the same picture
  // are one file: a second request while the first is loading shares it.
  const loading = new Map<string, Promise<Uint8Array>>();
  const get = (name: string): Promise<Uint8Array> => {
    const going = loading.get(name);
    if (going) return going;
    const p = new Promise<Uint8Array>((resolve, reject) => {
      const mine: Waiter = { resolve, reject };
      waiting.set(name, mine);
      const s = document.createElement("script");
      s.src = `${base}${name}.js`;
      // (its own asking's and no other's: a chunk asked for again as soon as it came is waited for anew before this
      // script's "loaded" is told, and that one is still to be answered)
      const none = (e: LoadError) => { s.remove(); if (waiting.get(name) === mine) { waiting.delete(name); reject(e); } };
      // (a script that ran and handed nothing over is not what it should be)
      s.onload = () => none(new LoadError("spoiled"));
      s.onerror = () => none(new LoadError("folder"));
      document.head.append(s);
    }).finally(() => loading.delete(name));
    loading.set(name, p);
    return p;
  };
  return { kind: "script", boot: () => get("boot"), get };
}
