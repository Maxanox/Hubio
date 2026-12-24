// Pulse, le centre vivant de la barre du haut (docs/pulse.md).
//
// Le cœur range (`pulse_view` : rang, `takes_bar`, phrases) ; ici, le temps :
// combien un événement reste, ce qui attend pendant qu'un autre est montré,
// le résumé quand plusieurs arrivent ensemble, le choix de l'utilisateur
// (épingler une activité), l'ouverture. Le composant (components/pulse)
// dessine et anime.
//
// Règles (mouvement « OS vivant ») :
// - un changement reste au moins 1,5 s ; ce qui arrive pendant attend ;
//   deux ou plus en attente → un résumé (« 3 updates ») ;
// - la même source se met à jour sur place, sans nouvelle entrée ;
// - le choix de l'utilisateur tient jusqu'à la fin de l'activité.

import { appearance } from "./appearance.svelte.js";
import { core, type PulseEntry, type PulseView } from "./core.js";
import { windows } from "./floating.svelte.js";
import { session } from "./session.svelte.js";
import { shell } from "./shell.js";

/** Un changement reste au moins… (ms). */
export const DWELL = 1500;

/** The card of a Web page's site, in Pulse (docs/web.md). */
export interface SiteCard {
  /** The full address of the page. */
  url: string;
  /** Where the page lives: a hub's name, or "Home". */
  place: string;
  kept: boolean;
  /** What happens to its sign-in: kept, kept until closed or archived,
   *  forgotten when the page closes or Hubio restarts; unknown until the
   *  core has answered (the row is not shown). */
  signIn: "kept" | "until_archived" | "forgotten" | "unknown";
  /** "12 h", "a day"… ("" when pages are never archived). */
  archive: string;
  edit: () => void;
  /** Absent when the page has no record yet (nothing to keep). */
  toggleKeep?: () => Promise<void>;
  /** Shows what the profile can fill in the page's form. */
  fillForm?: () => void;
}

/** Ce que montre le centre. */
export type Center =
  | { view: "rest" }
  | { view: "calm" }
  | { view: "open" }
  /** The card of the site on screen (a Web page), opened from the site at rest. */
  | { view: "site" }
  | { view: "entry"; entry: PulseEntry; transient: boolean };

/** Un résumé de plusieurs événements arrivés ensemble. */
function resume(n: number, rank: number): PulseEntry {
  return {
    key: "summary",
    class: "message",
    rank,
    takes_bar: true,
    kind: "summary",
    source: { kind: "hubio" },
    icon: "hubio",
    tone: "accent",
    parts: [{ text: `${n} updates` }, { text: " · threads and apps" }],
    actions: [{ do: "go", href: "#pulse-open", label: "See all" }],
    duration_ms: 5000,
  };
}

class Pulse {
  view: PulseView | null = $state(null);
  /** L'événement montré en ce moment, depuis quand, jusqu'à quand. */
  transient: {
    entry: PulseEntry;
    since: number;
    end: number;
    total: number;
  } | null = $state(null);
  /** L'activité que l'utilisateur a mise au centre. */
  pinned: string | null = $state(null);
  /** La vue dépliée. */
  open = $state(false);
  /** The site of the Web page on screen (a hub's Web tab), shown at rest
   *  instead of the search. Its domain comes from the shell, never from
   *  the page. */
  site: {
    site: string;
    title: string;
    /** Whether its certificate is valid; null: it has not answered. */
    proven: boolean | null;
    loading: boolean;
    onclick: () => void;
    /** What the card of the site says and does (clicking the site opens it). */
    card?: SiteCard;
  } | null = $state(null);
  /** The open view is the site's card, not the list of what is happening. */
  siteCard = $state(false);
  /** Les réponses données dans la vue dépliée, montrées sur place. */
  results: Record<string, { text: string; ok: boolean; failure?: boolean }> =
    $state({});

  /** The callbacks of local actions (`do: "local"`), by id. */
  #local = new Map<string, () => Promise<void>>();
  #localNext = 0;

  /** What has rung, how often and when last: a timer calls a few times. */
  #rung = new Map<string, { times: number; last: number }>();
  #seen = -1;
  #file: PulseEntry[] = [];
  #end: ReturnType<typeof setTimeout> | undefined;
  #flush: ReturnType<typeof setTimeout> | undefined;
  /** Les lectures du cœur, dans l'ordre : une réponse plus vieille que la
   *  dernière appliquée est ignorée. */
  #request = 0;
  #applied = 0;
  #draft: string | null = null;

