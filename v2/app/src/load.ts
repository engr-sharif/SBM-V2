// What everything the page fetches is: loading, here, or failed — and the one
// place that says which.
//
// The rules, for every reader of the network in the page:
//   * a file is asked for with a time limit that grows with its size, and its
//     answer is looked at (a page saying "404" is not a chunk);
//   * a failure is a `LoadError`: it carries what went wrong in plain words. No
//     file's name, no hash and nothing of how the app is built is in them;
//   * a failure is never kept (`once`): what failed is asked for again, and
//     what is shown in its place offers that (`tryAgain`);
//   * a file that is gone because a newer version of the app has been put up is
//     known for that, and said as that.
//
// It touches the page only in `tryAgain`; the rest is held to in node.

/** What went wrong with something that was fetched. */
export type Kind = "away" | "late" | "busy" | "missing" | "newer" | "folder" | "spoiled";

/** That, in words that can stand after a colon or by themselves. */
export function said(kind: Kind, online = typeof navigator === "undefined" || navigator.onLine !== false): string {
  switch (kind) {
    case "away": return online ? "The site could not be reached" : "There is no connection";
    case "late": return "It took too long to arrive";
    case "busy": return "The site answered with an error";
    case "missing": return "The site does not have it";
    case "newer": return "A newer version is out";
    case "folder": return "A file is missing from the app's folder";
    case "spoiled": return "What arrived was not whole";
  }
}

/** Something that was fetched did not come. */
export class LoadError extends Error {
  readonly kind: Kind;
  constructor(kind: Kind) {
    super(said(kind));
    this.name = "LoadError";
    this.kind = kind;
  }
}

/** Words that are about how the app is built, not about what was asked for. */
const INSIDE = /\b[0-9a-f]{12,}\b|\.(bin|wasm|js|json)\b|web ?assembly|wasm|typeerror|is not a function|undefined|unexpected (token|end)|json|failed to fetch|networkerror/i;
/** Why something could not be had, as it may be said to whoever asked for it. */
export function whyOf(e: unknown): string {
  if (e instanceof LoadError) return e.message;
  if (e instanceof SyntaxError) return said("spoiled");
  const text = e instanceof Error ? e.message : String(e ?? "");
  return !text || INSIDE.test(text) ? "It could not be worked out" : text;
}

/** A thing asked for, as what came of it: what it is, or why it is not here. */
export const tried = <T>(p: Promise<T>): Promise<{ v: T | null; why: string }> => p.then(v => ({ v, why: "" }), (e: unknown) => ({ v: null, why: whyOf(e) }));

/** Things asked for by name and kept once they are here. Two askers share one asking; a failure is forgotten as it is told. */
export function once<T>(read: (key: string) => Promise<T>): { get(key: string): Promise<T>; forget(key?: string): void } {
  const kept = new Map<string, Promise<T>>();
  return {
    get(key) {
      const had = kept.get(key);
      if (had) return had;
      const p = read(key);
      kept.set(key, p);
      p.catch(() => { if (kept.get(key) === p) kept.delete(key); });
      return p;
    },
    forget(key) { if (key === undefined) kept.clear(); else kept.delete(key); },
  };
}

/** Ask again, after a wait each time, for what can be asked again: the last failure is the one told. */
export async function insist<T>(ask: () => Promise<T>, waits: readonly number[] = [800, 2500, 6000], again: () => void = () => {}): Promise<T> {
  for (let k = 0; ; k++) {
    try { return await ask(); } catch (e) {
      // (a newer version is not waited for, nor a file that is not in a folder)
      if (!(e instanceof LoadError) || e.kind === "newer" || e.kind === "folder" || k >= waits.length) throw e;
      await new Promise(r => setTimeout(r, waits[k]!));
      again();
    }
  }
}

// ---- asking -------------------------------------------------------------------

