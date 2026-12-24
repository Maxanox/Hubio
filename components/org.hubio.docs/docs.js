// Docs (l'ancienne app Docs) : la logique de l'app. Tout accès aux
// documents passe par hubio.call (hubio.js), donc par le cœur, qui vérifie
// les droits de l'app.
//
// Un document est gardé en blocs par le cœur (décision 50) : chaque bloc a
// un identifiant stable et sait qui l'a changé en dernier. L'app le montre
// bloc par bloc (doc_blocks) : un clic y met le curseur (write.js), et
// l'enregistrement ne touche que lui (doc_save, gardé par son empreinte :
// un bloc qu'un agent a changé entre-temps n'est pas écrasé). Ce qu'un agent
// a écrit depuis la dernière visite est surligné ; une section qu'il est en
// train d'écrire (bloc « en attente ») s'anime. « Source » édite tout le
// Markdown d'un coup, comme avant (fs_save).
"use strict";

const FOLDER = "~/Documents/Docs";
const REFRESH_MS = 3000;

// Ouverte seule (galerie des apps) : tous les docs de ~/Documents/Docs,
// rangées par hub. Il n'y a pas de docs de hub : un hub étiquette des docs
// de ce dossier (un doc peut être dans plusieurs hubs).
// Ouverte comme vue d'un hub (?hub=…, table [hub] du hubio.toml) : les seules
// docs qui portent l'étiquette du hub, que le cœur limite de toute façon ;
// un doc créé ici reçoit l'étiquette. ?open=<chemin> : ce doc seule, sans la liste
// (l'onglet du hub porte le nom du doc).
const address = new URLSearchParams(location.search);
const HUB = address.get("hub");
const READ_ONLY = HUB ? address.get("open") : null;
/** Opened alone on one of its files (the Files page, a search). */
const ASKED = HUB ? null : address.get("item");

const $ = (id) => document.getElementById(id);
const ui = {
  list: $("list"), filter: $("filter"), foot: $("foot"), empty: $("empty"), doc: $("doc"),
  path: $("path"), done: $("done"), state: $("state"), preview: $("preview"),
  editor: $("editor"), toggle: $("toggle"), save: $("save"),
  trash: $("trash"), remove: $("remove"), message: $("message"),
  history: $("history"), export: $("export"), outline: $("outline"),
};

/** The list, folded while a doc is open (hubio://theme/pane.js). */
const pane = hubioPane({
  app: $("app"), toggles: [$("paneToggle")], more: $("more"), menu: $("moreMenu"), onchange: () => reportBox(),
});
let paneOpen = false;

/** Les docs connus : chemin (~/…) → { path, name, size, content, title, excerpt }. */
const docs = new Map();
/** Docs apparues pendant que l'app était ouverte (écrites par un agent…). */
const newOnes = new Set();
const state = {
  current: null, // chemin du doc ouvert, ou null pour un doc pas encore enregistrée
  isOpen: false,
  edition: false,
  draft: "", // texte de l'éditeur
  changed: false,
  firstLoad: true,
  missingFolder: false,
  hub: null, // { id, name, members } quand l'app est une vue de hub
  hubs: [], // ouverte seule : [{ id, name, members }], les plus récents d'abord
  blocks: null, // les blocs du document ouvert (doc_blocks), ou null
  rev: 0, // sa version dans la base des documents
  seen: 0, // la version vue par l'utilisateur (ce qui est plus récent est surligné)
  retires: [], // les blocs partis depuis cette version : [{ after, markdown }]
  change: -1, // le changement montré par ‹ › (rang dans la liste)
  doc: writing.docOf(null), // the document that is open, for what is saved after it closed
  waitingSince: 0, // depuis quand une section « en attente » est là
  tableCell: null, // la case de tableau éditée : { id, r, c, texte } (r = 0 : l'en-tête)
  history: null, // l'historique ouvert : { versions, choisie, texte }
};

/** Pendant qu'on redessine : un champ retiré du document ne s'enregistre pas. */
let redrawing = false;

/** Réglages gardés par le cœur (hubio.storage) : le dernier doc ouvert
 *  (par hub, ou « all » ouverte seule) et les sections repliées. */
const SETTINGS = {
  last: `last-doc/${HUB || "all"}`,
  collapsed: "collapsed-groups",
  seen: (path) => `seen-rev/${path}`,
};
/** Sections repliées : id du hub, ou « none » pour « Not in a hub ». */
let collapsedGroups = new Set();
const keep = (key, value) => hubio.storage.set(key, value).catch(() => {});

/** Ouverte seule : les hubs dont un doc porte l'étiquette. */
const hubsOf = (path) => state.hubs.filter((h) => h.members.some((m) => m.target === path));

// ---- Petits outils -------------------------------------------------------------

let messageTimer = 0;
/** `action`: { label, run }, a button beside the words. */
function message(text, error = false, action = null) {
  ui.message.textContent = text;
  if (action) {
    const button = document.createElement("button");
    button.className = "hb-btn quiet";
    button.textContent = action.label;
    button.addEventListener("click", action.run);
    ui.message.append(button);
  }
  ui.message.className = error ? "error" : "";
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => ui.message.classList.add("is-hidden"), error || action ? 6000 : 2500);
}

const stripAccents = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
const docPath = (name) => `${FOLDER}/${name}`;
const nameOf = (path) => path.slice(path.lastIndexOf("/") + 1);
const isDoc = (e) => e.kind === "fichier" && /\.(md|markdown|txt)$/i.test(e.name);

