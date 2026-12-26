// The site's photographs in time: where a hand along the strip is, and how a
// photograph is said. Pure (test/pasttime.test.mjs); the page around it is past.ts.
//
// THE STOPS are evenly spaced whatever the years between them: a stop is a
// photograph, and between two there is nothing but the one passing into the
// other. The last is the survey's own photograph, "now".

export type Photo = { id: string; label: string; date: string; what: string; by: string; source: string; via: string; licence: string; native: string; pixel_ft: number; placed: string; within_ft: number };
/** What the ground is asked to wear: two pictures (`""`: the survey's own) and the second's share. */
export type Pair = { a: string; b: string; share: number };

export const NOW: Photo = { id: "", label: "Now", date: "2024-01-30", what: "the survey's own photograph, 3 in to 1.5 ft", by: "Site survey", source: "Orthophotograph of the site survey", via: "", licence: "", native: "", pixel_ft: 0.25, placed: "", within_ft: 0 };

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/** `26 August 1958`; and short, `Aug 1958`. */
export const dayOf = (iso: string): string => { const [y = "", m = "", d = ""] = iso.split("-"); return `${Number(d)} ${MONTHS[Number(m) - 1] ?? ""} ${y}`; };
export const monthOf = (iso: string): string => { const [y = "", m = ""] = iso.split("-"); return `${(MONTHS[Number(m) - 1] ?? "").slice(0, 3)} ${y}`; };

/** The two photographs a place along the strip lies between, and how far into the second it is. A hand resting
 *  within a tenth of a stop is on it: half of one year and half of another is only ever on the way. */
export function between(stops: readonly { id: string }[], at: number): Pair {
  const n = stops.length - 1;
  const t = Math.min(Math.max(at, 0), n);
  const i = Math.min(Math.floor(t), Math.max(n - 1, 0));
  const f = t - i;
  const share = f < 0.1 ? 0 : f > 0.9 ? 1 : (f - 0.1) / 0.8;
  const a = stops[i]?.id ?? "", b = stops[i + 1]?.id ?? "";
  return share === 0 ? { a, b: a, share: 0 } : share === 1 ? { a: b, b, share: 0 } : { a, b, share };
}

/** Where an even slide from one place to another is after `t` (0 to 1): it leaves and arrives gently. */
export const eased = (from: number, to: number, t: number): number => { const k = Math.min(Math.max(t, 0), 1); return from + (to - from) * k * k * (3 - 2 * k); };

/** What a photograph is, in a line: its day, whose it is, what kind (last: a line with no room for it all loses its end). */
export const said = (p: Photo): string => [dayOf(p.date), p.by, p.what].join(" · ");

/** The line a picture of the view carries. "" when it is all the survey's own photograph. */
export function signed(shown: { a: string; b: string; share: number; line: number | null }, by: (id: string) => Photo | undefined): string[] {
  const of = (id: string) => { const p = by(id); return p ? `Photograph: ${said(p)}` : ""; };
  if (shown.line !== null) return shown.a || shown.b ? [of(shown.a), of(shown.b)] : [];
  if (shown.share <= 0 || shown.a === shown.b) return shown.a ? [of(shown.a)] : [];
  if (shown.share >= 1) return shown.b ? [of(shown.b)] : [];
  return [`${of(shown.a)}, passing into ${dayOf(by(shown.b)?.date ?? "")}`];
}
