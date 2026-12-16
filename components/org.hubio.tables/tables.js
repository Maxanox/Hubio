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

const DOSSIER = "~/Documents/Tables";
const RAFRAICHIR_MS = 3000;
const LARGEUR = 90; // largeur d'une colonne par défaut, en px (celle du cœur)
const HAUTEUR = 26; // hauteur d'une ligne, en px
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
const COULEURS = [
  ["", "Default"],
  ["#E5484D", "Red"],
  ["#F5A524", "Amber"],
  ["#46A758", "Green"],
  ["#3E9BDB", "Blue"],
  ["#8E96FF", "Periwinkle"],
  ["#A78BFA", "Violet"],
  ["#A0A3AF", "Gray"],
];
const FONDS = [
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
const adresse = new URLSearchParams(location.search);
const HUB = adresse.get("hub");
const SEULE = HUB ? adresse.get("open") : null;

const $ = (id) => document.getElementById(id);
const ui = {
  liste: $("liste"), filtre: $("filtre"), pied: $("pied"), vide: $("vide"), tableau: $("tableau"),
  titre: $("titre"), chemin: $("chemin"), zone: $("zone"), corbeille: $("corbeille"),
  message: $("message"), lieu: $("lieu"), nouvelle: $("nouvelle"), creer: $("creer"), nom: $("nom"),
  menu: $("menu"), outils: $("outils"), adresse: $("adresse"), saisie: $("saisie"), revue: $("revue"),
  onglets: $("onglets"), ajoutFeuille: $("ajoutFeuille"), statut: $("statut"), enClasseur: $("enClasseur"),
  formatNom: $("formatNom"), lecture: $("lecture"),
};

/** Les classeurs connus : chemin (~/…) → { path, name, ext, size }. */
const tables = new Map();
const etat = {
  courante: null, // chemin du classeur ouvert
  feuille: null, // la feuille montrée
  data: null, // la réponse de sheet_view
  cellules: new Map(), // "B3" → cellule de data.cells
  styles: [],
  vu: Infinity, // la révision vue par l'utilisateur (Infinity : pas encore lue)
  hub: null,
  premier: true,
  dossierAbsent: false,
  actif: { r: 1, c: 1 }, // la cellule active
  fin: { r: 1, c: 1 }, // l'autre coin de la sélection
  glisse: false, // on étend la sélection à la souris
  edition: null, // { r, c, champ, barre }
  lignesMin: 0, // lignes et colonnes demandées en plus (en défilant)
  colsMin: 0,
  change: -1, // le changement montré par ‹ ›
  occupe: false, // une écriture est en route
  defaire: [], // ce que l'utilisateur peut défaire (Ctrl+Z) : des éditions
  renomme: false, // un onglet est en train d'être renommé
};

/** Les cases de la grille dessinée : td[ligne][colonne]. */
let cases = [];
let enTetesCol = [];
let enTetesLig = [];

const REGLAGES = {
  derniere: `last-table/${HUB || "all"}`,
  vu: (path) => `seen-rev/${path}`,
  feuille: (path) => `last-sheet/${path}`,
};
const garder = (cle, valeur) => hubio.storage.set(cle, valeur).catch(() => {});

// ---- Petits outils -------------------------------------------------------------

let minuterieMessage = 0;
function message(texte, erreur = false) {
  ui.message.textContent = texte;
  ui.message.className = erreur ? "erreur" : "";
  clearTimeout(minuterieMessage);
  minuterieMessage = setTimeout(() => ui.message.classList.add("cache"), erreur ? 6000 : 2500);
}

const sansAccents = (t) => t.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
const estTableau = (nom) => /\.(xlsx|csv)$/i.test(nom);
const extDe = (path) => (/\.csv$/i.test(path) ? "csv" : "xlsx");
const nomDe = (path) => path.split("/").pop().replace(/\.(xlsx|csv)$/i, "");
const el = (tag, classe, texte) => {
  const e = document.createElement(tag);
  if (classe) e.className = classe;
  if (texte != null) e.textContent = texte;
  return e;
};

/** Il y a quelques minutes, en anglais court. */
function ilYa(ms) {
  if (!ms) return "";
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  const d = Math.floor(s / 86400);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

/** Une raison lisible d'un refus du cœur. */
function raison(e) {
  const m = String(e.message || e);
  if (/baseIsNotTheRevision/.test(m)) {
    return "The sheet changed in the meantime (an agent?): it was reloaded, try again.";
  }
  return m.replace(/^edit \d+: /, "");
}

// Adresses : colonne 1 = A, 27 = AA.
function lettre(c) {
  let s = "";
  for (let n = c; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}
function numeroCol(l) {
  let n = 0;
  for (const ch of l.toUpperCase()) n = n * 26 + (ch.charCodeAt(0) - 64);
  return n;
}
const nomCase = (r, c) => `${lettre(c)}${r}`;
function lireCase(a) {
  const m = /^([A-Z]+)(\d+)$/i.exec(a || "");
  return m ? { r: Number(m[2]), c: numeroCol(m[1]) } : null;
}
function lirePlage(p) {
  const [a, b] = String(p || "").split(":");
  const x = lireCase(a);
  const y = lireCase(b || a);
  return x && y ? { r1: x.r, c1: x.c, r2: y.r, c2: y.c } : null;
}
/** La sélection : { r1, c1, r2, c2 } du haut à gauche au bas à droite. */
function plage() {
  const { actif: a, fin: f } = etat;
  return { r1: Math.min(a.r, f.r), c1: Math.min(a.c, f.c), r2: Math.max(a.r, f.r), c2: Math.max(a.c, f.c) };
}
const texteDePlage = (p) =>
  p.r1 === p.r2 && p.c1 === p.c2 ? nomCase(p.r1, p.c1) : `${nomCase(p.r1, p.c1)}:${nomCase(p.r2, p.c2)}`;

/** Les dimensions dessinées (lignes, colonnes). */
function dimensions() {
  const p = lirePlage(etat.data?.range);
  return p ? { lignes: p.r2, cols: p.c2 } : { lignes: 60, cols: 12 };
}

const celluleEn = (r, c) => etat.cellules.get(nomCase(r, c));
const styleDe = (cel) => (cel && cel.s != null ? etat.styles[cel.s] || {} : {});
const enCsv = () => etat.data?.kind === "csv";

// Couleurs : une couleur très sombre (le noir d'un fichier Excel) ne se lit
// pas sur le fond sombre de Hubio ; un fond clair demande un texte sombre.
function clarte(hex) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || "");
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

// ---- La liste des classeurs ----------------------------------------------------

async function entreesVisibles() {
  if (HUB) {
    etat.hub = await hubio.hub();
    const sorties = [];
    for (const m of etat.hub.members) {
      if (m.kind !== "file" || !estTableau(m.target)) continue;
      if (SEULE && m.target !== SEULE) continue;
      try {
        const st = await hubio.call("fs_stat", { path: m.target });
        if (st.exists && st.kind === "fichier") sorties.push({ path: m.target, size: st.size });
      } catch (e) {
        console.log(`Tables: ${m.target} unreadable (${e.message})`);
      }
    }
    return sorties;
  }
  try {
    const entrees = (await hubio.call("fs_list", { dir: DOSSIER })).entries.filter(
      (e) => e.kind === "fichier" && estTableau(e.name),
    );
    etat.dossierAbsent = false;
    return entrees.map((e) => ({ path: `${DOSSIER}/${e.name}`, size: e.size }));
  } catch (e) {
    if (/No such file|introuvable|not found|os error 2/i.test(e.message)) {
      etat.dossierAbsent = true;
      return [];
    }
    throw e;
  }
}

async function rafraichir() {
  const entrees = await entreesVisibles();
  let change = false;
  const vus = new Set();
  for (const e of entrees) {
    vus.add(e.path);
    const connue = tables.get(e.path);
    if (connue && connue.size === e.size) continue;
    if (!connue && !etat.premier && !SEULE) message(`New table: ${nomDe(e.path)}`);
    tables.set(e.path, {
      path: e.path, name: nomDe(e.path), ext: extDe(e.path), size: e.size,
      nouveau: connue ? connue.nouveau : !etat.premier,
    });
    change = true;
  }
  for (const path of [...tables.keys()]) {
    if (!vus.has(path)) {
      tables.delete(path);
      change = true;
      if (path === etat.courante) fermer();
    }
  }
  const premier = etat.premier;
  etat.premier = false;
  if (premier && SEULE && tables.has(SEULE)) await ouvrir(SEULE);
  else if (premier && SEULE) {
    ui.vide.querySelector("h2").textContent = "This table is gone";
  } else if (premier) {
    const derniere = await hubio.storage.get(REGLAGES.derniere);
    if (derniere && tables.has(derniere)) await ouvrir(derniere);
  }
  if (change || premier) afficherListe();
  // Le classeur ouvert : relu de temps en temps (un agent y écrit peut-être).
  if (etat.courante && !premier && !etat.edition && !etat.occupe && !etat.glisse && !etat.renomme) {
    await charger(true);
  }
}

function afficherListe() {
  const filtre = sansAccents(ui.filtre.value.trim());
  const toutes = [...tables.values()].sort((a, b) => a.name.localeCompare(b.name, "en") || a.ext.localeCompare(b.ext));
  const visibles = filtre ? toutes.filter((t) => sansAccents(t.name).includes(filtre)) : toutes;
  ui.liste.textContent = "";
  for (const t of visibles) {
    const b = el("button", `element${t.path === etat.courante ? " actif" : ""}`);
    b.type = "button";
    const ligne = el("div", "t", t.name);
    if (t.ext === "csv") ligne.appendChild(el("span", "ext", "csv"));
    if (t.nouveau) ligne.appendChild(el("span", "nouveau", "new"));
    b.appendChild(ligne);
    b.addEventListener("click", () => ouvrir(t.path));
    ui.liste.appendChild(b);
  }
  if (!visibles.length) {
    ui.liste.appendChild(
      el(
        "div",
        "liste-vide",
        filtre
          ? "No table matches."
          : HUB
            ? "No tables in this hub yet. Create the first one with the + button: it will be kept here."
            : "No tables yet. Create the first one with the + button.",
      ),
    );
  }
  const n = tables.size;
  const ou = HUB ? `Hub ${etat.hub ? `“${etat.hub.name}”` : ""}` : DOSSIER;
  ui.pied.textContent = `${ou} · ${n} table${n === 1 ? "" : "s"}`;
  if (HUB && etat.hub) ui.lieu.textContent = etat.hub.name;
}

// ---- Ouvrir, créer, fermer ---------------------------------------------------------

async function ouvrir(path, feuille = null) {
  if (etat.edition) await validerEdition();
  etat.courante = path;
  etat.data = null;
  etat.cellules = new Map();
  etat.vu = Infinity;
  etat.feuille = feuille;
  etat.actif = { r: 1, c: 1 };
  etat.fin = { r: 1, c: 1 };
  etat.lignesMin = 0;
  etat.colsMin = 0;
  etat.change = -1;
  etat.defaire = [];
  const t = tables.get(path);
  if (t) t.nouveau = false;
  garder(REGLAGES.derniere, path);
  afficherListe();
  afficherClasseur();
  const [vu, derniere] = await Promise.all([
    hubio.storage.get(REGLAGES.vu(path), 0).catch(() => 0),
    feuille ? Promise.resolve(feuille) : hubio.storage.get(REGLAGES.feuille(path), null).catch(() => null),
  ]);
  if (path !== etat.courante) return;
  etat.vu = Number(vu) || 0;
  etat.feuille = derniere || null;
  await charger();
  direContexte();
}

function fermer() {
  etat.courante = null;
  etat.data = null;
  etat.edition = null;
  afficherListe();
  afficherClasseur();
  direContexte();
}

/** La plage à demander : ce qui est rempli, plus une marge, plus ce qu'on a fait défiler. */
function plageDemandee() {
  const d = etat.data;
  if (!d || d.sheet !== etat.feuille) return undefined;
  const rempli = lirePlage(d.filledRange);
  const lignes = Math.min(2000, Math.max(60, (rempli ? rempli.r2 : 0) + 30, etat.lignesMin));
  const cols = Math.min(200, Math.max(12, (rempli ? rempli.c2 : 0) + 4, etat.colsMin));
  // Pas plus de 40 000 cellules à la fois (le cœur refuse au-delà).
  const l = Math.min(lignes, Math.floor(40000 / cols));
  return `A1:${nomCase(l, cols)}`;
}

/** Relit la feuille montrée. `doux` : ne redessine que si elle a changé. */
async function charger(doux = false) {
  const path = etat.courante;
  if (!path || etat.vu === Infinity) return;
  try {
    const args = { path, since: Math.max(0, etat.vu) };
    if (etat.feuille) args.sheet = etat.feuille;
    const range = plageDemandee();
    if (range) args.range = range;
    const r = await hubio.call("sheet_view", args);
    if (path !== etat.courante) return;
    // Un classeur recréé au même chemin repart de zéro.
    if (etat.vu > r.revision) {
      etat.vu = 0;
      return charger(doux);
    }
    const avant = etat.data ? JSON.stringify(etat.data) : "";
    const autreFeuille = etat.data && etat.data.sheet !== r.sheet;
    etat.data = r;
    etat.feuille = r.sheet;
    if (doux && avant === JSON.stringify(r)) return;
    etat.cellules = new Map(r.cells.map((x) => [x.a, x]));
    etat.styles = r.styles || [];
    if (autreFeuille) {
      etat.actif = { r: 1, c: 1 };
      etat.fin = { r: 1, c: 1 };
    }
    if (!etat.edition) afficherClasseur();
  } catch (e) {
    if (path !== etat.courante) return;
    // Une feuille disparue (renommée par un agent ?) : la première.
    if (etat.feuille && /no sheet|not a sheet|unknown sheet/i.test(e.message)) {
      etat.feuille = null;
      return charger(doux);
    }
    etat.data = null;
    afficherClasseur(`This table can't be read: ${raison(e)}`);
  }
}

async function creer(nom) {
  const propre = nom.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
  if (!propre) return;
  for (let i = 1; i < 100; i++) {
    const path = `${DOSSIER}/${i === 1 ? propre : `${propre} (${i})`}.xlsx`;
    if (tables.has(path)) continue;
    try {
      await hubio.call("sheet_create", { path, sheets: [{ name: "Sheet1" }] });
    } catch (e) {
      if (/already exists/i.test(e.message)) continue;
      message(raison(e), true);
      return;
    }
    tables.set(path, { path, name: nomDe(path), ext: "xlsx", size: 0 });
    await ouvrir(path);
    ui.zone.focus();
    return;
  }
  message("Pick another name.", true);
}

/** Un .csv devient un classeur .xlsx à côté (les valeurs telles quelles). */
async function enClasseur() {
  const d = etat.data;
  if (!d || !enCsv()) return;
  const rempli = lirePlage(d.filledRange);
  const montre = lirePlage(d.range);
  if (rempli && montre && (rempli.r2 > montre.r2 || rempli.c2 > montre.c2 || rempli.r2 * rempli.c2 > 10000)) {
    message("This .csv is too large to copy from here: ask Hubio to make a workbook from it.", true);
    return;
  }
  const rows = [];
  if (rempli) {
    for (let r = 1; r <= rempli.r2; r++) {
      const ligne = [];
      for (let c = 1; c <= rempli.c2; c++) ligne.push(celluleEn(r, c)?.in ?? null);
      rows.push(ligne);
    }
  }
  const base = etat.courante.replace(/\.csv$/i, "");
  for (let i = 1; i < 100; i++) {
    const path = `${i === 1 ? base : `${base} (${i})`}.xlsx`;
    if (tables.has(path)) continue;
    try {
      await hubio.call("sheet_create", { path, sheets: [{ name: d.sheet, rows }] });
    } catch (e) {
      if (/already exists/i.test(e.message)) continue;
      message(raison(e), true);
      return;
    }
    tables.set(path, { path, name: nomDe(path), ext: "xlsx", size: 0 });
    await ouvrir(path);
    message("Saved as a workbook: formulas and formatting work here.");
    return;
  }
}

function montrerCreer() {
  ui.creer.classList.remove("cache");
  ui.nom.value = "";
  ui.nom.focus();
}

let corbeilleArmee = 0;
async function mettreALaCorbeille() {
  const path = etat.courante;
  if (!path) return;
  // Deux clics : pas de boîte de dialogue (elles bloquent la vue sous Servo).
  if (Date.now() - corbeilleArmee > 4000) {
    corbeilleArmee = Date.now();
    ui.corbeille.textContent = "Click again to trash";
    setTimeout(() => (ui.corbeille.textContent = "Trash"), 4000);
    return;
  }
  corbeilleArmee = 0;
  ui.corbeille.textContent = "Trash";
  try {
    await hubio.call("fs_trash", { path });
    tables.delete(path);
    fermer();
    message("Moved to the trash.");
  } catch (e) {
    message(raison(e), true);
  }
}

// ---- Écrire ---------------------------------------------------------------------

/**
 * Envoie des éditions au cœur (par lots de 64, chacun gardé par la révision
 * du précédent), puis relit. Les écritures passent l'une après l'autre : la
 * suivante part de la révision que la précédente a rendue (taper vite ne
 * perd rien). `defaire` : une fonction, appelée au moment d'écrire, qui rend
 * les éditions remettant l'état d'avant (Ctrl+Z). Rend vrai si tout est passé.
 */
let file = Promise.resolve();
function enregistrer(edits, defaire = null) {
  const suite = file.then(() => ecrireMaintenant(edits, defaire));
  file = suite.catch(() => {});
  return suite;
}

async function ecrireMaintenant(edits, defaire) {
  const path = etat.courante;
  if (!path || !etat.data || !edits.length) return false;
  if (etat.data.readOnly) {
    message(lectureSeule(), true);
    return false;
  }
  etat.occupe = true;
  const retour = defaire ? defaire() : null;
  try {
    for (let i = 0; i < edits.length; i += MAX_EDITS) {
      const r = await hubio.call("sheet_save", { path, base: etat.data.revision, edits: edits.slice(i, i + MAX_EDITS) });
      if (path === etat.courante && etat.data) etat.data.revision = r.revision;
    }
    if (retour && retour.length) {
      etat.defaire.push(retour);
      if (etat.defaire.length > 50) etat.defaire.shift();
    }
    return true;
  } catch (e) {
    message(raison(e), true);
    return false;
  } finally {
    etat.occupe = false;
    if (path === etat.courante) await charger();
  }
}

const lectureSeule = () =>
  `This workbook has ${etat.data.readOnly.join(", ")}, which Tables can't keep yet: it opens read-only here.`;

/** Ce qu'il faut écrire pour remettre une plage comme elle est. */
function remettrePlage(p) {
  const rows = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const ligne = [];
    for (let c = p.c1; c <= p.c2; c++) ligne.push(celluleEn(r, c)?.in ?? null);
    rows.push(ligne);
  }
  return { kind: "writeCells", sheet: etat.feuille, topLeft: nomCase(p.r1, p.c1), rows };
}

/** Écrit des valeurs (comme tapées) à partir d'une cellule. */
async function ecrire(r, c, rows) {
  const largeur = Math.max(...rows.map((l) => l.length));
  const p = { r1: r, c1: c, r2: r + rows.length - 1, c2: c + largeur - 1 };
  const valeurs = rows.map((l) => {
    const pleine = l.map((v) => (v === "" || v == null ? null : v));
    while (pleine.length < largeur) pleine.push(null);
    return pleine;
  });
  // Tout de suite à l'écran, en attendant le calcul du cœur.
  for (let i = 0; i < valeurs.length; i++) {
    for (let j = 0; j < largeur; j++) {
      const td = cases[r + i]?.[c + j];
      if (td) td.firstChild.textContent = valeurs[i][j] ?? "";
    }
  }
  return enregistrer([{ kind: "writeCells", sheet: etat.feuille, topLeft: nomCase(r, c), rows: valeurs }], () =>
    p.r2 - p.r1 + 1 <= 2000 ? [remettrePlage(p)] : null);
}

async function effacerSelection() {
  const p = plage();
  const vide = [...etat.cellules.values()].every((x) => {
    const q = lireCase(x.a);
    return !x.in || q.r < p.r1 || q.r > p.r2 || q.c < p.c1 || q.c > p.c2;
  });
  if (vide) return;
  // Remettre plus de 10 000 cellules d'un coup : trop pour une écriture.
  const petit = (p.r2 - p.r1 + 1) * (p.c2 - p.c1 + 1) <= 10000;
  await enregistrer([{ kind: "clearCells", sheet: etat.feuille, range: texteDePlage(p) }], () =>
    petit ? [remettrePlage(p)] : null);
}

async function defaireDernier() {
  const edits = etat.defaire.pop();
  if (!edits) {
    message("Nothing to undo.");
    return;
  }
  // Une remise qui échoue (la feuille a changé de forme) est oubliée.
  await enregistrer(edits);
}

async function formater(format) {
  if (enCsv()) {
    message("A .csv keeps values only: use “Save as workbook” for formatting.", true);
    return;
  }
  await enregistrer([{ kind: "formatCells", sheet: etat.feuille, ranges: [texteDePlage(plage())], format }]);
}

function basculer(cle, f) {
  const s = styleDe(celluleEn(etat.actif.r, etat.actif.c));
  formater({ [f]: !s[cle] });
}

// ---- Ce qu'un agent a changé -----------------------------------------------------
//
// sheet_view donne, depuis la révision vue, chaque cellule qu'un agent a
// changée (et que l'utilisateur n'a pas retouchée) : sa feuille, son
// adresse, son contenu d'avant. Défaire = réécrire le contenu d'avant.

const changements = () => etat.data?.changes || [];
const changementsIci = () => changements().filter((x) => x.sheet === etat.feuille);
const changementEn = (r, c) => changementsIci().find((x) => x.cell === nomCase(r, c));

function editionDefaire(x) {
  return { kind: "writeCells", sheet: x.sheet, topLeft: x.cell, rows: [[x.before ?? null]] };
}

async function defaireChangement(x) {
  await enregistrer([editionDefaire(x)]);
}

async function toutDefaire() {
  // Une feuille que l'agent a retirée ou renommée ne se remet pas ici.
  const tous = changements().filter((x) => etat.data.sheets.includes(x.sheet));
  if (!tous.length) return;
  const ok = await enregistrer(tous.map(editionDefaire));
  if (!ok) return;
  if (changements().length >= 2000) message("The first 2,000 changes were undone: Undo all again for the rest.");
  else message(`${tous.length} change${tous.length === 1 ? "" : "s"} undone.`);
}

async function toutGarder() {
  if (!etat.data) return;
  etat.vu = etat.data.revision;
  etat.change = -1;
  await garder(REGLAGES.vu(etat.courante), etat.vu);
  await charger();
}

function allerAuChange(pas) {
  const liste = changements();
  if (!liste.length) return;
  etat.change = (etat.change + pas + liste.length) % liste.length;
  const x = liste[etat.change];
  const q = lireCase(x.cell);
  if (x.sheet !== etat.feuille) {
    changerDeFeuille(x.sheet).then(() => choisir(q.r, q.c));
  } else {
    choisir(q.r, q.c);
  }
}

function barreRevue() {
  const liste = changements();
  ui.revue.textContent = "";
  ui.revue.classList.toggle("cache", !liste.length);
  if (!liste.length) return;
  const ici = changementEn(etat.actif.r, etat.actif.c);
  ui.revue.appendChild(el("span", "revue-point"));
  const texte = el("span", "revue-texte");
  if (ici) {
    const avant = ici.before == null || ici.before === "" ? "empty" : `“${ici.before}”`;
    texte.textContent = `${ici.cell} was ${avant} before the agent (${ilYa(ici.at)})`;
  } else {
    const feuilles = new Set(liste.map((x) => x.sheet)).size;
    texte.textContent = `An agent changed ${liste.length} cell${liste.length === 1 ? "" : "s"}${
      feuilles > 1 ? ` in ${feuilles} sheets` : ""
    }`;
  }
  ui.revue.appendChild(texte);
  const nav = el("span", "revue-nav");
  for (const [t, pas, titre] of [["‹", -1, "Previous change"], ["›", 1, "Next change"]]) {
    const b = el("button", "hb-btn quiet revue-fleche", t);
    b.title = titre;
    b.addEventListener("click", () => allerAuChange(pas));
    nav.appendChild(b);
  }
  ui.revue.appendChild(nav);
  if (ici) {
    const b = el("button", "hb-btn quiet", "Undo this");
    b.addEventListener("click", () => defaireChangement(ici));
    ui.revue.appendChild(b);
  }
  const tout = el("button", "hb-btn quiet", "Undo all");
  tout.addEventListener("click", toutDefaire);
  ui.revue.appendChild(tout);
  const garde = el("button", "hb-btn primary", "Keep all");
  garde.addEventListener("click", toutGarder);
  ui.revue.appendChild(garde);
}

// ---- La grille ------------------------------------------------------------------------

function afficherClasseur(erreur) {
  const ouvert = !!etat.courante;
  ui.vide.classList.toggle("cache", ouvert);
  ui.tableau.classList.toggle("cache", !ouvert);
  if (!ouvert) return;
  const t = tables.get(etat.courante);
  ui.titre.textContent = t ? t.name : nomDe(etat.courante);
  ui.chemin.textContent = etat.courante;
  ui.enClasseur.classList.toggle("cache", !enCsv());
  ui.outils.classList.toggle("eteint", enCsv() || !!etat.data?.readOnly);
  ui.lecture.classList.toggle("cache", !etat.data?.readOnly);
  if (etat.data?.readOnly) ui.lecture.textContent = lectureSeule();
  if (erreur || !etat.data) {
    cases = [];
    ui.zone.textContent = "";
    ui.zone.appendChild(el("div", erreur ? "chargement erreur" : "chargement", erreur || "Loading…"));
    ui.onglets.textContent = "";
    barreRevue();
    return;
  }
  dessinerOnglets();
  dessinerGrille();
  barreRevue();
  peindreSelection();
}

function dessinerOnglets() {
  ui.onglets.textContent = "";
  const parFeuille = new Map();
  for (const x of changements()) parFeuille.set(x.sheet, (parFeuille.get(x.sheet) || 0) + 1);
  for (const nom of etat.data.sheets) {
    const b = el("button", `onglet${nom === etat.feuille ? " actif" : ""}`);
    b.type = "button";
    b.appendChild(el("span", "", nom));
    if (parFeuille.get(nom)) b.appendChild(el("span", "onglet-point"));
    b.addEventListener("click", () => {
      if (nom === etat.feuille) menuFeuille(nom, b);
      else changerDeFeuille(nom);
    });
    b.addEventListener("dblclick", () => renommerFeuille(nom, b));
    b.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      menuFeuille(nom, b);
    });
    ui.onglets.appendChild(b);
  }
  ui.ajoutFeuille.classList.toggle("cache", enCsv());
}

