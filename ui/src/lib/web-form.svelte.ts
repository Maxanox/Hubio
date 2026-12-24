// Filling the form of a Web page with the user's profile (docs/web.md).
// The shell lists the page's inputs, the core says what the profile puts in
// each under the user's settings, the user checks the list (or chose "by
// itself" for the site), and the shell writes. One `WebFormFiller` follows
// one page on screen: a page of a Web tab, a visit, or the page of a reply.

import { core, type WebFormItem, type WebFormMatch, type WebFormMode } from "./core.js";
import { pulse } from "./pulse.svelte.js";
import { shell, type FormAnswer, type FormFill, type PageInput } from "./shell.js";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The answer of the page's script; null if it does not come. A write gets
 *  longer: past 8 s the script does nothing (`FILL_WITHIN_MS`). */
async function answer(read: number, tries = 40) {
  for (let i = 0; i < tries; i++) {
    await sleep(50);
    const a = await shell.pageFormAnswer(read);
    if (!a.pending) return a.ok ? a : null;
  }
  return null;
}

/** The name of a country or a language, in `lang`. */
function nameIn(lang: string, type: "region" | "language", code: string): string | null {
  try {
    return new Intl.DisplayNames([lang], { type }).of(code) ?? null;
  } catch {
    return null;
  }
}

/** The core only knows codes: adds the names, in the page's language, in
 *  English and in French. An input takes the name, a list what it offers. */
function withNames(item: WebFormItem, lang: string): WebFormItem {
  const type = item.country ? "region" : item.language ? "language" : null;
  if (!type) return item;
  const code = item.values[0];
  const names = [lang, "en", "fr", item.language ? code : ""]
    .filter(Boolean)
    .map((l) => nameIn(l, type, code))
    .filter((n): n is string => !!n);
  const values = item.select ? [code, ...names] : [...names, code];
  return { ...item, values: [...new Set(values)] };
}

/** Empties what was written; how many fields kept something else. */
async function takeBack(view: number, done: { url: string; items: FormFill[] }): Promise<number> {
  const a = await answer(await shell.pageFill(view, done.url, done.items, true), WRITE_TRIES);
  if (!a) throw new Error("The page did not answer: check what it shows.");
  return done.items.length - (a.done?.length ?? 0);
}

/** One line of the list: what goes in one input, or in several alike. */
export interface FormRow {
  key: string;
  label: string;
  value: string;
  items: WebFormItem[];
}

const WRITE_TRIES = 180;
/** The page takes a click or Tab after the shell tells of it. */
const FOCUS_WAITS_MS = [80, 160, 320];

/** What was filled by itself in each view since its page loaded: each input
 *  once, so that what the user takes back stays empty. */
const filledAlone = new Map<number, { load: number; keys: Set<string> }>();
/** When views were filled by themselves: a page that reloads in a loop goes
 *  back to the offer. */
let aloneTimes: { view: number; at: number }[] = [];
const ALONE_PER_MINUTE = 5;

function alreadyAlone(view: number, load: number): Set<string> {
  let seen = filledAlone.get(view);
  if (seen?.load !== load) {
    seen = { load, keys: new Set() };
    filledAlone.set(view, seen);
  }
  return seen.keys;
}

function mayFillAlone(view: number): boolean {
  aloneTimes = aloneTimes.filter((t) => Date.now() - t.at < 60_000);
  return aloneTimes.filter((t) => t.view === view).length < ALONE_PER_MINUTE;
}

/** The popup over the page (FieldPopup): under a field the user entered, or
 *  for the whole form when they asked for it. */
export interface FieldPopup {
  /** The field's place in the page's view; null: none to stand under. */
  at: PageInput | null;
  /** What goes in that field; null when asked for the whole form. */
  item: WebFormItem | null;
  /** That field was filled from here: the popup offers to take it back. */
  back: boolean;
  /** Just filled from this popup: how many fields. */
  said?: number;
}

/** Who shows a popup: the shell calls these on `window`, for whichever view
 *  the user clicked in. */
const popups = new Set<WebFormFiller>();
type PopupWindow = {
  /** The user clicked at `x`, `y` in the page, or pressed Tab (no place). */
  __hubioField?: (view: number, x?: number, y?: number) => void;
  __hubioPopupAway?: () => void;
  __hubioPopupKey?: (key: "up" | "down" | "enter") => void;
};
if (typeof window !== "undefined") {
  const w = window as unknown as PopupWindow;
  w.__hubioField = (view, x, y) =>
    popups.forEach((f) => f.view === view && f.openAtField(x === undefined || y === undefined ? null : { x, y }));
  w.__hubioPopupAway = () => popups.forEach((f) => f.close());
  w.__hubioPopupKey = (key) => popups.forEach((f) => f.popup && f.onkey?.(key));
}