/** Des chemins libres, tirés du titre : « Groceries.md », « Groceries (2).md »… */
function* freePaths(title) {
  const base =
    title.replace(/[\/\\:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim().slice(0, 60) ||
    "Untitled";
  for (let n = 1; n < 50; n++) {
    const path = docPath(n === 1 ? `${base}.md` : `${base} (${n}).md`);
    if (!docs.has(path)) yield path;
  }
}

// ---- Lecture du dossier ----------------------------------------------------------

function docOf(path, size, content, modified = Date.now()) {
  return {
    path,
    modified,
    name: nameOf(path),
    size,
    content,
    title: markdown.title(content) || nameOf(path).replace(/\.[^.]+$/, ""),
    excerpt: markdown.excerpt(content),
  };
}

async function readDoc(path, size, modified) {
  const known = docs.get(path);
  const { content } = await hubio.readText(path);
  const doc = docOf(path, size, content, modified);
  // Saved here while it was read: what is here is newer.
  if (docs.get(path) === known) docs.set(path, doc);
  return doc;
}

/** Les docs à montrer : { path, size }. Seule, celles du dossier ; dans
 *  un hub, celles du hub (un doc disparue du disque est sautée). */
async function visibleEntries() {
  if (HUB) {
    state.hub = await hubio.hub();
    const outputs = [];
    for (const m of state.hub.members) {
      if (m.kind !== "doc") continue;
      if (READ_ONLY && m.target !== READ_ONLY) continue;
      // Un doc que l'app ne peut pas lire (hors de ses droits) est sautée,
      // sans casser la liste.
      try {
        const st = await hubio.call("fs_stat", { path: m.target });
        if (st.exists && st.kind === "fichier") outputs.push({ path: m.target, size: st.size, modified: st.modified_ms });
      } catch (e) {
        console.log(`Docs: ${m.target} unreadable (${e.message})`);
      }
    }
    return outputs;
  }
  // Le hub de chaque doc ; sans lui, la liste reste à plat.
  try {
    state.hubs = (await hubio.hubs()) || [];
  } catch (e) {
    console.log(`Docs: hubs unknown (${e.message})`);
    state.hubs = [];
  }
  try {
    const entries = (await hubio.call("fs_list", { dir: FOLDER })).entries.filter(isDoc);
    state.missingFolder = false;
    return entries.map((e) => ({ path: docPath(e.name), size: e.size, modified: e.modified_ms }));
  } catch (e) {
    // Le dossier n'existe pas encore : il sera créé au premier enregistrement.
    if (/No such file|introuvable|not found|os error 2/i.test(e.message)) {
      state.missingFolder = true;
      return [];
    }
    throw e;
  }
}

/** Relit les docs ; ne relit que ceux dont la taille ou l'heure a changé. */
async function refresh() {
  const before = JSON.stringify(state.hubs);
  const entries = await visibleEntries();
  let change = JSON.stringify(state.hubs) !== before;
  const seen = new Set();
  for (const e of entries) {
    seen.add(e.path);
    const known = docs.get(e.path);
    if (known && known.size === e.size && known.modified === e.modified) continue;
    const { content } = await readDoc(e.path, e.size, e.modified);
    change = true;
    // Written here: only its time is new.
    if (known && (known.content === content || docs.get(e.path).content !== content)) continue;
    if (!known && !state.firstLoad && !READ_ONLY) {
      newOnes.add(e.path);
      message(`New doc: ${docs.get(e.path).title}`);
    }
    if (known && e.path === state.current) docChangedElsewhere();
  }
  for (const path of [...docs.keys()]) {
    if (!seen.has(path)) {
      docs.delete(path);
      change = true;
      if (path === state.current && !state.changed && !writing.holds(state.doc)) close();
    }
  }
  const first = state.firstLoad;
  state.firstLoad = false;
  if (first && ASKED && docs.has(ASKED)) await open(ASKED);
  else if (first && READ_ONLY && docs.has(READ_ONLY)) await open(READ_ONLY);
  else if (first && READ_ONLY) {
    ui.empty.querySelector("h2").textContent = "This doc is gone";
    renderDoc();
  } else if (first && !state.isOpen) {
    // On reprend là où on en était.
    // The very first time: the doc that says what Docs does.
    const last = await hubio.storage.get(SETTINGS.last, HUB ? null : `${FOLDER}/Welcome to Docs.md`);
    if (last && docs.has(last)) await open(last);
  }
  if (change || first) renderList();
}

/** Le doc ouvert a été modifiée par un autre programme (un agent…). */
async function docChangedElsewhere() {
  if (state.changed) {
    message("This doc changed elsewhere; saving will replace it.", true);
    return;
  }
  state.draft = docs.get(state.current).content;
  await loadBlocks();
  // Ce qui s'écrit reste tel quel : son enregistrement dira s'il a changé
  // entre-temps.
  if (state.tableCell) return;
  if (state.history) {
    // Une version de plus : la liste se met à jour, la lecture reste.
    loadHistory(true);
    return;
  }
  renderDoc();
}

// ---- Blocs ------------------------------------------------------------------------

/** Les blocs du document ouvert, avec qui a changé chacun. */
async function loadBlocks(seen = state.seen) {
  const path = state.current;
  if (!path) {
    state.blocks = null;
    return;
  }
  try {
    // Depuis la version vue : le cœur joint le texte d'avant de ce qu'un
    // agent a changé, et ce qu'il a retiré.
    // Pendant l'ouverture (version vue pas encore lue), ouvrir() charge.
    if (seen === Infinity) return;
    const args = { path, since: Math.max(0, Number(seen) || 0) };
    const r = await hubio.call("doc_blocks", args);
    if (path !== state.current) return;
    state.blocks = r.blocks;
    state.rev = r.rev;
    state.retires = r.removed || [];
    if (state.seen !== Infinity && state.seen > state.rev) state.seen = 0;
    const pending = r.blocks.some((b) => b.pending);
    if (!pending) state.waitingSince = 0;
    else if (!state.waitingSince) state.waitingSince = Date.now();
  } catch (e) {
    // Un document trop gros, ou illisible par blocs : l'aperçu entier.
    console.log(`Docs: blocks of ${path} unavailable (${e.message})`);
    state.blocks = null;
  }
}

const byAgent = (b) => b.by === "agent" && b.rev > state.seen && !b.pending;

/** La version vue, rapportée au document : une version plus haute que la
 *  sienne (document recréé au même chemin) repart de zéro. */
const seenOf = (seen) => {
  const n = Number(seen) || 0;
  return n > state.rev ? 0 : n;
};

// ---- Ce qu'un agent a changé -------------------------------------------------------
//
// Depuis la dernière visite : un trait dans la marge à gauche de chaque
// passage changé (les blocs qui se suivent font un seul trait), les mots
// ajoutés surlignés et les mots retirés barrés dans un bloc retouché, les
// blocs retirés en fantôme à leur place. Chaque changement se défait d'un
// clic (« Undo ») ; « Keep all » les garde tous.

/** Il y a quelques minutes, en anglais court. */
function timeAgo(ms) {
  if (!ms) return "";
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  const d = Math.floor(s / 86400);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

// Mots, espaces et ponctuation à part : « booked. » → « booked » « . ».
const words = (t) => t.match(/\s+|[\p{L}\p{N}_'’-]+|[^\s\p{L}\p{N}]/gu) || [];

/** Les mots communs aux deux textes (plus longue sous-suite commune), ou
 *  null si c'est trop gros pour comparer mot à mot. */
function diffWords(before, after) {
  const a = words(before);
  const b = words(after);
  if (a.length * b.length > 250000) return null;
  const t = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      t[i][j] = a[i] === b[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
    }
  }
  // Les opérations, rapportées au nouveau texte : ajouts [de, à[, retraits
  // (le texte parti) à une position.
  const ops = [];
  let pos = 0;
  let shared = 0;
  let i = 0;
  let j = 0;
  const remove = (txt) => {
    const lastOp = ops[ops.length - 1];
    if (lastOp && lastOp.type === "del" && lastOp.at === pos) lastOp.text += txt;
    else ops.push({ type: "del", at: pos, text: txt });
  };
  const add = (txt) => {
    const lastOp = ops[ops.length - 1];
    if (lastOp && lastOp.type === "ins" && lastOp.to === pos) lastOp.to += txt.length;
    else ops.push({ type: "ins", from: pos, to: pos + txt.length });
    pos += txt.length;
  };
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      if (a[i].trim()) shared++;
      pos += b[j].length;
      i++;
      j++;
    } else if (i < a.length && (j >= b.length || t[i + 1][j] >= t[i][j + 1])) {
      // Le retiré avant l'ajouté, comme on le lit : « 3 » barré puis « 4 ».
      remove(a[i++]);
    } else {
      add(b[j++]);
    }
  }
  const fullCount = (l) => l.filter((m) => m.trim()).length;
  const similarity = shared / Math.max(1, fullCount(a), fullCount(b));
  // Des espaces seuls ne valent pas une marque.
  return { ops: ops.filter((o) => (o.type === "del" ? o.text.trim() : b.join("").slice(o.from, o.to).trim())), similarity };
}

/** Pose les marques d'un diff sur le rendu (nœuds texte de `root`). */
function putMarks(root, ops) {
  const nodes = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let start = 0;
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    nodes.push({ n, start });
    start += n.data.length;
  }
  // De la fin vers le début : les positions d'avant restent justes.
  // À la même place, l'ajout d'abord : le retrait coupe le nœud ensuite.
  const tries = [...ops].sort(
    (x, y) => (y.at ?? y.from) - (x.at ?? x.from) || (x.type === "ins" ? -1 : 1),
  );
  for (const op of tries) {
    if (op.type === "ins") {
      for (let k = nodes.length - 1; k >= 0; k--) {
        const { n, start: d } = nodes[k];
        const end = d + n.data.length;
        if (end <= op.from || d >= op.to) continue;
        const from = Math.max(op.from, d) - d;
        const a = Math.min(op.to, end) - d;
        const chunk = n.splitText(from);
        chunk.splitText(a - from);
        const ins = document.createElement("ins");
        chunk.parentNode.insertBefore(ins, chunk);
        ins.appendChild(chunk);
      }
    } else {
      const k = nodes.findIndex(({ n, start: d }) => op.at >= d && op.at <= d + n.data.length);
      if (k < 0) continue;
      const { n, start: d } = nodes[k];
      const del = document.createElement("del");
      del.textContent = op.text;
      const after = n.splitText(op.at - d);
      after.parentNode.insertBefore(del, after);
    }
  }
}

const stripMath = (t) => !/\$|\\\(|\\\[/.test(t);

/** Le texte d'avant, rendu inerte (ses cases ne se cochent pas). */
function renderBefore(md) {
  const div = document.createElement("div");
  div.className = "before";
  div.innerHTML = markdown.render(md.replace(/^ +/, ""));
  for (const el of div.querySelectorAll("[data-line]")) el.removeAttribute("data-line");
  for (const el of div.querySelectorAll("input")) el.disabled = true;
  return div;
}

/** Ce qui défait le changement d'un bloc, ou null si on ne sait pas ce
 *  qu'il y avait avant (version vue purgée : on ne devine pas). */
function undoOperation(b) {
  if (b.change === "edited") return { op: "replace", id: b.id, base: b.base, markdown: b.before };
  if (b.change === "added") return { op: "delete", id: b.id, base: b.base };
  return null;
}

/** Un bloc qu'un agent a écrit ou retouché depuis la dernière visite. */
function markChange(div, b, body) {
  div.classList.add("change");
  let text = body;
  if (b.change === "edited") {
    const before = renderBefore(b.before);
    const after = document.createElement("div");
    after.innerHTML = body;
    const d = stripMath(b.before + b.markdown) ? diffWords(before.textContent, after.textContent) : null;
    if (d && d.similarity >= 0.35) {
      putMarks(after, d.ops);
      text = after.innerHTML;
    } else {
      // Trop différent pour comparer mot à mot : l'ancien texte en fantôme.
      div.appendChild(before);
    }
  }
  div.dataset.change = b.change || "changed";
  div.insertAdjacentHTML("beforeend", text);
  const op = undoOperation(b);
  if (op) {
    const what = b.change === "edited" ? "Edited by an agent" : "Added by an agent";
    div.appendChild(changeTools(what, b.at, () => [op]));
  }
}

/** Un bloc retiré depuis la dernière visite, à sa place. */
function removedElement(r) {
  const div = document.createElement("div");
  const item = /^\s*([-*+]|\d+[.)])\s/.test(r.markdown);
  div.className = `block change removed${item ? " k-item" : ""}`;
  const indent = /^( *)/.exec(r.markdown)[1].length;
  if (indent && item) div.style.marginLeft = `${Math.min(indent, 12) * 0.625}rem`;
  div.dataset.change = "removed";
  div.appendChild(renderBefore(r.markdown));
  div.appendChild(changeTools("Removed", 0, () => [restoreOperation(r)]));
  return div;
}

function restoreOperation(r) {
  if (r.after) return { op: "insert", after: r.after, markdown: r.markdown };
  return { op: "insert", at: "start", markdown: r.markdown };
}

/** Le bouton « Undo » d'un changement, dans la marge à gauche du trait,
 *  au survol ; ce qu'il défait et quand se lit dans son infobulle. */
function changeTools(what, at, operations) {
  const undo = document.createElement("button");
  undo.className = "change-undo";
  undo.textContent = "↺";
  undo.setAttribute("aria-label", "Undo this change");
  undo.title = `${at ? `${what} ${timeAgo(at)}` : what}. Click to undo.`;
  undo.addEventListener("click", (ev) => {
    ev.stopPropagation();
    saveBlocks(operations());
  });
  return undo;
}

/** Les changements qui se suivent forment un passage : premier et dernier
 *  bloc marqués, pour un seul trait dans la marge. */
function markGroups() {
  const blocks = [...ui.preview.querySelectorAll(".block")];
  blocks.forEach((el, k) => {
    if (!el.classList.contains("change")) return;
    const before = blocks[k - 1];
    const after = blocks[k + 1];
    if (!before || !before.classList.contains("change")) el.classList.add("start");
    if (!after || !after.classList.contains("change")) el.classList.add("end");
  });
}

/** Toutes les opérations qui défont les changements montrés : les blocs
 *  retirés d'abord (leurs voisins sont encore là ; en ordre inverse, pour
 *  qu'ils reviennent dans l'ordre), puis les blocs écrits ou retouchés. */
function undoAll() {
  const ops = state.retires.map(restoreOperation).reverse();
  for (const b of state.blocks.filter(byAgent)) {
    const op = undoOperation(b);
    if (op) ops.push(op);
  }
  return ops;
}

/** « Undo all » : par paquets (le cœur en prend 50 par appel). */
async function undoAllInBatches() {
  const ops = undoAll();
  for (let i = 0; i < ops.length; i += 50) {
    const path = state.current;
    try {
      await hubio.call("doc_save", { path, edits: ops.slice(i, i + 50) });
    } catch (e) {
      message(reason(e), true);
      break;
    }
  }
  await reloadCurrent();
}

/** Va au changement suivant (pas = 1) ou précédent (-1). */
function goToChange(step) {
  const list = [...ui.preview.querySelectorAll(".block.change.start")];
  if (!list.length) return;
  state.change = (state.change + step + list.length) % list.length;
  for (const el of ui.preview.querySelectorAll(".block.change.targeted")) el.classList.remove("targeted");
  // Le passage entier s'allume, jusqu'à sa fin.
  let el = list[state.change];
  el.scrollIntoView({ block: "center", behavior: "smooth" });
  while (el && el.classList.contains("change")) {
    el.classList.add("targeted");
    if (el.classList.contains("end")) break;
    el = el.nextElementSibling;
  }
}

/** La barre de revue, en haut du document, quand un agent a changé des
 *  choses depuis la dernière visite. */
function reviewBar() {
  const changes = state.blocks.filter(byAgent);
  const n = changes.length + state.retires.length;
  if (!n) return null;
  const bar = document.createElement("div");
  bar.className = "review";
  const point = document.createElement("span");
  point.className = "review-dot";
  const t = document.createElement("span");
  t.className = "review-text";
  const when = Math.max(0, ...changes.map((b) => b.at || 0));
  t.textContent = `An agent made ${n} change${n > 1 ? "s" : ""}` + (when ? ` · ${timeAgo(when)}` : "");
  const nav = document.createElement("span");
  nav.className = "review-nav";
  for (const [sign, step, title] of [["‹", -1, "Previous change"], ["›", 1, "Next change"]]) {
    const btn = document.createElement("button");
    btn.className = "hb-btn quiet review-arrow";
    btn.textContent = sign;
    btn.title = title;
    btn.addEventListener("click", () => goToChange(step));
    nav.appendChild(btn);
  }
  const undo = document.createElement("button");
  undo.className = "hb-btn quiet";
  undo.textContent = "Undo all";
  undo.addEventListener("click", undoAllInBatches);
  const keepAll = document.createElement("button");
  keepAll.className = "hb-btn primary";
  keepAll.textContent = "Keep all";
  keepAll.addEventListener("click", markSeen);
  bar.append(point, t, nav);
  if (undoAll().length) bar.appendChild(undo);
  bar.appendChild(keepAll);
  return bar;
}

/** Le bloc rendu, ou son éditeur. */
function blockElement(b) {
  const div = document.createElement("div");
  div.className = `block k-${b.kind.replace(/\s+/g, "-")}`;
  div.dataset.id = b.id;
  // Un élément imbriqué garde son retrait.
  const indent = /^( *)/.exec(b.markdown)[1].length;
  if (indent && b.kind === "item") div.style.marginLeft = `${Math.min(indent, 12) * 0.625}rem`;
  if (b.pending) {
    div.classList.add("pending");
    const point = document.createElement("span");
    point.className = "point";
    const t = document.createElement("span");
    t.textContent = `Hubio is writing: ${b.pending}`;
    // Un agent arrêté en route laisse sa section : on peut la retirer.
    const remove = document.createElement("button");
    remove.className = "hb-btn quiet remove-pending";
    remove.textContent = "Remove";
    remove.title = "Remove this placeholder";
    remove.addEventListener("click", () =>
      saveBlocks([{ op: "delete", id: b.id, base: b.base }]),
    );
    div.append(point, t, remove);
    return div;
  }
  if (b.kind === "table") {
    const t = markdownTable.read(b.markdown);
    if (t) return tableElement(div, b, t);
  }
  const body = markdown.render(b.markdown.replace(/^ +/, ""));
  if (byAgent(b)) {
    markChange(div, b, body);
  } else {
    div.innerHTML += body;
  }
  div.addEventListener("click", (ev) => {
    const row = ev.target.dataset && ev.target.dataset.line;
    if (row !== undefined) {
      // Une case à cocher : le bloc seul change.
      const removed = b.markdown.length - b.markdown.replace(/^ +/, "").length;
      const text = b.markdown.slice(0, removed) + markdown.toggleTask(b.markdown.slice(removed), Number(row));
      saveBlock(b, text);
      return;
    }
    if (ev.target.closest && ev.target.closest("a")) return;
    // A picture alone: chosen, not opened as text.
    if (isPicture(b)) return div.focus();
    // Un glisser pour sélectionner du texte n'ouvre pas l'édition.
    const sel = window.getSelection && window.getSelection();
    if (sel && !sel.isCollapsed && String(sel).trim()) return;
    writing.open(b.id, ev);
  });
  if (b.unsaved?.failed) {
    div.classList.add("unsaved");
  }
  return div;
}

// ---- Les tableaux ------------------------------------------------------------------
//
// Un bloc tableau (Markdown) s'édite case par case, comme un petit tableur :
// un clic édite la case, Entrée descend, Tab avance, Échap annule. Chaque
// changement réécrit le bloc entier (doc_save, gardé par son empreinte).
// « Markdown » rend le champ texte d'origine. Ce qu'un agent a changé est
// marqué case par case (valeur d'avant barrée), lignes ajoutées et retirées.

const copyTable = (t) => ({ ...t, header: [...t.header], aligns: [...t.aligns], rows: t.rows.map((l) => [...l]) });

const EMPTY_TABLE = "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |";

/** Change le tableau `b` : `change(t)` modifie une copie, puis le bloc s'écrit. */
function changeTable(b, t, change, next = null) {
  const fresh = copyTable(t);
  change(fresh);
  state.tableCell = next;
  // Its text is in `fresh`: the next cell must not take it.
  ui.preview.querySelector(".cell-editor")?.remove();
  const md = markdownTable.write(fresh);
  if (md === markdownTable.write(t)) {
    renderDoc();
    return;
  }
  saveBlock(b, md);
}

function tableMenu(anchor, articles) {
  document.querySelector(".table-menu")?.remove();
  const menu = document.createElement("div");
  menu.className = "table-menu";
  for (const [text, action, danger] of articles) {
    if (!text) {
      menu.appendChild(Object.assign(document.createElement("div"), { className: "menu-line" }));
      continue;
    }
    const a = document.createElement("button");
    a.className = `menu-item${danger ? " danger" : ""}`;
    a.textContent = text;
    a.addEventListener("click", (ev) => {
      ev.stopPropagation();
      menu.remove();
      action();
    });
    menu.appendChild(a);
  }
  document.body.appendChild(menu);
  const r = anchor.getBoundingClientRect();
  const m = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - m.width - 8))}px`;
  menu.style.top = `${r.bottom + 4 + m.height > window.innerHeight ? r.top - m.height - 4 : r.bottom + 4}px`;
  setTimeout(() => document.addEventListener("mousedown", function close(ev) {
    if (!menu.contains(ev.target)) {
      menu.remove();
      document.removeEventListener("mousedown", close);
    }
  }), 0);
}

function tableColumnMenu(b, t, c, anchor) {
  const toNumber = (s) => Number(String(s).replace(/[^\d.,-]/g, "").replace(",", "."));
  const sortRows = (direction) => (x) => {
    const numbers = markdownTable.alignment(x, c) === "right";
    x.rows.sort((p, q) => {
      if (!p[c] !== !q[c]) return p[c] ? -1 : 1; // les vides à la fin
      return direction * (numbers ? toNumber(p[c]) - toNumber(q[c]) : p[c].localeCompare(q[c], undefined, { numeric: true }));
    });
  };
  const align = (a) => (x) => (x.aligns[c] = a);
  tableMenu(anchor, [
    ["Sort A → Z", () => changeTable(b, t, sortRows(1))],
    ["Sort Z → A", () => changeTable(b, t, sortRows(-1))],
    [""],
    ["Align left", () => changeTable(b, t, align("left"))],
    ["Align center", () => changeTable(b, t, align("center"))],
    ["Align right", () => changeTable(b, t, align("right"))],
    [""],
    ["Insert column left", () => changeTable(b, t, (x) => {
      x.header.splice(c, 0, "");
      x.aligns.splice(c, 0, "");
      x.rows.forEach((l) => l.splice(c, 0, ""));
    }, { id: b.id, r: 0, c, text: null })],
    ["Insert column right", () => changeTable(b, t, (x) => {
      x.header.splice(c + 1, 0, "");
      x.aligns.splice(c + 1, 0, "");
      x.rows.forEach((l) => l.splice(c + 1, 0, ""));
    }, { id: b.id, r: 0, c: c + 1, text: null })],
    ...(t.header.length > 1
      ? [["Delete column", () => changeTable(b, t, (x) => {
          x.header.splice(c, 1);
          x.aligns.splice(c, 1);
          x.rows.forEach((l) => l.splice(c, 1));
        }), true]]
      : []),
  ]);
}

function tableRowMenu(b, t, r, anchor) {
  const empty = () => t.header.map(() => "");
  tableMenu(anchor, [
    ["Insert row above", () => changeTable(b, t, (x) => x.rows.splice(r - 1, 0, empty()), { id: b.id, r, c: 0, text: null })],
    ["Insert row below", () => changeTable(b, t, (x) => x.rows.splice(r, 0, empty()), { id: b.id, r: r + 1, c: 0, text: null })],
    [""],
    ["Delete row", () => changeTable(b, t, (x) => x.rows.splice(r - 1, 1)), true],
  ]);
}

/** Le champ d'une case. Valide en quittant la case, ou avec Entrée / Tab. */
function cellEditor(td, b, t, r, c) {
  const value = r === 0 ? t.header[c] : t.rows[r - 1][c];
  const field = document.createElement("input");
  field.className = "cell-editor";
  field.type = "text";
  field.spellcheck = false;
  field.value = state.tableCell?.text ?? value;
  td.textContent = "";
  td.classList.add("edited");
  td.appendChild(field);
  let finished = false;
  const finish = (keep, next) => {
    if (finished) return;
    finished = true;
    if (!keep) {
      state.tableCell = null;
      renderDoc();
      return;
    }
    changeTable(b, t, (x) => {
      if (r === 0) x.header[c] = field.value;
      else x.rows[r - 1][c] = field.value;
      // Tab au bout du tableau : une ligne de plus.
      if (next && next.r > x.rows.length) x.rows.push(x.header.map(() => ""));
    }, next);
  };
  field.addEventListener("keydown", (ev) => {
    ev.stopPropagation();
    const n = t.header.length;
    if (ev.key === "Escape") {
      ev.preventDefault();
      finish(false);
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      const r2 = r + (ev.shiftKey ? -1 : 1);
      finish(true, r2 >= 0 && r2 <= t.rows.length ? { id: b.id, r: r2, c, text: null } : null);
    } else if (ev.key === "Tab") {
      ev.preventDefault();
      let [r2, c2] = ev.shiftKey ? [r, c - 1] : [r, c + 1];
      if (c2 >= n) [r2, c2] = [r + 1, 0];
      if (c2 < 0) [r2, c2] = [r - 1, n - 1];
      finish(true, r2 >= 0 ? { id: b.id, r: r2, c: c2, text: null } : null);
    }
  });
  field.addEventListener("blur", () => {
    if (!redrawing && field.isConnected) finish(true, null);
  });
  field.focus();
  // Tout le texte choisi : taper le remplace, comme dans un tableur. Drawn
  // again while it is written, the caret stays where it was.
  if (state.tableCell?.text == null) field.select();
  else field.setSelectionRange(state.tableCell.from, state.tableCell.to);
}

function tableElement(div, b, t) {
  div.classList.add("block-table");
  let diff = null;
  if (byAgent(b)) {
    div.classList.add("change");
    div.dataset.change = b.change || "changed";
    const before = b.change === "edited" ? markdownTable.read(b.before || "") : null;
    if (before && before.header.length === t.header.length) diff = markdownTable.compare(before, t);
  }
  const box = document.createElement("div");
  box.className = "table-box";
  const table = document.createElement("table");
  table.className = "doc-table";
  const cellOf = (tag, text, r, c, before) => {
    const td = document.createElement(tag);
    const a = markdownTable.alignment(t, c);
    if (a) td.style.textAlign = a;
    if (before !== undefined) {
      td.classList.add("cell-changed");
      td.title = `Was: ${before || "(empty)"}`;
      const del = document.createElement("del");
      del.className = "before";
      del.textContent = before || "—";
      td.appendChild(del);
    }
    const v = document.createElement("span");
    v.className = "value";
    v.innerHTML = markdown.inline(text);
    td.appendChild(v);
    td.addEventListener("click", (ev) => {
      if (ev.target.closest("a, .handle")) return;
      ev.stopPropagation();
      state.tableCell = { id: b.id, r, c, text: null };
      cellEditor(td, b, t, r, c);
    });
    if (state.tableCell && state.tableCell.id === b.id && state.tableCell.r === r && state.tableCell.c === c) {
      // Once in the page, and at once: a key typed meanwhile would be lost.
      onceDrawn = () => cellEditor(td, b, t, r, c);
    }
    return td;
  };
  const thead = document.createElement("thead");
  const head = document.createElement("tr");
  t.header.forEach((h, c) => {
    const th = cellOf("th", h, 0, c, diff?.header[c]);
    const handle = document.createElement("button");
    handle.className = "handle";
    handle.textContent = "⋯";
    handle.title = "Column options";
    handle.addEventListener("click", (ev) => {
      ev.stopPropagation();
      tableColumnMenu(b, t, c, handle);
    });
    th.appendChild(handle);
    head.appendChild(th);
  });
  thead.appendChild(head);
  const tbody = document.createElement("tbody");
  const ghost = (cases) => {
    const tr = document.createElement("tr");
    tr.className = "row-removed";
    tr.title = "Removed by an agent";
    for (const v of cases) {
      const td = document.createElement("td");
      const del = document.createElement("del");
      del.textContent = v;
      td.appendChild(del);
      tr.appendChild(td);
    }
    return tr;
  };
  for (const x of diff?.retirees || []) if (x.after < 0) tbody.appendChild(ghost(x.cases));
  t.rows.forEach((row, i) => {
    const r = i + 1;
    const tr = document.createElement("tr");
    const d = diff?.rows[i];
    if (d?.added) {
      tr.className = "row-added";
      tr.title = "Added by an agent";
    }
    row.forEach((v, c) => tr.appendChild(cellOf("td", v, r, c, d && !d.added ? d.before[c] : undefined)));
    const end = document.createElement("td");
    end.className = "end-line";
    const handle = document.createElement("button");
    handle.className = "handle";
    handle.textContent = "⋯";
    handle.title = "Row options";
    handle.addEventListener("click", (ev) => {
      ev.stopPropagation();
      tableRowMenu(b, t, r, handle);
    });
    end.appendChild(handle);
    tr.appendChild(end);
    tbody.appendChild(tr);
    for (const x of diff?.retirees || []) if (x.after === i) tbody.appendChild(ghost(x.cases));
  });
  table.append(thead, tbody);
  box.appendChild(table);
  div.appendChild(box);
  const actions = document.createElement("div");
  actions.className = "table-actions";
  const button = (text, title, action) => {
    const x = document.createElement("button");
    x.className = "add";
    x.textContent = text;
    x.title = title;
    x.addEventListener("click", (ev) => {
      ev.stopPropagation();
      action();
    });
    actions.appendChild(x);
  };
  button("+ Row", "Add a row", () =>
    changeTable(b, t, (x) => x.rows.push(x.header.map(() => "")), { id: b.id, r: t.rows.length + 1, c: 0, text: null }));
  button("+ Column", "Add a column", () =>
    changeTable(b, t, (x) => {
      x.header.push("");
      x.aligns.push("");
      x.rows.forEach((l) => l.push(""));
    }, { id: b.id, r: 0, c: t.header.length, text: null }));
  button("Markdown", "Edit this table as Markdown", () => {
    state.tableCell = null;
    writing.open(b.id);
  });
  div.appendChild(actions);
  if (byAgent(b)) {
    const op = undoOperation(b);
    if (op) {
      const what = b.change === "edited" ? "Edited by an agent" : "Added by an agent";
      div.appendChild(changeTools(what, b.at, () => [op]));
    }
  }
  return div;
}

/** Enregistre le texte d'un bloc (vide : le bloc part). */
function saveBlock(b, text) {
  // Seulement les espaces de fin : un retrait (élément de liste) compte.
  if (text.trimEnd() === b.markdown.trimEnd()) return;
  writing.replace(b, text);
}

/** Ce que l'utilisateur doit lire d'un refus (les messages du cœur parlent
 *  aux agents). */
function reason(e) {
  const m = e.message || String(e);
  if (/changed since/.test(m)) return "This changed while you were writing. Both texts are shown: choose one.";
  if (/code block|\$\$ formula/.test(m)) return "Close the code block (```) or the formula ($$) first.";
  if (/merge into or swallow/.test(m)) return "This text would merge with the next block: add a blank line or close what you opened.";
  if (/changed while editing/.test(m)) return "The doc changed while saving. Your text is kept: save again.";
  return `Couldn't save: ${m}`;
}