async function changerDeFeuille(nom) {
  if (etat.edition) await validerEdition();
  etat.feuille = nom;
  etat.lignesMin = 0;
  etat.colsMin = 0;
  etat.actif = { r: 1, c: 1 };
  etat.fin = { r: 1, c: 1 };
  garder(REGLAGES.feuille(etat.courante), nom);
  await charger();
  direContexte();
}

function dessinerGrille() {
  const d = etat.data;
  const { lignes, cols } = dimensions();
  const defilement = { top: ui.zone.scrollTop, left: ui.zone.scrollLeft };
  // Un <table> mis en blocs et en lignes flex (tables.css) : sous Servo, une
  // case de tableau ne sert pas de repère au sticky (en-têtes, volets figés)
  // ni à un enfant en position: absolute. Les largeurs vont donc sur chaque
  // case, et non sur un <colgroup>.
  const table = el("table", "grille");
  const largeurs = [44];
  let largeurTotale = 44;
  for (let c = 1; c <= cols; c++) {
    const w = Number(d.widths?.[lettre(c)]) || LARGEUR;
    largeurs.push(w);
    largeurTotale += w;
  }
  const largeur = (x, c) => (x.style.width = `${largeurs[c]}px`);
  table.style.width = `${largeurTotale}px`;

  const thead = el("thead");
  const tr = el("tr");
  const coin = el("th", "coin");
  largeur(coin, 0);
  coin.addEventListener("mousedown", (e) => {
    e.preventDefault();
    choisirPlage({ r: 1, c: 1 }, { r: lignes, c: cols });
  });
  tr.appendChild(coin);
  enTetesCol = [null];
  for (let c = 1; c <= cols; c++) {
    const th = el("th", "lettre", lettre(c));
    largeur(th, c);
    th.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const p = plage();
      if (e.button === 0 && p.r1 === 1 && p.r2 === lignes && p.c1 === c && p.c2 === c && !e.shiftKey) {
        menuColonne(c, th);
        return;
      }
      if (e.shiftKey) choisirPlage({ r: 1, c: etat.actif.c }, { r: lignes, c });
      else choisirPlage({ r: 1, c }, { r: lignes, c });
    });
    th.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      menuColonne(c, th);
    });
    enTetesCol.push(th);
    tr.appendChild(th);
  }
  thead.appendChild(tr);
  table.appendChild(thead);

  const tbody = el("tbody");
  cases = [null];
  enTetesLig = [null];
  for (let r = 1; r <= lignes; r++) {
    const ligne = el("tr");
    const th = el("th", "numero", String(r));
    largeur(th, 0);
    th.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const p = plage();
      if (e.button === 0 && p.c1 === 1 && p.c2 === cols && p.r1 === r && p.r2 === r && !e.shiftKey) {
        menuLigne(r, th);
        return;
      }
      if (e.shiftKey) choisirPlage({ r: etat.actif.r, c: 1 }, { r, c: cols });
      else choisirPlage({ r, c: 1 }, { r, c: cols });
    });
    th.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      menuLigne(r, th);
    });
    enTetesLig.push(th);
    ligne.appendChild(th);
    const rangee = [null];
    for (let c = 1; c <= cols; c++) {
      const td = el("td", "case");
      largeur(td, c);
      td.appendChild(el("div", "v"));
      peindreCase(td, r, c);
      td.dataset.r = r;
      td.dataset.c = c;
      rangee.push(td);
      ligne.appendChild(td);
    }
    cases.push(rangee);
    tbody.appendChild(ligne);
  }
  table.appendChild(tbody);
  ui.zone.textContent = "";
  ui.zone.appendChild(table);
  ui.zone.scrollTop = defilement.top;
  ui.zone.scrollLeft = defilement.left;
  figer();
}

