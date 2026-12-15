// Tables : la logique de l'app. Tout accès aux tableaux passe par
// hubio.call (hubio.js), donc par le cœur, qui vérifie les droits de l'app.
//
// Un tableau est un fichier .csv à colonnes typées (texte, nombre, date,
// oui/non, liste). Le cœur garde chaque ligne avec un identifiant stable et
// sait qui l'a changée en dernier (table_rows) : l'app édite une cellule à
// la fois (table_save, gardé par l'empreinte de la ligne : une ligne qu'un
// agent a changée entre-temps n'est pas écrasée). Ce qu'un agent a changé
// depuis la dernière visite est marqué (cellules d'avant barrées, lignes
// ajoutées, lignes retirées en fantôme), et se défait ligne par ligne.
"use strict";

const DOSSIER = "~/Documents/Tables";
const RAFRAICHIR_MS = 3000;
const TYPES = [
  ["text", "Text", "Aa"],
  ["number", "Number", "#"],
  ["date", "Date", "◷"],
  ["bool", "Yes / no", "✓"],
  ["select", "Choice", "▾"],
];
const typeDe = (t) => TYPES.find((x) => x[0] === t) || TYPES[0];

// Ouverte seule : tous les tableaux de ~/Documents/Tables. Vue d'un hub
// (?hub=…) : les tableaux rangés dans le hub ; ?open=<chemin> : celui-là seul.
const adresse = new URLSearchParams(location.search);
const HUB = adresse.get("hub");
const SEULE = HUB ? adresse.get("open") : null;

const $ = (id) => document.getElementById(id);
const ui = {
  liste: $("liste"), filtre: $("filtre"), pied: $("pied"), vide: $("vide"), tableau: $("tableau"),
  titre: $("titre"), chemin: $("chemin"), zone: $("zone"), corbeille: $("corbeille"),
  message: $("message"), lieu: $("lieu"), nouvelle: $("nouvelle"), creer: $("creer"), nom: $("nom"),
  filtreLignes: $("filtreLignes"), supprimerLignes: $("supprimerLignes"), menu: $("menu"),
};

/** Les tableaux connus : chemin (~/…) → { path, name, size }. */
const tables = new Map();
const etat = {
  courante: null, // chemin du tableau ouvert
  data: null, // la réponse de table_rows : { rev, columns, rows, removed }
  vu: Infinity, // la version vue par l'utilisateur (Infinity : pas encore lue)
  hub: null,
  premier: true,
  dossierAbsent: false,
  actif: null, // la cellule active : { id, col }
  edition: null, // la cellule éditée : { id, col }
  lignes: new Set(), // les lignes sélectionnées (par leur numéro)
  ancre: null, // la dernière ligne cliquée (pour Maj+clic)
  tri: null, // { col, sens: 1 | -1 } : vue seulement, le fichier ne change pas
  change: -1, // le changement montré par ‹ ›
  occupe: false, // une écriture est en route
};

/** Pendant qu'on redessine : un champ retiré ne s'enregistre pas. */
let redessin = false;

const REGLAGES = {
  derniere: `last-table/${HUB || "all"}`,
  vu: (path) => `seen-rev/${path}`,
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
const estTableau = (nom) => /\.csv$/i.test(nom);
const nomDe = (path) => path.split("/").pop().replace(/\.csv$/i, "");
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
  if (/changed since|fingerprint|not as read|\bbase\b/i.test(m)) {
    return "This row changed in the meantime (an agent?): it was reloaded, try again.";
  }
  return m.replace(/^edit \d+: /, "");
}

/** La valeur d'une cellule en texte (pour l'afficher, la chercher, la dire). */
function texteDe(v) {
  if (v == null) return "";
  if (typeof v === "boolean") return v ? "Yes" : "No";
  return String(v);
}

/** Une valeur affichée : les nombres avec séparateurs, le reste tel quel. */
function affiche(col, v) {
  if (v == null || v === "") return "";
  if (col.type === "number" && typeof v === "number") {
    return v.toLocaleString("en", { maximumFractionDigits: 10 });
  }
  return texteDe(v);
}

// ---- La liste des tableaux -----------------------------------------------------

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
    tables.set(e.path, { path: e.path, name: nomDe(e.path), size: e.size, nouveau: !connue && !etat.premier });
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
  // Le tableau ouvert : relu de temps en temps (un agent y écrit peut-être).
  if (etat.courante && !premier && !etat.edition && !etat.occupe) await charger(true);
}

