// The login, in a browser, by itself: what is seen while the password is asked for, and every way through it.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/login.mjs [shots]
//
// The page is built here with gate.ts, login.ts and the page's own HTML and styles, and with nothing behind them: no
// engine, no site. IT IS BUILT WITH A PASSWORD OF THE TEST'S OWN (its hash is handed to the build), so the whole way in
// can be walked without the app's password being known here or its gate being any the weaker. "The app" says it has
// started when the test says so.
//
// With `shots` it also writes the scene at fixed moments to test/shots/login_*.png: to be looked at.

import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build } from "vite";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url)), ROOT = path.resolve(HERE, ".."), SHOTS = path.join(HERE, "shots");
const CHROME = process.env.CHROME_BIN || (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);
const WORD = "a word of the test's own", HASH = crypto.createHash("sha256").update("SBMM/OU1/gate/v1|" + WORD).digest("hex");
let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const OUT = fs.mkdtempSync(path.join(os.tmpdir(), "login-"));
const main = `import { gate } from "${ROOT}/src/gate.ts"; import { login } from "${ROOT}/src/login.ts"; import "${ROOT}/src/tokens.css"; import "${ROOT}/src/style.css"; import "${ROOT}/src/shell.css"; import "${ROOT}/src/login.css";
const t = performance.now(), g = gate(login); globalThis.G = g; g.unlocked.then(() => { globalThis.shown = performance.now(); }); globalThis.took = performance.now() - t;
globalThis.keys = 0; document.addEventListener("keydown", () => { globalThis.keys++; });
if (!/wait/.test(location.search)) g.status("Ready");`;
const alone = { name: "alone", enforce: "pre", resolveId: i => (/src\/main\.ts$/.test(i) ? "\0alone.js" : null), load: i => (i === "\0alone.js" ? main : null) };
for (const mode of ["production", "portable"]) await build({ root: ROOT, mode, logLevel: "error", define: { __GATE_HASH__: JSON.stringify(HASH) }, build: { outDir: path.join(OUT, mode), emptyOutDir: true }, plugins: [alone] });
{ // as build.mjs does: a page that opens from a folder has no module scripts
  const f = path.join(OUT, "portable/index.html");
  fs.writeFileSync(f, fs.readFileSync(f, "utf8").replace(/<script type="module" crossorigin src="([^"]+)"><\/script>/, '<script defer src="$1"></script>').replace(/ crossorigin/g, ""));
}
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const srv = http.createServer((q, s) => fs.readFile(path.join(OUT, "production", q.url.split("?")[0].replace(/\/$/, "/index.html")), (e, d) => { s.writeHead(e ? 404 : 200, { "content-type": MIME[path.extname(q.url.split("?")[0]) || ".html"] ?? "application/octet-stream" }); s.end(d); }));
await new Promise(r => srv.listen(0, r));
const URL_ = `http://localhost:${srv.address().port}/`;

const browser = await chromium.launch({ headless: false, executablePath: CHROME, args: ["--use-angle=swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"] });
/** A page at the login. `o`: what the browser is like, and `before`, run in it first. */
async function open(o = {}, url = URL_) {
  const { before, arg, ...ctx } = o, c = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...ctx }), p = await c.newPage(), said = [];
  p.on("pageerror", e => said.push(e.message));
  p.on("console", m => { if (/error|warning/.test(m.type()) && !/Driver Message/.test(m.text())) said.push(m.text()); });
  if (before) await p.addInitScript(before, arg);
  await p.goto(url);
  await p.waitForFunction("globalThis.G !== undefined");
  return { p, said, close: () => c.close() };
}
const drawn = p => p.waitForFunction(() => document.getElementById("gate").classList.contains("drawn"), null, { timeout: 60000 }).then(() => true, () => false);
const gone = p => p.waitForFunction(() => document.getElementById("gate").hidden, null, { timeout: 30000 }).then(() => true, () => false);
const see = p => p.evaluate(() => { const g = document.getElementById("gate"); return { up: !g.hidden, cls: g.className, canvases: g.querySelectorAll("canvas").length, locked: G.locked, focus: document.activeElement?.id, note: g.querySelector(".note").textContent, record: localStorage.getItem("sbmm.gate.v1") !== null }; });
/** Lets go of the gate from inside the page, by its own clock (a press sent from here is late on a busy machine): how long it was going. `hurry`: with a key pressed as soon as it is. */
const leave = (p, hurry = false) => p.evaluate(hurry => new Promise(r => {
  const g = document.getElementById("gate");
  let t = 0;
  new MutationObserver(() => {
    if (!t && /leaving/.test(g.className)) { t = performance.now(); if (hurry) setTimeout(() => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })), 60); }
    if (g.hidden) r(Math.round(performance.now() - t));
  }).observe(g, { attributes: true });
  g.querySelector("form").requestSubmit();
}), hurry);
const enter = async (p, w) => { await p.fill("#gatePw", w); await p.keyboard.press("Enter"); };

