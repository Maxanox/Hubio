// Tables : un tableur. Tout accès aux classeurs passe par hubio.call
// (hubio.js), donc par le cœur, qui vérifie les droits de l'app.
//
// Un classeur est un fichier .xlsx : des feuilles de cellules (A1, B2…), des
// valeurs et des formules à la Excel, que le cœur calcule (IronCalc). L'app
// montre une feuille (sheet_view : valeurs affichées, formules, apparence,
// largeurs, volets figés) et l'écrit par les mêmes éditions que les agents
// (sheet_save, gardé par la révision montrée : rien n'écrase ce qu'un agent
// vient d'écrire). Ce qu'un agent a changé depuis la dernière visite est
// marqué cellule par cellule, avec la valeur d'avant, et se défait.
// Un .csv s'ouvre aussi, en valeurs seulement.
"use strict";

const FOLDER = "~/Documents/Tables";
const REFRESH_MS = 3000;
const WIDTH = 90; // largeur d'une colonne par défaut, en px (celle du cœur)
const HEIGHT = 26; // hauteur d'une ligne, en px
const MAX_EDITS = 64; // éditions par appel (celles du cœur)

const FORMATS = [
  ["general", "General", "1234.5"],
  ["#,##0", "Number", "1,235"],
  ["#,##0.00", "Number, 2 decimals", "1,234.50"],
  ["0%", "Percent", "12%"],
  ["0.00%", "Percent, 2 decimals", "12.34%"],
  ["$#,##0.00", "Dollars", "$1,234.50"],
  ['#,##0.00" €"', "Euros", "1,234.50 €"],
  ["yyyy-mm-dd", "Date", "2026-12-15"],
  ["d mmm yyyy", "Long date", "15 Dec 2026"],
  ["@", "Plain text", "0042"],
];
const COLORS = [
  ["", "Default"],
  ["#E5484D", "Red"],
  ["#F5A524", "Amber"],
  ["#46A758", "Green"],
  ["#3E9BDB", "Blue"],
  ["#8E96FF", "Periwinkle"],
  ["#A78BFA", "Violet"],
  ["#A0A3AF", "Gray"],
];
const BACKGROUNDS = [
  ["", "None"],
  ["#4A2426", "Red"],
  ["#4A3A1C", "Amber"],
  ["#1F3D2A", "Green"],
  ["#1D3448", "Blue"],
  ["#2C2F55", "Periwinkle"],
  ["#2E2E36", "Gray"],
  ["#F3F3F3", "Light"],
];

// Ouverte seule : tous les classeurs de ~/Documents/Tables. Vue d'un hub
// (?hub=…) : ceux rangés dans le hub ; ?open=<chemin> : celui-là seul.
const address = new URLSearchParams(location.search);
const HUB = address.get("hub");
const READ_ONLY = HUB ? address.get("open") : null;
/** Opened alone on one of its files (the Files page, a search). */
const ASKED = HUB ? null : address.get("item");

const $ = (id) => document.getElementById(id);
const ui = {
  list: $("list"), filter: $("filter"), foot: $("foot"), empty: $("empty"), table: $("table"),
  title: $("title"), path: $("path"), zone: $("zone"), trash: $("trash"),
  message: $("message"), place: $("place"), newTable: $("newTable"), create: $("create"), name: $("name"),
  menu: $("menu"), tools: $("tools"), address: $("address"), input: $("input"), review: $("review"),
  tabs: $("tabs"), addSheetButton: $("addSheetButton"), status: $("status"), asWorkbook: $("asWorkbook"),
  formatName: $("formatName"), reading: $("reading"),
};

/** Les classeurs connus : chemin (~/…) → { path, name, ext, size }. */
const tables = new Map();
const state = {
  current: null, // chemin du classeur ouvert
  sheet: null, // la feuille montrée
  data: null, // la réponse de sheet_view
  cells: new Map(), // "B3" → cellule de data.cells
  styles: [],
  seen: Infinity, // la révision vue par l'utilisateur (Infinity : pas encore lue)
  hub: null,
  first: true,
  missingFolder: false,
  active: { r: 1, c: 1 }, // la cellule active
  end: { r: 1, c: 1 }, // l'autre coin de la sélection
  dragging: false, // on étend la sélection à la souris
  edition: null, // { r, c, champ, barre }
  rowsMin: 0, // lignes et colonnes demandées en plus (en défilant)
  colsMin: 0,
  change: -1, // le changement montré par ‹ ›
  busy: false, // une écriture est en route
  undo: [], // ce que l'utilisateur peut défaire (Ctrl+Z) : des éditions
  renamed: false, // un onglet est en train d'être renommé
};

/** Les cases de la grille dessinée : td[ligne][colonne]. */
let cases = [];
let colHeaders = [];
let rowHeaders = [];

const SETTINGS = {
  last: `last-table/${HUB || "all"}`,
  seen: (path) => `seen-rev/${path}`,
  sheet: (path) => `last-sheet/${path}`,
};
const keep = (key, value) => hubio.storage.set(key, value).catch(() => {});

// ---- Petits outils -------------------------------------------------------------

let messageTimer = 0;
function message(text, error = false) {
  ui.message.textContent = text;
  ui.message.className = error ? "error" : "";
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => ui.message.classList.add("is-hidden"), error ? 6000 : 2500);
}

const stripAccents = (t) => t.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
const isTable = (name) => /\.(xlsx|csv)$/i.test(name);
const extOf = (path) => (/\.csv$/i.test(path) ? "csv" : "xlsx");
const nameOf = (path) => path.split("/").pop().replace(/\.(xlsx|csv)$/i, "");
const el = (tag, className, text) => {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text != null) e.textContent = text;
  return e;
};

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

/** Une raison lisible d'un refus du cœur. */
function reason(e) {
  const m = String(e.message || e);
  if (/baseIsNotTheRevision/.test(m)) {
    return "The sheet changed in the meantime (an agent?): it was reloaded, try again.";
  }
  return m.replace(/^edit \d+: /, "");
}

// Adresses : colonne 1 = A, 27 = AA.
function letter(c) {
  let s = "";
  for (let n = c; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}
function colNumber(l) {
  let n = 0;
  for (const ch of l.toUpperCase()) n = n * 26 + (ch.charCodeAt(0) - 64);
  return n;
}
const cellName = (r, c) => `${letter(c)}${r}`;
function readCell(a) {
  const m = /^([A-Z]+)(\d+)$/i.exec(a || "");
  return m ? { r: Number(m[2]), c: colNumber(m[1]) } : null;
}
function parseRange(p) {
  const [a, b] = String(p || "").split(":");
  const x = readCell(a);
  const y = readCell(b || a);
  return x && y ? { r1: x.r, c1: x.c, r2: y.r, c2: y.c } : null;
}
/** La sélection : { r1, c1, r2, c2 } du haut à gauche au bas à droite. */
function range() {
  const { active: a, end: f } = state;
  return { r1: Math.min(a.r, f.r), c1: Math.min(a.c, f.c), r2: Math.max(a.r, f.r), c2: Math.max(a.c, f.c) };
}
const rangeText = (p) =>
  p.r1 === p.r2 && p.c1 === p.c2 ? cellName(p.r1, p.c1) : `${cellName(p.r1, p.c1)}:${cellName(p.r2, p.c2)}`;

/** Les dimensions dessinées (lignes, colonnes). */
function dimensions() {
  const p = parseRange(state.data?.range);
  return p ? { rows: p.r2, cols: p.c2 } : { rows: 60, cols: 12 };
}

const cellAt = (r, c) => state.cells.get(cellName(r, c));
const styleOf = (cell) => (cell && cell.s != null ? state.styles[cell.s] || {} : {});
const isCsv = () => state.data?.kind === "csv";

// Couleurs : une couleur très sombre (le noir d'un fichier Excel) ne se lit
// pas sur le fond sombre de Hubio ; un fond clair demande un texte sombre.
function brightness(hex) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || "");
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