/** Écrit des opérations par blocs, après ce qui s'écrit déjà. */
function saveBlocks(edits) {
  const path = state.current;
  if (!path) return;
  return writing.inTurn(async () => {
    try {
      await hubio.call("doc_save", { path, edits });
    } catch (e) {
      message(reason(e), true);
    }
    if (path === state.current) await reloadCurrent();
  });
}

/** Relit le document ouvert (texte et blocs) après une écriture. `quiet` :
 *  sans redessiner, pendant qu'on y écrit. */
async function reloadCurrent(quiet = false, loaded = null) {
  const path = state.current;
  if (!path) return;
  try {
    const { content, size } = await hubio.readText(path);
    docs.set(path, docOf(path, size, content));
    if (path === state.current && !state.changed) state.draft = content;
  } catch (e) {
    console.log(`Docs: ${path} unreadable (${e.message})`);
  }
  await loadBlocks();
  if (path === state.current) loaded?.(state.blocks);
  renderList();
  if (quiet) renderHead();
  else renderDoc();
}

/** L'utilisateur a vu ce que les agents ont écrit. */
function markSeen() {
  if (!state.current) return;
  state.seen = state.rev;
  state.retires = [];
  state.change = -1;
  keep(SETTINGS.seen(state.current), state.rev);
  renderDoc();
}