/** Le contenu et l'apparence d'une case, d'après la cellule du cœur. */
function peindreCase(td, r, c) {
  const cel = celluleEn(r, c);
  const s = styleDe(cel);
  const v = td.firstChild;
  v.textContent = cel?.v ?? "";
  let classe = "case";
  if (cel?.t === "n") classe += " nombre";
  else if (cel?.t === "b") classe += " logique";
  else if (cel?.t === "e") classe += " erreur";
  if (s.b) classe += " gras";
  if (s.i) classe += " italique";
  if (s.wrap) classe += " retour";
  if (s.h) classe += ` h-${s.h}`;
  if (changementEn(r, c)) classe += " agent";
  td.className = classe;
  const deco = [s.u ? "underline" : "", s.x ? "line-through" : ""].filter(Boolean).join(" ");
  v.style.textDecoration = deco || "";
  const fond = s.fill && clarte(s.fill) != null ? s.fill : "";
  td.style.backgroundColor = fond; // sans effacer le coin « agent » (background-image)
  let couleur = s.color && clarte(s.color) != null && clarte(s.color) > 0.3 ? s.color : "";
  if (fond && clarte(fond) > 0.6) couleur = s.color && clarte(s.color) < 0.5 ? s.color : "#1B1C22";
  v.style.color = couleur;
  const x = changementEn(r, c);
  td.title = x ? `Agent · ${ilYa(x.at)} · was ${x.before == null || x.before === "" ? "empty" : `“${x.before}”`}` : "";
}