// ---- La liste des classeurs ----------------------------------------------------

async function visibleEntries() {
  if (HUB) {
    state.hub = await hubio.hub();
    const outputs = [];
    for (const m of state.hub.members) {
      if (m.kind !== "file" || !isTable(m.target)) continue;
      if (READ_ONLY && m.target !== READ_ONLY) continue;
      try {
        const st = await hubio.call("fs_stat", { path: m.target });
        if (st.exists && st.kind === "fichier") outputs.push({ path: m.target, size: st.size });
      } catch (e) {
        console.log(`Tables: ${m.target} unreadable (${e.message})`);
      }
    }
    return outputs;
  }
  try {
    const entries = (await hubio.call("fs_list", { dir: FOLDER })).entries.filter(
      (e) => e.kind === "fichier" && isTable(e.name),
    );
    state.missingFolder = false;
    return entries.map((e) => ({ path: `${FOLDER}/${e.name}`, size: e.size }));
  } catch (e) {
    if (/No such file|introuvable|not found|os error 2/i.test(e.message)) {
      state.missingFolder = true;
      return [];
    }
    throw e;
  }
}

async function refresh() {
  const entries = await visibleEntries();
  let change = false;
  const seen = new Set();
  for (const e of entries) {
    seen.add(e.path);
    const known = tables.get(e.path);
    if (known && known.size === e.size) continue;
    if (!known && !state.first && !READ_ONLY) message(`New table: ${nameOf(e.path)}`);
    tables.set(e.path, {
      path: e.path, name: nameOf(e.path), ext: extOf(e.path), size: e.size,
      isNew: known ? known.isNew : !state.first,
    });
    change = true;
  }
  for (const path of [...tables.keys()]) {
    if (!seen.has(path)) {
      tables.delete(path);
      change = true;
      if (path === state.current) close();
    }
  }
  const first = state.first;
  state.first = false;
  if (first && ASKED && tables.has(ASKED)) await open(ASKED);
  else if (first && READ_ONLY && tables.has(READ_ONLY)) await open(READ_ONLY);
  else if (first && READ_ONLY) {
    ui.empty.querySelector("h2").textContent = "This table is gone";
  } else if (first) {
    const last = await hubio.storage.get(SETTINGS.last);
    if (last && tables.has(last)) await open(last);
  }
  if (change || first) renderList();
  // Le classeur ouvert : relu de temps en temps (un agent y écrit peut-être).
  if (state.current && !first && !state.edition && !state.busy && !state.dragging && !state.renamed) {
    await load(true);
  }
}

function renderList() {
  const filter = stripAccents(ui.filter.value.trim());
  const all = [...tables.values()].sort((a, b) => a.name.localeCompare(b.name, "en") || a.ext.localeCompare(b.ext));
  const visible = filter ? all.filter((t) => stripAccents(t.name).includes(filter)) : all;
  ui.list.textContent = "";
  for (const t of visible) {
    const b = el("button", `element${t.path === state.current ? " is-active" : ""}`);
    b.type = "button";
    const row = el("div", "t", t.name);
    if (t.ext === "csv") row.appendChild(el("span", "ext", "csv"));
    if (t.isNew) row.appendChild(el("span", "isNew", "new"));
    b.appendChild(row);
    b.addEventListener("click", () => open(t.path));
    ui.list.appendChild(b);
  }
  if (!visible.length) {
    ui.list.appendChild(
      el(
        "div",
        "empty-list",
        filter
          ? "No table matches."
          : HUB
            ? "No tables in this hub yet. Create the first one with the + button: it will be kept here."
            : "No tables yet. Create the first one with the + button.",
      ),
    );
  }
  const n = tables.size;
  const where = HUB ? `Hub ${state.hub ? `“${state.hub.name}”` : ""}` : FOLDER;
  ui.foot.textContent = `${where} · ${n} table${n === 1 ? "" : "s"}`;
  if (HUB && state.hub) ui.place.textContent = state.hub.name;
}

// ---- Ouvrir, créer, fermer ---------------------------------------------------------

async function open(path, sheet = null) {
  $("app").classList.add("opened");
  if (state.edition) await commitEdit();
  state.current = path;
  state.data = null;
  state.cells = new Map();
  state.seen = Infinity;
  state.sheet = sheet;
  state.active = { r: 1, c: 1 };
  state.end = { r: 1, c: 1 };
  state.rowsMin = 0;
  state.colsMin = 0;
  state.change = -1;
  state.undo = [];
  const t = tables.get(path);
  if (t) t.isNew = false;
  keep(SETTINGS.last, path);
  renderList();
  renderWorkbook();
  const [seen, last] = await Promise.all([
    hubio.storage.get(SETTINGS.seen(path), 0).catch(() => 0),
    sheet ? Promise.resolve(sheet) : hubio.storage.get(SETTINGS.sheet(path), null).catch(() => null),
  ]);
  if (path !== state.current) return;
  state.seen = Number(seen) || 0;
  state.sheet = last || null;
  await load();
  reportContext();
}

function close() {
  state.current = null;
  state.data = null;
  state.edition = null;
  renderList();
  renderWorkbook();
  reportContext();
}

/** La plage à demander : ce qui est rempli, plus une marge, plus ce qu'on a fait défiler. */
function requestedRange() {
  const d = state.data;
  if (!d || d.sheet !== state.sheet) return undefined;
  const filled = parseRange(d.filledRange);
  const rows = Math.min(2000, Math.max(60, (filled ? filled.r2 : 0) + 30, state.rowsMin));
  const cols = Math.min(200, Math.max(12, (filled ? filled.c2 : 0) + 4, state.colsMin));
  // Pas plus de 40 000 cellules à la fois (le cœur refuse au-delà).
  const l = Math.min(rows, Math.floor(40000 / cols));
  return `A1:${cellName(l, cols)}`;
}

/** Relit la feuille montrée. `quiet` : ne redessine que si elle a changé. */
async function load(quiet = false) {
  const path = state.current;
  if (!path || state.seen === Infinity) return;
  try {
    const args = { path, since: Math.max(0, state.seen) };
    if (state.sheet) args.sheet = state.sheet;
    const range = requestedRange();
    if (range) args.range = range;
    const r = await hubio.call("sheet_view", args);
    if (path !== state.current) return;
    // Un classeur recréé au même chemin repart de zéro.
    if (state.seen > r.revision) {
      state.seen = 0;
      return load(quiet);
    }
    const before = state.data ? JSON.stringify(state.data) : "";
    const otherSheet = state.data && state.data.sheet !== r.sheet;
    state.data = r;
    state.sheet = r.sheet;
    if (quiet && before === JSON.stringify(r)) return;
    state.cells = new Map(r.cells.map((x) => [x.a, x]));
    state.styles = r.styles || [];
    if (otherSheet) {
      state.active = { r: 1, c: 1 };
      state.end = { r: 1, c: 1 };
    }
    if (!state.edition) renderWorkbook();
  } catch (e) {
    if (path !== state.current) return;
    // Une feuille disparue (renommée par un agent ?) : la première.
    if (state.sheet && /no sheet|not a sheet|unknown sheet/i.test(e.message)) {
      state.sheet = null;
      return load(quiet);
    }
    state.data = null;
    renderWorkbook(`This table can't be read: ${reason(e)}`);
  }
}

