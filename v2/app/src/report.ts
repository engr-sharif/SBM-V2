// A sheet to print of what the user has made: the view as it stands, and each
// feature with what it measures.
//
// The numbers are the cards' own (the engine's): nothing is worked out here.
// The sheet is a document of its own, printed from a frame, so what prints is
// the sheet and not the page behind it. Volumes and earthworks on it are
// planning-level, and the sheet says so once, at its foot.

export type ReportItem = { name: string; kind: string; rows: [string, string][]; img?: string };
export type ReportAsk = {
  title: string;
  /** What the foot prints as the date. */
  date: string;
  /** The view as a picture (a data URL), or none. */
  figure?: string;
  /** What the figure shows, in a line. */
  caption?: string;
  items: ReportItem[];
  /** What the layers on the view say that is worked out, not drawn by hand: the TEM's slice, a map derived from it, its two interpretations; a concept design that is shown. */
  says?: ReportItem[];
  /** Who drew it up, for the title block. */
  by?: string;
};

const esc = (s: string) => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]!));
const KIND: Record<string, string> = { distance: "Distance", area: "Area", point: "Point", raindrop: "Raindrop", fence: "Fence", dimension: "Dimension", text: "Text", redline: "Redline", photo: "Photograph", tem: "TEM geophysics", soil: "In the ground", cap: "Concept design" };

export const REPORT_CSS = `
@page { size: letter portrait; margin: 0.5in; }
* { box-sizing: border-box; }
body { margin: 0; font: 10pt/1.35 system-ui, "Segoe UI", Helvetica, Arial, sans-serif; color: #111; }
header { display: flex; justify-content: space-between; align-items: flex-end; border-bottom: 2px solid #111; padding-bottom: 6px; margin-bottom: 10px; }
header h1 { margin: 0; font-size: 15pt; }
header .who { text-align: right; font-size: 8.5pt; color: #333; }
figure { margin: 0 0 12px; break-inside: avoid; }
figure img { display: block; width: 100%; border: 1px solid #999; }
figcaption { font-size: 8.5pt; color: #333; margin-top: 3px; }
section { break-inside: avoid; margin: 0 0 10px; padding-top: 6px; border-top: 1px solid #bbb; }
section h2 { margin: 0 0 3px; font-size: 11pt; display: flex; gap: 8px; align-items: baseline; }
section h2 span { font: 400 8.5pt/1 system-ui, sans-serif; color: #555; text-transform: uppercase; letter-spacing: 0.05em; }
table { border-collapse: collapse; width: 100%; }
td { padding: 1.5px 0; vertical-align: top; font-variant-numeric: tabular-nums; }
td.k { width: 38%; color: #444; }
section img { display: block; max-width: 3.4in; max-height: 2.6in; margin: 4px 0 0; border: 1px solid #999; }
footer { margin-top: 14px; padding-top: 5px; border-top: 1px solid #111; font-size: 8pt; color: #333; display: flex; justify-content: space-between; gap: 12px; }
`;

/** The sheet as a whole document. */
export function reportHtml(a: ReportAsk): string {
  const sec = (it: ReportItem) => {
    const rows = it.rows.filter(([, v]) => v !== "").map(([k, v]) => `<tr><td class="k">${esc(k)}</td><td>${esc(v)}</td></tr>`).join("");
    return `<section><h2>${esc(it.name)}<span>${esc(KIND[it.kind] ?? it.kind)}</span></h2>${rows ? `<table>${rows}</table>` : ""}${it.img ? `<img src="${esc(it.img)}" alt="">` : ""}</section>`;
  };
  const items = a.items.map(sec).join("");
  const says = (a.says ?? []).map(sec).join("");
  const n = a.items.length;
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${esc(a.title)}</title><style>${REPORT_CSS}</style></head><body>` +
    `<header><h1>${esc(a.title)}</h1><div class="who">${a.by ? `${esc(a.by)}<br>` : ""}${esc(a.date)}</div></header>` +
    (a.figure ? `<figure><img src="${esc(a.figure)}" alt=""><figcaption>${esc(a.caption ?? "")}</figcaption></figure>` : "") +
    says +
    (n ? items : says ? "" : `<p>Nothing has been made yet.</p>`) +
    `<footer><span>${n} ${n === 1 ? "feature" : "features"} · coordinates in State Plane feet (EPSG:6418), elevations NAVD88 · lidar ground, January 2024</span><span>volumes and earthworks are planning-level, 2 significant figures</span></footer>` +
    `</body></html>`;
}

/** Print a document from a frame of its own. */
export function printDoc(doc: string): void {
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  frame.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden";
  frame.onload = () => {
    const w = frame.contentWindow;
    if (!w) return;
    w.onafterprint = () => frame.remove();
    w.focus();
    w.print();
    setTimeout(() => frame.remove(), 120_000);
  };
  frame.srcdoc = doc;
  document.body.append(frame);
}
