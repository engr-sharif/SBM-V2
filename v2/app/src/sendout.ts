// What has been made, out of the app as a file: for a GIS, for CAD, for a spreadsheet.
//
// The engine writes it (`work_export`). A file's elevations are the survey's
// finest whatever the view is looking at: the ground under what was made is
// waited for first, and if some of it does not come the file says so by a line here.

import type { Engine } from "./pkg/sbmm_web.js";

export const OUTS = [
  ["geojson", "GeoJSON", "sbmm_features_wgs84.geojson", "application/geo+json", "GeoJSON in longitude and latitude (WGS84)"],
  ["geojson-6418", "State Plane", "sbmm_features_stateplane_6418.geojson", "application/geo+json", "GeoJSON in State Plane feet, EPSG:6418"],
  ["csv", "CSV", "sbmm_measurements.csv", "text/csv", "A table of what each measures"],
  ["dxf", "DXF", "sbmm_features_stateplane.dxf", "application/dxf", "A drawing (DXF R12) in State Plane feet, for AutoCAD or Civil 3D"],
] as const;
export type Out = (typeof OUTS)[number][0];

export async function sendOut(engine: Engine, kick: () => void, say: (text: string, ms?: number) => void, what: Out): Promise<boolean> {
  for (const t = performance.now(); !engine.work_sure() && performance.now() - t < 20_000;) { kick(); await new Promise(r => setTimeout(r, 80)); }
  if (!engine.work_sure()) say("The finest ground under some of these did not load: their elevations are from a coarser grid.", 6000);
  const text = engine.work_export(what);
  if (!text) return false;
  const [, , file, mime] = OUTS.find(o => o[0] === what)!;
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: mime }));
  a.download = file;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  return true;
}