async function create(name) {
  const clean = name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
  if (!clean) return;
  for (let i = 1; i < 100; i++) {
    const path = `${FOLDER}/${i === 1 ? clean : `${clean} (${i})`}.xlsx`;
    if (tables.has(path)) continue;
    try {
      await hubio.call("sheet_create", { path, sheets: [{ name: "Sheet1" }] });
    } catch (e) {
      if (/already exists/i.test(e.message)) continue;
      message(reason(e), true);
      return;
    }
    tables.set(path, { path, name: nameOf(path), ext: "xlsx", size: 0 });
    await open(path);
    ui.zone.focus();
    return;
  }
  message("Pick another name.", true);
}

/** Un .csv devient un classeur .xlsx à côté (les valeurs telles quelles). */
async function asWorkbook() {
  const d = state.data;
  if (!d || !isCsv()) return;
  const filled = parseRange(d.filledRange);
  const displayed = parseRange(d.range);
  if (filled && displayed && (filled.r2 > displayed.r2 || filled.c2 > displayed.c2 || filled.r2 * filled.c2 > 10000)) {
    message("This .csv is too large to copy from here: ask Hubio to make a workbook from it.", true);
    return;
  }
  const rows = [];
  if (filled) {
    for (let r = 1; r <= filled.r2; r++) {
      const row = [];
      for (let c = 1; c <= filled.c2; c++) row.push(cellAt(r, c)?.in ?? null);
      rows.push(row);
    }
  }
  const base = state.current.replace(/\.csv$/i, "");
  for (let i = 1; i < 100; i++) {
    const path = `${i === 1 ? base : `${base} (${i})`}.xlsx`;
    if (tables.has(path)) continue;
    try {
      await hubio.call("sheet_create", { path, sheets: [{ name: d.sheet, rows }] });
    } catch (e) {
      if (/already exists/i.test(e.message)) continue;
      message(reason(e), true);
      return;
    }
    tables.set(path, { path, name: nameOf(path), ext: "xlsx", size: 0 });
    await open(path);
    message("Saved as a workbook: formulas and formatting work here.");
    return;
  }
}

function showCreate() {
  ui.create.classList.remove("is-hidden");
  ui.name.value = "";
  ui.name.focus();
}

let trashArmed = 0;
async function moveToTrash() {
  const path = state.current;
  if (!path) return;
  // Deux clics : pas de boîte de dialogue (elles bloquent la vue sous Servo).
  if (Date.now() - trashArmed > 4000) {
    trashArmed = Date.now();
    ui.trash.textContent = "Click again to trash";
    setTimeout(() => (ui.trash.textContent = "Trash"), 4000);
    return;
  }
  trashArmed = 0;
  ui.trash.textContent = "Trash";
  try {
    await hubio.call("fs_trash", { path });
    tables.delete(path);
    close();
    message("Moved to the trash.");
  } catch (e) {
    message(reason(e), true);
  }
}

// ---- Écrire ---------------------------------------------------------------------

/**
 * Envoie des éditions au cœur (par lots de 64, chacun gardé par la révision
 * du précédent), puis relit. Les écritures passent l'une après l'autre : la
 * suivante part de la révision que la précédente a rendue (taper vite ne
 * perd rien). `undo` : une fonction, appelée au moment d'écrire, qui rend
 * les éditions remettant l'état d'avant (Ctrl+Z). Rend vrai si tout est passé.
 */
let file = Promise.resolve();
function save(edits, undo = null) {
  const next = file.then(() => writeNow(edits, undo));
  file = next.catch(() => {});
  return next;
}

async function writeNow(edits, undo) {
  const path = state.current;
  if (!path || !state.data || !edits.length) return false;
  if (state.data.readOnly) {
    message(readOnly(), true);
    return false;
  }
  state.busy = true;
  const back = undo ? undo() : null;
  try {
    for (let i = 0; i < edits.length; i += MAX_EDITS) {
      const r = await hubio.call("sheet_save", { path, base: state.data.revision, edits: edits.slice(i, i + MAX_EDITS) });
      if (path === state.current && state.data) state.data.revision = r.revision;
    }
    if (back && back.length) {
      state.undo.push(back);
      if (state.undo.length > 50) state.undo.shift();
    }
    return true;
  } catch (e) {
    message(reason(e), true);
    return false;
  } finally {
    state.busy = false;
    if (path === state.current) await load();
  }
}

const readOnly = () =>
  `This workbook has ${state.data.readOnly.join(", ")}, which Tables can't keep yet: it opens read-only here.`;

/** Ce qu'il faut écrire pour remettre une plage comme elle est. */
function restoreRange(p) {
  const rows = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const row = [];
    for (let c = p.c1; c <= p.c2; c++) row.push(cellAt(r, c)?.in ?? null);
    rows.push(row);
  }
  return { kind: "writeCells", sheet: state.sheet, topLeft: cellName(p.r1, p.c1), rows };
}

/** Écrit des valeurs (comme tapées) à partir d'une cellule. */
async function write(r, c, rows) {
  const width = Math.max(...rows.map((l) => l.length));
  const p = { r1: r, c1: c, r2: r + rows.length - 1, c2: c + width - 1 };
  const values = rows.map((l) => {
    const full = l.map((v) => (v === "" || v == null ? null : v));
    while (full.length < width) full.push(null);
    return full;
  });
  // Tout de suite à l'écran, en attendant le calcul du cœur.
  for (let i = 0; i < values.length; i++) {
    for (let j = 0; j < width; j++) {
      const td = cases[r + i]?.[c + j];
      if (td) td.firstChild.textContent = values[i][j] ?? "";
    }
  }
  return save([{ kind: "writeCells", sheet: state.sheet, topLeft: cellName(r, c), rows: values }], () =>
    p.r2 - p.r1 + 1 <= 2000 ? [restoreRange(p)] : null);
}

async function clearSelection() {
  const p = range();
  const empty = [...state.cells.values()].every((x) => {
    const q = readCell(x.a);
    return !x.in || q.r < p.r1 || q.r > p.r2 || q.c < p.c1 || q.c > p.c2;
  });
  if (empty) return;
  // Remettre plus de 10 000 cellules d'un coup : trop pour une écriture.
  const small = (p.r2 - p.r1 + 1) * (p.c2 - p.c1 + 1) <= 10000;
  await save([{ kind: "clearCells", sheet: state.sheet, range: rangeText(p) }], () =>
    small ? [restoreRange(p)] : null);
}

async function undoLast() {
  const edits = state.undo.pop();
  if (!edits) {
    message("Nothing to undo.");
    return;
  }
  // Une remise qui échoue (la feuille a changé de forme) est oubliée.
  await save(edits);
}

async function formatValue(format) {
  if (isCsv()) {
    message("A .csv keeps values only: use “Save as workbook” for formatting.", true);
    return;
  }
  await save([{ kind: "formatCells", sheet: state.sheet, ranges: [rangeText(range())], format }]);
}

function toggle(key, f) {
  const s = styleOf(cellAt(state.active.r, state.active.c));
  formatValue({ [f]: !s[key] });
}

// ---- Ce qu'un agent a changé -----------------------------------------------------
//
// sheet_view donne, depuis la révision vue, chaque cellule qu'un agent a
// changée (et que l'utilisateur n'a pas retouchée) : sa feuille, son
// adresse, son contenu d'avant. Défaire = réécrire le contenu d'avant.