/** How long the first word of an answer may take, and how slowly the rest may come (bytes a second). */
export const FIRST_MS = 20_000, SLOWEST = 16_000;
/** How long a file of `bytes` is waited for; twice as long each time it has already been too late. */
export const limitFor = (bytes: number, late = 0): number => (FIRST_MS + (Math.max(0, bytes) / SLOWEST) * 1000) * 2 ** Math.min(3, late);
/** The files that were too long in coming, and how many times: a slow line is given longer, not asked for ever. */
const lates = new Map<string, number>();

/** An answer that is good, its body still coming; `read` reads it, inside the time its size is given. */
async function ask<T>(url: string, init: RequestInit, read: (r: Response) => Promise<T>): Promise<T> {
  const stop = new AbortController(), late = lates.get(url) ?? 0;
  let out = false, timer: ReturnType<typeof setTimeout> | undefined;
  const wait = (bytes: number) => { clearTimeout(timer); timer = setTimeout(() => { out = true; stop.abort(); }, limitFor(bytes, late)); };
  wait(0);
  try {
    const r = await fetch(url, { ...init, signal: stop.signal });
    // (a page in place of a file: the host's own "not found", or a network that wants signing in to)
    const page = /text\/html/i.test(r.headers.get("content-type") ?? "") && !/(\/|\.html?)$/.test(url.split(/[?#]/)[0]!);
    if (!r.ok || page) {
      void r.body?.cancel().catch(() => {});
      const gone = r.status === 404 || r.status === 410;
      if ((gone || page) && (await newer())) throw new LoadError("newer");
      throw new LoadError(gone ? "missing" : "busy");
    }
    wait(Number(r.headers.get("content-length")) || 0);
    const got = await read(r);
    lates.delete(url);
    return got;
  } catch (e) {
    if (e instanceof LoadError) throw e;
    if (out) { lates.set(url, late + 1); throw new LoadError("late"); }
    // a request that fails, or a body that stops half way, is a TypeError or an abort; anything else is the reader's own
    if (e instanceof TypeError || (e as { name?: string })?.name === "AbortError") throw new LoadError("away");
    throw e;
  } finally { clearTimeout(timer); }
}

/** A file, whole: its bytes and what the host says it is. */
export const fetchOk = (url: string, init: RequestInit = {}): Promise<{ bytes: Uint8Array; type: string }> =>
  ask(url, init, async r => ({ bytes: new Uint8Array(await r.arrayBuffer()), type: r.headers.get("content-type") ?? "application/octet-stream" }));
/** A file handed on as it comes, to something that reads it itself. */
export const fetchInto = <T>(url: string, into: (r: Response) => Promise<T>): Promise<T> => ask(url, {}, into);

// ---- which version this is -------------------------------------------------------

/** What the build says of itself (`shell.json`): the page's own files, and what the pack's index sums to. */
export type Shell = { built?: string; stamp?: string; boot?: string; files: string[]; bytes?: number };
/** What this page is: the script it runs, and the pack's index it opened with. */
export type Own = { script: string; boot: string };
let own: Own | null = null;
let isOut = false;
let asking: Promise<boolean> | null = null;
const hear = new Set<() => void>();

/** A small sum of some bytes, to tell one pack's index from another's (FNV-1a; the build works out the same). */
export function sumOf(bytes: Uint8Array): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) h = Math.imul(h ^ bytes[i]!, 0x01000193);
  return `${(h >>> 0).toString(16).padStart(8, "0")}-${bytes.length}`;
}
/** Whether a build's account of itself is of the page that is asking. */
export const sameBuild = (s: Shell, me: Own): boolean => s.files.some(f => f.split("/").pop() === me.script) && (!s.boot || s.boot === me.boot);
/** Say what this page is, once it knows. */
export const thisIs = (me: Own | null): void => { own = me; isOut = false; };
export const me = (): Own | null => own;
/** The build's account of itself as the site has it now; null where it cannot be had. */
export async function shellNow(): Promise<Shell | null> {
  try {
    const s = JSON.parse(new TextDecoder().decode((await fetchPlain("./shell.json")))) as Shell;
    return Array.isArray(s?.files) ? s : null;
  } catch { return null; }
}
/** (asked for without the question `ask` puts to a missing file, which is this one) */
async function fetchPlain(url: string): Promise<Uint8Array> {
  const stop = new AbortController(), timer = setTimeout(() => stop.abort(), FIRST_MS);
  try {
    const r = await fetch(url, { cache: "no-store", signal: stop.signal });
    if (!r.ok) throw new LoadError("missing");
    return new Uint8Array(await r.arrayBuffer());
  } finally { clearTimeout(timer); }
}
/** Whether a newer version of the app has been put up than the one this page is. Asked of the site when a file turns out to be gone. */
export function newer(): Promise<boolean> {
  if (isOut || !own) return Promise.resolve(isOut);
  const me = own;
  return (asking ??= (async () => {
    const s = await shellNow();
    if (s && !sameBuild(s, me)) { isOut = true; for (const f of hear) f(); }
    return isOut;
  })().finally(() => { asking = null; }));
}
/** Whether it is known that one has. */
export const outdated = (): boolean => isOut;
/** Called when that becomes known. */
export const onNewer = (f: () => void): void => { hear.add(f); };

// ---- saying it ----------------------------------------------------------------------

/** What of the view did not load: how many layers, whether any of the ground, and whether it is the connection that is wrong. */
export type Trouble = { layers: number; ground: number; away: boolean };
/** The one line at the foot of the page, and what its button does. */
export function footLine(t: Trouble, out: boolean): { text: string; act: "reload" | "again" | null } {
  if (out) return { text: "A newer version is out", act: "reload" };
  const n = t.layers + t.ground;
  if (!n) return { text: "", act: null };
  if (t.away) return { text: `Offline · ${n} ${n === 1 ? "thing" : "things"} waiting`, act: "again" };
  const layers = t.layers ? `${t.layers} ${t.layers === 1 ? "layer" : "layers"}` : "";
  const ground = t.ground ? "part of the ground" : "";
  const all = [layers, ground].filter(Boolean).join(" and ");
  return { text: `${all.charAt(0).toUpperCase()}${all.slice(1)} did not load`, act: "again" };
}

/** What stands where a thing that did not load would have: what it is, why, and Try again. */
export function tryAgain(what: string, why: string, again: () => unknown): HTMLElement {
  const p = document.createElement("p");
  p.className = "failed";
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = "Try again";
  b.onclick = async e => {
    e.stopPropagation();
    b.disabled = true;
    try { await again(); } finally { b.disabled = false; }
  };
  p.append(`${what}: ${why}. `.replace(/\.\. $/, ". "), b);
  return p;
}
/** Several things of one card or drawing that did not load, as they are listed. */
export const listOf = (things: string[]): string => (things.length < 2 ? things.join("") : `${things.slice(0, -1).join(", ")} and ${things[things.length - 1]}`);

// ---- a page that could not start ---------------------------------------------------------

/** The view has nothing to draw with. */
export class NoGraphics extends Error {}
export type Cause = { title: string; text: string; defaults: boolean };
/** What to say of a start that failed: which of three it was — the network, the graphics, or the app itself. */
export function causeOf(e: unknown): Cause {
  if (e instanceof LoadError) {
    if (e.kind === "newer") return { title: "A newer version is out", text: "This page is of the one before it, whose files are gone.", defaults: false };
    return { title: "The site did not load", text: `${e.message}. What you have made is kept on this device.`, defaults: false };
  }
  if (e instanceof NoGraphics) return { title: "The view could not start", text: "It needs WebGL2 or WebGPU. Any browser from 2018 on has one; a locked-down or very old one may not, nor one whose graphics are switched off.", defaults: false };
  return { title: "The view could not start", text: "Something in the app stopped as it opened. What you have made is kept on this device. If it stops the same way again, it can be started with its settings as they first were.", defaults: true };
}
/** The page's own settings, of all that is stored: never what was made, nor the views saved by name, nor anything of the gate's. */
export const settingsOf = (keys: string[]): string[] => keys.filter(k => k.startsWith("sbv2.") && !/^sbv2\.(work|views)\./.test(k));
