// Désigner quelque chose dans une demande, avec deux signes :
//   @ pour les acteurs : les threads (les plus récents d'abord) et les agents ;
//   # pour les contenus : ce que la page ouverte contient (les docs et
//     fichiers du hub), les hubs, les apps, et les docs et fichiers de tout
//     l'OS trouvés par le catalogue (`os_search`).
// Le choix s'écrit « @Nom » ou « #Nom » dans le champ. À l'envoi, `encoder`
// le remplace par la balise de l'objet (#lib/objects.ts), que l'interface rend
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
import { COMMANDS } from './commands.js';
import { tag, type ObjectName, type CitedObject } from './objects.js';

export interface Mentionable extends CitedObject {
	/** Ce qui s'affiche à droite : « hub », « thread », « app »… */
	objectKind: string;
	/** Une commande (« /clear ») et non un objet : elle remplace le texte du champ. */
	command?: string;
	/** Le signe tapé (« @ » ou « # ») : il reste devant le nom choisi. */
	sign?: Sign;
}

const KINDS: Record<ObjectName, string> = {
	Thread: 'thread',
	Hub: 'hub',
	App: 'app',
	Agent: 'agent',
	File: 'file',
	Item: 'item'
};

/** Les deux signes : « @ » désigne un acteur, « # » un contenu. */
export type Sign = '@' | '#';

/** Les mentions choisies, par signe et nom affiché (« #Budget ») : de quoi
 *  encoder à l'envoi. */
const chosenObjects = new Map<string, CitedObject>();

