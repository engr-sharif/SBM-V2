// The TEM model as a file ParaView or VisIt opens.
//
// The whole interpolated model leaves as a legacy-ASCII VTK structured grid
// (the current app's js/temexport.js `vtk`, which its `modelVtk` hands to the
// browser as SBMM_TEM_model.vtk): a point per node and layer at the layer's
// mid-depth under the model's own ground, in State Plane feet and NAVD88
// feet. The points are written as doubles because the eastings are 6.37
// million feet and a 32-bit float is good to half a foot there. The layers
// run UP, the deepest first, so the elevation rises with k and no cell is
// inside out. A structured grid has a point everywhere, so each carries five
// values: the resistivity, its log10, the depth, the layer and whether the
// model reaches there — where it does not, `valid` is 0, the resistivity -1
// and its log10 -9.

/** The model as the `tem` job answers it, with the survey's layer depths. */
export type VtkModel = {
  /** Nodes across and down. */
  nx: number;
  ny: number;
  /** The first node, world feet, and the spacing of the nodes both ways. */
  x0: number;
  y0: number;
  dx: number;
  /** Layers, and each one's top and bottom below ground, feet. */
  nl: number;
  top_ft: ArrayLike<number>;
  bot_ft: ArrayLike<number>;
  /** The model's own ground at each node, feet. */
  surf: ArrayLike<number>;
  /** Whether a node is inside the model's reach (non-zero). */
  mask: ArrayLike<number>;
  /** log10 of the resistivity, layer by layer, a node at a time; NaN where there is none. */
  log: ArrayLike<number>;
};

/** The methods' names as the file's header says them (js/geophys.js METHOD_NAME). */
export const METHOD_NAME: Record<string, string> = { krig: "Ordinary kriging", mc: "Minimum curvature", idw: "Inverse distance", nn: "Nearest neighbour" };

/** The model as a VTK file; `title` is the name of the method that made it, as its header line says it. */
export function modelVtk(m: VtkModel, title = ""): string {
  const { nx, ny, nl } = m, N = nx * ny, n = N * nl;
  const out = [
    "# vtk DataFile Version 3.0",
    `SBMM TEM resistivity model; ${title}; EPSG:6418 ftUS, NAVD88 ft; a point per node and layer mid-depth; valid=0 outside the model`,
    "ASCII", "DATASET STRUCTURED_GRID", `DIMENSIONS ${nx} ${ny} ${nl}`, `POINTS ${n} double`,
  ];
  // k runs UP: the deepest layer first, so z increases with k.
  const mid = (l: number) => (m.top_ft[l]! + m.bot_ft[l]!) / 2;
  for (let k = 0; k < nl; k++) {
    const l = nl - 1 - k, row: string[] = [];
    for (let id = 0; id < N; id++)
      row.push((m.x0 + (id % nx) * m.dx).toFixed(2) + " " + (m.y0 + Math.floor(id / nx) * m.dx).toFixed(2) + " " + (m.surf[id]! - mid(l)).toFixed(2));
    out.push(row.join("\n"));
  }
  out.push(`POINT_DATA ${n}`);
  const scalar = (name: string, type: string, f: (id: number, l: number) => string) => {
    out.push(`SCALARS ${name} ${type} 1`, "LOOKUP_TABLE default");
    for (let k = 0; k < nl; k++) {
      const l = nl - 1 - k, row = new Array<string>(N);
      for (let id = 0; id < N; id++) row[id] = f(id, l);
      out.push(row.join(" "));
    }
  };
  const at = (id: number, l: number) => m.log[l * N + id]!;
  const ok = (id: number, l: number) => !!m.mask[id] && at(id, l) === at(id, l);
  scalar("resistivity_ohm_m", "float", (id, l) => (ok(id, l) ? String(+Math.pow(10, at(id, l)).toPrecision(5)) : "-1"));
  scalar("log10_resistivity", "float", (id, l) => (ok(id, l) ? at(id, l).toFixed(4) : "-9"));
  scalar("depth_ft", "float", (_id, l) => mid(l).toFixed(2));
  scalar("layer", "int", (_id, l) => String(l + 1));
  scalar("valid", "int", (id, l) => (ok(id, l) ? "1" : "0"));
  return out.join("\n") + "\n";
}
