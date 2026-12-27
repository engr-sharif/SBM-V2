// What everything fetched is — loading, here, or failed — in node: node test/load.test.mjs
//
// The contract itself (src/load.ts) and the stream that keeps to it, with a
// network that can be told what to do: answer, refuse, say nothing, hand over
// half a file or a page in place of one. And every reader of what is stored
// between visits, handed what no version of the page ever wrote.

import crypto from "node:crypto";
import { causeOf, fetchInto, fetchOk, footLine, insist, limitFor, listOf, LoadError, me, newer, NoGraphics, once, outdated, sameBuild, settingsOf, sumOf, thisIs, tried, whyOf, FIRST_MS } from "../src/load.ts";
import { Stream } from "../src/stream.ts";
import { httpTransport } from "../src/pack.ts";
import { passing, WORKER_DIED } from "../src/died.ts";
import { sha256Here } from "../src/sha.ts";
import { read as readClasses, restore as restoreClasses } from "../src/classes.ts";
import { mapSettingFrom, seepSettingFrom, settingFrom, wasteSettingFrom } from "../src/tem.ts";
import { readPose, readViews } from "../src/viewstore.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const rest = ms => new Promise(r => setTimeout(r, ms));
const realTimeout = globalThis.setTimeout;

// ---- a network that does as it is told
let net = () => new Response("ok");
const asked = [];
globalThis.fetch = (url, init = {}) => { asked.push(String(url)); return new Promise((res, rej) => { init.signal?.addEventListener("abort", () => rej(Object.assign(new Error("aborted"), { name: "AbortError" }))); Promise.resolve().then(() => net(String(url), init)).then(r => { if (r) res(r); }, rej); }); };
const bin = (n, head = {}) => new Response(new Uint8Array(n), { headers: { "content-type": "application/octet-stream", "content-length": String(n), ...head } });
const kindOf = async p => { try { await p; return "here"; } catch (e) { return e instanceof LoadError ? e.kind : `?? ${e}`; } };
/** With every wait a thousandth of what it is. */
const quickly = async f => { globalThis.setTimeout = (g, ms, ...a) => realTimeout(g, ms / 1000, ...a); try { return await f(); } finally { globalThis.setTimeout = realTimeout; } };

// ---- a file
net = () => bin(5);
check((await fetchOk("a.bin")).bytes.length === 5, "a file that comes is its bytes");
net = () => new Response("no", { status: 503 });
const busy = await kindOf(fetchOk("a.bin"));
net = () => { throw new TypeError("Failed to fetch"); };
const away = await kindOf(fetchOk("a.bin"));
net = () => new Response("<html>sign in</html>", { headers: { "content-type": "text/html" } });
const page = await kindOf(fetchOk("a.bin"));
net = () => new Response("no", { status: 404 });
const gone = await kindOf(fetchOk("a.bin"));
check(busy === "busy" && away === "away" && page === "busy" && gone === "missing", "a refusal, no network, a page in place of a file and a file that is not there are each known for what they are", [busy, away, page, gone].join(" "));
net = () => null;
check(await quickly(() => kindOf(fetchOk("slow.bin"))) === "late", "a request nothing answers ends, and says it was late");
net = () => new Response(new ReadableStream({ start(c) { c.enqueue(new Uint8Array(3)); } }), { headers: { "content-length": "4000" } });
// (a body the signal reaches: node's own Response is not the one an abort cancels, so the read is raced with it here as a browser does)
const half = await quickly(() => kindOf(fetchInto("half.bin", r => new Promise((_, rej) => { realTimeout(() => rej(Object.assign(new Error("aborted"), { name: "AbortError" })), 120); void r; }))));
check(half === "late" || half === "away", "a file that stops half way ends too", half);
check(limitFor(0) === FIRST_MS && limitFor(1_600_000) === FIRST_MS + 100_000 && limitFor(0, 1) === 2 * FIRST_MS && limitFor(0, 9) === 8 * FIRST_MS, "the time a file is given grows with its size, and doubles when it has been too late before", `${limitFor(0)} ${limitFor(1_600_000)} ms`);

