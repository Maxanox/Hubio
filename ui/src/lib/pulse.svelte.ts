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

/** Ce que montre le centre. */
export type Centre =
  | { vue: "rest" }
  | { vue: "calm" }
  | { vue: "open" }
  | { vue: "entry"; entry: PulseEntry; transient: boolean };

/** Un résumé de plusieurs événements arrivés ensemble. */
function resume(n: number): PulseEntry {
  return {
    key: "summary",
    class: "message",
    rank: 2,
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
  /** L'événement montré en ce moment, et depuis quand. */
  transitoire: { entry: PulseEntry; depuis: number } | null = $state(null);
  /** L'activité que l'utilisateur a mise au centre. */
  epingle: string | null = $state(null);
  /** La vue dépliée. */
  ouvert = $state(false);
  /** Les réponses données dans la vue dépliée, montrées sur place. */
  resultats: Record<string, { texte: string; ok: boolean }> = $state({});

  #vu = -1;
  #file: PulseEntry[] = [];
  #fin: ReturnType<typeof setTimeout> | undefined;
  #vider: ReturnType<typeof setTimeout> | undefined;

  /** Les activités qui peuvent prendre la barre. */
  live = $derived((this.vue?.live ?? []).filter((e) => e.takes_bar));
  calme = $derived(this.vue?.calm.on ?? false);

  /** Ce que montre le centre, selon l'arbitre du cœur et le temps d'ici. */
  centre: Centre = $derived.by(() => {
    if (this.ouvert) return { vue: "open" };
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
    if (c.vue === "open") return [];
    const montre = c.vue === "entry" ? c.entry.key : "";
    return this.live.filter(
      (e) => e.key !== montre && (!this.calme || e.class === "question"),
    );
  });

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
    let v: PulseView;
    try {
      v = await core.pulseView(p);
    } catch {
      return;
    }
    // Au premier passage, les événements d'avant ne se rejouent pas.
    if (this.#vu < 0) this.#vu = v.seq;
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
      this.transitoire = { entry: e, depuis: t.depuis };
      this.#minuter(e.duration_ms ?? 4000);
      return;
    }
    if (t && maintenant - t.depuis < DWELL) {
      this.#file.push(e);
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
    this.transitoire = { entry: e, depuis: Date.now() };
    this.#minuter(e.duration_ms ?? 6000);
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
    // Plusieurs à la fois : un résumé, les détails attendent dans la vue dépliée.
    this.#montrer(f.length >= 2 ? resume(f.length) : f[0]);
  }

  /** Un résultat local (Allow dans la barre) : montré comme un événement. */
  dire(entry: PulseEntry) {
    this.#file = [];
    this.#montrer(entry);
  }

  /** Le message montré s'efface (on l'a ouvert, on y a répondu). */
  effacer() {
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
    return () => clearInterval(t);
  }
}

export const pulse = new Pulse();