{ // a wrong word, the right one, and back again
  const { p, said, close } = await open();
  const lit = await drawn(p), at = await see(p), first = await p.evaluate(() => globalThis.took);
  check(lit && at.up && at.locked && at.focus === "gatePw", "the gate goes up with the site drawn behind it and the field ready to type in", JSON.stringify(at));
  // (the less of two: on a machine that is busy with something else either can be anything)
  const twice = await open(), took = Math.min(first, await twice.p.evaluate(() => globalThis.took));
  await twice.close();
  check(took < 150, "putting it up holds the page's own start for no time to speak of", `${took.toFixed(0)} ms`);
  await p.keyboard.type("not it");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => document.querySelector("#gate .note").textContent);
  const no = await see(p);
  check(no.up && no.locked && !no.record && /not the password/.test(no.note) && /wrong/.test(no.cls), "a wrong password is refused in words", no.note);
  check((await p.evaluate(() => globalThis.keys)) > 0 && (await p.evaluate(() => { const s = getComputedStyle(document.querySelector("#gate .note")); return s.opacity === "1" && s.visibility === "visible"; })), "and they can be read");
  await p.fill("#gatePw", WORD);
  const way = await p.evaluate(() => new Promise(r => {
    const g = document.getElementById("gate"), t0 = performance.now(), out = {};
    new MutationObserver(() => { const t = Math.round(performance.now() - t0); if (/leaving/.test(g.className)) out.left ??= t; if (/down/.test(g.className)) out.down = true; if (!G.locked) out.open ??= t; if (g.hidden) r({ ...out, over: t, shown: Math.round(globalThis.shown - t0) }); }).observe(g, { attributes: true });
    g.querySelector("form").requestSubmit();
  }));
  const after = await see(p);
  check(way.down && way.over - way.left > 1200 && way.over - way.left < 2600 && way.left < 700, "the right one goes down through the points, once and for about a second and a half", JSON.stringify(way));
  check(way.shown - way.left > 500 && way.shown - way.left < 1000 && way.shown < way.over, "whoever waits for it is told as the app begins to show, not after", `${way.shown - way.left} ms in`);
  check(!after.up && !after.locked && after.record && after.canvases === 0, "and the canvas is given back when it is over");
  await p.evaluate(() => G.lock());
  await drawn(p);
  const again = await see(p);
  check(again.up && again.locked && !again.record && again.canvases === 1 && /again/.test(again.cls) && again.note === "", "locked, it goes up again, the short way", JSON.stringify(again));
  await p.fill("#gatePw", WORD);
  const cut = await leave(p, true);
  check(cut < 600, "a key while it is going is the end of it", `${cut} ms`);
  check(said.length === 0, "nothing was complained of", said.join(" | "));
  await close();
}
{ // let in before the app is there
  const { p, close } = await open({}, URL_ + "?wait");
  await p.waitForTimeout(500);
  const slow = await see(p);
  check(slow.canvases >= 1 && !/drawn/.test(slow.cls), "in software, a still picture stands in until the app has started", JSON.stringify(slow));
  await enter(p, WORD);
  await p.waitForFunction(() => /holding/.test(document.getElementById("gate").className));
  await p.waitForTimeout(400);
  const held = await see(p);
  check(held.up && !held.locked && held.record, "let in before there is anything to go to, it waits, and says what for", await p.textContent("#gate .state"));
  await p.evaluate(() => G.status("Loading the site · 1.2 MB"));
  check((await see(p)).up && /1\.2 MB/.test(await p.textContent("#gate .state")), "how the load is going is said meanwhile");
  await p.evaluate(() => G.status("Ready"));
  check(await gone(p), "and goes when there is");
  await close();
}
{ // the app could not start: what it says of that is behind the gate
  const { p, close } = await open({}, URL_ + "?wait");
  await enter(p, WORD);
  await p.waitForFunction(() => /holding/.test(document.getElementById("gate").className));
  await p.evaluate(() => G.status("The site did not load"));
  check(await gone(p), "a start that failed is not waited for: the gate gets out of the way of what it says");
  await close();
}
{ // remembered
  const { p, close } = await open({ before: h => { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); const W = Worker; globalThis.made = 0; globalThis.Worker = class extends W { constructor(...a) { super(...a); globalThis.made++; } }; }, arg: HASH });
  await p.waitForTimeout(300);
  const at = await see(p);
  check(!at.up && !at.locked && at.canvases === 0 && (await p.evaluate(() => globalThis.made)) === 0, "a visit that is remembered never starts it");
  await close();
}
{ // no graphics to draw it with
  const { p, said, close } = await open({ before: () => { const get = OffscreenCanvas.prototype.getContext; void get; delete HTMLCanvasElement.prototype.transferControlToOffscreen; } });
  await p.waitForFunction(() => /flat/.test(document.getElementById("gate").className));
  const px = await p.evaluate(() => { const c = document.querySelector("#gate canvas"), d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i + 1] > 60) n++; return n / (d.length / 4); });
  check(px > 0.02 && px < 0.6, "without WebGL2 there is a still picture of the same ground", `${(px * 100).toFixed(0)} % of it lit`);
  await enter(p, WORD);
  check((await gone(p)) && said.length === 0, "and the way in is as good", said.join(" | "));
  await close();
}
{ // reduced motion
  const { p, close } = await open({ reducedMotion: "reduce" });
  await drawn(p);
  const still = await p.evaluate(() => document.getElementById("gate").getAnimations({ subtree: true }).filter(a => a.playState === "running").length);
  check(still === 0, "asked for less motion, nothing on it moves");
  await p.fill("#gatePw", WORD);
  const over = await leave(p);
  check(over < 700 && !/down/.test((await see(p)).cls), "and it fades, and no more", `${over} ms`);
  await close();
}
{ // a phone, and the keyboard on its glass
  const { p, close } = await open({ viewport: { width: 393, height: 852 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const at = () => p.evaluate(() => { const r = q => document.querySelector(q).getBoundingClientRect(), f = r("#gate .field"), h = r("#gate h1"), b = r("#gate .field button"); return { left: f.left, right: innerWidth - f.right, foot: f.bottom, title: h.right, wide: document.documentElement.scrollWidth, tall: document.documentElement.scrollHeight, finger: Math.min(b.width, b.height), font: parseFloat(getComputedStyle(document.querySelector("#gatePw")).fontSize) }; });
  const a = await at();
  check(a.left >= 16 && a.right >= 16 && a.title <= 393 && a.wide <= 393 && a.tall <= 852 && a.finger >= 44 && a.font >= 16, "on a phone it all fits, under a finger, and the page does not zoom to the field", JSON.stringify(a));
  // (a browser on a desk has no such keyboard: its window is told to be what it would be over one)
  await p.evaluate(() => { Object.defineProperty(visualViewport, "height", { get: () => 500 }); Object.defineProperty(visualViewport, "offsetTop", { get: () => 0 }); visualViewport.dispatchEvent(new Event("resize")); });
  await p.waitForTimeout(200);
  const b = await at(), note = await p.evaluate(() => document.querySelector("#gate .note").getBoundingClientRect().bottom);
  check(b.foot < 500 && note < 500, "with the keyboard up, the field and what is said under it stand above it", `${Math.round(b.foot)}, ${Math.round(note)} of 500`);
  await close();
}
{ // from a folder
  const { p, said, close } = await open({}, pathToFileURL(path.join(OUT, "portable/index.html")).href);
  check(await drawn(p), "opened from a folder on the disk it is the same");
  await enter(p, WORD);
  check((await gone(p)) && said.length === 0, "and lets in", said.join(" | "));
  await close();
}
if (process.argv[2] === "shots") {
  fs.mkdirSync(SHOTS, { recursive: true });
  for (const [size, w, h, dpr] of [["desk", 1440, 900, 1], ["phone", 393, 852, 2]]) for (const [name, t, went] of [["0.2", 0.2], ["0.6", 0.6], ["1.2", 1.2], ["2.5", 2.5], ["still", 6], ["down_0.6", 6.6, 6], ["down_1.0", 7, 6]]) {
    const { p, close } = await open({ viewport: { width: w, height: h }, deviceScaleFactor: dpr });
    await drawn(p);
    await p.evaluate(async ([t, went]) => { const g = document.getElementById("gate"); if (went) g.classList.add("leaving", "down"); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); for (const a of g.getAnimations({ subtree: true })) { a.pause(); a.currentTime = (went ? (a instanceof CSSTransition ? t - went : 9) : t) * 1000; } await g.clock(t, went); }, [t, went]);
    await p.waitForTimeout(2500);
    await p.screenshot({ path: path.join(SHOTS, `login_${size}_${name}.png`) });
    await close();
  }
}
await browser.close();
srv.close();
fs.rmSync(OUT, { recursive: true, force: true });
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
