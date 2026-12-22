// Les tableaux d'un doc : un tableau Markdown (| a | b |) lu en cases et
// réécrit, pour que Docs l'édite case par case comme un petit tableur. Le
// fichier reste du Markdown ordinaire ; les agents l'écrivent comme tout bloc
// (doc_edit). Rien ici ne touche au cœur.
"use strict";

const markdownTable = (() => {
  /** Les cases d'une ligne `| a | b \| c |` : `\|` est une barre dans la case. */
  function cases(row) {
    let s = row.trim();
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

  const isSeparator = (row) => /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(row);

  /**
   * Un tableau Markdown → { retrait, entete, aligns, lignes }, ou null si le
   * texte n'en est pas un (on le laisse alors au champ Markdown).
   * aligns : "left" | "center" | "right" | "" par colonne.
   */
  function read(md) {
    const rows = md.replace(/\r\n?/g, "\n").split("\n").filter((l) => l.trim());
    if (rows.length < 2 || !isSeparator(rows[1])) return null;
    if (rows.some((l, i) => i !== 1 && !/^\s*\|.*\|\s*$/.test(l))) return null;
    const indent = /^( *)/.exec(rows[0])[1];
    const header = cases(rows[0]);
    const n = header.length;
    const aligns = cases(rows[1]).map((c) => {
      const g = c.startsWith(":");
      const d = c.endsWith(":");
      return g && d ? "center" : d ? "right" : g ? "left" : "";
    });
    const fit = (l) => {
      const x = l.slice(0, n);
      while (x.length < n) x.push("");
      return x;
    };
    return {
      indent,
      header,
      aligns: fit(aligns),
      rows: rows.slice(2).map((l) => fit(cases(l))),
    };
  }

  /** Une case écrite : barres échappées, pas de retour à la ligne. */
  const writeCell = (t) => String(t ?? "").replace(/\r?\n/g, " ").replace(/\|/g, "\\|").trim();

  /** Le tableau réécrit en Markdown, colonnes alignées pour rester lisible. */
  function write(t) {
    const n = t.header.length;
    const all = [t.header, ...t.rows].map((l) => l.map(writeCell));
    const colWidths = [];
    for (let c = 0; c < n; c++) colWidths.push(Math.max(3, ...all.map((l) => [...l[c]].length)));
    const pad = (s, c) => s + " ".repeat(Math.max(0, colWidths[c] - [...s].length));
    const row = (l) => `${t.indent}| ${l.map(pad).join(" | ")} |`;
    const sep = t.aligns.map((a, c) => {
      const dashes = "-".repeat(Math.max(1, colWidths[c] - (a === "center" ? 2 : a ? 1 : 0)));
      return a === "center" ? `:${dashes}:` : a === "right" ? `${dashes}:` : a === "left" ? `:${dashes}` : dashes;
    });
    return [row(all[0]), `${t.indent}| ${sep.join(" | ")} |`, ...all.slice(1).map(row)].join("\n");
  }

  /** Un nombre tel qu'on l'écrit dans un tableau (1 200, 12,5 %, -3.4 €). */
  const number = (s) => /^[-+]?[$€£]?\s?\d[\d\s.,]*\s?(%|€|\$|£|k|M)?$/.test(String(s).trim());

  /** L'alignement montré : celui du Markdown, sinon à droite pour une colonne de nombres. */
  function alignment(t, c) {
    if (t.aligns[c]) return t.aligns[c];
    const vals = t.rows.map((l) => l[c]).filter((v) => v);
    return vals.length && vals.every(number) ? "right" : "";
  }

  /**
   * Ce qu'un agent a changé entre deux tableaux : les lignes gardées sont
   * appariées (plus longue suite commune), celles d'entre deux se comparent
   * case par case. Rend { entete: [avant|undefined], lignes: [{ ajoutee,
   * avant: [case d'avant|undefined] }], retirees: [{ apres, cases }] }.
   */
  function compare(before, after) {
    const key = (l) => l.join("\u0001");
    const a = before.rows.map(key);
    const b = after.rows.map(key);
    // Plus longue suite commune.
    const L = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
    for (let i = a.length - 1; i >= 0; i--) {
      for (let j = b.length - 1; j >= 0; j--) {
        L[i][j] = a[i] === b[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
      }
    }
    const pairs = [];
    for (let i = 0, j = 0; i < a.length && j < b.length; ) {
      if (a[i] === b[j]) {
        pairs.push([i, j]);
        i++;
        j++;
      } else if (L[i + 1][j] >= L[i][j + 1]) i++;
      else j++;
    }
    pairs.push([a.length, b.length]);
    const rows = after.rows.map(() => ({ added: false, before: [] }));
    const retirees = [];
    let pi = 0;
    let nextB = 0;
    for (const [i, j] of pairs) {
      const ga = before.rows.slice(pi, i);
      const gb = after.rows.slice(nextB, j);
      // Une ligne d'entre deux va avec celle d'avant qui a la même première
      // case, sinon avec une qui garde au moins la moitié de ses cases ;
      // sans partenaire, elle est ajoutée (et l'autre retirée).
      const taken = new Set();
      const shared = (x, y) => x.filter((v, c) => v === (y[c] ?? "")).length;
      for (let k = 0; k < gb.length; k++) {
        let m = ga.findIndex((x, q) => !taken.has(q) && x[0] === gb[k][0] && gb[k][0] !== "");
        if (m < 0) m = ga.findIndex((x, q) => !taken.has(q) && shared(gb[k], x) * 2 >= gb[k].length);
        if (m < 0) {
          rows[nextB + k].added = true;
          continue;
        }
        taken.add(m);
        gb[k].forEach((v, c) => {
          if ((ga[m][c] ?? "") !== v) rows[nextB + k].before[c] = ga[m][c] ?? "";
        });
      }
      ga.forEach((x, q) => {
        if (!taken.has(q)) retirees.push({ after: nextB + gb.length - 1, cases: x });
      });
      pi = i + 1;
      nextB = j + 1;
    }
    const header = [];
    after.header.forEach((v, c) => {
      if ((before.header[c] ?? "") !== v) header[c] = before.header[c] ?? "";
    });
    return { header, rows, retirees };
  }

  return { read, write, alignment, compare };
})();
