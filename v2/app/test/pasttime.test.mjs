// The strip of years, in node: where a hand along it is, and how a photograph is said (src/pasttime.ts).
import assert from "node:assert/strict";
import { NOW, between, dayOf, eased, monthOf, said, signed } from "../src/pasttime.ts";

const p = (id, date, what = "black-and-white film, 1:20,000", by = "USDA") => ({ ...NOW, id, label: date.slice(0, 4), date, what, by });
const stops = [p("past1958", "1958-08-26"), p("past1993", "1993-07-10"), p("past2005", "2005-06-22"), NOW];

// on a stop there is one photograph and nothing passing
for (let i = 0; i < stops.length; i++) for (const off of [-0.09, 0, 0.09]) assert.deepEqual(between(stops, i + off), { a: stops[i].id, b: stops[i].id, share: 0 }, `${i} ${off}`);
// halfway there are the two, half and half; and the share goes evenly from none to all
assert.deepEqual(between(stops, 0.5), { a: "past1958", b: "past1993", share: 0.5 });
assert.deepEqual(between(stops, 2.5), { a: "past2005", b: "", share: 0.5 });
let last = 0;
for (let t = 1.11; t < 1.89; t += 0.02) { const { a, b, share } = between(stops, t); assert.ok(a === "past1993" && b === "past2005" && share > last && share < 1); last = share; }
// past either end is the end
assert.equal(between(stops, -4).a, "past1958");
assert.deepEqual(between(stops, 99), { a: "", b: "", share: 0 });
assert.deepEqual(between([NOW], 0.5), { a: "", b: "", share: 0 });

assert.equal(dayOf("1958-08-26"), "26 August 1958");
assert.equal(monthOf("2005-06-02"), "Jun 2005");
assert.equal(said(stops[0]), "26 August 1958 · USDA · black-and-white film, 1:20,000");
assert.deepEqual([eased(2, 6, 0), eased(2, 6, 0.5), eased(2, 6, 1), eased(2, 6, 7)], [2, 4, 6, 6]);

// what a picture of the view says of it: nothing for the survey's own, and never one date for two pictures
const by = id => stops.find(s => s.id === id);
assert.deepEqual(signed({ a: "", b: "", share: 0, line: null }, by), []);
assert.deepEqual(signed({ a: "past1958", b: "past1958", share: 0, line: null }, by), ["Photograph: 26 August 1958 · USDA · black-and-white film, 1:20,000"]);
assert.deepEqual(signed({ a: "past1958", b: "", share: 1, line: null }, by), []);
assert.match(signed({ a: "past1958", b: "past1993", share: 0.4, line: null }, by)[0], /26 August 1958.*passing into 10 July 1993/);
const two = signed({ a: "past1958", b: "", share: 0, line: 0.5 }, by);
assert.equal(two.length, 2);
assert.match(two[0], /1958/);
assert.match(two[1], /30 January 2024 · Site survey · the survey's own/);
assert.deepEqual(signed({ a: "", b: "", share: 0, line: 0.5 }, by), []);

console.log("pasttime: ok");