/** What the cell being written needs once it is in the page. */
let onceDrawn = null;

/** Le document, bloc par bloc, dans l'aperçu. */
function renderBlocks() {
  const editedCell = ui.preview.querySelector(".cell-editor");
  if (editedCell && state.tableCell) {
    const { value: text, selectionStart: from, selectionEnd: to } = editedCell;
    Object.assign(state.tableCell, { text, from, to });
  }
  redrawing = true;
  try {
    onceDrawn = null;
    writing.around(drawBlocks);
    onceDrawn?.();
  } finally {
    redrawing = false;
  }
}

/** A block that is a picture, and nothing else. */
const isPicture = (b) => /^\s*!\[[^\]\n]*\]\((<[^<>\n]+>|[^)\s]+)\)\s*$/.test(b.markdown || "");

/** From the keyboard too: Tab goes from block to block, Enter writes there. */
function reachable(el, b) {
  if (READ_ONLY || b.pending) return;
  el.tabIndex = 0;
  el.addEventListener("keydown", (ev) => {
    if (ev.target !== el || ev.ctrlKey || ev.altKey) return;
    const next = { ArrowDown: el.nextElementSibling, ArrowUp: el.previousElementSibling }[ev.key];
    if (ev.key === "Enter") writing.open(b.id);
    else if (isPicture(b) && (ev.key === "Delete" || ev.key === "Backspace")) {
      writing.replace(b, "");
      message("Picture removed from the doc. History has the version before.");
    }
    else if (next?.classList.contains("block")) next.focus();
    else return;
    ev.preventDefault();
  });
}

