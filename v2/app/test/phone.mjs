// V2 on a phone: the hosted build on an iPhone's screen, with fingers.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/phone.mjs
//
// What the desktop suite cannot show: that the page boots from little, cannot
// be scrolled out from under its own chrome, that the layers panel and the
// card fit the screen and stay clear of each other, and that a tap, one finger
// and two fingers do what a hand expects. PASS/FAIL lines; any FAIL exits 1.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DIST = process.env.DIST ? path.join(process.env.DIST, "hosted") : path.resolve(HERE, "../dist/hosted");
const SHOTS = path.join(HERE, "shots");
fs.mkdirSync(SHOTS, { recursive: true });
const CHROME = process.env.CHROME_BIN || (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);
const GATE_HASH = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.resolve(HERE, "../../../js/gate.js"), "utf8"))[1];
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".bin": "application/octet-stream" };
let served = 0;
const srv = http.createServer((q, s) => {
  const f = path.join(DIST, decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html"));
  fs.readFile(f, (e, d) => {
    if (e) { s.writeHead(404); s.end(); return; }
    if (f.includes(`${path.sep}pack${path.sep}`)) served += d.length;
    s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" });
    s.end(d);
  });
});
await new Promise(r => srv.listen(0, r));

let failed = 0;
const check = (name, ok, detail = "") => { if (!ok) failed++; console.log(`${ok ? "PASS" : "FAIL"} [phone] ${name}${detail ? "  " + detail : ""}`); };

const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"], headless: false, executablePath: CHROME });
// (a slow machine takes most of a minute over a page of this size: what is waited for with no time of its own is given two)
for (const k of ["newContext", "newPage"]) { const of = browser[k].bind(browser); browser[k] = async (...a) => { const c = await of(...a); c.setDefaultTimeout(120000); return c; }; }
const ctx = await browser.newContext({ ...devices["iPhone 14 Pro"] });
const page = await ctx.newPage();
await page.addInitScript(h => { try { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, GATE_HASH);
const errors = [];
page.on("pageerror", e => errors.push(e.message));
page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
const S = (f, a) => page.evaluate(f, a);
const cdp = await ctx.newCDPSession(page);
const touch = (type, pts) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
const rectOf = id => S(id => { const e = document.getElementById(id); if (!e || e.hidden) return null; const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; }, id);

await page.goto(`http://localhost:${srv.address().port}/index.html?gl`);
await page.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
const atFirst = served;
await S(() => SBV2.settled());

// ---- it boots from little, and the page is the screen: nothing to scroll
const boot = await S(() => { scrollTo(0, 300); document.body.scrollTop = 300; return { inner: [innerWidth, innerHeight], doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight], scrolled: [scrollY, document.body.scrollTop, document.documentElement.scrollTop], panel: document.getElementById("layers").hidden, tabs: document.getElementById("heads").getBoundingClientRect().bottom, trees: SBV2.stats[16] }; });
check("the app is up after under 3 MB of the pack, and settles its first view under 8", atFirst < 3e6 && served < 8e6, `${(atFirst / 1e6).toFixed(2)} MB at the first frame, ${(served / 1e6).toFixed(2)} MB settled`);
check("the page is the screen: it is no bigger and cannot be scrolled", boot.doc[0] === boot.inner[0] && boot.doc[1] === boot.inner[1] && boot.scrolled.every(v => v === 0), JSON.stringify(boot));
check("the panel starts closed, the view to itself, and the headers are along the foot under a thumb", boot.panel && Math.abs(boot.tabs - boot.inner[1]) < 2, `${boot.tabs} of ${boot.inner[1]}`);
/** A header, tapped (the row of them slides). */
const openHead = async t => { const at = await S(t => { const b = document.querySelector(`#heads [data-topic="${t}"]`); b.scrollIntoView({ inline: "center", block: "nearest" }); const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }, t); await page.touchscreen.tap(...at); await page.waitForTimeout(350); await S(() => Promise.all(document.getElementById("layers").getAnimations().map(a => a.finished.catch(() => {}))).then(() => {})); };
await page.screenshot({ path: path.join(SHOTS, "phone_home.png") });

// ---- the layers panel: over the view's own buttons, its rows in reach, and away again
const tools = await rectOf("tools"), foot = await rectOf("heads");
await openHead("areas");
const panel = await rectOf("layers");
const inPanel = await S(() => {
  const p = document.getElementById("layers"), b = p.getBoundingClientRect();
  const rows = [...p.querySelectorAll(".row")].filter(r => { const q = r.getBoundingClientRect(); return q.top >= b.top && q.bottom <= b.bottom && q.height >= 30; }).length;
  const nav = document.getElementById("nav").getBoundingClientRect(), heads = document.getElementById("heads").getBoundingClientRect();
  return { rows, seen: b.top - nav.bottom, clear: b.bottom <= heads.top + 1, tools: getComputedStyle(document.getElementById("tools")).display };
});
check("a header tapped opens its panel as a sheet above the headers, the view still in sight over it with its own buttons, rows a finger can hit, and the tools put away", !!panel && panel.l >= 0 && panel.r <= boot.inner[0] && panel.t >= 0 && inPanel.clear && inPanel.seen >= 0 && panel.t > 150 && inPanel.tools === "none" && inPanel.rows >= 4, `${JSON.stringify(panel)} · ${inPanel.rows} rows whole; ${inPanel.seen.toFixed(0)} px under the buttons`);
await page.screenshot({ path: path.join(SHOTS, "phone_layers.png") });
// how the ground is lit is a line of Map that opens, and what is under it is the head of Borings; nothing in them lies on anything else
const folded = {};
for (const [k, t] of [["light", "map"], ["below", "borings"]]) {
  await openHead(t);
  if (k === "light") { await S(() => { const b = document.querySelector('#ground [data-group="map/light"]'); if (b.getAttribute("aria-expanded") !== "true") b.click(); b.scrollIntoView({ block: "start" }); }); await page.waitForTimeout(250); }
  folded[k] = await S(() => {
    const p = document.getElementById("layers").getBoundingClientRect(), d = document.querySelector("#ground .dome")?.getBoundingClientRect(), out = [];
    const all = [...document.querySelectorAll("#ground .ct span, #ground .dome, #ground .st, #ground .when > *, #ground .track, #ground .pick button, #under .pick > *")].map(e => [e, e.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
    for (let i = 0; i < all.length; i++) for (let j = i + 1; j < all.length; j++) { const [a, q] = all[i], [b, w] = all[j]; if (!a.contains(b) && !b.contains(a) && Math.min(q.right, w.right) - Math.max(q.left, w.left) > 1 && Math.min(q.bottom, w.bottom) - Math.max(q.top, w.top) > 1) out.push(`${a.className || a.textContent}/${b.className || b.textContent}`); }
    return { dome: Math.round(d?.width ?? 0), metals: document.querySelectorAll("#under .pick button").length && Math.round(document.querySelector("#under .pick").getBoundingClientRect().height), over: out, inside: all.every(([, r]) => r.left >= p.left && r.right <= p.right + 0.5) };
  });
  await page.screenshot({ path: path.join(SHOTS, `phone_layers_${k}.png`) });
}
await openHead("areas");
await page.setViewportSize({ width: 1194, height: 834 });
await page.waitForTimeout(400);
const flat = await S(() => { const p = document.getElementById("layers"), b = p.querySelector(".body").getBoundingClientRect(); return { rows: [...p.querySelectorAll(".row")].filter(r => { const q = r.getBoundingClientRect(); return q.top >= b.top && q.bottom <= b.bottom && q.height >= 24; }).length, tall: p.getBoundingClientRect().height / innerHeight, side: document.documentElement.scrollWidth <= innerWidth }; });
await page.setViewportSize({ width: boot.inner[0], height: boot.inner[1] });
await page.waitForTimeout(400);
check("on a tablet laid on its side the panel is the height of the glass", flat.rows >= 6 && flat.tall > 0.85 && flat.side, JSON.stringify(flat));
check("how the ground is lit opens from a line of Map, and what is under it heads Borings, each whole and none of it over the rest", folded.light.dome >= 44 && folded.light.metals === 0 && folded.below.dome === 0 && folded.below.metals >= 34 && [folded.light, folded.below].every(f => !f.over.length && f.inside), JSON.stringify(folded));
// (turned back upright the sheet comes up again: its cross is pressed once it stands)
await S(() => Promise.all(document.getElementById("layers").getAnimations().map(a => a.finished.catch(() => {}))).then(() => {}));
await page.touchscreen.tap(...(await S(() => { const r = document.querySelector("#layers .close").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));
await page.waitForFunction(() => document.getElementById("layers").hidden, null, { timeout: 20000 }).catch(() => {});
check("and closes", (await rectOf("layers")) === null);

// ---- two fingers zoom about themselves; one finger moves the ground
const cam0 = await S(() => Array.from(SBV2.engine.camera()));
await touch("touchStart", [[150, 330], [240, 330]]);
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[150 - k * 8, 330], [240 + k * 8, 330]]); await page.waitForTimeout(30); }
await touch("touchEnd", []);
await S(() => SBV2.settled());
const cam1 = await S(() => Array.from(SBV2.engine.camera()));
// (the finger moves as soon as it is down, whenever the page gets round to saying it heard: a finger that waited
// for that would be one held still, which asks what is under it)
const began = touch("touchStart", [[200, 330]]);
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[200 - k * 14, 330 + k * 8]]); await page.waitForTimeout(30); }
await began;
await touch("touchEnd", []);
await S(() => SBV2.settled());
const cam2 = await S(() => Array.from(SBV2.engine.camera()));
check("two fingers spreading zoom in, and one finger moves the ground under it", cam1[5] < cam0[5] * 0.6 && Math.abs(cam1[3] - cam0[3]) < 1 && cam2[0] > cam1[0] && cam2[1] > cam1[1] && Math.abs(cam2[5] - cam1[5]) < cam1[5] * 0.02, `range ${Math.round(cam0[5])} -> ${Math.round(cam1[5])} ft; moved ${Math.round(cam2[0] - cam1[0])}, ${Math.round(cam2[1] - cam1[1])} ft`);

