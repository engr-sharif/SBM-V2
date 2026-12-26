// What goes with the work in a session file and is not work: the views saved
// by name and the tours made of them. Whoever keeps such a thing gives it here
// to be written, and is handed what a file has of it; the file is the engine's
// own, with these beside its features (a file without them is as it always was).

type Carried = { /** What to write, or nothing. */ out(): unknown; /** A file's: what was taken, in words, or "". */ take(v: unknown): string };
const carried = new Map<string, Carried>();

export const carry = (key: string, c: Carried): void => { carried.set(key, c); };

/** A session's text with what else is kept added at its end. */
export function withCarried(session: string): string {
  const more = [...carried].flatMap(([k, c]) => { const v = c.out(); return v === undefined ? [] : [`${JSON.stringify(k)}:${JSON.stringify(v)}`]; });
  const at = session.lastIndexOf("}");
  if (!more.length || at < 0) return session;
  return `${session.slice(0, at)}${/{\s*$/.test(session.slice(0, at)) ? "" : ","}${more.join(",")}${session.slice(at)}`;
}

/** Take what a file has of it. What was taken, in words; "" for none. */
export function takeCarried(text: string): string {
  if (![...carried.keys()].some(k => text.includes(`"${k}"`))) return "";
  let v: Record<string, unknown>;
  try { v = JSON.parse(text) as Record<string, unknown>; } catch { return ""; }
  if (!v || typeof v !== "object" || Array.isArray(v)) return "";
  return [...carried].flatMap(([k, c]) => (v[k] === undefined ? [] : [c.take(v[k])])).filter(Boolean).join(" and ");
}