const changes = () => state.data?.changes || [];
const changesHere = () => changes().filter((x) => x.sheet === state.sheet);
const changeAt = (r, c) => changesHere().find((x) => x.cell === cellName(r, c));

function undoEdits(x) {
  return { kind: "writeCells", sheet: x.sheet, topLeft: x.cell, rows: [[x.before ?? null]] };
}

async function undoChange(x) {
  await save([undoEdits(x)]);
}

async function undoAll() {
  // Une feuille que l'agent a retirée ou renommée ne se remet pas ici.
  const all = changes().filter((x) => state.data.sheets.includes(x.sheet));
  if (!all.length) return;
  const ok = await save(all.map(undoEdits));
  if (!ok) return;
  if (changes().length >= 2000) message("The first 2,000 changes were undone: Undo all again for the rest.");
  else message(`${all.length} change${all.length === 1 ? "" : "s"} undone.`);
}

async function keepAll() {
  if (!state.data) return;
  state.seen = state.data.revision;
  state.change = -1;
  await keep(SETTINGS.seen(state.current), state.seen);
  await load();
}

function goToChange(step) {
  const list = changes();
  if (!list.length) return;
  state.change = (state.change + step + list.length) % list.length;
  const x = list[state.change];
  const q = readCell(x.cell);
  if (x.sheet !== state.sheet) {
    switchSheet(x.sheet).then(() => choose(q.r, q.c));
  } else {
    choose(q.r, q.c);
  }
}

function reviewBar() {
  const list = changes();
  ui.review.textContent = "";
  ui.review.classList.toggle("is-hidden", !list.length);
  if (!list.length) return;
  const here = changeAt(state.active.r, state.active.c);
  ui.review.appendChild(el("span", "review-dot"));
  const text = el("span", "review-text");
  if (here) {
    const before = here.before == null || here.before === "" ? "empty" : `“${here.before}”`;
    text.textContent = `${here.cell} was ${before} before the agent (${timeAgo(here.at)})`;
  } else {
    const sheets = new Set(list.map((x) => x.sheet)).size;
    text.textContent = `An agent changed ${list.length} cell${list.length === 1 ? "" : "s"}${
      sheets > 1 ? ` in ${sheets} sheets` : ""
    }`;
  }
  ui.review.appendChild(text);
  const nav = el("span", "review-nav");
  for (const [t, step, title] of [["‹", -1, "Previous change"], ["›", 1, "Next change"]]) {
    const b = el("button", "hb-btn quiet review-arrow", t);
    b.title = title;
    b.addEventListener("click", () => goToChange(step));
    nav.appendChild(b);
  }
  ui.review.appendChild(nav);
  if (here) {
    const b = el("button", "hb-btn quiet", "Undo this");
    b.addEventListener("click", () => undoChange(here));
    ui.review.appendChild(b);
  }
  const all = el("button", "hb-btn quiet", "Undo all");
  all.addEventListener("click", undoAll);
  ui.review.appendChild(all);
  const kept = el("button", "hb-btn primary", "Keep all");
  kept.addEventListener("click", keepAll);
  ui.review.appendChild(kept);
}

// ---- La grille ------------------------------------------------------------------------

function renderWorkbook(error) {
  const open = !!state.current;
  ui.empty.classList.toggle("is-hidden", open);
  if (!(open)) $("app").classList.remove("opened");
  ui.table.classList.toggle("is-hidden", !open);
  if (!open) return;
  const t = tables.get(state.current);
  ui.title.textContent = t ? t.name : nameOf(state.current);
  ui.path.textContent = state.current;
  ui.asWorkbook.classList.toggle("is-hidden", !isCsv());
  ui.tools.classList.toggle("off", isCsv() || !!state.data?.readOnly);
  ui.reading.classList.toggle("is-hidden", !state.data?.readOnly);
  if (state.data?.readOnly) ui.reading.textContent = readOnly();
  if (error || !state.data) {
    cases = [];
    ui.zone.textContent = "";
    ui.zone.appendChild(el("div", error ? "loading error" : "loading", error || "Loading…"));
    ui.tabs.textContent = "";
    reviewBar();
    return;
  }
  drawTabs();
  drawGrid();
  reviewBar();
  paintSelection();
}

function drawTabs() {
  ui.tabs.textContent = "";
  const bySheet = new Map();
  for (const x of changes()) bySheet.set(x.sheet, (bySheet.get(x.sheet) || 0) + 1);
  for (const name of state.data.sheets) {
    const b = el("button", `tab${name === state.sheet ? " is-active" : ""}`);
    b.type = "button";
    b.appendChild(el("span", "", name));
    if (bySheet.get(name)) b.appendChild(el("span", "tab-dot"));
    b.addEventListener("click", () => {
      if (name === state.sheet) sheetMenu(name, b);
      else switchSheet(name);
    });
    b.addEventListener("dblclick", () => renameSheet(name, b));
    b.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      sheetMenu(name, b);
    });
    ui.tabs.appendChild(b);
  }
  ui.addSheetButton.classList.toggle("is-hidden", isCsv());
}

async function switchSheet(name) {
  if (state.edition) await commitEdit();
  state.sheet = name;
  state.rowsMin = 0;
  state.colsMin = 0;
  state.active = { r: 1, c: 1 };
  state.end = { r: 1, c: 1 };
  keep(SETTINGS.sheet(state.current), name);
  await load();
  reportContext();
}

function drawGrid() {
  const d = state.data;
  const { rows, cols } = dimensions();
  const scrolling = { top: ui.zone.scrollTop, left: ui.zone.scrollLeft };
  // Un <table> mis en blocs et en lignes flex (tables.css) : sous Servo, une
  // case de tableau ne sert pas de repère au sticky (en-têtes, volets figés)
  // ni à un enfant en position: absolute. Les largeurs vont donc sur chaque
  // case, et non sur un <colgroup>.
  const table = el("table", "grid");
  const widths = [44];
  let totalWidth = 44;
  for (let c = 1; c <= cols; c++) {
    const w = Number(d.widths?.[letter(c)]) || WIDTH;
    widths.push(w);
    totalWidth += w;
  }
  const width = (x, c) => (x.style.width = `${widths[c]}px`);
  table.style.width = `${totalWidth}px`;

  const thead = el("thead");
  const tr = el("tr");
  const corner = el("th", "corner");
  width(corner, 0);
  corner.addEventListener("mousedown", (e) => {
    e.preventDefault();
    selectRange({ r: 1, c: 1 }, { r: rows, c: cols });
  });
  tr.appendChild(corner);
  colHeaders = [null];
  for (let c = 1; c <= cols; c++) {
    const th = el("th", "letter", letter(c));
    width(th, c);
    th.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const p = range();
      if (e.button === 0 && p.r1 === 1 && p.r2 === rows && p.c1 === c && p.c2 === c && !e.shiftKey) {
        columnMenu(c, th);
        return;
      }
      if (e.shiftKey) selectRange({ r: 1, c: state.active.c }, { r: rows, c });
      else selectRange({ r: 1, c }, { r: rows, c });
    });
    th.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      columnMenu(c, th);
    });
    colHeaders.push(th);
    tr.appendChild(th);
  }
  thead.appendChild(tr);
  table.appendChild(thead);

  const tbody = el("tbody");
  cases = [null];
  rowHeaders = [null];
  for (let r = 1; r <= rows; r++) {
    const row = el("tr");
    const th = el("th", "row-number", String(r));
    width(th, 0);
    th.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const p = range();
      if (e.button === 0 && p.c1 === 1 && p.c2 === cols && p.r1 === r && p.r2 === r && !e.shiftKey) {
        rowMenu(r, th);
        return;
      }
      if (e.shiftKey) selectRange({ r: state.active.r, c: 1 }, { r, c: cols });
      else selectRange({ r, c: 1 }, { r, c: cols });
    });
    th.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      rowMenu(r, th);
    });
    rowHeaders.push(th);
    row.appendChild(th);
    const line = [null];
    for (let c = 1; c <= cols; c++) {
      const td = el("td", "cell");
      width(td, c);
      td.appendChild(el("div", "v"));
      paintCell(td, r, c);
      td.dataset.r = r;
      td.dataset.c = c;
      line.push(td);
      row.appendChild(td);
    }
    cases.push(line);
    tbody.appendChild(row);
  }
  table.appendChild(tbody);
  ui.zone.textContent = "";
  ui.zone.appendChild(table);
  ui.zone.scrollTop = scrolling.top;
  ui.zone.scrollLeft = scrolling.left;
  freeze();
}