// ---- a tap on a decision unit (a layer that is off until it is asked for): its card is a sheet above the headers
await S(async () => { SBV2.engine.set_layer("framework/dus", true, 1); SBV2.engine.set_layer(JSON.parse(SBV2.engine.layers()).layers.find(l => l.id.startsWith("invest/monitoring_wells")).id, false, 1); SBV2.stream.onLayers(); });
await S(async () => { SBV2.engine.fly_to_layer("framework/dus", 0); SBV2.kick(); await SBV2.settled(); });
const hit = await S(() => { for (let y = 120; y < innerHeight - 160; y += 6) for (let x = 20; x < innerWidth - 70; x += 6) { const f = JSON.parse(SBV2.engine.pick_features(x, y)); const d = f.find(o => o.layer === "framework/dus"); // (clear of the names, by more than a finger's reach)
    if (d && d.inside && [[0, 0], [0, 22], [0, -22], [70, 0], [-70, 0], [35, 0], [-35, 0]].every(([a, b]) => !JSON.parse(SBV2.engine.pick_features(x + a, y + b)).some(o => o.layer === "base/place_names"))) return { x, y, name: d.name }; } return null; });
if (hit) await page.touchscreen.tap(hit.x, hit.y);
await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
const card = await rectOf("card");
const head = await S(() => document.querySelector("#card header")?.textContent ?? "");
check("a tap on a decision unit opens its card as a sheet inside the screen, above the tools", !!hit && !!card && head.includes(hit.name) && card.l >= 0 && card.r <= boot.inner[0] && card.b <= foot.t && card.t > boot.inner[1] * 0.3, `${head} · ${JSON.stringify(card)}`);
await page.screenshot({ path: path.join(SHOTS, "phone_card.png") });
await page.touchscreen.tap(...(await S(() => { const r = document.querySelector("#card .close").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));

// ---- a tap low on the screen: the card would cover what was tapped, so the view moves it into sight above the card
const low = await S(async () => {
  const E = SBV2.engine;
  document.getElementById("card").hidden = true;
  // the smallest decision unit, put four fifths of the way down the screen
  const boxes = [0, 1, 2, 3, 4, 5].map(i => { const f = E.ring("framework/dus", i), xs = [], ys = []; for (let k = 0; k < f.length; k += 2) { xs.push(f[k]); ys.push(f[k + 1]); } return { i, mid: [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2], size: Math.max(...xs) - Math.min(...xs) }; }).filter(b => b.size > 0).sort((a, b) => a.size - b.size);
  const b = boxes[0];
  E.fly(b.mid[0], b.mid[1], 0, 90, 1800, 0); SBV2.kick();
  await SBV2.settled();
  const ftPx = E.camera()[6];
  E.fly(b.mid[0], b.mid[1] + innerHeight * 0.3 * ftPx, 0, 90, 1800, 0); SBV2.kick();
  await SBV2.settled();
  const at = [innerWidth / 2, innerHeight * 0.8];
  const hit = JSON.parse(E.pick_features(at[0], at[1])).find(o => o.layer === "framework/dus" && o.inside);
  return { ...b, x: at[0], y: at[1], name: hit?.name ?? "", feature: hit?.feature ?? -1, ftPx };
});
if (low.name) {
  await page.touchscreen.tap(low.x, low.y);
  await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(500);
  await S(() => SBV2.settled());
}
const seen = await S(low => {
  // in plan with north up, where a place is on the screen follows from the camera
  const c = SBV2.engine.camera(), top = document.getElementById("card").getBoundingClientRect().top;
  return { head: document.querySelector("#card header")?.textContent ?? "", top, at: [innerWidth / 2 + (low.mid[0] - c[0]) / c[6], innerHeight / 2 - (low.mid[1] - c[1]) / c[6]], range: c[5] };
}, low);
check("a tap low on the screen opens the card, and the view moves what was tapped into sight above it, at the scale it had", !!low.name && low.feature === low.i && seen.head.includes(low.name) && low.y > seen.top && Math.abs(seen.at[0] - boot.inner[0] / 2) < 6 && Math.abs(seen.at[1] - seen.top / 2) < 40 && Math.abs(seen.range - 1800) < 20, `${low.name} tapped at y ${Math.round(low.y)}, the card's top at ${Math.round(seen.top)}; now at ${seen.at.map(Math.round).join(", ")}`);
await S(() => { document.getElementById("card").hidden = true; });

// ---- a boring found by name: the panel steps aside, and the log fits the sheet
await openHead("borings");
await page.touchscreen.tap(...(await S(() => { const r = document.getElementById("findBtn").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));
await page.keyboard.type("SB-9");
await page.waitForFunction(() => SBV2.palette.rows()[0] === "SB-9", null, { timeout: 30000 }).catch(() => {});
await page.keyboard.press("Enter");
await page.waitForFunction(() => !!document.querySelector("#card .blog svg.card"), null, { timeout: 60000 }).catch(() => {});
await S(() => SBV2.settled());
const log = await S(() => { const c = document.getElementById("card"), svg = c.querySelector(".blog svg.card"), dl = c.querySelector(".blog"), row = c.querySelector(".blog .log"); const r = c.getBoundingClientRect(); return { panel: document.getElementById("layers").hidden, under: [0, 12, 24, 36].flatMap(d => JSON.parse(SBV2.engine.pick_features(innerWidth / 2, r.top / 2 + d))).map(o => o.name), head: c.querySelector("header")?.textContent ?? "", wide: svg ? svg.getBoundingClientRect().width : 0, room: row.clientWidth, scrolls: dl.scrollHeight > dl.clientHeight, r: [r.left, r.top, r.right, r.bottom], doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight, scrollY] }; });
check("a boring found by name: the panel steps aside, the hole is in the middle of what the sheet leaves in sight, and its log fits the sheet and scrolls inside it", log.panel && log.under.includes("SB-9") && /SB-9/.test(log.head) && log.wide >= 250 && log.wide <= log.room && log.scrolls && log.r[0] >= 0 && log.r[2] <= boot.inner[0] && log.r[3] <= foot.t && log.doc[0] === boot.inner[0] && log.doc[1] === boot.inner[1] && log.doc[2] === 0, JSON.stringify(log));
await page.screenshot({ path: path.join(SHOTS, "phone_log.png") });

// ---- a fence's section: a drawer across the screen that scrolls across a drawing kept wide enough to read
const sec = await S(async () => {
  const E = SBV2.engine, id = JSON.parse(E.layers()).layers.find(l => l.logs).id;
  const names = JSON.parse(E.feature_names(id)), xy = E.feature_points(id);
  const through = ["SB-9", "SB-10", "SB-11"];
  const pts = through.map(n => { const i = names.indexOf(n); return [xy[i * 2], xy[i * 2 + 1]]; });
  const fid = E.work_add_fence(new Float64Array(pts.flat()), through, "");
  await SBV2.section.open(fid);
  await SBV2.settled();
  const el = document.getElementById("section"), r = el.getBoundingClientRect(), d = el.querySelector(".draw");
  // the fence is in sight above the drawer: the middle of its box is the ground under the middle of what the drawer leaves
  const mid = [0, 1].map(k => (Math.min(...pts.map(p => p[k])) + Math.max(...pts.map(p => p[k]))) / 2);
  const g = E.pick(innerWidth / 2, r.top / 2);
  const under = Math.hypot(g[0] - mid[0], g[1] - mid[1]) / E.camera()[6];
  const out = { said: SBV2.section.said(), box: [r.left, r.top, r.right, r.bottom], scroll: [d.scrollWidth, d.clientWidth], card: getComputedStyle(document.getElementById("card")).display, doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight, scrollY], under, cam: Array.from(E.camera()) };
  E.work_remove(fid);
  SBV2.section.refresh();
  await new Promise(r => setTimeout(r, 100));
  return { ...out, gone: el.hidden };
});
check("a fence's section is a drawer inside the screen, above the tools, that scrolls across a drawing wide enough to read; the fence is in sight above it", !!sec.said && sec.said.holes.map(h => h.id).join() === "SB-9,SB-10,SB-11" && sec.said.w >= 600 && sec.scroll[0] > sec.scroll[1] && sec.box[0] >= 0 && sec.box[2] <= boot.inner[0] && sec.box[3] <= foot.t && sec.box[1] > 100 && sec.doc[0] === boot.inner[0] && sec.doc[1] === boot.inner[1] && sec.doc[2] === 0 && sec.under < 30 && sec.gone, `${JSON.stringify(sec.box)} · drawing ${sec.said?.w} px in ${sec.scroll[1]} · the fence's middle ${sec.under.toFixed(1)} px from the middle of the view above it`);

// ---- where the device is: a dot where the device says, through the State Plane projection; a refusal is said, and nothing is made up
const STOOD = [6371500, 2128900];
const STOOD_LL = await S(p => Array.from(SBV2.engine.to_lonlat(...p)), STOOD);
await S(() => { document.getElementById("card").hidden = true; });
await ctx.grantPermissions(["geolocation"]);
await ctx.setGeolocation({ longitude: STOOD_LL[0], latitude: STOOD_LL[1], accuracy: 6 });
const locateAt = () => S(() => { const r = document.getElementById("locate").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
const navBox = await rectOf("nav");
await page.touchscreen.tap(...(await locateAt()));
await page.waitForFunction(() => SBV2.locate.last().length === 4, null, { timeout: 30000 }).catch(() => {});
await S(() => SBV2.settled());
const here = await S(() => {
  const E = SBV2.engine, c = document.createElement("canvas");
  c.width = innerWidth; c.height = innerHeight;
  const g = c.getContext("2d", { willReadFrequently: true });
  E.set_flow(SBV2.ground.flow()); E.frame(performance.now());
  g.drawImage(SBV2.canvas, 0, 0, innerWidth, innerHeight);
  const d = g.getImageData(innerWidth / 2 - 3, innerHeight / 2 - 3, 7, 7).data;
  let blue = 0;
  for (let i = 0; i < d.length; i += 4) if (d[i + 2] > 170 && d[i + 2] > d[i] + 50) blue++;
  return { last: SBV2.locate.last(), cam: Array.from(E.camera()), on: SBV2.locate.on(), pressed: document.getElementById("locate").getAttribute("aria-pressed"), said: document.getElementById("toast").textContent, blue };
});
await page.screenshot({ path: path.join(SHOTS, "phone_here.png") });
check("the position button is in reach, and the dot is where the device says: on the ground, in the middle of the view, with how far off it may be", !!navBox && navBox.b <= foot.t && navBox.t >= 0 && here.on && here.pressed === "true" && here.last.length === 4 && Math.hypot(here.last[0] - STOOD[0], here.last[1] - STOOD[1]) < 0.05 && Math.abs(here.last[2] - 6 * 3937 / 1200) < 0.01 && here.last[3] === 0 && Math.hypot(here.cam[0] - STOOD[0], here.cam[1] - STOOD[1]) < 2 && here.cam[5] <= 900.5 && /^Position · within 20 ft\.$/.test(here.said) && here.blue >= 20, `${here.last.map(v => v.toFixed(2)).join(", ")} · eye ${Math.round(here.cam[5])} ft at ${Math.round(here.cam[0])}, ${Math.round(here.cam[1])} · "${here.said}" · ${here.blue} of 49 pixels blue`);
await page.touchscreen.tap(...(await locateAt()));
await page.waitForTimeout(200);
// a device that refuses
await S(() => { navigator.geolocation.watchPosition = (_ok, err) => { setTimeout(() => err({ code: 1, PERMISSION_DENIED: 1, TIMEOUT: 3 }), 20); return 7; }; });
const gone = await S(() => ({ on: SBV2.locate.on(), last: SBV2.locate.last().length, pressed: document.getElementById("locate").getAttribute("aria-pressed") }));
await page.touchscreen.tap(...(await locateAt()));
await page.waitForFunction(() => /refused/.test(document.getElementById("toast").textContent), null, { timeout: 10000 }).catch(() => {});
const refused = await S(() => ({ on: SBV2.locate.on(), last: SBV2.locate.last().length, pressed: document.getElementById("locate").getAttribute("aria-pressed"), said: document.getElementById("toast").textContent }));
check("a second tap takes the dot away; a refusal is said in words and leaves no dot", !gone.on && gone.last === 0 && gone.pressed === "false" && !refused.on && refused.last === 0 && refused.pressed === "false" && /^Position refused/.test(refused.said), refused.said);

// =====================================================================================
// A finger and a pencil: what a walk-through on this screen found, and drafting under a fingertip.
// (src/touch.ts, src/gesture.ts; the arithmetic alone is test/gesture.test.mjs.)
const wait = ms => page.waitForTimeout(ms);
const tapOn = async sel => { const p = await S(sel => { const e = document.querySelector(sel); if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }, sel); if (p) { await page.touchscreen.tap(...p); await wait(250); } return !!p; };
/** The controls in sight that do not answer a finger 19 px either side of their middle, each way: a control is 40 px to a finger.
 *  (One scrolled partly out of its own panel, or under a pinned neighbour, is not in sight.) */
const small = () => S(() => {
  const out = [];
  const pinned = h => { for (let a = h; a && a !== document.body; a = a.parentElement) if (getComputedStyle(a).position === "sticky") return true; return false; };
  const scrolls = e => { const c = getComputedStyle(e); return (/(auto|scroll)/.test(c.overflowY) && e.scrollHeight > e.clientHeight + 1) || (/(auto|scroll)/.test(c.overflowX) && e.scrollWidth > e.clientWidth + 1); };
  for (const c of document.querySelectorAll("button, select, input, summary, a[href], #table th, #table tbody tr, #layers .made li, #layers label.row, #palette li, #mode .d.switch, #ground .dome, #ground label")) {
    const r = c.getBoundingClientRect(), cs = getComputedStyle(c);
    if (!r.width || !r.height || c.disabled || c.closest("[hidden]") || cs.visibility === "hidden" || cs.pointerEvents === "none") continue;
    const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    if (cx - 20 < 0 || cy - 20 < 0 || cx + 20 > innerWidth || cy + 20 > innerHeight) continue;
    let cut = false;
    for (let a = c.parentElement; a && a !== document.body; a = a.parentElement) if (scrolls(a)) { const q = a.getBoundingClientRect(); if (cx - 20 < q.left - 1 || cy - 20 < q.top - 1 || cx + 20 > q.right + 1 || cy + 20 > q.bottom + 1) cut = true; }
    if (cut) continue;
    const label = c.matches("input") ? c.closest("label") : null;
    const mine = h => !!h && (h === c || c.contains(h) || (!!label && label.contains(h) && !h.closest("button")));
    const hits = [[0, 0], [-19, 0], [19, 0], [0, -19], [0, 19]].map(([dx, dy]) => document.elementFromPoint(cx + dx, cy + dy));
    if (!mine(hits[0]) || hits.some(h => h && !mine(h) && pinned(h))) continue;
    if (!hits.every(mine)) out.push(`${c.id ? "#" + c.id : c.tagName.toLowerCase() + (typeof c.className === "string" && c.className ? "." + c.className.split(" ")[0] : "")} "${(c.textContent || c.getAttribute("aria-label") || "").trim().slice(0, 16)}" ${Math.round(r.width)}x${Math.round(r.height)}`);
  }
  return out;
});
const tooSmall = [], audited = [];
const audit = async where => { audited.push(where); for (const s of await small()) tooSmall.push(`${where}: ${s}`); };
const hand = () => S(() => ({ ...SBV2.touch.state(), tool: JSON.parse(SBV2.engine.tool_state()), made: SBV2.tools.made().length, body: document.body.className, done: (() => { const d = document.getElementById("done"); return d.hidden ? null : [...d.querySelectorAll("button")].filter(b => !b.hidden).map(b => b.textContent + (b.getAttribute("aria-disabled") === "true" ? "?" : "")).join("/"); })() }));
// (the taps above opened cards that rose under the finger, each with buttons where the finger was)
const strays = await S(() => SBV2.tools.made().map(m => m.name));
check("a tap that opens a card presses nothing on the card that rises under the finger", strays.length === 0, strays.join(", "));
await S(async () => { document.getElementById("card").hidden = true; SBV2.engine.home(); SBV2.kick(); await SBV2.settled(); });
await audit("the view");

// ---- (1) the tools are inside the glass: the bar scrolls, undo and redo stay at its end, the tool in hand is in sight
const bar0 = await S(() => { const t = document.getElementById("tools"), r = t.getBoundingClientRect(); const at = id => { const e = t.querySelector(id), q = e.getBoundingClientRect(); return { l: q.left, r: q.right, hit: document.elementFromPoint(q.left + q.width / 2, q.top + q.height / 2) === e || e.contains(document.elementFromPoint(q.left + q.width / 2, q.top + q.height / 2)), h: q.height, w: q.width }; }; return { l: r.left, r: r.right, scroll: [t.scrollWidth, t.clientWidth, t.scrollLeft], distance: at('[data-tool="distance"]'), area: at('[data-tool="area"]'), undo: at("#undo"), redo: at("#redo"), redline: at('[data-tool="redline"]') }; });
check("the tools' bar is inside the glass, with Distance, Area, Undo and Redo whole and in reach, each 40 px", bar0.l >= 0 && bar0.r <= boot.inner[0] && [bar0.distance, bar0.area, bar0.undo, bar0.redo].every(b => b.hit && b.l >= bar0.l && b.r <= bar0.r + 0.5 && b.h >= 40 && b.w >= 40) && bar0.scroll[0] > bar0.scroll[1], `bar ${Math.round(bar0.l)}–${Math.round(bar0.r)} of ${boot.inner[0]}, ${bar0.scroll[0]} px of tools in ${bar0.scroll[1]}`);
// a finger drawn along the bar brings the rest of the tools under it
await touch("touchStart", [[250, tools.t + 25]]);
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[250 - k * 22, tools.t + 25]]); await wait(25); }
await touch("touchEnd", []);
await wait(500);
const bar1 = await S(() => { const t = document.getElementById("tools"), e = t.querySelector("#photoBtn"), q = e.getBoundingClientRect(), u = t.querySelector("#undo").getBoundingClientRect(); return { left: t.scrollLeft, photo: [q.left, q.right], undo: u.left, hit: document.elementFromPoint(q.left + q.width / 2, q.top + q.height / 2)?.closest("button") === e, redo: document.elementFromPoint(u.right + 20, u.top + 20)?.closest("button")?.id, cam: Array.from(SBV2.engine.camera()) }; });
check("a finger drawn along it scrolls it: the last tool comes in sight, clear of undo and redo, which have not moved", bar1.left > 100 && bar1.hit && bar1.photo[1] <= bar1.undo + 0.5 && Math.abs(bar1.undo - bar0.undo.l) < 0.5 && bar1.redo === "redo", `scrolled ${Math.round(bar1.left)} px; Photograph at ${bar1.photo.map(Math.round).join("–")}, undo from ${Math.round(bar1.undo)}`);
await S(() => { document.getElementById("tools").scrollLeft = 0; });
await wait(150);
await S(() => document.querySelector('#tools [data-tool="redline"]').click());
await wait(250);
const bar2 = await S(() => { const t = document.getElementById("tools"), e = t.querySelector('[data-tool="redline"]'), q = e.getBoundingClientRect(), u = t.querySelector("#undo").getBoundingClientRect(), r = t.getBoundingClientRect(); const o = { pressed: e.getAttribute("aria-pressed"), at: [q.left, q.right], room: [r.left, u.left], left: t.scrollLeft }; e.click(); return o; });
check("a tool taken up that was scrolled out of sight is scrolled into it", bar2.pressed === "true" && bar2.left > 0 && bar2.at[0] >= bar2.room[0] && bar2.at[1] <= bar2.room[1] + 0.5, `Redline at ${bar2.at.map(Math.round).join("–")} in ${bar2.room.map(Math.round).join("–")}`);
await S(() => { document.getElementById("tools").scrollLeft = 0; });

// ---- (4) the "?" on a phone: the gestures and the offline copy, not the keys; clear of the layers button; its own cross
await tapOn("#keysBtn");
const keys = await S(() => {
  document.getElementById("heads").scrollLeft = 0;
  const k = document.getElementById("keys"), r = k.getBoundingClientRect(), b = document.querySelector('#heads [data-topic="history"]').getBoundingClientRect(), n = document.getElementById("nav").getBoundingClientRect();
  const seen = e => getComputedStyle(e).display !== "none";
  const x = k.querySelector(".close").getBoundingClientRect();
  return { shown: !k.hidden, box: [r.left, r.top, r.right, r.bottom], kb: [...k.querySelectorAll("dl.kb")].filter(seen).length, hand: [...k.querySelectorAll("dl.hand dt")].filter(e => seen(e.parentElement)).map(e => e.textContent), offline: [...k.querySelectorAll("h3")].filter(seen).map(h => h.textContent), keep: !!k.querySelector(".offline button"), layers: document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2)?.closest("button")?.dataset.topic, nav: n.bottom, cross: [x.width, x.height], head: k.querySelector("header").textContent };
});
check("the ? opens the gestures and the offline copy as a sheet at the foot: no keys, the headers and the view's own buttons clear of it", keys.shown && keys.kb === 0 && keys.hand.length >= 8 && keys.hand.includes("hold · slide · lift") && keys.offline.includes("Offline copy") && keys.keep && keys.layers === "history" && keys.box[0] >= 0 && keys.box[2] <= boot.inner[0] && keys.box[1] >= keys.nav && keys.box[3] <= foot.t, `${keys.hand.length} gestures · ${keys.offline.join(", ")} · ${JSON.stringify(keys.box.map(Math.round))}`);
await audit("the gestures");
await tapOn("#keys .close");
check("and it has a cross of its own, 40 px, that puts it away", keys.cross[0] >= 40 && keys.cross[1] >= 40 && /Gestures/.test(keys.head) && (await S(() => document.getElementById("keys").hidden)));

