// The stage–storage chart and its CSV, in node: node test/stagechart.test.mjs
//
// The chart works nothing out: it draws the worker's stage table. What it does
// decide — where a level, an area and a storage go in the box, which marks are
// named and which only drawn, where the slider's cursor stands, the table
// someone keeps — is checked here on a small table made by hand, shaped like
// the impoundment's (an exact row at the pipe inverts, another at the sandbag
// crest, the rim between two rows). Prints PASS/FAIL lines; any FAIL exits 1.

import { BOX, cursorAt, labelled, marksOn, stageChart, stageCsv, stageGeom } from "../src/stagechart.ts";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

const AC = 43560;
const row = (level, ac, acft, extra = false, via = null) => ({ level, area_ft2: ac * AC, storage_ft3: acft * AC, extra, via });
const stage = [row(1336.45, 18, 0), row(1337.5, 19, 19.5), row(1339.5, 20.5, 59), row(1341.55, 22.2, 109.2, true, "herman pipe s"), row(1342.5, 23, 130.5), row(1343.54, 23.6, 153.8, true), row(1344.5, 24.2, 176.9)];
const marks = [
  { level: 1341.55, kind: "conduit", name: "2 pipes" },
  { level: 1343.84, kind: "rim", name: "rim" },
  { level: 1341.55, kind: "survey", name: "inverts" },
  { level: 1343.54, kind: "survey", name: "crest" },
  { level: 1400, kind: "rim", name: "off the table" },
];

// ---- the scales
const g = stageGeom(stage);
check("a table of one row is not a chart", stageGeom([stage[0]]) === null && stageChart([stage[0]], marks) === "");
check("the lowest level is at the left edge of the plot, the highest at the right", Math.abs(g.x(1336.45) - BOX.l) < 1e-9 && Math.abs(g.x(1344.5) - (BOX.w - BOX.r)) < 1e-9, `${g.x(1336.45)} ${g.x(1344.5)}`);
check("no storage is the foot of the plot and the most is its head", Math.abs(g.ys(0) - (BOX.h - BOX.b)) < 1e-9 && Math.abs(g.ys(176.9) - BOX.t) < 1e-9);
check("the area runs from its least to its most", Math.abs(g.ya(18) - (BOX.h - BOX.b)) < 1e-9 && Math.abs(g.ya(24.2) - BOX.t) < 1e-9 && g.aMin === 18 && g.aMax === 24.2);
const ys = [...g.storage.matchAll(/[ML]([\d.]+) ([\d.]+)/g)].map(m => [Number(m[1]), Number(m[2])]);
check("the storage curve has a point a row, rising as the level does", ys.length === stage.length && ys.every((p, i) => i === 0 || (p[0] > ys[i - 1][0] && p[1] < ys[i - 1][1])), JSON.stringify(ys.map(p => p[1])));
check("a level water no higher than the flat return still makes a chart", stageGeom([row(10, 1, 0), row(10.25, 1, 0)]) !== null);

// ---- the marks
const on = marksOn(g, marks);
check("a mark off the table is not drawn; the others are, lowest first", on.length === 4 && on.every((m, i) => i === 0 || m.level >= on[i - 1].level) && !on.some(m => m.name === "off the table"));
const lab = labelled(on);
const named = lab.map(m => m.name);
check("the rim and the way out are named; a surveyed level at the way out is left to its rule; one too near a name goes on the second line", named.includes("rim") && named.includes("2 pipes") && !named.includes("inverts") && lab.find(m => m.name === "crest")?.line === 1 && lab.find(m => m.name === "rim")?.line === 0, JSON.stringify(lab.map(m => [m.name, m.line, Math.round(m.x)])));
check("no two names on one line within reach of each other", lab.every(a => lab.every(b => a === b || a.line !== b.line || Math.abs(a.x - b.x) >= 34)));
check("and a third crowding both lines is left to its tooltip", labelled([{ kind: "rim", x: 100, level: 1 }, { kind: "conduit", x: 110, level: 0.9 }, { kind: "survey", x: 105, level: 0.95 }]).length === 2);
const svg = stageChart(stage, marks, "Herman Impoundment");
check("every mark on the table is a rule, with its level in its tooltip", (svg.match(/<line class="r /g) ?? []).length === 4 && svg.includes("<title>rim · 1,343.84 ft</title>") && svg.includes("<title>crest · 1,343.54 ft</title>"));
check("the exact rows (the surveyed ones and the way out) are dots on the storage curve", (svg.match(/class="d"/g) ?? []).length === 2);
check("the chart says what it is to a reader that cannot see it", /aria-label="Stage–storage of Herman Impoundment: 1,336.45 to 1,344.50 ft, up to 176.9 ac-ft and 24.2 ac, 7 rows"/.test(svg));
check("and its cursor waits, hidden, to be placed", /<g class="c" visibility="hidden">/.test(svg));

// ---- the cursor
const at = cursorAt(stage, stage[3]);
check("the slider's row puts the cursor at its level, on the storage curve", Math.abs(at.x - g.x(1341.55)) < 1e-9 && Math.abs(at.y - g.ys(109.2)) < 1e-9 && Math.abs(at.x - ys[3][0]) < 0.06 && Math.abs(at.y - ys[3][1]) < 0.06, JSON.stringify(at));

// ---- the table someone keeps
const csv = stageCsv(stage, [{ level: 1341.55, kind: "conduit", name: "first discharge · the two 24-in pipes" }, { level: 1343.84, kind: "rim", name: "rim spill" }, { level: 1343.54, kind: "survey", name: "sandbag crest, surveyed" }], "Herman Impoundment", "1-ft lidar (Jan 2024) · static, no inflow · planning-level");
const lines = csv.trimEnd().split("\n");
check("the CSV names the water and what the numbers rest on, then a header", lines[0] === 'Herman Impoundment,stage-storage,"1-ft lidar (Jan 2024) · static, no inflow · planning-level"' && lines[2].startsWith("level_ft,area_ac,storage_acft"), lines[0]);
check("a row a level of the table, in feet and acres to the thousandth", lines.length === 3 + stage.length + 2 + 3 && lines[3] === "1336.45,18.000,0.000,784080,0,,," && lines[6] === "1341.55,22.200,109.200,967032,4756752,yes,herman pipe s,first discharge · the two 24-in pipes", `${lines[3]} | ${lines[6]}`);
check("a field with a comma in it is quoted", lines[8].endsWith(',"sandbag crest, surveyed"'), lines[8]);
check("and every level marked follows, the rim between two rows among them", lines.slice(-3).join("|") === 'first discharge · the two 24-in pipes,1341.55|"sandbag crest, surveyed",1343.54|rim spill,1343.84', lines.slice(-3).join("|"));

if (bad) { console.log(`${bad} FAIL`); process.exit(1); }
console.log("all PASS");
