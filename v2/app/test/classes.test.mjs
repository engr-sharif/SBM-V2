// A layer's classes put away, recoloured and remembered, in node: node test/classes.test.mjs
import { tinted, colourOf, matches, read, record, restore } from "../src/classes.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const line = { name: "V-STRM-STRC", stroke: { color: "#7FA7C9", width: 1.5 } };
const area = { name: "C-SITE-EXCV", stroke: { color: "#E4572E", width: 2 }, fill: "#E4572E22" };
const soft = { name: "Wash", fill: "rgba(46, 111, 214, 0.28)" };
const dot = { name: "Wells", point: { shape: "ring", size: 9, color: "#4FCE9B" } };

check(tinted(line, "#00ff00").stroke.color === "#00ff00" && line.stroke.color === "#7FA7C9", "another colour changes a line's stroke, and not the class it was made from");
check(tinted(area, "#00ff00").fill === "#00ff0022" && tinted(soft, "#102030").fill === "rgba(16, 32, 48, 0.28)", "a fill keeps how see-through it was, whichever way that was written", `${tinted(area, "#00ff00").fill} · ${tinted(soft, "#102030").fill}`);
check(tinted(dot, "#00ff00").point.color === "#00ff00" && tinted(dot, "#00ff00").point.shape === "ring", "a symbol keeps its shape");
check(tinted(line, undefined) === line && tinted(line, "green") === line, "no colour, or one that is not #rrggbb, leaves the class as it is");
check(colourOf(line) === "#7fa7c9" && colourOf(soft) === "#2e6fd6" && colourOf(dot) === "#4fce9b" && colourOf({ name: "x" }) === "#ffffff", "the colour a picker starts on is the class's own", `${colourOf(line)} ${colourOf(soft)}`);

const L = { label: "Storm (EA CAD)", sub: "EA native CAD", classes: [line, area] };
check(matches(L, "Design", ["storm"]) && matches(L, "Design", ["v-strm"]) && matches(L, "Design", ["design", "excv"]) && !matches(L, "Design", ["v-strm", "wells"]), "a layer is found by its own name, its group, or the name of one of its classes: every word typed must be somewhere");

check(JSON.stringify(read(null)) === "{}" && JSON.stringify(read("not json")) === "{}" && JSON.stringify(read("[1]")) === "{}" && read('{"a":{"away":["x"],"tints":{}}}').a.away[0] === "x", "a record that cannot be read is no record");
const r = record([line, area, dot], [1], [[2, "#ff0000"]]);
check(r.away.join() === "C-SITE-EXCV" && r.tints.Wells === "#ff0000" && record([line], [], []) === null, "what is kept is by name; a layer all as drawn keeps nothing", JSON.stringify(r));

// as they were left: by name, so a class that has moved in the list is still the one
globalThis.localStorage = { getItem: () => JSON.stringify({ "design/cad_storm": { away: ["C-SITE-EXCV", "gone"], tints: { "V-STRM-STRC": "#00ff00" } } }) };
const calls = [];
const n = restore({ set_class: (id, c, on, hex) => { calls.push([id, c, on, hex]); return true; } }, [{ id: "design/cad_storm", classes: [area, dot, line], away: [], tints: [] }, { id: "other", classes: [line], away: [], tints: [] }]);
check(n === 2 && JSON.stringify(calls) === JSON.stringify([["design/cad_storm", 0, false, ""], ["design/cad_storm", 2, true, "#00ff00"]]), "the classes are put as they were left, found by name wherever they now are; a name no longer there is passed over", JSON.stringify(calls));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