export class WebFormFiller {
  view = $state<number | null>(null);
  url = $state("");
  /** Which load of the view this is (`loads`): a reload is another page. */
  load = 0;
  match = $state<WebFormMatch | null>(null);
  /** Lines the user unticked. */
  off = $state<string[]>([]);
  busy = $state(false);
  error = $state("");
  /** The user asked for it (the site's card, or Hubio): shown whatever the
   *  settings say, even with nothing to fill. */
  asked = $state(false);
  /** Closed for this page. */
  dismissed = $state(false);
  /** What was written, to take it back. */
  done = $state<{ url: string; items: FormFill[]; count: number; of: number } | null>(null);

  rows: FormRow[] = $derived.by(() => {
    const out: FormRow[] = [];
    for (const item of this.match?.items ?? []) {
      const shown = item.country || item.language ? (item.values.find((v) => v.length > 3) ?? item.values[0]) : item.values[0];
      const key = `${item.label}|${shown}`;
      const row = out.find((r) => r.key === key);
      if (row) row.items.push(item);
      else out.push({ key, label: item.label, value: shown, items: [item] });
    }
    return out;
  });
  /** Nothing is offered, but there is something to ask for. */
  askable = $derived(!!this.match && (this.match.mode === "on_request" || this.rows.length > 0));
  chosen = $derived(this.rows.filter((r) => !this.off.includes(r.key)));
  popup = $state<FieldPopup | null>(null);
  /** The popup's keys, set by the component that shows it. */
  onkey: ((key: "up" | "down" | "enter") => void) | undefined;
  /** The last opening asked for: a slower, older one gives up. */
  #opening = 0;

  #scanning = false;
  /** Asked to look again while looking. */
  #again = false;

  /** Another page, or the same one loaded again: starts over. */
  reset(view: number | null, url: string, load = 0) {
    // The page only finished loading: what is open over it stays.
    if (view === this.view && url === this.url && load === this.load) return;
    this.asked = false;
    this.view = view;
    this.url = url;
    this.load = load;
    this.match = null;
    this.off = [];
    this.error = "";
    this.dismissed = false;
    this.done = null;
    this.close();
  }

  /** Closes the popup. The shell is always told, even when it closed it: a
   *  place sent just before would open it again there. */
  close() {
    this.#opening++;
    if (!this.popup) return;
    this.popup = null;
    shell.fieldPopup(null).catch(() => {});
  }

  /** What the page says of its inputs, matched with the profile. */
  async #look(view: number, url: string) {
    const page = await answer(await shell.pageForm(view));
    return page && { page, m: await this.#match(url, page) };
  }