/** Les lignes et colonnes figées restent en haut et à gauche au défilement. */
function figer() {
  const d = etat.data;
  const fr = Math.min(d.frozenRows || 0, cases.length - 1);
  const fc = Math.min(d.frozenColumns || 0, (cases[1]?.length || 1) - 1);
  if (!fr && !fc) return;
  const tete = ui.zone.querySelector("thead tr");
  let haut = tete ? tete.getBoundingClientRect().height : HAUTEUR;
  for (let r = 1; r <= fr; r++) {
    const h = enTetesLig[r].getBoundingClientRect().height;
    // La ligne entière colle en haut (une case collante resterait prise
    // dans sa ligne) ; ses cases prennent le fond.
    const ligne = enTetesLig[r].parentElement;
    ligne.style.top = `${haut}px`;
    ligne.classList.add("fige-ligne");
    for (const x of [enTetesLig[r], ...cases[r].slice(1)]) x.classList.add("fige-l");
    haut += h;
  }
  if (fr) for (const x of [enTetesLig[fr], ...cases[fr].slice(1)]) x.classList.add("fige-bord-l");
  let gauche = 44;
  for (let c = 1; c <= fc; c++) {
    const w = enTetesCol[c].getBoundingClientRect().width;
    for (let r = 1; r < cases.length; r++) {
      cases[r][c].style.left = `${gauche}px`;
      cases[r][c].classList.add("fige-c");
      if (c === fc) cases[r][c].classList.add("fige-bord-c");
    }
    enTetesCol[c].style.left = `${gauche}px`;
    enTetesCol[c].classList.add("fige-c");
    gauche += w;
  }
}