// ---- (2) a layer's "⋯" is in sight without a hover, and opens what it opened
await tapOn("#brand");
await audit("Start");
for (const t of ["history", "levels", "tem", "borings", "map", "drainage", "design", "work", "areas"]) { await openHead(t); await audit(t); }
await S(() => SBV2.past.close());
const more = await S(() => { const r = [...document.querySelectorAll("#layers .row.on")].find(r => /Decision units/.test(r.textContent)) ?? document.querySelector('#layers .row[data-layer="framework/dus"]'); r.scrollIntoView({ block: "center" }); const m = r.querySelector(".more"), q = m.getBoundingClientRect(); return { at: [q.left + q.width / 2, q.top + q.height / 2], seen: getComputedStyle(m).opacity, size: [q.width, q.height] }; });
await page.touchscreen.tap(...more.at);
await wait(300);
const strip = await S(() => { const s = document.querySelector("#layers .strip"); return s ? { range: !!s.querySelector('input[type="range"]'), buttons: [...s.querySelectorAll("button")].map(b => b.textContent) } : null; });
check("a layer's ⋯ is in sight under a finger, 40 px, and a tap opens its opacity, Zoom to and Table", more.seen === "1" && more.size[0] >= 40 && more.size[1] >= 40 && !!strip && strip.range && strip.buttons.join() === "Zoom to,Table", `opacity ${more.seen}, ${more.size.join("x")} · ${strip?.buttons.join(", ")}`);
await audit("a layer's strip");

