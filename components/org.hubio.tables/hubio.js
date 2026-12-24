// Client minimal de l'API des apps Hubio, à copier dans une app.
//
// Une fenêtre d'app n'a que deux sortes d'adresses :
//   hubio://app/<id>/<fichier>  ses propres fichiers (HTML, CSS, JS, images) ;
//   hubio://api/<outil>?params=<JSON encodé>  un outil de fichiers, exécuté
//     par le cœur si le hubio.toml de l'app déclare les capabilities qu'il
//     exige (sinon : refus, avec la capability manquante).
//
// Seul GET passe (Servo ne transmet pas le corps des requêtes) : les
// arguments voyagent dans l'URL.
//
// Dans un hub (table [hub] du hubio.toml), hubio://system/hub dit le hub
// et ses ressources ; les outils sont limités à ces ressources.
//
// Outils : fs_list, fs_stat, fs_read, fs_search, fs_write (crée, n'écrase
// jamais), fs_save (crée ou remplace, garde la version précédente),
// fs_mkdir, fs_move, fs_trash (corbeille, réversible).
// Données propres de l'app (droit storage:kv:readwrite) : hubio.storage.
"use strict";

window.hubio = {
  /** Appelle un outil ; rend son résultat, ou lève une Error lisible. */
  async call(tool, args = {}) {
    const url = `hubio://api/${tool}?params=${encodeURIComponent(JSON.stringify(args))}`;
    let answer;
    try {
      answer = await (await fetch(url)).json();
    } catch (e) {
      throw new Error(`Hubio unreachable (${e.message || e})`);
    }
    if (!answer.ok) throw new Error(answer.error || "unknown error");
    return answer.result;
  },

  /** Le clé-valeur de l'app, gardé par le cœur (réglages, état) : valeurs
   *  JSON. Une erreur (droit absent…) rend `fallback` en lecture. */
  storage: {
    async get(key, fallback = null) {
      try {
        const r = await window.hubio.call("storage_get", { key });
        return r.found ? r.value : fallback;
      } catch {
        return fallback;
      }
    },
    set(key, value) {
      return window.hubio.call("storage_set", { key, value });
    },
  },

  /** Le hub dont l'app est la vue : { id, name, opens, members }, ou null
   *  si elle est ouverte seule. Le pont le fixe, pas la page. */
  async hub() {
    const answer = await (await fetch("hubio://system/hub")).json();
    if (!answer.ok) throw new Error(answer.error || "unknown error");
    return answer.result;
  },

  /** Les hubs qui rangent des ressources que l'app ouvre (table [hub]) :
   *  [{ id, name, members: [{ kind, target }] }], les plus récents d'abord. */
  async hubs() {
    const answer = await (await fetch("hubio://system/hubs")).json();
    if (!answer.ok) throw new Error(answer.error || "unknown error");
    return answer.result;
  },

  /** Vue d'un hub : la note `path` perd l'étiquette du hub (le fichier
   *  reste, et ses autres étiquettes aussi). */
  async untag(path) {
    const answer = await (await fetch(`hubio://system/untag?path=${encodeURIComponent(path)}`)).json();
    if (!answer.ok) throw new Error(answer.error || "unknown error");
    return answer.result;
  },

  /** Dit à l'accueil où est la colonne où l'on lit ou écrit (pixels CSS de
   *  la vue) : il y centre sa barre d'intention. Sans effet si l'app n'est
   *  pas ouverte depuis l'accueil. */
  contentBox(x, width) {
    fetch(`hubio://system/content-box?x=${Math.round(x)}&width=${Math.round(width)}`).catch(() => {});
  },

  /** What is open here, and what else could be, for the breadcrumb of the
   *  home page ("Apps › Tables › Lisbon trip" and its menu):
   *  `{ open, title, items: [{ id, title }], add: "New workbook" }`.
   *  `pick(id)` is called when the person chooses one there; `id` is null for
   *  the list, and `add` true for a new one. */
  trail: {
    said: "",
    set(now) {
      const text = JSON.stringify(now);
      if (text === this.said) return;
      this.said = text;
      fetch(`hubio://system/trail?now=${encodeURIComponent(text)}`).catch(() => {});
    },
    onPick(pick) {
      window.__hubioTrail = ({ id, add }) => pick(id ?? null, !!add);
    },
  },

  /** Ce que l'utilisateur regarde (document, texte sélectionné) : Hubio,
   *  ouvert par-dessus (Super+K), le montre et le joint à sa demande. */
  context: {
    set(ctx) {
      return window.hubio.call("context_set", ctx);
    },
    clear() {
      return window.hubio.call("context_clear", {});
    },
  },

  /** Lit un fichier texte entier (fs_read rend au plus 16 Kio par appel). */
  async readText(path) {
    let content = "";
    let offset = 0;
    for (;;) {
      const part = await this.call("fs_read", { path, offset, limit: 16384 });
      content += part.content;
      if (part.next_offset == null) return { content, size: part.size };
      offset = part.next_offset;
    }
  },
};