  /** Les activités qui peuvent prendre la barre. */
  live = $derived((this.view?.live ?? []).filter((e) => e.takes_bar));
  isCalm = $derived(this.view?.calm.on ?? false);

  /** Ce que montre le centre, selon l'arbitre du cœur et le temps d'ici. */
  center: Center = $derived.by(() => {
    if (this.open)
      return this.siteCard && this.site?.card ? { view: "site" } : { view: "open" };
    let best = this.live[0];
    // Le choix de l'utilisateur gagne entre activités (une question ou
    // un message passe devant, puis il revient).
    const chosen = this.pinned
      ? this.live.find((e) => e.key === this.pinned)
      : undefined;
    if (chosen && best && best.class === "activity") best = chosen;
    const t = this.transient?.entry;
    if (t && (!best || t.rank <= best.rank))
      return { view: "entry", entry: t, transient: true };
    if (best) return { view: "entry", entry: best, transient: false };
    return this.isCalm ? { view: "calm" } : { view: "rest" };
  });

  /** La pile : ce qui vit sans être au centre, le plus fort devant. En
   *  Calm, seulement les questions. */
  stack: PulseEntry[] = $derived.by(() => {
    const c = this.center;
    if (c.view === "open" || c.view === "site") return [];
    const displayed = c.view === "entry" ? c.entry.key : "";
    return this.live.filter(
      (e) => e.key !== displayed && (!this.isCalm || e.class === "question"),
    );
  });

  /** Le rang d'une classe, d'après l'ordre des réglages. */
  rank(c: PulseEntry["class"]): number {
    const i = this.view?.prefs.order.indexOf(c) ?? -1;
    return i < 0 ? 2 : i;
  }

  /** Relit le cœur (sondage du layout). */
  async read() {
    const apps = windows.list;
    const p: { open_apps?: string[]; battery?: number; charging?: boolean } =
      {};
    // Seulement si la liste des vues a bien été lue (l'accueil y est).
    if (apps.some((w) => w.home))
      p.open_apps = apps
        .filter((w) => !w.home && !w.guest)
        .map((w) => w.app_id);
    const b = session.system?.battery;
    if (b) {
      p.battery = Math.round(b.percent);
      p.charging = b.charging;
    }
    const n = ++this.#request;
    let v: PulseView;
    try {
      v = await core.pulseView(p);
    } catch {
      return;
    }
    if (n < this.#applied) return;
    this.#applied = n;
    appearance.noticed(v.look_ms);
    // An agent waits to see a widget: a page out of sight draws it.
    const draft = v.draft ?? null;
    if (draft !== this.#draft) {
      this.#draft = draft;
      // It can't be drawn: the agent is told, rather than left to wait.
      shell.draftLoad(draft).catch(() => {
        if (draft) core.widgetDrawn(draft).catch(() => {});
      });
    }
    // Au premier passage, les événements d'avant ne se rejouent pas ; un
    // cœur relancé repart de zéro.
    if (this.#seen < 0 || v.seq < this.#seen) this.#seen = v.seq;
    const fresh = v.events.filter((e) => (e.seq ?? 0) > this.#seen);
    this.#seen = Math.max(this.#seen, v.seq);
    if (
      JSON.stringify(v.live) !== JSON.stringify(this.view?.live) ||
      JSON.stringify(v.working) !== JSON.stringify(this.view?.working) ||
      JSON.stringify(v.calm) !== JSON.stringify(this.view?.calm) ||
      JSON.stringify(v.prefs) !== JSON.stringify(this.view?.prefs) ||
      JSON.stringify(v.events) !== JSON.stringify(this.view?.events)
    )
      this.view = v;
    // Une épingle tombe avec la fin de son activité.
    if (this.pinned && !v.live.some((e) => e.key === this.pinned))
      this.pinned = null;
    this.#ring(v.live);
    for (const e of fresh) {
      if (!e.takes_bar) continue;
      // Hubio a répondu pendant qu'on lit sa conversation : rien à dire.
      if (e.kind === "hubio_answered" && session.modal) continue;
      this.arrive(e);
    }
  }

  /** The sound of what has just come due: once for a reminder, up to four
   *  times for a timer nobody answers. */
  #ring(live: PulseEntry[]) {
    const now = Date.now();
    const due = live.filter((e) => e.sound && now - (e.since_ms ?? 0) < 120_000);
    const before = this.#rung;
    this.#rung = new Map();
    let ring = false;
    for (const e of due) {
      const key = `${e.key} ${e.since_ms}`;
      let r = before.get(key) ?? { times: 0, last: 0 };
      const most = e.icon === "timer" ? 4 : 1;
      if (r.times < most && now - r.last > 12_000) {
        r = { times: r.times + 1, last: now };
        ring = true;
      }
      this.#rung.set(key, r);
    }
    // No player on this machine: Pulse still shows it.
    if (ring) shell.chime().catch(() => {});
  }

  /** Un événement arrive : montré, mis à jour sur place, ou en attente. */
  arrive(e: PulseEntry) {
    const t = this.transient;
    const now = Date.now();
    if (t && t.entry.key === e.key) {
      // La même source : sur place, sans nouvelle entrée.
      const ms = e.duration_ms ?? 4000;
      this.transient = { ...t, entry: e, end: Date.now() + ms, total: ms };
      this.#schedule(ms);
      return;
    }
    if (t && now - t.since < DWELL) {
      // La même source déjà en attente : remplacée, pas comptée deux fois.
      const i = this.#file.findIndex((f) => f.key === e.key);
      if (i >= 0) this.#file[i] = e;
      else this.#file.push(e);
      clearTimeout(this.#flush);
      this.#flush = setTimeout(
        () => this.#flushQueue(),
        DWELL - (now - t.since),
      );
      return;
    }
    this.#show(e);
  }

  #show(e: PulseEntry) {
    const ms = e.duration_ms ?? 6000;
    const now = Date.now();
    this.transient = { entry: e, since: now, end: now + ms, total: ms };
    this.#schedule(ms);
  }

  #schedule(ms: number) {
    clearTimeout(this.#end);
    this.#end = setTimeout(() => {
      this.transient = null;
      if (this.#file.length) this.#flushQueue();
    }, ms);
  }