// ---- (6) the design storm's drawer: the panel steps aside, the summary is whole, the axis reads
await S(() => document.dispatchEvent(new CustomEvent("sbv2:storm")));
await page.waitForFunction(() => !!document.querySelector("#storm svg"), null, { timeout: 30000 }).catch(() => {});
await wait(300);
const storm = await S(() => { const s = document.getElementById("storm"), w = s.querySelector(".what"), r = s.getBoundingClientRect(), q = w.getBoundingClientRect(), h = s.querySelector("header").getBoundingClientRect(); return { panel: document.getElementById("layers").hidden, what: w.innerText, cut: w.scrollWidth > w.clientWidth + 1 || q.right > h.right || q.left < h.left, axis: [...s.querySelectorAll("svg text")].map(t => t.textContent), box: [r.left, r.top, r.right, r.bottom], nav: document.getElementById("nav").getBoundingClientRect().bottom }; });
check("the storm's drawer: the layers panel steps aside, what the storm is is said whole, and the axis's last number carries its unit", storm.panel && /^[\d.]+ in in \d+ h · .+/.test(storm.what) && !storm.cut && storm.axis.includes("24 h") && !storm.axis.includes("hours") && storm.box[0] >= 0 && storm.box[2] <= boot.inner[0] && storm.box[3] <= foot.t && storm.box[1] >= storm.nav, `"${storm.what}" · ${storm.axis.slice(-4).join(" ")} · ${JSON.stringify(storm.box.map(Math.round))}`);
await audit("the storm");
await page.screenshot({ path: path.join(SHOTS, "phone_storm.png") });
await S(() => document.querySelector("#storm .close").click());

