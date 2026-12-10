// Notes : la logique de l'app. Tout accès aux notes passe par hubio.call
// (hubio.js), donc par le cœur, qui vérifie les droits de l'app.
"use strict";

const DOSSIER = "~/Documents/Notes";
const RAFRAICHIR_MS = 3000;

const $ = (id) => document.getElementById(id);
const ui = {
  liste: $("liste"), filtre: $("filtre"), pied: $("pied"), vide: $("vide"), note: $("note"),
  titre: $("titre"), chemin: $("chemin"), etat: $("etat"), apercu: $("apercu"),
  editeur: $("editeur"), basculer: $("basculer"), enregistrer: $("enregistrer"),
  corbeille: $("corbeille"), message: $("message"),
};

/** Les notes connues : nom de fichier → { name, size, content, title, excerpt }. */
const notes = new Map();
/** Notes apparues pendant que l'app était ouverte (écrites par un agent…). */
const nouvelles = new Set();
const etat = {
  courante: null, // nom du fichier ouvert, ou null pour une note pas encore enregistrée
  ouverte: false,
  edition: false,
  brouillon: "", // texte de l'éditeur
  modifiee: false,
  premierChargement: true,
  dossierAbsent: false,
};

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
const estNote = (e) => e.kind === "fichier" && /\.(md|markdown|txt)$/i.test(e.name);

