// Where everything is: the headers across the top, the groups in each, and
// what a layer is called there.
//
// The pack lists its layers by where they came from. Nobody looks for them
// that way, so this is the other way in: by what is being asked. Every layer
// has one place here; one that has none (a table brought in, a layer a later
// pack adds) falls to "Other" under Areas, and is never lost.
//
// Pure: no page, no engine. Tested in node (test/topics.test.mjs).

export type TopicId = "start" | "history" | "levels" | "tem" | "borings" | "map" | "drainage" | "areas" | "design" | "work";
export type Topic = { id: TopicId; label: string; /** Said under its name in the panel. */ says: string; /** Set apart as one of the big investigations, or the site, or one's own. */ set: "" | "data" | "site" | "mine" };
export type GroupId = `${TopicId}/${string}`;
export type Group = { id: GroupId; topic: TopicId; label: string; says: string; /** Open until it has been folded. */ open?: boolean; /** The rows it is known by, where it has many: the rest are behind "more". */ few?: readonly string[] };

export const TOPICS: readonly Topic[] = [
  { id: "start", label: "Start", says: "Sulphur Bank Mercury Mine · OU1", set: "" },
  { id: "history", label: "History", says: "The site from the air, 1958 to now", set: "data" },
  { id: "levels", label: "Water levels", says: "The water under the site, 2000 to 2025", set: "data" },
  { id: "tem", label: "TEM", says: "What the ground conducts: 1,032 soundings, 2026", set: "data" },
  { id: "borings", label: "Borings", says: "What is in the ground: logs, metals, waste", set: "data" },
  { id: "map", label: "Map", says: "The ground, what stands on it, and the light", set: "site" },
  { id: "drainage", label: "Drainage", says: "Where rain goes: ponds, drains and storms", set: "site" },
  { id: "areas", label: "Areas", says: "Cleanup areas, lots, and what EA mapped", set: "site" },
  { id: "design", label: "Design", says: "The pit cap, the excavations, the drawings", set: "site" },
  { id: "work", label: "My work", says: "What you have measured and drawn", set: "mine" },
];

export const GROUPS: readonly Group[] = [
  { id: "levels/table", topic: "levels", label: "Water table", says: "A map of the groundwater, round by round", open: true },
  { id: "levels/wells", topic: "levels", label: "Wells and samples", says: "Each well's water through time, and what is in it", open: true },
  { id: "tem/model", topic: "tem", label: "The model", says: "Resistivity at a depth, or between two", open: true },
  { id: "tem/finds", topic: "tem", label: "What it says of the site", says: "Conductive zones, and the base of the waste", open: true },
  { id: "tem/measured", topic: "tem", label: "Measured", says: "The soundings it was made from" },
  { id: "borings/holes", topic: "borings", label: "Borings and test pits", says: "Click one for its log", open: true },
  { id: "borings/waste", topic: "borings", label: "Bottom of the waste", says: "Interpolated between 111 places", open: true },
  { id: "borings/soil", topic: "borings", label: "Soil results", says: "What the laboratory and the XRF found" },
  { id: "map/names", topic: "map", label: "Names and contours", says: "", open: true },
  { id: "map/stands", topic: "map", label: "On the ground", says: "Trees, buildings, fences, poles", open: true },
  { id: "drainage/ponds", topic: "drainage", label: "Ponds and lake", says: "How full before they spill, and which way", open: true },
  { id: "drainage/drains", topic: "drainage", label: "Storm drains", says: "Inlets and pipes", open: true },
  { id: "drainage/runs", topic: "drainage", label: "Where the water goes", says: "Catchments, streams and flow paths" },
  { id: "drainage/storm", topic: "drainage", label: "Design storm", says: "Runoff, peaks and pond levels" },
  { id: "areas/cleanup", topic: "areas", label: "Cleanup areas", says: "Decision units, piles and named areas", open: true },
  { id: "areas/lots", topic: "areas", label: "Lots and boundaries", says: "", open: true },
  { id: "areas/mapped", topic: "areas", label: "Mapped by EA", says: "Buildings, roads, fences, utilities" },
  { id: "areas/survey", topic: "areas", label: "August 2026 survey", says: "Pipes, sandbag wall and pit" },
  { id: "areas/other", topic: "areas", label: "Other", says: "" },
  { id: "design/cap", topic: "design", label: "Northwest Pit cap", says: "A concept", open: true, few: ["framework/cap_3d_surface", "framework/cap_caplimit", "framework/cap_contours", "framework/cap_3d_depth"] },
  { id: "design/res", topic: "design", label: "Residential excavation", says: "EA, 2025", open: true },
  { id: "design/sheets", topic: "design", label: "Drawing sheets", says: "Laid on the ground, or flat to read" },
  { id: "design/check", topic: "design", label: "EA's ground against the lidar", says: "" },
  { id: "design/cad", topic: "design", label: "EA's CAD, as drawn", says: "Every layer of the drawing files" },
  { id: "work/made", topic: "work", label: "Measurements", says: "", open: true },
];

