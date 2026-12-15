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
  histoire: $("histoire"),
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
  retires: [], // les blocs partis depuis cette version : [{ after, markdown }]
  change: -1, // le changement montré par ‹ › (rang dans la liste)
  blocEdite: null, // l'identifiant du bloc édité sur place, « + » pour un ajout
  texteBloc: null, // le texte d'un bloc dont l'enregistrement a échoué (on le garde)
  attenteDepuis: 0, // depuis quand une section « en attente » est là
  cellule: null, // la case de tableau éditée : { id, r, c, texte } (r = 0 : l'en-tête)
  histoire: null, // l'historique ouvert : { versions, choisie, texte }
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
  if (etat.blocEdite || etat.cellule) return;
  if (etat.histoire) {
    // Une version de plus : la liste se met à jour, la lecture reste.
    chargerHistoire(true);
    return;
  }
  afficherNote();
}

// ---- Blocs ------------------------------------------------------------------------

/** Les blocs du document ouvert, avec qui a changé chacun. */
async function chargerBlocs(vu = etat.vu) {
  const path = etat.courante;
  if (!path) {
    etat.blocs = null;
    return;
  }
  try {
    // Depuis la version vue : le cœur joint le texte d'avant de ce qu'un
    // agent a changé, et ce qu'il a retiré.
    // Pendant l'ouverture (version vue pas encore lue), ouvrir() charge.
    if (vu === Infinity) return;
    const args = { path, since: Math.max(0, Number(vu) || 0) };
    const r = await hubio.call("doc_blocks", args);
    if (path !== etat.courante) return;
    etat.blocs = r.blocks;
    etat.rev = r.rev;
    etat.retires = r.removed || [];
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

// ---- Ce qu'un agent a changé -------------------------------------------------------
//
// Depuis la dernière visite : un trait dans la marge à gauche de chaque
// passage changé (les blocs qui se suivent font un seul trait), les mots
// ajoutés surlignés et les mots retirés barrés dans un bloc retouché, les
// blocs retirés en fantôme à leur place. Chaque changement se défait d'un
// clic (« Undo ») ; « Keep all » les garde tous.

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

// Mots, espaces et ponctuation à part : « booked. » → « booked » « . ».
const mots = (t) => t.match(/\s+|[\p{L}\p{N}_'’-]+|[^\s\p{L}\p{N}]/gu) || [];

/** Les mots communs aux deux textes (plus longue sous-suite commune), ou
 *  null si c'est trop gros pour comparer mot à mot. */
function diffMots(avant, apres) {
  const a = mots(avant);
  const b = mots(apres);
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
  let communs = 0;
  let i = 0;
  let j = 0;
  const retirer = (txt) => {
    const der = ops[ops.length - 1];
    if (der && der.type === "del" && der.at === pos) der.text += txt;
    else ops.push({ type: "del", at: pos, text: txt });
  };
  const ajouter = (txt) => {
    const der = ops[ops.length - 1];
    if (der && der.type === "ins" && der.to === pos) der.to += txt.length;
    else ops.push({ type: "ins", from: pos, to: pos + txt.length });
    pos += txt.length;
  };
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      if (a[i].trim()) communs++;
      pos += b[j].length;
      i++;
      j++;
    } else if (i < a.length && (j >= b.length || t[i + 1][j] >= t[i][j + 1])) {
      // Le retiré avant l'ajouté, comme on le lit : « 3 » barré puis « 4 ».
      retirer(a[i++]);
    } else {
      ajouter(b[j++]);
    }
  }
  const pleins = (l) => l.filter((m) => m.trim()).length;
  const ressemblance = communs / Math.max(1, pleins(a), pleins(b));
  // Des espaces seuls ne valent pas une marque.
  return { ops: ops.filter((o) => (o.type === "del" ? o.text.trim() : b.join("").slice(o.from, o.to).trim())), ressemblance };
}

/** Pose les marques d'un diff sur le rendu (nœuds texte de `racine`). */
function poserMarques(racine, ops) {
  const noeuds = [];
  const marche = document.createTreeWalker(racine, NodeFilter.SHOW_TEXT);
  let debut = 0;
  for (let n = marche.nextNode(); n; n = marche.nextNode()) {
    noeuds.push({ n, debut });
    debut += n.data.length;
  }
  // De la fin vers le début : les positions d'avant restent justes.
  // À la même place, l'ajout d'abord : le retrait coupe le nœud ensuite.
  const tries = [...ops].sort(
    (x, y) => (y.at ?? y.from) - (x.at ?? x.from) || (x.type === "ins" ? -1 : 1),
  );
  for (const op of tries) {
    if (op.type === "ins") {
      for (let k = noeuds.length - 1; k >= 0; k--) {
        const { n, debut: d } = noeuds[k];
        const fin = d + n.data.length;
        if (fin <= op.from || d >= op.to) continue;
        const de = Math.max(op.from, d) - d;
        const a = Math.min(op.to, fin) - d;
        const morceau = n.splitText(de);
        morceau.splitText(a - de);
        const ins = document.createElement("ins");
        morceau.parentNode.insertBefore(ins, morceau);
        ins.appendChild(morceau);
      }
    } else {
      const k = noeuds.findIndex(({ n, debut: d }) => op.at >= d && op.at <= d + n.data.length);
      if (k < 0) continue;
      const { n, debut: d } = noeuds[k];
      const del = document.createElement("del");
      del.textContent = op.text;
      const apres = n.splitText(op.at - d);
      apres.parentNode.insertBefore(del, apres);
    }
  }
}

const sansMaths = (t) => !/\$|\\\(|\\\[/.test(t);

/** Le texte d'avant, rendu inerte (ses cases ne se cochent pas). */
function rendreAvant(md) {
  const div = document.createElement("div");
  div.className = "avant";
  div.innerHTML = markdown.render(md.replace(/^ +/, ""));
  for (const el of div.querySelectorAll("[data-ligne]")) el.removeAttribute("data-ligne");
  for (const el of div.querySelectorAll("input")) el.disabled = true;
  return div;
}

/** Ce qui défait le changement d'un bloc, ou null si on ne sait pas ce
 *  qu'il y avait avant (version vue purgée : on ne devine pas). */
function operationDefaire(b) {
  if (b.change === "edited") return { op: "replace", id: b.id, base: b.base, markdown: b.before };
  if (b.change === "added") return { op: "delete", id: b.id, base: b.base };
  return null;
}

/** Un bloc qu'un agent a écrit ou retouché depuis la dernière visite. */
function marquerChange(div, b, corps) {
  div.classList.add("change");
  let texte = corps;
  if (b.change === "edited") {
    const avant = rendreAvant(b.before);
    const apres = document.createElement("div");
    apres.innerHTML = corps;
    const d = sansMaths(b.before + b.markdown) ? diffMots(avant.textContent, apres.textContent) : null;
    if (d && d.ressemblance >= 0.35) {
      poserMarques(apres, d.ops);
      texte = apres.innerHTML;
    } else {
      // Trop différent pour comparer mot à mot : l'ancien texte en fantôme.
      div.appendChild(avant);
    }
  }
  div.dataset.change = b.change || "changed";
  div.insertAdjacentHTML("beforeend", texte);
  const op = operationDefaire(b);
  if (op) {
    const quoi = b.change === "edited" ? "Edited by an agent" : "Added by an agent";
    div.appendChild(outilsChange(quoi, b.at, () => [op]));
  }
}

/** Un bloc retiré depuis la dernière visite, à sa place. */
function elementRetire(r) {
  const div = document.createElement("div");
  const item = /^\s*([-*+]|\d+[.)])\s/.test(r.markdown);
  div.className = `bloc change retire${item ? " k-item" : ""}`;
  const retrait = /^( *)/.exec(r.markdown)[1].length;
  if (retrait && item) div.style.marginLeft = `${Math.min(retrait, 12) * 0.625}rem`;
  div.dataset.change = "removed";
  div.appendChild(rendreAvant(r.markdown));
  div.appendChild(outilsChange("Removed", 0, () => [operationRemettre(r)]));
  return div;
}

function operationRemettre(r) {
  if (r.after) return { op: "insert", after: r.after, markdown: r.markdown };
  return { op: "insert", at: "start", markdown: r.markdown };
}

/** Le bouton « Undo » d'un changement, dans la marge à gauche du trait,
 *  au survol ; ce qu'il défait et quand se lit dans son infobulle. */
function outilsChange(quoi, at, operations) {
  const defaire = document.createElement("button");
  defaire.className = "change-defaire";
  defaire.textContent = "↺";
  defaire.setAttribute("aria-label", "Undo this change");
  defaire.title = `${at ? `${quoi} ${ilYa(at)}` : quoi}. Click to undo.`;
  defaire.addEventListener("click", (ev) => {
    ev.stopPropagation();
    enregistrerBlocs(operations(), null, "");
  });
  return defaire;
}

/** Les changements qui se suivent forment un passage : premier et dernier
 *  bloc marqués, pour un seul trait dans la marge. */
function marquerGroupes() {
  const blocs = [...ui.apercu.querySelectorAll(".bloc")];
  blocs.forEach((el, k) => {
    if (!el.classList.contains("change")) return;
    const avant = blocs[k - 1];
    const apres = blocs[k + 1];
    if (!avant || !avant.classList.contains("change")) el.classList.add("debut");
    if (!apres || !apres.classList.contains("change")) el.classList.add("fin");
  });
}

/** Toutes les opérations qui défont les changements montrés : les blocs
 *  retirés d'abord (leurs voisins sont encore là ; en ordre inverse, pour
 *  qu'ils reviennent dans l'ordre), puis les blocs écrits ou retouchés. */
function toutDefaire() {
  const ops = etat.retires.map(operationRemettre).reverse();
  for (const b of etat.blocs.filter(parAgent)) {
    const op = operationDefaire(b);
    if (op) ops.push(op);
  }
  return ops;
}

/** « Undo all » : par paquets (le cœur en prend 50 par appel). */
async function toutDefaireParPaquets() {
  const ops = toutDefaire();
  for (let i = 0; i < ops.length; i += 50) {
    const path = etat.courante;
    try {
      await hubio.call("doc_save", { path, edits: ops.slice(i, i + 50) });
    } catch (e) {
      message(raison(e), true);
      break;
    }
  }
  await rechargerCourante();
}

/** Va au changement suivant (pas = 1) ou précédent (-1). */
function allerAuChange(pas) {
  const liste = [...ui.apercu.querySelectorAll(".bloc.change.debut")];
  if (!liste.length) return;
  etat.change = (etat.change + pas + liste.length) % liste.length;
  for (const el of ui.apercu.querySelectorAll(".bloc.change.vise")) el.classList.remove("vise");
  // Le passage entier s'allume, jusqu'à sa fin.
  let el = liste[etat.change];
  el.scrollIntoView({ block: "center", behavior: "smooth" });
  while (el && el.classList.contains("change")) {
    el.classList.add("vise");
    if (el.classList.contains("fin")) break;
    el = el.nextElementSibling;
  }
}

/** La barre de revue, en haut du document, quand un agent a changé des
 *  choses depuis la dernière visite. */
function barreRevue() {
  const changes = etat.blocs.filter(parAgent);
  const n = changes.length + etat.retires.length;
  if (!n) return null;
  const barre = document.createElement("div");
  barre.className = "revue";
  const point = document.createElement("span");
  point.className = "revue-point";
  const t = document.createElement("span");
  t.className = "revue-texte";
  const quand = Math.max(0, ...changes.map((b) => b.at || 0));
  t.textContent = `An agent made ${n} change${n > 1 ? "s" : ""}` + (quand ? ` · ${ilYa(quand)}` : "");
  const nav = document.createElement("span");
  nav.className = "revue-nav";
  for (const [signe, pas, titre] of [["‹", -1, "Previous change"], ["›", 1, "Next change"]]) {
    const btn = document.createElement("button");
    btn.className = "hb-btn quiet revue-fleche";
    btn.textContent = signe;
    btn.title = titre;
    btn.addEventListener("click", () => allerAuChange(pas));
    nav.appendChild(btn);
  }
  const defaire = document.createElement("button");
  defaire.className = "hb-btn quiet";
  defaire.textContent = "Undo all";
  defaire.addEventListener("click", toutDefaireParPaquets);
  const garderTout = document.createElement("button");
  garderTout.className = "hb-btn primary";
  garderTout.textContent = "Keep all";
  garderTout.addEventListener("click", marquerVu);
  barre.append(point, t, nav);
  if (toutDefaire().length) barre.appendChild(defaire);
  barre.appendChild(garderTout);
  return barre;
}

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
  if (b.kind === "table") {
    const t = tableau.lire(b.markdown);
    if (t) return elementTableau(div, b, t);
  }
  const corps = markdown.render(b.markdown.replace(/^ +/, ""));
  if (parAgent(b)) {
    marquerChange(div, b, corps);
  } else {
    div.innerHTML += corps;
  }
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

// ---- Les tableaux ------------------------------------------------------------------
//
// Un bloc tableau (Markdown) s'édite case par case, comme un petit tableur :
// un clic édite la case, Entrée descend, Tab avance, Échap annule. Chaque
// changement réécrit le bloc entier (doc_save, gardé par son empreinte).
// « Markdown » rend le champ texte d'origine. Ce qu'un agent a changé est
// marqué case par case (valeur d'avant barrée), lignes ajoutées et retirées.

const copieTableau = (t) => ({ ...t, entete: [...t.entete], aligns: [...t.aligns], lignes: t.lignes.map((l) => [...l]) });

function ajouterTableau() {
  etat.cellule = { id: "nouveau", r: 0, c: 0, texte: null };
  const md = "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |";
  enregistrerBlocs([{ op: "insert", at: "end", markdown: md }], null, "");
}

/** Change le tableau `b` : `changer(t)` modifie une copie, puis le bloc s'écrit. */
function changerTableau(b, t, changer, suite = null) {
  const neuf = copieTableau(t);
  changer(neuf);
  etat.cellule = suite;
  const md = tableau.ecrire(neuf);
  if (md === tableau.ecrire(t)) {
    afficherNote();
    return;
  }
  sauverBloc(b, md);
}

function menuTableau(ancre, articles) {
  document.querySelector(".menu-tableau")?.remove();
  const menu = document.createElement("div");
  menu.className = "menu-tableau";
  for (const [texte, action, danger] of articles) {
    if (!texte) {
      menu.appendChild(Object.assign(document.createElement("div"), { className: "menu-trait" }));
      continue;
    }
    const a = document.createElement("button");
    a.className = `article${danger ? " danger" : ""}`;
    a.textContent = texte;
    a.addEventListener("click", (ev) => {
      ev.stopPropagation();
      menu.remove();
      action();
    });
    menu.appendChild(a);
  }
  document.body.appendChild(menu);
  const r = ancre.getBoundingClientRect();
  const m = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - m.width - 8))}px`;
  menu.style.top = `${r.bottom + 4 + m.height > window.innerHeight ? r.top - m.height - 4 : r.bottom + 4}px`;
  setTimeout(() => document.addEventListener("mousedown", function fermer(ev) {
    if (!menu.contains(ev.target)) {
      menu.remove();
      document.removeEventListener("mousedown", fermer);
    }
  }), 0);
}

function menuColonneTableau(b, t, c, ancre) {
  const nb = (s) => Number(String(s).replace(/[^\d.,-]/g, "").replace(",", "."));
  const trier = (sens) => (x) => {
    const nombres = tableau.alignement(x, c) === "right";
    x.lignes.sort((p, q) => {
      if (!p[c] !== !q[c]) return p[c] ? -1 : 1; // les vides à la fin
      return sens * (nombres ? nb(p[c]) - nb(q[c]) : p[c].localeCompare(q[c], undefined, { numeric: true }));
    });
  };
  const aligner = (a) => (x) => (x.aligns[c] = a);
  menuTableau(ancre, [
    ["Sort A → Z", () => changerTableau(b, t, trier(1))],
    ["Sort Z → A", () => changerTableau(b, t, trier(-1))],
    [""],
    ["Align left", () => changerTableau(b, t, aligner("left"))],
    ["Align center", () => changerTableau(b, t, aligner("center"))],
    ["Align right", () => changerTableau(b, t, aligner("right"))],
    [""],
    ["Insert column left", () => changerTableau(b, t, (x) => {
      x.entete.splice(c, 0, "");
      x.aligns.splice(c, 0, "");
      x.lignes.forEach((l) => l.splice(c, 0, ""));
    }, { id: b.id, r: 0, c, texte: null })],
    ["Insert column right", () => changerTableau(b, t, (x) => {
      x.entete.splice(c + 1, 0, "");
      x.aligns.splice(c + 1, 0, "");
      x.lignes.forEach((l) => l.splice(c + 1, 0, ""));
    }, { id: b.id, r: 0, c: c + 1, texte: null })],
    ...(t.entete.length > 1
      ? [["Delete column", () => changerTableau(b, t, (x) => {
          x.entete.splice(c, 1);
          x.aligns.splice(c, 1);
          x.lignes.forEach((l) => l.splice(c, 1));
        }), true]]
      : []),
  ]);
}

function menuLigneTableau(b, t, r, ancre) {
  const vide = () => t.entete.map(() => "");
  menuTableau(ancre, [
    ["Insert row above", () => changerTableau(b, t, (x) => x.lignes.splice(r - 1, 0, vide()), { id: b.id, r, c: 0, texte: null })],
    ["Insert row below", () => changerTableau(b, t, (x) => x.lignes.splice(r, 0, vide()), { id: b.id, r: r + 1, c: 0, texte: null })],
    [""],
    ["Delete row", () => changerTableau(b, t, (x) => x.lignes.splice(r - 1, 1)), true],
  ]);
}

/** Le champ d'une case. Valide en quittant la case, ou avec Entrée / Tab. */
function editeurCase(td, b, t, r, c) {
  const valeur = r === 0 ? t.entete[c] : t.lignes[r - 1][c];
  const champ = document.createElement("input");
  champ.className = "case-editeur";
  champ.type = "text";
  champ.spellcheck = false;
  champ.value = etat.cellule?.texte ?? valeur;
  td.textContent = "";
  td.classList.add("editee");
  td.appendChild(champ);
  let fini = false;
  const finir = (garder, suite) => {
    if (fini) return;
    fini = true;
    if (!garder) {
      etat.cellule = null;
      afficherNote();
      return;
    }
    changerTableau(b, t, (x) => {
      if (r === 0) x.entete[c] = champ.value;
      else x.lignes[r - 1][c] = champ.value;
      // Tab au bout du tableau : une ligne de plus.
      if (suite && suite.r > x.lignes.length) x.lignes.push(x.entete.map(() => ""));
    }, suite);
  };
  champ.addEventListener("keydown", (ev) => {
    ev.stopPropagation();
    const n = t.entete.length;
    if (ev.key === "Escape") {
      ev.preventDefault();
      finir(false);
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      const r2 = r + (ev.shiftKey ? -1 : 1);
      finir(true, r2 >= 0 && r2 <= t.lignes.length ? { id: b.id, r: r2, c, texte: null } : null);
    } else if (ev.key === "Tab") {
      ev.preventDefault();
      let [r2, c2] = ev.shiftKey ? [r, c - 1] : [r, c + 1];
      if (c2 >= n) [r2, c2] = [r + 1, 0];
      if (c2 < 0) [r2, c2] = [r - 1, n - 1];
      finir(true, r2 >= 0 ? { id: b.id, r: r2, c: c2, texte: null } : null);
    }
  });
  champ.addEventListener("blur", () => {
    if (!redessin && champ.isConnected) finir(true, null);
  });
  // Tout le texte choisi : taper le remplace, comme dans un tableur.
  setTimeout(() => {
    champ.focus();
    champ.select();
  }, 0);
}

function elementTableau(div, b, t) {
  div.classList.add("bloc-tableau");
  let diff = null;
  if (parAgent(b)) {
    div.classList.add("change");
    div.dataset.change = b.change || "changed";
    const avant = b.change === "edited" ? tableau.lire(b.before || "") : null;
    if (avant && avant.entete.length === t.entete.length) diff = tableau.comparer(avant, t);
  }
  const boite = document.createElement("div");
  boite.className = "tableau-boite";
  const table = document.createElement("table");
  table.className = "tableau-doc";
  const caseDe = (tag, texte, r, c, avant) => {
    const td = document.createElement(tag);
    const a = tableau.alignement(t, c);
    if (a) td.style.textAlign = a;
    if (avant !== undefined) {
      td.classList.add("case-changee");
      td.title = `Was: ${avant || "(empty)"}`;
      const del = document.createElement("del");
      del.className = "avant";
      del.textContent = avant || "—";
      td.appendChild(del);
    }
    const v = document.createElement("span");
    v.className = "valeur";
    v.innerHTML = markdown.inline(texte);
    td.appendChild(v);
    td.addEventListener("click", (ev) => {
      if (ev.target.closest("a, .poignee")) return;
      ev.stopPropagation();
      if (etat.blocEdite) return;
      etat.cellule = { id: b.id, r, c, texte: null };
      editeurCase(td, b, t, r, c);
    });
    if (etat.cellule && etat.cellule.id === b.id && etat.cellule.r === r && etat.cellule.c === c) {
      setTimeout(() => editeurCase(td, b, t, r, c), 0);
    }
    return td;
  };
  const thead = document.createElement("thead");
  const tete = document.createElement("tr");
  t.entete.forEach((h, c) => {
    const th = caseDe("th", h, 0, c, diff?.entete[c]);
    const poignee = document.createElement("button");
    poignee.className = "poignee";
    poignee.textContent = "⋯";
    poignee.title = "Column options";
    poignee.addEventListener("click", (ev) => {
      ev.stopPropagation();
      menuColonneTableau(b, t, c, poignee);
    });
    th.appendChild(poignee);
    tete.appendChild(th);
  });
  thead.appendChild(tete);
  const tbody = document.createElement("tbody");
  const fantome = (cases) => {
    const tr = document.createElement("tr");
    tr.className = "ligne-retiree";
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
  for (const x of diff?.retirees || []) if (x.apres < 0) tbody.appendChild(fantome(x.cases));
  t.lignes.forEach((ligne, i) => {
    const r = i + 1;
    const tr = document.createElement("tr");
    const d = diff?.lignes[i];
    if (d?.ajoutee) {
      tr.className = "ligne-ajoutee";
      tr.title = "Added by an agent";
    }
    ligne.forEach((v, c) => tr.appendChild(caseDe("td", v, r, c, d && !d.ajoutee ? d.avant[c] : undefined)));
    const fin = document.createElement("td");
    fin.className = "fin-ligne";
    const poignee = document.createElement("button");
    poignee.className = "poignee";
    poignee.textContent = "⋯";
    poignee.title = "Row options";
    poignee.addEventListener("click", (ev) => {
      ev.stopPropagation();
      menuLigneTableau(b, t, r, poignee);
    });
    fin.appendChild(poignee);
    tr.appendChild(fin);
    tbody.appendChild(tr);
    for (const x of diff?.retirees || []) if (x.apres === i) tbody.appendChild(fantome(x.cases));
  });
  table.append(thead, tbody);
  boite.appendChild(table);
  div.appendChild(boite);
  const actions = document.createElement("div");
  actions.className = "tableau-actions";
  const bouton = (texte, titre, action) => {
    const x = document.createElement("button");
    x.className = "ajouter";
    x.textContent = texte;
    x.title = titre;
    x.addEventListener("click", (ev) => {
      ev.stopPropagation();
      action();
    });
    actions.appendChild(x);
  };
  bouton("+ Row", "Add a row", () =>
    changerTableau(b, t, (x) => x.lignes.push(x.entete.map(() => "")), { id: b.id, r: t.lignes.length + 1, c: 0, texte: null }));
  bouton("+ Column", "Add a column", () =>
    changerTableau(b, t, (x) => {
      x.entete.push("");
      x.aligns.push("");
      x.lignes.forEach((l) => l.push(""));
    }, { id: b.id, r: 0, c: t.entete.length, texte: null }));
  bouton("Markdown", "Edit this table as Markdown", () => {
    etat.cellule = null;
    editerBloc(b.id);
  });
  div.appendChild(actions);
  if (parAgent(b)) {
    const op = operationDefaire(b);
    if (op) {
      const quoi = b.change === "edited" ? "Edited by an agent" : "Added by an agent";
      div.appendChild(outilsChange(quoi, b.at, () => [op]));
    }
  }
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
  etat.retires = [];
  etat.change = -1;
  garder(REGLAGES.vu(etat.courante), etat.rev);
  afficherNote();
}

/** Le document, bloc par bloc, dans l'aperçu. */
function afficherBlocs() {
  // Le texte du bloc en cours d'édition survit au redessin.
  const champ = ui.apercu.querySelector(".bloc-editeur");
  if (champ && etat.blocEdite) etat.texteBloc = champ.value;
  const caseEditee = ui.apercu.querySelector(".case-editeur");
  if (caseEditee && etat.cellule) etat.cellule.texte = caseEditee.value;
  redessin = true;
  try {
    dessinerBlocs();
  } finally {
    redessin = false;
  }
}

function dessinerBlocs() {
  ui.apercu.textContent = "";
  const revue = barreRevue();
  if (revue) ui.apercu.appendChild(revue);
  // Les blocs retirés reviennent en fantôme à leur place.
  const retires = new Map();
  for (const r of etat.retires) {
    const cle = r.after || "";
    if (!retires.has(cle)) retires.set(cle, []);
    retires.get(cle).push(r);
  }
  const fantomes = (cle) => {
    for (const r of retires.get(cle) || []) ui.apercu.appendChild(elementRetire(r));
  };
  fantomes("");
  // Un tableau qu'on vient d'ajouter : sa première case s'édite.
  if (etat.cellule && etat.cellule.id === "nouveau") {
    const t = [...etat.blocs].reverse().find((b) => b.kind === "table");
    etat.cellule = t ? { id: t.id, r: 0, c: 0, texte: null } : null;
  }
  for (const b of etat.blocs) {
    ui.apercu.appendChild(elementBloc(b));
    fantomes(b.id);
  }
  marquerGroupes();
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
    const ajouts = document.createElement("div");
    ajouts.className = "ajouts";
    const plus = document.createElement("button");
    plus.className = "ajouter";
    plus.textContent = etat.blocs.length ? "+ Write more" : "+ Write";
    plus.addEventListener("click", () => editerBloc("+"));
    const table = document.createElement("button");
    table.className = "ajouter";
    table.textContent = "+ Table";
    table.title = "Add a table at the end";
    table.addEventListener("click", ajouterTableau);
    ajouts.append(plus, table);
    ui.apercu.appendChild(ajouts);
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
  ui.histoire.classList.toggle("cache", !etat.courante || etat.edition);
  ui.histoire.textContent = etat.histoire ? "Close history" : "History";
  if (etat.histoire && !etat.edition) {
    ui.apercu.classList.remove("cache");
    ui.editeur.classList.add("cache");
    dessinerHistoire();
    return;
  }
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

// ---- L'historique ----------------------------------------------------------------
//
// Les versions que le cœur garde (qui, quand), le texte de l'une, et la
// remettre : elle devient une version de plus, rien n'est perdu.

const AUTEURS = { user: "You", agent: "An agent", outside: "Changed outside Docs", import: "First version" };

function quand(ms) {
  const d = new Date(ms);
  const jour = new Date().toDateString() === d.toDateString()
    ? "Today"
    : d.toLocaleDateString("en", { day: "numeric", month: "short", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
  return `${jour}, ${d.toLocaleTimeString("en", { hour: "2-digit", minute: "2-digit" })}`;
}

async function chargerHistoire(doux = false) {
  const path = etat.courante;
  try {
    const r = await hubio.call("doc_versions", { path });
    if (path !== etat.courante || !etat.histoire) return;
    const avant = JSON.stringify(etat.histoire.versions);
    etat.histoire.versions = r.versions;
    if (doux && avant === JSON.stringify(r.versions)) return;
    afficherNote();
  } catch (e) {
    message(`History unavailable: ${e.message}`, true);
    fermerHistoire();
  }
}

async function ouvrirHistoire() {
  if (!etat.courante) return;
  etat.blocEdite = null;
  etat.cellule = null;
  etat.histoire = { versions: null, choisie: null, texte: null };
  afficherNote();
  await chargerHistoire();
}

function fermerHistoire() {
  etat.histoire = null;
  afficherNote();
}

async function choisirVersion(rev) {
  const h = etat.histoire;
  if (!h) return;
  h.choisie = rev;
  h.texte = null;
  afficherNote();
  try {
    const r = await hubio.call("doc_versions", { path: etat.courante, rev });
    if (etat.histoire !== h || h.choisie !== rev) return;
    h.texte = r.text;
    afficherNote();
  } catch (e) {
    message(e.message, true);
  }
}

async function remettreVersion(rev) {
  const path = etat.courante;
  try {
    await hubio.call("doc_versions", { path, rev, restore: true, current: etat.histoire.versions[0].rev });
    message("Restored. The version before is kept in the history.");
    etat.histoire = null;
    await rechargerCourante();
  } catch (e) {
    message(/changed since/.test(e.message) ? "The doc changed meanwhile: look at the history again." : e.message, true);
    await rechargerCourante();
    if (etat.histoire) chargerHistoire();
  }
}

function dessinerHistoire() {
  const h = etat.histoire;
  ui.apercu.textContent = "";
  const boite = document.createElement("div");
  boite.className = "histoire";
  const liste = document.createElement("div");
  liste.className = "histoire-liste";
  if (!h.versions) liste.appendChild(Object.assign(document.createElement("p"), { className: "discret", textContent: "Loading…" }));
  (h.versions || []).forEach((v, i) => {
    const b = document.createElement("button");
    b.className = `version${h.choisie === v.rev ? " choisie" : ""}`;
    const tete = document.createElement("div");
    tete.className = "version-tete";
    const qui = document.createElement("span");
    qui.className = `qui a-${v.author}`;
    qui.textContent = i === 0 ? `${AUTEURS[v.author] || v.author} · current` : AUTEURS[v.author] || v.author;
    const date = document.createElement("span");
    date.className = "date";
    date.textContent = quand(v.at);
    tete.append(qui, date);
    const ext = document.createElement("div");
    ext.className = "version-extrait";
    ext.textContent = v.excerpt || "(empty)";
    b.append(tete, ext);
    b.addEventListener("click", () => choisirVersion(v.rev));
    liste.appendChild(b);
  });
  const lecture = document.createElement("div");
  lecture.className = "histoire-lecture";
  if (h.choisie == null) {
    lecture.appendChild(Object.assign(document.createElement("p"), {
      className: "discret",
      textContent: "Pick a version to read it. Restoring one keeps the current text in the history.",
    }));
  } else {
    const courante = h.versions && h.versions[0] && h.versions[0].rev === h.choisie;
    const barre = document.createElement("div");
    barre.className = "histoire-barre";
    const v = (h.versions || []).find((x) => x.rev === h.choisie);
    barre.appendChild(Object.assign(document.createElement("span"), {
      textContent: v ? `${AUTEURS[v.author] || v.author} · ${quand(v.at)}` : "",
    }));
    if (!courante) {
      const r = document.createElement("button");
      r.className = "hb-btn primary";
      r.textContent = "Restore this version";
      r.addEventListener("click", () => remettreVersion(h.choisie));
      barre.appendChild(r);
    }
    lecture.appendChild(barre);
    const corps = document.createElement("div");
    corps.className = "markdown";
    corps.innerHTML = h.texte == null ? '<p class="discret">Loading…</p>' : markdown.render(h.texte);
    lecture.appendChild(corps);
    markdown.fixMath(corps);
  }
  boite.append(liste, lecture);
  ui.apercu.appendChild(boite);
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
    blocs: null, blocEdite: null, texteBloc: null, vu: Infinity, attenteDepuis: 0, histoire: null,
  });
  if (!SEULE) garder(REGLAGES.derniere, path);
  afficherListe();
  afficherNote();
  // Les blocs, et ce que l'utilisateur en a vu (jamais ouvert : tout ce
  // qu'un agent a écrit est nouveau pour lui).
  const vu = await hubio.storage.get(REGLAGES.vu(path), 0).catch(() => 0);
  if (path !== etat.courante) return;
  await chargerBlocs(vu);
  if (path !== etat.courante) return;
  etat.vu = vuDe(vu);
  // Une version vue plus haute que le document (recréé) : depuis le début.
  if (etat.vu !== (Number(vu) || 0)) await chargerBlocs(etat.vu);
  if (path !== etat.courante) return;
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
  if (ligne === undefined || etat.blocs || etat.histoire) return;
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
ui.histoire.addEventListener("click", () => {
  if (etat.histoire) fermerHistoire();
  else ouvrirHistoire();
});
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

// ---- Ce que l'utilisateur regarde, pour Hubio ----------------------------------------
//
// Le document ouvert et le texte sélectionné (dans le rendu, un bloc en
// cours d'édition ou la source) : Hubio, ouvert par-dessus (Super+K), le
// montre en pastille et le joint à la demande. Dit au cœur quand ça change.

let contexteDit = "";

/** Le texte sélectionné dans la page, ou "". */
function selectionCourante() {
  const champ = document.activeElement;
  if (champ && (champ.tagName === "TEXTAREA" || champ.tagName === "INPUT") && champ.id !== "filtre") {
    const { selectionStart: de, selectionEnd: a } = champ;
    if (typeof de === "number" && a > de) return champ.value.slice(de, a);
    return "";
  }
  const sel = window.getSelection ? window.getSelection() : null;
  if (!sel || sel.isCollapsed || !sel.anchorNode) return "";
  // Seulement dans le document (pas la liste à côté).
  if (!ui.apercu.contains(sel.anchorNode) || !ui.apercu.contains(sel.focusNode)) return "";
  return sel.toString();
}

function direContexte() {
  const path = etat.ouverte ? etat.courante : null;
  const ctx = path
    ? {
        path,
        title: (notes.get(path) || {}).title || undefined,
        // Par caractères (pas d'émoji coupé en deux) ; le cœur coupe à 8000.
        selection: Array.from(selectionCourante()).slice(0, 8001).join("") || undefined,
      }
    : null;
  const cle = JSON.stringify(ctx);
  if (cle === contexteDit) return;
  contexteDit = cle;
  (ctx ? hubio.context.set(ctx) : hubio.context.clear()).catch((e) => {
    // Refusé (le cœur a effacé l'ancien) : on redira au prochain changement.
    contexteDit = "";
    console.log(`Docs: context not sent (${e.message})`);
  });
}

let contexteMinuteur = 0;
const direContexteBientot = () => {
  clearTimeout(contexteMinuteur);
  contexteMinuteur = setTimeout(direContexte, 60);
};
document.addEventListener("selectionchange", direContexteBientot);
document.addEventListener("mouseup", direContexteBientot);
document.addEventListener("keyup", direContexteBientot);
// Une autre fenêtre de Docs a pu parler entre-temps : celle qu'on reprend redit.
window.addEventListener("focus", () => {
  contexteDit = "";
  direContexte();
});
// Servo ne signale pas toujours la sélection : on regarde aussi de temps en temps.
setInterval(direContexte, 1000);