function drawBlocks() {
  ui.preview.textContent = "";
  const review = reviewBar();
  if (review) ui.preview.appendChild(review);
  // Les blocs retirés reviennent en fantôme à leur place.
  const retires = new Map();
  for (const r of state.retires) {
    const key = r.after || "";
    if (!retires.has(key)) retires.set(key, []);
    retires.get(key).push(r);
  }
  const ghosts = (key) => {
    for (const r of retires.get(key) || []) ui.preview.appendChild(removedElement(r));
  };
  ghosts("");
  for (const b of writing.shown()) {
    const el = b.flow ? b.flow.el : blockElement(b);
    ui.preview.appendChild(el);
    if (!b.flow) reachable(el, b);
    const refused = b.mine || (b.unsaved?.failed && b.unsaved);
    if (refused) ui.preview.appendChild(writing.refusal(refused));
    ghosts(b.id);
  }
  markGroups();
  // Écrire à la fin : toute la place qui reste.
  const more = document.createElement("button");
  more.className = "add write-end";
  more.textContent = writing.isWriting() ? "" : "Write here…";
  more.setAttribute("aria-label", "Write at the end");
  more.addEventListener("mousedown", (ev) => {
    ev.preventDefault();
    ev.stopPropagation();
    writing.openEnd();
  });
  // From the keyboard.
  more.addEventListener("click", () => writing.openEnd());
  ui.preview.appendChild(more);
  drawLinkedFrom();
  drawOutline();
  markdown.fixMath(ui.preview);
}

// ---- Links between docs, and the parts of one ----------------------------------------

const unescaped = (s) => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s; // A lone %: the name as it is.
  }
};

/** The file a link of a doc says: beside it, or from the home folder. */
function linkedPath(to) {
  const path = unescaped(to).replace(/^\.\//, "");
  return path.startsWith("~/") ? path : docPath(path);
}

/** The docs with a link to `path`. */
function linkedFrom(path) {
  const title = stripAccents(docs.get(path)?.title || "");
  return newestFirst().filter((d) => {
    if (d.path === path || !d.content.includes("[")) return false;
    for (const m of d.content.matchAll(/\]\((?:<([^<>\n]+)>|((?:[^()\s]|\([^()\s]*\))+))\)|\[\[([^\[\]\n]+)\]\]/g)) {
      if (m[3] ? stripAccents(m[3]) === title : linkedPath(m[1] ?? m[2]) === path) return true;
    }
    return false;
  });
}

function drawLinkedFrom() {
  const from = state.current ? linkedFrom(state.current) : [];
  if (!from.length) return;
  const box = document.createElement("div");
  box.className = "linked-from";
  box.appendChild(Object.assign(document.createElement("span"), { textContent: "Linked from" }));
  for (const d of from) {
    const b = document.createElement("button");
    b.className = "link";
    b.textContent = d.title;
    b.addEventListener("click", () => open(d.path));
    box.appendChild(b);
  }
  ui.preview.appendChild(box);
}