function afficherListe() {
  const filtre = sansAccents(ui.filtre.value.trim());
  const toutes = [...tables.values()].sort((a, b) => a.name.localeCompare(b.name, "en"));
  const visibles = filtre ? toutes.filter((t) => sansAccents(t.name).includes(filtre)) : toutes;
  ui.liste.textContent = "";
  for (const t of visibles) {
    const b = el("button", `element${t.path === etat.courante ? " actif" : ""}`);
    b.type = "button";
    const ligne = el("div", "t", t.name);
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

async function ouvrir(path) {
  if (etat.edition) await validerEdition();
  etat.courante = path;
  etat.data = null;
  etat.vu = Infinity;
  etat.actif = null;
  etat.lignes.clear();
  etat.tri = null;
  etat.change = -1;
  ui.filtreLignes.value = "";
  const t = tables.get(path);
  if (t) t.nouveau = false;
  garder(REGLAGES.derniere, path);
  afficherListe();
  afficherTableau();
  const vu = await hubio.storage.get(REGLAGES.vu(path), 0).catch(() => 0);
  if (path !== etat.courante) return;
  etat.vu = Number(vu) || 0;
  await charger();
  direContexte();
}

function fermer() {
  etat.courante = null;
  etat.data = null;
  etat.edition = null;
  etat.actif = null;
  etat.lignes.clear();
  afficherListe();
  afficherTableau();
  direContexte();
}

/** Relit le tableau ouvert. `doux` : seulement s'il a changé. */
async function charger(doux = false) {
  const path = etat.courante;
  if (!path || etat.vu === Infinity) return;
  try {
    const r = await hubio.call("table_rows", { path, since: Math.max(0, etat.vu) });
    if (path !== etat.courante) return;
    // Un tableau recréé au même chemin repart de zéro.
    if (etat.vu > r.rev) {
      etat.vu = 0;
      return charger(doux);
    }
    const avant = etat.data ? JSON.stringify(etat.data) : "";
    etat.data = r;
    if (doux && avant === JSON.stringify(r)) return;
    // Ce qui n'existe plus n'est plus sélectionné.
    const ids = new Set(r.rows.map((x) => x.id));
    if (etat.actif && (!ids.has(etat.actif.id) || !r.columns.some((c) => c.name === etat.actif.col))) {
      etat.actif = null;
    }
    for (const id of [...etat.lignes]) if (!ids.has(id)) etat.lignes.delete(id);
    if (etat.edition && !ids.has(etat.edition.id)) etat.edition = null;
    if (!etat.edition) afficherTableau();
  } catch (e) {
    if (path !== etat.courante) return;
    etat.data = null;
    afficherTableau(`This table can't be read: ${raison(e)}`);
  }
}

async function creer(nom) {
  const propre = nom.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
  if (!propre) return;
  for (let i = 1; i < 100; i++) {
    const path = `${DOSSIER}/${i === 1 ? propre : `${propre} (${i})`}.csv`;
    if (tables.has(path)) continue;
    try {
      await hubio.call("table_create", {
        path,
        columns: [
          { name: "Name", type: "text" },
          { name: "Notes", type: "text" },
        ],
        rows: [{}],
      });
    } catch (e) {
      if (/already exists/i.test(e.message)) continue;
      message(raison(e), true);
      return;
    }
    tables.set(path, { path, name: nomDe(path), size: 0 });
    await ouvrir(path);
    etat.actif = { id: etat.data?.rows[0]?.id, col: "Name" };
    if (etat.actif.id) commencerEdition(etat.actif.id, "Name");
    return;
  }
  message("Pick another name.", true);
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

/** Envoie des opérations au cœur, puis relit. Rend vrai si c'est passé. */
async function enregistrer(edits) {
  const path = etat.courante;
  if (!path || !edits.length) return false;
  etat.occupe = true;
  try {
    // D'un seul appel (tout ou rien) jusqu'à 200 opérations, la limite du cœur.
    for (let i = 0; i < edits.length; i += 200) {
      await hubio.call("table_save", { path, edits: edits.slice(i, i + 200) });
    }
    return true;
  } catch (e) {
    message(raison(e), true);
    return false;
  } finally {
    etat.occupe = false;
    await charger();
  }
}

const ligneDe = (id) => etat.data?.rows.find((r) => r.id === id);
const colonneDe = (nom) => etat.data?.columns.find((c) => c.name === nom);

async function ecrireCellule(id, col, valeur) {
  const r = ligneDe(id);
  if (!r) return;
  const avant = r.values[col];
  if (texteDe(avant) === texteDe(valeur) && (avant ?? "") === (valeur ?? "")) return;
  await enregistrer([{ op: "update_row", id, base: r.base, values: { [col]: valeur } }]);
}

async function ajouterLigne(apres) {
  const dernier = etat.data?.rows[etat.data.rows.length - 1];
  const after = apres || dernier?.id;
  const ok = await enregistrer([after ? { op: "add_row", values: {}, after } : { op: "add_row", values: {} }]);
  if (!ok || !etat.data) return;
  // La ligne neuve : juste après `after`, ou la dernière.
  const i = after ? etat.data.rows.findIndex((r) => r.id === after) + 1 : etat.data.rows.length - 1;
  const neuve = etat.data.rows[i];
  if (neuve) {
    etat.actif = { id: neuve.id, col: etat.data.columns[0].name };
    commencerEdition(neuve.id, etat.data.columns[0].name);
  }
}

async function supprimerLignes() {
  const ids = [...etat.lignes];
  const edits = ids.map((id) => ligneDe(id)).filter(Boolean).map((r) => ({ op: "delete_row", id: r.id, base: r.base }));
  etat.lignes.clear();
  if (await enregistrer(edits)) message(`${edits.length} row${edits.length > 1 ? "s" : ""} deleted.`);
}

// ---- Ce qu'un agent a changé ---------------------------------------------------------
//
// Depuis la dernière visite : un trait dans la marge des lignes changées,
// dans une ligne retouchée la valeur d'avant barrée au-dessus de la neuve,
// les lignes retirées en fantôme à leur place. Chaque ligne se défait d'un
// clic (↺) ; « Keep all » garde tout.

const parAgent = (r) => r.by === "agent" && (r.change === "edited" || r.change === "added");
const retirees = () => etat.data?.removed || [];

function operationDefaire(r) {
  if (r.change === "added") return { op: "delete_row", id: r.id, base: r.base };
  if (r.change === "edited" && r.before) {
    // Seulement les valeurs qui ont changé, dans les colonnes qui existent encore.
    const values = {};
    for (const c of etat.data.columns) {
      if (c.name in r.before && texteDe(r.before[c.name]) !== texteDe(r.values[c.name])) {
        values[c.name] = r.before[c.name];
      }
    }
    return Object.keys(values).length ? { op: "update_row", id: r.id, base: r.base, values } : null;
  }
  return null;
}

function operationRemettre(g) {
  const values = {};
  for (const c of etat.data.columns) if (g.values && c.name in g.values) values[c.name] = g.values[c.name];
  const premier = etat.data.rows[0];
  if (g.after && ligneDe(g.after)) return { op: "add_row", values, after: g.after };
  if (!g.after && premier) return { op: "add_row", values, before: premier.id };
  return { op: "add_row", values };
}

/** Tout défaire : les lignes retirées d'abord (leurs ancres existent encore),
 *  celles qui suivent une ligne à rebours (chacune se pose juste après
 *  elle), celles du haut dans l'ordre (chacune avant la première ligne
 *  d'origine), puis le reste. */
function toutDefaire() {
  const ops = [];
  for (const g of retirees().filter((g) => !g.after || !ligneDe(g.after))) ops.push(operationRemettre(g));
  for (const g of [...retirees()].reverse().filter((g) => g.after && ligneDe(g.after))) ops.push(operationRemettre(g));
  for (const r of etat.data.rows.filter(parAgent)) {
    const op = operationDefaire(r);
    if (op) ops.push(op);
  }
  return ops;
}

function marquerVu() {
  if (!etat.courante || !etat.data) return;
  etat.vu = etat.data.rev;
  etat.change = -1;
  garder(REGLAGES.vu(etat.courante), etat.vu);
  charger();
}

function allerAuChange(pas) {
  const liste = [...ui.zone.querySelectorAll("tr.change")];
  if (!liste.length) return;
  etat.change = (etat.change + pas + liste.length) % liste.length;
  for (const x of ui.zone.querySelectorAll("tr.vise")) x.classList.remove("vise");
  liste[etat.change].classList.add("vise");
  liste[etat.change].scrollIntoView({ block: "center", behavior: "smooth" });
}

function barreRevue() {
  const changes = etat.data.rows.filter(parAgent);
  const n = changes.length + retirees().length;
  if (!n) return null;
  const barre = el("div", "revue");
  barre.appendChild(el("span", "revue-point"));
  const quand = Math.max(0, ...changes.map((r) => r.at || 0));
  barre.appendChild(
    el("span", "revue-texte", `An agent changed ${n} row${n > 1 ? "s" : ""}` + (quand ? ` · ${ilYa(quand)}` : "")),
  );
  const nav = el("span", "revue-nav");
  for (const [signe, pas, titre] of [["‹", -1, "Previous change"], ["›", 1, "Next change"]]) {
    const b = el("button", "hb-btn quiet revue-fleche", signe);
    b.title = titre;
    b.addEventListener("click", () => allerAuChange(pas));
    nav.appendChild(b);
  }
  barre.appendChild(nav);
  if (toutDefaire().length) {
    const d = el("button", "hb-btn quiet", "Undo all");
    d.addEventListener("click", () => enregistrer(toutDefaire()));
    barre.appendChild(d);
  }
  const k = el("button", "hb-btn primary", "Keep all");
  k.addEventListener("click", marquerVu);
  barre.appendChild(k);
  return barre;
}

// ---- La grille ------------------------------------------------------------------------

/** Les lignes montrées : filtrées, triées (la vue seulement). */
function lignesMontrees() {
  let rows = etat.data.rows.map((r, i) => ({ r, n: i + 1 }));
  const f = sansAccents(ui.filtreLignes.value.trim());
  if (f) rows = rows.filter(({ r }) => sansAccents(Object.values(r.values).map(texteDe).join(" ")).includes(f));
  if (etat.tri) {
    const { col, sens } = etat.tri;
    const c = colonneDe(col);
    const cle = (v) => (v == null || v === "" ? null : v);
    rows.sort((a, b) => {
      const x = cle(a.r.values[col]);
      const y = cle(b.r.values[col]);
      if (x === null || y === null) return x === y ? 0 : x === null ? 1 : -1; // vides à la fin
      if (c && (c.type === "number" || c.type === "bool")) return (Number(x) - Number(y)) * sens;
      return String(x).localeCompare(String(y), "en", { numeric: true }) * sens;
    });
  }
  return rows;
}

/** Redessine le tableau. Un champ retiré par le redessin ne s'enregistre
 *  pas (son blur n'est pas une sortie de l'utilisateur). */
function afficherTableau(erreur) {
  const avant = redessin;
  redessin = true;
  try {
    dessiner(erreur);
  } finally {
    redessin = avant;
  }
}

function dessiner(erreur) {
  const ouvert = Boolean(etat.courante);
  ui.vide.classList.toggle("cache", ouvert);
  ui.tableau.classList.toggle("cache", !ouvert);
  if (!ouvert) return;
  ui.titre.textContent = nomDe(etat.courante);
  ui.chemin.textContent = etat.courante;
  document.title = `${nomDe(etat.courante)} · Tables`;
  const n = etat.lignes.size;
  ui.supprimerLignes.classList.toggle("cache", !n);
  ui.supprimerLignes.textContent = `Delete ${n} row${n > 1 ? "s" : ""}`;
  ui.zone.textContent = "";
  if (erreur) {
    ui.zone.appendChild(el("div", "vide", erreur));
    return;
  }
  if (!etat.data) {
    ui.zone.appendChild(el("div", "chargement", "Loading…"));
    return;
  }
  const revue = barreRevue();
  if (revue) ui.zone.appendChild(revue);
  const cols = etat.data.columns;
  const grille = el("table", "grille");
  // ---- En-tête : le nom et le type de chaque colonne ; un clic ouvre son menu.
  const tete = el("thead");
  const tr = el("tr");
  tr.appendChild(el("th", "num"));
  for (const c of cols) {
    const th = el("th", `col t-${c.type || "text"}`);
    const b = el("button", "entete-col");
    b.type = "button";
    b.appendChild(el("span", "type", typeDe(c.type)[2]));
    b.appendChild(el("span", "nom-col", c.name));
    if (etat.tri && etat.tri.col === c.name) b.appendChild(el("span", "tri", etat.tri.sens > 0 ? "↑" : "↓"));
    b.title = `${c.name} · ${typeDe(c.type)[1]}${c.options?.length ? `: ${c.options.join(", ")}` : ""}`;
    b.addEventListener("click", (e) => menuColonne(c, e.currentTarget));
    th.appendChild(b);
    tr.appendChild(th);
  }
  const plus = el("th", "ajout-col");
  const bp = el("button", "entete-col", "+");
  bp.type = "button";
  bp.title = "Add a column";
  bp.addEventListener("click", (e) => menuNouvelleColonne(e.currentTarget));
  plus.appendChild(bp);
  tr.appendChild(plus);
  tete.appendChild(tr);
  grille.appendChild(tete);
  // ---- Les lignes, et les fantômes des lignes retirées à leur place.
  const corps = el("tbody");
  const montrees = lignesMontrees();
  const brut = !etat.tri && !ui.filtreLignes.value.trim();
  const fantomes = new Map();
  for (const g of retirees()) {
    const cle = brut && g.after && ligneDe(g.after) ? g.after : brut && !g.after ? "" : "fin";
    if (!fantomes.has(cle)) fantomes.set(cle, []);
    fantomes.get(cle).push(g);
  }
  const poserFantomes = (cle) => {
    for (const g of fantomes.get(cle) || []) corps.appendChild(ligneRetiree(g, cols));
  };
  poserFantomes("");
  for (const { r, n } of montrees) {
    corps.appendChild(ligne(r, n, cols));
    poserFantomes(r.id);
  }
  poserFantomes("fin");
  grille.appendChild(corps);
  const enveloppe = el("div", "enveloppe");
  enveloppe.appendChild(grille);
  ui.zone.appendChild(enveloppe);
  const ajouter = el("button", "ajouter", "+ New row");
  ajouter.type = "button";
  ajouter.addEventListener("click", () => ajouterLigne());
  ui.zone.appendChild(ajouter);
  if (!montrees.length && !brut) ui.zone.appendChild(el("div", "liste-vide", "No row matches."));
  // La cellule éditée reprend son champ.
  if (etat.edition) {
    const champ = ui.zone.querySelector(".cellule .editeur");
    if (champ) champ.focus();
  }
}

function ligne(r, n, cols) {
  const tr = el("tr");
  tr.dataset.id = r.id;
  const agent = parAgent(r);
  if (agent) tr.classList.add("change", r.change === "added" ? "ajoutee" : "retouchee");
  if (etat.lignes.has(r.id)) tr.classList.add("choisie");
  const num = el("td", "num");
  const b = el("button", "numero", String(n));
  b.type = "button";
  b.title = "Select the row (Shift: a range)";
  b.addEventListener("click", (e) => choisirLigne(r.id, e));
  num.appendChild(b);
  if (agent) {
    const op = operationDefaire(r);
    if (op) {
      const u = el("button", "change-defaire", "↺");
      u.type = "button";
      u.title = `${r.change === "added" ? "Remove this row" : "Undo this change"}${r.at ? ` (${ilYa(r.at)})` : ""}`;
      u.addEventListener("click", () => enregistrer([op]));
      num.appendChild(u);
    }
  }
  tr.appendChild(num);
  for (const c of cols) tr.appendChild(cellule(r, c));
  tr.appendChild(el("td", "fin"));
  return tr;
}

function cellule(r, c) {
  const td = el("td", `cellule t-${c.type || "text"}`);
  const v = r.values[c.name];
  const actif = etat.actif && etat.actif.id === r.id && etat.actif.col === c.name;
  if (actif) td.classList.add("active");
  if (etat.edition && etat.edition.id === r.id && etat.edition.col === c.name) {
    td.classList.add("edition");
    td.appendChild(editeur(r, c));
    return td;
  }
  // Une valeur qu'un agent a changée : celle d'avant, barrée, au-dessus.
  if (r.change === "edited" && r.by === "agent" && r.before && c.name in r.before) {
    const avant = r.before[c.name];
    if (texteDe(avant) !== texteDe(v)) {
      td.classList.add("modifiee");
      if (texteDe(avant) !== "") td.appendChild(el("del", "avant", affiche(c, avant)));
    }
  }
  if (c.type === "bool") {
    const t = el("button", `case${v === true ? " oui" : ""}`);
    t.type = "button";
    t.title = v === true ? "Yes" : "No";
    t.addEventListener("click", (e) => {
      e.stopPropagation();
      etat.actif = { id: r.id, col: c.name };
      ecrireCellule(r.id, c.name, v !== true);
    });
    td.appendChild(t);
  } else if (c.type === "select" && v != null && v !== "") {
    td.appendChild(el("span", "puce", texteDe(v)));
  } else {
    td.appendChild(el("span", "valeur", affiche(c, v)));
  }
  td.addEventListener("click", () => {
    if (actif && c.type !== "bool") commencerEdition(r.id, c.name);
    else activer(r.id, c.name);
  });
  td.addEventListener("dblclick", () => c.type !== "bool" && commencerEdition(r.id, c.name));
  return td;
}

function ligneRetiree(g, cols) {
  const tr = el("tr", "change retiree");
  const num = el("td", "num");
  const u = el("button", "change-defaire", "↺");
  u.type = "button";
  u.title = "Put this row back";
  u.addEventListener("click", () => enregistrer([operationRemettre(g)]));
  num.appendChild(u);
  tr.appendChild(num);
  for (const c of cols) {
    const td = el("td", `cellule t-${c.type || "text"}`);
    td.appendChild(el("del", "valeur", g.values ? affiche(c, g.values[c.name]) : ""));
    tr.appendChild(td);
  }
  tr.appendChild(el("td", "fin"));
  return tr;
}

// ---- Choisir, éditer ----------------------------------------------------------------

function activer(id, col) {
  etat.actif = { id, col };
  etat.lignes.clear();
  afficherTableau();
  direContexte();
}

function choisirLigne(id, e) {
  const ordre = lignesMontrees().map(({ r }) => r.id);
  if (e.shiftKey && etat.ancre && ordre.includes(etat.ancre)) {
    const [a, b] = [ordre.indexOf(etat.ancre), ordre.indexOf(id)].sort((x, y) => x - y);
    etat.lignes = new Set(ordre.slice(a, b + 1));
  } else if (e.ctrlKey || e.metaKey) {
    if (etat.lignes.has(id)) etat.lignes.delete(id);
    else etat.lignes.add(id);
    etat.ancre = id;
  } else {
    etat.lignes = new Set(etat.lignes.size === 1 && etat.lignes.has(id) ? [] : [id]);
    etat.ancre = id;
  }
  etat.actif = null;
  afficherTableau();
  direContexte();
}

/** `debut` : le texte tapé sur la cellule, qui remplace sa valeur. */
function commencerEdition(id, col, debut = null) {
  const c = colonneDe(col);
  if (!c || c.type === "bool") return;
  etat.actif = { id, col };
  etat.edition = { id, col, debut };
  afficherTableau();
}

function editeur(r, c) {
  const v = r.values[c.name];
  let champ;
  if (c.type === "select") {
    champ = el("select", "editeur");
    const vide = el("option", null, "—");
    vide.value = "";
    champ.appendChild(vide);
    for (const o of c.options || []) {
      const opt = el("option", null, o);
      opt.value = o;
      champ.appendChild(opt);
    }
    champ.value = texteDe(v);
    champ.addEventListener("change", () => validerEdition());
  } else {
    champ = el("input", "editeur");
    champ.type = "text";
    champ.value = v == null ? "" : String(v);
    if (c.type === "date") champ.placeholder = "YYYY-MM-DD";
    if (c.type === "number") champ.inputMode = "decimal";
  }
  champ.setAttribute("autocomplete", "off");
  champ.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      validerEdition(e.shiftKey ? -1 : 1, "ligne");
    } else if (e.key === "Tab") {
      e.preventDefault();
      validerEdition(e.shiftKey ? -1 : 1, "colonne");
    } else if (e.key === "Escape") {
      e.preventDefault();
      etat.edition = null;
      afficherTableau();
    }
    e.stopPropagation();
  });
  champ.addEventListener("blur", () => {
    // Le redessin retire le champ : ce n'est pas une sortie de l'utilisateur.
    if (!redessin && etat.edition) validerEdition();
  });
  const debut = etat.edition && etat.edition.debut;
  if (debut != null && champ.tagName === "INPUT") {
    champ.value = debut;
    etat.edition.debut = null;
  }
  setTimeout(() => {
    champ.focus();
    if (debut != null && champ.setSelectionRange) champ.setSelectionRange(champ.value.length, champ.value.length);
    else if (champ.select) champ.select();
  }, 0);
  return champ;
}