// ---- what is said
const raw = [new Error("84029902d5e3ff99: 84029902d5e3ff99.bin: 503"), new TypeError("Failed to fetch"), new Error("WebAssembly.instantiate(): expected magic word 00 61 73 6d"), new SyntaxError("Unexpected token < in JSON"), new Error(""), undefined].map(whyOf);
check(raw.every(t => t && !/[0-9a-f]{8}|\.bin|fetch|web ?assembly|json|token/i.test(t)), "no file's name, no hash and nothing of how the app is built is said", raw.join(" | "));
check(whyOf(new Error("the job has no ring of three points or more")) === "the job has no ring of three points or more" && whyOf(new LoadError("busy")) === "The site answered with an error", "a refusal that is in plain words is said as it is");
check(passing(new LoadError("late")) && passing(new Error(WORKER_DIED)) && !passing(new Error("this pack has no TEM soundings")), "what did not come can be asked for again as it is; what was refused cannot");
check(listOf(["a"]) === "a" && listOf(["a", "b", "c"]) === "a, b and c", "several things are listed as they are said");

// ---- once here, kept; failed, forgotten
let n = 0, bad = true;
const store = once(async k => { n++; await rest(2); if (bad) throw new LoadError("away"); return k + n; });
const two = await Promise.all([tried(store.get("x")), tried(store.get("x"))]);
bad = false;
const then = await store.get("x"), same = await store.get("x");
check(two.every(t => t.v === null && t.why) && n === 2 && then === "x2" && same === "x2", "two askers share one asking; a failure is not kept, and what comes is", `${n} askings`);
n = 0;
const kept = await quickly(() => insist(async () => { if (++n < 3) throw new LoadError("busy"); return "up"; }));
const [t0, notAgain] = [n, await kindOf(insist(async () => { n++; throw new LoadError("newer"); }))];
check(kept === "up" && t0 === 3 && notAgain === "newer" && n === 4, "the page's own first files are asked for again, a newer version is not waited for");

// ---- a newer version
const shell = { files: ["assets/index-AAAA.js", "index.html"], boot: "1-1" }, mine = { script: "index-AAAA.js", boot: "1-1" };
check(sameBuild(shell, mine) && !sameBuild({ ...shell, files: ["assets/index-BBBB.js"] }, mine) && !sameBuild({ ...shell, boot: "2-1" }, mine) && sameBuild({ files: shell.files }, mine), "a build is told from this page's by its script and by its pack's index");
check(sumOf(new Uint8Array([1, 2, 3])) !== sumOf(new Uint8Array([1, 2, 4])) && /^[0-9a-f]{8}-3$/.test(sumOf(new Uint8Array(3))), "an index sums to something of its own");
thisIs(mine);
let up = shell;
net = url => (url.endsWith("shell.json") ? new Response(JSON.stringify(up)) : new Response("", { status: 404 }));
const before = [await kindOf(fetchOk("x.bin")), outdated()];
up = { ...shell, files: ["assets/index-BBBB.js"] };
const after = [await kindOf(fetchOk("x.bin")), outdated(), whyOf(await fetchOk("x.bin").catch(e => e)), await newer(), me().script];
check(before.join() === "missing,false" && after.join() === "newer,true,A newer version is out,true,index-AAAA.js", "a file gone because another version was put up is known for that; one merely gone is not", JSON.stringify({ before, after }));
thisIs(null);

// ---- the line at the foot
const L = (layers, ground, off, out = false) => footLine({ layers, ground, away: off }, out);
check(L(0, 0, false).text === "" && L(3, 0, false).text === "3 layers did not load" && L(1, 2, false).text === "1 layer and part of the ground did not load" && L(0, 4, false).text === "Part of the ground did not load" && L(2, 1, true).text === "Offline · 3 things waiting" && L(1, 0, true).text === "Offline · 1 thing waiting" && L(1, 0, true).act === "again" && L(3, 0, false, true).text === "A newer version is out" && L(3, 0, false, true).act === "reload", "the one line says how many layers did not load, that the connection is gone, or that a newer version is out");

