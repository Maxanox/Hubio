// Docs (l'ancienne app Notes) : la logique de l'app. Tout accès aux
// documents passe par hubio.call (hubio.js), donc par le cœur, qui vérifie
// les droits de l'app.
//
// Un document est gardé en blocs par le cœur (décision 50) : chaque bloc a
// un identifiant stable et sait qui l'a changé en dernier. L'app le montre
// bloc par bloc (doc_blocks) : un clic sur un bloc l'édite sur place, et
// l'enregistrement ne touche que lui (doc_save, gardé par son empreinte :
// un bloc qu'un agent a changé entre-temps n'est pas écrasé). Ce qu'un agent
// a écrit depuis la dernière visite est surligné ; une section qu'il est en
// train d'écrire (bloc « en attente ») s'anime. « Source » édite tout le
// Markdown d'un coup, comme avant (fs_save).
"use strict";

const DOSSIER = "~/Documents/Notes";
const RAFRAICHIR_MS = 3000;

// Ouverte seule (galerie des apps) : toutes les notes de ~/Documents/Notes,
// rangées par hub. Il n'y a pas de notes de hub : un hub étiquette des notes
// de ce dossier (une note peut être dans plusieurs hubs).
// Ouverte comme vue d'un hub (?hub=…, table [hub] du hubio.toml) : les seules
// notes qui portent l'étiquette du hub, que le cœur limite de toute façon ;
// une note créée ici reçoit l'étiquette. ?open=<chemin> : cette note seule, sans la liste
// (l'onglet du hub porte le nom de la note).
const adresse = new URLSearchParams(location.search);
const HUB = adresse.get("hub");
const SEULE = HUB ? adresse.get("open") : null;

const $ = (id) => document.getElementById(id);
const ui = {
  liste: $("liste"), filtre: $("filtre"), pied: $("pied"), vide: $("vide"), note: $("note"),
  titre: $("titre"), chemin: $("chemin"), etat: $("etat"), apercu: $("apercu"),
  editeur: $("editeur"), basculer: $("basculer"), enregistrer: $("enregistrer"),
  corbeille: $("corbeille"), retirer: $("retirer"), message: $("message"), lieu: $("lieu"),
};

/** Les notes connues : chemin (~/…) → { path, name, size, content, title, excerpt }. */
const notes = new Map();
/** Notes apparues pendant que l'app était ouverte (écrites par un agent…). */
const nouvelles = new Set();
const etat = {
  courante: null, // chemin de la note ouverte, ou null pour une note pas encore enregistrée
  ouverte: false,
  edition: false,
  brouillon: "", // texte de l'éditeur
  modifiee: false,
  premierChargement: true,
  dossierAbsent: false,
  hub: null, // { id, name, members } quand l'app est une vue de hub
  hubs: [], // ouverte seule : [{ id, name, members }], les plus récents d'abord
  blocs: null, // les blocs du document ouvert (doc_blocks), ou null
  rev: 0, // sa version dans la base des documents
  vu: 0, // la version vue par l'utilisateur (ce qui est plus récent est surligné)
  blocEdite: null, // l'identifiant du bloc édité sur place, « + » pour un ajout
  texteBloc: null, // le texte d'un bloc dont l'enregistrement a échoué (on le garde)
  attenteDepuis: 0, // depuis quand une section « en attente » est là
};

/** Pendant qu'on redessine : un champ retiré du document ne s'enregistre pas. */
let redessin = false;

/** Réglages gardés par le cœur (hubio.storage) : la dernière note ouverte
 *  (par hub, ou « all » ouverte seule) et les sections repliées. */
const REGLAGES = {
  derniere: `last-note/${HUB || "all"}`,
  repliees: "collapsed-groups",
  vu: (path) => `seen-rev/${path}`,
};
/** Sections repliées : id du hub, ou « none » pour « Not in a hub ». */
let repliees = new Set();
const garder = (cle, valeur) => hubio.storage.set(cle, valeur).catch(() => {});

/** Ouverte seule : les hubs dont une note porte l'étiquette. */
const hubsDe = (path) => etat.hubs.filter((h) => h.members.some((m) => m.target === path));

