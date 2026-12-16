// Le fil d'Ariane de la barre du haut (« Hubs › Lisbon trip › Web ») et le
// menu « Go anywhere » du logo (docs/barre.md).
//
// La barre appartient au layout ; ce qu'elle montre du hub ouvert (son nom,
// ses onglets, celui qui est affiché) vient de la page du hub, qui le pose
// ici et reçoit le choix fait dans le menu du fil. Ce module tient aussi :
// - le menu ouvert (un seul à la fois : un segment du fil, ou le logo) ;
// - l'app cachée le temps d'un menu (le menu est dessiné par l'accueil, une
//   app ouverte dans la zone le recouvrirait) ;
// - le dernier « moment » d'un menu fermé, pour que la page du hub ne croie
//   pas qu'on a quitté son app parce que l'accueil est passé devant.

import { shell } from "./shell.js";

/** Un onglet d'un hub, tel que le fil le montre. */
export interface OngletFil {
  /** Ce qui l'identifie dans la page du hub (`overview`, `threads`,
   *  `activity`, `web`, ou la clé d'un membre). */
  cle: string;
  libelle: string;
  /** L'icône : une sorte connue (voir Trail.svelte). */
  icone:
    | "overview"
    | "note"
    | "file"
    | "app"
    | "threads"
    | "activity"
    | "web";
  /** Ce qui s'écrit à droite dans le menu (« Note », « 3 threads »). */
  detail?: string;
  /** Un accord attend dans cet onglet. */
  attente?: boolean;
}

/** Une action en bas du menu des onglets (« Put something here »…). */
export interface ActionFil {
  cle: string;
  libelle: string;
  icone: "plus" | "arrange";
}

/** Ce que la page d'un hub donne au fil. */
export interface HubFil {
  id: string;
  nom: string;
  onglets: OngletFil[];
  /** L'onglet affiché. */
  onglet: string;
  actions: ActionFil[];
  choisir: (cle: string) => void;
  agir: (cle: string) => void;
}

/** Les onglets qui existent dans tout hub : changer de hub les garde. */
export const ONGLETS_FIXES = ["overview", "threads", "activity", "web"];

class Fil {
  /** Le hub à l'écran (posé par sa page), ou null. */
  hub: HubFil | null = $state(null);
  /** Le menu ouvert : l'indice d'un segment du fil, -1 pour le logo. */
  menu: number | null = $state(null);
  /** Quand un menu s'est fermé pour la dernière fois (ms). */
  ferme = 0;
  /** L'app que le menu a cachée, ramenée à sa fermeture. */
  #appCachee: number | null = null;

  /** Ouvre un menu (ou le referme si c'est le même). */
  async ouvrir(i: number) {
    if (this.menu === i) return this.fermer();
    this.menu = i;
    // Une app est dessinée par-dessus l'accueil : cachée le temps du menu.
    try {
      const w = await shell.windows();
      const devant = w.windows.find((x) => x.focused && !x.home);
      if (devant && this.menu !== null) {
        this.#appCachee = devant.id;
        await shell.home();
      }
    } catch {
      // Hors du shell : rien à cacher.
    }
  }

  /** Ferme le menu ; `ramener` : l'app cachée revient (on n'est pas parti
   *  ailleurs). Sans `ramener`, rend l'app cachée (à passer à un modal par
   *  session.appTransmise, qui la ramènera à sa fermeture). */
  fermer(ramener = true): number | null {
    if (this.menu === null) return null;
    this.menu = null;
    this.ferme = Date.now();
    const id = this.#appCachee;
    this.#appCachee = null;
    if (id !== null && ramener) shell.focus(id).catch(() => {});
    return ramener ? null : id;
  }

  /** Vrai si un menu est ouvert ou vient de se fermer (l'app revient). */
  recent = () => this.menu !== null || Date.now() - this.ferme < 2000;
}

export const fil = new Fil();
