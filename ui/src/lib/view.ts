// Les petites mises en page qu'un agent peut poser dans sa réponse : un bloc
// `<View>…</View>` fait d'une liste FERMÉE de balises, rendues par les
// composants de l'OS (`AgentView.svelte`). Ce n'est pas du HTML : rien ici
// n'est exécuté ni stylé par l'agent. Les garanties :
//
// - seules les balises et les attributs de `BALISES` existent ; une balise
//   inconnue ne rend que son texte, un attribut inconnu est ignoré ;
// - les valeurs d'attribut sont des mots d'une liste, des nombres bornés ou
//   du texte court : jamais d'URL, de style, de classe ni de gestionnaire ;
// - la taille est bornée (nœuds, profondeur, texte, boîtes d'un schéma) ; un
//   bloc qui dépasse, ou mal formé, est rendu en simple texte ;
// - le seul clic possible ouvre un objet de l'OS (pastilles de `objets.ts`).
//
//   <View>
//     <Row>
//       <Card title="Budget"><Stat value="640 €" label="dépensé" /><Meter value={64} /></Card>
//       <Card title="Étapes"><Steps><Step title="Vols" state="done" /><Step title="Hôtel" state="active" /></Steps></Card>
//     </Row>
//     <Diagram><Box id="a" title="Demande" /><Box id="b" title="Thread" /><Arrow from="a" to="b" label="confie" /></Diagram>
//   </View>

import { NOMS, type NomObjet, type ObjetCite } from './objets.js';

export const LIMITES = {
	/** Longueur du bloc, balises comprises. */
	source: 6000,
	noeuds: 80,
	profondeur: 6,
	/** Texte d'un attribut. */
	attribut: 80,
	boites: 12,
	fleches: 24,
	colonnes: 4
} as const;

type Regle =
	| { genre: 'texte' }
	| { genre: 'mot'; mots: readonly string[] }
	| { genre: 'nombre'; min: number; max: number }
	| { genre: 'cle' };

const texte: Regle = { genre: 'texte' };
const cle: Regle = { genre: 'cle' };
const ton: Regle = { genre: 'mot', mots: ['neutral', 'accent', 'ok', 'warn', 'danger'] };

/** La liste fermée : chaque balise, ses attributs, et les enfants qu'elle admet. */
export const BALISES = {
	View: { attributs: {}, enfants: 'blocs' },
	Row: { attributs: {}, enfants: 'blocs' },
	Column: { attributs: {}, enfants: 'blocs' },
	Grid: { attributs: { columns: { genre: 'nombre', min: 1, max: LIMITES.colonnes } }, enfants: 'blocs' },
	Card: { attributs: { title: texte, tone: ton }, enfants: 'blocs' },
	Heading: { attributs: {}, enfants: 'ligne' },
	Text: { attributs: { tone: { genre: 'mot', mots: ['normal', 'muted'] } }, enfants: 'ligne' },
	Badge: { attributs: { tone: ton }, enfants: 'ligne' },
	Meter: { attributs: { value: { genre: 'nombre', min: 0, max: 100 }, label: texte, tone: ton }, enfants: 'rien' },
	Stat: { attributs: { value: texte, label: texte }, enfants: 'rien' },
	Steps: { attributs: {}, enfants: ['Step'] },
	Step: {
		attributs: { title: texte, state: { genre: 'mot', mots: ['done', 'active', 'todo'] } },
		enfants: 'ligne'
	},
	Diagram: { attributs: {}, enfants: ['Box', 'Arrow'] },
	Box: { attributs: { id: cle, title: texte, tone: ton }, enfants: 'ligne' },
	Arrow: { attributs: { from: cle, to: cle, label: texte }, enfants: 'rien' }
} as const satisfies Record<
	string,
	{ attributs: Record<string, Regle>; enfants: 'blocs' | 'ligne' | 'rien' | readonly string[] }
>;

export type NomBalise = keyof typeof BALISES;
const estBalise = (n: string): n is NomBalise => Object.hasOwn(BALISES, n);
const estObjet = (n: string): n is NomObjet => (NOMS as readonly string[]).includes(n);
/** Ce qui se pose dans un conteneur (`blocs`) : tout sauf les pièces d'un autre. */
const HORS_BLOCS: readonly string[] = ['View', 'Step', 'Box', 'Arrow'];

export type Noeud =
	| { type: 'texte'; texte: string }
	| { type: 'objet'; objet: ObjetCite }
	| {
			type: 'balise';
			nom: NomBalise;
			attributs: Record<string, string | number>;
			enfants: Noeud[];
	  };

export type Balise = Extract<Noeud, { type: 'balise' }>;

export type Morceau =
	| { type: 'markdown'; texte: string }
	| { type: 'vue'; source: string; complet: boolean };

