// The page round the view: the headers across the top, the one panel at the
// left, and how much of the view they leave free.
//
// A header is pressed and its panel opens; pressed again it folds away. What
// is in the panel is the layers' own business (layers.ts) and that of the
// modules whose controls lead it (`lead`): this file knows which header is
// open, remembers it, and says so. Where everything else on the page may stand
// is measured here and given to the stylesheet (`--L`, `--foot`), so that
// nothing on it is placed by hand against anything else.

import { TOPICS, topicOf, type GroupId, type TopicId } from "./topics.ts";
import { typingIn } from "./typing.ts";

export type Shell = {
  readonly topic: TopicId;
  readonly shut: boolean;
  /** Open a header, and in it a group; `row`: a layer brought into sight and lit for a moment. */
  go(topic: TopicId, at?: { group?: GroupId; row?: string }): void;
  fold(shut: boolean): void;
  /** A module's own controls at the head of a panel, in the order they are given. */
  lead(topic: TopicId, e: HTMLElement): void;
  leads(topic: TopicId): readonly HTMLElement[];
  /** Told when another header is opened, or the panel folded. */
  on(f: (now: TopicId, was: TopicId) => void): void;
  /** Whether a group stands open. */
  open(g: { id: GroupId; open?: boolean }, some: boolean): boolean;
  setOpen(id: GroupId, open: boolean): void;
  /** The layer to be lit, once. */
  take(): string | null;
  /** Everything is on the page: how much of the view each piece takes is measured from here on. */
  measure(): void;
  /** Along the foot of the view, one over another and never over each other: the bars that play something. */
  readonly foot: HTMLElement;
};

const KEY = "sbv2.shell.v1";
type Kept = { topic: TopicId; shut: boolean; groups: Record<string, boolean> };

export function kept(text: string | null): Kept {
  const none: Kept = { topic: "start", shut: false, groups: {} };
  try {
    const k = JSON.parse(text ?? "null") as Partial<Kept> | null;
    if (!k || typeof k !== "object") return none;
    return {
      topic: TOPICS.some(t => t.id === k.topic) ? k.topic! : "start", shut: k.shut === true,
      groups: k.groups && typeof k.groups === "object" ? Object.fromEntries(Object.entries(k.groups).filter(([, v]) => typeof v === "boolean")) : {},
    };
  } catch { return none; }
}

const PHONE = "(max-width: 700px)";

