// Writing in a document as in any page: a click puts the caret in the text,
// Enter goes on below, the arrows go from one line to the next, "# ", "- " or
// "[] " make a title, a list or a to-do, and "/" lists the rest.
//
// The document stays in blocks (docs.js): the one being written is a field
// that looks like what it writes, without its Markdown marks. Each is saved on
// its own when left, or after a pause, one after the other. What is not saved
// yet is shown as if it was, and what could not be is kept.
//
// Uses `state`, `ui`, `renderDoc`… of docs.js, once it runs.
"use strict";

const writing = (() => {
  /** Saved after this long without a key. */
  const PAUSE_MS = 1200;
  const MARKS =
    /^( *)(#{1,6}(?:[ \t]+|$)|[-*+] \[[ xX]\](?: |$)|[-*+](?: |$)|\d{1,9}[.)](?: |$)|> ?)?/;
  const HINTS = {
    p: "Write, or type / for titles, lists, tables…", h1: "Title", h2: "Heading", h3: "Small heading",
    bullet: "List", number: "List", task: "To do", quote: "Quote", code: "Code", math: "Formula, in LaTeX",
  };

  /** The one being written, or null: { doc, id, base, saved, was, kind, mark,
   *  indent, text, el, field… }. `saved` is the Markdown that the document has,
   *  `was` the parts it was read as. `prev` is the one it comes after when that
   *  one may have no id yet, `above` the ids of those above (null: at the end).
   *  `also` goes when it is saved: what was joined to it. `split`: what it was
   *  cut into when saved, before the last. */
  let flow = null;
  /** Left, and not saved yet (or refused: `failed`), in the order they were. */
  let waiting = [];
  let queue = Promise.resolve();
  let count = 0;

  // ---- A block and its text ---------------------------------------------------

  const kindOf = (mark) =>
    !mark ? "p"
    : mark[0] === "#" ? `h${mark.trim().length}`
    : mark[0] === ">" ? "quote"
    : /\[/.test(mark) ? "task"
    : /\d/.test(mark) ? "number"
    : "bullet";
  /** Between two lines that are not shown: code, a formula. */
  const FENCED = /^(`{3,}[^\n`]*|\$\$)\n(?:([^]*)\n)?(`{3,}|\$\$)\s*$/;
  const isFenced = (kind) => kind === "code" || kind === "math";
  /** Enter, Backspace and the rest are those of any text field. */
  const isPlain = (kind) => kind === "raw" || isFenced(kind);
  const isItem = (kind) => kind === "bullet" || kind === "number" || kind === "task";

  /** How far the lines after the first one go in, in a list. */
  const inner = (f) => " ".repeat(f.indent.length + (/^\d/.test(f.mark) ? f.mark.length : 2));

  /** What a block says, and how it starts. */
  function parts(b) {
    const text = b.markdown;
    const raw = { kind: "raw", mark: "", indent: "", text };
    const fenced = isFenced(b.kind) && FENCED.exec(text);
    if (fenced) return { kind: b.kind, mark: `${fenced[1]}\n`, end: `\n${fenced[3]}`, indent: "", text: fenced[2] || "" };
    if (["code", "math", "table", "rule", "front matter"].includes(b.kind)) return raw;
    const [all, indent, mark = ""] = MARKS.exec(text);
    const kind = kindOf(mark);
    // A title underlined with ===.
    if (/^h\d/.test(b.kind) && !/^h/.test(kind)) return raw;
    if (kind === "quote") {
      return { kind, mark: "> ", indent: "", text: text.replace(/^ *> ?/gm, "") };
    }
    // Code, by its four spaces.
    if (kind === "p") return /^( {4}|\t)/.test(text) ? raw : { kind, mark, indent: "", text: text.trimStart() };
    const f = { kind, mark: `${mark.trimEnd()} `, indent, text: text.slice(all.length) };
    if (isItem(kind)) f.text = f.text.replace(new RegExp(`\\n {1,${inner(f).length}}`, "g"), "\n");
    else f.text = f.text.trimStart();
    return f;
  }

  const partsOf = ({ kind, mark, end, indent, text }) => ({ kind, mark, end, indent, text });
  const isAsRead = (f) => f.was && ["kind", "mark", "indent", "text"].every((k) => f.was[k] === f[k]);

  /** Its Markdown; empty when it says nothing. */
  function source(f) {
    // Only opened: not a space of it changes, even when it says nothing.
    if (isAsRead(f)) return f.saved;
    if (!f.text.trim()) return "";
    if (f.kind === "raw" || f.kind === "p") return f.text;
    if (isFenced(f.kind)) return f.mark + f.text + f.end;
    if (f.kind === "quote") return f.text.split("\n").map((l) => `> ${l}`).join("\n");
    if (isItem(f.kind)) return f.indent + f.mark + f.text.replace(/\n(?=[^\n])/g, `\n${inner(f)}`);
    return f.mark + f.text.replace(/\n+/g, " ");
  }

  const blockKind = (f) =>
    isItem(f.kind) ? "item"
    : f.kind === "p" ? "paragraph"
    : f.kind !== "raw" ? f.kind
    : /^\s*[`~]{3}/.test(f.text) ? "code"
    : /^\s*\|/.test(f.text) ? "table"
    : /^\s*\$\$/.test(f.text) ? "math"
    : /^ *([-*+]|\d+[.)]) /.test(f.text) ? "item"
    : "rule";

  /** The ids of what it comes after, the nearest first. */
  function* trail(f) {
    let above = null;
    for (let x = f; x; x = x.prev) {
      above ??= x.above;
      if (x.prev?.id) yield x.prev.id;
      if (x.prev) yield x.prev.local;
    }
    if (above) for (let i = above.length - 1; i >= 0; i--) yield above[i];
  }

  /** The one it comes after among these ids; "" at the start, null at the end. */
  function anchor(f, ids) {
    for (const id of trail(f)) if (ids.has(id)) return id;
    for (let x = f; x; x = x.prev) if (x.above) return "";
    return null;
  }

  /** What says that a new one comes at this place of the list. */
  const placeAt = (list, at) => ({
    prev: list[at - 1]?.flow || list[at - 1]?.unsaved || null,
    above: list.slice(0, Math.max(0, at)).map((b) => b.id),
  });

  /** Puts `x` in the list where `f` goes. */
  function put(list, f, x) {
    const after = anchor(f, new Set(list.map((b) => b.id)));
    list.splice(after === null ? list.length : after ? list.findIndex((b) => b.id === after) + 1 : 0, 0, x);
  }

  /** The other blocks that go when it is saved with this text. */
  const gone = (f, markdown) => [...f.also, ...(markdown === f.saved ? [] : f.split)].filter((x) => x.id);

  /** The blocks as they will be: those saved, and what waits. The one being
   *  written is `{ flow }`; `mine` is what was refused because the block
   *  changed meanwhile. */
  function shown() {
    let list = [...(state.blocks || [])];
    const hide = (blocks) => {
      const ids = new Set(blocks.map((x) => x.id));
      if (ids.size) list = list.filter((b) => !ids.has(b.id));
    };
    for (const f of waiting) {
      if (f.doc !== state.doc) continue;
      const markdown = source(f);
      const at = f.id ? list.findIndex((b) => b.id === f.id) : -1;
      if (f.conflict && at >= 0) {
        list[at] = { ...list[at], mine: f };
        continue;
      }
      const b = {
        ...(at >= 0 ? list[at] : { base: "", rev: 0 }),
        id: f.id || f.local, kind: blockKind(f), markdown, by: "user", unsaved: f,
      };
      if (at < 0) markdown && put(list, f, b);
      else if (markdown) list[at] = b;
      else list.splice(at, 1);
      hide(gone(f, markdown));
    }
    if (flow && flow.doc === state.doc) {
      const at = flow.id ? list.findIndex((b) => b.id === flow.id) : -1;
      const b = { id: flow.id || flow.local, flow };
      if (at >= 0) list[at] = b;
      else put(list, flow, b);
      hide([...flow.also, ...flow.split]);
    }
    return list;
  }

  // ---- Saving -------------------------------------------------------------------

  /** One thing at a time: an edit is about the blocks the one before left. */
  function inTurn(job) {
    const done = queue.then(job);
    queue = done.catch((e) => console.log(`Docs: ${e.message || e}`));
    return done;
  }

  function save(f, leaving) {
    clearTimeout(f.timer);
    const asked = { markdown: source(f), was: partsOf(f), leaving, turn: ++f.turn };
    return inTurn(() => write(f, asked));
  }

  /** Since it was read, only what was saved from here changed it. */
  function baseOf(doc, { id, base }) {
    while (doc.bases.has(`${id} ${base}`)) base = doc.bases.get(`${id} ${base}`);
    return base;
  }

  async function write(f, asked, again = false) {
    const { doc } = f;
    const { markdown, was, leaving } = asked;
    const here = () => doc === state.doc;
    const done = () => {
      f.failed = f.conflict = null;
      // Unless it was opened and left again since.
      if (leaving && f.turn === asked.turn) waiting = waiting.filter((x) => x !== f);
    };
    const edits = [];
    const base = f.id ? baseOf(doc, f) : "";
    if (f.id && markdown !== f.saved) {
      if (markdown) edits.push({ op: "replace", id: f.id, base, markdown });
      else if (leaving) edits.push({ op: "delete", id: f.id, base });
    } else if (!f.id && markdown) {
      const ids = here() && state.blocks ? new Set(state.blocks.map((b) => b.id)) : { has: (id) => !/^new-/.test(id) };
      const after = anchor(f, ids);
      edits.push(after ? { op: "insert", after, markdown }
        : { op: "insert", at: after === "" ? "start" : "end", markdown });
    }
    const isMine = edits.length > 0;
    const others = gone(f, markdown);
    for (const x of others) edits.push({ op: "delete", id: x.id, base: baseOf(doc, x) });
    if (!edits.length) {
      done();
      if (leaving && here()) renderDoc();
      return;
    }
    let result = {};
    try {
      if (doc.path) {
        result = await hubio.call("doc_save", { path: doc.path, edits, typing: f.typing });
      } else {
        doc.path = await createFile(`${markdown}\n`);
        if (here()) {
          state.current = doc.path;
          state.rev = 0;
          if (!READ_ONLY) keep(SETTINGS.last, doc.path);
        }
      }
    } catch (e) {
      const said = e.message || String(e);
      if (/is not in the document/.test(said) && here() && !again) {
        // Someone took away the block, or the one it comes after: the text
        // goes where it was.
        await reloadCurrent(true);
        const ids = new Set((state.blocks || []).map((b) => b.id));
        f.also = f.also.filter((x) => !x.id || ids.has(x.id));
        f.split = f.split.filter((x) => ids.has(x.id));
        if (f.id && !ids.has(f.id)) Object.assign(f, { id: null, base: "", saved: null, was: null });
        return write(f, asked, true);
      }
      f.failed = reason(e);
      f.conflict = /changed since/.test(said);
      message(here() ? f.failed : `Some of your text in “${docs.get(doc.path)?.title || "a doc"}” isn't saved: open it to see.`, true);
      if (here()) {
        if (f.conflict) await reloadCurrent(!leaving);
        else if (leaving) renderDoc();
      }
      return;
    }
    // As soon as the blocks say it, and before they are drawn: not twice, and
    // never missing in between.
    let settled = false;
    const settle = (blocks) => {
      settled = true;
      done();
      f.also = f.also.filter((x) => !others.includes(x));
      if (!isMine) return;
      f.split = [];
      f.saved = markdown || null;
      f.was = markdown ? was : null;
      if (!markdown) {
        Object.assign(f, { id: null, base: "" });
        return;
      }
      // What it became, as it was written: what another wrote since is not ours.
      let made = result.edits?.[0] || [];
      if (!made.length) made = edits[0].op === "replace" ? (blocks || []).filter((b) => b.id === f.id) : blocks || [];
      if (!made.length) return;
      if (edits[0].op === "replace" && made[0].id === f.id && made[0].base !== base) {
        doc.bases.delete(`${f.id} ${made[0].base}`);
        doc.bases.set(`${f.id} ${base}`, made[0].base);
      }
      const last = made[made.length - 1];
      f.id = last.id;
      f.base = last.base;
      f.split = made.slice(0, -1).map(({ id, base }) => ({ id, base }));
    };
    if (here()) await reloadCurrent(!leaving, settle);
    // Another one was opened meanwhile.
    if (!settled) settle(null);
  }

  // ---- Refused ---------------------------------------------------------------------

  function drop(f) {
    waiting = waiting.filter((x) => x !== f);
    renderDoc();
  }

  /** Puts it over what stands now, which the user sees next to it. */
  function insist(f) {
    for (const x of [f, ...f.also, ...f.split]) {
      const now = state.blocks?.find((b) => b.id === x.id);
      if (!now) continue;
      x.base = now.base;
      f.doc.bases.delete(`${x.id} ${x.base}`);
    }
    f.failed = f.conflict = null;
    save(f, true);
    renderDoc();
  }

  /** What was refused, why, and what can be done. */
  function refusal(f) {
    const box = document.createElement("div");
    box.className = "refused";
    box.addEventListener("click", (ev) => ev.stopPropagation());
    box.addEventListener("mousedown", (ev) => ev.stopPropagation());
    const why = document.createElement("p");
    why.className = "refused-why";
    why.textContent = f.conflict
      ? "This changed while you were writing in it. What you wrote is not saved:"
      : `Not saved. ${f.failed}`;
    box.appendChild(why);
    if (f.conflict) {
      const mine = document.createElement("div");
      const text = source(f);
      if (text) mine.innerHTML = markdown.render(text.replace(/^ +/, ""));
      else mine.textContent = "(You removed it.)";
      box.appendChild(mine);
    }
    const actions = document.createElement("div");
    actions.className = "refused-actions";
    const button = (text, action) => {
      const b = document.createElement("button");
      b.className = "hb-btn quiet";
      b.textContent = text;
      b.addEventListener("click", action);
      actions.appendChild(b);
    };
    if (f.conflict) {
      button("Use mine", () => insist(f));
      button("Keep what is there", () => drop(f));
    } else {
      button("Try again", () => save(f, true));
      button("Discard", () => drop(f));
    }
    box.appendChild(actions);
    return box;
  }

  // ---- The field ------------------------------------------------------------------

  function make(from) {
    return {
      doc: state.doc, id: null, base: "", saved: null, was: null, prev: null, above: null,
      kind: "p", mark: "", indent: "", text: "", also: [], split: [], typing: true,
      past: [], future: [], pastAt: 0, failed: null, conflict: null, timer: 0, turn: 0,
      local: `new-${++count}`, ...from,
    };
  }

  /** The field of `f`, with the caret there. */
  function start(f, caret = f.text.length) {
    flow = f;
    if (!f.el) build(f);
    f.field.value = f.text;
    dress(f);
    renderDoc();
    focus(f, caret);
    if (!f.id && f.text) later(f);
  }

  function focus(f, from, to = from) {
    f.field.focus();
    f.field.setSelectionRange(from, to);
    const box = f.el.getBoundingClientRect();
    const page = ui.preview.getBoundingClientRect();
    if (box.bottom > page.bottom - 24) ui.preview.scrollTop += box.bottom - page.bottom + 96;
    else if (box.top < page.top) ui.preview.scrollTop -= page.top - box.top + 24;
  }

  function build(f) {
    f.el = document.createElement("div");
    const row = document.createElement("div");
    row.className = "write-row";
    f.sign = document.createElement("span");
    const box = document.createElement("div");
    box.className = "write-box";
    // The same text under the field gives it its height.
    f.mirror = document.createElement("div");
    f.mirror.className = "write-mirror";
    f.field = document.createElement("textarea");
    f.field.className = "write-field";
    f.field.spellcheck = false;
    box.append(f.mirror, f.field);
    row.append(f.sign, box);
    f.el.appendChild(row);
    f.field.addEventListener("input", () => typed(f));
    f.field.addEventListener("keydown", (ev) => pressed(f, ev));
    f.field.addEventListener("blur", () => setTimeout(() => left(f), 0));
  }

  /** Looks like what it writes. */
  function dress(f) {
    f.el.className = `block write k-${blockKind(f)} w-${f.kind}`;
    f.el.style.marginLeft = f.indent ? `${Math.min(f.indent.length, 12) * 0.625}rem` : "";
    f.sign.className = "write-sign";
    f.sign.textContent = f.kind === "bullet" ? "•" : f.kind === "number" ? f.mark.trim() : "";
    f.sign.classList.toggle("checkbox", f.kind === "task");
    f.sign.classList.toggle("is-checked", f.kind === "task" && /x/i.test(f.mark));
    f.sign.classList.toggle("is-hidden", !isItem(f.kind));
    f.field.placeholder = HINTS[f.kind] || "";
    f.mirror.textContent = `${f.text || HINTS[f.kind] || ""}\u200b`;
  }

  // ---- Ctrl+Z ---------------------------------------------------------------------

  const asIs = (f) => ({ ...partsOf(f), caret: f.field.selectionStart });

  /** To call before `f` changes. Words come back one by one, and what a mark
   *  became too. */
  function remember(f, whole = false) {
    const last = f.past[f.past.length - 1];
    const now = Date.now();
    if (!whole && last && now - f.pastAt < 700) return;
    if (last && last.text === f.text && last.kind === f.kind && last.indent === f.indent && last.mark === f.mark) return;
    f.past.push({ ...partsOf(f), caret: f.caret ?? f.text.length });
    if (f.past.length > 200) f.past.shift();
    f.future = [];
    f.pastAt = now;
  }

  function turn(f, from, to) {
    if (!from.length) return;
    to.push(asIs(f));
    const { caret, ...then } = from.pop();
    menu.close();
    Object.assign(f, then);
    f.field.value = f.text;
    dress(f);
    f.field.setSelectionRange(caret, caret);
    f.caret = caret;
    f.pastAt = 0;
    later(f);
  }

  /** Became something else, the caret where it was in the text. */
  function become(f, change, caret = f.field.selectionStart) {
    caret = Math.max(0, caret);
    if (f.field) remember(f, true);
    Object.assign(f, change);
    f.field.value = f.text;
    dress(f);
    f.field.setSelectionRange(caret, caret);
    later(f);
  }

  /** Whether it is one block for sure: else, saved when left only. */
  function isSingle(f) {
    if (isFenced(f.kind) || f.kind === "quote") return true;
    return f.kind !== "raw" && f.text.split("\n").slice(1)
      .every((l) => l.trim() && !MARKS.exec(l)[2] && !/^\s*([`~]{3}|\$\$|\||<|[-=*_]{3,}\s*$)/.test(l));
  }

  function later(f) {
    clearTimeout(f.timer);
    if (f.conflict || menu.isOpen() || !isSingle(f) || (!f.id && !source(f))) return;
    // The first line names the file: some more time to end it.
    f.timer = setTimeout(() => flow === f && save(f, false), f.doc.path ? PAUSE_MS : 4 * PAUSE_MS);
  }

  function typed(f) {
    if (f !== flow) return;
    const before = f.text;
    // A word at a time.
    if (f.field.value !== before) remember(f, /\s$/.test(f.field.value) && !/\s$/.test(before));
    f.text = f.field.value;
    f.caret = f.field.selectionStart;
    // Said late: more letters can be there already, and the caret after them.
    const at = f.field.selectionStart;
    // Only a mark that has just been made.
    const made = (re) => !re.test(before) && re.exec(f.text);
    if (f.kind === "p" && !f.text.includes("\n")) {
      const m = made(/^(#{1,6} |[-*+] (?!\[)|\d{1,9}[.)] |> |\[[ xX]?\] )/);
      if (m) {
        const mark = m[1][0] === "[" ? (/x/i.test(m[1]) ? "- [x] " : "- [ ] ") : m[1];
        become(f, { kind: kindOf(mark), mark, text: f.text.slice(m[1].length) }, at - m[1].length);
        return;
      }
    }
    // "[] " in a list.
    const box = f.kind === "bullet" && made(/^\[[ xX]?\] /);
    if (box) {
      become(f, { kind: "task", mark: "- [ ] ", text: f.text.slice(box[0].length) }, at - box[0].length);
      return;
    }
    // Pasted: a title is one line, and a list goes on as the list it is.
    const lines = f.text.split("\n");
    if (lines.length > 1 && (/^h/.test(f.kind) || (isItem(f.kind) && lines.slice(1).some((l) => MARKS.exec(l)[2])))) {
      const rest = lines.slice(1).join("\n").replace(/^\n+/, "");
      f.field.value = lines[0];
      leave(f);
      start(make({ prev: f, text: rest }));
      return;
    }
    dress(f);
    menu.look(f);
    later(f);
  }

  /** Left: what it says is saved, or it goes if it says nothing. */
  function leave(f) {
    menu.close();
    if (flow === f) flow = null;
    f.text = f.field.value;
    if (!waiting.includes(f)) waiting.push(f);
    return save(f, true);
  }

  let mouseDown = false;
  function left(f) {
    // Until the click is over: the page under it must not change.
    if (mouseDown || flow !== f || document.activeElement === f.field || menu.isOpen()) return;
    // Another window came in front: it is still here.
    if (!document.hasFocus()) return void (isSingle(f) ? save(f, false) : (leave(f), renderDoc()));
    leave(f);
    renderDoc();
  }

  // ---- Keys ---------------------------------------------------------------------------

  function pressed(f, ev) {
    // Choosing among what an input method offers.
    if (ev.isComposing) return ev.stopPropagation();
    if (f.text !== f.field.value) typed(f);
    if (f !== flow) return;
    const key = ev.key;
    const ctrl = ev.ctrlKey || ev.metaKey;
    // Those of the page (docs.js).
    if (ctrl && ["n", "e", "f"].includes(key.toLowerCase())) return;
    ev.stopPropagation();
    if (menu.pressed(ev)) return;
    const { selectionStart: from, selectionEnd: to } = f.field;
    const stop = () => ev.preventDefault();
    if (key === "Escape" || (ctrl && key === "Enter")) {
      stop();
      leave(f);
      renderDoc();
      const id = f.id || f.local;
      [...ui.preview.querySelectorAll(".block")].find((x) => x.dataset.id === id)?.focus();
    } else if (ctrl && key.toLowerCase() === "s") {
      stop();
      if (!isSingle(f)) {
        leave(f);
        renderDoc();
      } else save(f, false).then(() => f.failed || message("Saved"));
    } else if (ctrl && !ev.altKey && ["z", "y"].includes(key.toLowerCase())) {
      stop();
      if (key.toLowerCase() === "y" || ev.shiftKey) turn(f, f.future, f.past);
      else turn(f, f.past, f.future);
    } else if (ctrl && !ev.altKey && !ev.shiftKey && key.toLowerCase() === "v") {
      pastePicture();
    } else if (ctrl && !ev.altKey && !isPlain(f.kind) && ["b", "i"].includes(key.toLowerCase())) {
      stop();
      wrap(f, key.toLowerCase() === "b" ? "**" : "*");
    } else if (key === "Enter" && !ev.shiftKey && !isPlain(f.kind)) {
      stop();
      goOn(f, from, to);
    } else if (key === "Backspace" && !from && !to && (!isPlain(f.kind) || (isFenced(f.kind) && !f.text))) {
      if (goBack(f)) stop();
    } else if (key === "Tab" && !ctrl) {
      stop();
      if (isItem(f.kind)) indent(f, ev.shiftKey ? -2 : 2);
      else if (isPlain(f.kind) && !ev.shiftKey) {
        f.field.setRangeText("  ", from, to, "end");
        typed(f);
      }
    } else if ((key === "Home" || key === "End") && !ctrl && !ev.shiftKey && !ev.altKey) {
      stop();
      const line = caretBox(f, key === "Home" ? from : to);
      const at = f.text ? offsetIn(f, key === "Home" ? -1 : 1e6, line.top + line.height / 2) : 0;
      f.field.setSelectionRange(at, at);
    } else if (from === to && !ctrl && !ev.shiftKey && !ev.altKey) {
      const up = key === "ArrowUp" || (key === "ArrowLeft" && !from);
      const down = key === "ArrowDown" || (key === "ArrowRight" && from === f.text.length);
      if (!up && !down) return;
      const by = up ? -1 : 1;
      if (key === "ArrowLeft" || key === "ArrowRight") return void (move(f, by) && stop());
      // Servo's own goes by whole paragraphs, not by the lines they are drawn in.
      const next = lineFrom(f, from, by);
      if (next.offset !== null) {
        stop();
        f.field.setSelectionRange(next.offset, next.offset);
      } else if (move(f, by, next.x)) stop();
    }
  }

  /** The place one line above or below, as they are drawn: its offset (null
   *  when that is out of this block), and where it is across. */
  function lineFrom(f, at, by) {
    // Up, down, down: the same column, even after a short line.
    const x = f.column?.at === at ? f.column.x : caretBox(f, at).left;
    const from = caretBox(f, at);
    const y = by < 0 ? from.top - from.height / 2 : from.bottom + from.height / 2;
    const box = f.mirror.getBoundingClientRect();
    if (y < box.top || y > box.bottom) return { offset: null, x };
    const offset = offsetIn(f, x, y);
    f.column = { at: offset, x };
    return { offset, x };
  }

  /** Where the caret is drawn. */
  function caretBox(f, at) {
    // Of what follows it: after the space that ends a line, it is on the next.
    const next = /\s/.test(f.text[at] || " ") ? "" : f.text[at];
    const caret = document.createElement("span");
    caret.textContent = next || "\u200b";
    f.mirror.textContent = "";
    f.mirror.append(f.text.slice(0, at), caret, `${f.text.slice(at + next.length)}\u200b`);
    const box = caret.getBoundingClientRect();
    dress(f);
    return box;
  }

  /** The offset in what is written under this point. */
  function offsetIn(f, x, y) {
    f.mirror.textContent = f.text;
    const { offset } = offsetAt(f.mirror, x, y);
    dress(f);
    const at = Math.min(offset, f.text.length);
    return at && caretBox(f, at).top > y ? at - 1 : at;
  }

  function wrap(f, mark) {
    const { selectionStart: from, selectionEnd: to } = f.field;
    const n = mark.length;
    const [before, inside, after] = [f.text.slice(0, from), f.text.slice(from, to), f.text.slice(to)];
    const off = before.endsWith(mark) && after.startsWith(mark) && (n === 2 || !before.endsWith("**"));
    become(f, { text: off ? before.slice(0, -n) + inside + after.slice(n) : before + mark + inside + mark + after });
    const shift = off ? -n : n;
    f.field.setSelectionRange(from + shift, to + shift);
  }

  function indent(f, by) {
    const list = shown();
    const above = list[list.findIndex((b) => b.flow === f) - 1];
    const most = above && above.kind === "item" ? /^ */.exec(above.markdown)[0].length + 2 : 0;
    const width = Math.max(0, Math.min(most, f.indent.length + by));
    if (width !== f.indent.length) become(f, { indent: " ".repeat(width) });
  }

  /** Enter: what follows the caret goes on below. */
  function goOn(f, from, to) {
    if (!from && to) {
      // Chosen from its start: that goes, and the rest stays this one.
      become(f, { text: f.field.value.slice(to) }, 0);
      to = 0;
    }
    const text = f.field.value;
    if (!text.trim()) {
      // A list ends with an empty line.
      if (f.indent) become(f, { indent: f.indent.slice(2) });
      else if (f.kind !== "p") become(f, { kind: "p", mark: "", text: "" }, 0);
      return;
    }
    if (f.kind === "quote" && from) {
      // The same quote, until an empty line at its end.
      if (to < text.length || !text.endsWith("\n")) {
        f.field.setRangeText("\n", from, to, "end");
        typed(f);
        return;
      }
      f.field.value = text.trimEnd();
      leave(f);
      start(make({ prev: f }));
      return;
    }
    const fence = f.kind === "p" && /^(`{3,}[\w+-]*|\$\$)$/.exec(text);
    if (fence) {
      const kind = text === "$$" ? "math" : "code";
      become(f, { kind, mark: `${text}\n`, end: `\n${/^(`+|\$\$)/.exec(text)[0]}`, text: "" }, 0);
      return;
    }
    if (f.kind === "p" && /^(-{3,}|\*{3,}|_{3,})$/.test(text)) {
      f.kind = "raw";
      leave(f);
      start(make({ prev: f }));
      return;
    }
    const next = { kind: "p", mark: "", indent: "" };
    if (isItem(f.kind)) {
      next.kind = f.kind;
      next.indent = f.indent;
      next.mark = f.kind === "task" ? "- [ ] "
        : f.mark.replace(/^\d+/, (n) => String(Number(n) + 1));
    }
    if (!from && !to) {
      // At the start: an empty line above.
      const list = shown();
      const place = placeAt(list, list.findIndex((b) => b.flow === f));
      const mine = { kind: f.kind, mark: f.mark, indent: f.indent };
      leave(f);
      start(make({ ...(isItem(f.kind) ? mine : {}), ...place }));
      return;
    }
    f.field.value = text.slice(0, from).trimEnd();
    leave(f);
    start(make({ ...next, prev: f, text: text.slice(to).trimStart() }), 0);
  }

  /** Backspace at the start: first a plain line, then the end of the one
   *  above. True if it did something. */
  function goBack(f) {
    if (f.indent) {
      become(f, { indent: f.indent.slice(2) });
      return true;
    }
    if (f.kind !== "p") {
      become(f, { kind: "p", mark: "" }, 0);
      return true;
    }
    const list = shown();
    const above = list[list.findIndex((b) => b.flow === f) - 1];
    if (!above || above.pending) return false;
    const to = flowOf(above, list);
    if (isPlain(to.kind)) {
      if (f.text.trim()) return false;
      leave(f);
      renderDoc();
      return true;
    }
    // One save for both: never twice there, nor in neither.
    const caret = to.text.length;
    to.text += f.text;
    clearTimeout(f.timer);
    to.also.push(f, ...f.also, ...f.split);
    start(to, caret);
    if (isSingle(to)) save(to, false);
    return true;
  }

  /** To the block above or below, as near as can be to `x` across. */
  function move(f, by, x = null) {
    const list = shown();
    let at = list.findIndex((b) => b.flow === f) + by;
    while (list[at] && (list[at].pending || list[at].kind === "table" || list[at].kind === "rule")) at += by;
    if (!list[at]) {
      if (by < 0 || !f.text.trim()) return false;
      leave(f);
      start(make({ prev: f }));
      return true;
    }
    const to = flowOf(list[at], list);
    leave(f);
    start(to, by < 0 ? to.text.length : 0);
    if (x === null || !to.text) return true;
    const line = caretBox(to, by < 0 ? to.text.length : 0);
    const caret = offsetIn(to, x, line.top + line.height / 2);
    to.column = { at: caret, x };
    to.field.setSelectionRange(caret, caret);
    return true;
  }

  // ---- Opening a block ----------------------------------------------------------------

  /** The one that writes this block: that which still waits, or a new one. */
  function flowOf(b, list) {
    if (b.unsaved) {
      waiting = waiting.filter((x) => x !== b.unsaved);
      return b.unsaved;
    }
    const was = parts(b);
    return make({ id: b.id, base: b.base, saved: b.markdown, was, ...was, ...placeAt(list, list.indexOf(b)) });
  }

  /** Writes in a block, the caret where the mouse is. */
  function open(id, ev) {
    const list = shown();
    const b = list.find((x) => x.id === id);
    if (!b || b.flow || b.pending) return;
    const el = [...ui.preview.querySelectorAll(".block")].find((x) => x.dataset.id === id);
    const at = ev && el && b.kind !== "table" ? offsetAt(el, ev.clientX, ev.clientY) : null;
    const before = flow;
    const f = flowOf(b, list);
    if (before) leave(before);
    start(f, at === null || f.kind === "raw" || f.kind === "math" ? f.text.length : sourceOffset(f.text, at.text, at.offset));
  }

  /** A new line at the end. */
  function openEnd() {
    if (flow && !flow.text.trim() && !flow.id) return focus(flow, 0);
    if (flow) leave(flow);
    const list = shown();
    start(make(placeAt(list, list.length)));
  }

  /** Where a point falls in what is read: Servo doesn't say, so each word gets
   *  a box of its own for a moment, then each letter of the nearest. */
  function offsetAt(el, x, y) {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const nodes = [];
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (!n.parentElement.closest("button, del, .before")) nodes.push(n);
    }
    let text = "";
    const pieces = [];
    for (const n of nodes) {
      const box = document.createDocumentFragment();
      for (const word of n.data.match(/\s+|\S+/g) || []) {
        const s = document.createElement("span");
        s.textContent = word;
        pieces.push({ s, at: text.length, length: word.length });
        text += word;
        box.appendChild(s);
      }
      n.replaceWith(box);
    }
    const best = nearest(pieces, x, y);
    if (!best) return { text, offset: text.length };
    const letters = [];
    let at = best.at;
    const word = best.s.textContent;
    best.s.textContent = "";
    for (const c of word) {
      const s = document.createElement("span");
      s.textContent = c;
      letters.push({ s, at, length: c.length });
      at += c.length;
      best.s.appendChild(s);
    }
    const letter = nearest(letters, x, y);
    const r = (letter || best).s.getBoundingClientRect();
    const past = x > r.left + r.width / 2;
    return { text, offset: letter ? letter.at + (past ? letter.length : 0) : best.at };
  }

  function nearest(pieces, x, y) {
    let best = null;
    let least = Infinity;
    for (const p of pieces) {
      const r = p.s.getBoundingClientRect();
      if (!r.width) continue;
      const dy = y < r.top ? r.top - y : y > r.bottom ? y - r.bottom : 0;
      const dx = x < r.left ? r.left - x : x > r.right ? x - r.right : 0;
      if (dy * 1000 + dx < least) {
        least = dy * 1000 + dx;
        best = p;
      }
    }
    return best;
  }

  /** The same place in the Markdown, which has marks that are not read. */
  function sourceOffset(markdown, read, offset) {
    if (offset >= read.trimEnd().length) return markdown.length;
    let j = 0;
    for (let i = 0; i < markdown.length; i++) {
      while (/\s/.test(read[j] || "") && !/\s/.test(markdown[i])) j++;
      if (j >= offset && markdown[i] === read[j]) return i;
      if (markdown[i] === read[j] || (/\s/.test(markdown[i]) && /\s/.test(read[j] || ""))) j++;
    }
    return markdown.length;
  }

  // While writing, a click elsewhere in the text goes there at once.
  document.addEventListener("mousedown", (ev) => {
    mouseDown = true;
    const el = flow && ev.button === 0 && ev.target.closest && ev.target.closest("#preview .block");
    if (!el || el === flow.el || el.classList.contains("block-table")) return;
    if (ev.target.closest("button, a, [data-line]")) return;
    ev.preventDefault();
    open(el.dataset.id, ev);
  });
  document.addEventListener("mouseup", () => {
    setTimeout(() => {
      mouseDown = false;
      if (flow) left(flow);
    }, 0);
  });
  window.addEventListener("focus", () => flow && document.activeElement !== flow.field && focus(flow, flow.text.length));

  // ---- "/" ------------------------------------------------------------------------------

  const CHOICES = [
    ["Text", "p", ""], ["Title", "h1", "# "], ["Heading", "h2", "## "], ["Small heading", "h3", "### "],
    ["Bulleted list", "bullet", "- "], ["Numbered list", "number", "1. "], ["To-do list", "task", "- [ ] "],
    ["Quote", "quote", "> "], ["Table", "table"], ["Picture", "picture"], ["Code", "code"], ["Formula", "math"], ["Divider line", "rule"],
  ];

  const menu = (() => {
    let el = null;
    let list = [];
    let at = 0;
    const isOpen = () => Boolean(el);
    const close = () => {
      el?.remove();
      el = null;
    };
    /** `[[` and the start of a name: the other docs. */
    function docsFor(f) {
      const asked = !isPlain(f.kind) && /\[\[([^\[\]\n]{0,60})$/.exec(f.text.slice(0, f.field.selectionStart));
      if (!asked) return null;
      const word = stripAccents(asked[1].trim());
      return newestFirst()
        .filter((d) => d.path !== state.current && stripAccents(d.title).includes(word))
        .slice(0, 8)
        .map((d) => [d.title, "doc", undefined, { name: d.name, from: asked.index }]);
    }
    function look(f) {
      const asked = f.kind === "p" && /^\/([\w -]*)$/.exec(f.text);
      const word = asked && asked[1].toLowerCase();
      list = asked ? CHOICES.filter(([name]) => name.toLowerCase().includes(word)) : docsFor(f) || [];
      close();
      if (!list.length) return;
      at = 0;
      el = document.createElement("div");
      el.className = "table-menu write-menu";
      list.forEach((choice, i) => {
        const b = document.createElement("button");
        b.className = "menu-item";
        b.textContent = choice[0];
        // What to type to get there without this menu.
        const typed = { task: "[]", code: "```", math: "$$", rule: "---" }[choice[1]] || (choice[2] || "").trim();
        if (typed) b.appendChild(Object.assign(document.createElement("span"), { className: "write-hint", textContent: typed }));
        b.addEventListener("mousedown", (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
          pick(f, choice);
        });
        b.addEventListener("mousemove", () => mark(i));
        el.appendChild(b);
      });
      document.body.appendChild(el);
      mark(0);
      const r = f.field.getBoundingClientRect();
      const m = el.getBoundingClientRect();
      el.style.left = `${r.left}px`;
      el.style.top = `${r.bottom + 6 + m.height > window.innerHeight ? r.top - m.height - 6 : r.bottom + 6}px`;
    }
    function mark(i) {
      at = i;
      [...el.children].forEach((b, k) => b.classList.toggle("is-on", k === i));
      const { offsetTop: top, offsetHeight: height } = el.children[i];
      if (top < el.scrollTop) el.scrollTop = top - 6;
      else if (top + height > el.scrollTop + el.clientHeight) el.scrollTop = top + height + 6 - el.clientHeight;
    }
    /** True when the key was for the menu. */
    function onKey(ev) {
      if (!el) return false;
      const by = { ArrowDown: 1, ArrowUp: -1 }[ev.key];
      if (by) mark((at + by + list.length) % list.length);
      else if (ev.key === "Enter" || ev.key === "Tab") pick(flow, list[at]);
      else if (ev.key === "Escape") close();
      else return false;
      ev.preventDefault();
      return true;
    }
    return { isOpen, close, look, pressed: onKey };
  })();

  /** Where the next block goes, even if the caret leaves meanwhile. */
  function nextPlace() {
    const doc = state.doc;
    if (!flow) {
      const list = shown();
      return { doc, ...placeAt(list, list.length) };
    }
    return flow.id || flow.text.trim() ? { doc, prev: flow } : { doc, prev: flow.prev, above: flow.above };
  }

  /** A block made at once, and the caret after it. */
  function insert(place, markdown) {
    if (place.doc !== state.doc) return message("Another doc is open: the picture is not in it.", true);
    const empty = flow && !flow.id && !flow.text.trim();
    if (flow && !empty) leave(flow);
    if (!empty) start(make(place));
    const f = flow;
    Object.assign(f, { kind: "raw", mark: "", indent: "", text: markdown });
    f.field.value = f.text;
    leave(f);
    start(make({ prev: f }));
  }

  /** `~/Documents/Docs/Pictures/a b.png`, as a doc beside it says it. */
  const pictureIn = (path, alt) =>
    `![${alt.replace(/[\[\]\n]/g, " ").trim()}](<${path.replace(/^~\/Documents\/Docs\//, "")}>)`;

  function choosePicture() {
    const place = nextPlace();
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg,image/gif,image/webp,.png,.jpg,.jpeg,.gif,.webp,.bmp,.svg";
    input.multiple = true;
    input.style.display = "none";
    document.body.appendChild(input);
    input.addEventListener("change", async () => {
      input.remove();
      for (const file of input.files) {
        if (place.doc !== state.doc) return;
        try {
          const path = await hubio.addPicture(file);
          insert(place, pictureIn(path, file.name.replace(/\.[^.]+$/, "")));
          if (flow) place.prev = flow.prev;
        } catch (e) {
          message(`Couldn't add ${file.name}: ${e.message}`, true);
        }
      }
    });
    input.click();
  }

  /** Ctrl+V: a picture, if that is what was copied. Text goes in by itself. */
  async function pastePicture() {
    const place = nextPlace();
    const at = new Date();
    const two = (n) => String(n).padStart(2, "0");
    const name = `Picture ${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} at ${two(at.getHours())}.${two(at.getMinutes())}.${two(at.getSeconds())}.png`;
    try {
      const path = await hubio.pastePicture(name);
      if (path) insert(place, pictureIn(path, ""));
    } catch (e) {
      message(`Couldn't paste the picture: ${e.message}`, true);
    }
  }

  function pick(f, [name, kind, mark, doc]) {
    menu.close();
    if (kind === "doc") {
      const link = `[${name.replace(/[\[\]]/g, "")}](${/[\s()<>]/.test(doc.name) ? `<${doc.name}>` : doc.name})`;
      const rest = f.text.slice(f.field.selectionStart).replace(/^\]\]/, "");
      return become(f, { text: f.text.slice(0, doc.from) + link + rest }, doc.from + link.length);
    }
    if (mark !== undefined) return become(f, { kind, mark, text: "" }, 0);
    if (kind === "picture") {
      become(f, { kind: "p", mark: "", text: "" }, 0);
      return choosePicture();
    }
    if (kind === "code") return become(f, { kind, mark: "```\n", end: "\n```", text: "" }, 0);
    if (kind === "math") return become(f, { kind, mark: "$$\n", end: "\n$$", text: "" }, 0);
    Object.assign(f, { kind: "raw", text: kind === "rule" ? "---" : EMPTY_TABLE });
    f.field.value = f.text;
    const saved = leave(f);
    if (kind === "rule") return start(make({ prev: f }));
    renderDoc();
    saved.then(() => {
      if (f.failed || !f.id || f.doc !== state.doc) return;
      state.tableCell = { id: f.id, r: 0, c: 0, text: null };
      renderDoc();
    });
  }

  /** Another text for a block that is not being written (a cell, a box). */
  function replace(b, markdown) {
    const list = shown();
    let f = b.unsaved;
    // What was refused is in this text.
    if (f?.failed) f.failed = null;
    else if (!f || f.id) f = make({ id: b.id, base: b.base, saved: b.markdown, ...placeAt(list, list.findIndex((x) => x.id === b.id)) });
    Object.assign(f, { kind: "raw", mark: "", indent: "", text: markdown, typing: false });
    if (!waiting.includes(f)) waiting.push(f);
    save(f, true);
    renderDoc();
  }

  // ---- For docs.js -------------------------------------------------------------------------

  /** Leaves what is being written, and waits until all is saved. False if
   *  something could not be. */
  async function finish() {
    if (flow) {
      leave(flow);
      renderDoc();
    }
    await queue;
    return !waiting.some((f) => f.doc === state.doc);
  }

  /** Draws again around the field, which keeps its caret. */
  function around(draw) {
    const f = flow;
    const had = f && document.activeElement === f.field;
    const [from, to] = f ? [f.field.selectionStart, f.field.selectionEnd] : [];
    const blocks = () => [...ui.preview.querySelectorAll(".block")];
    const chosen = blocks().indexOf(document.activeElement);
    const top = ui.preview.scrollTop;
    draw();
    ui.preview.scrollTop = top;
    if (had && f === flow) {
      f.field.focus();
      f.field.setSelectionRange(from, to);
    } else if (chosen >= 0) blocks()[chosen]?.focus();
  }

  /** The first line of a new document. */
  function begin() {
    start(make({ kind: "h1", mark: "# ", above: [] }));
  }

  return {
    shown, open, openEnd, replace, refusal, begin, finish, around, inTurn,
    isWriting: () => Boolean(flow),
    /** What a document is known by here; the same while text of it waits. */
    docOf: (path) => (path && waiting.find((f) => f.doc.path === path)?.doc) || { path, bases: new Map() },
    /** Whether it has text that is saved nowhere else. */
    holds: (doc) => waiting.some((f) => f.doc === doc) || (flow?.doc === doc && source(flow) !== (flow.saved || "")),
    forget: (doc) => {
      if (flow?.doc === doc) flow = null;
      waiting = waiting.filter((f) => f.doc !== doc);
    },
  };
})();
