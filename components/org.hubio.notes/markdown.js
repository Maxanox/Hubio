// Un rendu Markdown court et sûr, sans dépendance : tout le texte est
// échappé avant d'être mis en forme, donc une note ne peut pas injecter de
// HTML ni de script dans l'app.
//
// Pris en charge : titres (#), paragraphes, gras, italique, code en ligne,
// blocs de code (```), citations (>), listes à puces et numérotées, cases à
// cocher (- [ ] / - [x]), liens (affichés, jamais suivis : la fenêtre d'une
// app ne quitte pas ses fichiers), lignes horizontales (---) et tableaux
// simples (| a | b |).
"use strict";

window.markdown = (() => {
  const escape = (s) =>
    s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

  // Mise en forme d'une ligne, sur du texte déjà échappé.
  function inline(text) {
    const codes = [];
    let s = escape(text).replace(/`([^`]+)`/g, (_, c) => {
      codes.push(c);
      return `\u0000${codes.length - 1}\u0000`;
    });
    s = s
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/__([^_]+)__/g, "<strong>$1</strong>")
      .replace(/(^|[^*])\*([^*\s][^*]*)\*/g, "$1<em>$2</em>")
      .replace(/(^|[^\w])_([^_\s][^_]*)_(?!\w)/g, "$1<em>$2</em>")
      .replace(/~~([^~]+)~~/g, "<del>$1</del>")
      .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, '<span class="lien" title="$2">$1</span>');
    return s.replace(/\u0000(\d+)\u0000/g, (_, i) => `<code>${codes[i]}</code>`);
  }

  const cells = (line) =>
    line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());

  /**
   * Rend `source` en HTML. Chaque case à cocher porte `data-ligne`, le numéro
   * de sa ligne dans la source, pour que l'app puisse la cocher.
   */
  function render(source) {
    const lines = source.replace(/\r\n?/g, "\n").split("\n");
    const out = [];
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];

      if (/^\s*```/.test(line)) {
        const code = [];
        i++;
        while (i < lines.length && !/^\s*```/.test(lines[i])) code.push(lines[i++]);
        i++;
        out.push(`<pre><code>${escape(code.join("\n"))}</code></pre>`);
        continue;
      }
      if (!line.trim()) {
        i++;
        continue;
      }
      const titre = /^(#{1,6})\s+(.*)$/.exec(line);
      if (titre) {
        const n = titre[1].length;
        out.push(`<h${n}>${inline(titre[2])}</h${n}>`);
        i++;
        continue;
      }
      if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
        out.push("<hr>");
        i++;
        continue;
      }
      if (/^\s*>/.test(line)) {
        const quote = [];
        while (i < lines.length && /^\s*>/.test(lines[i])) {
          quote.push(lines[i++].replace(/^\s*>\s?/, ""));
        }
        out.push(`<blockquote>${render(quote.join("\n"))}</blockquote>`);
        continue;
      }
      if (/^\s*\|.*\|\s*$/.test(line) && /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1] || "")) {
        const head = cells(line);
        i += 2;
        const rows = [];
        while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) rows.push(cells(lines[i++]));
        out.push(
          "<table><thead><tr>" +
            head.map((c) => `<th>${inline(c)}</th>`).join("") +
            "</tr></thead><tbody>" +
            rows.map((r) => "<tr>" + r.map((c) => `<td>${inline(c)}</td>`).join("") + "</tr>").join("") +
            "</tbody></table>",
        );
        continue;
      }
      const item = /^\s*([-*+]|\d+[.)])\s+/;
      if (item.test(line)) {
        const ordered = /^\s*\d/.test(line);
        const items = [];
        while (i < lines.length && item.test(lines[i]) && /^\s*\d/.test(lines[i]) === ordered) {
          let text = lines[i].replace(item, "");
          const task = /^\[([ xX])\]\s+(.*)$/.exec(text);
          if (task) {
            const done = task[1] !== " ";
            items.push(
              `<li class="tache${done ? " faite" : ""}">` +
                `<span class="case" data-ligne="${i}"></span><span>${inline(task[2])}</span></li>`,
            );
          } else {
            items.push(`<li>${inline(text)}</li>`);
          }
          i++;
        }
        const tag = ordered ? "ol" : "ul";
        out.push(`<${tag}>${items.join("")}</${tag}>`);
        continue;
      }
      const para = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !/^(#{1,6}\s|\s*```|\s*>|\s*([-*+]|\d+[.)])\s+)/.test(lines[i])
      ) {
        para.push(inline(lines[i++]));
      }
      if (para.length) out.push(`<p>${para.join("<br>")}</p>`);
      else i++;
    }
    return out.join("\n");
  }

  /** Coche ou décoche la case de la ligne `n` ; rend la nouvelle source. */
  function toggleTask(source, n) {
    const lines = source.replace(/\r\n?/g, "\n").split("\n");
    lines[n] = lines[n].replace(/\[([ xX])\]/, (_, c) => (c === " " ? "[x]" : "[ ]"));
    return lines.join("\n");
  }

  /** Le titre d'une note : son premier titre, sinon sa première ligne. */
  function title(source) {
    const lines = source.split("\n").map((l) => l.trim()).filter(Boolean);
    const h = lines.find((l) => /^#{1,6}\s/.test(l));
    return (h || lines[0] || "").replace(/^#{1,6}\s+/, "").replace(/[*_`]/g, "").trim();
  }

  /** Un court extrait lisible, sans la syntaxe Markdown. */
  function excerpt(source) {
    return source
      .split("\n")
      .filter((l) => l.trim() && !/^#{1,6}\s/.test(l) && !/^\s*(```|[-*_]{3,}\s*$|\|)/.test(l))
      .map((l) => l.replace(/^\s*([-*+>]|\d+[.)])\s+(\[[ xX]\]\s+)?/, "").replace(/[*_`#]/g, ""))
      .join(" ")
      .slice(0, 120);
  }

  return { render, toggleTask, title, excerpt };
})();