export function attachShell(): Shell {
  const $ = (id: string) => document.getElementById(id)!;
  const panel = $("layers"), body = document.body, toggle = $("layersBtn"), heads = $("heads"), brand = $("brand");
  const phone = matchMedia(PHONE);
  let k: Kept;
  try { k = kept(localStorage.getItem(KEY)); } catch { k = kept(null); }
  // on a phone the panel would cover the view it is about: it starts away, one tap from coming
  if (phone.matches) k.shut = true;
  const keep = () => { try { localStorage.setItem(KEY, JSON.stringify(phone.matches ? { ...k, shut: false } : k)); } catch { /* not kept */ } };
  const told: ((now: TopicId, was: TopicId) => void)[] = [];
  const led = new Map<TopicId, HTMLElement[]>();
  let lit: string | null = null;

  // ---- the headers
  const buttons = new Map<TopicId, HTMLButtonElement>();
  let set = "";
  for (const t of TOPICS) {
    if (t.id === "start") { buttons.set("start", brand as HTMLButtonElement); continue; }
    if (t.set !== set) {
      set = t.set;
      const g = document.createElement("div");
      g.className = "set";
      g.dataset["set"] = set;
      g.setAttribute("role", "group");
      g.setAttribute("aria-label", set === "data" ? "Investigations" : set === "site" ? "The site" : "Yours");
      heads.append(g);
    }
    const b = document.createElement("button");
    b.type = "button";
    b.dataset["topic"] = t.id;
    b.textContent = t.label;
    b.title = t.says;
    heads.lastElementChild!.append(b);
    buttons.set(t.id, b);
  }
  for (const [id, b] of buttons) {
    b.setAttribute("aria-controls", "layers");
    b.onclick = () => { if (k.topic === id && !k.shut) fold(true); else go(id); };
  }
  // along the headers with the arrows, as along any row of them
  heads.addEventListener("keydown", e => {
    const list = [...heads.querySelectorAll<HTMLButtonElement>("button")], i = list.indexOf(document.activeElement as HTMLButtonElement);
    const to = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : -1;
    if (i < 0 || !list[to]) return;
    e.preventDefault();
    e.stopPropagation();
    list[to]!.focus();
  });

  const title = panel.querySelector<HTMLElement>("h2")!, says = panel.querySelector<HTMLElement>("header p")!, scroll = panel.querySelector<HTMLElement>(".body")!;
  const paint = () => {
    const t = topicOf(k.topic);
    for (const [id, b] of buttons) { const on = id === k.topic && !k.shut; b.setAttribute("aria-expanded", String(on)); b.classList.toggle("on", on); }
    panel.hidden = k.shut;
    panel.dataset["topic"] = k.topic;
    toggle.setAttribute("aria-pressed", String(!k.shut));
    toggle.title = k.shut ? "Show the panel (L)" : "Fold the panel away (L)";
    title.textContent = t.label;
    says.textContent = t.says;
    body.classList.toggle("panelled", !k.shut);
    // (a header off the end of its row, on a narrow window, is brought into it)
    const b = buttons.get(k.topic);
    if (b && b !== brand && heads.scrollWidth > heads.clientWidth) heads.scrollLeft = Math.max(0, b.offsetLeft - heads.clientWidth / 2 + b.offsetWidth / 2);
  };
  const places = new Map<TopicId, number>();
  function go(topic: TopicId, at: { group?: GroupId; row?: string } = {}): void {
    const was = k.topic;
    if (at.group) k.groups[at.group] = true;
    if (at.row) lit = at.row;
    places.set(was, scroll.scrollTop);
    k.topic = topic;
    k.shut = false;
    keep();
    paint();
    for (const f of told) f(topic, was);
    if (topic !== was) {
      scroll.scrollTop = places.get(topic) ?? 0;
      // each panel comes in from where its header is; nothing moves for whoever has asked for that
      panel.classList.remove("comes");
      void panel.offsetWidth;
      panel.classList.add("comes");
    }
    if (at.group && !at.row) scroll.querySelector(`.group[data-group="${CSS.escape(at.group)}"]`)?.scrollIntoView({ block: "start" });
    if (at.row) {
      const row = scroll.querySelector<HTMLElement>(`.row[data-layer="${CSS.escape(at.row)}"]`);
      row?.scrollIntoView({ block: "center" });
      row?.classList.add("lit");
      setTimeout(() => row?.classList.remove("lit"), 1600);
    }
  }
  function fold(shut: boolean): void {
    if (k.shut === shut) return;
    k.shut = shut;
    keep();
    paint();
    for (const f of told) f(k.topic, k.topic);
  }
  toggle.onclick = () => fold(!k.shut);
  panel.querySelector<HTMLElement>(".close")!.onclick = () => fold(true);
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    if (e.key === "l" || e.key === "L") fold(!k.shut);
  });
  // a wheel turned over the page's own pieces is theirs, at the end of a list too: the view under them does not move
  for (const e of [panel, $("bar")]) e.addEventListener("wheel", ev => ev.stopPropagation(), { passive: true });
  paint();

  // ---- what is left of the view: by the card at its right, by a drawer at its foot, by the width there is
  const DRAWERS = ["section", "xsec", "table", "storm", "piper"], root = document.documentElement;
  let wrote = "";
  const measure = () => {
    const seen = (id: string) => { const e = document.getElementById(id); return e && !e.hidden && e.offsetParent !== null ? e : null; };
    const card = phone.matches ? null : seen("card"), R = card ? card.offsetWidth + 58 : 0;
    const D = phone.matches ? 0 : Math.max(0, ...DRAWERS.map(id => seen(id)?.offsetHeight ?? 0));
    const L = k.shut || phone.matches ? 0 : panel.offsetWidth, free = innerWidth - L - R;
    // (a finger's buttons are wider: their words go sooner)
    const tight = free < (body.classList.contains("touch") ? 850 : 690);
    const now = [L, R, D, free < 900, tight].join();
    if (now === wrote) return;
    wrote = now;
    root.style.setProperty("--R", `${R}px`);
    root.style.setProperty("--D", `${D}px`);
    body.classList.toggle("short", free < 900);
    body.classList.toggle("tight", tight);
  };
  const watch = () => {
    const sizes = new ResizeObserver(measure), shows = new MutationObserver(measure);
    for (const id of ["card", ...DRAWERS]) { const e = document.getElementById(id); if (e) { sizes.observe(e); shows.observe(e, { attributes: true, attributeFilter: ["hidden"] }); } }
    sizes.observe(panel);
    addEventListener("resize", measure);
    told.push(measure);
    measure();
  };

  return {
    measure: watch,
    get topic() { return k.topic; }, get shut() { return k.shut; },
    go, fold,
    lead: (t, e) => { const l = led.get(t) ?? []; if (!l.includes(e)) led.set(t, [...l, e]); },
    leads: t => led.get(t) ?? [],
    on: f => void told.push(f),
    open: (g, some) => k.groups[g.id] ?? (g.open || some),
    setOpen: (id, open) => { k.groups[id] = open; keep(); },
    take: () => { const l = lit; lit = null; return l; },
    foot: $("foot"),
  };
}
