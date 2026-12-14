// Mentionner un objet de l'OS dans une demande : on tape @, un menu
// propose les threads, les hubs, les apps, les agents (et, dans un hub, ses
// fichiers) ; le choix s'écrit « @Nom » dans le champ. À l'envoi,
// `encoder` le remplace par la balise de l'objet (#lib/objets.ts), que
// l'interface rend en pastille et que l'agent lit avec son identifiant.
//
// Une mention ne donne aucun droit : c'est une référence. L'agent qui veut
// lire l'objet passe par ses outils et par la politique, comme toujours.
//
//   <input use:mentions={{ extra: () => fichiersDuHub }} />  (ou un <textarea>)
//
// Le menu est posé dans le parent du champ (qui doit être positionné) et
// dessiné par les classes `.hb-mention-*` du thème.

import type { Action } from 'svelte/action';
import { memo } from './memo.js';
import { COMMANDES } from './commandes.js';
import { balise, type NomObjet, type ObjetCite } from './objets.js';

export interface Mentionnable extends ObjetCite {
	/** Ce qui s'affiche à droite : « hub », « thread », « app »… */
	genre: string;
	/** Une commande (« /clear ») et non un objet : elle remplace le texte du champ. */
	commande?: string;
}

const GENRES: Record<NomObjet, string> = {
	Thread: 'thread',
	Hub: 'hub',
	App: 'app',
	Agent: 'agent',
	File: 'file',
	Item: 'item'
};

/** Les mentions choisies, par nom affiché : de quoi encoder à l'envoi. */
const choisies = new Map<string, ObjetCite>();

/** Remplace chaque « @Nom » choisi dans le menu par la balise de l'objet. */
export function encoder(texte: string): string {
	const noms = [...choisies.keys()].sort((a, b) => b.length - a.length);
	let out = texte;
	for (const nom of noms) {
		const cle = '@' + nom;
		if (out.includes(cle)) out = out.split(cle).join(balise(choisies.get(nom)!));
	}
	return out;
}

const net = (s: string) =>
	s
		.replace(/[<>@"]/g, ' ')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, 60);

/** Ce qu'on peut mentionner, d'après ce que l'interface a lu du cœur. */
function candidats(extra: Mentionnable[]): Mentionnable[] {
	const out: Mentionnable[] = [...extra];
	const agents = new Set(memo.components.filter((c) => c.kind === 'agent').map((c) => c.id));
	// Les threads d'abord, les plus récents en tête.
	for (const t of [...memo.tasks].sort((a, b) => b.id - a.id)) {
		if (t.parent === undefined || t.follows !== undefined || !t.description) continue;
		out.push({ tag: 'Thread', id: String(t.id), label: net(t.description), genre: GENRES.Thread });
	}
	for (const h of memo.hubs) {
		if (!h.archived) out.push({ tag: 'Hub', id: h.id, label: net(h.name), genre: GENRES.Hub });
	}
	for (const a of memo.apps) out.push({ tag: 'App', id: a.id, label: net(a.name), genre: GENRES.App });
	for (const c of memo.components) {
		if (agents.has(c.id)) out.push({ tag: 'Agent', id: c.id, label: net(c.name), genre: GENRES.Agent });
	}
	return out.filter((c) => c.label);
}

const sansAccent = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();

export interface MentionsOptions {
	/** D'autres objets à proposer en tête (les fichiers du hub). */
	extra?: () => Mentionnable[];
}

const MAX = 8;

export const mentions: Action<HTMLInputElement | HTMLTextAreaElement, MentionsOptions | undefined> = (champ: HTMLInputElement | HTMLTextAreaElement, options) => {
	let opts = options ?? {};
	let menu: HTMLDivElement | undefined;
	let propositions: Mentionnable[] = [];
	let actif = 0;
	/** Où commence le « @ » en cours dans la valeur du champ. */
	let debut = -1;

	const curseur = () => champ.selectionStart ?? champ.value.length;

	function fermer() {
		menu?.remove();
		menu = undefined;
		debut = -1;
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
		const m = /(^|\s)@([^\s@]{0,40})$/.exec(avant);
		if (!m) return fermer();
		debut = avant.length - m[2].length - 1;
		const q = sansAccent(m[2]);
		const tous = candidats(opts.extra?.() ?? []);
		propositions = (
			q
				? [
						...tous.filter((c) => sansAccent(c.label).startsWith(q)),
						...tous.filter((c) => !sansAccent(c.label).startsWith(q) && sansAccent(c.label).includes(q))
					]
				: tous
		).slice(0, MAX);
		if (propositions.length === 0) return fermer();
		actif = Math.min(actif, propositions.length - 1);
		dessiner();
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
		choisies.set(p.label, { tag: p.tag, id: p.id, label: p.label });
		const fin = curseur();
		const pose = '@' + p.label + ' ';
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
			dessiner();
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

	const surSaisie = () => {
		actif = 0;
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