/**
 * La réponse découpée : le Markdown, et les blocs `<View>` (en tête de
 * ligne, hors d'un bloc de code), pris en entier pour qu'ils ne passent ni
 * par le Markdown ni par le HTML. Un bloc encore ouvert (la réponse arrive)
 * va jusqu'au bout du texte.
 */
export function decouperVues(texte: string): Morceau[] {
	const out: Morceau[] = [];
	const debut = /^[ \t]{0,3}<View\s*>/gm;
	let fin = 0;
	for (let m = debut.exec(texte); m; m = debut.exec(texte)) {
		// Dans un bloc de code (nombre impair de clôtures avant) : du texte.
		const clotures = texte.slice(fin, m.index).match(/^[ \t]{0,3}(```|~~~)/gm)?.length ?? 0;
		if (clotures % 2) continue;
		const ferme = texte.indexOf('</View>', m.index);
		const stop = ferme < 0 ? texte.length : ferme + '</View>'.length;
		if (m.index > fin) out.push({ type: 'markdown', texte: texte.slice(fin, m.index) });
		out.push({ type: 'vue', source: texte.slice(m.index, stop), complet: ferme >= 0 });
		fin = debut.lastIndex = stop;
	}
	if (fin < texte.length) out.push({ type: 'markdown', texte: texte.slice(fin) });
	return out.filter((p) => p.type === 'vue' || p.texte.trim() !== '');
}

// ---------------------------------------------------------------------------
// Lecture : un petit analyseur de balises, strict, sans rien d'un navigateur.

interface Brut {
	nom: string;
	attributs: Record<string, string>;
	enfants: (Brut | string)[];
}

const OUVRANTE = /^<([A-Za-z][A-Za-z0-9]{0,15})((?:\s+[A-Za-z-]{1,16}=(?:"[^"<>]*"|\{[^{}<>]*\}))*)\s*(\/?)>/;
const ATTRIBUT = /\s+([A-Za-z-]{1,16})=(?:"([^"<>]*)"|\{([^{}<>]*)\})/g;
const ENTITES: Record<string, string> = { '&lt;': '<', '&gt;': '>', '&amp;': '&', '&quot;': '"' };
const clair = (s: string) => s.replace(/&(?:lt|gt|amp|quot);/g, (e) => ENTITES[e]);

/** L'arbre brut, ou `undefined` si le bloc est mal formé. */
function lire(source: string): Brut | undefined {
	let i = 0;
	let compte = 0;
	function element(profondeur: number): Brut | undefined {
		const m = OUVRANTE.exec(source.slice(i));
		if (!m || profondeur > LIMITES.profondeur || ++compte > LIMITES.noeuds) return undefined;
		i += m[0].length;
		const attributs: Record<string, string> = {};
		for (const a of m[2].matchAll(ATTRIBUT)) attributs[a[1]] = clair(a[2] ?? a[3] ?? '');
		const noeud: Brut = { nom: m[1], attributs, enfants: [] };
		if (m[3]) return noeud;
		const fermante = `</${m[1]}>`;
		for (;;) {
			const suivant = source.indexOf('<', i);
			if (suivant < 0) return undefined;
			if (suivant > i) {
				noeud.enfants.push(clair(source.slice(i, suivant)));
				i = suivant;
			}
			if (source.startsWith(fermante, i)) {
				i += fermante.length;
				return noeud;
			}
			if (source.startsWith('</', i)) return undefined;
			const enfant = element(profondeur + 1);
			if (!enfant) return undefined;
			noeud.enfants.push(enfant);
		}
	}
	const racine = element(1);
	return racine && source.slice(i).trim() === '' ? racine : undefined;
}

function texteDe(b: Brut | string): string {
	return typeof b === 'string' ? b : b.enfants.map(texteDe).join(' ');
}

const serre = (s: string) => s.replace(/\s+/g, ' ');

function valider(b: Brut, nom: NomBalise): Balise {
	const regle = BALISES[nom];
	const attributs: Record<string, string | number> = {};
	for (const [cleAttr, r] of Object.entries(regle.attributs) as [string, Regle][]) {
		const brut = b.attributs[cleAttr];
		if (brut === undefined) continue;
		const v = serre(brut).trim();
		if (r.genre === 'texte') attributs[cleAttr] = v.slice(0, LIMITES.attribut);
		else if (r.genre === 'mot' && r.mots.includes(v)) attributs[cleAttr] = v;
		else if (r.genre === 'cle' && /^[A-Za-z0-9_-]{1,24}$/.test(v)) attributs[cleAttr] = v;
		else if (r.genre === 'nombre' && /^-?[0-9]{1,6}(\.[0-9]{1,3})?$/.test(v)) {
			attributs[cleAttr] = Math.min(r.max, Math.max(r.min, Number(v)));
		}
	}
	const enfants: Noeud[] = [];
	const pousseTexte = (t: string) => {
		const s = serre(t);
		if (!s.trim()) return;
		const dernier = enfants[enfants.length - 1];
		if (dernier?.type === 'texte') dernier.texte += s;
		else enfants.push({ type: 'texte', texte: s });
	};
	for (const e of b.enfants) {
		if (regle.enfants === 'rien') break;
		if (typeof e === 'string') {
			// Du texte entre deux pièces d'une liste ou d'un schéma : ignoré.
			if (regle.enfants === 'blocs' || regle.enfants === 'ligne') pousseTexte(e);
			continue;
		}
		if (estObjet(e.nom)) {
			const id = serre(e.attributs.id ?? '').trim();
			const ok = e.nom === 'Thread' ? /^[0-9]{1,12}$/.test(id) : id.length > 0 && id.length <= 200;
			if (ok && typeof regle.enfants === 'string') {
				enfants.push({
					type: 'objet',
					objet: { tag: e.nom, id, label: serre(texteDe(e)).trim().slice(0, 120) }
				});
			} else pousseTexte(texteDe(e));
			continue;
		}
		const admis =
			estBalise(e.nom) &&
			(regle.enfants === 'blocs'
				? !HORS_BLOCS.includes(e.nom)
				: regle.enfants !== 'ligne' && (regle.enfants as readonly string[]).includes(e.nom));
		if (admis && estBalise(e.nom)) enfants.push(valider(e, e.nom));
		// Inconnue, ou pas à sa place : seulement son texte.
		else if (regle.enfants === 'blocs' || regle.enfants === 'ligne') pousseTexte(texteDe(e));
	}
	return { type: 'balise', nom, attributs, enfants };
}

/**
 * Le bloc lu et validé. `undefined` : mal formé ou trop gros, à rendre en
 * simple texte (`texteSeul`).
 */
export function lireVue(source: string): Balise | undefined {
	if (source.length > LIMITES.source) return undefined;
	const brut = lire(source.replace(/\u200B/g, '').trim());
	if (!brut || brut.nom !== 'View') return undefined;
	const vue = valider(brut, 'View');
	return vue.enfants.length ? vue : undefined;
}

/** Le texte d'un bloc sans aucune balise (repli). */
export function texteSeul(source: string): string {
	return clair(source.replace(/\u200B/g, '').replace(/<[^>]{0,400}>/g, ' '))
		.replace(/\s+/g, ' ')
		.trim();
}

// ---------------------------------------------------------------------------
// Schéma : des boîtes rangées par niveaux, de gauche à droite.

export interface Schema {
	boites: { id: string; titre: string; texte: Noeud[]; ton: string; colonne: number; rang: number }[];
	fleches: { de: string; vers: string; label: string }[];
	colonnes: number;
	rangs: number;
}

/** Place les boîtes d'un `<Diagram>` : le niveau d'une boîte suit ses flèches. */
export function placer(diagramme: Balise): Schema {
	const boites = diagramme.enfants
		.filter((n): n is Balise => n.type === 'balise' && n.nom === 'Box')
		.slice(0, LIMITES.boites)
		.map((b, i) => ({
			id: String(b.attributs.id ?? `_${i}`),
			titre: String(b.attributs.title ?? ''),
			texte: b.enfants,
			ton: String(b.attributs.tone ?? 'neutral'),
			colonne: 0,
			rang: 0
		}));
	const connues = new Map(boites.map((b) => [b.id, b]));
	const fleches = diagramme.enfants
		.filter((n): n is Balise => n.type === 'balise' && n.nom === 'Arrow')
		.map((f) => ({
			de: String(f.attributs.from ?? ''),
			vers: String(f.attributs.to ?? ''),
			label: String(f.attributs.label ?? '')
		}))
		.filter((f) => f.de !== f.vers && connues.has(f.de) && connues.has(f.vers))
		.slice(0, LIMITES.fleches);
	// Niveau = plus long chemin depuis une source ; borné, donc un cycle ne
	// fait pas tourner sans fin.
	for (let tour = 0; tour < boites.length; tour++) {
		let bouge = false;
		for (const f of fleches) {
			const de = connues.get(f.de)!;
			const vers = connues.get(f.vers)!;
			if (vers.colonne < de.colonne + 1 && de.colonne + 1 < boites.length) {
				vers.colonne = de.colonne + 1;
				bouge = true;
			}
		}
		if (!bouge) break;
	}
	// Sans flèche du tout : une simple rangée, dans l'ordre.
	if (!fleches.length) boites.forEach((b, i) => (b.colonne = i));
	// Pas de colonne vide, puis un rang par boîte dans sa colonne.
	const utilisees = [...new Set(boites.map((b) => b.colonne))].sort((a, b) => a - b);
	const parColonne = new Map<number, number>();
	for (const b of boites) {
		b.colonne = utilisees.indexOf(b.colonne);
		b.rang = parColonne.get(b.colonne) ?? 0;
		parColonne.set(b.colonne, b.rang + 1);
	}
	return {
		boites,
		fleches,
		colonnes: utilisees.length,
		rangs: Math.max(0, ...parColonne.values())
	};
}
