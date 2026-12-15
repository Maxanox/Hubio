// Désigner quelque chose dans une demande, avec deux signes :
//   @ pour les acteurs : les threads (les plus récents d'abord) et les agents ;
//   # pour les contenus : ce que la page ouverte contient (les notes et
//     fichiers du hub), les hubs, les apps, et les notes et fichiers de tout
//     l'OS trouvés par le catalogue (`os_search`).
// Le choix s'écrit « @Nom » ou « #Nom » dans le champ. À l'envoi, `encoder`
// le remplace par la balise de l'objet (#lib/objets.ts), que l'interface rend
// en pastille et que l'agent lit avec son identifiant (un chemin pour un
// fichier, qu'il peut passer à `doc_read`).
//
// Une mention ne donne aucun droit : c'est une référence. L'agent qui veut
// lire l'objet passe par ses outils et par la politique, comme toujours.
//
//   <input use:mentions={{ extra: () => chosesDeLaPage }} />  (ou un <textarea>)
//
// Le menu est posé dans le parent du champ (qui doit être positionné) et
// dessiné par les classes `.hb-mention-*` du thème.

import type { Action } from 'svelte/action';
import { memo } from './memo.js';
import { core, type OsItem } from './core.js';
import { COMMANDES } from './commandes.js';
import { balise, type NomObjet, type ObjetCite } from './objets.js';

export interface Mentionnable extends ObjetCite {
	/** Ce qui s'affiche à droite : « hub », « thread », « app »… */
	genre: string;
	/** Une commande (« /clear ») et non un objet : elle remplace le texte du champ. */
	commande?: string;
	/** Le signe tapé (« @ » ou « # ») : il reste devant le nom choisi. */
	signe?: Signe;
}

const GENRES: Record<NomObjet, string> = {
	Thread: 'thread',
	Hub: 'hub',
	App: 'app',
	Agent: 'agent',
	File: 'file',
	Item: 'item'
};

/** Les deux signes : « @ » désigne un acteur, « # » un contenu. */
export type Signe = '@' | '#';

/** Les mentions choisies, par signe et nom affiché (« #Budget ») : de quoi
 *  encoder à l'envoi. */
const choisies = new Map<string, ObjetCite>();