/** Marque la sélection, met à jour la barre de formule et le statut. */
function peindreSelection() {
  if (!cases.length) return;
  for (const td of ui.zone.querySelectorAll(".choisie, .active")) td.classList.remove("choisie", "active");
  for (const th of ui.zone.querySelectorAll("th.dans")) th.classList.remove("dans");
  const p = plage();
  const { lignes, cols } = dimensions();
  for (let r = p.r1; r <= Math.min(p.r2, lignes); r++) {
    enTetesLig[r]?.classList.add("dans");
    for (let c = p.c1; c <= Math.min(p.c2, cols); c++) cases[r]?.[c]?.classList.add("choisie");
  }
  for (let c = p.c1; c <= Math.min(p.c2, cols); c++) enTetesCol[c]?.classList.add("dans");
  const td = cases[etat.actif.r]?.[etat.actif.c];
  if (td) td.classList.add("active");
  ui.adresse.textContent = texteDePlage(p);
  const cel = celluleEn(etat.actif.r, etat.actif.c);
  if (!etat.edition || !etat.edition.barre) ui.saisie.value = cel?.in ?? "";
  const s = styleDe(cel);
  for (const b of ui.outils.querySelectorAll("[data-f]")) {
    const cle = { bold: "b", italic: "i", underline: "u", strike: "x", wrap: "wrap" }[b.dataset.f];
    b.classList.toggle("allume", !!s[cle]);
  }
  for (const b of ui.outils.querySelectorAll("[data-h]")) b.classList.toggle("allume", s.h === b.dataset.h);
  const fmt = FORMATS.find((f) => f[0] === (s.fmt || "general"));
  ui.formatNom.textContent = fmt ? fmt[1].replace(", 2 decimals", "") : "Custom";
  statut();
  barreRevue();
}

/** En bas à droite : somme, moyenne et nombre des cellules choisies. */
function statut() {
  const p = plage();
  ui.statut.textContent = "";
  if (p.r1 === p.r2 && p.c1 === p.c2) return;
  let n = 0;
  let nombres = 0;
  let somme = 0;
  let lisible = true;
  for (const cel of etat.cellules.values()) {
    const q = lireCase(cel.a);
    if (!cel.in || q.r < p.r1 || q.r > p.r2 || q.c < p.c1 || q.c > p.c2) continue;
    n++;
    if (cel.t !== "n") continue;
    if (typeof cel.n !== "number") lisible = false;
    else {
      nombres++;
      somme += cel.n;
    }
  }
  if (!n) return;
  const f = (x) => x.toLocaleString("en", { maximumFractionDigits: 6 });
  const morceaux = [];
  if (nombres && lisible) morceaux.push(`Sum ${f(somme)}`, `Average ${f(somme / nombres)}`);
  morceaux.push(`Count ${n}`);
  ui.statut.textContent = morceaux.join(" · ");
}

// ---- Choisir, éditer ----------------------------------------------------------------

function voir(r, c) {
  const td = cases[r]?.[c];
  if (!td) return;
  const z = ui.zone.getBoundingClientRect();
  const b = td.getBoundingClientRect();
  const tete = HAUTEUR + 2;
  if (b.top < z.top + tete) ui.zone.scrollTop -= z.top + tete - b.top;
  else if (b.bottom > z.bottom) ui.zone.scrollTop += b.bottom - z.bottom;
  if (b.left < z.left + 44) ui.zone.scrollLeft -= z.left + 44 - b.left;
  else if (b.right > z.right) ui.zone.scrollLeft += b.right - z.right;
}

function choisir(r, c, etendre = false) {
  const { lignes, cols } = dimensions();
  r = Math.max(1, r);
  c = Math.max(1, c);
  // Au-delà de ce qui est dessiné : on demande plus de lignes ou de colonnes.
  if (r > lignes || c > cols) {
    etat.lignesMin = Math.max(etat.lignesMin, r + 30);
    etat.colsMin = Math.max(etat.colsMin, c + 4);
    charger().then(() => voir(r, c));
  }
  if (etendre) etat.fin = { r, c };
  else {
    etat.actif = { r, c };
    etat.fin = { r, c };
  }
  peindreSelection();
  voir(etendre ? r : etat.actif.r, etendre ? c : etat.actif.c);
  direContexteBientot();
}

function choisirPlage(a, b) {
  etat.actif = a;
  etat.fin = b;
  peindreSelection();
  direContexteBientot();
}

