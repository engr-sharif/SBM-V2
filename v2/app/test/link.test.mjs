// A link to what is on the view (src/link.ts): node test/link.test.mjs
import { asked, linkTo } from "../src/link.ts";
import { urlPose } from "../src/viewstore.ts";
let fails = 0;
const check = (ok, what, note = "") => { console.log(ok ? "PASS" : "FAIL", what, ok ? "" : note); if (!ok) fails++; };
const seen = { view: { x: 6371500.04, y: 2129300.26, az: 45, el: 35.264, range: 1234.6 }, on: ["framework/dus", "invest/ds_borings2025", "bad id"], wear: "slope", contours: true, open: { layer: "invest/ds_borings2025", name: "SB-9 & co, 10%" } };
const url = linkTo("https://a.example/app/index.html?old=1#x", seen), q = url.slice(url.indexOf("?")), a = asked(q);
check(url.startsWith("https://a.example/app/index.html?view=6371500,2129300.3,45,35.3,1235&on=framework/dus,invest/ds_borings2025&ground=slope,1&open="), "a link says the view, the layers and the ground so that a person can read it", url);
check([...a.on].join() === "framework/dus,invest/ds_borings2025" && a.ground.wear === "slope" && a.ground.contours && a.open.name === "SB-9 & co, 10%" && a.open.layer === "invest/ds_borings2025", "and is read back as it was written", JSON.stringify([...a.on]));
const p = urlPose(new URLSearchParams(q).get("view"), { box: [6368100, 2122800, 6377800, 2131700], far: 20000 });
check(p && Math.abs(p.x - 6371500) < 0.1 && Math.abs(p.range - 1235) < 0.1, "its view is the one the address already takes");
check(linkTo("x", { ...seen, wear: "photo", contours: false, open: null, on: [] }) === "x?view=6371500,2129300.3,45,35.3,1235&on=", "the photograph and no card need no words; no layer on is said");
const none = asked(""), odd = asked("?on=<script>,framework/dus,../x&ground=lava&open=nobar");
check(none.on === null && none.ground === null && none.open === null, "an address that asks for nothing changes nothing");
check([...odd.on].join() === "framework/dus" && odd.ground.wear === "photo" && odd.open === null, "what is not a layer, a ground or a thing is passed over", JSON.stringify([...odd.on]));
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