// ---- a start that failed
const c = [new LoadError("busy"), new LoadError("newer"), new NoGraphics("no adapter"), new TypeError("Cannot read properties of null (reading 'base/x')")].map(causeOf);
check(/did not load/.test(c[0].title) && !/WebGL/.test(c[0].text) && /newer version/.test(c[1].title) && /WebGL2/.test(c[2].text) && !c[2].defaults && c[3].defaults && !/WebGL|null/.test(c[3].text), "a start that failed says which it was: the network, the graphics, or the app", c.map(x => x.title).join(" | "));
check(settingsOf(["sbv2.layers.v2", "sbv2.tem.v1", "sbv2.view.v1", "sbv2.work.v1", "sbv2.views.v1", "sbmm.gate.v1", "sbmm.gate.idle", "sbmm_layers"]).join() === "sbv2.layers.v2,sbv2.tem.v1,sbv2.view.v1", "the default settings are the page's own settings put away: not what was made, the views saved by name, the gate or the current app's");

// ---- the stream
// (as the page has it: a frame that something went into is drawn, and a drawn frame asks for what it lacks)
const ENGINE = () => ({ want: [], got: [], bad: new Set(), wanted() { return this.want.filter(w => !this.got.includes(w.split(" ")[0])); }, calm: () => true, resting: () => true, chunk_name: k => k.replace(/\W/g, ""), put_chunk(k) { if (this.bad.has(k)) throw "Corrupt(\"vector chunk\")"; this.got.push(k); } });
const streamOf = () => { const e = ENGINE(), s = new Stream(e, httpTransport(""), new Set(), () => { if (s.feed(Infinity)) s.request(); }); let said = 0; s.onTrouble = () => said++; return { e, s, said: () => said }; };
{
  const { e, s } = streamOf();
  let up = false;
  net = url => (url.startsWith("va") && !up ? new Response("", { status: 503 }) : bin(4));
  e.want = ["v/a va", "v/b vb"];
  s.request();
  await rest(30);
  const first = { got: [...e.got], ...s.trouble() };
  await rest(1600);      // (its own second asking, with no frame drawn)
  const second = { asked: asked.filter(u => u === "va.bin").length, ...s.trouble() };
  up = true;
  s.again();
  await rest(30);
  check(first.got.join() === "v/b" && first.layers === 0 && second.asked === 2 && second.layers === 1 && !second.away && e.got.includes("v/a") && s.trouble().layers === 0, "a layer that did not come is asked for again with the view at rest, said when it has failed twice, and comes on Try again", JSON.stringify({ first, second }));
}
{
  const { e, s } = streamOf();
  net = () => { throw new TypeError("Failed to fetch"); };
  e.want = Array.from({ length: 60 }, (_, i) => `v/${i} v${i}`);
  asked.length = 0;
  s.request();
  await rest(60);
  const down = asked.length;
  net = () => bin(4);
  await rest(1700);
  check(down <= 12 && e.got.length === 60 && s.trouble().layers === 0, "with the connection gone the rest is not asked for in vain, and all of it comes when it is back", `${down} asked while down, ${e.got.length} of 60 after`);
}
{
  const { e, s } = streamOf();
  net = () => bin(4);
  e.want = ["v/a va"];
  e.bad.add("v/a");
  s.request();
  await rest(1650);
  const said = s.trouble().layers;
  e.bad.clear();
  s.again();
  await rest(30);
  check(said === 1 && e.got.join() === "v/a", "a layer the engine cannot read did not arrive whole: it stops nothing, is said, and is asked for again");
  e.want = ["v/z vz"];
  net = () => new Response("", { status: 500 });
  s.request(); await rest(1650);
  const on = s.trouble().layers;
  e.want = [];
  s.request();
  check(on === 1 && s.trouble().layers === 0, "what is wanted no longer is no trouble");
}
{
  const { s } = streamOf();
  let body = "{", times = 0;
  net = () => { times++; return new Response(body); };
  const cut = await tried(s.json("t/x"));
  body = "[1,2]";
  const whole = await Promise.all([s.json("t/x"), s.json("t/x")]);
  s.replace("t/x", new TextEncoder().encode("[3]"));
  check(cut.why === "What arrived was not whole" && whole[0] === whole[1] && whole[0].length === 2 && times === 2 && (await s.json("t/x"))[0] === 3, "a table is read once for everyone; half of one is not kept, and one put in its place is read afresh");
}

