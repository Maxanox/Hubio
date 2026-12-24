// Un rendu Markdown court et sûr, sans dépendance : tout le texte est
// échappé avant d'être mis en forme, donc un doc ne peut pas injecter de
// HTML ni de script dans l'app.
//
// Pris en charge : titres (#), paragraphes, gras, italique, code en ligne,
// blocs de code (```), citations (>), listes à puces et numérotées, cases à
// cocher (- [ ] / - [x]), liens (une adresse Web s'ouvre en visite, par le
// shell ; un doc ou un fichier porte `data-file`, que docs.js ouvre), lignes horizontales (---) et tableaux
// simples (| a | b |), formules mathématiques en LaTeX ($…$ et \(…\) dans
// une ligne, $$…$$ et \[…\] en bloc), rendues par KaTeX quand le thème le
// fournit (hubio://theme/katex/), sinon laissées en source.
"use strict";

window.markdown = (() => {
  const escape = (s) =>
    s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

  // Une formule en HTML. KaTeX échappe lui-même la source ; une formule
  // invalide reste lisible (en rouge, par throwOnError: false).
  function math(tex, display) {
    if (window.katex) {
      try {
        return window.katex.renderToString(tex, {
            displayMode: display,
            output: "html",
            throwOnError: false,
          });
      } catch (_) {
        // Repli sur la source, plus bas.
      }
    }
    const src = escape(display ? `$$${tex}$$` : `$${tex}$`);
    return display ? `<pre class="math"><code>${src}</code></pre>` : `<code class="math">${src}</code>`;
  }

  // Une formule dans la ligne : \(…\), ou $…$ sans espace juste à
  // l'intérieur ni chiffre juste après (« 5 $ et 10 $ » reste du texte).
  const INLINE_MATH = /\\\((.+?)\\\)|\$(?!\s)((?:\\\$|[^$])+?)(?<!\s)\$(?!\d)/g;

  /** A link: a page of the Web, or a file (`data-file`), or its text alone. */
  function link(to, html) {
    if (/^https?:\/\/[^\s"<>]+$/i.test(to)) {
      return `<a class="link" href="${escape(to.replace(/^http:/i, "https:"))}" title="${escape(to)}">${html}</a>`;
    }
    if (!/^[a-z][a-z0-9+.-]*:|^#|^\/\//i.test(to)) return `<a class="link" data-file="${escape(to)}">${html}</a>`;
    return `<span class="link" title="${escape(to)}">${html}</span>`;
  }

  /** A picture beside the docs, or among the user's: drawn by the shell. One of
   *  the Web is only named: a doc loads nothing from there. */
  function picture(to, alt) {
    if (/^[a-z][a-z0-9+.-]*:|^\/\//i.test(to)) return link(to, escape(alt || to));
    let path = to;
    try {
      path = decodeURIComponent(to);
    } catch {
      // A lone %: the name as it is.
    }
    if (!path.startsWith("~/")) path = `~/Documents/Docs/${path.replace(/^\.\//, "")}`;
    return `<img class="picture" data-file="${escape(path)}" alt="${escape(alt)}" src="hubio://system/picture?path=${encodeURIComponent(path)}">`;
  }

  /** What follows an address in a sentence is not in it. */
  function bare(url) {
    let end = /[.,;:!?'"»…*_~]*$/.exec(url).index;
    while (url[end - 1] === ")" && url.slice(0, end).split("(").length < url.slice(0, end).split(")").length) end--;
    return [url.slice(0, end), url.slice(end)];
  }

  const styled = (html) => html
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/__([^_]+)__/g, "<strong>$1</strong>")
    .replace(/(^|[^*])\*([^*\s][^*]*)\*/g, "$1<em>$2</em>")
    .replace(/(^|[^\w])_([^_\s][^_]*)_(?!\w)/g, "$1<em>$2</em>")
    .replace(/~~([^~]+)~~/g, "<del>$1</del>");

  // Mise en forme d'une ligne. Le code, les formules et les liens sont mis de
  // côté avant d'échapper le reste : une adresse n'est pas mise en forme.
  function inline(text) {
    const codes = [];
    const keep = (html) => {
      codes.push(html);
      return `\u0000${codes.length - 1}\u0000`;
    };
    let s = escape(
      text
        .replace(/`([^`]+)`/g, (_, c) => keep(`<code>${escape(c)}</code>`))
        .replace(/!\[([^\]\n]*)\]\((?:<([^<>\n]+)>|((?:[^()\s]|\([^()\s]*\))+))\)/g, (_, alt, a, b) => keep(picture(a ?? b, alt)))
        .replace(/\[([^\]]+)\]\((?:<([^<>\n]+)>|((?:[^()\s]|\([^()\s]*\))+))\)/g, (_, label, a, b) =>
          keep(link(a ?? b, styled(escape(label)))))
        .replace(/\[\[([^\[\]\n]+)\]\]/g, (_, name) =>
          keep(`<a class="link" data-title="${escape(name)}">${escape(name)}</a>`))
        .replace(INLINE_MATH, (_, a, b) => keep(math(a ?? b, false)))
        .replace(/<?\b(https?:\/\/[^\s<>\u0000]+)>?/g, (_, found) => {
          const [url, after] = bare(found);
          return keep(link(url, escape(url.replace(/^https?:\/\/(www\.)?/i, "").replace(/\/$/, "")))) + after;
        }),
    );
    s = styled(s);
    // A link can hold code: twice at most.
    for (let turn = 0; turn < 2; turn++) s = s.replace(/\u0000(\d+)\u0000/g, (_, i) => codes[i] ?? "");
    return s;
  }

  const cells = (line) =>
    line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());

  /**
   * Rend `source` en HTML. Chaque case à cocher porte `data-line`, le numéro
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
      // Une section qu'un agent est en train d'écrire (Docs).
      const pending = /^\s*<!-- hubio:pending (.*?)\s*-->\s*$/.exec(line);
      if (pending) {
        out.push(`<p class="pending-text">Hubio is writing: ${escape(pending[1])}</p>`);
        i++;
        continue;
      }
      // Une formule en bloc : $$…$$ ou \[…\], sur une ou plusieurs lignes.
      const block = /^\s*(\$\$|\\\[)/.exec(line);
      if (block) {
        const end = block[1] === "$$" ? "$$" : "\\]";
        let tex = line.trim().slice(2);
        let j = i;
        while (!tex.trimEnd().endsWith(end) && j + 1 < lines.length) tex += "\n" + lines[++j];
        if (tex.trimEnd().endsWith(end)) {
          out.push(`<div class="math-block">${math(tex.trimEnd().slice(0, -2).trim(), true)}</div>`);
          i = j + 1;
          continue;
        }
        // Sans fin, la ligne reste du texte.
      }
      const title = /^(#{1,6})\s+(.*)$/.exec(line);
      if (title) {
        const n = title[1].length;
        out.push(`<h${n}>${inline(title[2])}</h${n}>`);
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
          const line = i++;
          // The lines of the same item, further in.
          const more = [];
          while (i < lines.length && /^\s{2,}\S/.test(lines[i]) && !item.test(lines[i])) more.push(lines[i++]);
          // Code, or a formula: a block of its own.
          const rest = more.some((l) => /^\s*(```|\$\$)/.test(l))
            ? render(more.map((l) => l.slice(Math.min(/^\s*/.exec(l)[0].length, /^\s*/.exec(more[0])[0].length))).join("\n"))
            : more.map((l) => `<br>${inline(l.trim())}`).join("");
          const task = /^\[([ xX])\](?:\s+(.*))?$/.exec(text);
          if (task) {
            const done = task[1] !== " ";
            items.push(
              `<li class="task${done ? " done" : ""}">` +
                `<span class="checkbox" data-line="${line}"></span><span>${inline(task[2] || "")}${rest}</span></li>`,
            );
          } else {
            items.push(`<li>${inline(text)}${rest}</li>`);
          }
        }
        const tag = ordered ? "ol" : "ul";
        // Une liste numérotée garde son premier numéro (un bloc de Docs
        // montre un élément seul : « 3. » reste 3).
        const startAttr = ordered ? Number(/^\s*(\d+)/.exec(line)[1]) : 1;
        const start = ordered && startAttr !== 1 ? ` start="${startAttr}"` : "";
        out.push(`<${tag}${start}>${items.join("")}</${tag}>`);
        continue;
      }
      const para = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !/^(#{1,6}\s|\s*```|\s*>|\s*([-*+]|\d+[.)])\s+|\s*(\$\$|\\\[))/.test(lines[i])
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

  /** Le titre d'un doc : son premier titre, sinon sa première ligne. */
  function title(source) {
    const lines = source.split("\n").map((l) => l.trim()).filter(Boolean);
    const h = lines.find((l) => /^#{1,6}\s/.test(l));
    return (h || lines[0] || "").replace(/^#{1,6}\s+/, "").replace(/\[([^\]]+)\]\((?:<[^<>\n]+>|[^)\s]+)\)/g, "$1").replace(/[*_`]/g, "").trim();
  }

  /** Un court extrait lisible, sans la syntaxe Markdown. */
  function excerpt(source) {
    return source
      .replace(/^\s*(\$\$|\\\[)[\s\S]*?(\$\$|\\\])\s*$/gm, "") // formules en bloc
      .split("\n")
      .filter((l) => l.trim() && !/^#{1,6}\s/.test(l) && !/^\s*(```|[-*_]{3,}\s*$|\|)/.test(l))
      .map((l) => l
        .replace(/^\s*([-*+>]|\d+[.)])\s+(\[[ xX]\]\s+)?/, "")
        .replace(/!?\[([^\]]*)\]\((?:<[^<>\n]+>|[^)\s]+)\)/g, "$1")
        .replace(/\[\[([^\]\n]+)\]\]/g, "$1")
        .replace(/[*_`#$]/g, "").trim())
      .filter(Boolean)
      .join(" ")
      .slice(0, 120);
  }

  /**
   * Après la mise en page, prépare les SVG de KaTeX (trait des racines,
   * flèches, grandes accolades) pour Servo, qui les dessine à part, sans la
   * feuille de style de la page. Même code que fixMath dans
   * ui/src/lib/components/Reply.svelte.
   * - Couleur du texte en attribut : leur `fill: currentColor` n'y arrive pas
   *   (le trait sortirait noir).
   * - Tailles en `em` en pixels, et largeur ramenée à celle de leur boîte :
   *   KaTeX les fait larges de 400em, rognées par leur boîte ; Servo réduit
   *   une image aussi large et le symbole de la racine disparaît.
   */
  function fixMath(root) {
    for (const svg of root.querySelectorAll(".katex svg")) {
      const box = svg.parentElement;
      const style = getComputedStyle(box);
      svg.setAttribute("fill", style.color);
      const em = parseFloat(style.fontSize);
      const height = /^([\d.]+)em$/.exec(svg.getAttribute("height") || "");
      if (height) svg.setAttribute("height", `${Number(height[1]) * em}px`);
      if (/em$/.test(svg.getAttribute("width") || "") && box.offsetWidth > 0) {
        svg.setAttribute("width", `${Math.ceil(box.offsetWidth)}px`);
      }
    }
  }

  return { render, inline, toggleTask, title, excerpt, fixMath };
})();
