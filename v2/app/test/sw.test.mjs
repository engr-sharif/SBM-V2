// The offline copy's worker (public/sw.js), in node: node test/sw.test.mjs
//
// The worker is loaded as it ships into a sandbox with caches and a network
// that answers, fails, or says nothing; its `fetch` event is fired as a
// browser fires it, and what it answers with is read. What is checked is
// which copy a page is given, and that it is never half of one build and half
// of another.

import fs from "node:fs";
import vm from "node:vm";
import path from "node:path";
import { fileURLToPath } from "node:url";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const SRC = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "../public/sw.js"), "utf8");
const AT = "https://site.example/app/";

/** A worker with a copy kept (`kept`: path → text) over a network (`net`: a url → text, null for silence, throws for none). Its waits are a hundredth as long. */
function worker(kept, net) {
  const heard = {}, stores = new Map();
  const cache = name => { if (!stores.has(name)) stores.set(name, new Map()); const m = stores.get(name); const key = k => new URL(typeof k === "string" ? k : k.url, AT).pathname; return { match: async k => (m.has(k === "kept" ? k : key(k)) ? new Response(m.get(k === "kept" ? k : key(k))) : undefined), put: async (k, r) => void m.set(key(k), await r.text()) }; };
  if (kept) { stores.set("sbv2-meta-v2:/app/", new Map([["kept", "{}"]])); stores.set("sbv2-shell-v2:/app/", new Map(Object.entries(kept).map(([k, v]) => [`/app/${k}`, v]))); }
  const asked = [];
  const ctx = vm.createContext({ URL, Response, Promise, Map, console, setTimeout: (f, ms) => setTimeout(f, ms / 100), clearTimeout, caches: { has: async n => stores.has(n), open: async n => cache(n) }, fetch: req => { asked.push(req.url); return new Promise((res, rej) => { try { const t = net(new URL(req.url).pathname.replace("/app/", "")); if (t !== null) res(new Response(t)); } catch (e) { rej(e); } }); }, self: { location: { href: AT + "sw.js", origin: "https://site.example" }, addEventListener: (t, f) => { heard[t] = f; }, clients: { claim() {} } } });
  vm.runInContext(SRC, ctx);
  /** What a page's request is answered with: its text, "network" where the worker lets it by, "none" where nothing comes. */
  const ask = async (p, page, nav = false) => {
    let got = null;
    heard.fetch({ request: { url: AT + p, method: "GET", mode: nav ? "navigate" : "cors" }, clientId: nav ? "" : page, resultingClientId: nav ? page : "", respondWith: r => { got = r; } });
    if (!got) return "network";
    try { return await (await Promise.race([got, new Promise((_, rej) => setTimeout(() => rej(new Error("silence")), 400))])).text(); } catch { return "none"; }
  };
  return { ask, asked };
}
const COPY = { "index.html": "page 1", "pack/boot.bin": "index 1", "shell.json": "list 1", "assets/index-AAAAAAAA.js": "script 1" };
const gone = () => { throw new TypeError("no network"); };

{
  const w = worker(null, () => "net");
  await new Promise(r => setTimeout(r, 5));
  check(await w.ask("index.html", "p", true) === "network" && await w.ask("pack/boot.bin", "p") === "network", "with no copy kept the worker answers nothing");
}
{
  const w = worker(COPY, p => (p === "" ? "page 2" : p === "pack/boot.bin" ? "index 2" : `net ${p}`));
  const got = [await w.ask("", "p", true), await w.ask("pack/boot.bin", "p"), await w.ask("shell.json", "p")];
  check(got.join() === "page 2,index 2,net shell.json", "with a network that answers, what has been put up since is what is opened", got.join());
}
{
  const w = worker(COPY, gone);
  const got = [await w.ask("", "p", true), await w.ask("assets/index-AAAAAAAA.js", "p"), await w.ask("pack/boot.bin", "p"), await w.ask("assets/other-BBBBBBBB.js", "p")];
  check(got.join() === "page 1,script 1,index 1,none", "with no network the kept copy opens; what is in no copy fails as it would", got.join());
}
{
  const t0 = Date.now(), w = worker(COPY, () => null);
  const got = [await w.ask("", "p", true), await w.ask("pack/boot.bin", "p"), await w.ask("assets/index-AAAAAAAA.js", "p")];
  check(got.join() === "page 1,index 1,script 1" && Date.now() - t0 < 200, "a network that says nothing is waited for a few seconds, then the kept copy opens", `${got.join()} in ${Date.now() - t0} (a hundredth of the wait)`);
}
{
  // the page came from the copy because the network was slow; then the network answers, with another build's index
  let slow = true;
  const w = worker(COPY, () => (slow ? null : "index 2"));
  const page = await w.ask("", "p", true);
  slow = false;
  check(page === "page 1" && await w.ask("pack/boot.bin", "p") === "index 1", "a page opened from the copy has its index from the copy, whatever the network has by then");
}
{
  // the page is a newer build's, from the network; then the network stops
  let up = true;
  const w = worker(COPY, () => { if (!up) gone(); return "page 2"; });
  const page = await w.ask("", "p", true);
  up = false;
  check(page === "page 2" && await w.ask("pack/boot.bin", "p") === "none", "a newer build's page is never given the kept build's index");
}
{
  // the same build on the network as is kept: the copy stands in for it when the network stops
  let up = true;
  const w = worker(COPY, () => { if (!up) gone(); return "page 1"; });
  await w.ask("", "p", true);
  up = false;
  check(await w.ask("pack/boot.bin", "p") === "index 1", "a page of the build that is kept is helped out by the copy");
}
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
