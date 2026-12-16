// Les tableaux d'un doc : un tableau Markdown (| a | b |) lu en cases et
// réécrit, pour que Docs l'édite case par case comme un petit tableur. Le
// fichier reste du Markdown ordinaire ; les agents l'écrivent comme tout bloc
// (doc_edit). Rien ici ne touche au cœur.
"use strict";

const tableau = (() => {
  /** Les cases d'une ligne `| a | b \| c |` : `\|` est une barre dans la case. */
  function cases(ligne) {
    let s = ligne.trim();
    if (s.startsWith("|")) s = s.slice(1);
    if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
    const out = [];
    let cur = "";
    for (let i = 0; i < s.length; i++) {
      if (s[i] === "\\" && s[i + 1] === "|") {
        cur += "|";
        i++;
      } else if (s[i] === "|") {
        out.push(cur.trim());
        cur = "";
      } else cur += s[i];
    }
    out.push(cur.trim());
    return out;
  }

  const estSeparation = (ligne) => /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(ligne);

  /**
   * Un tableau Markdown → { retrait, entete, aligns, lignes }, ou null si le
   * texte n'en est pas un (on le laisse alors au champ Markdown).
   * aligns : "left" | "center" | "right" | "" par colonne.
   */
  function lire(md) {
    const lignes = md.replace(/\r\n?/g, "\n").split("\n").filter((l) => l.trim());
    if (lignes.length < 2 || !estSeparation(lignes[1])) return null;
    if (lignes.some((l, i) => i !== 1 && !/^\s*\|.*\|\s*$/.test(l))) return null;
    const retrait = /^( *)/.exec(lignes[0])[1];
    const entete = cases(lignes[0]);
    const n = entete.length;
    const aligns = cases(lignes[1]).map((c) => {
      const g = c.startsWith(":");
      const d = c.endsWith(":");
      return g && d ? "center" : d ? "right" : g ? "left" : "";
    });
    const ajuster = (l) => {
      const x = l.slice(0, n);
      while (x.length < n) x.push("");
      return x;
    };
    return {
      retrait,
      entete,
      aligns: ajuster(aligns),
      lignes: lignes.slice(2).map((l) => ajuster(cases(l))),
    };
  }

  /** Une case écrite : barres échappées, pas de retour à la ligne. */
  const ecrireCase = (t) => String(t ?? "").replace(/\r?\n/g, " ").replace(/\|/g, "\\|").trim();

  /** Le tableau réécrit en Markdown, colonnes alignées pour rester lisible. */
  function ecrire(t) {
    const n = t.entete.length;
    const toutes = [t.entete, ...t.lignes].map((l) => l.map(ecrireCase));
    const larg = [];
    for (let c = 0; c < n; c++) larg.push(Math.max(3, ...toutes.map((l) => [...l[c]].length)));
    const pad = (s, c) => s + " ".repeat(Math.max(0, larg[c] - [...s].length));
    const ligne = (l) => `${t.retrait}| ${l.map(pad).join(" | ")} |`;
    const sep = t.aligns.map((a, c) => {
      const tirets = "-".repeat(Math.max(1, larg[c] - (a === "center" ? 2 : a ? 1 : 0)));
      return a === "center" ? `:${tirets}:` : a === "right" ? `${tirets}:` : a === "left" ? `:${tirets}` : tirets;
    });
    return [ligne(toutes[0]), `${t.retrait}| ${sep.join(" | ")} |`, ...toutes.slice(1).map(ligne)].join("\n");
  }

  /** Un nombre tel qu'on l'écrit dans un tableau (1 200, 12,5 %, -3.4 €). */
  const nombre = (s) => /^[-+]?[$€£]?\s?\d[\d\s.,]*\s?(%|€|\$|£|k|M)?$/.test(String(s).trim());

  /** L'alignement montré : celui du Markdown, sinon à droite pour une colonne de nombres. */
  function alignement(t, c) {
    if (t.aligns[c]) return t.aligns[c];
    const vals = t.lignes.map((l) => l[c]).filter((v) => v);
    return vals.length && vals.every(nombre) ? "right" : "";
  }

  /**
   * Ce qu'un agent a changé entre deux tableaux : les lignes gardées sont
   * appariées (plus longue suite commune), celles d'entre deux se comparent
   * case par case. Rend { entete: [avant|undefined], lignes: [{ ajoutee,
   * avant: [case d'avant|undefined] }], retirees: [{ apres, cases }] }.
   */
  function comparer(avant, apres) {
    const cle = (l) => l.join("\u0001");
    const a = avant.lignes.map(cle);
    const b = apres.lignes.map(cle);
    // Plus longue suite commune.
    const L = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
    for (let i = a.length - 1; i >= 0; i--) {
      for (let j = b.length - 1; j >= 0; j--) {
        L[i][j] = a[i] === b[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
      }
    }
    const paires = [];
    for (let i = 0, j = 0; i < a.length && j < b.length; ) {
      if (a[i] === b[j]) {
        paires.push([i, j]);
        i++;
        j++;
      } else if (L[i + 1][j] >= L[i][j + 1]) i++;
      else j++;
    }
    paires.push([a.length, b.length]);
    const lignes = apres.lignes.map(() => ({ ajoutee: false, avant: [] }));
    const retirees = [];
    let pi = 0;
    let pj = 0;
    for (const [i, j] of paires) {
      const ga = avant.lignes.slice(pi, i);
      const gb = apres.lignes.slice(pj, j);
      // Une ligne d'entre deux va avec celle d'avant qui a la même première
      // case, sinon avec une qui garde au moins la moitié de ses cases ;
      // sans partenaire, elle est ajoutée (et l'autre retirée).
      const prise = new Set();
      const communes = (x, y) => x.filter((v, c) => v === (y[c] ?? "")).length;
      for (let k = 0; k < gb.length; k++) {
        let m = ga.findIndex((x, q) => !prise.has(q) && x[0] === gb[k][0] && gb[k][0] !== "");
        if (m < 0) m = ga.findIndex((x, q) => !prise.has(q) && communes(gb[k], x) * 2 >= gb[k].length);
        if (m < 0) {
          lignes[pj + k].ajoutee = true;
          continue;
        }
        prise.add(m);
        gb[k].forEach((v, c) => {
          if ((ga[m][c] ?? "") !== v) lignes[pj + k].avant[c] = ga[m][c] ?? "";
        });
      }
      ga.forEach((x, q) => {
        if (!prise.has(q)) retirees.push({ apres: pj + gb.length - 1, cases: x });
      });
      pi = i + 1;
      pj = j + 1;
    }
    const entete = [];
    apres.entete.forEach((v, c) => {
      if ((avant.entete[c] ?? "") !== v) entete[c] = avant.entete[c] ?? "";
    });
    return { entete, lignes, retirees };
  }

  return { lire, ecrire, alignement, comparer };
})();