function commencerEdition(debut = null, barre = false) {
  if (!etat.data) return;
  if (etat.data.readOnly) {
    message(lectureSeule(), true);
    if (barre) ui.saisie.blur();
    return;
  }
  const { r, c } = etat.actif;
  etat.fin = { r, c };
  peindreSelection();
  if (barre) {
    etat.edition = { r, c, champ: ui.saisie, barre: true };
    return;
  }
  const td = cases[r]?.[c];
  if (!td) return;
  const cel = celluleEn(r, c);
  const champ = el("input", "editeur");
  champ.type = "text";
  champ.spellcheck = false;
  champ.value = debut != null ? debut : cel?.in ?? "";
  td.classList.add("edition");
  td.appendChild(champ);
  etat.edition = { r, c, champ, barre: false };
  ui.saisie.value = champ.value;
  champ.addEventListener("input", () => (ui.saisie.value = champ.value));
  champ.addEventListener("keydown", touchesEdition);
  champ.addEventListener("blur", () => setTimeout(() => {
    if (etat.edition && etat.edition.champ === champ && document.activeElement !== ui.saisie) validerEdition();
  }, 0));
  champ.focus();
  const n = champ.value.length;
  champ.setSelectionRange(n, n);
}

function touchesEdition(e) {
  if (e.key === "Enter") {
    e.preventDefault();
    validerEdition(e.shiftKey ? -1 : 1, "ligne");
  } else if (e.key === "Tab") {
    e.preventDefault();
    validerEdition(e.shiftKey ? -1 : 1, "col");
  } else if (e.key === "Escape") {
    e.preventDefault();
    annulerEdition();
  }
}

function finirEdition() {
  const ed = etat.edition;
  etat.edition = null;
  if (ed && !ed.barre) {
    ed.champ.remove();
    cases[ed.r]?.[ed.c]?.classList.remove("edition");
  }
  return ed;
}

function annulerEdition() {
  const ed = finirEdition();
  if (!ed) return;
  ui.saisie.value = celluleEn(ed.r, ed.c)?.in ?? "";
  if (ed.barre) ui.saisie.blur();
  ui.zone.focus();
}

async function validerEdition(pas = 0, sens = "ligne") {
  const ed = etat.edition;
  if (!ed) return;
  const texte = ed.champ.value;
  finirEdition();
  ui.zone.focus();
  const avant = celluleEn(ed.r, ed.c)?.in ?? "";
  if (pas) choisir(sens === "ligne" ? ed.r + pas : ed.r, sens === "col" ? ed.c + pas : ed.c);
  if (texte === avant) return;
  if (enCsv() && texte.startsWith("=")) {
    message("A .csv keeps values only: use “Save as workbook” for formulas.", true);
    return;
  }
  await ecrire(ed.r, ed.c, [[texte]]);
}

// La grille : souris.
ui.zone.addEventListener("mousedown", (e) => {
  const td = e.target.closest("td.case");
  if (!td || e.button !== 0) return;
  if (etat.edition && !etat.edition.barre && td.contains(etat.edition.champ)) return;
  e.preventDefault();
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  // Une formule en cours : un clic ajoute l'adresse de la case.
  const ed = etat.edition;
  if (ed && ed.champ.value.startsWith("=") && /[=(,+\-*/:]$/.test(ed.champ.value)) {
    ed.champ.value += nomCase(r, c);
    if (!ed.barre) ui.saisie.value = ed.champ.value;
    ed.champ.focus();
    return;
  }
  if (ed) validerEdition();
  ui.zone.focus();
  choisir(r, c, e.shiftKey);
  etat.glisse = true;
});
ui.zone.addEventListener("mouseover", (e) => {
  if (!etat.glisse) return;
  const td = e.target.closest("td.case");
  if (!td) return;
  const r = Number(td.dataset.r);
  const c = Number(td.dataset.c);
  if (r === etat.fin.r && c === etat.fin.c) return;
  etat.fin = { r, c };
  peindreSelection();
});
document.addEventListener("mouseup", () => {
  if (etat.glisse) {
    etat.glisse = false;
    direContexteBientot();
  }
});
ui.zone.addEventListener("dblclick", (e) => {
  const td = e.target.closest("td.case");
  if (!td) return;
  choisir(Number(td.dataset.r), Number(td.dataset.c));
  commencerEdition();
});
// Plus bas : plus de lignes.
ui.zone.addEventListener("scroll", () => {
  const z = ui.zone;
  if (etat.occupe || !etat.data) return;
  const { lignes, cols } = dimensions();
  if (z.scrollTop + z.clientHeight > z.scrollHeight - 300 && lignes < 2000) {
    etat.lignesMin = lignes + 60;
    charger();
  } else if (z.scrollLeft + z.clientWidth > z.scrollWidth - 200 && cols < 200) {
    etat.colsMin = cols + 6;
    charger();
  }
});

// La barre de formule.
ui.saisie.addEventListener("focus", () => {
  if (!etat.data) return;
  if (etat.edition && !etat.edition.barre) {
    // On passe de la case à la barre : même texte, même édition.
    const texte = etat.edition.champ.value;
    finirEdition();
    ui.saisie.value = texte;
  }
  if (!etat.edition) commencerEdition(null, true);
});
ui.saisie.addEventListener("keydown", (e) => {
  if (!etat.edition) commencerEdition(null, true);
  touchesEdition(e);
});
ui.saisie.addEventListener("blur", () => setTimeout(() => {
  if (etat.edition && etat.edition.barre && document.activeElement !== ui.saisie) validerEdition();
}, 0));

// Le clavier, hors édition.
document.addEventListener("keydown", (e) => {
  const cible = e.target;
  const ctrl = e.ctrlKey || e.metaKey;
  if (ctrl && e.key.toLowerCase() === "n" && !e.shiftKey) {
    e.preventDefault();
    montrerCreer();
    return;
  }
  if (e.key === "Escape" && !ui.menu.classList.contains("cache")) {
    fermerMenu();
    return;
  }
  if (!etat.data || etat.edition) return;
  if (cible && cible !== ui.zone && cible !== document.body && /INPUT|TEXTAREA|BUTTON/.test(cible.tagName)) return;
  const { r, c } = etat.actif;
  const f = etat.fin;
  const fleches = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };
  if (fleches[e.key]) {
    e.preventDefault();
    const [dr, dc] = fleches[e.key];
    if (e.shiftKey) choisir(f.r + dr, f.c + dc, true);
    else choisir(r + dr, c + dc);
  } else if (e.key === "Tab") {
    e.preventDefault();
    choisir(r, c + (e.shiftKey ? -1 : 1));
  } else if (e.key === "Enter" || e.key === "F2") {
    e.preventDefault();
    commencerEdition();
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    effacerSelection();
  } else if (ctrl && e.key.toLowerCase() === "z") {
    e.preventDefault();
    defaireDernier();
  } else if (ctrl && e.key.toLowerCase() === "b") {
    e.preventDefault();
    basculer("b", "bold");
  } else if (ctrl && e.key.toLowerCase() === "i") {
    e.preventDefault();
    basculer("i", "italic");
  } else if (ctrl && e.key.toLowerCase() === "u") {
    e.preventDefault();
    basculer("u", "underline");
  } else if (ctrl && e.key.toLowerCase() === "a") {
    e.preventDefault();
    const { lignes, cols } = dimensions();
    choisirPlage({ r: 1, c: 1 }, { r: lignes, c: cols });
  } else if (e.key.length === 1 && !ctrl && !e.altKey) {
    // Taper remplace le contenu : la touche est passée tout de suite (sous
    // Servo, le champ ne la recevrait pas).
    e.preventDefault();
    commencerEdition(e.key);
  }
});