// ---- the gate's own sum, where the browser gives none
check(["", "a", "é𝄞".repeat(20), "x".repeat(55), "x".repeat(56), "x".repeat(64), "x".repeat(1000)].every(t => sha256Here(t) === crypto.createHash("sha256").update(t).digest("hex")), "the password's sum worked out here is SHA-256");

// ---- whatever is stored, the page starts
const NASTY = [null, "", "null", "5", "\"x\"", "true", "[]", "[null]", "{}", "{\"a\":null}", "{", "[1e999,-1e999]", "{\"depth\":\"deep\",\"rect\":[1],\"elev\":1e999,\"method\":7}", "{\"base/x\":{\"away\":5,\"tints\":\"red\"}}", "{\"base/x\":{\"away\":[1,\"A\"],\"tints\":{\"A\":7}}}", "{\"x\":\"far\",\"range\":null}", "[{\"name\":7},null,{\"name\":\"a\",\"x\":null}]"];
const site = { box: [0, 0, 100, 100], far: 1000 }, rows = [{ id: "base/x", classes: [{ name: "A" }], away: [], tints: [] }, { id: "a", classes: [{ name: "B" }], away: [], tints: [] }];
const broke = [];
for (const text of NASTY) for (const [name, f] of Object.entries({
  classes: t => { readClasses(t); globalThis.localStorage = { getItem: () => t }; restoreClasses({ set_class: (i, k, on, hex) => { if (typeof hex !== "string" || typeof on !== "boolean") throw new Error("not a colour"); return true; } }, rows); },
  slice: t => { const s = settingFrom(t); if (!Number.isFinite(s.depth) || (s.elev !== null && !Number.isFinite(s.elev))) throw new Error("not a depth"); },
  map: t => { const m = mapSettingFrom(t); if (![m.top, m.bot, m.ztop, m.zbot, m.thr].every(Number.isFinite)) throw new Error("not a number"); },
  waste: wasteSettingFrom, seep: seepSettingFrom, pose: t => readPose(t, site), views: t => readViews(t, site),
})) try { f(text); } catch (e) { broke.push(`${name} on ${text}: ${e}`); }
delete globalThis.localStorage;
check(!broke.length, `every reader of a stored setting takes whatever is stored (${NASTY.length} records no version wrote)`, broke.join(" | "));

// the double-click version: a chunk is a script that hands its bytes over. One asked for again the moment it has come
// (a layer saved as a drawing and then as GeoJSON reads its attributes twice running) is given again: the first
// script's own "loaded" comes after the second asking, and must not be taken for the second's
{
  const { scriptTransport } = await import("../src/pack.ts");
  const was = globalThis.document, queue = [];
  globalThis.document = { createElement: () => ({ remove() {} }), head: { append: el => queue.push(el) } };
  const t = scriptTransport("pack/");
  const run = async (el, gives = true) => { if (gives) globalThis.__sbpk(el.src.slice(5, -3), btoa("bytes")); await Promise.resolve(); await new Promise(r => setImmediate(r)); el.onload(); };
  const got = [];
  const both = (async () => { got.push((await t.get("a")).length); got.push((await t.get("a")).length); })();
  await run(queue.shift());
  if (queue.length) await run(queue.shift());
  await Promise.race([both, new Promise(r => setTimeout(r, 200))]);
  check(got.join() === "5,5", "a chunk asked for twice running comes twice (the double-click version)", got.join());
  // a script that hands nothing over is still an error, and only its own asking's
  const none = t.get("b").then(() => "came", () => "refused");
  await run(queue.shift(), false);
  check((await none) === "refused", "a script that ran and handed nothing over is refused");
  globalThis.document = was;
}

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