/** Enregistre la cellule éditée ; `pas` et `sens` : où aller ensuite. */
async function validerEdition(pas = 0, sens = "ligne") {
  const ed = etat.edition;
  if (!ed) return;
  const champ = ui.zone.querySelector(".cellule .editeur");
  const valeur = champ ? champ.value : null;
  etat.edition = null;
  const suivant = pas ? voisin(ed, pas, sens) : null;
  if (suivant) etat.actif = suivant;
  afficherTableau();
  if (valeur !== null) {
    const c = colonneDe(ed.col);
    const r = ligneDe(ed.id);
    const avant = r ? r.values[ed.col] : null;
    const pareil = (avant == null ? "" : String(avant)) === valeur;
    if (!pareil) await ecrireCellule(ed.id, ed.col, valeur === "" ? null : valeur);
    else if (c && suivant) afficherTableau();
  }
  if (suivant && sens === "colonne") commencerEdition(suivant.id, suivant.col);
  direContexte();
}

/** La cellule voisine, dans la vue (filtre et tri compris). */
function voisin(pos, pas, sens) {
  const ordre = lignesMontrees().map(({ r }) => r.id);
  const cols = etat.data.columns.map((c) => c.name);
  let i = ordre.indexOf(pos.id);
  let j = cols.indexOf(pos.col);
  if (i < 0 || j < 0) return null;
  if (sens === "colonne") {
    j += pas;
    if (j >= cols.length) {
      j = 0;
      i += 1;
    } else if (j < 0) {
      j = cols.length - 1;
      i -= 1;
    }
  } else {
    i += pas;
  }
  if (i < 0 || i >= ordre.length) return null;
  return { id: ordre[i], col: cols[j] };
}