// Copier, couper, coller : du texte séparé par des tabulations (Excel, Sheets).
function texteDeSelection(p, champ = "v") {
  const lignes = [];
  for (let r = p.r1; r <= p.r2; r++) {
    const l = [];
    for (let c = p.c1; c <= p.c2; c++) l.push(celluleEn(r, c)?.[champ] ?? "");
    lignes.push(l.join("\t"));
  }
  return lignes.join("\n");
}
document.addEventListener("copy", (e) => {
  if (!etat.data || etat.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  e.preventDefault();
  e.clipboardData.setData("text/plain", texteDeSelection(plage()));
});
document.addEventListener("cut", (e) => {
  if (!etat.data || etat.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  e.preventDefault();
  e.clipboardData.setData("text/plain", texteDeSelection(plage()));
  effacerSelection();
});
document.addEventListener("paste", (e) => {
  if (!etat.data || etat.edition || (e.target && /INPUT|TEXTAREA/.test(e.target.tagName))) return;
  const texte = e.clipboardData?.getData("text/plain");
  if (!texte) return;
  e.preventDefault();
  const rows = texte.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n").map((l) => l.split("\t"));
  if (rows.length * Math.max(...rows.map((l) => l.length)) > 10000) {
    message("Paste at most 10,000 cells at once.", true);
    return;
  }
  const p = plage();
  ecrire(p.r1, p.c1, rows);
});

// ---- Barre d'outils, menus ---------------------------------------------------------

function fermerMenu() {
  ui.menu.classList.add("cache");
  ui.menu.textContent = "";
}

function ouvrirMenu(ancre, remplir) {
  ui.menu.textContent = "";
  ui.menu.className = "menu";
  remplir(ui.menu);
  ui.menu.classList.remove("cache");
  const b = ancre.getBoundingClientRect();
  const m = ui.menu.getBoundingClientRect();
  ui.menu.style.left = `${Math.max(8, Math.min(b.left, window.innerWidth - m.width - 8))}px`;
  const bas = b.bottom + 4;
  ui.menu.style.top = `${bas + m.height > window.innerHeight - 8 ? Math.max(8, b.top - m.height - 4) : bas}px`;
}

function article(menu, texte, action, classe = "", indice = "") {
  const b = el("button", `article ${classe}`);
  b.type = "button";
  b.appendChild(el("span", "", texte));
  if (indice) b.appendChild(el("span", "indice", indice));
  b.addEventListener("click", () => {
    fermerMenu();
    action();
  });
  menu.appendChild(b);
}
const trait = (menu) => menu.appendChild(el("div", "menu-trait"));
const titreMenu = (menu, t) => menu.appendChild(el("div", "menu-titre", t));

function structure(edit) {
  if (enCsv() && /Sheet$/.test(edit.kind)) {
    message("A .csv holds one sheet: use “Save as workbook”.", true);
    return;
  }
  // Les adresses changent : ce que Ctrl+Z remettrait ne tombe plus juste.
  if (edit.kind !== "setColumnWidths" && edit.kind !== "setSheetSettings") etat.defaire = [];
  return enregistrer([edit]);
}

function menuColonne(c, ancre) {
  const p = plage();
  const [a, b] = p.r1 === 1 && p.c1 <= c && c <= p.c2 ? [p.c1, p.c2] : [c, c];
  const n = b - a + 1;
  const nom = a === b ? lettre(a) : `${lettre(a)}:${lettre(b)}`;
  ouvrirMenu(ancre, (menu) => {
    titreMenu(menu, `Column${n > 1 ? "s" : ""} ${nom}`);
    article(menu, `Insert ${n} left`, () =>
      structure({ kind: "insertColumns", sheet: etat.feuille, besideColumn: lettre(a), side: "left", count: n }));
    article(menu, `Insert ${n} right`, () =>
      structure({ kind: "insertColumns", sheet: etat.feuille, besideColumn: lettre(b), side: "right", count: n }));
    trait(menu);
    for (const [t, w] of [["Narrow", 60], ["Normal", LARGEUR], ["Wide", 160], ["Extra wide", 260]]) {
      article(menu, `Width: ${t}`, () =>
        structure({ kind: "setColumnWidths", sheet: etat.feuille, columns: `${lettre(a)}:${lettre(b)}`, widthInPixels: w }));
    }
    trait(menu);
    article(menu, `Freeze up to ${lettre(b)}`, () =>
      structure({ kind: "setSheetSettings", sheet: etat.feuille, lastFrozenColumn: lettre(b) }));
    trait(menu);
    article(menu, `Delete column${n > 1 ? "s" : ""} ${nom}`, () =>
      structure({ kind: "deleteColumns", sheet: etat.feuille, columns: `${lettre(a)}:${lettre(b)}` }), "danger");
  });
}

function menuLigne(r, ancre) {
  const p = plage();
  const [a, b] = p.c1 === 1 && p.r1 <= r && r <= p.r2 ? [p.r1, p.r2] : [r, r];
  const n = b - a + 1;
  const nom = a === b ? `${a}` : `${a}:${b}`;
  ouvrirMenu(ancre, (menu) => {
    titreMenu(menu, `Row${n > 1 ? "s" : ""} ${nom}`);
    article(menu, `Insert ${n} above`, () =>
      structure({ kind: "insertRows", sheet: etat.feuille, besideRow: a, side: "above", count: n }));
    article(menu, `Insert ${n} below`, () =>
      structure({ kind: "insertRows", sheet: etat.feuille, besideRow: b, side: "below", count: n }));
    trait(menu);
    article(menu, `Freeze up to row ${b}`, () =>
      structure({ kind: "setSheetSettings", sheet: etat.feuille, lastFrozenRow: b }));
    trait(menu);
    article(menu, `Delete row${n > 1 ? "s" : ""} ${nom}`, () =>
      structure({ kind: "deleteRows", sheet: etat.feuille, rows: `${a}:${b}` }), "danger");
  });
}

function menuFeuille(nom, ancre) {
  ouvrirMenu(ancre, (menu) => {
    titreMenu(menu, nom);
    article(menu, "Rename", () => renommerFeuille(nom, ancre));
    if (etat.data.sheets.length > 1) {
      trait(menu);
      article(menu, "Delete sheet", () => supprimerFeuille(nom), "danger");
    }
  });
}

let feuilleArmee = { nom: null, t: 0 };
function supprimerFeuille(nom) {
  // Deux fois : pas de boîte de dialogue sous Servo.
  if (feuilleArmee.nom !== nom || Date.now() - feuilleArmee.t > 5000) {
    feuilleArmee = { nom, t: Date.now() };
    message(`Delete “${nom}” and its cells? Choose Delete sheet again to confirm.`);
    return;
  }
  feuilleArmee = { nom: null, t: 0 };
  const reste = etat.data.sheets.find((x) => x !== nom);
  etat.feuille = reste;
  etat.defaire = [];
  enregistrer([{ kind: "deleteSheet", sheet: nom }]);
}

function renommerFeuille(nom, onglet) {
  if (enCsv()) return;
  const champ = el("input", "onglet-champ");
  champ.value = nom;
  etat.renomme = true;
  onglet.replaceWith(champ);
  champ.focus();
  champ.select();
  let fini = false;
  const finir = async (garderNom) => {
    if (fini) return;
    fini = true;
    etat.renomme = false;
    const neuf = champ.value.trim();
    if (garderNom && neuf && neuf !== nom) {
      etat.defaire = [];
      const ok = await enregistrer([{ kind: "renameSheet", sheet: nom, name: neuf }]);
      if (ok && etat.feuille === nom) {
        etat.feuille = neuf;
        garder(REGLAGES.feuille(etat.courante), neuf);
        await charger();
      }
    }
    dessinerOnglets();
  };
  champ.addEventListener("keydown", (e) => {
    if (e.key === "Enter") finir(true);
    if (e.key === "Escape") finir(false);
  });
  champ.addEventListener("blur", () => finir(true));
}

async function ajouterFeuille() {
  if (!etat.data || enCsv()) return;
  let n = etat.data.sheets.length + 1;
  const pris = new Set(etat.data.sheets.map((x) => x.toLowerCase()));
  while (pris.has(`sheet${n}`)) n++;
  const nom = `Sheet${n}`;
  const ok = await enregistrer([{ kind: "addSheet", name: nom }]);
  if (ok) await changerDeFeuille(nom);
}

function menuCouleurs(ancre, liste, cle) {
  ouvrirMenu(ancre, (menu) => {
    menu.classList.add("etroit");
    const grille = el("div", "pastilles");
    for (const [hex, nom] of liste) {
      const b = el("button", `pastille${hex ? "" : " aucune"}`);
      b.type = "button";
      b.title = nom;
      if (hex) b.style.background = hex;
      b.addEventListener("click", () => {
        fermerMenu();
        formater({ [cle]: hex });
      });
      grille.appendChild(b);
    }
    menu.appendChild(grille);
  });
}

function menuFormat(ancre) {
  ouvrirMenu(ancre, (menu) => {
    for (const [fmt, nom, exemple] of FORMATS) {
      article(menu, nom, () => formater({ numberFormat: fmt }), "", exemple);
    }
  });
}

function menuFiger(ancre) {
  const { r, c } = etat.actif;
  const d = etat.data;
  ouvrirMenu(ancre, (menu) => {
    titreMenu(menu, "Rows");
    for (const [t, n] of [["No rows", 0], ["1 row", 1], ["2 rows", 2], [`Up to row ${r}`, r]]) {
      article(menu, t, () => structure({ kind: "setSheetSettings", sheet: etat.feuille, lastFrozenRow: n }),
        d.frozenRows === n ? "coche" : "");
    }
    trait(menu);
    titreMenu(menu, "Columns");
    for (const [t, n] of [["No columns", 0], ["1 column", 1], [`Up to ${lettre(c)}`, c]]) {
      article(menu, t, () => structure({ kind: "setSheetSettings", sheet: etat.feuille, lastFrozenColumn: n ? lettre(n) : "" }),
        d.frozenColumns === n ? "coche" : "");
    }
  });
}

ui.outils.addEventListener("mousedown", (e) => e.preventDefault());
ui.outils.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b || !etat.data) return;
  if (b.dataset.f) {
    const cle = { bold: "b", italic: "i", underline: "u", strike: "x", wrap: "wrap" }[b.dataset.f];
    basculer(cle, b.dataset.f);
  } else if (b.dataset.h) {
    const s = styleDe(celluleEn(etat.actif.r, etat.actif.c));
    formater({ horizontal: s.h === b.dataset.h ? "general" : b.dataset.h });
  } else if (b.dataset.fmt) {
    formater({ numberFormat: b.dataset.fmt });
  } else if (b.dataset.menu === "couleur") {
    menuCouleurs(b, COULEURS, "textColor");
  } else if (b.dataset.menu === "fond") {
    menuCouleurs(b, FONDS, "fillColor");
  } else if (b.dataset.menu === "format") {
    menuFormat(b);
  } else if (b.dataset.menu === "figer") {
    menuFiger(b);
  }
});

