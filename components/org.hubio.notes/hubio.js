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
// Outils : fs_list, fs_stat, fs_read, fs_search, fs_write (crée, n'écrase
// jamais), fs_save (crée ou remplace, garde la version précédente),
// fs_mkdir, fs_move, fs_trash (corbeille, réversible).
"use strict";

window.hubio = {
  /** Appelle un outil ; rend son résultat, ou lève une Error lisible. */
  async call(tool, args = {}) {
    const url = `hubio://api/${tool}?params=${encodeURIComponent(JSON.stringify(args))}`;
    let answer;
    try {
      answer = await (await fetch(url)).json();
    } catch (e) {
      throw new Error(`Hubio injoignable (${e.message || e})`);
    }
    if (!answer.ok) throw new Error(answer.error || "erreur inconnue");
    return answer.result;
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