  /** `form`: only the inputs of that one. */
  async #match(url: string, page: FormAnswer, form?: number) {
    const inputs = (page.inputs ?? []).filter((i) => form === undefined || i.form === form);
    const m = await core.webFormMatch({ url, lang: page.lang ?? "", inputs });
    m.items = m.items.map((i) => withNames(i, page.lang ?? ""));
    return m;
  }

  /** The user entered a field of the page: what goes there shows under it.
   *  `point`: where they clicked, null after Tab. Only the field they clicked
   *  in counts: a page can give the keyboard to another one. */
  async openAtField(point: { x: number; y: number } | null) {
    const { view, url, load } = this;
    if (view === null || !url.startsWith("https://") || this.busy) return;
    this.close();
    const n = ++this.#opening;
    const same = () => n === this.#opening && this.view === view && this.url === url && this.load === load;
    try {
      const rule = await core.webFormMatch({ url, lang: "", inputs: [] });
      const { done } = this;
      const quiet = rule.mode === "never" || rule.mode === "on_request";
      if (!done && quiet) return;
      const under = (i: PageInput) =>
        !point || (point.x >= i.x && point.x <= i.x + i.w && point.y >= i.y && point.y <= i.y + i.h);
      let page: FormAnswer | null = null;
      let at: PageInput | undefined;
      if (!point) await sleep(FOCUS_WAITS_MS[0]);
      for (const wait of [0, ...FOCUS_WAITS_MS]) {
        await sleep(wait);
        if (!same()) return;
        page = await answer(await shell.pageForm(view));
        // Not a click in a field: nothing to wait for.
        if (!page?.inputs?.some(under)) return;
        at = page.inputs.find((i) => i.i === page?.focus && under(i));
        if (at) break;
      }
      // A list opens its own choices there.
      if (!page || !at || at.tag === "select") return;
      const m = await this.#match(url, page, at.form);
      if (!same()) return;
      const back = at.filled && !!done?.items.some((i) => i.i === at.i && i.key === at.key);
      const item = m.items.find((i) => i.i === at.i) ?? null;
      if (!back && (quiet || !item)) return;
      this.match = m;
      this.off = [];
      this.error = "";
      this.popup = { at, item, back };
    } catch {
      // The page went away, or the shell: nothing to show.
    }
  }

  /** The user asked for the form (the site's card, the visit's button):
   *  whatever the settings say, and even with nothing to fill. */
  async openForm() {
    const { view, url, load } = this;
    if (view === null || this.busy) return;
    const n = ++this.#opening;
    this.error = "";
    this.popup = { at: null, item: null, back: false };
    try {
      const seen = await this.#look(view, url);
      if (n !== this.#opening || this.view !== view || this.url !== url || this.load !== load) return;
      if (!seen) throw new Error("The page did not answer. Try again in a moment.");
      this.match = seen.m;
      this.off = [];
      const first = seen.m.items[0]?.i;
      this.popup = { at: seen.page.inputs?.find((i) => i.i === first) ?? null, item: null, back: false };
    } catch (e) {
      if (n === this.#opening) this.error = (e as Error).message;
    }
  }

  /** While the popup is open: the field is still there, at the same place,
   *  with the keyboard. Otherwise it closes. */
  async follow() {
    const { view, popup } = this;
    if (view === null || !popup?.at || this.busy || popup.back) return;
    const { at, item } = popup;
    const page = await answer(await shell.pageForm(view)).catch(() => null);
    if (this.popup !== popup || this.busy || !page) return;
    const now = page.inputs?.find((i) => i.i === at.i && i.key === at.key);
    const still = now && Math.abs(now.x - at.x) < 3 && Math.abs(now.y - at.y) < 3 && (!item || (page.focus === at.i && !now.filled));
    if (!still) this.close();
  }

  /** Looks again after a change made here, popup open or not. */
  async #refresh() {
    const { view, url, load, popup } = this;
    if (!popup || view === null) return this.scan();
    const rule = await core.webFormMatch({ url, lang: "", inputs: [] });
    const page = rule.mode === "never" ? null : await answer(await shell.pageForm(view));
    const m = page ? await this.#match(url, page, popup.item ? popup.at?.form : undefined) : rule;
    if (this.view === view && this.url === url && this.load === load) this.match = m;
  }

  /** Shows a popup when the shell says so, until the returned function is
   *  called. */
  listen(onkey: (key: "up" | "down" | "enter") => void): () => void {
    this.onkey = onkey;
    popups.add(this);
    return () => {
      popups.delete(this);
      this.close();
    };
  }

  /** Looks at the page. Not when the user's settings keep Hubio from it,
   *  unless they ask. */
  async scan() {
    const { view, url, load } = this;
    if (view === null || !url.startsWith("https://") || this.busy || this.popup) return;
    if (this.#scanning) {
      this.#again = true;
      return;
    }
    this.#scanning = true;
    const same = () => this.view === view && this.url === url && this.load === load && !this.busy && !this.popup;
    try {
      const rule = await core.webFormMatch({ url, lang: "", inputs: [] });
      if (rule.mode === "never" || (rule.mode === "on_request" && !this.asked)) {
        if (same()) this.match = rule;
        return;
      }
      const seen = await this.#look(view, url);
      if (!same()) return;
      if (!seen) {
        this.match ??= rule;
        return;
      }
      const { m } = seen;
      if (JSON.stringify(m) !== JSON.stringify(this.match)) this.match = m;
      // Asked for, the list waits for the click like any other.
      if (m.mode === "auto" && !this.asked && m.worth_offering && !this.done && mayFillAlone(view)) {
        const before = alreadyAlone(view, load);
        if (m.items.some((i) => !before.has(i.key))) await this.fill({ auto: true });
      }
    } catch (e) {
      if (same() && this.asked) this.error = (e as Error).message;
    } finally {
      this.#scanning = false;
      if (this.#again) {
        this.#again = false;
        this.scan();
      }
    }
  }

  /** Writes the ticked lines; `only`: this one field; `auto`: without a
   *  click. */
  async fill({ auto = false, only }: { auto?: boolean; only?: WebFormItem } = {}) {
    const { view, url, load } = this;
    let items = only ? [only] : (auto ? this.rows : this.chosen).flatMap((r) => r.items);
    if (view === null || this.busy || items.length === 0) return;
    this.busy = true;
    this.error = "";
    try {
      if (auto) {
        const before = alreadyAlone(view, load);
        items = items.filter((i) => !before.has(i.key));
        items.forEach((i) => before.add(i.key));
        aloneTimes.push({ view, at: Date.now() });
      }
      const { site } = await core.webFormFill({ url, fields: [...new Set(items.flatMap((i) => i.fields))], auto });
      const fills = items.map((i) => ({ i: i.i, key: i.key, values: i.values }));
      const a = await answer(await shell.pageFill(view, url, fills), WRITE_TRIES);
      if (!a) throw new Error("The page did not answer: check what it shows.");
      const written = fills.filter((f) => a.done?.includes(f.i));
      if (!written.length) throw new Error("The page did not take it: fill it by hand.");
      const done = { url, items: written, count: written.length, of: fills.length };
      if (this.view === view && this.url === url && this.load === load) {
        // Field by field: Undo takes them all back.
        const before = this.done?.url === url ? this.done.items : [];
        const kept = before.filter((b) => !written.some((w) => w.i === b.i));
        const items = [...kept, ...written];
        this.done = { url, items, count: items.length, of: kept.length + fills.length };
        if (this.popup) this.popup = { ...this.popup, back: true, said: written.length };
      }
      if (auto) this.#tell(view, load, site, done);
    } catch (e) {
      if (this.view === view) this.error = (e as Error).message;
    } finally {
      this.busy = false;
    }
  }

  /** Empties what was written, where the user has not changed it since. */
  async undo() {
    const { view, done } = this;
    if (view === null || !done || this.busy) return;
    this.busy = true;
    this.error = "";
    try {
      const left = await takeBack(view, done);
      this.done = null;
      this.dismissed = !this.asked;
      pulse.clear("local:web-form");
      if (left) throw new Error(`${count(left, "field")} changed since: empty ${left === 1 ? "it" : "them"} by hand.`);
    } catch (e) {
      this.error = (e as Error).message;
    } finally {
      this.busy = false;
    }
    await this.#refresh().catch(() => {});
  }

  /** Filled without a click: the top bar says so, with Undo. */
  #tell(view: number, load: number, site: string, done: { url: string; items: FormFill[]; count: number }) {
    pulse.say({
      key: "local:web-form",
      class: "message",
      rank: pulse.rank("message"),
      takes_bar: true,
      kind: "result",
      source: { kind: "hubio" },
      icon: "check",
      tone: "ok",
      parts: [{ text: `Filled ${count(done.count, "field")} on ${site}` }],
      actions: [
        {
          do: "local",
          label: "Undo",
          id: pulse.local(async () => {
            const left = await takeBack(view, done);
            if (this.view === view && this.url === done.url && this.load === load) {
              this.done = null;
              this.dismissed = true;
            }
            if (left) throw new Error(`${count(left, "field")} changed since`);
          }),
        },
      ],
      duration_ms: 8000,
    });
  }

  toggle(key: string) {
    this.off = this.off.includes(key) ? this.off.filter((k) => k !== key) : [...this.off, key];
  }

  /** The user's choice for this site; null follows the general one. */
  async setSite(mode: WebFormMode | null) {
    const site = this.match?.site;
    if (!site) return;
    this.error = "";
    try {
      await core.setWebFormSettings({ site, site_mode: mode ?? undefined });
      // "By itself" starts with the next page: this one is in front of them.
      if (this.view !== null) {
        const seen = alreadyAlone(this.view, this.load);
        this.match?.items.forEach((i) => seen.add(i.key));
      }
      await this.#refresh();
    } catch (e) {
      this.error = (e as Error).message;
    }
  }

  /** Follows the page until the returned function is called: some forms
   *  come after the page, or step by step. */
  watch(): () => void {
    const first = setTimeout(() => this.scan(), 700);
    const timer = setInterval(() => {
      if (!this.done && !this.dismissed) this.scan();
    }, 4000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }
}

export const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

export const MODES: [WebFormMode, string, string][] = [
  ["offer", "Offer to fill", "Click in a field: what your profile can put there, and in the rest of the form, shows under it."],
  [
    "auto",
    "Fill by itself",
    "Forms are filled as soon as they show. A site reads what is in its page even if you never send the form: safer site by site than everywhere.",
  ],
  ["on_request", "Only when I ask", "From the site's card in the top bar, or by asking Hubio over the page."],
  ["never", "Never", "Hubio does not look at forms, and nothing fills them."],
];