/** Un nom de fichier libre, tiré du titre : « Courses.md », « Courses (2).md »… */
function nomLibre(titre) {
  const base =
    titre.replace(/[\/\\:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim().slice(0, 60) ||
    "Note";
  let nom = `${base}.md`;
  for (let n = 2; notes.has(nom); n++) nom = `${base} (${n}).md`;
  return nom;
}

// ---- Lecture du dossier ----------------------------------------------------------

async function lireNote(nom, size) {
  const { content } = await hubio.readText(chemin(nom));
  const note = {
    name: nom,
    size,
    content,
    title: markdown.title(content) || nom.replace(/\.[^.]+$/, ""),
    excerpt: markdown.excerpt(content),
  };
  notes.set(nom, note);
  return note;
}

/** Relit le dossier ; ne relit que les notes dont la taille a changé. */
async function rafraichir() {
  let entrees;
  try {
    entrees = (await hubio.call("fs_list", { dir: DOSSIER })).entries.filter(estNote);
    etat.dossierAbsent = false;
  } catch (e) {
    // Le dossier n'existe pas encore : il sera créé au premier enregistrement.
    if (/No such file|introuvable|not found|os error 2/i.test(e.message)) {
      entrees = [];
      etat.dossierAbsent = true;
    } else {
      throw e;
    }
  }
  let change = false;
  const vus = new Set();
  for (const e of entrees) {
    vus.add(e.name);
    const connue = notes.get(e.name);
    if (connue && connue.size === e.size) continue;
    await lireNote(e.name, e.size);
    change = true;
    if (!connue && !etat.premierChargement) {
      nouvelles.add(e.name);
      message(`Nouvelle note : ${notes.get(e.name).title}`);
    }
    if (connue && e.name === etat.courante) noteChangeeAilleurs();
  }
  for (const nom of [...notes.keys()]) {
    if (!vus.has(nom)) {
      notes.delete(nom);
      change = true;
      if (nom === etat.courante && !etat.modifiee) fermer();
    }
  }
  etat.premierChargement = false;
  if (change) afficherListe();
}

/** La note ouverte a été modifiée par un autre programme (un agent…). */
function noteChangeeAilleurs() {
  if (etat.modifiee) {
    message("Cette note a changé ailleurs ; ton enregistrement la remplacera.", true);
    return;
  }
  etat.brouillon = notes.get(etat.courante).content;
  afficherNote();
  message("Note mise à jour par un autre programme");
}

// ---- Affichage -------------------------------------------------------------------

function afficherListe() {
  const filtre = sansAccents(ui.filtre.value.trim());
  const toutes = [...notes.values()].sort((a, b) => a.title.localeCompare(b.title, "fr"));
  const visibles = filtre
    ? toutes.filter((n) => sansAccents(`${n.title} ${n.content}`).includes(filtre))
    : toutes;
  ui.liste.textContent = "";
  for (const n of visibles) {
    const b = document.createElement("button");
    b.className = "element" + (n.name === etat.courante ? " actif" : "");
    const t = document.createElement("div");
    t.className = "t";
    t.textContent = n.title;
    if (nouvelles.has(n.name)) {
      const badge = document.createElement("span");
      badge.className = "nouveau";
      badge.textContent = "nouveau";
      t.appendChild(badge);
    }
    const e = document.createElement("div");
    e.className = "e";
    e.textContent = n.excerpt || "Note vide";
    b.append(t, e);
    b.addEventListener("click", () => ouvrir(n.name));
    ui.liste.appendChild(b);
  }
  if (!visibles.length) {
    const p = document.createElement("div");
    p.className = "liste-vide";
    p.textContent = filtre
      ? "Aucune note ne correspond."
      : "Pas encore de note. Crée la première avec le bouton +.";
    ui.liste.appendChild(p);
  }
  const n = notes.size;
  ui.pied.textContent = `${DOSSIER} · ${n} note${n > 1 ? "s" : ""}`;
}

function afficherNote() {
  ui.vide.classList.toggle("cache", etat.ouverte);
  ui.note.classList.toggle("cache", !etat.ouverte);
  if (!etat.ouverte) return;
  const titre = markdown.title(etat.brouillon);
  ui.titre.textContent = titre || (etat.courante ? etat.courante : "Nouvelle note");
  ui.chemin.textContent = etat.courante ? chemin(etat.courante) : "Pas encore enregistrée";
  ui.etat.textContent = etat.modifiee ? "Modifiée" : "";
  ui.enregistrer.classList.toggle("cache", !etat.modifiee);
  ui.corbeille.classList.toggle("cache", !etat.courante);
  ui.basculer.textContent = etat.edition ? "Aperçu" : "Modifier";
  ui.apercu.classList.toggle("cache", etat.edition);
  ui.editeur.classList.toggle("cache", !etat.edition);
  if (etat.edition) {
    if (ui.editeur.value !== etat.brouillon) ui.editeur.value = etat.brouillon;
  } else {
    ui.apercu.innerHTML =
      markdown.render(etat.brouillon) ||
      '<p class="discret">Note vide. Clique sur « Modifier » pour écrire.</p>';
  }
}

// ---- Actions ---------------------------------------------------------------------

/** Rend vrai si l'on peut quitter la note ouverte (rien de perdu). */
async function quitterNote() {
  if (!etat.modifiee) return true;
  return enregistrer();
}

async function ouvrir(nom) {
  if (nom === etat.courante && etat.ouverte) return;
  if (!(await quitterNote())) return;
  const note = notes.get(nom);
  if (!note) return;
  nouvelles.delete(nom);
  Object.assign(etat, {
    courante: nom, ouverte: true, edition: false, brouillon: note.content, modifiee: false,
  });
  afficherListe();
  afficherNote();
}

async function nouvelle() {
  if (!(await quitterNote())) return;
  Object.assign(etat, {
    courante: null, ouverte: true, edition: true, brouillon: "# ", modifiee: false,
  });
  afficherListe();
  afficherNote();
  ui.editeur.focus();
}

function fermer() {
  Object.assign(etat, { courante: null, ouverte: false, edition: false, brouillon: "", modifiee: false });
  afficherListe();
  afficherNote();
}

function basculer() {
  if (!etat.ouverte) return;
  etat.edition = !etat.edition;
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
      await hubio.call("fs_save", { path: chemin(etat.courante), content: contenu });
    } else {
      if (!contenu.replace(/^#\s*$/m, "").trim()) {
        fermer();
        return true;
      }
      const nom = nomLibre(markdown.title(contenu));
      await hubio.call("fs_write", { path: chemin(nom), content: contenu });
      etat.courante = nom;
    }
  } catch (e) {
    message(`Enregistrement impossible : ${e.message}`, true);
    return false;
  }
  const size = new TextEncoder().encode(contenu).length;
  notes.set(etat.courante, {
    name: etat.courante, size, content: contenu,
    title: markdown.title(contenu) || etat.courante, excerpt: markdown.excerpt(contenu),
  });
  etat.modifiee = false;
  afficherListe();
  afficherNote();
  message("Enregistré");
  return true;
}

async function mettreALaCorbeille() {
  if (!etat.courante) return;
  const nom = etat.courante;
  try {
    await hubio.call("fs_trash", { path: chemin(nom) });
  } catch (e) {
    message(`Impossible : ${e.message}`, true);
    return;
  }
  notes.delete(nom);
  fermer();
  message("Note mise à la corbeille (récupérable)");
}

// ---- Événements ------------------------------------------------------------------

ui.editeur.addEventListener("input", () => {
  etat.brouillon = ui.editeur.value;
  if (!etat.modifiee) {
    etat.modifiee = true;
  }
  ui.etat.textContent = "Modifiée";
  ui.enregistrer.classList.remove("cache");
  ui.titre.textContent = markdown.title(etat.brouillon) || "Nouvelle note";
});

// Cocher une case dans l'aperçu modifie la source, puis enregistre.
ui.apercu.addEventListener("click", (ev) => {
  const ligne = ev.target.dataset && ev.target.dataset.ligne;
  if (ligne === undefined) return;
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
    p.textContent = `Notes illisibles : ${e.message}`;
    ui.liste.appendChild(p);
  }
  setTimeout(boucle, RAFRAICHIR_MS);
}

afficherListe();
afficherNote();
boucle();
