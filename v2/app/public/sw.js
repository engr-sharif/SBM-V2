// The offline copy: the hosted app kept on this device, to open with no signal.
//
// Until a copy is asked for this worker answers nothing — every request goes
// to the network as if it were not here. Once one is kept:
//
//   a chunk of the pack,  the copy first. These are named by their content, so
//   a script, the engine  one that is kept is right for ever, and a newer
//                         build only fetches the chunks that changed.
//   anything else here    (the page, the pack's index, the build's list of its
//                         files) the network first, and the kept one when there
//                         is no network or it says nothing for a few seconds: a
//                         deployed change wins the moment it can be reached.
//
// A page and the pack's index are of one build or the page cannot read the
// pack: a page that was answered from the copy has its index from the copy,
// and one that came from the network and is not the kept build's is never
// given the kept build's index.
//
// The page does the keeping (src/offline.ts: it has the pack's index, and a
// copy of 135 MB is longer than one event of a worker may run); this only
// answers from what was kept. The kept page is a whole build and is replaced
// only as a whole, by the page, when asked: passing traffic is never written
// into it, so it cannot become half of one build and half of another. A chunk
// fetched in passing IS kept — it is named by what it holds.
//
// The caches are named for where this copy of the app is served from, so two
// copies under one origin (a site and a preview of it) do not share or clear
// each other's.

const BASE = new URL("./", self.location.href).pathname;
const [SHELL, PACK, META] = ["shell", "pack", "meta"].map(n => `sbv2-${n}-v2:${BASE}`);
/** Whether a copy is kept: null until it has been read (a worker is started cold for a page's first request). */
let have = null;
/** The record of the copy, if one is kept (asking must not make the cache it would be in). */
const record = async () => ((await caches.has(META)) ? (await caches.open(META)).match("kept") : undefined);
// (what is read is only taken if nothing has said otherwise while it was being read; storage that cannot be read is no copy)
const kept = async () => {
  if (have === null) {
    let v = false;
    try { v = !!(await record()); } catch { v = false; }
    if (have === null) have = v;
  }
  return have;
};
kept();

const isChunk = u => /\/pack\/[0-9a-f]{16}\.bin$/.test(u.pathname);
/** The page's own files that the build names by their content. */
const isNamed = u => /\/assets\/[^/]+-[\w-]{8}\.\w+$/.test(u.pathname);
const isIndex = u => u.pathname.endsWith("/pack/boot.bin");
/** How long the network is waited for before the kept copy answers. */
const PATIENCE_MS = 4000;
/** Whose page each open page is: the kept copy's ("kept"), or a build that is not the one kept ("other"). */
const whose = new Map();

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", e => e.waitUntil(self.clients.claim()));

self.addEventListener("fetch", e => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== self.location.origin || !u.pathname.startsWith(BASE) || have === false) return;
  // whatever goes wrong in here, the request is still answered the way it would be without a worker
  e.respondWith(answer(e.request, u, e.resultingClientId || e.clientId || "").catch(() => fetch(e.request)));
});

/** What of the kept copy answers an address (a folder's own address is its index.html). */
const held = async u => {
  const shell = await caches.open(SHELL);
  return (await shell.match(u.pathname)) ?? (u.pathname.endsWith("/") ? await shell.match(u.pathname + "index.html") : undefined);
};
/** The network's answer, or null when it has said nothing in `ms`. */
const within = (going, ms) => new Promise((res, rej) => { const t = setTimeout(() => res(null), ms); going.then(r => { clearTimeout(t); res(r); }, e => { clearTimeout(t); rej(e); }); });

async function answer(req, u, who) {
  if (!(await kept())) return fetch(req);
  if (isChunk(u)) {
    const pack = await caches.open(PACK);
    const hit = await pack.match(u.pathname);
    if (hit) return hit;
    const r = await fetch(req);
    if (r.ok) pack.put(u.pathname, r.clone());
    return r;
  }
  if (isNamed(u)) { const hit = await held(u); if (hit) return hit; }
  const page = req.mode === "navigate";
  if (isIndex(u) && whose.get(who) === "kept") { const hit = await held(u); if (hit) return hit; }
  const mine = !(isIndex(u) && whose.get(who) === "other");
  const going = fetch(req);
  let r = null, err = null;
  try { r = await within(going, PATIENCE_MS); } catch (e) { err = e; }
  if (!r) {
    const hit = mine ? await held(u) : undefined;
    if (hit) {
      going.catch(() => {});
      if (page) whose.set(who, "kept");
      return hit;
    }
    if (err) throw err;
    r = await going;
  }
  if (page && r.ok) {
    const hit = await held(u);
    whose.set(who, hit && (await hit.text()) === (await r.clone().text()) ? "same" : "other");
  }
  return r;
}

// the page says when a copy has been kept or let go: a worker that had read "none" would go on answering nothing
self.addEventListener("message", e => {
  const m = e.data ?? {};
  if (m.type === "kept") have = true;
  else if (m.type === "dropped") have = false;
  e.source?.postMessage({ type: "heard", have });
});