// Les flèches déplacent la cellule active ; Entrée (ou une lettre) l'édite ;
// Suppr la vide ; Échap défait la sélection.
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
    e.preventDefault();
    montrerCreer();
    return;
  }
  const dansUnChamp = ["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement?.tagName);
  if (dansUnChamp || !etat.data) return;
  if (e.key === "Escape") {
    etat.actif = null;
    etat.lignes.clear();
    fermerMenu();
    afficherTableau();
    direContexte();
    return;
  }
  if ((e.key === "Delete" || e.key === "Backspace") && etat.lignes.size) {
    e.preventDefault();
    supprimerLignes();
    return;
  }
  const a = etat.actif;
  if (!a) return;
  const fleches = { ArrowDown: [1, "ligne"], ArrowUp: [-1, "ligne"], ArrowRight: [1, "colonne"], ArrowLeft: [-1, "colonne"] };
  if (fleches[e.key]) {
    e.preventDefault();
    const v = voisin(a, ...fleches[e.key]);
    if (v) activer(v.id, v.col);
    return;
  }
  const c = colonneDe(a.col);
  if (e.key === "Enter" || e.key === "F2") {
    e.preventDefault();
    if (c?.type === "bool") ecrireCellule(a.id, a.col, ligneDe(a.id)?.values[a.col] !== true);
    else commencerEdition(a.id, a.col);
  } else if (e.key === " " && c?.type === "bool") {
    e.preventDefault();
    ecrireCellule(a.id, a.col, ligneDe(a.id)?.values[a.col] !== true);
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    ecrireCellule(a.id, a.col, null);
  } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey && c && c.type !== "bool" && c.type !== "select") {
    // Taper sur une cellule commence à l'éditer avec ce caractère.
    e.preventDefault();
    commencerEdition(a.id, a.col, e.key);
  }
});

