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
const MAX_ROWS = 200_000;
const MAX_AREA = 200_000; // cells asked at once (MAX_VIEW in the core)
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
  ["#FAD4D4", "Red"],
  ["#FBE3B5", "Amber"],
  ["#CFEBD3", "Green"],
  ["#CBE4F8", "Blue"],
  ["#DADDFF", "Periwinkle"],
  ["#E8DBFC", "Violet"],
  ["#E3E4E8", "Gray"],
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
  path: $("path"), zone: $("zone"), trash: $("trash"),
  message: $("message"), newTable: $("newTable"), create: $("create"), name: $("name"),
  menu: $("menu"), tools: $("tools"), address: $("address"), input: $("input"), review: $("review"),
  tabs: $("tabs"), addSheetButton: $("addSheetButton"), status: $("status"), asWorkbook: $("asWorkbook"),
  formatName: $("formatName"), reading: $("reading"),
};

/** The list, folded while a workbook is open (hubio://theme/pane.js). */
const pane = hubioPane({
  app: $("app"), toggles: [$("paneToggle")], more: $("more"), menu: $("moreMenu"), onchange: () => reportBox(),
});
let paneOpen = false;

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
  dirty: false, // the page shows something the core has not confirmed
  moving: false, // rows, columns or a sheet's name are changing
  edition: null, // { r, c, field, bar, typed, point }
  rowsMin: 0, // lignes et colonnes demandées en plus (en défilant)
  colsMin: 0,
  change: -1, // le changement montré par ‹ ›
  busy: false, // une écriture est en route
  undo: [], // what Ctrl+Z takes back: { sheet, range, edits }
  redo: [], // and what Ctrl+Y does again
  changed: new Map(), // address → what an agent changed there, on this sheet
  stale: false, // the grid is to be drawn again once the edit is over
  tabFrom: null, // the column a row of Tabs started from: Enter goes back to it
  clip: null, // the cells copied last, with their formulas and looks
  filling: null, // the corner of the selection is being pulled: { to, along }
  charts: {}, // sheet → { range, grows, kind, hidden }, of this workbook
  renamed: false, // un onglet est en train d'être renommé
};

/** The cells drawn: td[row][column]. Only the rows near what is in sight are
 *  (`showBlocks`), a row that isn't has no entry. */
let cases = [];
let colHeaders = [];
let rowHeaders = [];
/** What the grid was drawn for (its size, its widths), and each cell as painted. */
let drawn = "";
const painted = new Map();