const escapeRegExp = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Names an object in a message as if it had been chosen in the menu: what
 *  to write in the field (`encoder` turns it into the object's tag). */
export function mention(object: CitedObject, sign: Sign): string {
	const label = net(object.label) || object.tag;
	chosenObjects.set(sign + label, { ...object, label });
	return sign + label;
}

/** Remplace chaque « @Nom » ou « #Nom » choisi dans le menu par la balise
 *  de l'objet, en une passe : les plus longs d'abord (« #Budget 2027 » avant
 *  « #Budget »), seulement en mot entier (« #Budgets » reste du texte), et
 *  jamais dans une balise déjà posée. Les choix sont ensuite oubliés : une
 *  mention vaut pour le message où on l'a choisie. */
export function encoder(text: string): string {
	const keys = [...chosenObjects.keys()].sort((a, b) => b.length - a.length);
	if (keys.length === 0) return text;
	const re = new RegExp(`(^|[\\s(\\[{'"])(${keys.map(escapeRegExp).join('|')})(?=$|[\\s.,;:!?)\\]}'"])`, 'g');
	const out = text.replace(re, (_, before: string, key: string) => before + tag(chosenObjects.get(key)!));
	chosenObjects.clear();
	return out;
}

const net = (s: string) =>
	s
		.replace(/[<>@#"]/g, ' ')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, 60);

/** Les acteurs (@) : les threads, les plus récents en tête, puis les agents. */
function actors(): Mentionable[] {
	const out: Mentionable[] = [];
	const agents = new Set(memo.components.filter((c) => c.kind === 'agent').map((c) => c.id));
	for (const t of [...memo.tasks].sort((a, b) => b.id - a.id)) {
		if (t.parent === undefined || t.follows !== undefined || !t.description) continue;
		out.push({ tag: 'Thread', id: String(t.id), label: net(t.description), objectKind: KINDS.Thread });
	}
	for (const c of memo.components) {
		if (agents.has(c.id)) out.push({ tag: 'Agent', id: c.id, label: net(c.name), objectKind: KINDS.Agent });
	}
	return out.filter((c) => c.label);
}

/** Les contenus (#) connus sans demander au cœur : ceux de la page, les
 *  hubs, les apps. */
function contents(extra: Mentionable[]): Mentionable[] {
	const out: Mentionable[] = extra.map((c) => ({ ...c, label: net(c.label) }));
	for (const h of memo.hubs) {
		if (!h.archived) out.push({ tag: 'Hub', id: h.id, label: net(h.name), objectKind: KINDS.Hub });
	}
	for (const a of memo.apps) out.push({ tag: 'App', id: a.id, label: net(a.name), objectKind: KINDS.App });
	return out.filter((c) => c.label);
}

/** Un doc ou un fichier trouvé par le catalogue, désigné par son chemin. */
export function fromCatalog(item: OsItem): Mentionable | undefined {
	if (item.kind !== 'doc' && item.kind !== 'file') return undefined;
	const both = item.ref.indexOf(':');
	const path = both > 0 ? item.ref.slice(both + 1) : '';
	const label = net(item.title);
	if (!path || !label) return undefined;
	// Le dossier, pour distinguer deux « README ».
	const folder = path.split('/').slice(-2, -1)[0];
	return { tag: 'File', id: path, label, objectKind: folder ? `${item.kind} · ${folder}` : item.kind };
}

/** Le signe et le mot en cours juste avant le curseur, ou rien. Un « # »
 *  suivi d'une espace (un titre Markdown) n'ouvre rien. */
export function running(before: string): { sign: Sign; word: string } | undefined {
	const m = /(^|\s)([@#])([^\s@#]{0,40})$/.exec(before);
	return m ? { sign: m[2] as Sign, word: m[3] } : undefined;
}

const stripAccents = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();

export interface MentionsOptions {
	/** D'autres contenus à proposer en tête après « # » (ceux de la page). */
	extra?: () => Mentionable[];
}

const MAX = 8;

export const mentions: Action<HTMLInputElement | HTMLTextAreaElement, MentionsOptions | undefined> = (field: HTMLInputElement | HTMLTextAreaElement, options) => {
	let opts = options ?? {};
	let menu: HTMLDivElement | undefined;
	let suggestions: Mentionable[] = [];
	let active = 0;
	/** Où commence le « @ » ou le « # » en cours dans la valeur du champ. */
	let start = -1;
	/** Les docs et fichiers que le catalogue a rendus, et pour quel mot. */
	let found: Mentionable[] = [];
	let foundFor: string | undefined;
	let timer: ReturnType<typeof setTimeout> | undefined;
	let generation = 0;
	/** Le mot en cours, et si on a bougé dans le menu (flèches, souris). */
	let current: { sign: Sign; word: string } | undefined;
	let navigating = false;

	const caret = () => field.selectionStart ?? field.value.length;

	function close() {
		menu?.remove();
		menu = undefined;
		start = -1;
		clearTimeout(timer);
		generation++;
	}

	function draw() {
		if (!menu) {
			menu = document.createElement('div');
			menu.className = 'hb-mention-menu hb-pop-in';
			menu.setAttribute('role', 'listbox');
			// Garder le focus dans le champ pendant le clic.
			menu.addEventListener('mousedown', (e) => e.preventDefault());
			(field.parentElement ?? document.body).appendChild(menu);
		}
		menu.textContent = '';
		suggestions.forEach((p, i) => {
			const row = document.createElement('button');
			row.type = 'button';
			row.className = 'hb-mention-item' + (i === active ? ' active' : '');
			row.setAttribute('role', 'option');
			const name = document.createElement('span');
			name.className = 'name';
			name.textContent = p.label;
			const objectKind = document.createElement('span');
			objectKind.className = 'objectKind';
			objectKind.textContent = p.objectKind;
			row.append(name, objectKind);
			row.addEventListener('click', () => choose(i));
			row.addEventListener('mouseenter', () => {
				navigating = true;
				if (active === i) return;
				active = i;
				draw();
			});
			menu!.appendChild(row);
		});
	}

	function watch() {
		const before = field.value.slice(0, caret());
		// « / » en tête du champ : les commandes de la conversation.
		const c = /^\/([a-zA-Z-]{0,20})$/.exec(field.value);
		if (c) {
			start = 0;
			const q = c[1].toLowerCase();
			suggestions = COMMANDS.filter((x) => x.name.startsWith(q) && x.name !== q).map((x) => ({
				tag: 'Hub',
				id: x.name,
				label: '/' + x.name,
				objectKind: x.description,
				command: x.name
			}));
			if (suggestions.length === 0) return close();
			active = Math.min(active, suggestions.length - 1);
			return draw();
		}
		const m = running(before);
		current = m;
		if (!m) return close();
		start = before.length - m.word.length - 1;
		const q = stripAccents(m.word);
		const byName = (list: Mentionable[]) =>
			q
				? [
						...list.filter((c) => stripAccents(c.label).startsWith(q)),
						...list.filter((c) => !stripAccents(c.label).startsWith(q) && stripAccents(c.label).includes(q))
					]
				: list;
		let all: Mentionable[];
		if (m.sign === '@') {
			cancelSearch();
			all = byName(actors());
		} else {
			// Ce qui est connu d'abord, puis le catalogue : ses réponses arrivent
			// après coup et ne doivent pas passer devant la ligne choisie. Celles
			// du mot d'avant restent si leur nom correspond (pas de clignotement).
			const catalog = foundFor === q ? found : byName(found);
			all = [...byName(contents(opts.extra?.() ?? [])), ...catalog];
			if (foundFor !== q && q) search(q, m.word);
			else cancelSearch();
		}
		const seen = new Set<string>();
		suggestions = all
			.filter((c) => {
				const key = c.tag + ':' + c.id;
				if (seen.has(key)) return false;
				seen.add(key);
				return true;
			})
			.slice(0, MAX)
			.map((c) => ({ ...c, sign: m.sign }));
		if (suggestions.length === 0) {
			if (m.sign === '@') return close();
			// Rien de connu pour l'instant : le catalogue peut encore répondre.
			menu?.remove();
			menu = undefined;
			return;
		}
		active = Math.min(active, suggestions.length - 1);
		draw();
	}

	/** Les docs et fichiers de tout l'OS pour ce mot, un peu après la
	 *  frappe ; le menu se redessine quand ils arrivent, si on n'a pas
	 *  tapé autre chose entre-temps. */
	function cancelSearch() {
		clearTimeout(timer);
		generation++;
	}

	function search(q: string, word: string) {
		clearTimeout(timer);
		const n = ++generation;
		timer = setTimeout(() => {
			core.osSearch(word, { kinds: ['doc', 'file'], limit: 6 }).then(
				(r) => {
					if (n !== generation) return;
					found = r.items.map(fromCatalog).filter((x): x is Mentionable => !!x);
					foundFor = q;
					if (document.activeElement === field) watch();
				},
				() => {}
			);
		}, 150);
	}

	function choose(i: number) {
		const p = suggestions[i];
		if (!p || start < 0) return;
		if (p.command) {
			field.value = '/' + p.command;
			close();
			field.dispatchEvent(new Event('input', { bubbles: true }));
			field.setSelectionRange(field.value.length, field.value.length);
			return;
		}
		const sign = p.sign ?? '@';
		// Deux choses du même nom dans un message : la seconde prend « (2) ».
		let label = p.label;
		for (let n = 2; chosenObjects.has(sign + label) && chosenObjects.get(sign + label)!.id !== p.id; n++) {
			label = `${p.label} (${n})`;
		}
		chosenObjects.set(sign + label, { tag: p.tag, id: p.id, label: p.label });
		const end = caret();
		const placed = sign + label + ' ';
		field.value = field.value.slice(0, start) + placed + field.value.slice(end);
		const place = start + placed.length;
		close();
		// Prévenir Svelte (bind:value), puis remettre le curseur après la mention.
		field.dispatchEvent(new Event('input', { bubbles: true }));
		field.setSelectionRange(place, place);
	}

	function shortcutKey(ev: Event) {
		const e = ev as KeyboardEvent;
		if (!menu) return;
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const n = suggestions.length;
			active = (active + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
			navigating = true;
			draw();
		} else if (e.key === 'Enter' && current?.sign === '#' && !navigating && !wanted()) {
			// « issue #12 » puis Entrée : on envoie, le menu ne prend pas la main.
			close();
		} else if (e.key === 'Enter' || e.key === 'Tab') {
			// Avant l'envoi du formulaire.
			e.preventDefault();
			e.stopPropagation();
			choose(active);
		} else if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			close();
		}
	}

	/** Après « # », Entrée choisit seulement si le mot tapé (deux lettres au
	 *  moins, pas un nombre) commence le nom de la ligne : sinon c'est du texte. */
	function wanted(): boolean {
		const word = stripAccents(current?.word ?? '');
		const p = suggestions[active];
		return !!p && word.length >= 2 && !/^\d+$/.test(word) && stripAccents(p.label).startsWith(word);
	}

	const onInput = () => {
		active = 0;
		navigating = false;
		watch();
	};
	field.addEventListener('input', onInput);
	field.addEventListener('click', watch);
	field.addEventListener('keydown', shortcutKey, true);
	field.addEventListener('blur', close);

	return {
		update(next) {
			opts = next ?? {};
		},
		destroy() {
			close();
			field.removeEventListener('input', onInput);
			field.removeEventListener('click', watch);
			field.removeEventListener('keydown', shortcutKey, true);
			field.removeEventListener('blur', close);
		}
	};
};