// ---- Petits outils -------------------------------------------------------------

let minuterieMessage = 0;
function message(texte, erreur = false) {
  ui.message.textContent = texte;
  ui.message.className = erreur ? "erreur" : "";
  clearTimeout(minuterieMessage);
  minuterieMessage = setTimeout(() => ui.message.classList.add("cache"), erreur ? 6000 : 2500);
}

const sansAccents = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
const chemin = (nom) => `${DOSSIER}/${nom}`;
const nomDe = (path) => path.slice(path.lastIndexOf("/") + 1);
const estNote = (e) => e.kind === "fichier" && /\.(md|markdown|txt)$/i.test(e.name);

/** Des chemins libres, tirés du titre : « Groceries.md », « Groceries (2).md »… */
function* cheminsLibres(titre) {
  const base =
    titre.replace(/[\/\\:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim().slice(0, 60) ||
    "Note";
  for (let n = 1; n < 50; n++) {
    const path = chemin(n === 1 ? `${base}.md` : `${base} (${n}).md`);
    if (!notes.has(path)) yield path;
  }
}

// ---- Lecture du dossier ----------------------------------------------------------

function noteDe(path, size, content) {
  return {
    path,
    name: nomDe(path),
    size,
    content,
    title: markdown.title(content) || nomDe(path).replace(/\.[^.]+$/, ""),
    excerpt: markdown.excerpt(content),
  };
}

async function lireNote(path, size) {
  const { content } = await hubio.readText(path);
  const note = noteDe(path, size, content);
  notes.set(path, note);
  return note;
}

/** Les notes à montrer : { path, size }. Seule, celles du dossier ; dans
 *  un hub, celles du hub (une note disparue du disque est sautée). */
async function entreesVisibles() {
  if (HUB) {
    etat.hub = await hubio.hub();
    const sorties = [];
    for (const m of etat.hub.members) {
      if (m.kind !== "note") continue;
      if (SEULE && m.target !== SEULE) continue;
      // Une note que l'app ne peut pas lire (hors de ses droits) est sautée,
      // sans casser la liste.
      try {
        const st = await hubio.call("fs_stat", { path: m.target });
        if (st.exists && st.kind === "fichier") sorties.push({ path: m.target, size: st.size });
      } catch (e) {
        console.log(`Docs: ${m.target} unreadable (${e.message})`);
      }
    }
    return sorties;
  }
  // Le hub de chaque note ; sans lui, la liste reste à plat.
  try {
    etat.hubs = (await hubio.hubs()) || [];
  } catch (e) {
    console.log(`Docs: hubs unknown (${e.message})`);
    etat.hubs = [];
  }
  try {
    const entrees = (await hubio.call("fs_list", { dir: DOSSIER })).entries.filter(estNote);
    etat.dossierAbsent = false;
    return entrees.map((e) => ({ path: chemin(e.name), size: e.size }));
  } catch (e) {
    // Le dossier n'existe pas encore : il sera créé au premier enregistrement.
    if (/No such file|introuvable|not found|os error 2/i.test(e.message)) {
      etat.dossierAbsent = true;
      return [];
    }
    throw e;
  }
}

/** Relit les notes ; ne relit que celles dont la taille a changé. */
async function rafraichir() {
  const avant = JSON.stringify(etat.hubs);
  const entrees = await entreesVisibles();
  let change = JSON.stringify(etat.hubs) !== avant;
  const vus = new Set();
  for (const e of entrees) {
    vus.add(e.path);
    const connue = notes.get(e.path);
    if (connue && connue.size === e.size) continue;
    await lireNote(e.path, e.size);
    change = true;
    if (!connue && !etat.premierChargement && !SEULE) {
      nouvelles.add(e.path);
      message(`New doc: ${notes.get(e.path).title}`);
    }
    if (connue && e.path === etat.courante) noteChangeeAilleurs();
  }
  for (const path of [...notes.keys()]) {
    if (!vus.has(path)) {
      notes.delete(path);
      change = true;
      if (path === etat.courante && !etat.modifiee) fermer();
    }
  }
  const premier = etat.premierChargement;
  etat.premierChargement = false;
  if (premier && SEULE && notes.has(SEULE)) await ouvrir(SEULE);
  else if (premier && SEULE) {
    ui.vide.querySelector("h2").textContent = "This doc is gone";
    afficherNote();
  } else if (premier && !etat.ouverte) {
    // On reprend là où on en était.
    const derniere = await hubio.storage.get(REGLAGES.derniere);
    if (derniere && notes.has(derniere)) await ouvrir(derniere);
  }
  if (change || premier) afficherListe();
}

/** La note ouverte a été modifiée par un autre programme (un agent…). */
async function noteChangeeAilleurs() {
  if (etat.modifiee) {
    message("This doc changed elsewhere; saving will replace it.", true);
    return;
  }
  etat.brouillon = notes.get(etat.courante).content;
  await chargerBlocs();
  // Un bloc en cours d'édition reste tel quel : son enregistrement dira
  // s'il a changé entre-temps.
  if (etat.blocEdite) return;
  afficherNote();
}

// ---- Blocs ------------------------------------------------------------------------

/** Les blocs du document ouvert, avec qui a changé chacun. */
async function chargerBlocs() {
  const path = etat.courante;
  if (!path) {
    etat.blocs = null;
    return;
  }
  try {
    const r = await hubio.call("doc_blocks", { path });
    if (path !== etat.courante) return;
    etat.blocs = r.blocks;
    etat.rev = r.rev;
    if (etat.vu !== Infinity && etat.vu > etat.rev) etat.vu = 0;
    const attente = r.blocks.some((b) => b.pending);
    if (!attente) etat.attenteDepuis = 0;
    else if (!etat.attenteDepuis) etat.attenteDepuis = Date.now();
  } catch (e) {
    // Un document trop gros, ou illisible par blocs : l'aperçu entier.
    console.log(`Docs: blocks of ${path} unavailable (${e.message})`);
    etat.blocs = null;
  }
}

const parAgent = (b) => b.by === "agent" && b.rev > etat.vu && !b.pending;

/** La version vue, rapportée au document : une version plus haute que la
 *  sienne (document recréé au même chemin) repart de zéro. */
const vuDe = (vu) => {
  const n = Number(vu) || 0;
  return n > etat.rev ? 0 : n;
};

/** Le bloc rendu, ou son éditeur. */
function elementBloc(b) {
  const div = document.createElement("div");
  div.className = `bloc k-${b.kind.replace(/\s+/g, "-")}`;
  div.dataset.id = b.id;
  // Un élément imbriqué garde son retrait.
  const retrait = /^( *)/.exec(b.markdown)[1].length;
  if (retrait && b.kind === "item") div.style.marginLeft = `${Math.min(retrait, 12) * 0.625}rem`;
  if (b.id === etat.blocEdite) {
    div.classList.add("edite");
    div.appendChild(editeurBloc(etat.texteBloc ?? b.markdown, (texte) => sauverBloc(b, texte)));
    return div;
  }
  if (b.pending) {
    div.classList.add("attente");
    const point = document.createElement("span");
    point.className = "point";
    const t = document.createElement("span");
    t.textContent = `Hubio is writing: ${b.pending}`;
    // Un agent arrêté en route laisse sa section : on peut la retirer.
    const retirer = document.createElement("button");
    retirer.className = "hb-btn quiet retirer-attente";
    retirer.textContent = "Remove";
    retirer.title = "Remove this placeholder";
    retirer.addEventListener("click", () =>
      enregistrerBlocs([{ op: "delete", id: b.id, base: b.base }], b.id, ""),
    );
    div.append(point, t, retirer);
    return div;
  }
  if (parAgent(b)) {
    div.classList.add("agent");
    div.title = "Written by an agent since your last visit";
  }
  div.innerHTML += markdown.render(b.markdown.replace(/^ +/, ""));
  div.addEventListener("click", (ev) => {
    const ligne = ev.target.dataset && ev.target.dataset.ligne;
    if (ligne !== undefined) {
      // Une case à cocher : le bloc seul change.
      const retire = b.markdown.length - b.markdown.replace(/^ +/, "").length;
      const texte = b.markdown.slice(0, retire) + markdown.toggleTask(b.markdown.slice(retire), Number(ligne));
      sauverBloc(b, texte);
      return;
    }
    if (ev.target.closest && ev.target.closest("a")) return;
    editerBloc(b.id);
  });
  return div;
}

/** Un champ pour éditer un bloc sur place : Ctrl+Entrée ou quitter le champ
 *  enregistre, Échap annule. */
function editeurBloc(texte, valider) {
  const champ = document.createElement("textarea");
  champ.className = "bloc-editeur";
  champ.spellcheck = false;
  champ.value = texte;
  let fini = false;
  const ajuster = () => {
    champ.style.height = "auto";
    champ.style.height = `${champ.scrollHeight + 2}px`;
  };
  const finir = (garder) => {
    if (fini) return;
    fini = true;
    if (garder) valider(champ.value);
    else {
      etat.blocEdite = null;
      etat.texteBloc = null;
      afficherNote();
    }
  };
  champ.addEventListener("input", ajuster);
  champ.addEventListener("keydown", (ev) => {
    ev.stopPropagation();
    if (ev.key === "Escape") {
      ev.preventDefault();
      finir(false);
    } else if (
      (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) ||
      (ev.key.toLowerCase() === "s" && ev.ctrlKey)
    ) {
      ev.preventDefault();
      finir(true);
    }
  });
  // Un champ que le redessin retire ne s'enregistre pas (son texte est
  // gardé dans etat.texteBloc s'il le faut).
  champ.addEventListener("blur", () => {
    if (!redessin && champ.isConnected) finir(true);
  });
  setTimeout(() => {
    ajuster();
    champ.focus();
    champ.setSelectionRange(champ.value.length, champ.value.length);
  }, 0);
  return champ;
}

function editerBloc(id) {
  if (etat.blocEdite) return;
  // Un glisser pour sélectionner du texte n'ouvre pas l'édition.
  const sel = window.getSelection && window.getSelection();
  if (sel && !sel.isCollapsed && String(sel).trim()) return;
  etat.blocEdite = id;
  etat.texteBloc = null;
  afficherNote();
}

/** Enregistre le texte d'un bloc (vide : le bloc part). */
function sauverBloc(b, texte) {
  // Seulement les espaces de fin : un retrait (élément de liste) compte.
  if (texte.trimEnd() === b.markdown.trimEnd()) {
    if (etat.blocEdite === b.id) {
      etat.blocEdite = null;
      etat.texteBloc = null;
      afficherNote();
    }
    return;
  }
  const op = texte.trim()
    ? { op: "replace", id: b.id, base: b.base, markdown: texte }
    : { op: "delete", id: b.id, base: b.base };
  return enregistrerBlocs([op], b.id, texte);
}

/** Ce que l'utilisateur doit lire d'un refus (les messages du cœur parlent
 *  aux agents). */
function raison(e) {
  const m = e.message || String(e);
  if (/changed since/.test(m)) return "This block changed meanwhile (an agent?). Your text is kept here: check what stands now, then save again.";
  if (/code block|\$\$ formula/.test(m)) return "Close the code block (```) or the formula ($$) first.";
  if (/merge into or swallow/.test(m)) return "This text would merge with the next block: add a blank line or close what you opened.";
  if (/changed while editing/.test(m)) return "The doc changed while saving. Your text is kept: save again.";
  return `Couldn't save: ${m}`;
}

/** Écrit des opérations par blocs. `id` : le bloc édité (« + » pour un
 *  ajout), `texte` : ce que l'utilisateur a tapé, gardé si ça échoue. */
async function enregistrerBlocs(edits, id, texte) {
  const path = etat.courante;
  if (!path) return;
  let reussi = true;
  try {
    await hubio.call("doc_save", { path, edits });
  } catch (e) {
    reussi = false;
    message(raison(e), true);
  }
  if (path !== etat.courante) return;
  if (etat.blocEdite === id) {
    if (reussi) {
      etat.blocEdite = null;
      etat.texteBloc = null;
    } else {
      // On reste dans le champ, avec le texte tapé.
      etat.texteBloc = texte;
    }
  }
  await rechargerCourante();
}

/** Relit le document ouvert (texte et blocs) après une écriture. */
async function rechargerCourante() {
  const path = etat.courante;
  if (!path) return;
  try {
    const { content, size } = await hubio.readText(path);
    notes.set(path, noteDe(path, size, content));
    if (path === etat.courante && !etat.modifiee) etat.brouillon = content;
  } catch (e) {
    console.log(`Docs: ${path} unreadable (${e.message})`);
  }
  await chargerBlocs();
  afficherListe();
  // Un autre bloc s'édite entre-temps : on ne le détruit pas.
  if (etat.blocEdite && !etat.texteBloc && !etat.blocs.some((b) => b.id === etat.blocEdite) && etat.blocEdite !== "+") {
    etat.blocEdite = null;
  }
  afficherNote();
}

/** L'utilisateur a vu ce que les agents ont écrit. */
function marquerVu() {
  if (!etat.courante) return;
  etat.vu = etat.rev;
  garder(REGLAGES.vu(etat.courante), etat.rev);
  afficherNote();
}

/** Le document, bloc par bloc, dans l'aperçu. */
function afficherBlocs() {
  // Le texte du bloc en cours d'édition survit au redessin.
  const champ = ui.apercu.querySelector(".bloc-editeur");
  if (champ && etat.blocEdite) etat.texteBloc = champ.value;
  redessin = true;
  try {
    dessinerBlocs();
  } finally {
    redessin = false;
  }
}

function dessinerBlocs() {
  ui.apercu.textContent = "";
  const changes = etat.blocs.filter(parAgent).length;
  if (changes) {
    const bandeau = document.createElement("div");
    bandeau.className = "changes";
    const t = document.createElement("span");
    t.textContent = `An agent changed ${changes} block${changes > 1 ? "s" : ""} since your last visit.`;
    const vu = document.createElement("button");
    vu.className = "hb-btn quiet";
    vu.textContent = "Mark as seen";
    vu.addEventListener("click", marquerVu);
    bandeau.append(t, vu);
    ui.apercu.appendChild(bandeau);
  }
  for (const b of etat.blocs) ui.apercu.appendChild(elementBloc(b));
  // Écrire à la fin.
  if (etat.blocEdite === "+") {
    const div = document.createElement("div");
    div.className = "bloc edite";
    div.appendChild(
      editeurBloc(etat.texteBloc ?? "", (texte) => {
        if (!texte.trim()) {
          etat.blocEdite = null;
          etat.texteBloc = null;
          afficherNote();
          return;
        }
        enregistrerBlocs([{ op: "insert", at: "end", markdown: texte }], "+", texte);
      }),
    );
    ui.apercu.appendChild(div);
  } else {
    const plus = document.createElement("button");
    plus.className = "ajouter";
    plus.textContent = etat.blocs.length ? "+ Write more" : "+ Write";
    plus.addEventListener("click", () => editerBloc("+"));
    ui.apercu.appendChild(plus);
  }
  markdown.fixMath(ui.apercu);
}

// ---- Affichage -------------------------------------------------------------------

/** Le bouton d'une note dans la liste. */
function elementDe(n) {
  const b = document.createElement("button");
  b.className = "element" + (n.path === etat.courante ? " actif" : "");
  const t = document.createElement("div");
  t.className = "t";
  t.textContent = n.title;
  if (nouvelles.has(n.path)) {
    const badge = document.createElement("span");
    badge.className = "nouveau";
    badge.textContent = "new";
    t.appendChild(badge);
  }
  const e = document.createElement("div");
  e.className = "e";
  e.textContent = n.excerpt || "Empty doc";
  b.append(t, e);
  b.addEventListener("click", () => ouvrir(n.path));
  return b;
}

function afficherListe() {
  const filtre = sansAccents(ui.filtre.value.trim());
  const toutes = [...notes.values()].sort((a, b) => a.title.localeCompare(b.title, "en"));
  const visibles = filtre
    ? toutes.filter((n) => sansAccents(`${n.title} ${n.content}`).includes(filtre))
    : toutes;
  ui.liste.textContent = "";
  // Ouverte seule : une section par hub (dans l'ordre des hubs ; une note à
  // plusieurs étiquettes est dans chacune), puis les notes sans étiquette.
  // Dans un hub, une seule liste.
  const groupes = [];
  if (!HUB && etat.hubs.some((h) => visibles.some((n) => hubsDe(n.path).includes(h)))) {
    for (const h of etat.hubs) {
      const siennes = visibles.filter((n) => hubsDe(n.path).includes(h));
      if (siennes.length) groupes.push({ id: h.id, titre: h.name, notes: siennes });
    }
    const sans = visibles.filter((n) => !hubsDe(n.path).length);
    if (sans.length) groupes.push({ id: "none", titre: "Not in a hub", notes: sans });
  } else {
    groupes.push({ titre: null, notes: visibles });
  }
  for (const g of groupes) {
    // Une section se replie (sauf pendant une recherche, qui montre tout).
    const repliee = Boolean(g.titre) && !filtre && repliees.has(g.id);
    if (g.titre) {
      const h = document.createElement("button");
      h.type = "button";
      h.className = "groupe";
      h.setAttribute("aria-expanded", String(!repliee));
      h.textContent = `${repliee ? "▸" : "▾"} ${g.titre}`;
      if (repliee) h.textContent += ` (${g.notes.length})`;
      h.addEventListener("click", () => {
        if (repliees.has(g.id)) repliees.delete(g.id);
        else repliees.add(g.id);
        garder(REGLAGES.repliees, [...repliees]);
        afficherListe();
      });
      ui.liste.appendChild(h);
    }
    if (!repliee) for (const n of g.notes) ui.liste.appendChild(elementDe(n));
  }
  if (!visibles.length) {
    const p = document.createElement("div");
    p.className = "liste-vide";
    p.textContent = filtre
      ? "No doc matches."
      : HUB
        ? "No docs in this hub yet. Create the first one with the + button: it will be kept here."
        : "No docs yet. Create the first one with the + button.";
    ui.liste.appendChild(p);
  }
  const n = notes.size;
  const ou = HUB ? `Hub ${etat.hub ? `“${etat.hub.name}”` : ""}` : DOSSIER;
  ui.pied.textContent = `${ou} · ${n} doc${n > 1 ? "s" : ""}`;
  if (HUB && etat.hub) ui.lieu.textContent = etat.hub.name;
}

function afficherNote() {
  ui.vide.classList.toggle("cache", etat.ouverte);
  ui.note.classList.toggle("cache", !etat.ouverte);
  if (!etat.ouverte) return;
  const titre = markdown.title(etat.brouillon);
  ui.titre.textContent = titre || (etat.courante ? nomDe(etat.courante) : "New doc");
  const sesHubs = !HUB && etat.courante ? hubsDe(etat.courante) : [];
  ui.chemin.textContent = etat.courante
    ? sesHubs.length
      ? `In ${sesHubs.map((h) => `“${h.name}”`).join(", ")} · ${etat.courante}`
      : etat.courante
    : HUB
      ? "Not saved yet; will get this hub's tag"
      : "Not saved yet";
  ui.etat.textContent = etat.modifiee ? "Edited" : "";
  ui.enregistrer.classList.toggle("cache", !etat.modifiee);
  ui.corbeille.classList.toggle("cache", !etat.courante);
  ui.retirer.classList.toggle("cache", !HUB || !etat.courante);
  ui.basculer.textContent = etat.edition ? "Done" : "Source";
  ui.apercu.classList.toggle("cache", etat.edition);
  ui.editeur.classList.toggle("cache", !etat.edition);
  if (etat.edition) {
    if (ui.editeur.value !== etat.brouillon) ui.editeur.value = etat.brouillon;
  } else if (etat.blocs && etat.courante && !etat.modifiee) {
    afficherBlocs();
  } else {
    ui.apercu.innerHTML =
      markdown.render(etat.brouillon) ||
      '<p class="discret">Empty doc. Click “Source” to write.</p>';
    markdown.fixMath(ui.apercu);
  }
}

// ---- Actions ---------------------------------------------------------------------

/** Rend vrai si l'on peut quitter la note ouverte (rien de perdu). */
async function quitterNote() {
  if (!etat.modifiee) return true;
  return enregistrer();
}

async function ouvrir(path) {
  if (path === etat.courante && etat.ouverte) return;
  if (!(await quitterNote())) return;
  const note = notes.get(path);
  if (!note) return;
  nouvelles.delete(path);
  Object.assign(etat, {
    courante: path, ouverte: true, edition: false, brouillon: note.content, modifiee: false,
    blocs: null, blocEdite: null, texteBloc: null, vu: Infinity, attenteDepuis: 0,
  });
  if (!SEULE) garder(REGLAGES.derniere, path);
  afficherListe();
  afficherNote();
  // Les blocs, et ce que l'utilisateur en a vu (jamais ouvert : tout ce
  // qu'un agent a écrit est nouveau pour lui).
  const [vu] = await Promise.all([hubio.storage.get(REGLAGES.vu(path), 0), chargerBlocs()]);
  if (path !== etat.courante) return;
  etat.vu = vuDe(vu);
  if (!etat.blocEdite) afficherNote();
}

async function nouvelle() {
  if (SEULE) return;
  if (!(await quitterNote())) return;
  Object.assign(etat, {
    courante: null, ouverte: true, edition: true, brouillon: "# ", modifiee: false,
    blocs: null, blocEdite: null, texteBloc: null, vu: 0, rev: 0,
  });
  afficherListe();
  afficherNote();
  ui.editeur.focus();
}

function fermer() {
  Object.assign(etat, {
    courante: null, ouverte: false, edition: false, brouillon: "", modifiee: false,
    blocs: null, blocEdite: null, texteBloc: null,
  });
  if (!SEULE) garder(REGLAGES.derniere, null);
  afficherListe();
  afficherNote();
}

async function basculer() {
  if (!etat.ouverte) return;
  // Quitter la source enregistre (les blocs se relisent ensuite).
  if (etat.edition && etat.modifiee && etat.courante && !(await enregistrer())) return;
  etat.edition = !etat.edition;
  etat.blocEdite = null;
  afficherNote();
  if (etat.edition) ui.editeur.focus();
}

/** Enregistre la note ouverte. Une nouvelle note est créée avec fs_write
 *  (qui n'écrase jamais rien) ; une note existante est remplacée avec
 *  fs_save (qui garde la version précédente dans ~/.hubio/versions). */
async function enregistrer() {
  if (!etat.ouverte) return true;
  const contenu = etat.brouillon;
  try {
    if (etat.courante) {
      await hubio.call("fs_save", { path: etat.courante, content: contenu });
    } else {
      if (!contenu.replace(/^#\s*$/m, "").trim()) {
        fermer();
        return true;
      }
      // fs_write n'écrase jamais : dans un hub, l'app ne voit pas toutes les
      // notes du dossier, donc un nom pris se découvre à l'écriture.
      let ecrite = null;
      for (const path of cheminsLibres(markdown.title(contenu))) {
        try {
          await hubio.call("fs_write", { path, content: contenu });
          ecrite = path;
          break;
        } catch (e) {
          // Nom pris (ici, ou par un fichier rangé dans un autre hub).
          if (!/existe|exists/i.test(e.message)) throw e;
        }
      }
      if (!ecrite) throw new Error("no free name for this note");
      etat.courante = ecrite;
    }
  } catch (e) {
    message(`Couldn't save: ${e.message}`, true);
    return false;
  }
  const size = new TextEncoder().encode(contenu).length;
  notes.set(etat.courante, noteDe(etat.courante, size, contenu));
  etat.modifiee = false;
  await chargerBlocs();
  afficherListe();
  afficherNote();
  message("Saved");
  return true;
}

async function mettreALaCorbeille() {
  if (!etat.courante) return;
  const path = etat.courante;
  try {
    await hubio.call("fs_trash", { path });
  } catch (e) {
    message(`Couldn't do it: ${e.message}`, true);
    return;
  }
  notes.delete(path);
  fermer();
  message(HUB ? "Doc moved to the trash, and removed from its hubs" : "Doc moved to the trash (recoverable)");
}

/** Dans un hub : la note perd l'étiquette du hub (elle reste dans Notes). */
async function retirerDuHub() {
  if (!HUB || !etat.courante || !(await quitterNote())) return;
  const path = etat.courante;
  try {
    await hubio.untag(path);
  } catch (e) {
    message(`Couldn't do it: ${e.message}`, true);
    return;
  }
  notes.delete(path);
  fermer();
  message("Removed from this hub; the doc is still in Docs");
}

// ---- Événements ------------------------------------------------------------------

ui.editeur.addEventListener("input", () => {
  etat.brouillon = ui.editeur.value;
  if (!etat.modifiee) {
    etat.modifiee = true;
  }
  ui.etat.textContent = "Edited";
  ui.enregistrer.classList.remove("cache");
  ui.titre.textContent = markdown.title(etat.brouillon) || "New doc";
});

// Cocher une case dans l'aperçu modifie la source, puis enregistre.
ui.apercu.addEventListener("click", (ev) => {
  const ligne = ev.target.dataset && ev.target.dataset.ligne;
  // En blocs, chaque bloc coche ses cases lui-même.
  if (ligne === undefined || etat.blocs) return;
  etat.brouillon = markdown.toggleTask(etat.brouillon, Number(ligne));
  etat.modifiee = true;
  afficherNote();
  if (etat.courante) enregistrer();
});

ui.filtre.addEventListener("input", afficherListe);
ui.filtre.addEventListener("focus", () => ui.filtre.parentElement.classList.add("focus"));
ui.filtre.addEventListener("blur", () => ui.filtre.parentElement.classList.remove("focus"));
$("nouvelle").addEventListener("click", nouvelle);
ui.basculer.addEventListener("click", basculer);
ui.enregistrer.addEventListener("click", enregistrer);
ui.corbeille.addEventListener("click", mettreALaCorbeille);
ui.retirer.addEventListener("click", retirerDuHub);

document.addEventListener("keydown", (ev) => {
  if (!ev.ctrlKey || ev.altKey) {
    if (ev.key === "Escape" && etat.edition) basculer();
    return;
  }
  const touche = ev.key.toLowerCase();
  const action = { s: enregistrer, n: nouvelle, e: basculer, f: () => ui.filtre.focus() }[touche];
  if (action) {
    ev.preventDefault();
    action();
  }
});

// ---- Démarrage -------------------------------------------------------------------

async function boucle() {
  try {
    await rafraichir();
  } catch (e) {
    ui.liste.innerHTML = "";
    const p = document.createElement("div");
    p.className = "liste-vide";
    p.textContent = `Docs unreadable: ${e.message}`;
    ui.liste.appendChild(p);
  }
  // Une section en cours d'écriture par un agent : on suit de plus près.
  // Pas plus de 5 minutes : un agent arrêté en route ne fait pas tourner
  // l'app pour rien.
  const attente = etat.attenteDepuis && Date.now() - etat.attenteDepuis < 5 * 60 * 1000;
  setTimeout(boucle, attente ? 1000 : RAFRAICHIR_MS);
}

// La colonne où l'on lit et écrit : l'accueil y centre sa barre d'intention
// (la boîte du contenu, pas toute la vue). Même calcul que #apercu.
let boiteDite = "";
function direBoite() {
  const r = $("principal").getBoundingClientRect();
  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const largeur = Math.max(0, Math.min(r.width - 4 * rem, 44 * rem));
  const x = Math.round(r.left + (r.width - largeur) / 2);
  const cle = `${x}:${Math.round(largeur)}`;
  if (cle !== boiteDite && largeur > 0) {
    boiteDite = cle;
    hubio.contentBox(x, Math.round(largeur));
  }
}

if (SEULE) document.body.classList.add("seule");
if (HUB) document.body.classList.add("dans-un-hub");
afficherListe();
afficherNote();
hubio.storage.get(REGLAGES.repliees, []).then((ids) => {
  repliees = new Set(Array.isArray(ids) ? ids : []);
  boucle();
});
direBoite();
window.addEventListener("resize", direBoite);
setInterval(direBoite, 2000);
