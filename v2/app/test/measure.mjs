// The scoreboard's rows for V2, measured the way BASELINE.md measured the current app:
// headless Chromium on a software renderer, each figure the median of a few runs.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/measure.mjs [runs]
//
// Diagnostic: it prints a table and passes or fails nothing. Run it on a quiet machine.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url)), DIST = path.resolve(HERE, "../dist"), RUNS = Number(process.argv[2]) || 3;
const HASH = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.resolve(HERE, "../../../js/gate.js"), "utf8"))[1];
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".json": "application/json" };
let sent = 0;
const srv = http.createServer((q, s) => fs.readFile(path.join(DIST, "hosted", decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html")), (e, d) => {
  if (e) { s.writeHead(404); s.end(); return; }
  sent += d.length;
  s.writeHead(200, { "content-type": TYPES[path.extname(q.url.split("?")[0])] ?? "application/octet-stream" }); s.end(d);
}));
await new Promise(r => srv.listen(0, r));
const urls = { hosted: `http://localhost:${srv.address().port}/index.html?gl`, portable: `${pathToFileURL(path.join(DIST, "portable/index.html"))}?gl` };
const exe = process.env.CHROME_BIN ?? (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);
const median = a => [...a].sort((x, y) => x - y)[a.length >> 1];
const out = [];
const row = (what, v) => { out.push([what, v]); console.log(`${what.padEnd(64)} ${v}`); };

const fresh = async () => {
  const b = await chromium.launch({ headless: false, ...(exe ? { executablePath: exe } : {}), args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--no-sandbox", "--disable-gpu-watchdog", "--enable-precise-memory-info"] });
  const p = await b.newPage({ viewport: { width: 1440, height: 900 } });
  await p.addInitScript(h => {
    localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0");
    // the module's own memory is no part of the JavaScript heap: it is counted beside it
    globalThis.__mem = [];
    for (const k of ["instantiate", "instantiateStreaming"]) { const was = WebAssembly[k]; WebAssembly[k] = async (...a) => { const r = await was.apply(WebAssembly, a), i = r.instance ?? r; for (const v of Object.values(i.exports ?? {})) if (v instanceof WebAssembly.Memory) globalThis.__mem.push(v); return r; }; }
    globalThis.__long = [];
    new PerformanceObserver(l => { for (const e of l.getEntries()) globalThis.__long.push([e.startTime, e.duration]); }).observe({ entryTypes: ["longtask"] });
  }, HASH);
  return { b, p };
};
const up = p => p.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000, polling: 20 });

for (const [name, url] of Object.entries(urls)) {
  const wall = [], first = [], bytes = [], heap = [], wasm = [];
  for (let k = 0; k < RUNS; k++) {
    const { b, p } = await fresh();
    sent = 0;
    const t = performance.now();
    await p.goto(url, { waitUntil: "commit" }); await up(p);
    wall.push(performance.now() - t);
    bytes.push(sent);
    first.push(await p.evaluate(() => SBV2.timings["first frame"]));
    await p.evaluate(() => SBV2.settled(120000));
    const m = await p.evaluate(() => [performance.memory.usedJSHeapSize, globalThis.__mem.reduce((s, x) => s + x.buffer.byteLength, 0)]);
    heap.push(m[0]); wasm.push(m[1]);
    await b.close();
  }
  row(`${name}: address typed to first interaction`, `${(median(wall) / 1000).toFixed(2)} s  (${wall.map(v => (v / 1000).toFixed(2)).join(", ")})`);
  if (name === "hosted") row(`${name}: fetched before that, uncompressed`, `${(median(bytes) / 1e6).toFixed(1)} MB`);
  row(`${name}: memory with the view settled (heap + module)`, `${((median(heap) + median(wasm)) / 1e6).toFixed(0)} MB  (${(median(heap) / 1e6).toFixed(0)} + ${(median(wasm) / 1e6).toFixed(0)})`);
}