/** Le contenu et l'apparence d'une case, d'après la cellule du cœur. */
function paintCell(td, r, c) {
  const cell = cellAt(r, c);
  const s = styleOf(cell);
  const v = td.firstChild;
  v.textContent = cell?.v ?? "";
  let className = "cell";
  if (cell?.t === "n") className += " number";
  else if (cell?.t === "b") className += " boolean";
  else if (cell?.t === "e") className += " error";
  if (s.b) className += " bold";
  if (s.i) className += " italic";
  if (s.wrap) className += " back";
  if (s.h) className += ` h-${s.h}`;
  if (changeAt(r, c)) className += " agent";
  td.className = className;
  const deco = [s.u ? "underline" : "", s.x ? "line-through" : ""].filter(Boolean).join(" ");
  v.style.textDecoration = deco || "";
  const background = s.fill && brightness(s.fill) != null ? s.fill : "";
  td.style.backgroundColor = background; // sans effacer le coin « agent » (background-image)
  let color = s.color && brightness(s.color) != null && brightness(s.color) > 0.3 ? s.color : "";
  if (background && brightness(background) > 0.6) color = s.color && brightness(s.color) < 0.5 ? s.color : "#1B1C22";
  v.style.color = color;
  const x = changeAt(r, c);
  td.title = x ? `Agent · ${timeAgo(x.at)} · was ${x.before == null || x.before === "" ? "empty" : `“${x.before}”`}` : "";
}

/** Les lignes et colonnes figées restent en haut et à gauche au défilement. */
function freeze() {
  const d = state.data;
  const fr = Math.min(d.frozenRows || 0, cases.length - 1);
  const fc = Math.min(d.frozenColumns || 0, (cases[1]?.length || 1) - 1);
  if (!fr && !fc) return;
  const head = ui.zone.querySelector("thead tr");
  let top = head ? head.getBoundingClientRect().height : HEIGHT;
  for (let r = 1; r <= fr; r++) {
    const h = rowHeaders[r].getBoundingClientRect().height;
    // La ligne entière colle en haut (une case collante resterait prise
    // dans sa ligne) ; ses cases prennent le fond.
    const row = rowHeaders[r].parentElement;
    row.style.top = `${top}px`;
    row.classList.add("frozen-row");
    for (const x of [rowHeaders[r], ...cases[r].slice(1)]) x.classList.add("frozen-r");
    top += h;
  }
  if (fr) for (const x of [rowHeaders[fr], ...cases[fr].slice(1)]) x.classList.add("frozen-edge-r");
  let left = 44;
  for (let c = 1; c <= fc; c++) {
    const w = colHeaders[c].getBoundingClientRect().width;
    for (let r = 1; r < cases.length; r++) {
      cases[r][c].style.left = `${left}px`;
      cases[r][c].classList.add("frozen-c");
      if (c === fc) cases[r][c].classList.add("frozen-edge-c");
    }
    colHeaders[c].style.left = `${left}px`;
    colHeaders[c].classList.add("frozen-c");
    left += w;
  }
}

/** Marque la sélection, met à jour la barre de formule et le statut. */
function paintSelection() {
  if (!cases.length) return;
  for (const td of ui.zone.querySelectorAll(".chosen, .active")) td.classList.remove("chosen", "active");
  for (const th of ui.zone.querySelectorAll("th.inside")) th.classList.remove("inside");
  const p = range();
  const { rows, cols } = dimensions();
  for (let r = p.r1; r <= Math.min(p.r2, rows); r++) {
    rowHeaders[r]?.classList.add("inside");
    for (let c = p.c1; c <= Math.min(p.c2, cols); c++) cases[r]?.[c]?.classList.add("chosen");
  }
  for (let c = p.c1; c <= Math.min(p.c2, cols); c++) colHeaders[c]?.classList.add("inside");
  const td = cases[state.active.r]?.[state.active.c];
  if (td) td.classList.add("active");
  ui.address.textContent = rangeText(p);
  const cell = cellAt(state.active.r, state.active.c);
  if (!state.edition || !state.edition.bar) ui.input.value = cell?.in ?? "";
  const s = styleOf(cell);
  for (const b of ui.tools.querySelectorAll("[data-f]")) {
    const key = { bold: "b", italic: "i", underline: "u", strike: "x", wrap: "wrap" }[b.dataset.f];
    b.classList.toggle("lit", !!s[key]);
  }
  for (const b of ui.tools.querySelectorAll("[data-h]")) b.classList.toggle("lit", s.h === b.dataset.h);
  const fmt = FORMATS.find((f) => f[0] === (s.fmt || "general"));
  ui.formatName.textContent = fmt ? fmt[1].replace(", 2 decimals", "") : "Custom";
  status();
  reviewBar();
}

/** En bas à droite : somme, moyenne et nombre des cellules choisies. */
function status() {
  const p = range();
  ui.status.textContent = "";
  if (p.r1 === p.r2 && p.c1 === p.c2) return;
  let n = 0;
  let numbers = 0;
  let sum = 0;
  let readable = true;
  for (const cell of state.cells.values()) {
    const q = readCell(cell.a);
    if (!cell.in || q.r < p.r1 || q.r > p.r2 || q.c < p.c1 || q.c > p.c2) continue;
    n++;
    if (cell.t !== "n") continue;
    if (typeof cell.n !== "number") readable = false;
    else {
      numbers++;
      sum += cell.n;
    }
  }
  if (!n) return;
  const f = (x) => x.toLocaleString("en", { maximumFractionDigits: 6 });
  const pieces = [];
  if (numbers && readable) pieces.push(`Sum ${f(sum)}`, `Average ${f(sum / numbers)}`);
  pieces.push(`Count ${n}`);
  ui.status.textContent = pieces.join(" · ");
}

// ---- Choisir, éditer ----------------------------------------------------------------

function view(r, c) {
  const td = cases[r]?.[c];
  if (!td) return;
  const z = ui.zone.getBoundingClientRect();
  const b = td.getBoundingClientRect();
  const head = HEIGHT + 2;
  if (b.top < z.top + head) ui.zone.scrollTop -= z.top + head - b.top;
  else if (b.bottom > z.bottom) ui.zone.scrollTop += b.bottom - z.bottom;
  if (b.left < z.left + 44) ui.zone.scrollLeft -= z.left + 44 - b.left;
  else if (b.right > z.right) ui.zone.scrollLeft += b.right - z.right;
}