const echapper = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Remplace chaque « @Nom » ou « #Nom » choisi dans le menu par la balise
 *  de l'objet, en une passe : les plus longs d'abord (« #Budget 2027 » avant
 *  « #Budget »), seulement en mot entier (« #Budgets » reste du texte), et
 *  jamais dans une balise déjà posée. Les choix sont ensuite oubliés : une
 *  mention vaut pour le message où on l'a choisie. */
export function encoder(texte: string): string {
	const cles = [...choisies.keys()].sort((a, b) => b.length - a.length);
	if (cles.length === 0) return texte;
	const re = new RegExp(`(^|[\\s(\\[{'"])(${cles.map(echapper).join('|')})(?=$|[\\s.,;:!?)\\]}'"])`, 'g');
	const out = texte.replace(re, (_, avant: string, cle: string) => avant + balise(choisies.get(cle)!));
	choisies.clear();
	return out;
}

const net = (s: string) =>
	s
		.replace(/[<>@#"]/g, ' ')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, 60);

/** Les acteurs (@) : les threads, les plus récents en tête, puis les agents. */
function acteurs(): Mentionnable[] {
	const out: Mentionnable[] = [];
	const agents = new Set(memo.components.filter((c) => c.kind === 'agent').map((c) => c.id));
	for (const t of [...memo.tasks].sort((a, b) => b.id - a.id)) {
		if (t.parent === undefined || t.follows !== undefined || !t.description) continue;
		out.push({ tag: 'Thread', id: String(t.id), label: net(t.description), genre: GENRES.Thread });
	}
	for (const c of memo.components) {
		if (agents.has(c.id)) out.push({ tag: 'Agent', id: c.id, label: net(c.name), genre: GENRES.Agent });
	}
	return out.filter((c) => c.label);
}

/** Les contenus (#) connus sans demander au cœur : ceux de la page, les
 *  hubs, les apps. */
function contenus(extra: Mentionnable[]): Mentionnable[] {
	const out: Mentionnable[] = extra.map((c) => ({ ...c, label: net(c.label) }));
	for (const h of memo.hubs) {
		if (!h.archived) out.push({ tag: 'Hub', id: h.id, label: net(h.name), genre: GENRES.Hub });
	}
	for (const a of memo.apps) out.push({ tag: 'App', id: a.id, label: net(a.name), genre: GENRES.App });
	return out.filter((c) => c.label);
}

/** Une note ou un fichier trouvé par le catalogue, désigné par son chemin. */
export function depuisCatalogue(item: OsItem): Mentionnable | undefined {
	if (item.kind !== 'note' && item.kind !== 'file') return undefined;
	const deux = item.ref.indexOf(':');
	const chemin = deux > 0 ? item.ref.slice(deux + 1) : '';
	const label = net(item.title);
	if (!chemin || !label) return undefined;
	// Le dossier, pour distinguer deux « README ».
	const dossier = chemin.split('/').slice(-2, -1)[0];
	return { tag: 'File', id: chemin, label, genre: dossier ? `${item.kind} · ${dossier}` : item.kind };
}

/** Le signe et le mot en cours juste avant le curseur, ou rien. Un « # »
 *  suivi d'une espace (un titre Markdown) n'ouvre rien. */
export function enCours(avant: string): { signe: Signe; mot: string } | undefined {
	const m = /(^|\s)([@#])([^\s@#]{0,40})$/.exec(avant);
	return m ? { signe: m[2] as Signe, mot: m[3] } : undefined;
}

const sansAccent = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();

export interface MentionsOptions {
	/** D'autres contenus à proposer en tête après « # » (ceux de la page). */
	extra?: () => Mentionnable[];
}

const MAX = 8;

export const mentions: Action<HTMLInputElement | HTMLTextAreaElement, MentionsOptions | undefined> = (champ: HTMLInputElement | HTMLTextAreaElement, options) => {
	let opts = options ?? {};
	let menu: HTMLDivElement | undefined;
	let propositions: Mentionnable[] = [];
	let actif = 0;
	/** Où commence le « @ » ou le « # » en cours dans la valeur du champ. */
	let debut = -1;
	/** Les notes et fichiers que le catalogue a rendus, et pour quel mot. */
	let trouves: Mentionnable[] = [];
	let trouvesPour: string | undefined;
	let minuterie: ReturnType<typeof setTimeout> | undefined;
	let generation = 0;
	/** Le mot en cours, et si on a bougé dans le menu (flèches, souris). */
	let courant: { signe: Signe; mot: string } | undefined;
	let navigue = false;

	const curseur = () => champ.selectionStart ?? champ.value.length;

	function fermer() {
		menu?.remove();
		menu = undefined;
		debut = -1;
		clearTimeout(minuterie);
		generation++;
	}

	function dessiner() {
		if (!menu) {
			menu = document.createElement('div');
			menu.className = 'hb-mention-menu hb-pop-in';
			menu.setAttribute('role', 'listbox');
			// Garder le focus dans le champ pendant le clic.
			menu.addEventListener('mousedown', (e) => e.preventDefault());
			(champ.parentElement ?? document.body).appendChild(menu);
		}
		menu.textContent = '';
		propositions.forEach((p, i) => {
			const ligne = document.createElement('button');
			ligne.type = 'button';
			ligne.className = 'hb-mention-item' + (i === actif ? ' actif' : '');
			ligne.setAttribute('role', 'option');
			const nom = document.createElement('span');
			nom.className = 'nom';
			nom.textContent = p.label;
			const genre = document.createElement('span');
			genre.className = 'genre';
			genre.textContent = p.genre;
			ligne.append(nom, genre);
			ligne.addEventListener('click', () => choisir(i));
			ligne.addEventListener('mouseenter', () => {
				navigue = true;
				if (actif === i) return;
				actif = i;
				dessiner();
			});
			menu!.appendChild(ligne);
		});
	}

	function suivre() {
		const avant = champ.value.slice(0, curseur());
		// « / » en tête du champ : les commandes de la conversation.
		const c = /^\/([a-zA-Z-]{0,20})$/.exec(champ.value);
		if (c) {
			debut = 0;
			const q = c[1].toLowerCase();
			propositions = COMMANDES.filter((x) => x.nom.startsWith(q) && x.nom !== q).map((x) => ({
				tag: 'Hub',
				id: x.nom,
				label: '/' + x.nom,
				genre: x.description,
				commande: x.nom
			}));
			if (propositions.length === 0) return fermer();
			actif = Math.min(actif, propositions.length - 1);
			return dessiner();
		}
		const m = enCours(avant);
		courant = m;
		if (!m) return fermer();
		debut = avant.length - m.mot.length - 1;
		const q = sansAccent(m.mot);
		const parNom = (liste: Mentionnable[]) =>
			q
				? [
						...liste.filter((c) => sansAccent(c.label).startsWith(q)),
						...liste.filter((c) => !sansAccent(c.label).startsWith(q) && sansAccent(c.label).includes(q))
					]
				: liste;
		let tous: Mentionnable[];
		if (m.signe === '@') {
			annulerRecherche();
			tous = parNom(acteurs());
		} else {
			// Ce qui est connu d'abord, puis le catalogue : ses réponses arrivent
			// après coup et ne doivent pas passer devant la ligne choisie. Celles
			// du mot d'avant restent si leur nom correspond (pas de clignotement).
			const catalogue = trouvesPour === q ? trouves : parNom(trouves);
			tous = [...parNom(contenus(opts.extra?.() ?? [])), ...catalogue];
			if (trouvesPour !== q && q) chercher(q, m.mot);
			else annulerRecherche();
		}
		const vus = new Set<string>();
		propositions = tous
			.filter((c) => {
				const cle = c.tag + ':' + c.id;
				if (vus.has(cle)) return false;
				vus.add(cle);
				return true;
			})
			.slice(0, MAX)
			.map((c) => ({ ...c, signe: m.signe }));
		if (propositions.length === 0) {
			if (m.signe === '@') return fermer();
			// Rien de connu pour l'instant : le catalogue peut encore répondre.
			menu?.remove();
			menu = undefined;
			return;
		}
		actif = Math.min(actif, propositions.length - 1);
		dessiner();
	}

	/** Les notes et fichiers de tout l'OS pour ce mot, un peu après la
	 *  frappe ; le menu se redessine quand ils arrivent, si on n'a pas
	 *  tapé autre chose entre-temps. */
	function annulerRecherche() {
		clearTimeout(minuterie);
		generation++;
	}

	function chercher(q: string, mot: string) {
		clearTimeout(minuterie);
		const n = ++generation;
		minuterie = setTimeout(() => {
			core.osSearch(mot, { kinds: ['note', 'file'], limit: 6 }).then(
				(r) => {
					if (n !== generation) return;
					trouves = r.items.map(depuisCatalogue).filter((x): x is Mentionnable => !!x);
					trouvesPour = q;
					if (document.activeElement === champ) suivre();
				},
				() => {}
			);
		}, 150);
	}

	function choisir(i: number) {
		const p = propositions[i];
		if (!p || debut < 0) return;
		if (p.commande) {
			champ.value = '/' + p.commande;
			fermer();
			champ.dispatchEvent(new Event('input', { bubbles: true }));
			champ.setSelectionRange(champ.value.length, champ.value.length);
			return;
		}
		const signe = p.signe ?? '@';
		// Deux choses du même nom dans un message : la seconde prend « (2) ».
		let label = p.label;
		for (let n = 2; choisies.has(signe + label) && choisies.get(signe + label)!.id !== p.id; n++) {
			label = `${p.label} (${n})`;
		}
		choisies.set(signe + label, { tag: p.tag, id: p.id, label: p.label });
		const fin = curseur();
		const pose = signe + label + ' ';
		champ.value = champ.value.slice(0, debut) + pose + champ.value.slice(fin);
		const place = debut + pose.length;
		fermer();
		// Prévenir Svelte (bind:value), puis remettre le curseur après la mention.
		champ.dispatchEvent(new Event('input', { bubbles: true }));
		champ.setSelectionRange(place, place);
	}

	function touche(ev: Event) {
		const e = ev as KeyboardEvent;
		if (!menu) return;
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const n = propositions.length;
			actif = (actif + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
			navigue = true;
			dessiner();
		} else if (e.key === 'Enter' && courant?.signe === '#' && !navigue && !voulu()) {
			// « issue #12 » puis Entrée : on envoie, le menu ne prend pas la main.
			fermer();
		} else if (e.key === 'Enter' || e.key === 'Tab') {
			// Avant l'envoi du formulaire.
			e.preventDefault();
			e.stopPropagation();
			choisir(actif);
		} else if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			fermer();
		}
	}

	/** Après « # », Entrée choisit seulement si le mot tapé (deux lettres au
	 *  moins, pas un nombre) commence le nom de la ligne : sinon c'est du texte. */
	function voulu(): boolean {
		const mot = sansAccent(courant?.mot ?? '');
		const p = propositions[actif];
		return !!p && mot.length >= 2 && !/^\d+$/.test(mot) && sansAccent(p.label).startsWith(mot);
	}

	const surSaisie = () => {
		actif = 0;
		navigue = false;
		suivre();
	};
	champ.addEventListener('input', surSaisie);
	champ.addEventListener('click', suivre);
	champ.addEventListener('keydown', touche, true);
	champ.addEventListener('blur', fermer);

	return {
		update(next) {
			opts = next ?? {};
		},
		destroy() {
			fermer();
			champ.removeEventListener('input', surSaisie);
			champ.removeEventListener('click', suivre);
			champ.removeEventListener('keydown', touche, true);
			champ.removeEventListener('blur', fermer);
		}
	};
};