const { b, p } = await fresh();
await p.goto(urls.hosted); await up(p); await p.evaluate(() => SBV2.settled(120000));
const work = await p.evaluate(async () => {
  const E = SBV2.engine, layers = () => JSON.parse(E.layers()).layers, med = a => [...a].sort((x, y) => x - y)[a.length >> 1];
  // the picture is asked for: a software renderer's frame is not done when the call returns
  const c = document.createElement("canvas"); c.width = c.height = 1; const g = c.getContext("2d", { willReadFrequently: true });
  const drawn = () => { E.redraw(); const t = performance.now(); E.frame(t); const cpu = performance.now() - t; g.drawImage(SBV2.canvas, 0, 0, 1, 1); g.getImageData(0, 0, 1, 1); return [cpu, performance.now() - t]; };
  const plain = []; for (let k = 0; k < 9; k++) plain.push(drawn());
  // every layer that is not worked out by a job
  const own = layers().filter(l => !l.worked && !l.on).map(l => l.id);
  for (const id of own) E.set_layer(id, true, 1);
  SBV2.kick(); await SBV2.settled(300000);
  const all = []; for (let k = 0; k < 9; k++) all.push(drawn());
  // a switch: the call and the frame that shows it, each layer off and on
  const sw = [];
  for (const id of own) for (const on of [false, true]) { const t = performance.now(); E.set_layer(id, on, 1); E.frame(performance.now()); sw.push(performance.now() - t); }
  for (const id of own) E.set_layer(id, false, 1);
  SBV2.kick(); await SBV2.settled(300000);
  return { layers: layers().filter(l => l.on).length + own.length, plain: [med(plain.map(x => x[0])), med(plain.map(x => x[1]))], all: [med(all.map(x => x[0])), med(all.map(x => x[1]))], sw: [med(sw), Math.max(...sw)] };
});
row("a frame, the first visit's layers (engine; with the picture)", `${work.plain[0].toFixed(1)} ms; ${work.plain[1].toFixed(0)} ms`);
row(`a frame, all ${work.layers} layers on (engine; with the picture)`, `${work.all[0].toFixed(1)} ms; ${work.all[1].toFixed(0)} ms`);
row("a layer switched: the call and its frame (median; worst)", `${work.sw[0].toFixed(1)} ms; ${work.sw[1].toFixed(1)} ms`);
const move = await p.evaluate(async () => {
  const E = SBV2.engine; let engine = 0;
  const f = E.frame.bind(E); E.frame = t => { const a = performance.now(), r = f(t); engine = Math.max(engine, performance.now() - a); return r; };
  globalThis.__long.length = 0;
  for (const [x, y, az, el, r] of [[6371700, 2128900, 20, 40, 900], [6371150, 2129650, 90, 35, 700], [6372250, 2128350, 200, 30, 1100], [6371700, 2128900, 0, 60, 500]]) { E.fly(x, y, az, el, r, 1200); SBV2.kick(); await new Promise(q => setTimeout(q, 1500)); await SBV2.settled(120000); }
  return { engine, long: Math.max(0, ...globalThis.__long.map(l => l[1])) };
});
row("four flights: the engine's longest frame on the main thread", `${move.engine.toFixed(1)} ms`);
row("four flights: the longest task of any kind (software GL included)", `${move.long.toFixed(0)} ms`);
const idle = await p.evaluate(async () => { const a = SBV2.frames; await new Promise(r => setTimeout(r, 3000)); return SBV2.frames - a; });
row("frames drawn in three seconds at rest", String(idle));
const job = await p.evaluate(async () => { const t = []; for (let k = 0; k < 2; k++) { const a = performance.now(); await SBV2.compute.run({ kind: "drainage", storm: true, broken: k ? ["herman_pipe_n"] : ["herman_pipe_s"], cell: 2 }); t.push(performance.now() - a); } return t; });
row("the drainage map worked out again at 2 ft (first; again)", job.map(v => `${(v / 1000).toFixed(1)} s`).join("; "));
await b.close(); srv.close();
console.log("\n" + out.map(([a, v]) => `| ${a} | ${v} |`).join("\n"));