// ---- (5) a card stops short of the view's own buttons, on this glass and on a taller one
const navClear = async () => {
  await S(async () => { SBV2.engine.home(); SBV2.kick(); await SBV2.settled(); });
  const at = await S(() => { for (let y = 120; y < innerHeight - 160; y += 6) for (let x = 20; x < innerWidth - 70; x += 6) { const d = JSON.parse(SBV2.engine.pick_features(x, y)).find(o => o.layer === "framework/dus"); if (d && d.inside) return [x, y]; } return null; });
  if (at) await page.touchscreen.tap(...at);
  await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
  await wait(400);
  await S(() => SBV2.settled());
  return S(() => { const c = document.getElementById("card").getBoundingClientRect(), n = document.getElementById("nav"); return { size: [innerWidth, innerHeight], card: [c.left, c.top, c.right, c.bottom], nav: n.getBoundingClientRect().bottom, hit: [...n.querySelectorAll("button")].map(b => { const q = b.getBoundingClientRect(); return !q.width || document.elementFromPoint(q.left + q.width / 2, q.top + q.height / 2)?.closest("button") === b ? "" : b.id; }).filter(Boolean), buttons: [...n.querySelectorAll("button")].filter(b => b.offsetWidth).length }; });
};
const short = await navClear();
await audit("a card");
await S(() => { document.getElementById("card").hidden = true; });
await page.setViewportSize({ width: 390, height: 844 });
await wait(400);
const tall = await navClear();
await S(() => { document.getElementById("card").hidden = true; });
await page.setViewportSize({ width: boot.inner[0], height: boot.inner[1] });
await wait(400);
check("a card leaves every one of the view's own buttons — compass, 3D, walking, Home, Locate — in reach, on this glass and on one 844 px tall", [short, tall].every(v => v.buttons >= 5 && v.hit.length === 0 && v.card[1] >= v.nav && v.card[3] - v.card[1] >= 150), [short, tall].map(v => `${v.size.join("x")}: buttons to ${Math.round(v.nav)}, card from ${Math.round(v.card[1])}${v.hit.length ? " · covered: " + v.hit.join(",") : ""}`).join(" · "));