const SETTINGS = {
  last: `last-table/${HUB || "all"}`,
  seen: (path) => `seen-rev/${path}`,
  sheet: (path) => `last-sheet/${path}`,
  charts: (path) => `charts/${path}`,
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
const isDate = (cell) => cell?.t === "n" && /[ymd]/i.test(styleOf(cell).fmt || "") && !/[#0]/.test(styleOf(cell).fmt);
const isCsv = () => state.data?.kind === "csv";
/** What to write for the same cell again. A number shown as a date or a
 *  percentage goes as the number it is: "15 Dec 2026" would come back a text. */
const again = (cell) =>
  cell?.t === "n" && typeof cell.n === "number" && !cell.in?.startsWith("=") ? String(cell.n) : cell?.in ?? null;
/** What a cell holds, for the one who edits it. A .csv has no way to say that a text
 *  is one: the quote the core puts in front of it is not shown. */
const typed = (cell) => (isCsv() ? (cell?.in ?? "").replace(/^'/, "") : cell?.in ?? "");

// Couleurs : une couleur très sombre (le noir d'un fichier Excel) ne se lit
// pas sur le fond sombre de Hubio ; un fond clair demande un texte sombre.
function brightness(hex) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || "");
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

/** The colour of a text: its own if it can be read there, on its fill or on
 *  the theme. "" is the theme's. */
function readable(color, background) {
  const under = background ? brightness(background) : charts.isLight() ? 1 : 0.1;
  const own = brightness(color);
  if (own != null && Math.abs(own - under) > 0.25) return color;
  if (!background) return "";
  return under > 0.5 ? "#1B1C22" : "#F4F4F6";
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
  hubioPane.reveal(ui.list, state.isOpen === false ? null : state.current);
  sayTrail();
}

/** What is open and the others, in the breadcrumb of the home page. */
function sayTrail() {
  // Alone in the tab of a hub: the tab already has its name.
  if (READ_ONLY || !tables.size) return hubio.trail.set({ items: [], add: "New workbook" });
  const items = [...tables.values()].sort((a, b) => a.name.localeCompare(b.name, "en"));
  hubio.trail.set({
    open: state.current,
    title: state.current && (tables.get(state.current)?.name ?? nameOf(state.current)),
    items: items.map((t) => ({ id: t.path, title: t.name })),
    add: "New workbook",
  });
}

// ---- Ouvrir, créer, fermer ---------------------------------------------------------

async function open(path, sheet = null) {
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
  state.redo = [];
  state.stale = false;
  ui.address.textContent = "";
  ui.input.value = "";
  const t = tables.get(path);
  if (t) t.isNew = false;
  keep(SETTINGS.last, path);
  renderList();
  renderWorkbook();
  state.charts = {};
  const [seen, last, charts] = await Promise.all([
    hubio.storage.get(SETTINGS.seen(path), 0).catch(() => 0),
    sheet ? Promise.resolve(sheet) : hubio.storage.get(SETTINGS.sheet(path), null).catch(() => null),
    hubio.storage.get(SETTINGS.charts(path), {}).catch(() => ({})),
  ]);
  if (path !== state.current) return;
  state.seen = Number(seen) || 0;
  state.sheet = last || null;
  state.charts = charts || {};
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
  const rows = Math.min(MAX_ROWS, Math.max(60, (filled ? filled.r2 : 0) + 30, state.rowsMin));
  let cols = Math.min(200, Math.max(12, (filled ? filled.c2 : 0) + 4, state.colsMin));
  // The core refuses a larger area: the empty columns go first.
  if (filled && filled.r2 * cols > MAX_AREA) cols = Math.min(200, filled.c2);
  const l = Math.min(rows, Math.floor(MAX_AREA / cols));
  return `A1:${cellName(l, cols)}`;
}

/** Whether something filled is further than what is shown. */
function cut() {
  const filled = parseRange(state.data?.filledRange);
  const { rows, cols } = dimensions();
  return !!filled && (filled.r2 > rows || filled.c2 > cols);
}

/** What is on screen is not, or no longer, the sheet one would write in:
 *  another one is about to show, or its rows and columns are moving. */
const unsettled = () => !!state.data && (state.data.sheet !== state.sheet || !!state.moving);

let loads = 0;
let lastAsked = "";
/** What the core leaves out: `in` when it is what shows, `n` when `v` reads as it. */
function complete(cells) {
  for (const x of cells) {
    if (x.v == null) continue;
    x.in ??= x.v;
    if (x.t === "n") x.n ??= Number(x.v);
  }
}

/** Reads the sheet shown again. `quiet`: only if its file has changed. */
async function load(quiet = false) {
  const path = state.current;
  if (!path || state.seen === Infinity) return;
  const turn = ++loads;
  try {
    const args = { path, since: Math.max(0, state.seen) };
    if (state.sheet) args.sheet = state.sheet;
    const range = requestedRange();
    if (range) args.range = range;
    // The same question again: the core answers only if the file has changed.
    const asked = JSON.stringify(args);
    if (quiet && !state.stale && !state.dirty && state.data?.stamp && asked === lastAsked) args.known = state.data.stamp;
    const r = await hubio.call("sheet_view", args);
    if (r.same) return;
    complete(r.cells);
    // Another load, or something written meanwhile: this answer is of before.
    if (path !== state.current || turn !== loads || state.busy) return;
    lastAsked = asked;
    revisions.set(path, r.revision);
    // Un classeur recréé au même chemin repart de zéro.
    if (state.seen > r.revision) {
      state.seen = 0;
      return load(quiet);
    }
    if (r.kind === "csv") r.widths = widthsFor(r.cells);
    const otherSheet = state.data && state.data.sheet !== r.sheet;
    state.data = r;
    state.sheet = r.sheet;
    state.dirty = false;
    state.moving = false;
    state.cells = new Map(r.cells.map((x) => [x.a, x]));
    state.styles = r.styles || [];
    r.room = roomFor(r.cells, r.widths);
    if (otherSheet) {
      state.active = { r: 1, c: 1 };
      state.end = { r: 1, c: 1 };
    }
    state.changed = new Map(changesHere().map((x) => [x.cell, x]));
    renderWorkbook();
    // The first answer keeps to the core's own bounds: more fits, maybe.
    if (cut() && requestedRange() !== r.range) load();
  } catch (e) {
    if (path !== state.current || turn !== loads) return;
    state.moving = false;
    // Une feuille disparue (renommée par un agent ?) : la première.
    if (state.sheet && /no sheet|not a sheet|unknown sheet/i.test(e.message)) {
      state.sheet = null;
      return load(quiet);
    }
    state.data = null;
    renderWorkbook(`This table can't be read: ${reason(e)}`);
  }
}

async function create(name, template = null) {
  const clean = name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
  if (!clean) return;
  for (let i = 1; i < 100; i++) {
    const path = `${FOLDER}/${i === 1 ? clean : `${clean} (${i})`}.xlsx`;
    if (tables.has(path)) continue;
    try {
      const sheet = template ? { name: template.sheet, rows: templateRows(template) } : { name: "Sheet1" };
      const made = await hubio.call("sheet_create", { path, sheets: [sheet] });
      // Without its look, it is still the table asked for.
      if (template)
        await hubio.call("sheet_save", { path, base: made.revision, edits: templateEdits(template) }).catch((e) => message(reason(e), true));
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
  // Its field is in the list, which may be folded.
  if (paneOpen && $("app").classList.contains("folded")) close();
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
    ui.trash.textContent = "Click again to move it";
    setTimeout(() => (ui.trash.textContent = "Move to Trash"), 4000);
    return;
  }
  trashArmed = 0;
  ui.trash.textContent = "Move to Trash";
  pane.shut();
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

/** The revision each workbook is at, as far as this page knows. */
const revisions = new Map();
/** What waits to be written: { path, edits, before, entry, done }. */
const writes = [];
let sending = false;
/** Done once all that was sent is written, and read again. */
let written = Promise.resolve();

/**
 * Sends edits to the core. They leave one call at a time, each guarded by the
 * revision of the one before, and what was typed during a call leaves
 * together in the next: typing fast loses nothing and waits for nothing. The
 * sheet is read again once all is written. `entry` is what Ctrl+Z keeps of
 * it, forgotten if it is refused. True if all of it went through.
 */
function save(edits, entry = null) {
  const path = state.current;
  if (!path || !state.data || !edits.length) return Promise.resolve(false);
  if (state.data.readOnly) {
    message(readOnly(), true);
    return Promise.resolve(false);
  }
  state.busy = true;
  return new Promise((done) => {
    writes.push({ path, edits, before: entry ? entry.before : null, entry, done });
    if (!sending) written = sendAll();
  });
}

async function sendAll() {
  sending = true;
  while (writes.length) {
    const batch = [writes.shift()];
    let n = batch[0].edits.length;
    while (writes.length && writes[0].path === batch[0].path && n + writes[0].edits.length <= MAX_EDITS) {
      n += writes[0].edits.length;
      batch.push(writes.shift());
    }
    await send(batch);
  }
  sending = false;
  state.busy = false;
  await load();
}

async function send(batch) {
  const path = batch[0].path;
  const edits = batch.flatMap((w) => w.edits);
  let again = true;
  for (let i = 0; i < edits.length;) {
    try {
      const r = await hubio.call("sheet_save", { path, base: revisions.get(path), edits: edits.slice(i, i + MAX_EDITS) });
      revisions.set(path, r.revision);
      i += MAX_EDITS;
    } catch (e) {
      // Someone wrote there since: fine, if it was not in these cells.
      if (/baseIsNotTheRevision/.test(e.message)) {
        if (again && i === 0 && (await untouched(path, batch))) {
          again = false;
          continue;
        }
        const one = edits.length === 1 && edits[0].kind === "writeCells" ? edits[0] : null;
        const text = one?.rows.length === 1 && one.rows[0].length === 1 ? one.rows[0][0] : null;
        e = new Error(text
          ? `${one.topLeft} was changed meanwhile: “${text}” is not written.`
          : "These cells were changed meanwhile: nothing was written over them.");
      } else if (batch.length > 1) {
        // One of them is refused: the others go through.
        for (const w of batch) await send([w]);
        return;
      }
      message(reason(e), true);
      for (const w of batch) {
        for (const list of [state.undo, state.redo]) if (list.includes(w.entry)) list.splice(list.indexOf(w.entry), 1);
        w.done(false);
      }
      return;
    }
  }
  for (const w of batch) w.done(true);
}

/** Whether the cells about to be written still hold what the user saw there. */
async function untouched(path, batch) {
  const seen = new Map();
  for (const w of batch) {
    if (!w.before) return false;
    // Written twice: what counts is what was there before the first time.
    for (const [a, text] of w.before.cells) {
      const key = `${w.before.sheet}!${a}`;
      if (!seen.has(key)) seen.set(key, { sheet: w.before.sheet, a, text });
    }
  }
  try {
    const now = new Map();
    let revision = null;
    for (const sheet of new Set([...seen.values()].map((x) => x.sheet))) {
      const at = [...seen.values()].filter((x) => x.sheet === sheet).map((x) => readCell(x.a));
      const range = rangeText({
        r1: Math.min(...at.map((q) => q.r)), c1: Math.min(...at.map((q) => q.c)),
        r2: Math.max(...at.map((q) => q.r)), c2: Math.max(...at.map((q) => q.c)),
      });
      const r = await hubio.call("sheet_view", { path, sheet, range });
      complete(r.cells);
      if (r.sheet !== sheet || (revision != null && revision !== r.revision)) return false;
      revision = r.revision;
      for (const x of r.cells) if (x.in) now.set(`${sheet}!${x.a}`, x.in);
    }
    for (const [key, x] of seen) if (x.text != null && (now.get(key) ?? "") !== x.text) return false;
    if (revision != null) revisions.set(path, revision);
    return revision != null;
  } catch {
    return false;
  }
}

const readOnly = () =>
  `This workbook has ${state.data.readOnly.join(", ")}, which Tables can't keep yet: it opens read-only here.`;

/** The parts of a cell's look: as sheet_view names them, and without them. */
const LOOKS = {
  bold: ["b", false],
  italic: ["i", false],
  underline: ["u", false],
  strike: ["x", false],
  wrap: ["wrap", false],
  textColor: ["color", ""],
  fillColor: ["fill", ""],
  horizontal: ["h", "general"],
  numberFormat: ["fmt", "general"],
};

/** The addresses of a range, no further than what the sheet holds. */
function cellsIn(p) {
  let { r2, c2 } = { r2: 0, c2: 0 };
  for (const a of state.cells.keys()) {
    const q = readCell(a);
    r2 = Math.max(r2, q.r);
    c2 = Math.max(c2, q.c);
  }
  return { r1: p.r1, c1: p.c1, r2: Math.min(p.r2, r2), c2: Math.min(p.c2, c2) };
}

/** The edits that give each of these cells its look: [address, style] pairs. */
function lookEdits(cells, keys = Object.keys(LOOKS)) {
  const groups = new Map();
  for (const [a, style] of cells) {
    const format = Object.fromEntries(keys.map((k) => [k, style[LOOKS[k][0]] ?? LOOKS[k][1]]));
    const key = JSON.stringify(format);
    if (!groups.has(key)) groups.set(key, { kind: "formatCells", sheet: state.sheet, ranges: [], format });
    groups.get(key).ranges.push(a);
  }
  return [...groups.values()];
}

/** Ce qu'il faut écrire pour remettre une plage comme elle est. */
function restoreRange(p) {
  const rows = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const row = [];
    for (let c = p.c1; c <= p.c2; c++) row.push(again(cellAt(r, c)));
    rows.push(row);
  }
  return { kind: "writeCells", sheet: state.sheet, topLeft: cellName(p.r1, p.c1), rows };
}

/** The range an edit is about. */
function rangeOf(edit) {
  if (edit.kind === "writeCells") {
    const q = readCell(edit.topLeft);
    const wide = Math.max(...edit.rows.map((l) => l.length));
    return { r1: q.r, c1: q.c, r2: q.r + edit.rows.length - 1, c2: q.c + wide - 1 };
  }
  if (edit.kind === "clearCells") return parseRange(edit.range);
  return null;
}

/** The edits that undo these, from what is on screen now. */
function inverse(edits) {
  const back = [];
  for (const e of edits) {
    if (e.kind === "writeCells") back.push(restoreRange(rangeOf(e)));
    else if (e.kind === "clearCells") {
      const p = cellsIn(rangeOf(e));
      if (p.r1 <= p.r2 && p.c1 <= p.c2) back.push(restoreRange(p));
    } else if (e.kind === "formatCells") {
      const keys = Object.keys(e.format);
      const plain = Object.fromEntries(keys.map((k) => [k, LOOKS[k][1]]));
      back.push({ kind: "formatCells", sheet: e.sheet, ranges: e.ranges, format: plain });
      const styled = [];
      for (const range of e.ranges) {
        const p = cellsIn(parseRange(range));
        for (let r = p.r1; r <= p.r2; r++) {
          for (let c = p.c1; c <= p.c2; c++) {
            const s = styleOf(cellAt(r, c));
            if (keys.some((k) => s[LOOKS[k][0]] != null)) styled.push([cellName(r, c), s]);
          }
        }
      }
      back.push(...lookEdits(styled, keys));
    }
  }
  return back;
}

/** Shows the edits right away, before the core has computed anything. */
function applyHere(edits) {
  state.dirty = true;
  const styles = new Map();
  for (const e of edits) {
    if (e.sheet !== state.sheet) continue;
    if (e.kind === "writeCells") {
      const q = readCell(e.topLeft);
      e.rows.forEach((row, i) => row.forEach((x, j) => put(q.r + i, q.c + j, x)));
    } else if (e.kind === "clearCells") {
      const p = cellsIn(rangeOf(e));
      for (let r = p.r1; r <= p.r2; r++) for (let c = p.c1; c <= p.c2; c++) put(r, c, null);
    } else if (e.kind === "formatCells") {
      const { rows, cols } = dimensions();
      for (const range of e.ranges) {
        const p = parseRange(range);
        for (let r = p.r1; r <= Math.min(p.r2, rows); r++) {
          for (let c = p.c1; c <= Math.min(p.c2, cols); c++) {
            const cell = cellAt(r, c) || { a: cellName(r, c) };
            const s = { ...styleOf(cell) };
            for (const [k, x] of Object.entries(e.format)) {
              if (x === LOOKS[k][1]) delete s[LOOKS[k][0]];
              else s[LOOKS[k][0]] = x;
            }
            const key = JSON.stringify(s);
            if (!styles.has(key)) styles.set(key, state.styles.push(s) - 1);
            state.cells.set(cell.a, { ...cell, s: styles.get(key) });
          }
        }
      }
    }
  }
  paintChanged();
}

function put(r, c, text) {
  const a = cellName(r, c);
  const old = state.cells.get(a);
  if ((old?.in ?? "") === (text ?? "")) return;
  const cell = { a };
  if (old?.s != null) cell.s = old.s;
  if (text != null && text !== "") {
    const t = String(text);
    cell.in = t;
    cell.t = "s";
    if (/^-?\d+([.]\d+)?$/.test(t)) Object.assign(cell, { t: "n", n: Number(t) });
    // A formula shows once the core has computed it.
    cell.v = t.startsWith("=") ? "" : t.replace(/^'/, "");
  }
  // Ours until the core's own version is read: `untouched` can't compare it.
  cell.ours = true;
  state.cells.set(a, cell);
}

/** What the user does to cells: shown now, written, and undone by Ctrl+Z. */
function change(edits, to = state.undo) {
  if (!state.data || !edits.length || unsettled()) return Promise.resolve(false);
  if (state.data.readOnly) {
    message(readOnly(), true);
    return Promise.resolve(false);
  }
  const cells = [];
  for (const e of edits) {
    const ranges = e.kind === "formatCells" ? e.ranges.map((x) => cellsIn(parseRange(x))) : [rangeOf(e)];
    for (const p of ranges) {
      const q = e.kind === "clearCells" ? cellsIn(p) : p;
      for (let r = q.r1; r <= q.r2; r++) {
        for (let c = q.c1; c <= q.c2; c++) {
          const cell = cellAt(r, c);
          cells.push([cellName(r, c), cell?.ours ? null : cell?.in ?? ""]);
        }
      }
    }
  }
  const entry = { sheet: state.sheet, range: range(), edits: inverse(edits), before: { sheet: state.sheet, cells } };
  to.push(entry);
  if (to.length > 100) to.shift();
  if (to === state.undo && !turning) state.redo = [];
  applyHere(edits);
  return save(edits, entry);
}

/** Écrit des valeurs (comme tapées) à partir d'une cellule. */
function write(r, c, rows, more = []) {
  const width = Math.max(...rows.map((l) => l.length));
  const { r2, c2 } = { r2: r + rows.length - 1, c2: c + width - 1 };
  if (r2 > dimensions().rows) moreRows(r2 + 30);
  if (cut() && (r2 > dimensions().rows || c2 > dimensions().cols)) {
    // What is there doesn't show: Ctrl+Z could not put it back.
    message("That goes past what Tables shows of this sheet.", true);
    return Promise.resolve(false);
  }
  const values = rows.map((l) => {
    const full = l.map((v) => (v === "" || v == null ? null : v));
    while (full.length < width) full.push(null);
    return full;
  });
  return change([{ kind: "writeCells", sheet: state.sheet, topLeft: cellName(r, c), rows: values }, ...more]);
}

function clearSelection() {
  const p = range();
  const empty = [...state.cells.values()].every((x) => {
    const q = readCell(x.a);
    return !x.in || q.r < p.r1 || q.r > p.r2 || q.c < p.c1 || q.c > p.c2;
  });
  if (!empty) change([{ kind: "clearCells", sheet: state.sheet, range: rangeText(p) }]);
}

let turning = false;
/** Ctrl+Z (from `undo` to `redo`) and Ctrl+Y (the other way). */
async function turnBack(from, to, nothing) {
  const entry = from.pop();
  if (!entry) {
    message(nothing);
    return;
  }
  if (entry.sheet !== state.sheet) await switchSheet(entry.sheet);
  if (unsettled() || entry.sheet !== state.sheet) {
    from.push(entry);
    return;
  }
  const p = entry.range;
  selectRange({ r: p.r1, c: p.c1 }, { r: p.r2, c: p.c2 });
  view(p.r1, p.c1);
  turning = true;
  change(entry.edits, to);
  turning = false;
}
const undoLast = () => turnBack(state.undo, state.redo, "Nothing to undo.");
const redoLast = () => turnBack(state.redo, state.undo, "Nothing to do again.");

async function formatValue(format) {
  if (isCsv()) {
    message("A .csv keeps values only: use “Save as workbook” for formatting.", true);
    return;
  }
  await change([{ kind: "formatCells", sheet: state.sheet, ranges: [rangeText(range())], format }]);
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
const changeAt = (r, c) => state.changed.get(cellName(r, c));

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
  await written;
  state.seen = revisions.get(state.current);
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
  if (open !== paneOpen) pane.opened((paneOpen = open));
  ui.table.classList.toggle("is-hidden", !open);
  if (!open) return;
  ui.path.textContent = state.current;
  ui.asWorkbook.classList.toggle("is-hidden", !isCsv());
  ui.tools.classList.toggle("off", isCsv() || !!state.data?.readOnly);
  ui.reading.classList.toggle("is-hidden", !state.data?.readOnly);
  if (state.data?.readOnly) ui.reading.textContent = readOnly();
  if (error || !state.data) {
    cases = [];
    blocks = [];
    drawn = "";
    ui.zone.textContent = "";
    ui.zone.appendChild(el("div", error ? "loading error" : "loading", error || "Loading…"));
    ui.tabs.textContent = "";
    tabsDrawn = "";
    reviewBar();
    return;
  }
  // The cell being written stays as it is: the grid waits for it.
  const look = gridLook();
  state.stale = !!state.edition && look !== drawn;
  if (!state.renamed) drawTabs();
  if (look === drawn) paintChanged();
  else if (!state.stale) {
    drawGrid();
    drawn = look;
  }
  paintSelection();
  drawSheetChart();
}

/** What the grid is drawn for: anything else is painted in place. */
function gridLook() {
  const d = state.data;
  const { rows, cols } = dimensions();
  return JSON.stringify([state.current, d.sheet, rows, cols, d.widths, d.room, d.frozenRows, d.frozenColumns]);
}

/** Paints the cells that are not as they were painted last. */
function paintChanged() {
  if (!drawn) return;
  cases.forEach((line, r) => {
    let touched = false;
    for (let c = 1; c < line?.length; c++) {
      const a = cellName(r, c);
      if ((painted.get(a) ?? "") === signature(a)) continue;
      paintCell(line[c], r, c);
      touched = true;
    }
    if (touched) spill(r);
  });
}

function signature(a) {
  const cell = state.cells.get(a);
  const x = state.changed.get(a);
  if (!cell && !x) return "";
  return JSON.stringify([cell?.v, cell?.t, styleOf(cell), x?.at, x?.before]);
}

const letterWidths = new Map();
/** How wide a cell's text is, in px: the sum of its letters, each measured
 *  once as the grid draws it (tabular digits, which a canvas doesn't know). */
function textWidth(cell) {
  const text = cell.v || "";
  const missing = [...new Set(text)].filter((x) => !letterWidths.has(x));
  if (missing.length) {
    const probe = el("div", "probe");
    const spans = missing.map((x) => probe.appendChild(el("span", "", x.repeat(20))));
    document.body.appendChild(probe);
    missing.forEach((x, i) => letterWidths.set(x, spans[i].getBoundingClientRect().width / 20));
    probe.remove();
  }
  let width = 0;
  for (const x of text) width += letterWidths.get(x);
  return styleOf(cell).b ? width * 1.05 : width;
}

/** A .csv says nothing of its widths: each column takes that of its texts. */
function widthsFor(cells) {
  const widest = {};
  for (const cell of cells) {
    const { r, c } = readCell(cell.a);
    if (cell.v && r <= 500) widest[letter(c)] = Math.max(widest[letter(c)] ?? 0, textWidth(cell));
  }
  for (const c in widest) widest[c] = Math.ceil(Math.max(60, Math.min(320, widest[c] + 18)));
  return widest;
}

/** The columns nobody sized whose numbers, or whose words cut by the next
 *  cell, need more room: they get it on screen, the file is left as it is. */
function roomFor(cells, widths) {
  const wide = {};
  const filled = new Set(cells.filter((x) => x.v || x.in).map((x) => x.a));
  for (const cell of cells) {
    if (!cell.v) continue;
    const { r, c: column } = readCell(cell.a);
    const c = letter(column);
    if (widths?.[c]) continue;
    const number = cell.t === "n";
    if (number ? cell.v.length < 8 : r > 500 || styleOf(cell).wrap || !filled.has(letter(column + 1) + r)) continue;
    const width = Math.ceil(textWidth(cell) + 18);
    if (number ? width <= 400 : width > WIDTH) wide[c] = Math.max(wide[c] ?? WIDTH, number ? width : Math.min(width, 260));
  }
  return wide;
}

/** A long text goes on over the empty cells after it. */
function spill(r) {
  const cols = cases[r].length - 1;
  let room = 0;
  for (let c = cols; c >= 1; c--) {
    const cell = cellAt(r, c);
    const td = cases[r][c];
    const wide = widthOf(c);
    const s = styleOf(cell);
    const long = cell?.t === "s" && room && !s.wrap && (!s.h || s.h === "left") && (cell.v || "").length * 9 > wide;
    td.classList.toggle("spill", !!long);
    td.firstChild.style.width = long ? `${wide + room - 13}px` : "";
    room = cell?.v || cell?.in || c <= (state.data.frozenColumns || 0) + 1 ? 0 : room + wide;
  }
}
const widthOf = (c) => Number(state.data.widths?.[letter(c)] ?? state.data.room?.[letter(c)]) || WIDTH;

let tabsDrawn = "";
function drawTabs(again = false) {
  const look = JSON.stringify([state.current, state.data.sheets, state.sheet, isCsv(), changes().map((x) => x.sheet)]);
  if (!again && look === tabsDrawn) return;
  tabsDrawn = look;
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
  await written;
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
    const w = widthOf(c);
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
    selectRange({ r: 1, c: 1 }, { r: dimensions().rows, c: cols });
  });
  tr.appendChild(corner);
  colHeaders = [null];
  for (let c = 1; c <= cols; c++) {
    const th = el("th", "letter", letter(c));
    width(th, c);
    th.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const p = range();
      if (e.button === 0 && p.r1 === 1 && p.r2 === dimensions().rows && p.c1 === c && p.c2 === c && !e.shiftKey) {
        columnMenu(c, th);
        return;
      }
      if (e.shiftKey) selectRange({ r: 1, c: state.active.c }, { r: dimensions().rows, c });
      else selectRange({ r: 1, c }, { r: dimensions().rows, c });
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

  painted.clear();
  cases = [];
  rowHeaders = [];
  // No more than half of the view: the rest must stay within reach.
  frozen.rows = Math.min(d.frozenRows || 0, rows, Math.floor((ui.zone.clientHeight || 600) / 2 / HEIGHT));
  frozen.columns = Math.min(d.frozenColumns || 0, cols);
  for (let w = 0, c = 1; c <= frozen.columns; c++) {
    w += widths[c];
    if (w > (ui.zone.clientWidth || 800) / 2) frozen.columns = c - 1;
  }
  frozen.lefts = [0];
  let left = widths[0];
  for (let c = 1; c <= frozen.columns; c++) {
    frozen.lefts.push(left);
    colHeaders[c].style.left = `${left}px`;
    colHeaders[c].classList.add("frozen-c");
    left += widths[c];
  }
  frozen.width = left - widths[0];
  // The frozen rows are straight in the table: in a block, they would leave
  // with it. The others come by blocks, empty until they are near.
  for (let r = 1; r <= frozen.rows; r++) table.appendChild(buildRow(r, cols));
  blocks = [];
  ui.zone.textContent = "";
  ui.zone.appendChild(table);
  addBlocks(frozen.rows + 1, rows);
  // The whole row sticks at the top (a cell would stay held in its row).
  frozen.top = table.querySelector("thead").getBoundingClientRect().height;
  for (let r = 1; r <= frozen.rows; r++) {
    const row = rowHeaders[r].parentElement;
    row.style.top = `${frozen.top}px`;
    frozen.top += row.getBoundingClientRect().height;
  }
  ui.zone.scrollTop = scrolling.top;
  ui.zone.scrollLeft = scrolling.left;
  showBlocks();
}

/** What stays in sight: how many rows and columns, and the room they take. */
const frozen = { rows: 0, columns: 0, lefts: [], top: 0, width: 0 };
const BLOCK = 30; // rows
/** The rows below the frozen ones: { r1, r2, box, height, built }. */
let blocks = [];

function buildRow(r, cols) {
  const row = el("tr");
  const th = el("th", "row-number", String(r));
  th.style.width = "44px";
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
  rowHeaders[r] = th;
  row.appendChild(th);
  const line = [null];
  for (let c = 1; c <= cols; c++) {
    const td = el("td", "cell");
    td.style.width = `${widthOf(c)}px`;
    td.appendChild(el("div", "v"));
    if (c <= frozen.columns) {
      td.style.left = `${frozen.lefts[c]}px`;
      td.classList.add("frozen-c");
      if (c === frozen.columns) td.classList.add("frozen-edge-c");
    }
    paintCell(td, r, c);
    td.dataset.r = r;
    td.dataset.c = c;
    line.push(td);
    row.appendChild(td);
  }
  cases[r] = line;
  if (r <= frozen.rows) {
    row.classList.add("frozen-row");
    for (const x of [th, ...line.slice(1)]) {
      x.classList.add("frozen-r");
      if (r === frozen.rows) x.classList.add("frozen-edge-r");
    }
  }
  if (line.some((td, c) => c && cellAt(r, c)?.v)) spill(r);
  mark(r);
  return row;
}

/** What is selected, pointed at or about to be filled, on a row just built. */
function mark(r) {
  const p = range();
  const line = cases[r];
  const put = (q, name) => {
    if (!q || r < q.r1 || r > q.r2) return;
    for (let c = q.c1; c <= Math.min(q.c2, line.length - 1); c++) line[c].classList.add(name);
  };
  put(p, "chosen");
  if (r >= p.r1 && r <= p.r2) rowHeaders[r].classList.add("inside");
  if (state.active.r === r) line[state.active.c]?.classList.add("active");
  put(pointedRange, "pointed");
  put(state.filling?.to, "filling");
}

function build(block) {
  const rows = document.createDocumentFragment();
  const { cols } = dimensions();
  for (let r = block.r1; r <= block.r2; r++) rows.appendChild(buildRow(r, cols));
  block.box.style.height = "";
  block.box.appendChild(rows);
  block.built = true;
}

/** More empty rows below. What is filled is here already, unless the sheet is
 *  too large to be shown whole. */
function moreRows(rows) {
  const had = dimensions().rows;
  state.rowsMin = Math.max(state.rowsMin, rows);
  const range = requestedRange();
  const { r2 } = parseRange(range);
  const filled = parseRange(state.data.filledRange);
  if (r2 <= had) return;
  if (filled && filled.r2 > had) {
    load();
    return;
  }
  lastAsked = lastAsked.replace(`"range":"${state.data.range}"`, `"range":"${range}"`);
  state.data.range = range;
  addBlocks(had + 1, r2);
  drawn = gridLook();
  showBlocks();
}

function addBlocks(from, rows) {
  const table = ui.zone.querySelector(".grid");
  for (let r = from; r <= rows; r += BLOCK) {
    const block = { r1: r, r2: Math.min(rows, r + BLOCK - 1), box: el("tbody"), built: false };
    block.height = (block.r2 - r + 1) * HEIGHT;
    block.box.style.height = `${block.height}px`;
    blocks.push(block);
    table.appendChild(block.box);
  }
}

/** Back to an empty box of the same height. */
function unbuild(block) {
  block.height = block.box.getBoundingClientRect().height;
  block.box.style.height = `${block.height}px`;
  block.box.textContent = "";
  block.built = false;
  for (let r = block.r1; r <= block.r2; r++) {
    for (let c = 1; c < cases[r].length; c++) painted.delete(cellName(r, c));
    delete cases[r];
    delete rowHeaders[r];
  }
}

/** Builds the rows in sight and around, and lets go of those far away. */
function showBlocks() {
  if (!blocks.length) return;
  const { scrollTop, clientHeight } = ui.zone;
  let top = frozen.top;
  const added = [];
  let above = 0;
  for (const b of blocks) {
    const bottom = top + b.height;
    const near = (px) => bottom > scrollTop - px && top < scrollTop + clientHeight + px;
    if (!b.built && near(400)) {
      build(b);
      added.push([b, top]);
    } else if (b.built && !near(1600) && !(state.edition && state.edition.r >= b.r1 && state.edition.r <= b.r2)) {
      unbuild(b);
    }
    top = bottom;
  }
  // Rows taller than thought (a text on several lines): what is in sight
  // doesn't move.
  for (const [b, at] of added) {
    const height = b.box.getBoundingClientRect().height;
    if (at + b.height <= scrollTop) above += height - b.height;
    b.height = height;
  }
  if (above) ui.zone.scrollTop = scrollTop + above;
  if (added.length) placeHandle(range());
}

/** The row `r`, built if it wasn't. */
function rowAt(r) {
  const block = blocks.find((b) => r >= b.r1 && r <= b.r2);
  if (block && !block.built) build(block);
  return cases[r];
}

const STAYS = ["chosen", "active", "edition", "pointed", "filling", "frozen-r", "frozen-c", "frozen-edge-r", "frozen-edge-c"];
/** Le contenu et l'apparence d'une case, d'après la cellule du cœur. */
function paintCell(td, r, c) {
  const cell = cellAt(r, c);
  const s = styleOf(cell);
  const a = cellName(r, c);
  if (cell || state.changed.has(a)) painted.set(a, signature(a));
  else painted.delete(a);
  const v = td.firstChild;
  // Half a number would be read as another one.
  const cut = cell?.t === "n" && textWidth(cell) > widthOf(c) - 13;
  v.textContent = cut ? "####" : cell?.v ?? "";
  let className = "cell";
  if (cell?.t === "n") className += " number";
  else if (cell?.t === "b") className += " boolean";
  else if (cell?.t === "e") className += " error";
  if (s.b) className += " bold";
  if (s.i) className += " italic";
  if (s.wrap) className += " back";
  if (s.h) className += ` h-${s.h}`;
  if (changeAt(r, c)) className += " agent";
  // What the selection, the editor and the frozen panes put on it stays.
  for (const k of STAYS) if (td.classList.contains(k)) className += ` ${k}`;
  td.className = className;
  const deco = [s.u ? "underline" : "", s.x ? "line-through" : ""].filter(Boolean).join(" ");
  v.style.textDecoration = deco || "";
  const background = s.fill && brightness(s.fill) != null ? s.fill : "";
  td.style.backgroundColor = background; // sans effacer le coin « agent » (background-image)
  v.style.color = readable(s.color, background);
  const x = changeAt(r, c);
  td.title = cut ? cell.v : x ? `Agent · ${timeAgo(x.at)} · was ${x.before == null || x.before === "" ? "empty" : `“${x.before}”`}` : "";
}

/** Marque la sélection, met à jour la barre de formule et le statut. */
function paintSelection() {
  if (!drawn && !blocks.length) return;
  for (const td of ui.zone.querySelectorAll(".chosen, .active")) td.classList.remove("chosen", "active");
  for (const th of ui.zone.querySelectorAll("th.inside")) th.classList.remove("inside");
  const p = range();
  const { rows, cols } = dimensions();
  for (let r = p.r1; r <= Math.min(p.r2, rows); r++) {
    if (!cases[r]) continue;
    rowHeaders[r].classList.add("inside");
    for (let c = p.c1; c <= Math.min(p.c2, cols); c++) cases[r][c].classList.add("chosen");
  }
  for (let c = p.c1; c <= Math.min(p.c2, cols); c++) colHeaders[c]?.classList.add("inside");
  const td = cases[state.active.r]?.[state.active.c];
  if (td) td.classList.add("active");
  ui.address.textContent = rangeText(p);
  const cell = cellAt(state.active.r, state.active.c);
  if (!state.edition) ui.input.value = typed(cell);
  placeHandle(p);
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

/** The corner of the selection one pulls to go on with what it holds. */
const handle = el("div", "handle");
function placeHandle(p) {
  const td = cases[p.r2]?.[p.c2];
  if (!td || state.edition || state.data.readOnly || p.r2 - p.r1 > 500) handle.remove();
  else if (handle.parentElement !== td) td.appendChild(handle);
}

/** En bas à droite : somme, moyenne et nombre des cellules choisies. */
function status() {
  const p = range();
  const { rows, cols } = dimensions();
  ui.status.textContent = cut() ? `Shown up to ${cellName(rows, cols)}: the sheet goes further` : "";
  if (p.r1 === p.r2 && p.c1 === p.c2) return;
  let n = 0;
  let numbers = 0;
  let sum = 0;
  let readable = true;
  const filled = parseRange(state.data.filledRange) ?? { r2: 0, c2: 0 };
  const chosen = [];
  for (let r = p.r1; r <= Math.min(p.r2, filled.r2); r++) {
    for (let c = p.c1; c <= Math.min(p.c2, filled.c2); c++) chosen.push(cellAt(r, c));
  }
  for (const cell of chosen) {
    if (!cell?.in) continue;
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
  const td = rowAt(r)?.[c];
  if (!td) return;
  const z = ui.zone.getBoundingClientRect();
  const b = td.getBoundingClientRect();
  const head = z.top + frozen.top + 2;
  const side = z.left + 44 + frozen.width;
  if (r <= frozen.rows) {
    // Always in sight.
  } else if (b.top < head) ui.zone.scrollTop -= head - b.top;
  else if (b.bottom > z.top + ui.zone.clientHeight) ui.zone.scrollTop += b.bottom - z.top - ui.zone.clientHeight;
  if (c <= frozen.columns) return showBlocks();
  if (b.left < side) ui.zone.scrollLeft -= side - b.left;
  else if (b.right > z.left + ui.zone.clientWidth) ui.zone.scrollLeft += b.right - z.left - ui.zone.clientWidth;
  showBlocks();
}

function choose(r, c, extend = false) {
  const { rows, cols } = dimensions();
  r = Math.max(1, r);
  c = Math.max(1, c);
  state.tabFrom = null;
  // Au-delà de ce qui est dessiné : on demande plus de lignes ou de colonnes.
  if (r > rows || c > cols) {
    state.colsMin = Math.max(state.colsMin, c + 4);
    if (c <= cols) moreRows(r + 30);
    else load().then(() => view(r, c));
    // Never on a row the page can't show.
    r = Math.min(r, Math.max(dimensions().rows, parseRange(requestedRange())?.r2 ?? 1));
    c = Math.min(c, 200);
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
  state.tabFrom = null;
  state.active = a;
  state.end = b;
  paintSelection();
  reportContextSoon();
}

/** Writes in the active cell: from `start` when one types on it, else in
 *  what it holds. `bar`: in the formula bar. */
function startEdit(start = null, bar = false) {
  if (!state.data || unsettled()) return;
  if (state.data.readOnly) {
    message(readOnly(), true);
    if (bar) ui.input.blur();
    return;
  }
  const { r, c } = state.active;
  const tabFrom = state.tabFrom;
  state.end = { r, c };
  if (bar) {
    state.edition = { r, c, field: ui.input, bar: true, typed: false, point: null };
    paintSelection();
    return;
  }
  // Typing brings the cell back in sight.
  view(r, c);
  const td = cases[r]?.[c];
  if (!td) return;
  const cell = cellAt(r, c);
  const field = el("input", "editor");
  field.type = "text";
  field.spellcheck = false;
  field.value = start != null ? start : typed(cell);
  td.classList.add("edition");
  td.appendChild(field);
  // `typed`: the arrows leave the cell, as in any spreadsheet; opened on
  // what it holds (Enter, F2, double click), they move in the text.
  state.edition = { r, c, field, bar: false, typed: start != null, point: null };
  state.tabFrom = tabFrom;
  paintSelection();
  ui.input.value = field.value;
  field.addEventListener("input", () => {
    if (state.edition?.field !== field) return;
    ui.input.value = field.value;
    suggest();
  });
  field.addEventListener("keydown", editKeys);
  field.addEventListener("blur", () => setTimeout(() => {
    if (state.edition && state.edition.field === field && document.activeElement !== ui.input) commitEdit();
  }, 0));
  field.focus();
  const n = field.value.length;
  field.setSelectionRange(n, n);
}

const ARROWS = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };

function editKeys(e) {
  const ed = state.edition;
  if (!ed) return;
  const arrow = ARROWS[e.key];
  if (hints.list.length) {
    if (e.key === "Tab" || (e.key === "Enter" && hints.chosen)) {
      e.preventDefault();
      takeHint();
      return;
    }
    if (arrow && arrow[0] && !ed.point) {
      e.preventDefault();
      hints.at = (hints.at + arrow[0] + hints.list.length) % hints.list.length;
      hints.chosen = true;
      drawHints();
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeHints();
      return;
    }
  }
  if (e.key === "Enter") {
    e.preventDefault();
    commitEdit(e.shiftKey ? -1 : 1, 0);
  } else if (e.key === "Tab") {
    e.preventDefault();
    commitEdit(0, e.shiftKey ? -1 : 1);
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    cancelEdit();
  } else if (e.key === "F2") {
    e.preventDefault();
    ed.typed = !ed.typed;
    stopPointing();
  } else if (e.key === "F4") {
    e.preventDefault();
    fixAddress(ed);
  } else if (arrow && !e.ctrlKey && !e.altKey && !e.metaKey && (ed.point || (ed.typed && awaitsCell(ed)))) {
    // "=B2*" then an arrow: the arrows choose the next cell of the formula.
    e.preventDefault();
    const from = ed.point ? ed.point.end : { r: ed.r, c: ed.c };
    const to = { r: Math.max(1, from.r + arrow[0]), c: Math.max(1, from.c + arrow[1]) };
    point(e.shiftKey && ed.point ? ed.point.start : to, to);
  } else if (arrow && ed.typed && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    commitEdit(...arrow);
  } else if (!/^(Shift|Control|Alt|Meta|AltGraph|CapsLock)$/.test(e.key)) {
    stopPointing();
  }
}

// ---- The cells of a formula, chosen on the grid ------------------------------------

/** The formula being written asks for a cell where the caret is. */
function awaitsCell(ed) {
  const caret = ed.field.selectionStart ?? ed.field.value.length;
  return /^=(.*[=(,;+\-*/:<>&^])?\s*$/s.test(ed.field.value.slice(0, caret));
}

/** Writes these cells' address at the caret, over the one written just before. */
function point(start, end) {
  const ed = state.edition;
  const { field } = ed;
  const from = ed.point ? ed.point.from : field.selectionStart ?? field.value.length;
  const rest = field.value.slice(ed.point ? ed.point.to : from);
  const p = {
    r1: Math.min(start.r, end.r), c1: Math.min(start.c, end.c),
    r2: Math.max(start.r, end.r), c2: Math.max(start.c, end.c),
  };
  const text = rangeText(p);
  field.value = field.value.slice(0, from) + text + rest;
  const to = from + text.length;
  ed.point = { start, end, from, to };
  if (!ed.bar) ui.input.value = field.value;
  field.focus();
  field.setSelectionRange(to, to);
  markPointed(p);
  view(end.r, end.c);
  closeHints();
}

let pointedRange = null;
function markPointed(p) {
  pointedRange = p;
  for (const td of ui.zone.querySelectorAll(".pointed")) td.classList.remove("pointed");
  if (!p) return;
  for (let r = p.r1; r <= Math.min(p.r2, cases.length - 1); r++) {
    for (let c = p.c1; c <= p.c2; c++) cases[r]?.[c]?.classList.add("pointed");
  }
}

function stopPointing() {
  if (!state.edition?.point) return;
  state.edition.point = null;
  markPointed(null);
}

/** F4: B2 → $B$2 → B$2 → $B2 → B2, for the address before the caret. */
function fixAddress(ed) {
  const { field } = ed;
  if (!field.value.startsWith("=")) return;
  const caret = field.selectionStart ?? field.value.length;
  const after = /^[A-Z$\d]*/i.exec(field.value.slice(caret))[0].length;
  const head = field.value.slice(0, caret + after);
  const m = /(\$?)([A-Z]{1,3})(\$?)(\d+)$/i.exec(head);
  if (!m) return;
  const now = (m[1] ? 2 : 0) + (m[3] ? 1 : 0);
  const [a, b] = { 0: ["$", "$"], 3: ["", "$"], 1: ["$", ""], 2: ["", ""] }[now];
  const text = head.slice(0, m.index) + a + m[2] + b + m[4];
  field.value = text + field.value.slice(caret + after);
  field.setSelectionRange(text.length, text.length);
  if (!ed.bar) ui.input.value = field.value;
  stopPointing();
}

// ---- The functions, while one types their name ---------------------------------------

const FUNCTIONS = [
  ["SUM", "numbers", "Adds them up"],
  ["AVERAGE", "numbers", "Their average"],
  ["COUNT", "values", "How many numbers"],
  ["COUNTA", "values", "How many cells are not empty"],
  ["COUNTIF", "range, criterion", "How many match, like “>10” or “Paid”"],
  ["COUNTIFS", "range, criterion, …", "How many match all of them"],
  ["COUNTBLANK", "range", "How many are empty"],
  ["SUMIF", "range, criterion, sum range", "Adds up those that match"],
  ["SUMIFS", "sum range, range, criterion, …", "Adds up those that match all"],
  ["AVERAGEIF", "range, criterion, average range", "Average of those that match"],
  ["SUMPRODUCT", "range, range", "Multiplies pair by pair, then adds up"],
  ["MIN", "numbers", "The smallest"],
  ["MAX", "numbers", "The largest"],
  ["MEDIAN", "numbers", "The middle one"],
  ["LARGE", "range, k", "The k-th largest"],
  ["SMALL", "range, k", "The k-th smallest"],
  ["ROUND", "number, digits", "Rounded"],
  ["ROUNDUP", "number, digits", "Rounded up"],
  ["ROUNDDOWN", "number, digits", "Rounded down"],
  ["INT", "number", "Without its decimals"],
  ["ABS", "number", "Without its sign"],
  ["MOD", "number, divisor", "What is left of a division"],
  ["POWER", "number, power", "Raised to a power"],
  ["SQRT", "number", "Square root"],
  ["RAND", "", "A number from 0 to 1"],
  ["RANDBETWEEN", "bottom, top", "A whole number between the two"],
  ["IF", "test, if true, if false", "One or the other"],
  ["IFS", "test, value, …", "The first that is true"],
  ["IFERROR", "value, if error", "Something else than an error"],
  ["AND", "tests", "All true"],
  ["OR", "tests", "One true"],
  ["NOT", "test", "The opposite"],
  ["VLOOKUP", "value, table, column, FALSE", "Looks up in the first column"],
  ["XLOOKUP", "value, look in, give back", "Looks up in one, answers from the other"],
  ["INDEX", "range, row, column", "The cell at that place"],
  ["MATCH", "value, range, 0", "At which place it is"],
  ["TODAY", "", "Today's date"],
  ["NOW", "", "The date and the time"],
  ["DATE", "year, month, day", "A date"],
  ["YEAR", "date", "Its year"],
  ["MONTH", "date", "Its month"],
  ["DAY", "date", "Its day"],
  ["WEEKDAY", "date, 2", "Its day of the week, Monday is 1"],
  ["DAYS", "end, start", "The days between two dates"],
  ["EDATE", "date, months", "So many months later"],
  ["EOMONTH", "date, months", "The end of a month"],
  ["CONCATENATE", "texts", "One after the other"],
  ["TEXTJOIN", "separator, TRUE, texts", "One after the other, separated"],
  ["TEXT", "value, format", "Written in a format, like “0.00”"],
  ["LEFT", "text, count", "Its first characters"],
  ["RIGHT", "text, count", "Its last characters"],
  ["MID", "text, start, count", "Characters from the middle"],
  ["LEN", "text", "How many characters"],
  ["UPPER", "text", "IN CAPITALS"],
  ["LOWER", "text", "in small letters"],
  ["TRIM", "text", "Without the spaces around"],
  ["PMT", "rate, periods, amount", "What to pay each time on a loan"],
];
const hints = { list: [], at: 0, chosen: false, inside: null };

/** The word before the caret: the functions it starts, or the one it is in. */
function suggest() {
  const { field } = state.edition;
  hints.list = [];
  hints.at = 0;
  hints.chosen = false;
  hints.inside = null;
  const head = field.value.slice(0, field.selectionStart ?? field.value.length).replace(/"(?:[^"]|"")*("|$)/g, "");
  if (head.startsWith("=")) {
    const word = /(?:^|[^A-Z\d.$!])([A-Z]{2,})$/i.exec(head)?.[1].toUpperCase();
    if (word) hints.list = FUNCTIONS.filter(([n]) => n.startsWith(word)).slice(0, 6);
    if (!hints.list.length) {
      let depth = 0;
      for (let i = head.length - 1; i > 0 && !hints.inside; i--) {
        if (head[i] === ")") depth++;
        else if (head[i] === "(" && depth-- === 0) {
          const name = /([A-Z][A-Z\d.]*)$/i.exec(head.slice(0, i))?.[1].toUpperCase();
          hints.inside = FUNCTIONS.find(([n]) => n === name) ?? null;
          depth = 0;
        }
      }
    }
  }
  drawHints();
}

function closeHints() {
  hints.list = [];
  hints.inside = null;
  drawHints();
}

function drawHints() {
  const box = $("hints");
  box.textContent = "";
  const shown = hints.list.length ? hints.list : hints.inside ? [hints.inside] : [];
  box.classList.toggle("is-hidden", !shown.length);
  if (!shown.length || !state.edition) return;
  shown.forEach((f, i) => {
    const b = el("button", `hint-line${hints.list.length && i === hints.at ? " at" : ""}`);
    b.type = "button";
    b.appendChild(el("b", "", f[0]));
    b.appendChild(el("span", "hint-args", `(${f[1]})`));
    b.appendChild(el("span", "hint-what", f[2]));
    b.addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (!hints.list.length) return;
      hints.at = i;
      takeHint();
    });
    box.appendChild(b);
  });
  const at = state.edition.field.getBoundingClientRect();
  const size = box.getBoundingClientRect();
  const under = at.bottom + 4 + size.height < window.innerHeight;
  box.style.top = `${under ? at.bottom + 4 : at.top - size.height - 4}px`;
  box.style.left = `${Math.max(8, Math.min(at.left, window.innerWidth - size.width - 8))}px`;
}

function takeHint() {
  const { field, bar } = state.edition;
  const [name, args] = hints.list[hints.at];
  const caret = field.selectionStart ?? field.value.length;
  const head = field.value.slice(0, caret).replace(/[A-Z]+$/i, "") + name + (args ? "(" : "()");
  field.value = head + field.value.slice(caret);
  field.focus();
  field.setSelectionRange(head.length, head.length);
  if (!bar) ui.input.value = field.value;
  suggest();
}

function finishEdit() {
  const ed = state.edition;
  if (!ed) return null;
  stopPointing();
  state.edition = null;
  closeHints();
  if (!ed.bar) {
    ed.field.remove();
    cases[ed.r]?.[ed.c]?.classList.remove("edition");
  }
  if (state.stale) renderWorkbook();
  return ed;
}

function cancelEdit() {
  const ed = finishEdit();
  if (!ed) return;
  if (ed.bar) ui.input.blur();
  ui.zone.focus();
  paintSelection();
}

/** "=SUM(B2:B9" is as good as "=SUM(B2:B9)". */
function closed(text) {
  if (!text.startsWith("=")) return text;
  const bare = text.replace(/"(?:[^"]|"")*"/g, "");
  const open = bare.split("(").length - bare.split(")").length;
  return open > 0 && !bare.includes('"') ? text + ")".repeat(open) : text;
}

/** Writes what was typed, then goes `dr` rows and `dc` columns further. After
 *  a row of Tabs, Enter goes under the first of them. */
async function commitEdit(dr = 0, dc = 0) {
  const ed = state.edition;
  if (!ed) return;
  // In a .csv, a first quote is part of the text.
  const text = isCsv() ? ed.field.value.replace(/^'/, "''") : closed(ed.field.value);
  const tabFrom = state.tabFrom;
  finishEdit();
  ui.zone.focus();
  const before = typed(cellAt(ed.r, ed.c));
  let done = null;
  if (ed.field.value === before) paintSelection();
  else if (isCsv() && text.startsWith("=")) {
    message("A .csv keeps values only: use “Save as workbook” for formulas.", true);
  } else done = write(ed.r, ed.c, [[text]]);
  if (dc) goByTab(ed.r, ed.c, dc, tabFrom);
  else if (dr > 0 && tabFrom != null) choose(ed.r + dr, tabFrom);
  else if (dr) choose(ed.r + dr, ed.c);
  else paintSelection();
  await done;
}

function goByTab(r, c, dc, from = state.tabFrom) {
  choose(r, c + dc);
  if (dc > 0) state.tabFrom = from ?? c;
}

// La grille : souris.
let handlePressed = 0;
ui.zone.addEventListener("mousedown", (e) => {
  const td = e.target.closest("td.cell");
  if (!td || e.button !== 0) return;
  if (state.edition && !state.edition.bar && td.contains(state.edition.field)) return;
  e.preventDefault();
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  // Une formule en cours : un clic ajoute l'adresse de la case (en tirant,
  // celle d'une plage).
  const ed = state.edition;
  if (ed && (ed.point || awaitsCell(ed))) {
    point(e.shiftKey && ed.point ? ed.point.start : { r, c }, { r, c });
    state.pointing = true;
    return;
  }
  if (e.target === handle) {
    ui.zone.focus();
    // Twice: down to where the column beside ends.
    if (Date.now() - handlePressed < 400) fillDownAlong();
    else state.filling = { to: null };
    handlePressed = Date.now();
    return;
  }
  if (ed) commitEdit();
  ui.zone.focus();
  choose(r, c, e.shiftKey);
  state.dragging = true;
});
ui.zone.addEventListener("mouseover", (e) => {
  if (!state.dragging && !state.pointing && !state.filling) return;
  const td = e.target.closest("td.cell");
  if (!td) return;
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  if (state.pointing) {
    if (state.edition?.point) point(state.edition.point.start, { r, c });
    return;
  }
  if (state.filling) {
    pullTo(r, c);
    return;
  }
  if (r === state.end.r && c === state.end.c) return;
  state.end = { r, c };
  paintSelection();
});
document.addEventListener("mouseup", () => {
  state.pointing = false;
  if (state.filling) {
    const { to } = state.filling;
    pullTo(null);
    state.filling = null;
    if (to) fillTo(to);
  }
  if (state.dragging) {
    state.dragging = false;
    reportContextSoon();
  }
});
ui.zone.addEventListener("dblclick", (e) => {
  const td = e.target.closest("td.cell");
  // Twice on the handle fills, and the handle has moved by now: not an edit.
  if (Date.now() - handlePressed < 600) return;
  if (!td || e.target === handle || state.edition) return;
  choose(Number(td.dataset.r), Number(td.dataset.c));
  startEdit();
});
// Plus bas : plus de lignes.
ui.zone.addEventListener("scroll", () => {
  const z = ui.zone;
  if (!state.data) return;
  showBlocks();
  if (state.busy) return;
  const { rows, cols } = dimensions();
  if (z.scrollTop + z.clientHeight > z.scrollHeight - 300 && rows < MAX_ROWS && (rows + 1) * cols < MAX_AREA) {
    moreRows(rows + 60);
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
ui.input.addEventListener("input", () => {
  if (state.edition?.bar) suggest();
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
  const key = e.key.toLowerCase();
  if (ARROWS[e.key]) {
    e.preventDefault();
    const [dr, dc] = ARROWS[e.key];
    const from = e.shiftKey ? f : { r, c };
    const to = ctrl ? edge(from.r, from.c, dr, dc) : { r: from.r + dr, c: from.c + dc };
    choose(to.r, to.c, e.shiftKey);
  } else if (e.key === "Home") {
    e.preventDefault();
    choose(ctrl ? 1 : e.shiftKey ? f.r : r, 1, e.shiftKey);
    if (ctrl) ui.zone.scrollTop = 0;
    ui.zone.scrollLeft = 0; // even when the first ones are frozen
    showBlocks();
  } else if (e.key === "End") {
    e.preventDefault();
    const last = parseRange(state.data.filledRange) ?? { r2: 1, c2: 1 };
    const row = ctrl ? last.r2 : e.shiftKey ? f.r : r;
    let col = last.c2;
    while (!ctrl && col > 1 && !cellAt(row, col)?.in) col--;
    choose(row, col, e.shiftKey);
  } else if (e.key === "PageDown" || e.key === "PageUp") {
    e.preventDefault();
    const by = Math.max(1, Math.floor(ui.zone.clientHeight / HEIGHT) - 2) * (e.key === "PageUp" ? -1 : 1);
    choose((e.shiftKey ? f.r : r) + by, e.shiftKey ? f.c : c, e.shiftKey);
  } else if (e.key === "Tab") {
    e.preventDefault();
    goByTab(r, c, e.shiftKey ? -1 : 1);
  } else if (e.key === "Enter" || e.key === "F2") {
    e.preventDefault();
    startEdit();
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    clearSelection();
  } else if (ctrl && (key === "y" || (key === "z" && e.shiftKey))) {
    e.preventDefault();
    redoLast();
  } else if (ctrl && key === "z") {
    e.preventDefault();
    undoLast();
  } else if (ctrl && key === "d" && !e.shiftKey) {
    e.preventDefault();
    fillDown();
  } else if (ctrl && key === "b") {
    e.preventDefault();
    toggle("b", "bold");
  } else if (ctrl && key === "i") {
    e.preventDefault();
    toggle("i", "italic");
  } else if (ctrl && key === "u") {
    e.preventDefault();
    toggle("u", "underline");
  } else if (ctrl && key === "a") {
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

/** Ctrl+arrow: the end of what is filled that way, or the next filled cell. */
function edge(r, c, dr, dc) {
  const last = parseRange(state.data.filledRange) ?? { r2: 1, c2: 1 };
  const inside = (q) => q.r >= 1 && q.c >= 1 && q.r <= last.r2 && q.c <= last.c2;
  const filled = (q) => !!cellAt(q.r, q.c)?.in;
  const next = (q) => ({ r: q.r + dr, c: q.c + dc });
  let q = { r, c };
  if (filled(q) && filled(next(q))) {
    while (filled(next(q))) q = next(q);
    return q;
  }
  for (q = next(q); inside(q); q = next(q)) if (filled(q)) return q;
  const { rows, cols } = dimensions();
  if (dr) return { r: dr < 0 ? 1 : Math.max(r, r >= last.r2 ? rows : last.r2), c };
  return { r, c: dc < 0 ? 1 : Math.max(c, c >= last.c2 ? cols : last.c2) };
}

// Copier, couper, coller : du texte séparé par des tabulations (Excel, Sheets).
function selectionText(p, field = "v") {
  const rows = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const l = [];
    for (let c = p.c1; c <= p.c2; c++) {
      const text = cellAt(r, c)?.[field] ?? "";
      l.push(/[\t\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text);
    }
    rows.push(l.join("\t"));
  }
  return rows.join("\n");
}

/** The rows of a text copied from a spreadsheet. */
function rowsOf(text) {
  const rows = [[]];
  const parts = /(?:"((?:[^"]|"")*)"(?=[\t\n]|$)|([^\t\n]*))([\t\n]|$)/g;
  const clean = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  for (let m; (m = parts.exec(clean)); ) {
    rows.at(-1).push(m[1] != null ? m[1].replaceAll('""', '"') : m[2]);
    if (m[3] === "") break;
    if (m[3] === "\n") rows.push([]);
  }
  return rows;
}

/** Keeps the cells as they are: pasted here, formulas follow, and looks too. */
function takeCells(p, cut) {
  const cells = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const row = [];
    for (let c = p.c1; c <= p.c2; c++) {
      const cell = cellAt(r, c);
      row.push({ in: again(cell), style: styleOf(cell) });
    }
    cells.push(row);
  }
  state.clip = { text: selectionText(p), cells, r: p.r1, c: p.c1, cut };
}

const inField = (e) => !state.data || state.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName));

function copySelection(e, cut) {
  if (inField(e)) return;
  e.preventDefault();
  // A whole column or row: only what it holds.
  const p = range();
  const q = cellsIn(p);
  const held = q.r2 >= q.r1 && q.c2 >= q.c1 ? q : { ...p, r2: p.r1, c2: p.c1 };
  takeCells(p.r2 - p.r1 > 500 || p.r2 === dimensions().rows || p.c2 === dimensions().cols ? held : p, cut);
  e.clipboardData.setData("text/plain", state.clip.text);
  if (cut) clearSelection();
}
document.addEventListener("copy", (e) => copySelection(e, false));
document.addEventListener("cut", (e) => copySelection(e, true));
document.addEventListener("paste", (e) => {
  if (inField(e)) return;
  const text = e.clipboardData?.getData("text/plain");
  if (!text) return;
  e.preventDefault();
  const clip = state.clip?.text === text.replace(/\r\n?/g, "\n") ? state.clip : null;
  const source = clip ? clip.cells : rowsOf(text).map((l) => l.map((t) => ({ in: (isCsv() ? t.replace(/^'/, "''") : t) || null })));
  const h = source.length;
  const w = Math.max(...source.map((l) => l.length));
  const p = range();
  // On a larger selection: as many times as it takes to fill it.
  const times = (n, size) => (n > size && n % size === 0 ? n / size : 1);
  const rows = h * times(p.r2 - p.r1 + 1, h);
  const cols = w * times(p.c2 - p.c1 + 1, w);
  if (rows * cols > 10000) {
    message("Paste at most 10,000 cells at once.", true);
    return;
  }
  lay(p.r1, p.c1, rows, cols, (i, j) => {
    const cell = source[i % h][j % w] ?? { in: null };
    if (!clip || clip.cut || !cell.in?.startsWith("=")) return cell;
    const from = { r: clip.r + (i % h), c: clip.c + (j % w) };
    return { in: formulas.moved(cell.in, p.r1 + i - from.r, p.c1 + j - from.c), style: cell.style };
  });
  selectRange({ r: p.r1, c: p.c1 }, { r: p.r1 + rows - 1, c: p.c1 + cols - 1 });
});

/** Fills a rectangle with cells ({ in, style }): what they hold, their look. */
function lay(r, c, rows, cols, cellFor) {
  const values = [];
  const looks = [];
  for (let i = 0; i < rows; i++) {
    const row = [];
    for (let j = 0; j < cols; j++) {
      const cell = cellFor(i, j);
      // A .csv keeps values only.
      row.push(isCsv() && cell.in?.startsWith("=") ? null : cell.in);
      const now = styleOf(cellAt(r + i, c + j));
      if (cell.style && JSON.stringify(now) !== JSON.stringify(cell.style)) looks.push([cellName(r + i, c + j), cell.style]);
    }
    values.push(row);
  }
  return write(r, c, values, isCsv() ? [] : lookEdits(looks).slice(0, MAX_EDITS - 1));
}

// ---- Going on with what is selected: the corner, Ctrl+D ----------------------------

/** While the corner is pulled: which cells would be filled. */
function pullTo(r, c) {
  for (const td of ui.zone.querySelectorAll(".filling")) td.classList.remove("filling");
  if (r == null) return;
  const p = range();
  const down = Math.max(r - p.r2, p.r1 - r, 0);
  const across = Math.max(c - p.c2, p.c1 - c, 0);
  if (!down && !across) {
    state.filling.to = null;
    return;
  }
  const to = down >= across
    ? { r1: Math.min(p.r1, r), r2: Math.max(p.r2, r), c1: p.c1, c2: p.c2 }
    : { r1: p.r1, r2: p.r2, c1: Math.min(p.c1, c), c2: Math.max(p.c2, c) };
  state.filling.to = to;
  for (let i = to.r1; i <= to.r2; i++) for (let j = to.c1; j <= to.c2; j++) cases[i]?.[j]?.classList.add("filling");
}

/** Goes on with the selection up to there, as a series if it is one. */
function fillTo(to) {
  const p = range();
  const along = to.c1 === p.c1 && to.c2 === p.c2 ? "row" : "col";
  const asDate = (cell) => isDate(cell) && !cell.in?.startsWith("=");
  const line = (n) => {
    const cells = [];
    if (along === "row") for (let r = p.r1; r <= p.r2; r++) cells.push(cellAt(r, n));
    else for (let c = p.c1; c <= p.c2; c++) cells.push(cellAt(n, c));
    const next = formulas.series(cells.map((x) =>
      asDate(x) ? { in: String(x.n), date: true } : { in: x?.in ?? "" }), along);
    return (i) => ({
      in: next(i) || null,
      style: styleOf(cells[((i % cells.length) + cells.length) % cells.length]),
    });
  };
  const lines = new Map();
  const at = (n) => lines.get(n) ?? lines.set(n, line(n)).get(n);
  // Only the new part: before the selection, or after it.
  const part = along === "row"
    ? to.r1 < p.r1 ? { ...to, r2: p.r1 - 1 } : { ...to, r1: p.r2 + 1 }
    : to.c1 < p.c1 ? { ...to, c2: p.c1 - 1 } : { ...to, c1: p.c2 + 1 };
  lay(part.r1, part.c1, part.r2 - part.r1 + 1, part.c2 - part.c1 + 1, (i, j) =>
    along === "row" ? at(part.c1 + j)(part.r1 + i - p.r1) : at(part.r1 + i)(part.c1 + j - p.c1));
  selectRange({ r: to.r1, c: to.c1 }, { r: to.r2, c: to.c2 });
}

/** Down to where the column beside stops. */
function fillDownAlong() {
  const p = range();
  const beside = [p.c1 - 1, p.c2 + 1].find((c) => cellAt(p.r2, c)?.in && cellAt(p.r2 + 1, c)?.in);
  if (!beside) return;
  let r = p.r2;
  while (cellAt(r + 1, beside)?.in) r++;
  fillTo({ ...p, r2: r });
}

/** Ctrl+D: the first row of the selection on all of it, or the row above. */
function fillDown() {
  const p = range();
  const from = p.r1 === p.r2 ? p.r1 - 1 : p.r1;
  if (from < 1) return;
  const first = p.r1 === p.r2 ? p.r1 : p.r1 + 1;
  lay(first, p.c1, p.r2 - first + 1, p.c2 - p.c1 + 1, (i, j) => {
    const cell = cellAt(from, p.c1 + j);
    return { in: cell?.in ? formulas.moved(again(cell), first + i - from, 0) : null, style: styleOf(cell) };
  });
}

/** Σ: the sum of the numbers above, or of those before. */
function autoSum() {
  if (isCsv()) {
    message("A .csv keeps values only: use “Save as workbook” for formulas.", true);
    return;
  }
  const p = range();
  const number = (r, c) => cellAt(r, c)?.t === "n" || cellAt(r, c)?.in?.startsWith("=");
  // Several cells chosen: their sum, just under them.
  if (p.r1 !== p.r2 && p.r2 < dimensions().rows) {
    const free = !Array.from({ length: p.c2 - p.c1 + 1 }, (_, j) => cellAt(p.r2, p.c1 + j)?.in).some(Boolean);
    const under = free ? p.r2 : p.r2 + 1;
    write(under, p.c1, [Array.from({ length: p.c2 - p.c1 + 1 }, (_, j) =>
      `=SUM(${cellName(p.r1, p.c1 + j)}:${cellName(under - 1, p.c1 + j)})`)]);
    return;
  }
  const { r, c } = state.active;
  let [r1, c1] = [r, c];
  while (r1 > 1 && number(r1 - 1, c)) r1--;
  if (r1 === r) while (c1 > 1 && number(r, c1 - 1)) c1--;
  if (r1 < r) startEdit(`=SUM(${cellName(r1, c)}:${cellName(r - 1, c)})`);
  else if (c1 < c) startEdit(`=SUM(${cellName(r, c1)}:${cellName(r, c - 1)})`);
  else startEdit("=SUM(");
}

// ---- Column widths, by their edge ------------------------------------------------------

const NEAR = 5; // px on each side of the edge
let resizing = null; // { c, x, from, width }
let edgePressed = { c: 0, t: 0 };

/** The column whose right edge is under the pointer. */
function edgeAt(e) {
  const th = e.target.closest?.("th.letter");
  if (!th) return 0;
  const box = th.getBoundingClientRect();
  const c = colHeaders.indexOf(th);
  if (box.right - e.clientX <= NEAR) return c;
  return e.clientX - box.left <= NEAR && c > 1 ? c - 1 : 0;
}

ui.zone.addEventListener("mousemove", (e) => {
  const th = e.target.closest?.("th.letter");
  if (th && !resizing) th.style.cursor = edgeAt(e) ? "col-resize" : "";
});
// Before the header's own handler, which selects the column.
ui.zone.addEventListener("mousedown", (e) => {
  const c = e.button === 0 && !isCsv() && !state.data?.readOnly ? edgeAt(e) : 0;
  if (!c) return;
  e.preventDefault();
  e.stopPropagation();
  if (state.edition) commitEdit();
  if (edgePressed.c === c && Date.now() - edgePressed.t < 400) {
    fitColumn(c);
    return;
  }
  edgePressed = { c, t: Date.now() };
  resizing = { c, x: e.clientX, from: widthOf(c), width: widthOf(c) };
}, true);
document.addEventListener("mousemove", (e) => {
  if (!resizing) return;
  resizing.width = Math.round(Math.max(24, Math.min(1000, resizing.from + e.clientX - resizing.x)));
  showWidth(resizing.c, resizing.width);
});
document.addEventListener("mouseup", () => {
  if (!resizing) return;
  const { c, from, width } = resizing;
  resizing = null;
  if (width !== from) setWidth(c, width);
});

function showWidth(c, width) {
  const table = ui.zone.querySelector(".grid");
  table.style.width = `${parseFloat(table.style.width) + width - parseFloat(colHeaders[c].style.width)}px`;
  colHeaders[c].style.width = `${width}px`;
  cases.forEach((line) => line?.[c] && (line[c].style.width = `${width}px`));
}

function setWidth(c, width) {
  showWidth(c, width);
  state.data.widths = { ...state.data.widths, [letter(c)]: width };
  if (c <= frozen.columns) drawGrid(); // the next frozen ones move
  drawn = gridLook();
  painted.clear();
  paintChanged();
  structure({ kind: "setColumnWidths", sheet: state.sheet, columns: `${letter(c)}:${letter(c)}`, widthInPixels: width });
}

/** As wide as the longest text of the column. */
function fitColumn(c) {
  let width = 0;
  for (const cell of state.cells.values()) if (cell.v && readCell(cell.a).c === c) width = Math.max(width, textWidth(cell));
  if (width) setWidth(c, Math.round(Math.max(40, Math.min(600, width + 18))));
}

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

function forgetUndo() {
  state.undo = [];
  state.redo = [];
}

function structure(edit) {
  if (isCsv() && /Sheet$/.test(edit.kind)) {
    message("A .csv holds one sheet: use “Save as workbook”.", true);
    return;
  }
  // Les adresses changent : ce que Ctrl+Z remettrait ne tombe plus juste.
  if (unsettled()) return;
  if (edit.kind !== "setColumnWidths" && edit.kind !== "setSheetSettings") {
    forgetUndo();
    if (!state.data.readOnly) state.moving = true;
  }
  state.dirty = true;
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
  forgetUndo();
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
      forgetUndo();
      // The next load asks for it by its new name.
      const shown = state.sheet === name;
      if (shown) state.sheet = fresh;
      const ok = await save([{ kind: "renameSheet", sheet: name, name: fresh }]);
      if (ok && state.charts[name]) {
        state.charts[fresh] = state.charts[name];
        delete state.charts[name];
        keepCharts();
      }
      if (shown && state.sheet === fresh) {
        if (!ok) state.sheet = name;
        keep(SETTINGS.sheet(state.current), state.sheet);
        await load();
      }
    }
    drawTabs(true);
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
  } else if (b.dataset.sum) {
    if (!state.edition) autoSum();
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

// ---- The chart of the sheet -----------------------------------------------------------
//
// One a sheet, beside it, of the cells chosen when it was made. It is kept with
// the settings of the app, not in the .xlsx: another program does not see it.

const KINDS = { columns: "Columns", bars: "Bars", lines: "Lines", share: "Share" };
let chartDrawn = "";

const chartCell = (r, c) => {
  const cell = cellAt(r, c);
  return cell && { ...cell, date: isDate(cell) };
};

function keepCharts() {
  chartDrawn = "";
  keep(SETTINGS.charts(state.current), state.charts);
  drawSheetChart();
}

function makeChart() {
  if (!state.data) return;
  const filled = parseRange(state.data.filledRange);
  if (!filled) return message("Write something first: a chart is made of cells.");
  let p = range();
  const alone = p.r1 === p.r2 && p.c1 === p.c2;
  if (alone) p = charts.around(state.active, cellAt, { r: filled.r2, c: filled.c2 });
  p = { ...p, r2: Math.min(p.r2, Math.max(filled.r2, p.r1)), c2: Math.min(p.c2, Math.max(filled.c2, p.c1)) };
  const chart = charts.readChart(p, chartCell, letter);
  if (chart.why) return message(`${chart.why} Choose some with numbers in them.`);
  // What is written under it later joins, if it went to the end of its table.
  const grows = isEmptyRow(p.r2 + 1, p);
  state.charts[state.sheet] = { range: rangeText(p), grows, kind: charts.kindFor(chart), hidden: charts.hiddenAtFirst(chart) };
  keepCharts();
}

function isEmptyRow(r, p) {
  for (let c = p.c1; c <= p.c2; c++) if (cellAt(r, c)?.v) return false;
  return true;
}

function drawSheetChart() {
  const made = state.charts[state.sheet];
  const p = made && state.data && parseRange(made.range);
  $("chart").classList.toggle("is-hidden", !p);
  $("chartButton").classList.toggle("active", !!p);
  if (!p) return void (chartDrawn = "");
  if (made.grows) while (!isEmptyRow(p.r2 + 1, p)) p.r2++;
  const chart = charts.readChart(p, chartCell, letter);
  // Drawn again only when something in it changed.
  const now = JSON.stringify([state.current, state.sheet, made, chart, charts.isLight()]);
  if (now === chartDrawn) return;
  chartDrawn = now;
  const shown = chart.series?.filter((s) => !made.hidden.includes(s.name)) ?? [];
  const names = (made.kind === "share" ? shown.slice(0, 1) : shown).map((s) => s.name);
  $("chartTitle").textContent = names.length > 2 ? state.sheet : names.join(" and ") + (chart.along && !/^(what|name|item)$/i.test(chart.along) ? ` by ${chart.along.toLowerCase()}` : "");
  $("chartKinds").textContent = "";
  for (const [kind, name] of Object.entries(KINDS)) {
    const b = el("button", `hb-chip${made.kind === kind ? " on" : ""}`, name);
    b.type = "button";
    b.setAttribute("aria-pressed", made.kind === kind);
    b.addEventListener("click", () => {
      made.kind = kind;
      keepCharts();
    });
    $("chartKinds").appendChild(b);
  }
  const notes = [`From ${rangeText(p)}.`];
  if (chart.total) notes.push("Its total is left out.");
  if (chart.cut) notes.push("Only the beginning is drawn.");
  $("chartNote").textContent = notes.join(" ");
  if (chart.why) return void ($("chartHost").textContent = chart.why);
  charts.drawChart($("chartHost"), chart, {
    kind: made.kind,
    hidden: made.hidden,
    width: $("chartHost").clientWidth || 366,
    toggle: (name) => {
      const left = chart.series.filter((s) => !made.hidden.includes(s.name) && s.name !== name);
      if (made.hidden.includes(name)) made.hidden = made.hidden.filter((x) => x !== name);
      else if (left.length) made.hidden = [...made.hidden, name];
      keepCharts();
    },
  });
}

new MutationObserver(() => {
  charts.themeChanged();
  drawSheetChart();
}).observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
$("chartButton").addEventListener("click", (e) => {
  e.stopPropagation();
  makeChart();
});
$("chartClose").addEventListener("click", () => {
  delete state.charts[state.sheet];
  keepCharts();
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

for (const t of TEMPLATES) {
  const b = el("button", "template");
  b.type = "button";
  b.append(el("strong", "", t.name), el("span", "", t.what));
  b.addEventListener("click", () => create(t.name, t));
  $("templates").appendChild(b);
  // The same from the + button, under the name.
  const start = el("button", "hb-chip start", t.name);
  start.type = "button";
  // The name keeps the keyboard, so that this stays until it is clicked.
  start.addEventListener("mousedown", (e) => e.preventDefault());
  start.addEventListener("click", () => {
    ui.create.classList.add("is-hidden");
    create(ui.name.value.trim() || t.name, t);
  });
  $("starts").appendChild(start);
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

hubio.trail.onPick((id, add) => {
  if (add) showCreate();
  else if (id && tables.has(id)) open(id);
  else if (!id && !READ_ONLY) close();
});

if (READ_ONLY) document.body.classList.add("only");
if (HUB) document.body.classList.add("in-a-hub");
renderList();
renderWorkbook();
loop();
reportBox();
window.addEventListener("resize", reportBox);
setInterval(reportBox, 2000);