function choose(r, c, extend = false) {
  const { rows, cols } = dimensions();
  r = Math.max(1, r);
  c = Math.max(1, c);
  // Au-delà de ce qui est dessiné : on demande plus de lignes ou de colonnes.
  if (r > rows || c > cols) {
    state.rowsMin = Math.max(state.rowsMin, r + 30);
    state.colsMin = Math.max(state.colsMin, c + 4);
    load().then(() => view(r, c));
  }
  if (extend) state.end = { r, c };
  else {
    state.active = { r, c };
    state.end = { r, c };
  }
  paintSelection();
  view(extend ? r : state.active.r, extend ? c : state.active.c);
  reportContextSoon();
}

function selectRange(a, b) {
  state.active = a;
  state.end = b;
  paintSelection();
  reportContextSoon();
}

function startEdit(start = null, bar = false) {
  if (!state.data) return;
  if (state.data.readOnly) {
    message(readOnly(), true);
    if (bar) ui.input.blur();
    return;
  }
  const { r, c } = state.active;
  state.end = { r, c };
  paintSelection();
  if (bar) {
    state.edition = { r, c, field: ui.input, bar: true };
    return;
  }
  const td = cases[r]?.[c];
  if (!td) return;
  const cell = cellAt(r, c);
  const field = el("input", "editor");
  field.type = "text";
  field.spellcheck = false;
  field.value = start != null ? start : cell?.in ?? "";
  td.classList.add("edition");
  td.appendChild(field);
  state.edition = { r, c, field, bar: false };
  ui.input.value = field.value;
  field.addEventListener("input", () => (ui.input.value = field.value));
  field.addEventListener("keydown", editKeys);
  field.addEventListener("blur", () => setTimeout(() => {
    if (state.edition && state.edition.field === field && document.activeElement !== ui.input) commitEdit();
  }, 0));
  field.focus();
  const n = field.value.length;
  field.setSelectionRange(n, n);
}

function editKeys(e) {
  if (e.key === "Enter") {
    e.preventDefault();
    commitEdit(e.shiftKey ? -1 : 1, "row");
  } else if (e.key === "Tab") {
    e.preventDefault();
    commitEdit(e.shiftKey ? -1 : 1, "col");
  } else if (e.key === "Escape") {
    e.preventDefault();
    cancelEdit();
  }
}

function finishEdit() {
  const ed = state.edition;
  state.edition = null;
  if (ed && !ed.bar) {
    ed.field.remove();
    cases[ed.r]?.[ed.c]?.classList.remove("edition");
  }
  return ed;
}

function cancelEdit() {
  const ed = finishEdit();
  if (!ed) return;
  ui.input.value = cellAt(ed.r, ed.c)?.in ?? "";
  if (ed.bar) ui.input.blur();
  ui.zone.focus();
}

async function commitEdit(step = 0, direction = "row") {
  const ed = state.edition;
  if (!ed) return;
  const text = ed.field.value;
  finishEdit();
  ui.zone.focus();
  const before = cellAt(ed.r, ed.c)?.in ?? "";
  if (step) choose(direction === "row" ? ed.r + step : ed.r, direction === "col" ? ed.c + step : ed.c);
  if (text === before) return;
  if (isCsv() && text.startsWith("=")) {
    message("A .csv keeps values only: use “Save as workbook” for formulas.", true);
    return;
  }
  await write(ed.r, ed.c, [[text]]);
}

// La grille : souris.
ui.zone.addEventListener("mousedown", (e) => {
  const td = e.target.closest("td.cell");
  if (!td || e.button !== 0) return;
  if (state.edition && !state.edition.bar && td.contains(state.edition.field)) return;
  e.preventDefault();
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  // Une formule en cours : un clic ajoute l'adresse de la case.
  const ed = state.edition;
  if (ed && ed.field.value.startsWith("=") && /[=(,+\-*/:]$/.test(ed.field.value)) {
    ed.field.value += cellName(r, c);
    if (!ed.bar) ui.input.value = ed.field.value;
    ed.field.focus();
    return;
  }
  if (ed) commitEdit();
  ui.zone.focus();
  choose(r, c, e.shiftKey);
  state.dragging = true;
});
ui.zone.addEventListener("mouseover", (e) => {
  if (!state.dragging) return;
  const td = e.target.closest("td.cell");
  if (!td) return;
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  if (r === state.end.r && c === state.end.c) return;
  state.end = { r, c };
  paintSelection();
});
document.addEventListener("mouseup", () => {
  if (state.dragging) {
    state.dragging = false;
    reportContextSoon();
  }
});
ui.zone.addEventListener("dblclick", (e) => {
  const td = e.target.closest("td.cell");
  if (!td) return;
  choose(Number(td.dataset.r), Number(td.dataset.c));
  startEdit();
});
// Plus bas : plus de lignes.
ui.zone.addEventListener("scroll", () => {
  const z = ui.zone;
  if (state.busy || !state.data) return;
  const { rows, cols } = dimensions();
  if (z.scrollTop + z.clientHeight > z.scrollHeight - 300 && rows < 2000) {
    state.rowsMin = rows + 60;
    load();
  } else if (z.scrollLeft + z.clientWidth > z.scrollWidth - 200 && cols < 200) {
    state.colsMin = cols + 6;
    load();
  }
});

// La barre de formule.
ui.input.addEventListener("focus", () => {
  if (!state.data) return;
  if (state.edition && !state.edition.bar) {
    // On passe de la case à la barre : même texte, même édition.
    const text = state.edition.field.value;
    finishEdit();
    ui.input.value = text;
  }
  if (!state.edition) startEdit(null, true);
});
ui.input.addEventListener("keydown", (e) => {
  if (!state.edition) startEdit(null, true);
  editKeys(e);
});
ui.input.addEventListener("blur", () => setTimeout(() => {
  if (state.edition && state.edition.bar && document.activeElement !== ui.input) commitEdit();
}, 0));

// Le clavier, hors édition.
document.addEventListener("keydown", (e) => {
  const target = e.target;
  const ctrl = e.ctrlKey || e.metaKey;
  if (ctrl && e.key.toLowerCase() === "n" && !e.shiftKey) {
    e.preventDefault();
    showCreate();
    return;
  }
  if (e.key === "Escape" && !ui.menu.classList.contains("is-hidden")) {
    closeMenu();
    return;
  }
  if (!state.data || state.edition) return;
  if (target && target !== ui.zone && target !== document.body && /INPUT|TEXTAREA|BUTTON/.test(target.tagName)) return;
  const { r, c } = state.active;
  const f = state.end;
  const arrows = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };
  if (arrows[e.key]) {
    e.preventDefault();
    const [dr, dc] = arrows[e.key];
    if (e.shiftKey) choose(f.r + dr, f.c + dc, true);
    else choose(r + dr, c + dc);
  } else if (e.key === "Tab") {
    e.preventDefault();
    choose(r, c + (e.shiftKey ? -1 : 1));
  } else if (e.key === "Enter" || e.key === "F2") {
    e.preventDefault();
    startEdit();
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    clearSelection();
  } else if (ctrl && e.key.toLowerCase() === "z") {
    e.preventDefault();
    undoLast();
  } else if (ctrl && e.key.toLowerCase() === "b") {
    e.preventDefault();
    toggle("b", "bold");
  } else if (ctrl && e.key.toLowerCase() === "i") {
    e.preventDefault();
    toggle("i", "italic");
  } else if (ctrl && e.key.toLowerCase() === "u") {
    e.preventDefault();
    toggle("u", "underline");
  } else if (ctrl && e.key.toLowerCase() === "a") {
    e.preventDefault();
    const { rows, cols } = dimensions();
    selectRange({ r: 1, c: 1 }, { r: rows, c: cols });
  } else if (e.key.length === 1 && !ctrl && !e.altKey) {
    // Taper remplace le contenu : la touche est passée tout de suite (sous
    // Servo, le champ ne la recevrait pas).
    e.preventDefault();
    startEdit(e.key);
  }
});