// ---- drafting under a fingertip ---------------------------------------------------------------
// bare ground: nothing to snap to but what is drawn here
const layersWere = await S(async () => { const E = SBV2.engine, on = JSON.parse(E.layers()).layers.filter(l => l.on && !/^mywork\//.test(l.id)).map(l => [l.id, l.opacity]); for (const [id] of on) E.set_layer(id, false, 1); E.fly(6371500, 2128900, 0, 90, 1200, 0); SBV2.kick(); await SBV2.settled(); return on; });
const ground = (x, y) => S(([x, y]) => Array.from(SBV2.engine.pick(x, y)).slice(0, 2), [x, y]);
const far = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const ftPx = await S(() => SBV2.engine.camera()[6]);
await tapOn('#tools [data-tool="distance"]');
const armed = await hand();
// press, hold, slide, lift: the magnifier while the finger is down, one point where it lifted
const [P0, P1] = [[120, 420], [168, 384]];
const camA = await S(() => Array.from(SBV2.engine.camera()));
await touch("touchStart", [P0]);
await page.waitForFunction(() => SBV2.touch.state().loupe, null, { timeout: 30000 }).catch(() => {});
const up = await hand();
const glass = await S(() => { const c = document.querySelector("#loupe canvas"), r = document.getElementById("loupe").getBoundingClientRect(), d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data; const seen = new Set(); for (let i = 0; i < d.length; i += 4 * 97) seen.add((d[i] >> 4) << 8 | (d[i + 1] >> 4) << 4 | d[i + 2] >> 4); const m = (c.width >> 1) + Math.round(c.width / 12); const k = 4 * ((c.height >> 1) * c.width + m); return { box: [r.left, r.top, r.width, r.height], colours: seen.size, arm: [d[k], d[k + 1], d[k + 2]] }; });
await page.screenshot({ path: path.join(SHOTS, "phone_loupe.png") });
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[P0[0] + (P1[0] - P0[0]) * k / 8, P0[1] + (P1[1] - P0[1]) * k / 8]]); await wait(40); }
await wait(250);
const slid = await hand();
const [gDown, gLift] = [await ground(...P0), await ground(...P1)];
await touch("touchEnd", []);
await wait(250);
const down1 = await hand();
const camB = await S(() => Array.from(SBV2.engine.camera()));
check("a finger held still with a tool in hand raises the magnifier above itself: the view's own picture round the point, a crosshair on it", armed.tool?.kind === "distance" && armed.done === null && up.loupe && up.at.join() === P0.join() && up.centre[0] === P0[0] && up.centre[1] === P0[1] - 96 && Math.round(glass.box[2]) === 120 && up.copies >= 1 && glass.colours >= 12 && glass.arm.every(v => v > 200) && up.blunt === 1 && up.tool.points === 0, `glass ${glass.box.map(Math.round).join(",")} · ${glass.colours} colours · copied ${up.copies}×, the last in ${up.copyMs.toFixed(2)} ms`);
check("it follows the finger as it slides, and the view does not move under it", slid.loupe && slid.at.join() === P1.join() && slid.centre[1] === P1[1] - 96 && slid.copies > up.copies && slid.tool.points === 0 && far(camA, camB) < 1e-6 && Math.abs(camA[5] - camB[5]) < 1e-6, `${slid.copies - up.copies} more copies`);
check("the lift places one point, and the magnifier is gone", down1.tool.points === 1 && !down1.loupe && down1.at === null && down1.done === "Cancel/Undo point/Done?" && /sketching/.test(down1.body), `${down1.done}`);
// a quick tap, its lift sent on a timer while the page is held up for 600 ms: by the glass's clock it is still a tap
await S(() => { addEventListener("pointerdown", () => { const t = performance.now(); while (performance.now() - t < 600); }, { once: true, capture: true }); });
const T0 = [250, 470];
const sent = touch("touchStart", [T0]);
await new Promise(r => setTimeout(r, 70));
const lifted = touch("touchEnd", []);
await Promise.all([sent, lifted]);
await wait(500);
const tapped = await hand();
check("a tap whose lift the page hears of 600 ms late is still a tap: a point, and no magnifier", tapped.tool.points === 2 && tapped.copies === slid.copies && !tapped.loupe && tapped.done === "Cancel/Undo point/Done", `${tapped.tool.points} points · ${tapped.tool.text}`);
// two fingers during a placement: nothing is placed, and the two are the view's pinch
await touch("touchStart", [[200, 300]]);
await page.waitForFunction(() => SBV2.touch.state().loupe, null, { timeout: 30000 }).catch(() => {});
const before2 = await hand();
await touch("touchStart", [[200, 300], [280, 300]]);
await wait(120);
const during2 = await hand();
for (let k = 1; k <= 6; k++) { await touch("touchMove", [[200 - k * 8, 300], [280 + k * 8, 300]]); await wait(30); }
await touch("touchEnd", []);
await S(() => SBV2.settled());
const after2 = await hand();
const camC = await S(() => Array.from(SBV2.engine.camera()));
check("a second finger drops the placement — nothing is placed — and the two fingers zoom the view", before2.loupe && !during2.loupe && during2.tool.points === 2 && after2.tool.points === 2 && camC[5] < camB[5] * 0.8, `${after2.tool.points} points still · range ${Math.round(camB[5])} -> ${Math.round(camC[5])} ft`);
await S(async ([x, y, r]) => { SBV2.engine.fly(x, y, 0, 90, r, 0); SBV2.kick(); await SBV2.settled(); }, [camB[0], camB[1], camB[5]]);
// the bar under the thumb: Undo point takes the tap's point back, Done keeps the line
await tapOn("#done .back");
const undone = await hand();
const P2 = [300, 440];
await touch("touchStart", [P2]);
await wait(600);
await touch("touchEnd", []);
await wait(250);
const two = await hand();
const gSecond = await ground(...P2);
await audit("a sketch in hand");
await page.screenshot({ path: path.join(SHOTS, "phone_sketch.png") });
const toolsHid = await S(() => getComputedStyle(document.getElementById("tools")).visibility);
await tapOn("#done .go");
const kept = await S(() => { const m = SBV2.tools.made(); return { n: m.length, last: m[m.length - 1], tool: JSON.parse(SBV2.engine.tool_state()), bar: document.getElementById("done").hidden, tools: getComputedStyle(document.getElementById("tools")).visibility, undo: !document.getElementById("undo").disabled }; });
const line = kept.last?.pts ?? [];
check("Undo point takes the last point back; Done keeps the line, its points where the finger lifted — not where it went down", undone.tool.points === 1 && two.tool.points === 2 && toolsHid === "hidden" && kept.n === armed.made + 1 && kept.last.kind === "distance" && line.length === 2 && far(line[0], gLift) < 0.5 * ftPx && far(line[0], gDown) > 30 * ftPx && far(line[1], gSecond) < 0.5 * ftPx && kept.bar && kept.tools === "visible" && kept.undo, `${kept.n} made, the last ${kept.last?.name} ${kept.last?.text}: first point ${(far(line[0] ?? [0, 0], gLift) / ftPx).toFixed(2)} px from the lift, ${(far(line[0] ?? [0, 0], gDown) / ftPx).toFixed(0)} px from the press`);
// a pencil places at once, as fine as a mouse; a finger that comes down while its tip is down is the palm
const pen = (type, x, y) => cdp.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, pointerType: "pen" });
const copies0 = (await hand()).copies;
const gPen = await ground(140, 300);
// (its press and its lift are sent together: how long the tip was down is the glass's to say, not this script's)
await Promise.all([pen("mousePressed", 140, 300), pen("mouseReleased", 140, 300)]);
await wait(250);
const penned = await hand();
await pen("mousePressed", 300, 330);
await page.touchscreen.tap(200, 440);
await touch("touchStart", [[220, 250]]);
for (let k = 1; k <= 4; k++) await touch("touchMove", [[220 + k * 12, 250]]);
await touch("touchEnd", []);
await wait(450);
const palmed = await hand();
const camD = await S(() => Array.from(SBV2.engine.camera()));
await pen("mouseReleased", 300, 330);
await wait(200);
await page.touchscreen.tap(200, 440);
await wait(300);
const after = await hand();
check("a pencil places where its tip is, at once and with no magnifier; a touch while the tip is down is the palm's — it places nothing and moves nothing — and a finger's again once the tip, however long it rested, has lifted and placed its own point", penned.tool?.points === 1 && penned.pointer === "pen" && penned.blunt === 1 && penned.copies === copies0 && palmed.tool.points === 1 && !palmed.loupe && far(camD, camB) < 1e-6 && after.tool.points === 3 && /touch/.test(after.body), `pencil: ${penned.tool?.points} point; the palm's tap and drag: ${palmed.tool.points}; the tip lifted and a finger afterwards: ${after.tool.points}`);
await tapOn("#done .stop");
const stopped = await hand();
check("Cancel drops the sketch, puts the tool down and its bar away", stopped.tool === null && stopped.done === null && stopped.made === kept.n && !/tooled|sketching/.test(stopped.body), stopped.body);