document.addEventListener("mousedown", (e) => {
  if (ui.menu.classList.contains("cache") || ui.menu.contains(e.target)) return;
  if (e.target.closest("th, .outil, .onglet")) return;
  fermerMenu();
});

// ---- Ce que l'utilisateur regarde, pour Hubio ----------------------------------------
//
// Le classeur ouvert, sa feuille et la plage choisie (avec ses valeurs) :
// Hubio, ouvert par-dessus (Super+K), les montre en pastille et les joint à
// la demande. Dit au cœur quand ça change.

let contexteDit = "";

function selectionCourante() {
  if (!etat.data) return "";
  const p = plage();
  const { lignes, cols } = dimensions();
  const q = { r1: p.r1, c1: p.c1, r2: Math.min(p.r2, lignes), c2: Math.min(p.c2, cols) };
  const ou = `${etat.feuille}!${texteDePlage(p)}`;
  if (q.r1 === q.r2 && q.c1 === q.c2) {
    const cel = celluleEn(q.r1, q.c1);
    if (!cel?.in) return `${ou} (empty)`;
    return cel.in.startsWith("=") ? `${ou} = ${cel.v}  (formula ${cel.in})` : `${ou}: ${cel.v}`;
  }
  // Une colonne ou une ligne entière : seulement la partie remplie.
  const rempli = lirePlage(etat.data.filledRange);
  if (rempli) {
    q.r2 = Math.min(q.r2, rempli.r2);
    q.c2 = Math.min(q.c2, rempli.c2);
  }
  if (q.r2 < q.r1 || q.c2 < q.c1) return `${ou} (empty)`;
  return `${ou}, from ${nomCase(q.r1, q.c1)}, tab-separated:\n${texteDeSelection(q)}`;
}

function direContexte() {
  const path = etat.courante;
  const ctx = path
    ? {
        path,
        title: nomDe(path),
        selection: Array.from(selectionCourante()).slice(0, 8001).join("") || undefined,
      }
    : null;
  const cle = JSON.stringify(ctx);
  if (cle === contexteDit) return;
  contexteDit = cle;
  (ctx ? hubio.context.set(ctx) : hubio.context.clear()).catch((e) => {
    contexteDit = "";
    console.log(`Tables: context not sent (${e.message})`);
  });
}

let contexteMinuteur = 0;
function direContexteBientot() {
  clearTimeout(contexteMinuteur);
  contexteMinuteur = setTimeout(direContexte, 120);
}
window.addEventListener("focus", () => {
  contexteDit = "";
  direContexte();
});
setInterval(direContexte, 1500);

// ---- Démarrage -------------------------------------------------------------------

async function boucle() {
  try {
    await rafraichir();
  } catch (e) {
    ui.liste.textContent = "";
    ui.liste.appendChild(el("div", "liste-vide", `Tables unreadable: ${e.message}`));
  }
  setTimeout(boucle, RAFRAICHIR_MS);
}

// La boîte du contenu : l'accueil y centre sa barre d'intention.
let boiteDite = "";
function direBoite() {
  const r = $("principal").getBoundingClientRect();
  const cle = `${Math.round(r.left)}:${Math.round(r.width)}`;
  if (cle !== boiteDite && r.width > 0) {
    boiteDite = cle;
    hubio.contentBox(r.left + 16, r.width - 32);
  }
}

ui.nouvelle.addEventListener("click", montrerCreer);
ui.creer.addEventListener("submit", (e) => {
  e.preventDefault();
  const nom = ui.nom.value;
  ui.creer.classList.add("cache");
  creer(nom);
});
ui.nom.addEventListener("keydown", (e) => {
  if (e.key === "Escape") ui.creer.classList.add("cache");
});
ui.nom.addEventListener("blur", () => setTimeout(() => ui.creer.classList.add("cache"), 150));
ui.filtre.addEventListener("input", afficherListe);
ui.filtre.addEventListener("focus", () => ui.filtre.parentElement.classList.add("focus"));
ui.filtre.addEventListener("blur", () => ui.filtre.parentElement.classList.remove("focus"));
ui.corbeille.addEventListener("click", mettreALaCorbeille);
ui.enClasseur.addEventListener("click", enClasseur);
ui.ajoutFeuille.addEventListener("click", ajouterFeuille);

if (SEULE) document.body.classList.add("seule");
if (HUB) document.body.classList.add("dans-un-hub");
afficherListe();
afficherClasseur();
boucle();
direBoite();
window.addEventListener("resize", direBoite);
setInterval(direBoite, 2000);
