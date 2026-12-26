// The keeping of the work: what is written, what is read back, and what is said when it cannot be.
import { countOf, keeper, latest, layDown, tooMany } from "../src/keep.ts";

let bad = 0;
const check = (ok, what, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };
const settle = () => new Promise(r => setTimeout(r, 15));

const shelf = (over = {}) => { const m = new Map(); return { m, get: async k => m.get(k) ?? null, put: async (k, v) => { m.set(k, v); }, drop: async k => { m.delete(k); }, keys: async () => [...m.keys()], ...over }; };
const small = () => { let v = null; return { get v() { return v; }, get: () => v, put: k => { v = k; }, drop: () => { v = null; } }; };
const list = n => JSON.stringify(Array.from({ length: n }, (_, i) => ({ id: i })));

check(latest(null, { text: "b", at: 1 }).text === "b" && latest({ text: "a", at: 5 }, { text: "b", at: 9 }).text === "b" && latest({ text: "a", at: 9 }, { text: "b", at: 9 }).text === "a" && latest(null, null) === null, "of two copies the one written last is the work");
check(countOf(list(3)) === 3 && countOf('{"features":[1,2],"layers":[1]}') === 3 && countOf("no") === 0, "a session's things are counted, layers of one's own among them");
check(layDown(0, 1e9, 5, 6) && !layDown(1e9 - 1000, 1e9, 5, 6) && layDown(1e9 - 1000, 1e9, 5, 0) && layDown(1e9 - 1000, 1e9, 10, 4) && !layDown(0, 1e9, 0, 5), "a version is laid down after a while, and before much is lost; never an empty one");
check(tooMany(["now", ...Array.from({ length: 23 }, (_, i) => `v:${1000 + i}`)]).join() === "v:1002,v:1001,v:1000", "the oldest versions beyond twenty are let go");

{
  const [b, s] = [shelf(), small()], said = [];
  let t = 1000;
  const k = keeper({ shelf: b, small: s, said: x => said.push(x), other: () => {}, now: () => t, channel: null });
  check(await k.first === null, "nothing kept is nothing");
  k.save(list(1)); k.save(list(2)); k.save(list(3)); await settle();
  check(b.m.get("now").text === list(3) && s.v.text === list(3) && k.state === "kept" && !said.length, "quick changes are written as the last of them, in both places");
  t = 2000; k.save(list(0)); await settle();
  const v = await k.versions();
  check(v.length === 1 && v[0].n === 3 && await k.version(v[0].at) === list(3), "what was there before it was all cleared is a version", JSON.stringify(v));
  const again = keeper({ shelf: b, small: s, said: () => {}, other: () => {}, now: () => t, channel: null });
  check((await again.first).text === list(0), "the next visit reads the last of it");
}
{
  // too large for the small store: the old text is not left there to be taken for the latest
  const [b, s] = [shelf(), small()];
  const k = keeper({ shelf: b, small: s, said: () => {}, other: () => {}, channel: null });
  k.save(list(1)); await settle();
  k.save(JSON.stringify([{ img: "x".repeat(1_600_000) }])); await settle();
  check(s.v === null && b.m.get("now").text.length > 1_600_000 && k.state === "kept", "work too large for the small store is in the database, and only there");
}
{
  const said = [];
  let full = true;
  const b = shelf({ put: async () => { if (full) throw new Error("no room"); } });
  const k = keeper({ shelf: b, small: { get: () => null, put: () => { throw new Error("no room"); }, drop: () => {} }, said: (x, why) => said.push([x, why]), other: () => {}, channel: null });
  k.save(list(1)); await settle();
  check(k.state === "failed" && said.at(-1)[0] === "failed" && said.at(-1)[1] === "no room", "a write that fails everywhere is said, with why");
  full = false; k.save(list(2)); await settle();
  check(k.state === "kept" && said.at(-1)[0] === "kept", "and is taken back when one succeeds");
  const only = keeper({ shelf: null, small: small(), said: (x, why) => said.push([x, why]), other: () => {}, channel: null });
  only.save(list(1)); await settle();
  check(only.state === "kept", "with no database the small store will do");
}
{
  // two tabs on one shelf
  const b = shelf(), heard = [], tabs = [];
  const channel = () => { const c = { onmessage: null, postMessage: d => { for (const x of tabs) if (x !== c) setTimeout(() => x.onmessage?.({ data: d }), 0); } }; tabs.push(c); return c; };
  let t = 10;
  const one = keeper({ shelf: b, small: small(), said: () => {}, other: x => heard.push(["one", x]), now: () => t++, channel: channel() });
  const two = keeper({ shelf: b, small: small(), said: () => {}, other: x => heard.push(["two", x]), now: () => t++, channel: channel() });
  await Promise.all([one.first, two.first]);
  one.save(list(3)); await settle();
  check(heard.length === 1 && heard[0][0] === "two" && heard[0][1] === list(3), "a tab reads again what another has written");
  two.save(list(4)); await settle();
  check(heard.length === 2 && heard[1][0] === "one" && heard[1][1] === list(4) && b.m.get("now").text === list(4), "and the other way, with nothing lost between them");
}
console.log(bad ? `${bad} FAILED` : "all passed");
process.exit(bad ? 1 : 0);
