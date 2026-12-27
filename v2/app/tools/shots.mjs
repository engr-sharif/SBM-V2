// The pictures in the panel (src/shots/*.webp): the app's own views, taken from
// the app itself so that a picture is never of something it does not show.
//
//   node tools/shots.mjs [id ...]        the ones named, or all of them
//
// Against the hosted build in dist/ (node build.mjs hosted). Drawn by whatever
// the machine draws with; on software each takes a minute or so. Look at them
// before they are kept.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url)), DIST = process.env.DIST ?? path.join(HERE, "../dist/hosted"), OUT = process.env.OUT ?? path.join(HERE, "../src/shots");
const MINE = [6371900, 2128700];
/** A picture: what to press or do, then where to look from: x, y, azimuth, elevation, range. */
const fly = (...at) => `SBV2.engine.fly(${at.join(",")}, 0)`;
const only = (...ids) => `for (const l of JSON.parse(SBV2.engine.layers()).layers) SBV2.engine.set_layer(l.id, ${JSON.stringify(ids)}.some(i => l.id.startsWith(i)), l.opacity); SBV2.stream.onLayers();`;
const STANDS = ["base/trees", "base/buildings", "base/fences", "base/poles"];
const press = id => `SBV2.shell.fold(false); SBV2.shell.go("start"); await new Promise(r => setTimeout(r, 100)); document.querySelector('#start [data-go="${id}"]').click()`;
const SHOTS = {
  history: [only(), `SBV2.past.open().then(() => SBV2.past.compare(true, "1958", "Now"))`, fly(6371750, 2128750, 0, 90, 2700)],
  levels: [press("levels"), fly(6371700, 2128750, 15, 52, 3300)],
  tem: [press("tem"), fly(6371560, 2128900, 25, 36, 1750)],
  metals: [press("metals"), fly(6371500, 2128800, 20, 26, 1500)],
  walk: [only(...STANDS), fly(6371380, 2128900, 60, 9, 420)],
  tour: [only(...STANDS), fly(6371700, 2128700, 60, 20, 3200)],
  fill: [only(...STANDS), fly(6372500, 2128500, 70, 22, 1700)],
  drains: [press("drains"), fly(MINE[0], MINE[1], 0, 90, 5200)],
  cap: [only("framework/cap_", ...STANDS), fly(6371800, 2129000, 20, 34, 1300)],
  homes: [only("design/gis_exc", "design/isopach", ...STANDS), fly(6370800, 2129650, 0, 44, 1050)],
};
const YEARS = [fly(6371800, 2128700, 0, 90, 3300)];

const TYPE = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".json": "application/json", ".woff2": "font/woff2", ".webp": "image/webp" };
const srv = http.createServer((q, r) => { const f = path.join(DIST, decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html")); fs.readFile(f, (e, b) => { if (e) { r.writeHead(404); r.end(); return; } r.writeHead(200, { "content-type": TYPE[path.extname(f)] ?? "application/octet-stream" }); r.end(b); }); });
await new Promise(r => srv.listen(0, r));
const b = await chromium.launch({ headless: false, ...(process.env.CHROME_BIN ? { executablePath: process.env.CHROME_BIN } : {}), args: ["--use-angle=swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"] });
const c = await b.newContext({ viewport: { width: 760, height: 470 } });
// (the same record a real unlock keeps, as the suites write it)
const hash = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.join(HERE, "../../../js/gate.js"), "utf8"))[1];
await c.addInitScript(h => { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); }, hash);
const p = await c.newPage();
p.setDefaultTimeout(240000);
p.on("pageerror", e => console.log("page error:", e.message));
await p.goto(`http://localhost:${srv.address().port}/?gl&leafy&leaves&view=home`);
await p.waitForFunction("globalThis.SBV2 !== undefined");
await p.addStyleTag({ content: "body > :not(canvas):not(#view):not(#stage) { visibility: hidden !important; } canvas { visibility: visible !important; }" });
const settled = () => p.evaluate(() => SBV2.settled(120000));
const usual = await p.evaluate(() => JSON.parse(SBV2.engine.layers()).layers.map(l => [l.id, l.on, l.opacity]));
const take = async (id, w) => {
  await settled();
  const png = (await p.screenshot({ timeout: 240000 })).toString("base64");
  const webp = await p.evaluate(async ([png, w]) => { const i = new Image(); i.src = "data:image/png;base64," + png; await i.decode(); const h = Math.round((w * i.height) / i.width), k = document.createElement("canvas"); k.width = w; k.height = h; const g = k.getContext("2d"); g.imageSmoothingQuality = "high"; g.drawImage(i, 0, 0, w, h); return k.toDataURL("image/webp", 0.82).split(",")[1]; }, [png, w]);
  fs.mkdirSync(OUT, { recursive: true });
  fs.writeFileSync(path.join(OUT, `${id}.webp`), Buffer.from(webp, "base64"));
  console.log(id, Math.round((webp.length * 3) / 4 / 1024), "kB");
};
const asked = process.argv.slice(2), want = id => !asked.length || asked.includes(id);
const run = async steps => { for (const s of steps) { await p.evaluate(`(async () => { ${s}; SBV2.kick(); })()`); await p.waitForTimeout(400); } };
for (const [id, steps] of Object.entries(SHOTS)) {
  if (!want(id)) continue;
  await p.evaluate(was => { for (const [i, on, o] of was) SBV2.engine.set_layer(i, on, o); if (SBV2.past.isOpen()) SBV2.past.close(); document.getElementById("card").hidden = true; SBV2.kick(); }, usual);
  await run(steps);
  await settled();
  await p.waitForTimeout(2500);
  await take(id, 420);
}
if (!asked.length || asked.some(a => /^past|^now$|^years$/.test(a))) {
  await run([only(), ...YEARS]);
  await p.evaluate(() => SBV2.past.open());
  for (const { label, id } of await p.evaluate(() => SBV2.past.photos().map(({ label, id }) => ({ label, id })))) {
    if (asked.length && !asked.includes("years") && !asked.includes(id || "now")) continue;
    await p.evaluate(l => { SBV2.past.compare(false); SBV2.past.go(l); SBV2.kick(); }, label);
    await p.waitForTimeout(1500);
    await take(id || "now", 200);
  }
}
await b.close();
srv.close();