  #flushQueue() {
    const f = this.#file;
    this.#file = [];
    if (f.length === 0) return;
    // Un échec ne se fond pas dans un résumé : il passe d'abord, le reste
    // attend son tour.
    const failure = f.findIndex((e) => e.class === "failure");
    if (failure >= 0 && f.length >= 2) {
      this.#file = f.filter((_, i) => i !== failure);
      this.#show(f[failure]);
      return;
    }
    // Plusieurs à la fois : un résumé, les détails attendent dans la vue dépliée.
    this.#show(
      f.length >= 2 ? resume(f.length, this.rank("message")) : f[0],
    );
  }

  /** Un résultat local (Allow dans la barre) : montré comme un événement. */
  say(entry: PulseEntry) {
    this.#file = [];
    this.#show(entry);
  }

  /** Keeps a callback for a local action (`{do: "local", id}`), such as
   *  the Undo of "Added … to Lisbon trip". Kept for 10 minutes. */
  local(run: () => Promise<void>): string {
    const id = `l${++this.#localNext}`;
    this.#local.set(id, run);
    setTimeout(() => this.#local.delete(id), 600_000);
    return id;
  }

  /** Runs a local action once; false if it is gone (done or too old). */
  async runLocal(id: string): Promise<boolean> {
    const run = this.#local.get(id);
    if (!run) return false;
    this.#local.delete(id);
    await run();
    return true;
  }

  /** Le message montré s'efface (on l'a ouvert, on y a répondu). Avec
   *  `key`, seulement si c'est bien lui qui est montré. */
  clear(key?: string) {
    if (key !== undefined && this.transient?.entry.key !== key) return;
    clearTimeout(this.#end);
    this.transient = null;
    if (this.#file.length) this.#flushQueue();
  }

  pin(key: string) {
    this.pinned = key;
  }

  /** Lance ou arrête le Calm. */
  async calm(on: boolean) {
    try {
      await core.setPulseSettings({ calm: on });
    } catch {
      // rien : le prochain sondage dira l'état
    }
    await this.read();
  }

  /** Sonde le cœur tant que le layout est monté. */
  watch(): () => void {
    this.read();
    const t = setInterval(() => this.read(), 1500);
    return () => {
      clearInterval(t);
      clearTimeout(this.#end);
      clearTimeout(this.#flush);
    };
  }
}

export const pulse = new Pulse();
