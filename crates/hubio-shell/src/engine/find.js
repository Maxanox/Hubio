// Find in the page: run in the page by the shell (engine/servo.rs), which
// gives it what to look for and draws the bar itself. It changes nothing in
// the page for good: the marks are drawn over it, in a closed shadow tree.
// Servo gives the box of a whole text for a part of it, so the words are
// measured by putting them in elements of their own for an instant.
(words, go) => {
  const KEY = '__hubioFindState';
  const MOST = 1000;
  const fold = (c) => {
    const code = c.charCodeAt(0);
    if (code < 128) return c.toLowerCase();
    return (c.normalize('NFD')[0] || c).toLowerCase()[0] || c;
  };
  const answer = (s) => JSON.stringify({ count: s ? s.found.length : 0, at: s ? s.at : -1 });

  let state = window[KEY];
  const close = () => {
    if (!state) return;
    state.host.remove();
    for (const [on, type, f] of state.heard) on.removeEventListener(type, f, true);
    delete window[KEY];
    state = undefined;
  };
  if (go === 'close') {
    close();
    return answer();
  }

  /** The text of the page, block by block, and where each letter comes from. */
  const read = () => {
    const inline = new Set(
      'A ABBR B BDI BDO CITE CODE DATA DEL DFN EM FONT I INS KBD LABEL MARK Q RUBY S SAMP SMALL SPAN STRONG SUB SUP TIME U VAR WBR'.split(' ')
    );
    const skipped = new Set(
      'SCRIPT STYLE NOSCRIPT TEMPLATE TEXTAREA SELECT OPTION IFRAME OBJECT CANVAS VIDEO AUDIO SVG HEAD'.split(' ')
    );
    const letters = [];
    const nodes = [];
    const offsets = [];
    let space = true;
    let block = null;
    const cut = () => {
      if (letters.length && letters[letters.length - 1] !== '\n') {
        letters.push('\n');
        nodes.push(null);
        offsets.push(0);
      }
      space = true;
    };
    const walk = document.createTreeWalker(document.body || document.documentElement, 5, {
      acceptNode: (n) => (n.nodeType === 1 && skipped.has(n.tagName.toUpperCase()) ? 2 : 1)
    });
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (n.nodeType === 1) {
        if (n.tagName === 'BR') cut();
        continue;
      }
      let box = n.parentNode;
      while (box && inline.has(box.tagName)) box = box.parentNode;
      if (box !== block) cut();
      block = box;
      const text = n.data;
      for (let i = 0; i < text.length; i++) {
        const blank = /\s/.test(text[i]);
        if (blank && space) continue;
        space = blank;
        letters.push(blank ? ' ' : fold(text[i]));
        nodes.push(n);
        offsets.push(i);
      }
      if (letters.length > 3000000) break;
    }
    return { text: letters.join(''), nodes, offsets };
  };

  /** The matches: for each, its pieces of text nodes. */
  const search = () => {
    const wanted = Array.from(words.replace(/\s+/g, ' ').split(''), fold).join('');
    const found = [];
    if (!wanted.trim()) return found;
    const { text, nodes, offsets } = read();
    for (let i = text.indexOf(wanted); i >= 0 && found.length < MOST; i = text.indexOf(wanted, i + wanted.length)) {
      const pieces = [];
      for (let k = i; k < i + wanted.length; k++) {
        const last = pieces[pieces.length - 1];
        if (last && last.node === nodes[k]) last.to = offsets[k] + 1;
        else pieces.push({ node: nodes[k], from: offsets[k], to: offsets[k] + 1 });
      }
      found.push({ pieces, boxes: [] });
    }
    return found;
  };

  /** The part of the page that scrolls by itself around a text, if any. */
  const scroller = (node) => {
    for (let e = node.parentElement; e && e !== document.body && e !== document.documentElement; e = e.parentElement)
      if (e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY !== 'visible') return e;
    return null;
  };

  /** Where each match is, from the top of the document, and whether what
   *  scrolls around it hides it. */
  const measure = (found) => {
    const cuts = new Map();
    for (const match of found) {
      match.boxes = [];
      match.away = false;
      for (const piece of match.pieces) {
        if (!piece.node.isConnected) continue;
        if (!cuts.has(piece.node)) cuts.set(piece.node, []);
        cuts.get(piece.node).push({ match, from: piece.from, to: piece.to });
      }
    }
    const undo = [];
    const put = [];
    try {
      for (const [node, list] of cuts) {
        const whole = node.data;
        const added = [];
        undo.push(() => {
          for (const n of added) n.remove();
          node.data = whole;
        });
        const parent = node.parentNode;
        const after = node.nextSibling;
        const add = (n) => {
          parent.insertBefore(n, after);
          added.push(n);
        };
        list.forEach(({ match, from, to }, n) => {
          const box = document.createElement('hubio-find');
          box.style.cssText = 'all:unset;display:inline';
          box.textContent = whole.slice(from, to);
          add(box);
          put.push({ match, box });
          const rest = whole.slice(to, list[n + 1]?.from ?? whole.length);
          if (rest) add(document.createTextNode(rest));
        });
        node.data = whole.slice(0, list[0].from);
      }
      for (const { match, box } of put) {
        const around = scroller(box)?.getBoundingClientRect();
        for (const r of box.getClientRects()) {
          if (!r.width || !r.height) continue;
          match.boxes.push({ x: r.left + window.scrollX, y: r.top + window.scrollY, width: r.width, height: r.height });
          if (around && (r.bottom > around.bottom + 1 || r.top < around.top - 1)) match.away = true;
        }
      }
    } finally {
      for (const f of undo) f();
    }
  };

  const draw = () => {
    if (!state) return;
    const marks = document.createDocumentFragment();
    state.found.forEach((match, n) => {
      if (match.away) return;
      for (const r of match.boxes) {
        const m = document.createElement('div');
        m.style.cssText =
          `position:absolute;left:${r.x - 1}px;top:${r.y - 1}px;width:${r.width + 2}px;height:${r.height + 2}px;border-radius:3px;` +
          (n === state.at
            ? 'background:rgba(255,138,0,.42);box-shadow:0 0 0 2px rgb(255,138,0)'
            : 'background:rgba(255,214,0,.36)');
        marks.append(m);
      }
    });
    state.marks.replaceChildren(marks);
  };

  /** The one looked at, on screen, away from the bar. */
  const show = () => {
    const match = state.found[state.at];
    if (!match?.boxes.length) return;
    const away = () => {
      const top = match.boxes[0].y - window.scrollY;
      return top < 72 || top + match.boxes[0].height > window.innerHeight - 40;
    };
    if (match.away) {
      match.pieces[0].node.parentElement?.scrollIntoView({ block: 'center' });
      measure(state.found);
    }
    if (match.boxes.length && away()) window.scrollTo(window.scrollX, match.boxes[0].y - window.innerHeight / 2);
  };

  const alive = state && state.words === words && state.found.every((m) => m.pieces.every((p) => p.node.isConnected));
  if (!alive || !go) {
    const before = state && state.found[state.at];
    const top = before && before.boxes.length ? before.boxes[0].y - 1 : window.scrollY;
    if (!state) {
      const host = document.createElement('div');
      host.style.cssText =
        'all:initial;position:absolute;left:0;top:0;width:0;height:0;pointer-events:none;z-index:2147483647';
      const marks = document.createElement('div');
      host.attachShadow({ mode: 'closed' }).append(marks);
      document.documentElement.append(host);
      // The marks follow the page; what scrolls in it or changes its size
      // moves the words.
      let waiting;
      const later = (e) => {
        if (e.type === 'scroll' && (e.target === document || e.target === window)) return;
        clearTimeout(waiting);
        waiting = setTimeout(() => {
          if (!state) return;
          measure(state.found);
          draw();
        }, 60);
      };
      state = { host, marks, heard: [[window, 'scroll', later], [window, 'resize', later]] };
      for (const [on, type, f] of state.heard) on.addEventListener(type, f, true);
      Object.defineProperty(window, KEY, { value: state, configurable: true, enumerable: false });
    }
    state.words = words;
    const found = search();
    measure(found);
    // What is hidden is not found.
    state.found = found.filter((m) => m.boxes.length);
    // From where one is in the page, not from its top.
    const next = state.found.findIndex((m) => m.boxes[0].y >= top);
    state.at = state.found.length ? Math.max(next, 0) : -1;
  } else if (state.found.length) {
    state.at = (state.at + (go === 'prev' ? -1 : 1) + state.found.length) % state.found.length;
  }
  show();
  draw();
  return answer(state);
}