// ---- per event, not per device: a finger's reach is a finger's, a pencil's a pencil's, on the same glass
const pt = await S(([x, y]) => { const g = SBV2.engine.pick(x, y); const id = SBV2.engine.work_add("point", new Float64Array([g[0], g[1]]), "Mark"); SBV2.tools.touched(); document.getElementById("card").hidden = true; return id; }, [150, 250]);
await S(() => SBV2.settled());
await pen("mousePressed", 150 + 11, 250);
await pen("mouseReleased", 150 + 11, 250);
await wait(400);
const byPen = await S(() => ({ card: document.getElementById("card").hidden ? "" : document.querySelector("#card header b")?.textContent, blunt: SBV2.touch.state().blunt }));
await page.touchscreen.tap(150 + 11, 250);
await wait(500);
const byFinger = await S(() => ({ card: document.getElementById("card").hidden ? "" : document.querySelector("#card header b")?.textContent, blunt: SBV2.touch.state().blunt }));
check("11 px off a point: a pencil's tap misses it, a finger's is on it — each event by its own pointer", pt > 0 && byPen.card === "" && byPen.blunt === 1 && /^Mark/.test(byFinger.card) && byFinger.blunt === 2, `pencil: "${byPen.card}" · finger: "${byFinger.card}"`);

// ---- a finger held with no tool in hand: on something of one's own, its card; on bare ground, the ground's
await S(() => { document.getElementById("card").hidden = true; });
const mid = await S(([a, b]) => { const c = SBV2.engine.camera(); const at = p => [innerWidth / 2 + (p[0] - c[0]) / c[6], innerHeight / 2 - (p[1] - c[1]) / c[6]]; const [p, q] = [at(a), at(b)]; return [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2]; }, line.length === 2 ? line : [[0, 0], [0, 0]]);
await touch("touchStart", [mid]);
await wait(800);
const heldCard = await S(() => (document.getElementById("card").hidden ? "" : document.querySelector("#card header")?.textContent));
await touch("touchEnd", []);
await wait(300);
const stays = await S(() => (document.getElementById("card").hidden ? "" : document.querySelector("#card header b")?.textContent));
await S(async () => { document.getElementById("card").hidden = true; await SBV2.settled(); });
const G = [90, 470];
const gAt = await ground(...G);
await touch("touchStart", [G]);
await wait(800);
await touch("touchEnd", []);
await wait(700);
await S(() => SBV2.settled());
const gcard = await S(g => { const c = document.getElementById("card"), r = c.getBoundingClientRect(), cam = SBV2.engine.camera(); const rows = Object.fromEntries([...c.querySelectorAll("dt")].map(d => [d.textContent, d.nextElementSibling?.textContent])); return { head: c.hidden ? "" : c.querySelector("header").textContent, rows, top: r.top, at: [innerWidth / 2 + (g[0] - cam[0]) / cam[6], innerHeight / 2 - (g[1] - cam[1]) / cam[6]], z: SBV2.engine.ground_at(g[0], g[1]), acts: [...c.querySelectorAll(".acts button")].map(b => b.textContent), made: SBV2.tools.made().length }; }, gAt);
await audit("the ground's card");
await page.screenshot({ path: path.join(SHOTS, "phone_ground.png") });
check("held on a line of one's own: its card, while the finger is still down, and it stays when the finger lifts", new RegExp(kept.last?.name ?? "—").test(heldCard) && stays === kept.last?.name, heldCard);
check("held on bare ground: the ground's card — where, how high, how steep, which way it faces — and the place moved into sight above it", /^Ground\s*E [\d,]+\s+N [\d,]+/.test(gcard.head) && Math.abs(parseFloat(gcard.rows["Elevation"].replace(/,/g, "")) - gcard.z) < 0.06 && /°/.test(gcard.rows["Slope"] ?? "") && !!gcard.rows["Faces"] && gcard.rows["Ground from"] === "the lidar survey" && gcard.acts.join() === "Keep as a point,Stand here" && G[1] > gcard.top && gcard.at[1] < gcard.top - 20 && gcard.at[1] > 0 && Math.abs(gcard.at[0] - G[0]) < 3, `${gcard.head} · ${gcard.rows["Elevation"]} · ${gcard.rows["Slope"]} · faces ${gcard.rows["Faces"]} · now at ${gcard.at.map(Math.round).join(", ")}, the card's top at ${Math.round(gcard.top)}`);
await tapOn("#card .acts button");
await wait(300);
const keptPt = await S(() => { const m = SBV2.tools.made(); return { n: m.length, last: m[m.length - 1], head: document.querySelector("#card header b")?.textContent, history: Array.from(SBV2.engine.work_history()) }; });
const undoPt = await S(() => { const what = SBV2.engine.work_undo(); SBV2.tools.touched(); return { what, n: SBV2.tools.made().length }; });
check("Keep as a point makes a point of one's own there, its card open: one edit, taken back by one undo", keptPt.n === gcard.made + 1 && keptPt.last.kind === "point" && far(keptPt.last.at, gAt) < 0.01 && keptPt.head === keptPt.last.name && undoPt.n === gcard.made && !!undoPt.what, `${keptPt.last?.name} · undo: ${undoPt.what}`);