// Copier, couper, coller : du texte séparé par des tabulations (Excel, Sheets).
function selectionText(p, field = "v") {
  const rows = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const l = [];
    for (let c = p.c1; c <= p.c2; c++) l.push(cellAt(r, c)?.[field] ?? "");
    rows.push(l.join("\t"));
  }
  return rows.join("\n");
}
document.addEventListener("copy", (e) => {
  if (!state.data || state.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  e.preventDefault();
  e.clipboardData.setData("text/plain", selectionText(range()));
});
document.addEventListener("cut", (e) => {
  if (!state.data || state.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  e.preventDefault();
  e.clipboardData.setData("text/plain", selectionText(range()));
  clearSelection();
});
document.addEventListener("paste", (e) => {
  if (!state.data || state.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  const text = e.clipboardData?.getData("text/plain");
  if (!text) return;
  e.preventDefault();
  const rows = text.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n").map((l) => l.split("\t"));
  if (rows.length * Math.max(...rows.map((l) => l.length)) > 10000) {
    message("Paste at most 10,000 cells at once.", true);
    return;
  }
  const p = range();
  write(p.r1, p.c1, rows);
});

// ---- Barre d'outils, menus ---------------------------------------------------------

function closeMenu() {
  ui.menu.classList.add("is-hidden");
  ui.menu.textContent = "";
}

function openMenu(anchor, fillIn) {
  ui.menu.textContent = "";
  ui.menu.className = "menu";
  fillIn(ui.menu);
  ui.menu.classList.remove("is-hidden");
  const b = anchor.getBoundingClientRect();
  const m = ui.menu.getBoundingClientRect();
  ui.menu.style.left = `${Math.max(8, Math.min(b.left, window.innerWidth - m.width - 8))}px`;
  const bottom = b.bottom + 4;
  ui.menu.style.top = `${bottom + m.height > window.innerHeight - 8 ? Math.max(8, b.top - m.height - 4) : bottom}px`;
}

function article(menu, text, action, className = "", hint = "") {
  const b = el("button", `menu-item ${className}`);
  b.type = "button";
  b.appendChild(el("span", "", text));
  if (hint) b.appendChild(el("span", "hint", hint));
  b.addEventListener("click", () => {
    closeMenu();
    action();
  });
  menu.appendChild(b);
}
const line = (menu) => menu.appendChild(el("div", "menu-line"));
const menuTitle = (menu, t) => menu.appendChild(el("div", "menu-title", t));

function structure(edit) {
  if (isCsv() && /Sheet$/.test(edit.kind)) {
    message("A .csv holds one sheet: use “Save as workbook”.", true);
    return;
  }
  // Les adresses changent : ce que Ctrl+Z remettrait ne tombe plus juste.
  if (edit.kind !== "setColumnWidths" && edit.kind !== "setSheetSettings") state.undo = [];
  return save([edit]);
}

function columnMenu(c, anchor) {
  const p = range();
  const [a, b] = p.r1 === 1 && p.c1 <= c && c <= p.c2 ? [p.c1, p.c2] : [c, c];
  const n = b - a + 1;
  const name = a === b ? letter(a) : `${letter(a)}:${letter(b)}`;
  openMenu(anchor, (menu) => {
    menuTitle(menu, `Column${n > 1 ? "s" : ""} ${name}`);
    article(menu, `Insert ${n} left`, () =>
      structure({ kind: "insertColumns", sheet: state.sheet, besideColumn: letter(a), side: "left", count: n }));
    article(menu, `Insert ${n} right`, () =>
      structure({ kind: "insertColumns", sheet: state.sheet, besideColumn: letter(b), side: "right", count: n }));
    line(menu);
    for (const [t, w] of [["Narrow", 60], ["Normal", WIDTH], ["Wide", 160], ["Extra wide", 260]]) {
      article(menu, `Width: ${t}`, () =>
        structure({ kind: "setColumnWidths", sheet: state.sheet, columns: `${letter(a)}:${letter(b)}`, widthInPixels: w }));
    }
    line(menu);
    article(menu, `Freeze up to ${letter(b)}`, () =>
      structure({ kind: "setSheetSettings", sheet: state.sheet, lastFrozenColumn: letter(b) }));
    line(menu);
    article(menu, `Delete column${n > 1 ? "s" : ""} ${name}`, () =>
      structure({ kind: "deleteColumns", sheet: state.sheet, columns: `${letter(a)}:${letter(b)}` }), "danger");
  });
}

function rowMenu(r, anchor) {
  const p = range();
  const [a, b] = p.c1 === 1 && p.r1 <= r && r <= p.r2 ? [p.r1, p.r2] : [r, r];
  const n = b - a + 1;
  const name = a === b ? `${a}` : `${a}:${b}`;
  openMenu(anchor, (menu) => {
    menuTitle(menu, `Row${n > 1 ? "s" : ""} ${name}`);
    article(menu, `Insert ${n} above`, () =>
      structure({ kind: "insertRows", sheet: state.sheet, besideRow: a, side: "above", count: n }));
    article(menu, `Insert ${n} below`, () =>
      structure({ kind: "insertRows", sheet: state.sheet, besideRow: b, side: "below", count: n }));
    line(menu);
    article(menu, `Freeze up to row ${b}`, () =>
      structure({ kind: "setSheetSettings", sheet: state.sheet, lastFrozenRow: b }));
    line(menu);
    article(menu, `Delete row${n > 1 ? "s" : ""} ${name}`, () =>
      structure({ kind: "deleteRows", sheet: state.sheet, rows: `${a}:${b}` }), "danger");
  });
}

function sheetMenu(name, anchor) {
  openMenu(anchor, (menu) => {
    menuTitle(menu, name);
    article(menu, "Rename", () => renameSheet(name, anchor));
    if (state.data.sheets.length > 1) {
      line(menu);
      article(menu, "Delete sheet", () => deleteSheet(name), "danger");
    }
  });
}

let armedSheet = { name: null, t: 0 };
function deleteSheet(name) {
  // Deux fois : pas de boîte de dialogue sous Servo.
  if (armedSheet.name !== name || Date.now() - armedSheet.t > 5000) {
    armedSheet = { name, t: Date.now() };
    message(`Delete “${name}” and its cells? Choose Delete sheet again to confirm.`);
    return;
  }
  armedSheet = { name: null, t: 0 };
  const rest = state.data.sheets.find((x) => x !== name);
  state.sheet = rest;
  state.undo = [];
  save([{ kind: "deleteSheet", sheet: name }]);
}

function renameSheet(name, tab) {
  if (isCsv()) return;
  const field = el("input", "tab-field");
  field.value = name;
  state.renamed = true;
  tab.replaceWith(field);
  field.focus();
  field.select();
  let finished = false;
  const finish = async (keepName) => {
    if (finished) return;
    finished = true;
    state.renamed = false;
    const fresh = field.value.trim();
    if (keepName && fresh && fresh !== name) {
      state.undo = [];
      const ok = await save([{ kind: "renameSheet", sheet: name, name: fresh }]);
      if (ok && state.sheet === name) {
        state.sheet = fresh;
        keep(SETTINGS.sheet(state.current), fresh);
        await load();
      }
    }
    drawTabs();
  };
  field.addEventListener("keydown", (e) => {
    if (e.key === "Enter") finish(true);
    if (e.key === "Escape") finish(false);
  });
  field.addEventListener("blur", () => finish(true));
}

async function addSheet() {
  if (!state.data || isCsv()) return;
  let n = state.data.sheets.length + 1;
  const taken = new Set(state.data.sheets.map((x) => x.toLowerCase()));
  while (taken.has(`sheet${n}`)) n++;
  const name = `Sheet${n}`;
  const ok = await save([{ kind: "addSheet", name: name }]);
  if (ok) await switchSheet(name);
}

function colorMenu(anchor, list, key) {
  openMenu(anchor, (menu) => {
    menu.classList.add("narrow");
    const grid = el("div", "chips");
    for (const [hex, name] of list) {
      const b = el("button", `chip${hex ? "" : " none"}`);
      b.type = "button";
      b.title = name;
      if (hex) b.style.background = hex;
      b.addEventListener("click", () => {
        closeMenu();
        formatValue({ [key]: hex });
      });
      grid.appendChild(b);
    }
    menu.appendChild(grid);
  });
}

function menuFormat(anchor) {
  openMenu(anchor, (menu) => {
    for (const [fmt, name, example] of FORMATS) {
      article(menu, name, () => formatValue({ numberFormat: fmt }), "", example);
    }
  });
}

function freezeMenu(anchor) {
  const { r, c } = state.active;
  const d = state.data;
  openMenu(anchor, (menu) => {
    menuTitle(menu, "Rows");
    for (const [t, n] of [["No rows", 0], ["1 row", 1], ["2 rows", 2], [`Up to row ${r}`, r]]) {
      article(menu, t, () => structure({ kind: "setSheetSettings", sheet: state.sheet, lastFrozenRow: n }),
        d.frozenRows === n ? "checked" : "");
    }
    line(menu);
    menuTitle(menu, "Columns");
    for (const [t, n] of [["No columns", 0], ["1 column", 1], [`Up to ${letter(c)}`, c]]) {
      article(menu, t, () => structure({ kind: "setSheetSettings", sheet: state.sheet, lastFrozenColumn: n ? letter(n) : "" }),
        d.frozenColumns === n ? "checked" : "");
    }
  });
}

ui.tools.addEventListener("mousedown", (e) => e.preventDefault());
ui.tools.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b || !state.data) return;
  if (b.dataset.f) {
    const key = { bold: "b", italic: "i", underline: "u", strike: "x", wrap: "wrap" }[b.dataset.f];
    toggle(key, b.dataset.f);
  } else if (b.dataset.h) {
    const s = styleOf(cellAt(state.active.r, state.active.c));
    formatValue({ horizontal: s.h === b.dataset.h ? "general" : b.dataset.h });
  } else if (b.dataset.fmt) {
    formatValue({ numberFormat: b.dataset.fmt });
  } else if (b.dataset.menu === "color") {
    colorMenu(b, COLORS, "textColor");
  } else if (b.dataset.menu === "background") {
    colorMenu(b, BACKGROUNDS, "fillColor");
  } else if (b.dataset.menu === "format") {
    menuFormat(b);
  } else if (b.dataset.menu === "freeze") {
    freezeMenu(b);
  }
});