// ---- Menus des colonnes ------------------------------------------------------------

function fermerMenu() {
  ui.menu.classList.add("cache");
  ui.menu.textContent = "";
}

function ouvrirMenu(ancre, remplir) {
  ui.menu.textContent = "";
  remplir(ui.menu);
  ui.menu.classList.remove("cache");
  const r = ancre.getBoundingClientRect();
  const largeur = ui.menu.offsetWidth || 240;
  ui.menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - largeur - 8))}px`;
  ui.menu.style.top = `${r.bottom + 4}px`;
}

function article(menu, texte, action, classe = "") {
  const b = el("button", `article ${classe}`, texte);
  b.type = "button";
  b.addEventListener("click", action);
  menu.appendChild(b);
  return b;
}

function menuColonne(c, ancre) {
  ouvrirMenu(ancre, (menu) => {
    menu.appendChild(el("div", "menu-titre", `${typeDe(c.type)[1]}${c.options?.length ? ` · ${c.options.join(", ")}` : ""}`));
    article(menu, "Sort ascending", () => trier(c.name, 1));
    article(menu, "Sort descending", () => trier(c.name, -1));
    if (etat.tri) article(menu, "Original order", () => trier(null));
    menu.appendChild(el("div", "menu-trait"));
    // Renommer : un champ dans le menu.
    const f = el("form", "menu-champ");
    const champ = el("input", "hb-input");
    champ.value = c.name;
    champ.setAttribute("autocomplete", "off");
    f.appendChild(champ);
    f.addEventListener("submit", async (e) => {
      e.preventDefault();
      const to = champ.value.trim();
      fermerMenu();
      if (to && to !== c.name) {
        if (etat.tri?.col === c.name) etat.tri.col = to;
        await enregistrer([{ op: "rename_column", name: c.name, to }]);
      }
    });
    menu.appendChild(el("div", "menu-titre", "Rename"));
    menu.appendChild(f);
    menu.appendChild(el("div", "menu-trait"));
    article(menu, "Add a column after", () => menuNouvelleColonne(ancre, c.name));
    if (etat.data.columns.length > 1) {
      let arme = false;
      const sup = article(
        menu,
        "Delete column",
        async () => {
          if (!arme) {
            arme = true;
            sup.textContent = `Delete “${c.name}” and its values?`;
            return;
          }
          fermerMenu();
          if (etat.tri?.col === c.name) etat.tri = null;
          await enregistrer([{ op: "delete_column", name: c.name }]);
        },
        "danger",
      );
    }
  });
}

function trier(col, sens) {
  etat.tri = col ? { col, sens } : null;
  fermerMenu();
  afficherTableau();
}

function menuNouvelleColonne(ancre, apres) {
  ouvrirMenu(ancre, (menu) => {
    const f = el("form", "menu-champ colonne-neuve");
    menu.appendChild(el("div", "menu-titre", "New column"));
    const nom = el("input", "hb-input");
    nom.placeholder = "Name";
    nom.setAttribute("autocomplete", "off");
    const type = el("select", "hb-input");
    for (const [v, t] of TYPES) {
      const o = el("option", null, t);
      o.value = v;
      type.appendChild(o);
    }
    const options = el("input", "hb-input cache");
    options.placeholder = "Choices, separated by commas";
    options.setAttribute("autocomplete", "off");
    type.addEventListener("change", () => options.classList.toggle("cache", type.value !== "select"));
    const ok = el("button", "hb-btn primary", "Add");
    ok.type = "submit";
    f.append(nom, type, options, ok);
    f.addEventListener("submit", async (e) => {
      e.preventDefault();
      const name = nom.value.trim();
      if (!name) return nom.focus();
      const column = { name, type: type.value };
      if (type.value === "select") {
        column.options = [...new Set(options.value.split(",").map((x) => x.trim()).filter(Boolean))];
        if (!column.options.length) return options.focus();
      }
      fermerMenu();
      const edit = { op: "add_column", column };
      if (apres) edit.after = apres;
      await enregistrer([edit]);
    });
    menu.appendChild(f);
    setTimeout(() => nom.focus(), 0);
  });
}

document.addEventListener("mousedown", (e) => {
  if (!ui.menu.classList.contains("cache") && !ui.menu.contains(e.target) && !e.target.closest(".entete-col")) {
    fermerMenu();
  }
});

// ---- Ce que l'utilisateur regarde, pour Hubio ----------------------------------------
//
// Le tableau ouvert, et la cellule active ou les lignes choisies : Hubio,
// ouvert par-dessus (Super+K), les montre en pastille et les joint à la
// demande. Dit au cœur quand ça change.

let contexteDit = "";

/** Les lignes choisies (ou la cellule active), en texte. */
function selectionCourante() {
  // Du texte sélectionné à la souris dans la grille, d'abord.
  const sel = window.getSelection ? window.getSelection() : null;
  if (sel && !sel.isCollapsed && sel.anchorNode && ui.zone.contains(sel.anchorNode)) {
    return sel.toString();
  }
  if (!etat.data) return "";
  const cols = etat.data.columns;
  const dire = (r, n) => `Row ${n}: ` + cols.map((c) => `${c.name}: ${texteDe(r.values[c.name])}`).join(" · ");
  const rang = (id) => etat.data.rows.findIndex((r) => r.id === id) + 1;
  if (etat.lignes.size) {
    return etat.data.rows
      .filter((r) => etat.lignes.has(r.id))
      .map((r) => dire(r, rang(r.id)))
      .join("\n");
  }
  if (etat.actif) {
    const r = ligneDe(etat.actif.id);
    if (!r) return "";
    return `${etat.actif.col}: ${texteDe(r.values[etat.actif.col])}\n(${dire(r, rang(r.id))})`;
  }
  return "";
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
const direContexteBientot = () => {
  clearTimeout(contexteMinuteur);
  contexteMinuteur = setTimeout(direContexte, 60);
};
document.addEventListener("selectionchange", direContexteBientot);
document.addEventListener("mouseup", direContexteBientot);
window.addEventListener("focus", () => {
  contexteDit = "";
  direContexte();
});
setInterval(direContexte, 1000);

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
ui.filtreLignes.addEventListener("input", () => afficherTableau());
ui.corbeille.addEventListener("click", mettreALaCorbeille);
ui.supprimerLignes.addEventListener("click", supprimerLignes);

if (SEULE) document.body.classList.add("seule");
if (HUB) document.body.classList.add("dans-un-hub");
afficherListe();
afficherTableau();
boucle();
direBoite();
window.addEventListener("resize", direBoite);
setInterval(direBoite, 2000);