// ---- a shape being changed has its Done under the thumb; a redline is one finger's stroke, whatever a second does
const editing = await S(id => { document.getElementById("card").hidden = true; SBV2.tools.edit(id); return SBV2.tools.editing(); }, kept.last?.id ?? -1);
await wait(250);
const editBar = await hand();
await tapOn("#done .go");
const edited = await S(() => ({ editing: SBV2.tools.editing(), bar: document.getElementById("done").hidden }));
check("a shape being changed has Done under the thumb and nothing else, and Done ends the change", editing && editBar.done === "Done" && editBar.tool?.kind === "edit" && !edited.editing && edited.bar, `${editBar.done}`);
await S(() => document.querySelector('#tools [data-tool="redline"]').click());
const inkFt = await S(() => SBV2.engine.camera()[6]);
await touch("touchStart", [[80, 200]]);
for (let k = 1; k <= 5; k++) await touch("touchMove", [[80 + k * 12, 200 + k * 4]]);
await touch("touchStart", [[140, 220], [260, 420]]);
for (let k = 6; k <= 10; k++) await touch("touchMove", [[80 + k * 12, 200 + k * 4], [260, 420 - (k - 5) * 8]]);
await touch("touchEnd", []);
await wait(300);
const inked = await S(() => { const m = SBV2.tools.made(), last = m[m.length - 1]; document.querySelector('#tools [data-tool="redline"]').click(); return { n: m.length, kind: last?.kind, length: parseFloat((last?.rows.find(r => r[0] === "Length")?.[1] ?? "").replace(/,/g, "")), cam: Array.from(SBV2.engine.camera()), tool: SBV2.engine.tool_state() }; });
const drawn = Math.hypot(120, 40) * inkFt;
check("a redline under a finger is one stroke, the whole of it: a second finger neither restarts it nor moves the view", inked.kind === "redline" && inked.n === gcard.made + 1 && Math.abs(inked.length - drawn) < drawn * 0.06 && Math.abs(inked.cam[6] - inkFt) < 1e-9 && inked.tool === "null", `${inked.length} ft drawn of ${drawn.toFixed(1)}`);

// ---- on foot: the stick under a thumb walks while another finger looks round; and a tour's line fits the glass
await S(() => { document.getElementById("card").hidden = true; SBV2.engine.walk_start(6371700, 2128600, 40, 2, 0); SBV2.kick(); });
await S(() => SBV2.settled());
const onFoot = await S(() => { const r = document.getElementById("stick").getBoundingClientRect(), l = document.getElementById("walk").getBoundingClientRect(), w = SBV2.engine.walk(); return { mid: [r.left + r.width / 2, r.top + r.height / 2], line: [l.left, l.right, l.top], at: [w[8], w[9], w[2]], look: getComputedStyle(document.querySelector("#walk .hold")).display, wide: innerWidth }; });
await audit("on foot");
await touch("touchStart", [onFoot.mid]);
await touch("touchMove", [[onFoot.mid[0], onFoot.mid[1] - 46]]);
await page.waitForFunction(([x, y]) => { const w = SBV2.engine.walk(); return Math.hypot(w[8] - x, w[9] - y) > 5; }, onFoot.at, { timeout: 120000 }).catch(() => {});
// (sent together: a finger that is slow to move is one held still, which asks what is there)
await Promise.all([touch("touchStart", [[onFoot.mid[0], onFoot.mid[1] - 46], [300, 420]]), ...[1, 2, 3, 4, 5, 6].map(k => touch("touchMove", [[onFoot.mid[0], onFoot.mid[1] - 46], [300 - 15 * k, 420]]))]);
const both = await S(() => ({ az: SBV2.engine.walk()[2], wish: SBV2.walk.state().wish }));
await touch("touchEnd", []);
await S(() => SBV2.settled());
const stood = await S(() => ({ w: Array.from(SBV2.engine.walk()), wish: SBV2.walk.state().wish }));
check("on foot the stick under a thumb walks while another finger looks round, and both let go is at rest", Math.hypot(stood.w[8] - onFoot.at[0], stood.w[9] - onFoot.at[1]) > 5 && both.wish[1] > 0.9 && Math.abs(both.az - onFoot.at[2]) > 4 && stood.w[4] === 0 && stood.wish[1] === 0 && onFoot.line[0] >= 0 && onFoot.line[1] <= onFoot.wide && onFoot.look === "none", `${Math.hypot(stood.w[8] - onFoot.at[0], stood.w[9] - onFoot.at[1]).toFixed(0)} ft, turned ${(both.az - onFoot.at[2]).toFixed(0)}°`);
await S(() => { SBV2.engine.walk_stop(0); SBV2.views.tours.play("On foot"); SBV2.engine.tour_run(false, true); SBV2.kick(); });
await wait(400);
await audit("a tour");
const tourBox = await rectOf("tour");
await S(() => { SBV2.views.tours.stop(); SBV2.kick(); });
await S(() => SBV2.settled());
check("a tour's line fits across the glass", !!tourBox && tourBox.l >= 0 && tourBox.r <= onFoot.wide && tourBox.b <= boot.inner[1], JSON.stringify(tourBox));

// ---- the rest of what a finger meets: every control in sight is 40 px
await S(() => { document.getElementById("card").hidden = true; });
await openHead("work");
await S(() => { document.querySelector("#layers .made")?.scrollIntoView({ block: "center" }); });
const aside = await S(() => ({ walking: !!SBV2.engine.walk()[0], shown: ["stick", "walk", "riser"].filter(id => document.getElementById(id)?.offsetWidth) }));
await wait(250);
const madeList = await S(() => { const b = document.querySelector("#layers .made li button"); return b ? getComputedStyle(b).opacity : ""; });
await audit("what was made");
await tapOn("#layers .close");
await S(async ids => { const E = SBV2.engine; for (const [id, o] of ids) E.set_layer(id, true, o); const logs = JSON.parse(E.layers()).layers.find(l => l.logs).id; E.set_layer(logs, true, 1); SBV2.kick(); await SBV2.settled(); const names = JSON.parse(E.feature_names(logs)), xy = E.feature_points(logs), through = ["SB-9", "SB-10", "SB-11"]; const fid = E.work_add_fence(new Float64Array(through.flatMap(n => { const i = names.indexOf(n); return [xy[i * 2], xy[i * 2 + 1]]; })), through, ""); await SBV2.section.open(fid); await SBV2.settled(); }, layersWere);
await audit("a fence's section");
await S(() => document.querySelector("#section .close").click());
await S(async () => { const E = SBV2.engine, l = JSON.parse(E.layers()).layers.find(l => l.logs); await SBV2.logsheet.open(l.id, l.logs, "SB-9"); await new Promise(r => setTimeout(r, 800)); });
await audit("a log sheet");
await page.screenshot({ path: path.join(SHOTS, "phone_logsheet.png") });
await S(() => document.querySelector("#logsheet .close").click());
check("on foot, the stick and its line step aside for the layers panel", aside.shown.length === 0, JSON.stringify(aside));
check("the cross on a row of what was made is in sight without a hover", madeList === "1");
check(`every control in sight answers a finger 40 px each way (${audited.length} screens: ${audited.join(", ")})`, tooSmall.length === 0, tooSmall.slice(0, 8).join(" | "));

check("nothing went wrong on the page", errors.length === 0, errors.slice(0, 3).join(" | "));
await browser.close();
srv.close();
console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
