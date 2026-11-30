// The design storm's drawer, in node: node test/storm.test.mjs
//
// The drawer works nothing out: it shows what the pack's builder ran. What it
// does decide — what became of a pond in words, where a chart's axis ends,
// which catchments are worth a row, the table someone keeps — is checked here
// on the chunk the builder wrote (../pack, when it is there) and on a small
// storm made by hand. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { axisTop, chart, fate, shown, stormCsv } from "../src/storm.ts";

const HERE = path.dirname(fileURLToPath(import.meta.url));
let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };

// ---- a chart's axis
check("an axis ends at a round number a little over the most it shows", [1034.8, 438.9, 0.7, 99, 100, 2400, 16.1].map(axisTop).join() === "1200,600,0.8,100,100,2400,20", [1034.8, 438.9, 0.7, 99, 100, 2400, 16.1].map(axisTop).join());
check("and nothing to show is still an axis", axisTop(0) === 1 && axisTop(NaN) === 1);

// ---- what became of a pond
const pond = (o) => ({ name: "P", catchment_ac: 10, inflow_acft: 2, inflow_peak_cfs: 5, start_ft: 100, peak_ft: 101, peak_t_h: 9, rise_ft: 1, rim_ft: 104, conduit_ft: 102.5, conduit: "pond culvert", overtops: false, through_conduit: false, peak_out_cfs: 0, balance_pct: 0, into: null, step_h: 0.1, level: [100, 101], ...o });
check("a pond that keeps its water says how much it had to spare, to its lowest way out", fate(pond({})) === "held, 1.50 ft to spare" && fate(pond({ conduit_ft: null, conduit: null })) === "held, 3.00 ft to spare", `${fate(pond({}))} | ${fate(pond({ conduit_ft: null, conduit: null }))}`);
check("one that reaches its conduit leaves through it, by name", fate(pond({ through_conduit: true, peak_ft: 102.6 })) === "out through pond culvert");
check("one that goes over its rim says so, whatever else", fate(pond({ overtops: true, through_conduit: true })) === "over its rim");

// ---- a storm made by hand
const cat = (name, area_ac, q) => ({ id: name, name, kind: "lake", area_ac, cn: 80, c: 0.4, q_in: 2, volume_acft: area_ac / 6, tc_min: 10, path_ft: 500, rational_cfs: null, i_inhr: null, peak_cfs: Math.max(...q), t_peak_h: 1, tc: [], step_h: 0.5, q });
const run = { id: "25:24", name: "25-year, 24-hour", ari: 25, hours: 24, p_in: 6.4, site: { area_ac: 120.002, cn: 80, volume_acft: 20, peak_cfs: 90, t_peak_h: 1, step_h: 0.5, q: [0, 40, 90, 30, 0] }, catchments: [cat("North", 100, [0, 30, 70, 20, 0]), cat("South", 20, [0, 10, 20, 10, 0]), cat("A puddle", 0.002, [0, 0, 0, 0, 0])], ponds: [pond({ name: "Mill, the \"old\" pond" })], goes: [{ class: "lake", name: "Straight into Clear Lake", acres: 120, volume_acft: 20 }] };
const doc = { provisional: true, source: "provisional", distribution: "NRCS Type IA", default: "25:24", drains: true, grid_ft: 2, labels_ft: 8, assumptions: {}, cover: [{ key: "grass", name: "Grass", acres: 120, cn: 79, hsg: "C", c: 0.35 }], storms: [run] };
check("a depression a few cells across is not a row", shown(run).map(c => c.name).join() === "North,South");
const svg = chart(run, 400, 200);
check("the chart draws the site's line and one a catchment shown, on an axis that holds them", (svg.match(/<path /g) ?? []).length === 3 && svg.includes(">100<") && svg.includes("<title>Site</title>") && svg.includes("<title>South</title>") && !svg.includes("puddle"), `${(svg.match(/<path /g) ?? []).length} lines`);
const csv = stormCsv(doc, run);
check("the table to keep has the site, every catchment, the ponds, where the water goes and the cover; a name with a comma or a quote is quoted", csv.includes("Site,120.002,80,,20,,90,1,\n") && csv.includes("A puddle,0.002") && csv.includes('"Mill, the ""old"" pond",10,2,100,101,1,104,102.5,pond culvert,"held, 1.50 ft to spare",0') && csv.includes("Straight into Clear Lake,120,20") && csv.includes("Grass,120,79,C") && csv.includes("PROVISIONAL"), csv.split("\n").length + " lines");

// ---- the chunk the builder wrote, when the pack has been built here
const packDir = path.resolve(HERE, "../../pack/http");
const built = fs.existsSync(packDir) && fs.readdirSync(packDir).map(f => path.join(packDir, f)).find(f => { const b = fs.readFileSync(f); return b.length < 2e6 && b.subarray(0, 14).toString() === '{"assumptions"' && b.includes('"storms"'); });
if (built) {
  const d = JSON.parse(fs.readFileSync(built, "utf8"));
  const r = d.storms.find(s => s.id === d.default);
  check("the pack's own storms: the default is among them, and its chart and table are made", !!r && chart(r, 600, 230).includes("<path ") && stormCsv(d, r).split("\n").length > 20, `${d.storms.length} storms`);
  const herman = r.ponds.find(p => /Herman/.test(p.name)), frog = r.ponds.find(p => /Frog/.test(p.name));
  check("in it the impoundment holds its water under its pipes, and Frog Pond leaves through its culvert", /^held, 4\.\d\d ft to spare$/.test(fate(herman)) && fate(frog) === "out through pond culvert", `${fate(herman)} | ${fate(frog)}`);
  check("its catchments shown are the three the drainage map draws", shown(r).length === 3 && r.catchments.length >= 3, shown(r).map(c => c.name).join(" | "));
} else console.log("(no pack built here: the pack's own storms are not read)");

console.log(bad ? `${bad} FAILED` : "all passed");
process.exit(bad ? 1 : 0);
