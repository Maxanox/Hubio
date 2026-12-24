// Filling the form of a Web page with the user's profile (docs/web.md).
// The shell lists the page's inputs, the core says what the profile puts in
// each under the user's settings, the user checks the list (or chose "by
// itself" for the site), and the shell writes. One `WebFormFiller` follows
// one page on screen: a page of a Web tab, a visit, or the page of a reply.

import { core, type WebFormItem, type WebFormMatch, type WebFormMode } from "./core.js";
import { pulse } from "./pulse.svelte.js";
import { shell, type FormFill } from "./shell.js";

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
  /** Worth showing next to the page. */
  shown = $derived(
    !!this.done ||
      this.asked ||
      (!this.dismissed && !!this.match?.worth_offering && ["offer", "auto"].includes(this.match.mode)),
  );

  #scanning = false;
  /** Asked to look again while looking. */
  #again = false;

  /** Another page, or the same one loaded again: starts over. */
  reset(view: number | null, url: string, load = 0) {
    // Asked for while the page was still loading.
    this.asked &&= view === this.view && url === this.url;
    this.view = view;
    this.url = url;
    this.load = load;
    this.match = null;
    this.off = [];
    this.error = "";
    this.dismissed = false;
    this.done = null;
  }

  /** Looks at the page. Not when the user's settings keep Hubio from it,
   *  unless they ask. */
  async scan() {
    const { view, url, load } = this;
    if (view === null || !url.startsWith("https://") || this.busy) return;
    if (this.#scanning) {
      this.#again = true;
      return;
    }
    this.#scanning = true;
    const same = () => this.view === view && this.url === url && this.load === load && !this.busy;
    try {
      const rule = await core.webFormMatch({ url, lang: "", inputs: [] });
      if (rule.mode === "never" || (rule.mode === "on_request" && !this.asked)) {
        if (same()) this.match = rule;
        return;
      }
      const page = await answer(await shell.pageForm(view));
      if (!same()) return;
      if (!page) {
        this.match ??= rule;
        return;
      }
      const m = await core.webFormMatch({ url, lang: page.lang ?? "", inputs: page.inputs ?? [] });
      if (!same()) return;
      m.items = m.items.map((i) => withNames(i, page.lang ?? ""));
      if (JSON.stringify(m) !== JSON.stringify(this.match)) this.match = m;
      // Asked for, the list waits for the click like any other.
      if (m.mode === "auto" && !this.asked && m.worth_offering && !this.done && mayFillAlone(view)) {
        const before = alreadyAlone(view, load);
        if (m.items.some((i) => !before.has(i.key))) await this.fill(true);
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

  async fill(auto = false) {
    const { view, url, load } = this;
    const rows = auto ? this.rows : this.chosen;
    if (view === null || this.busy || rows.length === 0) return;
    this.busy = true;
    this.error = "";
    try {
      let items = rows.flatMap((r) => r.items);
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
      if (this.view === view && this.url === url && this.load === load) this.done = done;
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
      // What is left to empty by hand is said in the panel: keep it open.
      if (left) this.asked = true;
      this.dismissed = !this.asked;
      pulse.clear("local:web-form");
      if (left) throw new Error(`${count(left, "field")} changed since: empty ${left === 1 ? "it" : "them"} by hand.`);
    } catch (e) {
      this.error = (e as Error).message;
    } finally {
      this.busy = false;
    }
    await this.scan();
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
      await this.scan();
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
  ["offer", "Offer to fill", "A list of what your profile can fill shows next to the page. One click fills it."],
  [
    "auto",
    "Fill by itself",
    "Forms are filled as soon as they show. A site reads what is in its page even if you never send the form: safer site by site than everywhere.",
  ],
  ["on_request", "Only when I ask", "From the site's card in the top bar, or by asking Hubio over the page."],
  ["never", "Never", "Hubio does not look at forms, and nothing fills them."],
];
