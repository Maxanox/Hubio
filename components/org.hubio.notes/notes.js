// Notes : la logique de l'app. Tout accès aux notes passe par hubio.call
// (hubio.js), donc par le cœur, qui vérifie les droits de l'app.
"use strict";

const DOSSIER = "~/Documents/Notes";
const RAFRAICHIR_MS = 3000;

// Ouverte seule (galerie des apps) : toutes les notes de ~/Documents/Notes.
// Ouverte comme vue d'un hub (?hub=…, table [hub] du hubio.toml) : les seules
// notes du hub, que le cœur limite de toute façon ; une note créée ici est
// rangée dans le hub. ?open=<chemin> : cette note seule, sans la liste
// (l'onglet du hub porte le nom de la note).
const adresse = new URLSearchParams(location.search);
const HUB = adresse.get("hub");
const SEULE = HUB ? adresse.get("open") : null;

const $ = (id) => document.getElementById(id);
const ui = {
  liste: $("liste"), filtre: $("filtre"), pied: $("pied"), vide: $("vide"), note: $("note"),
  titre: $("titre"), chemin: $("chemin"), etat: $("etat"), apercu: $("apercu"),
  editeur: $("editeur"), basculer: $("basculer"), enregistrer: $("enregistrer"),
  corbeille: $("corbeille"), message: $("message"), lieu: $("lieu"),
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
const nomDe = (path) => path.slice(path.lastIndexOf("/") + 1);
const estNote = (e) => e.kind === "fichier" && /\.(md|markdown|txt)$/i.test(e.name);

/** Des chemins libres, tirés du titre : « Courses.md », « Courses (2).md »… */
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
        console.log(`Notes : ${m.target} illisible (${e.message})`);
      }
    }
    return sorties;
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
  const entrees = await entreesVisibles();
  let change = false;
  const vus = new Set();
  for (const e of entrees) {
    vus.add(e.path);
    const connue = notes.get(e.path);
    if (connue && connue.size === e.size) continue;
    await lireNote(e.path, e.size);
    change = true;
    if (!connue && !etat.premierChargement && !SEULE) {
      nouvelles.add(e.path);
      message(`Nouvelle note : ${notes.get(e.path).title}`);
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
    ui.vide.querySelector("h2").textContent = "Cette note n'est plus là";
    afficherNote();
  }
  if (change || premier) afficherListe();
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
    b.className = "element" + (n.path === etat.courante ? " actif" : "");
    const t = document.createElement("div");
    t.className = "t";
    t.textContent = n.title;
    if (nouvelles.has(n.path)) {
      const badge = document.createElement("span");
      badge.className = "nouveau";
      badge.textContent = "nouveau";
      t.appendChild(badge);
    }
    const e = document.createElement("div");
    e.className = "e";
    e.textContent = n.excerpt || "Note vide";
    b.append(t, e);
    b.addEventListener("click", () => ouvrir(n.path));
    ui.liste.appendChild(b);
  }
  if (!visibles.length) {
    const p = document.createElement("div");
    p.className = "liste-vide";
    p.textContent = filtre
      ? "Aucune note ne correspond."
      : HUB
        ? "Pas encore de note dans ce hub. Crée la première avec le bouton + : elle y sera rangée."
        : "Pas encore de note. Crée la première avec le bouton +.";
    ui.liste.appendChild(p);
  }
  const n = notes.size;
  const ou = HUB ? `Hub ${etat.hub ? `« ${etat.hub.name} »` : ""}` : DOSSIER;
  ui.pied.textContent = `${ou} · ${n} note${n > 1 ? "s" : ""}`;
  if (HUB && etat.hub) ui.lieu.textContent = etat.hub.name;
}

function afficherNote() {
  ui.vide.classList.toggle("cache", etat.ouverte);
  ui.note.classList.toggle("cache", !etat.ouverte);
  if (!etat.ouverte) return;
  const titre = markdown.title(etat.brouillon);
  ui.titre.textContent = titre || (etat.courante ? nomDe(etat.courante) : "Nouvelle note");
  ui.chemin.textContent = etat.courante
    ? etat.courante
    : HUB
      ? "Pas encore enregistrée ; sera rangée dans le hub"
      : "Pas encore enregistrée";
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

async function ouvrir(path) {
  if (path === etat.courante && etat.ouverte) return;
  if (!(await quitterNote())) return;
  const note = notes.get(path);
  if (!note) return;
  nouvelles.delete(path);
  Object.assign(etat, {
    courante: path, ouverte: true, edition: false, brouillon: note.content, modifiee: false,
  });
  afficherListe();
  afficherNote();
}

async function nouvelle() {
  if (SEULE) return;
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
      if (!ecrite) throw new Error("pas de nom libre pour cette note");
      etat.courante = ecrite;
    }
  } catch (e) {
    message(`Enregistrement impossible : ${e.message}`, true);
    return false;
  }
  const size = new TextEncoder().encode(contenu).length;
  notes.set(etat.courante, noteDe(etat.courante, size, contenu));
  etat.modifiee = false;
  afficherListe();
  afficherNote();
  message("Enregistré");
  return true;
}

async function mettreALaCorbeille() {
  if (!etat.courante) return;
  const path = etat.courante;
  try {
    await hubio.call("fs_trash", { path });
  } catch (e) {
    message(`Impossible : ${e.message}`, true);
    return;
  }
  notes.delete(path);
  fermer();
  message(HUB ? "Note mise à la corbeille, et retirée du hub" : "Note mise à la corbeille (récupérable)");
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
boucle();
direBoite();
window.addEventListener("resize", direBoite);
setInterval(direBoite, 2000);
