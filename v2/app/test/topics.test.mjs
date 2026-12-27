// Every layer has one place, under a header somebody would look for it under.
import assert from "node:assert/strict";
import fs from "node:fs";
import { GROUPS, PLACES_TO_START, TOPICS, groupsOf, seatOf } from "../src/topics.ts";

let n = 0;
const ok = (what, yes, more = "") => { n++; assert.ok(yes, `${what} ${more}`); console.log(`PASS ${what}`); };
const at = id => seatOf({ id, label: id }).group;

ok("the four big investigations come first across the top", TOPICS.slice(1, 5).map(t => t.label).join() === "History,Water levels,TEM,Borings");
ok("the groundwater map leads its header, by the name it is asked for", at("invest/water_table") === "levels/table" && groupsOf("levels")[0].id === "levels/table" && seatOf({ id: "invest/water_table", label: "Water table through time" }).name === "Groundwater map");
ok("decision units and piles are under Areas, the wells under Water levels", at("framework/dus") === "areas/cleanup" && at("framework/piles") === "areas/cleanup" && at("invest/monitoring_wells_95") === "levels/wells");
ok("a layer nobody has placed is still somewhere", at("invest/something_new") === "areas/other" && seatOf({ id: "invest/something_new", label: "New (12)" }).name === "New");
ok("every group a layer can go to exists, and is under its own header", GROUPS.every(g => g.id.startsWith(`${g.topic}/`)) && new Set(GROUPS.map(g => g.id)).size === GROUPS.length);
ok("the excavation limits lead the residential design", seatOf({ id: "design/gis_exc", label: "" }).order < seatOf({ id: "design/gis_repo", label: "" }).order && seatOf({ id: "design/isopach", label: "" }).order < seatOf({ id: "design/gis_repo", label: "" }).order);
ok("the first four places to start are the big ones", PLACES_TO_START.filter(p => p.big).length === 4 && PLACES_TO_START.slice(0, 4).every(p => p.big));
// against the pack, where it has been built: none of its layers falls to "Other"
const list = new URL("./fixtures/layer_ids.json", import.meta.url);
const ids = JSON.parse(fs.readFileSync(list, "utf8"));
const lost = ids.filter(id => at(id) === "areas/other");
ok(`none of the pack's ${ids.length} layers is left without a place`, lost.length === 0, lost.join());
const groups = new Set(ids.map(at));
ok("no group is empty but Other", GROUPS.every(g => groups.has(g.id) || g.id === "areas/other"), GROUPS.filter(g => !groups.has(g.id)).map(g => g.id).join());
ok("the rows a long group leads with are layers of the pack, and in it", GROUPS.filter(g => g.few).length > 0 && GROUPS.every(g => (g.few ?? []).every(id => ids.includes(id) && at(id) === g.id)));
console.log(`${n} passed`);