document.addEventListener("mousedown", (e) => {
  if (ui.menu.classList.contains("is-hidden") || ui.menu.contains(e.target)) return;
  if (e.target.closest("th, .tool, .tab")) return;
  closeMenu();
});

// ---- Ce que l'utilisateur regarde, pour Hubio ----------------------------------------
//
// Le classeur ouvert, sa feuille et la plage choisie (avec ses valeurs) :
// Hubio, ouvert par-dessus (Super+K), les montre en pastille et les joint à
// la demande. Dit au cœur quand ça change.

let reportedContext = "";

function currentSelection() {
  if (!state.data) return "";
  const p = range();
  const { rows, cols } = dimensions();
  const q = { r1: p.r1, c1: p.c1, r2: Math.min(p.r2, rows), c2: Math.min(p.c2, cols) };
  const where = `${state.sheet}!${rangeText(p)}`;
  if (q.r1 === q.r2 && q.c1 === q.c2) {
    const cell = cellAt(q.r1, q.c1);
    if (!cell?.in) return `${where} (empty)`;
    return cell.in.startsWith("=") ? `${where} = ${cell.v}  (formula ${cell.in})` : `${where}: ${cell.v}`;
  }
  // Une colonne ou une ligne entière : seulement la partie remplie.
  const filled = parseRange(state.data.filledRange);
  if (filled) {
    q.r2 = Math.min(q.r2, filled.r2);
    q.c2 = Math.min(q.c2, filled.c2);
  }
  if (q.r2 < q.r1 || q.c2 < q.c1) return `${where} (empty)`;
  return `${where}, from ${cellName(q.r1, q.c1)}, tab-separated:\n${selectionText(q)}`;
}

function reportContext() {
  const path = state.current;
  const ctx = path
    ? {
        path,
        title: nameOf(path),
        selection: Array.from(currentSelection()).slice(0, 8001).join("") || undefined,
      }
    : null;
  const key = JSON.stringify(ctx);
  if (key === reportedContext) return;
  reportedContext = key;
  (ctx ? hubio.context.set(ctx) : hubio.context.clear()).catch((e) => {
    reportedContext = "";
    console.log(`Tables: context not sent (${e.message})`);
  });
}

let contextTimer = 0;
function reportContextSoon() {
  clearTimeout(contextTimer);
  contextTimer = setTimeout(reportContext, 120);
}
window.addEventListener("focus", () => {
  reportedContext = "";
  reportContext();
});
setInterval(reportContext, 1500);

// ---- Démarrage -------------------------------------------------------------------

async function loop() {
  try {
    await refresh();
  } catch (e) {
    ui.list.textContent = "";
    ui.list.appendChild(el("div", "empty-list", `Tables unreadable: ${e.message}`));
  }
  setTimeout(loop, REFRESH_MS);
}

// La boîte du contenu : l'accueil y centre sa barre d'intention.
let reportedBox = "";
function reportBox() {
  const r = $("main-part").getBoundingClientRect();
  const key = `${Math.round(r.left)}:${Math.round(r.width)}`;
  if (key !== reportedBox && r.width > 0) {
    reportedBox = key;
    hubio.contentBox(r.left + 16, r.width - 32);
  }
}

ui.newTable.addEventListener("click", showCreate);
ui.create.addEventListener("submit", (e) => {
  e.preventDefault();
  const name = ui.name.value;
  ui.create.classList.add("is-hidden");
  create(name);
});
ui.name.addEventListener("keydown", (e) => {
  if (e.key === "Escape") ui.create.classList.add("is-hidden");
});
ui.name.addEventListener("blur", () => setTimeout(() => ui.create.classList.add("is-hidden"), 150));
ui.filter.addEventListener("input", renderList);
ui.filter.addEventListener("focus", () => ui.filter.parentElement.classList.add("focus"));
ui.filter.addEventListener("blur", () => ui.filter.parentElement.classList.remove("focus"));
ui.trash.addEventListener("click", moveToTrash);
ui.asWorkbook.addEventListener("click", asWorkbook);
ui.addSheetButton.addEventListener("click", addSheet);

if (READ_ONLY) document.body.classList.add("only");
if (HUB) document.body.classList.add("in-a-hub");
renderList();
renderWorkbook();
loop();
reportBox();
window.addEventListener("resize", reportBox);
setInterval(reportBox, 2000);

// Little room: the list or what is open, one at a time (tables.css).
$("toList").addEventListener("click", () => $("app").classList.remove("opened"));