async function follow(a) {
  const title = a.dataset.title;
  const path = title
    ? newestFirst().find((d) => stripAccents(d.title) === stripAccents(title))?.path
    : linkedPath(a.dataset.file);
  if (path && docs.has(path)) return open(path);
  if (!path) return message(`No doc is called “${title}”.`, true);
  try {
    await hubio.openFile(path);
  } catch (e) {
    message(`Couldn't open it: ${e.message}`, true);
  }
}

/** The titles of a long doc, in the margin when it has room (docs.css). */
function drawOutline() {
  const titles = [];
  for (const b of writing.shown()) {
    const m = /^ {0,3}(#{1,3})\s+(.+)/.exec(b.flow ? b.flow.mark + b.flow.text : b.markdown || "");
    if (m) titles.push({ id: b.id, level: m[1].length, text: markdown.title(m[0]) });
  }
  // The first one is the name of the doc.
  if (titles[0]?.level === 1) titles.shift();
  outlineAsked = 0;
  ui.outline.textContent = "";
  ui.outline.classList.toggle("is-hidden", titles.length < 3);
  if (titles.length < 3) return;
  const top = Math.min(...titles.map((t) => t.level));
  for (const t of titles) {
    const b = document.createElement("button");
    b.textContent = t.text;
    b.dataset.to = t.id;
    b.title = t.text;
    b.style.paddingLeft = `${0.75 + (t.level - top) * 0.75}rem`;
    b.addEventListener("click", () => {
      const el = blockOf(t.id);
      if (el) ui.preview.scrollTop += el.getBoundingClientRect().top - ui.preview.getBoundingClientRect().top - 24;
      // Near the end it can't come to the top: it is the one asked for still.
      outlineAsked = Date.now();
      for (const x of ui.outline.children) x.classList.toggle("is-on", x === b);
    });
    ui.outline.appendChild(b);
  }
  markOutline();
}

const blockOf = (id) => [...ui.preview.querySelectorAll(".block")].find((x) => x.dataset.id === id);

let outlineAsked = 0;
/** The part that is being read. */
function markOutline() {
  if (Date.now() - outlineAsked < 400 || ui.outline.classList.contains("is-hidden")) return;
  const top = ui.preview.getBoundingClientRect().top + 96;
  let on = null;
  for (const b of ui.outline.children) {
    const el = blockOf(b.dataset.to);
    if (el && (!on || el.getBoundingClientRect().top <= top)) on = b;
  }
  // At the very end, the last one, however short.
  if (ui.preview.scrollTop > 0 && ui.preview.scrollTop + ui.preview.clientHeight >= ui.preview.scrollHeight - 2) on = ui.outline.lastChild;
  for (const b of ui.outline.children) b.classList.toggle("is-on", b === on);
}

// ---- Affichage -------------------------------------------------------------------

/** Le bouton d'un doc dans la liste. */
function elementOf(n) {
  const b = document.createElement("button");
  b.className = "element" + (n.path === state.current ? " active" : "");
  const t = document.createElement("div");
  t.className = "t";
  t.textContent = n.title;
  if (newOnes.has(n.path)) {
    const badge = document.createElement("span");
    badge.className = "new-block";
    badge.textContent = "new";
    t.appendChild(badge);
  }
  const e = document.createElement("div");
  e.className = "e";
  e.textContent = n.excerpt || "Empty doc";
  b.append(t, e);
  b.addEventListener("click", () => open(n.path));
  return b;
}

/** The last changed first: what one works on is on top. */
const newestFirst = () =>
  [...docs.values()].sort((a, b) => (b.modified || 0) - (a.modified || 0) || a.title.localeCompare(b.title, "en"));

function renderList() {
  const filter = stripAccents(ui.filter.value.trim());
  const all = newestFirst();
  const visible = filter
    ? all.filter((n) => stripAccents(`${n.title} ${n.content}`).includes(filter))
    : all;
  ui.list.textContent = "";
  // Ouverte seule : une section par hub (dans l'ordre des hubs ; un doc à
  // plusieurs étiquettes est dans chacune), puis les docs sans étiquette.
  // Dans un hub, une seule liste.
  const groups = [];
  if (!HUB && state.hubs.some((h) => visible.some((n) => hubsOf(n.path).includes(h)))) {
    for (const h of state.hubs) {
      const own = visible.filter((n) => hubsOf(n.path).includes(h));
      if (own.length) groups.push({ id: h.id, title: h.name, docs: own });
    }
    const without = visible.filter((n) => !hubsOf(n.path).length);
    if (without.length) groups.push({ id: "none", title: "Not in a hub", docs: without });
  } else {
    groups.push({ title: null, docs: visible });
  }
  for (const g of groups) {
    // Une section se replie (sauf pendant une recherche, qui montre tout).
    const collapsed = Boolean(g.title) && !filter && collapsedGroups.has(g.id);
    if (g.title) {
      const h = document.createElement("button");
      h.type = "button";
      h.className = "group";
      h.setAttribute("aria-expanded", String(!collapsed));
      h.textContent = `${collapsed ? "▸" : "▾"} ${g.title}`;
      if (collapsed) h.textContent += ` (${g.docs.length})`;
      h.addEventListener("click", () => {
        if (collapsedGroups.has(g.id)) collapsedGroups.delete(g.id);
        else collapsedGroups.add(g.id);
        keep(SETTINGS.collapsed, [...collapsedGroups]);
        renderList();
      });
      ui.list.appendChild(h);
    }
    if (!collapsed) for (const n of g.docs) ui.list.appendChild(elementOf(n));
  }
  if (!visible.length) {
    const p = document.createElement("div");
    p.className = "empty-list";
    p.textContent = filter
      ? "No doc matches."
      : HUB
        ? "No docs in this hub yet. Create the first one with the + button: it will be kept here."
        : "No docs yet. Create the first one with the + button.";
    ui.list.appendChild(p);
  }
  const n = docs.size;
  const where = HUB ? `Hub ${state.hub ? `“${state.hub.name}”` : ""}` : FOLDER;
  ui.foot.textContent = `${where} · ${n} doc${n > 1 ? "s" : ""}`;
  hubioPane.reveal(ui.list, state.isOpen === false ? null : state.current);
  sayTrail();
}

/** What is open and the others, in the breadcrumb of the home page. */
function sayTrail() {
  // Alone in the tab of a hub: the tab already has its name.
  if (READ_ONLY) return hubio.trail.set({ items: [] });
  const items = newestFirst();
  hubio.trail.set({
    open: state.isOpen ? state.current : null,
    title: state.isOpen ? markdown.title(state.draft) || (state.current ? nameOf(state.current) : "New doc") : null,
    items: items.map((d) => ({ id: d.path, title: d.title })),
    add: "New doc",
  });
}

function renderDoc() {
  ui.empty.classList.toggle("is-hidden", state.isOpen);
  if (state.isOpen !== paneOpen) pane.opened((paneOpen = state.isOpen));
  ui.doc.classList.toggle("is-hidden", !state.isOpen);
  ui.outline.classList.add("is-hidden");
  if (!state.isOpen) return;
  renderHead();
  if (state.history && !state.edition) {
    ui.preview.classList.remove("is-hidden");
    ui.editor.classList.add("is-hidden");
    drawHistory();
    return;
  }
  ui.preview.classList.toggle("is-hidden", state.edition);
  ui.editor.classList.toggle("is-hidden", !state.edition);
  if (state.edition) {
    if (ui.editor.value !== state.draft) ui.editor.value = state.draft;
  } else if (state.blocks && !state.changed) {
    renderBlocks();
  } else {
    ui.preview.innerHTML =
      markdown.render(state.draft) ||
      '<p class="subtle">Empty doc. Click “Source” to write.</p>';
    markdown.fixMath(ui.preview);
  }
}

/** The bar above the document. */
function renderHead() {
  sayTrail();
  const itsHubs = !HUB && state.current ? hubsOf(state.current) : [];
  ui.path.textContent = state.current
    ? itsHubs.length
      ? `In ${itsHubs.map((h) => `“${h.name}”`).join(", ")} · ${state.current}`
      : state.current
    : HUB
      ? "Not saved yet; will get this hub's tag"
      : "Not saved yet";
  ui.state.textContent = state.changed ? "Edited" : "";
  ui.save.classList.toggle("is-hidden", !state.changed);
  ui.trash.classList.toggle("is-hidden", !state.current);
  ui.remove.classList.toggle("is-hidden", !HUB || !state.current);
  ui.toggle.classList.toggle("is-hidden", state.edition || !!state.history);
  ui.done.classList.toggle("is-hidden", !state.edition && !state.history);
  ui.done.textContent = state.history ? "Close history" : "Done";
  ui.history.classList.toggle("is-hidden", !state.current || state.edition);
  ui.export.classList.toggle("is-hidden", !state.current || state.edition);
}

// ---- L'historique ----------------------------------------------------------------
//
// Les versions que le cœur garde (qui, quand), le texte de l'une, et la
// remettre : elle devient une version de plus, rien n'est perdu.

const AUTHORS = { user: "You", agent: "An agent", outside: "Changed outside Docs", import: "First version" };

function when(ms) {
  const d = new Date(ms);
  const day = new Date().toDateString() === d.toDateString()
    ? "Today"
    : d.toLocaleDateString("en", { day: "numeric", month: "short", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
  return `${day}, ${d.toLocaleTimeString("en", { hour: "2-digit", minute: "2-digit" })}`;
}

async function loadHistory(quiet = false) {
  const path = state.current;
  try {
    const r = await hubio.call("doc_versions", { path });
    if (path !== state.current || !state.history) return;
    const before = JSON.stringify(state.history.versions);
    state.history.versions = r.versions;
    if (quiet && before === JSON.stringify(r.versions)) return;
    renderDoc();
  } catch (e) {
    message(`History unavailable: ${e.message}`, true);
    closeHistory();
  }
}

const UNSAVED = "Some of your text isn't saved: it is marked in red.";

async function openHistory() {
  if (!state.current) return;
  await writing.finish();
  state.tableCell = null;
  state.history = { versions: null, chosen: null, text: null };
  renderDoc();
  await loadHistory();
}

function closeHistory() {
  state.history = null;
  renderDoc();
}

async function chooseVersion(rev) {
  const h = state.history;
  if (!h) return;
  h.chosen = rev;
  h.text = null;
  renderDoc();
  try {
    const r = await hubio.call("doc_versions", { path: state.current, rev });
    if (state.history !== h || h.chosen !== rev) return;
    h.text = r.text;
    renderDoc();
  } catch (e) {
    message(e.message, true);
  }
}

async function restoreVersion(rev) {
  const path = state.current;
  try {
    await hubio.call("doc_versions", { path, rev, restore: true, current: state.history.versions[0].rev });
    message("Restored. The version before is kept in the history.");
    state.history = null;
    await reloadCurrent();
  } catch (e) {
    message(/changed since/.test(e.message) ? "The doc changed meanwhile: look at the history again." : e.message, true);
    await reloadCurrent();
    if (state.history) loadHistory();
  }
}

function drawHistory() {
  const h = state.history;
  ui.preview.textContent = "";
  const box = document.createElement("div");
  box.className = "history";
  const list = document.createElement("div");
  list.className = "history-list";
  if (!h.versions) list.appendChild(Object.assign(document.createElement("p"), { className: "subtle", textContent: "Loading…" }));
  (h.versions || []).forEach((v, i) => {
    const b = document.createElement("button");
    b.className = `version${h.chosen === v.rev ? " chosen" : ""}`;
    const head = document.createElement("div");
    head.className = "version-head";
    const who = document.createElement("span");
    who.className = `who a-${v.author}`;
    who.textContent = i === 0 ? `${AUTHORS[v.author] || v.author} · current` : AUTHORS[v.author] || v.author;
    const date = document.createElement("span");
    date.className = "date";
    date.textContent = when(v.at);
    head.append(who, date);
    const ext = document.createElement("div");
    ext.className = "version-excerpt";
    ext.textContent = v.excerpt || "(empty)";
    b.append(head, ext);
    b.addEventListener("click", () => chooseVersion(v.rev));
    list.appendChild(b);
  });
  const reading = document.createElement("div");
  reading.className = "history-reading";
  if (h.chosen == null) {
    reading.appendChild(Object.assign(document.createElement("p"), {
      className: "subtle",
      textContent: "Pick a version to read it. Restoring one keeps the current text in the history.",
    }));
  } else {
    const current = h.versions && h.versions[0] && h.versions[0].rev === h.chosen;
    const bar = document.createElement("div");
    bar.className = "history-bar";
    const v = (h.versions || []).find((x) => x.rev === h.chosen);
    bar.appendChild(Object.assign(document.createElement("span"), {
      textContent: v ? `${AUTHORS[v.author] || v.author} · ${when(v.at)}` : "",
    }));
    if (!current) {
      const r = document.createElement("button");
      r.className = "hb-btn primary";
      r.textContent = "Restore this version";
      r.addEventListener("click", () => restoreVersion(h.chosen));
      bar.appendChild(r);
    }
    reading.appendChild(bar);
    const body = document.createElement("div");
    body.className = "markdown";
    body.innerHTML = h.text == null ? '<p class="subtle">Loading…</p>' : markdown.render(h.text);
    reading.appendChild(body);
    markdown.fixMath(body);
  }
  box.append(list, reading);
  ui.preview.appendChild(box);
}

// ---- Actions ---------------------------------------------------------------------

/** Rend vrai si l'on peut quitter le doc ouvert (rien de perdu). */
async function leaveDoc() {
  // It waits there, unless there is no such file yet.
  if (!(await writing.finish()) && !state.doc.path) {
    message(UNSAVED, true);
    return false;
  }
  if (!state.changed) return true;
  return save();
}

async function open(path) {
  if (path === state.current && state.isOpen) return;
  if (!(await leaveDoc())) return;
  const doc = docs.get(path);
  if (!doc) return;
  newOnes.delete(path);
  Object.assign(state, {
    current: path, isOpen: true, edition: false, draft: doc.content, changed: false,
    doc: writing.docOf(path), blocks: null, tableCell: null, seen: Infinity, waitingSince: 0, history: null,
  });
  if (!READ_ONLY) keep(SETTINGS.last, path);
  renderList();
  renderDoc();
  // Les blocs, et ce que l'utilisateur en a vu (jamais ouvert : tout ce
  // qu'un agent a écrit est nouveau pour lui).
  const seen = await hubio.storage.get(SETTINGS.seen(path), 0).catch(() => 0);
  if (path !== state.current) return;
  await loadBlocks(seen);
  if (path !== state.current) return;
  state.seen = seenOf(seen);
  // Une version vue plus haute que le document (recréé) : depuis le début.
  if (state.seen !== (Number(seen) || 0)) await loadBlocks(state.seen);
  if (path !== state.current) return;
  renderDoc();
}

async function newDoc() {
  if (READ_ONLY) return;
  if (!(await leaveDoc())) return;
  Object.assign(state, {
    current: null, isOpen: true, edition: false, draft: "", changed: false,
    doc: writing.docOf(null), blocks: [], retires: [], tableCell: null, history: null, seen: 0, rev: 0,
  });
  renderList();
  writing.begin();
}

function close() {
  writing.forget(state.doc);
  Object.assign(state, {
    current: null, isOpen: false, edition: false, draft: "", changed: false,
    doc: writing.docOf(null), blocks: null, tableCell: null,
  });
  if (!READ_ONLY) keep(SETTINGS.last, null);
  renderList();
  renderDoc();
}

async function toggle() {
  if (!state.isOpen) return;
  if (!state.edition && !(await writing.finish())) return message(UNSAVED, true);
  // Quitter la source enregistre (les blocs se relisent ensuite).
  if (state.edition && state.changed && state.current && !(await save())) return;
  state.edition = !state.edition;
  state.tableCell = null;
  renderDoc();
  if (state.edition) ui.editor.focus();
}

/** Crée le fichier d'un doc, au nom de son titre, et rend son chemin. */
async function createFile(content) {
  // fs_write n'écrase jamais : dans un hub, l'app ne voit pas toutes les
  // docs du dossier, donc un nom pris se découvre à l'écriture.
  let written = null;
  for (const path of freePaths(markdown.title(content))) {
    try {
      await hubio.call("fs_write", { path, content: content });
      written = path;
      break;
    } catch (e) {
      // Nom pris (ici, ou par un fichier rangé dans un autre hub).
      if (!/existe|exists/i.test(e.message)) throw e;
    }
  }
  if (!written) throw new Error("no free name for this doc");
  return written;
}

/** Enregistre le doc ouvert. Une nouvelle doc est créée avec fs_write
 *  (qui n'écrase jamais rien) ; un doc existante est remplacée avec
 *  fs_save (qui garde la version précédente dans ~/.hubio/versions). */
async function save() {
  if (!state.isOpen) return true;
  const content = state.draft;
  try {
    if (state.current) {
      await hubio.call("fs_save", { path: state.current, content: content });
    } else {
      if (!content.replace(/^#\s*$/m, "").trim()) {
        close();
        return true;
      }
      state.current = await createFile(content);
      state.doc = writing.docOf(state.current);
    }
  } catch (e) {
    message(`Couldn't save: ${e.message}`, true);
    return false;
  }
  const size = new TextEncoder().encode(content).length;
  docs.set(state.current, docOf(state.current, size, content));
  state.changed = false;
  await loadBlocks();
  renderList();
  renderDoc();
  message("Saved");
  return true;
}

/** Ctrl+S: by blocks, what waits; else the whole text. */
async function saveAll() {
  if (state.edition || state.changed || !state.blocks) return save();
  const done = await writing.finish();
  if (state.current || !done) message(done ? "Saved" : UNSAVED, !done);
}

/** A Word file of the doc, beside it, to send to someone. */
async function exportToWord() {
  if (!state.current) return;
  if (!(await writing.finish())) return message(UNSAVED, true);
  ui.export.disabled = true;
  try {
    const made = await hubio.call("doc_export", { path: state.current });
    const n = made.pictures_left_out || 0;
    const missing = n ? ` without ${n} picture${n > 1 ? "s" : ""} that can't be read` : "";
    message(`Saved as ${nameOf(made.path)}${missing}`, false, {
      label: "Show",
      run: () => hubio.openFile(made.path).catch((e) => message(e.message, true)),
    });
  } catch (e) {
    message(`Couldn't make the Word file: ${e.message}`, true);
  } finally {
    ui.export.disabled = false;
  }
}

async function moveToTrash() {
  if (!state.current) return;
  if (!(await writing.finish())) return message(UNSAVED, true);
  const path = state.current;
  try {
    await hubio.call("fs_trash", { path });
  } catch (e) {
    message(`Couldn't do it: ${e.message}`, true);
    return;
  }
  docs.delete(path);
  close();
  message(HUB ? "Doc moved to the trash, and removed from its hubs" : "Doc moved to the trash (recoverable)");
}

/** Dans un hub : le doc perd l'étiquette du hub (elle reste dans Docs). */
async function removeFromHub() {
  if (!HUB || !state.current || !(await leaveDoc())) return;
  const path = state.current;
  try {
    await hubio.untag(path);
  } catch (e) {
    message(`Couldn't do it: ${e.message}`, true);
    return;
  }
  docs.delete(path);
  close();
  message("Removed from this hub; the doc is still in Docs");
}

// ---- Événements ------------------------------------------------------------------

ui.editor.addEventListener("input", () => {
  state.draft = ui.editor.value;
  if (!state.changed) {
    state.changed = true;
  }
  ui.state.textContent = "Edited";
  ui.save.classList.remove("is-hidden");
  sayTrail();
});

// Cocher une case dans l'aperçu modifie la source, puis enregistre.
ui.preview.addEventListener("click", (ev) => {
  const row = ev.target.dataset && ev.target.dataset.line;
  // En blocs, chaque bloc coche ses cases lui-même.
  if (row === undefined || state.blocks || state.history) return;
  state.draft = markdown.toggleTask(state.draft, Number(row));
  state.changed = true;
  renderDoc();
  if (state.current) save();
});

ui.preview.addEventListener("click", (ev) => {
  const a = ev.target.closest && ev.target.closest("a[data-file], a[data-title]");
  if (a) follow(a);
});
ui.preview.addEventListener("dblclick", (ev) => {
  const img = ev.target.closest && ev.target.closest("img.picture");
  if (img) hubio.openFile(img.dataset.file).catch((e) => message(e.message, true));
});
// A picture that is gone says so, where it was.
ui.preview.addEventListener("error", (ev) => {
  const img = ev.target;
  if (!img.classList?.contains("picture")) return;
  const p = document.createElement("span");
  p.className = "picture-gone";
  p.textContent = `Picture not found: ${nameOf(img.dataset.file)}`;
  img.replaceWith(p);
}, true);
ui.preview.addEventListener("scroll", markOutline);

ui.filter.addEventListener("input", renderList);
ui.filter.addEventListener("focus", () => ui.filter.parentElement.classList.add("focus"));
ui.filter.addEventListener("blur", () => ui.filter.parentElement.classList.remove("focus"));
$("newDoc").addEventListener("click", newDoc);
ui.toggle.addEventListener("click", toggle);
ui.history.addEventListener("click", () => openHistory());
ui.done.addEventListener("click", () => (state.history ? closeHistory() : toggle()));
ui.save.addEventListener("click", save);
ui.export.addEventListener("click", exportToWord);
ui.trash.addEventListener("click", moveToTrash);
ui.remove.addEventListener("click", removeFromHub);

document.addEventListener("keydown", (ev) => {
  if (!ev.ctrlKey || ev.altKey) {
    if (ev.key === "Escape" && state.edition) toggle();
    return;
  }
  const key = ev.key.toLowerCase();
  const action = { s: saveAll, n: newDoc, e: toggle, f: () => ui.filter.focus() }[key];
  if (action) {
    ev.preventDefault();
    action();
  }
});

// ---- Démarrage -------------------------------------------------------------------

async function loop() {
  try {
    await refresh();
  } catch (e) {
    ui.list.innerHTML = "";
    const p = document.createElement("div");
    p.className = "empty-list";
    p.textContent = `Docs unreadable: ${e.message}`;
    ui.list.appendChild(p);
  }
  // Une section en cours d'écriture par un agent : on suit de plus près.
  // Pas plus de 5 minutes : un agent arrêté en route ne fait pas tourner
  // l'app pour rien.
  const pending = state.waitingSince && Date.now() - state.waitingSince < 5 * 60 * 1000;
  setTimeout(loop, pending ? 1000 : REFRESH_MS);
}

// La colonne où l'on lit et écrit : l'accueil y centre sa barre d'intention
// (la boîte du contenu, pas toute la vue). Même calcul que #apercu.
let reportedBox = "";
function reportBox() {
  const r = $("main-part").getBoundingClientRect();
  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const width = Math.max(0, Math.min(r.width - 4 * rem, 44 * rem));
  const x = Math.round(r.left + (r.width - width) / 2);
  const key = `${x}:${Math.round(width)}`;
  if (key !== reportedBox && width > 0) {
    reportedBox = key;
    hubio.contentBox(x, Math.round(width));
  }
}

hubio.trail.onPick(async (id, add) => {
  if (add) newDoc();
  else if (id && docs.has(id)) open(id);
  else if (!id && !READ_ONLY && (await leaveDoc())) close();
});

if (READ_ONLY) document.body.classList.add("only");
if (HUB) document.body.classList.add("in-a-hub");
renderList();
renderDoc();
hubio.storage.get(SETTINGS.collapsed, []).then((ids) => {
  collapsedGroups = new Set(Array.isArray(ids) ? ids : []);
  loop();
});
reportBox();
window.addEventListener("resize", reportBox);
setInterval(reportBox, 2000);

// ---- Ce que l'utilisateur regarde, pour Hubio ----------------------------------------
//
// Le document ouvert et le texte sélectionné (dans le rendu, un bloc en
// cours d'édition ou la source) : Hubio, ouvert par-dessus (Super+K), le
// montre en pastille et le joint à la demande. Dit au cœur quand ça change.

let reportedContext = "";

/** Le texte sélectionné dans la page, ou "". */
function currentSelection() {
  const field = document.activeElement;
  if (field && (field.tagName === "TEXTAREA" || field.tagName === "INPUT") && field.id !== "filter") {
    const { selectionStart: from, selectionEnd: a } = field;
    if (typeof from === "number" && a > from) return field.value.slice(from, a);
    return "";
  }
  const sel = window.getSelection ? window.getSelection() : null;
  if (!sel || sel.isCollapsed || !sel.anchorNode) return "";
  // Seulement dans le document (pas la liste à côté).
  if (!ui.preview.contains(sel.anchorNode) || !ui.preview.contains(sel.focusNode)) return "";
  return sel.toString();
}

function reportContext() {
  const path = state.isOpen ? state.current : null;
  const ctx = path
    ? {
        path,
        title: (docs.get(path) || {}).title || undefined,
        // Par caractères (pas d'émoji coupé en deux) ; le cœur coupe à 8000.
        selection: Array.from(currentSelection()).slice(0, 8001).join("") || undefined,
      }
    : null;
  const key = JSON.stringify(ctx);
  if (key === reportedContext) return;
  reportedContext = key;
  (ctx ? hubio.context.set(ctx) : hubio.context.clear()).catch((e) => {
    // Refusé (le cœur a effacé l'ancien) : on redira au prochain changement.
    reportedContext = "";
    console.log(`Docs: context not sent (${e.message})`);
  });
}

let contextTimer = 0;
const reportContextSoon = () => {
  clearTimeout(contextTimer);
  contextTimer = setTimeout(reportContext, 60);
};
document.addEventListener("selectionchange", reportContextSoon);
document.addEventListener("mouseup", reportContextSoon);
document.addEventListener("keyup", reportContextSoon);
// Une autre fenêtre de Docs a pu parler entre-temps : celle qu'on reprend redit.
window.addEventListener("focus", () => {
  reportedContext = "";
  reportContext();
});
// Servo ne signale pas toujours la sélection : on regarde aussi de temps en temps.
setInterval(reportContext, 1000);