type Place = { group: GroupId; /** What it is called here, where the pack's own name says less. */ name?: string; says?: string; /** Words people use for it. */ words?: string };
/** In order: the first that a layer's id matches is its place, and the order they are listed in. */
const PLACES: readonly [RegExp, Place][] = [
  [/^invest\/water_table$/, { group: "levels/table", name: "Groundwater map", says: "The water table through the wells, any round since 2000", words: "groundwater water level levels potentiometric surface gradient table" }],
  [/^invest\/monitoring_wells/, { group: "levels/wells", name: "Monitoring wells", says: "Click one for its water, its levels and its chemistry", words: "well mw groundwater" }],
  [/^invest\/surface_water_samples/, { group: "levels/wells", name: "Surface water samples", words: "runoff pond chemistry" }],
  [/^invest\/tem_slice$/, { group: "tem/model", name: "Slice at a depth", says: "Resistivity across the site at one depth or elevation", words: "tem geophysics resistivity conductivity model depth" }],
  [/^invest\/tem_map$/, { group: "tem/model", name: "Interval, or top of the conductor", says: "Two depths reduced to one map", words: "tem geophysics conductance interval" }],
  [/^invest\/tem_seep$/, { group: "tem/finds", name: "Conductive zones", says: "From the impoundment to the lake", words: "tem seep seepage plume pathway" }],
  [/^invest\/tem_waste$/, { group: "tem/finds", name: "Base of waste", says: "The borings, and the TEM where it helps", words: "tem depth of waste" }],
  [/^invest\/tem_soundings/, { group: "tem/measured", name: "Soundings", says: "Click one for its own model", words: "tem geophysics" }],
  [/^invest\/soil_borings_2025/, { group: "borings/holes", name: "2025 borings", words: "geotech boring log sb drill" }],
  [/^invest\/test_pits_2025/, { group: "borings/holes", name: "2025 test pits", words: "tp trench" }],
  [/^invest\/borings_historical/, { group: "borings/holes", name: "Earlier borings, 1988–2024", words: "historic old" }],
  [/^invest\/test_pits_ea/, { group: "borings/holes", name: "EA test pits, 2023", words: "tp" }],
  [/^invest\/waste_bottom$/, { group: "borings/waste", name: "Bottom of waste", says: "How deep the waste goes", words: "thickness depth volume" }],
  [/^invest\/waste_bottom_error$/, { group: "borings/waste", name: "How sure that is", says: "Its standard error", words: "error uncertainty" }],
  [/^invest\/samples/, { group: "borings/soil", name: "Surface samples", says: "Mercury and arsenic at the piles", words: "mercury arsenic hg as lab" }],
  [/^invest\/soil_ea_mine/, { group: "borings/soil", name: "EA mine area, 2022–23", words: "mercury arsenic hg as lab" }],
  [/^invest\/ne_borrow/, { group: "borings/soil", name: "NE borrow area, 2025", words: "lab" }],
  [/^invest\/northwest_pile/, { group: "borings/soil", name: "Northwest pile, EPA 2009", words: "lab" }],
  [/^invest\/xrf_/, { group: "borings/soil", words: "xrf field" }],
  [/^base\/place_names/, { group: "map/names", name: "Names of places", words: "labels area names" }],
  [/^base\/contours_site/, { group: "map/names", name: "Survey contours, 10 ft", words: "elevation topography topo" }],
  [/^base\/contours_abp/, { group: "map/names", name: "Survey contours, 2 ft (piles)", words: "elevation topography topo" }],
  [/^base\/trees/, { group: "map/stands", words: "canopy vegetation" }],
  [/^base\//, { group: "map/stands" }],
  [/^design\/gis_water/, { group: "drainage/ponds", name: "Ponds, pit and lake", words: "herman impoundment frog green clear lake" }],
  [/^framework\/storm_nodes/, { group: "drainage/drains", name: "Inlets and outlets", words: "storm grate manhole culvert outfall" }],
  [/^framework\/storm_cad/, { group: "drainage/drains", name: "Pipes, surveyed or drawn", words: "storm culvert conduit drain" }],
  [/^framework\/storm_inferred/, { group: "drainage/drains", name: "Pipes, inferred", words: "storm culvert conduit drain" }],
  [/^framework\/water_goes/, { group: "drainage/runs", name: "Where each acre drains", words: "watershed catchment" }],
  [/^framework\/drainage_outlets/, { group: "drainage/runs", name: "Catchments, by outlet", words: "watershed basin" }],
  [/^framework\/drainage_capture/, { group: "drainage/runs", name: "Catchments, by first pond or inlet", words: "watershed basin" }],
  [/^framework\/drainage_paths/, { group: "drainage/runs", name: "Longest flow paths" }],
  [/^framework\/accum_streams/, { group: "drainage/runs", name: "Streams", words: "creek channel" }],
  [/^framework\/accum_raster/, { group: "drainage/runs", name: "Flow accumulation" }],
  [/^framework\/cover/, { group: "drainage/storm", name: "Land cover", says: "The curve numbers the runoff is worked out with", words: "curve number" }],
  [/^framework\/cap_/, { group: "design/cap", words: "nw pit cap cover" }],
  [/^framework\/dus/, { group: "areas/cleanup", name: "Decision units", words: "du abp area between piles" }],
  [/^framework\/piles/, { group: "areas/cleanup", name: "Waste piles", words: "abp stockpile" }],
  [/^invest\/site_areas/, { group: "areas/cleanup", name: "Named site areas", words: "kmz dam pit" }],
  [/^design\/gis_ou/, { group: "areas/lots", words: "ou1 ou4 boundary" }],
  [/^design\/gis_lots/, { group: "areas/lots", words: "residential property elem" }],
  [/^design\/gis_parcels/, { group: "areas/lots", words: "property apn" }],
  [/^design\/gis_(bldg|road|fence|util)/, { group: "areas/mapped" }],
  [/^invest\/survey_/, { group: "areas/survey" }],
  [/^design\/(isopach|gis_)/, { group: "design/res" }],
  [/^design\/sheet_/, { group: "design/sheets", words: "plan drawing" }],
  [/^design\/(eg_ea|borrow_eg)/, { group: "design/check" }],
  [/^design\/cad_/, { group: "design/cad", words: "autocad civil 3d dwg" }],
  [/^mywork\/features/, { group: "work/made" }],
  [/^mywork\//, { group: "work/made" }],
];
/** The residential design's leading rows, whatever order the pack has them in. */
const LED: readonly string[] = ["design/gis_exc", "design/isopach"];

/** A name without the count some carry. */
const bare = (label: string): string => label.replace(/\s*\([\d,]+\)$/, "");
export type Seat = { topic: TopicId; group: GroupId; name: string; says: string; words: string; order: number };
/** Where a layer is, and what it is called there. */
export function seatOf(l: { id: string; label: string }): Seat {
  const i = PLACES.findIndex(([re]) => re.test(l.id));
  const p: Place = i < 0 ? { group: "areas/other" } : PLACES[i]![1];
  const led = LED.indexOf(l.id);
  return { topic: p.group.split("/")[0] as TopicId, group: p.group, name: p.name ?? bare(l.label), says: p.says ?? "", words: p.words ?? "", order: led >= 0 ? i - 1 + led / 10 : i < 0 ? 1e3 : i };
}
export const topicOf = (id: string): Topic => TOPICS.find(t => t.id === id) ?? TOPICS[0]!;
export const groupsOf = (t: TopicId): Group[] => GROUPS.filter(g => g.topic === t);

/** The places to start from: each one press, a view and its layers and the header it lives under. The first four are the site's big investigations. */
export type Go = { id: string; topic: TopicId; name: string; says: string; big?: boolean; words?: string };
export const PLACES_TO_START: readonly Go[] = [
  { id: "history", topic: "history", name: "The site through time", says: "Aerial photographs, 1958 to now, side by side", big: true, words: "historic historical photo photograph aerial old compare then now" },
  { id: "levels", topic: "levels", name: "Water levels", says: "The groundwater map, 62 rounds, 2000 to 2025", big: true, words: "groundwater map water table wells" },
  { id: "tem", topic: "tem", name: "TEM model", says: "Resistivity under the site, cut open", big: true, words: "geophysics resistivity conductivity" },
  { id: "metals", topic: "borings", name: "Metals in the ground", says: "Mercury down 237 holes", big: true, words: "mercury arsenic soil contamination hg" },
  { id: "walk", topic: "start", name: "Walk the site", says: "Eye level, on the ground", words: "first person street" },
  { id: "tour", topic: "start", name: "The site in a minute", says: "A guided flight", words: "tour fly" },
  { id: "fill", topic: "drainage", name: "Fill the impoundment", says: "From today's level to its rim", words: "overtopping spill herman" },
  { id: "drains", topic: "drainage", name: "Where the rain goes", says: "Every acre, to its outlet", words: "drainage catchment" },
  { id: "cap", topic: "design", name: "Cap the pit", says: "The concept, built in lifts", words: "nw pit cover" },
  { id: "homes", topic: "design", name: "Residential design", says: "What is dug, lot by lot", words: "excavation lots" },
];
