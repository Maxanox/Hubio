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

import { core, type PulseEntry, type PulseView } from "./core.js";
import { fenetres } from "./flottantes.svelte.js";
import { session } from "./session.svelte.js";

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
}

/** Ce que montre le centre. */
export type Centre =
  | { vue: "rest" }
  | { vue: "calm" }
  | { vue: "open" }
  /** The card of the site on screen (a Web page), opened from the site at rest. */
  | { vue: "site" }
  | { vue: "entry"; entry: PulseEntry; transient: boolean };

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
  vue: PulseView | null = $state(null);
  /** L'événement montré en ce moment, depuis quand, jusqu'à quand. */
  transitoire: {
    entry: PulseEntry;
    depuis: number;
    fin: number;
    total: number;
  } | null = $state(null);
  /** L'activité que l'utilisateur a mise au centre. */
  epingle: string | null = $state(null);
  /** La vue dépliée. */
  ouvert = $state(false);
  /** The site of the Web page on screen (a hub's Web tab), shown at rest
   *  instead of the search. Its domain comes from the shell, never from
   *  the page. */
  site: {
    site: string;
    title: string;
    secure: boolean;
    loading: boolean;
    onclick: () => void;
    /** What the card of the site says and does (clicking the site opens it). */
    card?: SiteCard;
  } | null = $state(null);
  /** The open view is the site's card, not the list of what is happening. */
  siteCard = $state(false);
  /** Les réponses données dans la vue dépliée, montrées sur place. */
  resultats: Record<string, { texte: string; ok: boolean; echec?: boolean }> =
    $state({});

  /** The callbacks of local actions (`do: "local"`), by id. */
  #local = new Map<string, () => Promise<void>>();
  #localNext = 0;

  #vu = -1;
  #file: PulseEntry[] = [];
  #fin: ReturnType<typeof setTimeout> | undefined;
  #vider: ReturnType<typeof setTimeout> | undefined;
  /** Les lectures du cœur, dans l'ordre : une réponse plus vieille que la
   *  dernière appliquée est ignorée. */
  #demande = 0;
  #applique = 0;

  /** Les activités qui peuvent prendre la barre. */
  live = $derived((this.vue?.live ?? []).filter((e) => e.takes_bar));
  calme = $derived(this.vue?.calm.on ?? false);

  /** Ce que montre le centre, selon l'arbitre du cœur et le temps d'ici. */
  centre: Centre = $derived.by(() => {
    if (this.ouvert)
      return this.siteCard && this.site?.card ? { vue: "site" } : { vue: "open" };
    let meilleur = this.live[0];
    // Le choix de l'utilisateur gagne entre activités (une question ou
    // un message passe devant, puis il revient).
    const choisi = this.epingle
      ? this.live.find((e) => e.key === this.epingle)
      : undefined;
    if (choisi && meilleur && meilleur.class === "activity") meilleur = choisi;
    const t = this.transitoire?.entry;
    if (t && (!meilleur || t.rank <= meilleur.rank))
      return { vue: "entry", entry: t, transient: true };
    if (meilleur) return { vue: "entry", entry: meilleur, transient: false };
    return this.calme ? { vue: "calm" } : { vue: "rest" };
  });

  /** La pile : ce qui vit sans être au centre, le plus fort devant. En
   *  Calm, seulement les questions. */
  pile: PulseEntry[] = $derived.by(() => {
    const c = this.centre;
    if (c.vue === "open" || c.vue === "site") return [];
    const montre = c.vue === "entry" ? c.entry.key : "";
    return this.live.filter(
      (e) => e.key !== montre && (!this.calme || e.class === "question"),
    );
  });

  /** Le rang d'une classe, d'après l'ordre des réglages. */
  rang(c: PulseEntry["class"]): number {
    const i = this.vue?.prefs.order.indexOf(c) ?? -1;
    return i < 0 ? 2 : i;
  }

  /** Relit le cœur (sondage du layout). */
  async lire() {
    const apps = fenetres.liste;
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
    const n = ++this.#demande;
    let v: PulseView;
    try {
      v = await core.pulseView(p);
    } catch {
      return;
    }
    if (n < this.#applique) return;
    this.#applique = n;
    // Au premier passage, les événements d'avant ne se rejouent pas ; un
    // cœur relancé repart de zéro.
    if (this.#vu < 0 || v.seq < this.#vu) this.#vu = v.seq;
    const neufs = v.events.filter((e) => (e.seq ?? 0) > this.#vu);
    this.#vu = Math.max(this.#vu, v.seq);
    if (
      JSON.stringify(v.live) !== JSON.stringify(this.vue?.live) ||
      JSON.stringify(v.working) !== JSON.stringify(this.vue?.working) ||
      JSON.stringify(v.calm) !== JSON.stringify(this.vue?.calm) ||
      JSON.stringify(v.prefs) !== JSON.stringify(this.vue?.prefs) ||
      JSON.stringify(v.events) !== JSON.stringify(this.vue?.events)
    )
      this.vue = v;
    // Une épingle tombe avec la fin de son activité.
    if (this.epingle && !v.live.some((e) => e.key === this.epingle))
      this.epingle = null;
    for (const e of neufs) {
      if (!e.takes_bar) continue;
      // Hubio a répondu pendant qu'on lit sa conversation : rien à dire.
      if (e.kind === "hubio_answered" && session.modal) continue;
      this.arriver(e);
    }
  }

  /** Un événement arrive : montré, mis à jour sur place, ou en attente. */
  arriver(e: PulseEntry) {
    const t = this.transitoire;
    const maintenant = Date.now();
    if (t && t.entry.key === e.key) {
      // La même source : sur place, sans nouvelle entrée.
      const ms = e.duration_ms ?? 4000;
      this.transitoire = { ...t, entry: e, fin: Date.now() + ms, total: ms };
      this.#minuter(ms);
      return;
    }
    if (t && maintenant - t.depuis < DWELL) {
      // La même source déjà en attente : remplacée, pas comptée deux fois.
      const i = this.#file.findIndex((f) => f.key === e.key);
      if (i >= 0) this.#file[i] = e;
      else this.#file.push(e);
      clearTimeout(this.#vider);
      this.#vider = setTimeout(
        () => this.#viderFile(),
        DWELL - (maintenant - t.depuis),
      );
      return;
    }
    this.#montrer(e);
  }

  #montrer(e: PulseEntry) {
    const ms = e.duration_ms ?? 6000;
    const now = Date.now();
    this.transitoire = { entry: e, depuis: now, fin: now + ms, total: ms };
    this.#minuter(ms);
  }

  #minuter(ms: number) {
    clearTimeout(this.#fin);
    this.#fin = setTimeout(() => {
      this.transitoire = null;
      if (this.#file.length) this.#viderFile();
    }, ms);
  }

  #viderFile() {
    const f = this.#file;
    this.#file = [];
    if (f.length === 0) return;
    // Un échec ne se fond pas dans un résumé : il passe d'abord, le reste
    // attend son tour.
    const echec = f.findIndex((e) => e.class === "failure");
    if (echec >= 0 && f.length >= 2) {
      this.#file = f.filter((_, i) => i !== echec);
      this.#montrer(f[echec]);
      return;
    }
    // Plusieurs à la fois : un résumé, les détails attendent dans la vue dépliée.
    this.#montrer(
      f.length >= 2 ? resume(f.length, this.rang("message")) : f[0],
    );
  }

  /** Un résultat local (Allow dans la barre) : montré comme un événement. */
  dire(entry: PulseEntry) {
    this.#file = [];
    this.#montrer(entry);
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
  effacer(key?: string) {
    if (key !== undefined && this.transitoire?.entry.key !== key) return;
    clearTimeout(this.#fin);
    this.transitoire = null;
    if (this.#file.length) this.#viderFile();
  }

  epingler(key: string) {
    this.epingle = key;
  }

  /** Lance ou arrête le Calm. */
  async calm(on: boolean) {
    try {
      await core.setPulseSettings({ calm: on });
    } catch {
      // rien : le prochain sondage dira l'état
    }
    await this.lire();
  }

  /** Sonde le cœur tant que le layout est monté. */
  suivre(): () => void {
    this.lire();
    const t = setInterval(() => this.lire(), 1500);
    return () => {
      clearInterval(t);
      clearTimeout(this.#fin);
      clearTimeout(this.#vider);
    };
  }
}

export const pulse = new Pulse();
