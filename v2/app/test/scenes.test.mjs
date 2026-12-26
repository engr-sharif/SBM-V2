// The scenes that can be watched, on made tables: node test/scenes.test.mjs
import { ok, strictEqual as is, deepStrictEqual as same } from "node:assert";
import { along, capping, filling, storming, ticks, track } from "../src/scenes.ts";

const near = (a, b, e = 1e-6) => ok(Math.abs(a - b) <= e, `${a} is not ${b}`);
const AC = 43560;

// between the rows of a table, and held at its ends
near(along([0, 10, 30], [1, 2, 6], 20), 4);
is(along([0, 10], [1, 2], -5), 1);
is(along([0, 10], [1, 2], 50), 2);
near(along([0, 5, 5, 10], [0, 1, 3, 4], 5), 3);
same(ticks(0, 30), [0, 5, 10, 15, 20, 25, 30]);
same(ticks(3, 17), [5, 7.5, 10, 12.5, 15].filter(t => t <= 17));

// water: a basin of 10 acres that widens to 20 at 5 ft; it leaves at 3 ft and goes over at 5
const stage = Array.from({ length: 25 }, (_, i) => { const d = i * 0.25; return { level: 100 + d, area_ft2: (10 + 2 * d) * AC, storage_ft3: (10 * d + d * d) * AC, extra: false, via: null }; });
const f = filling({ water: "Pond", stage, rim: 105, out: { level: 103, through: "two pipes" }, levels: [{ name: "crest", level: 104.2 }, { name: "inverts", level: 103 }], note: "n" });
is(f.level(0), 100);
ok(f.level(1) >= 105.4 && f.level(1) <= 105.75, "a little past the rim and no further");
near(f.axis.to, 10 * (f.level(1) - 100) + (f.level(1) - 100) ** 2, 1e-6);
same(f.marks.map(m => m.name), ["leaves by two pipes", "crest", "over the rim"]);
// the level at a mark is the mark's own; and it slows as the water spreads
near(f.level(f.marks[0].at), 103, 0.01);
near(f.level(f.marks[2].at), 105, 0.01);
ok(f.level(0.1) - f.level(0) > f.level(1) - f.level(0.9));
ok(/ft to the first way out/.test(f.say(0).more) && /leaving by two pipes/.test(f.say(f.marks[0].at + 0.02).more) && /over the rim/.test(f.say(1).more));
is(filling({ water: "x", stage: stage.slice(0, 2), rim: null, out: null, levels: [], note: "" }), null);

// a storm: a triangle of runoff peaking at 10 h, a pond that comes up 2 ft and over its rim
const q = Array.from({ length: 80 }, (_, i) => { const h = (i + 0.5) * 0.5; return h < 10 ? 10 * h : Math.max(0, 100 - 5 * (h - 10)); });
const run = { name: "25-year", hours: 24, p_in: 6.4, site: { q, step_h: 0.5, peak_cfs: 100, t_peak_h: 10, volume_acft: 1 },
  ponds: [{ name: "Green", start_ft: 50, peak_ft: 52, peak_t_h: 12, rim_ft: 51, conduit_ft: null, overtops: true, step_h: 1, level: Array.from({ length: 40 }, (_, i) => 50 + Math.min(2, (i + 1) / 6)) }, { name: "Dry", start_ft: 9, peak_ft: 9, peak_t_h: 0, rim_ft: 12, conduit_ft: null, overtops: false, step_h: 1, level: null }] };
const s = storming(run, u => u * u, "n");
ok(s.axis.to >= 24 && s.axis.to <= 40);
const at = h => h / s.axis.to;
near(s.flow(at(5)), 50, 0.5);
near(s.ponds(at(6))[0].level, 51, 1e-9);
is(s.ponds(0)[0].level, 50);
is(s.raining(at(25)), 0);
ok(s.raining(at(23)) > s.raining(at(3)), "it rains hardest where the curve is steepest");
same(s.marks.map(m => m.name).sort(), ["Green over its rim", "peak 100 cfs", "rain ends"]);
ok(/6\.40 of 6\.40 in fallen/.test(s.say(1).more) && /Green \+1\.00 ft/.test(s.say(at(6)).more) && !/Dry/.test(s.say(at(6)).more));
is(storming({ ...run, site: { ...run.site, q: null } }, null, ""), null);

// a pit: 100 CY a foot for 10 ft from 200, then 300 CY of cap 3 ft thick
const c = capping("Pit", { from_ft: 199, yd3: [0, 0, 100, 200, 300, 400, 500, 600, 700, 800, 900], over_ft: 3, all_yd3: 1200 }, "n");
same(c.built(0.25), { level: 203, over: 3 });
near(c.built(900 / 1200).over, 3); near(c.built(1050 / 1200).over, 1.5); is(c.built(1).over, 0);
ok(c.built(0.9).level > 209 + 3 - 1e-9, "the fill is whole while the cap goes on");
is(c.marks[0].at, 0.75);
ok(/fill to 203 ft/.test(c.say(0.25).more) && /cap layers 1\.5 of 3\.0 ft/.test(c.say(0.875).more) && /filled and capped/.test(c.say(1).more));
// no cap layers: it is all fill
const bare = capping("Pit", { from_ft: 0, yd3: [0, 5, 9], over_ft: 0, all_yd3: 9 }, "");
is(bare.marks.length, 0); is(bare.built(0.99).over, 0);

// the picture: every name inside it, none on another, and nothing that is not a number
for (const x of [f, s, c]) for (const w of [260, 420, 700]) {
  const svg = track(x, w, 58);
  ok(!/NaN|undefined|Infinity/.test(svg));
  const all = [...svg.matchAll(/<text class="name" x="([\d.-]+)" y="(\d+)"( text-anchor="end")?>([^<]*)</g)].map(m => { const l = m[4].length * 5.7, a = m[3] ? +m[1] - l : +m[1]; return [a, a + l, +m[2]]; });
  for (const y of [10, 22]) {
    const names = all.filter(n => n[2] === y).sort((a, b) => a[0] - b[0]);
    ok(names.every(b => b[0] >= -1 && b[1] <= w + 1) && names.every((b, i) => !i || b[0] >= names[i - 1][1]), `${x.id} at ${w}: ${JSON.stringify(names)}`);
  }
  // as wide as the bar is, every mark has its name
  if (w === 700) is(all.length, x.marks.length, x.id);
}
console.log("scenes: ok");
