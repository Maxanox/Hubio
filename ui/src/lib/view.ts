// Les petites mises en page qu'un agent peut poser dans sa réponse : un bloc
// `<View>…</View>` fait d'une liste FERMÉE de balises, rendues par les
// composants de l'OS (`AgentView.svelte`). Ce n'est pas du HTML : rien ici
// n'est exécuté ni stylé par l'agent. Les garanties :
//
// - seules les balises et les attributs de `TAGS` existent ; une balise
//   inconnue ne rend que son texte, un attribut inconnu est ignoré ;
// - les valeurs d'attribut sont des mots d'une liste, des nombres bornés ou
//   du texte court : jamais d'URL, de style, de classe ni de gestionnaire ;
// - la taille est bornée (nœuds, profondeur, texte, boîtes d'un schéma) ; un
//   bloc qui dépasse, ou mal formé, est rendu en simple texte ;
// - le seul clic possible ouvre un objet de l'OS (pastilles de `objects.ts`).
//
//   <View>
//     <Row>
//       <Card title="Budget"><Stat value="640 €" label="dépensé" /><Meter value={64} /></Card>
//       <Card title="Étapes"><Steps><Step title="Vols" state="done" /><Step title="Hôtel" state="active" /></Steps></Card>
//     </Row>
//     <Chart title="Dépenses" unit="€"><Point name="Vols" value={240} /><Point name="Hôtel" value={400} /></Chart>
//     <Diagram><Box id="a" title="Demande" /><Box id="b" title="Thread" /><Arrow from="a" to="b" label="confie" /></Diagram>
//   </View>

import { NAMES, type ObjectName, type CitedObject } from './objects.js';

export const LIMITS = {
	/** Longueur du bloc, balises comprises. */
	source: 6000,
	nodes: 100,
	depth: 6,
	/** Texte d'un attribut. */
	attribute: 80,
	boxes: 12,
	arrows: 24,
	columns: 4
} as const;

type Rule =
	| { objectKind: 'text' }
	| { objectKind: 'word'; words: readonly string[] }
	| { objectKind: 'number'; min: number; max: number }
	/** What a chart draws: any amount, written plainly. */
	| { objectKind: 'amount' }
	| { objectKind: 'key' };

const text: Rule = { objectKind: 'text' };
const key: Rule = { objectKind: 'key' };
const tone: Rule = { objectKind: 'word', words: ['neutral', 'accent', 'ok', 'warn', 'danger'] };

/** La liste fermée : chaque balise, ses attributs, et les enfants qu'elle admet. */
export const TAGS = {
	View: { attributes: {}, children: 'blocks' },
	Row: { attributes: {}, children: 'blocks' },
	Column: { attributes: {}, children: 'blocks' },
	Grid: { attributes: { columns: { objectKind: 'number', min: 1, max: LIMITS.columns } }, children: 'blocks' },
	Card: { attributes: { title: text, tone: tone }, children: 'blocks' },
	Heading: { attributes: {}, children: 'row' },
	Text: { attributes: { tone: { objectKind: 'word', words: ['normal', 'muted'] } }, children: 'row' },
	Badge: { attributes: { tone: tone }, children: 'row' },
	Meter: { attributes: { value: { objectKind: 'number', min: 0, max: 100 }, label: text, tone: tone }, children: 'nothing' },
	Stat: { attributes: { value: text, label: text }, children: 'nothing' },
	Steps: { attributes: {}, children: ['Step'] },
	Step: {
		attributes: { title: text, state: { objectKind: 'word', words: ['done', 'active', 'todo'] } },
		children: 'row'
	},
	Diagram: { attributes: {}, children: ['Box', 'Arrow'] },
	Box: { attributes: { id: key, title: text, tone: tone }, children: 'row' },
	Arrow: { attributes: { from: key, to: key, label: text }, children: 'nothing' },
	Chart: {
		attributes: { title: text, kind: { objectKind: 'word', words: ['columns', 'bars', 'lines', 'share'] }, unit: text },
		children: ['Point']
	},
	Point: { attributes: { name: text, value: { objectKind: 'amount' }, series: text }, children: 'nothing' }
} as const satisfies Record<
	string,
	{ attributes: Record<string, Rule>; children: 'blocks' | 'row' | 'nothing' | readonly string[] }
>;

export type TagName = keyof typeof TAGS;
const isTag = (n: string): n is TagName => Object.hasOwn(TAGS, n);
const isObject = (n: string): n is ObjectName => (NAMES as readonly string[]).includes(n);
/** Ce qui se pose dans un conteneur (`blocks`) : tout sauf les pièces d'un autre. */
const NOT_BLOCKS: readonly string[] = ['View', 'Step', 'Box', 'Arrow', 'Point'];

export type ViewNode =
	| { type: 'text'; text: string }
	| { type: 'object'; object: CitedObject }
	| {
			type: 'tag';
			name: TagName;
			attributes: Record<string, string | number>;
			children: ViewNode[];
	  };

export type Tag = Extract<ViewNode, { type: 'tag' }>;

export type Piece =
	| { type: 'markdown'; text: string }
	| { type: 'view'; source: string; complete: boolean };

/**
 * La réponse découpée : le Markdown, et les blocs `<View>` (ou un graphique,
 * un schéma, des étapes posés sans lui ; en tête de ligne, hors d'un bloc de
 * code), pris en entier pour qu'ils ne passent ni par le Markdown ni par le
 * HTML. Un bloc encore ouvert (la réponse arrive) va jusqu'au bout du texte.
 */
export function splitViews(text: string): Piece[] {
	const out: Piece[] = [];
	const start = /^[ \t]{0,3}<(View|Chart|Diagram|Steps)(?=[\s>])/gm;
	let end = 0;
	for (let m = start.exec(text); m; m = start.exec(text)) {
		// Dans un bloc de code (nombre impair de clôtures avant) : du texte.
		const fences = text.slice(end, m.index).match(/^[ \t]{0,3}(```|~~~)/gm)?.length ?? 0;
		if (fences % 2) continue;
		const closing = `</${m[1]}>`;
		const closed = text.indexOf(closing, m.index);
		const stop = closed < 0 ? text.length : closed + closing.length;
		if (m.index > end) out.push({ type: 'markdown', text: text.slice(end, m.index) });
		const source = text.slice(m.index, stop);
		// A model often forgets the `<View>` around a single chart or diagram.
		out.push({ type: 'view', source: m[1] === 'View' ? source : `<View>${source}</View>`, complete: closed >= 0 });
		end = start.lastIndex = stop;
	}
	if (end < text.length) out.push({ type: 'markdown', text: text.slice(end) });
	return out.filter((p) => p.type === 'view' || p.text.trim() !== '');
}

// ---------------------------------------------------------------------------
// Lecture : un petit analyseur de balises, strict, sans rien d'un navigateur.

interface RawNode {
	name: string;
	attributes: Record<string, string>;
	children: (RawNode | string)[];
}

const OPENING_TAG = /^<([A-Za-z][A-Za-z0-9]{0,15})((?:\s+[A-Za-z-]{1,16}=(?:"[^"<>]*"|\{[^{}<>]*\}))*)\s*(\/?)>/;
const ATTRIBUTE = /\s+([A-Za-z-]{1,16})=(?:"([^"<>]*)"|\{([^{}<>]*)\})/g;
const ENTITIES: Record<string, string> = { '&lt;': '<', '&gt;': '>', '&amp;': '&', '&quot;': '"' };
const decodeEntities = (s: string) => s.replace(/&(?:lt|gt|amp|quot);/g, (e) => ENTITIES[e]);

/** L'arbre brut, ou `undefined` si le bloc est mal formé. */
function read(source: string): RawNode | undefined {
	let i = 0;
	let count = 0;
	function element(depth: number): RawNode | undefined {
		const m = OPENING_TAG.exec(source.slice(i));
		if (!m || depth > LIMITS.depth || ++count > LIMITS.nodes) return undefined;
		i += m[0].length;
		const attributes: Record<string, string> = {};
		for (const a of m[2].matchAll(ATTRIBUTE)) attributes[a[1]] = decodeEntities(a[2] ?? a[3] ?? '');
		const viewNode: RawNode = { name: m[1], attributes, children: [] };
		if (m[3]) return viewNode;
		const closingTag = `</${m[1]}>`;
		for (;;) {
			const next = source.indexOf('<', i);
			if (next < 0) return undefined;
			if (next > i) {
				viewNode.children.push(decodeEntities(source.slice(i, next)));
				i = next;
			}
			if (source.startsWith(closingTag, i)) {
				i += closingTag.length;
				return viewNode;
			}
			if (source.startsWith('</', i)) return undefined;
			const child = element(depth + 1);
			if (!child) return undefined;
			viewNode.children.push(child);
		}
	}
	const root = element(1);
	return root && source.slice(i).trim() === '' ? root : undefined;
}

function textOf(b: RawNode | string): string {
	return typeof b === 'string' ? b : b.children.map(textOf).join(' ');
}

const squeeze = (s: string) => s.replace(/\s+/g, ' ');

function validate(b: RawNode, name: TagName): Tag {
	const rule = TAGS[name];
	const attributes: Record<string, string | number> = {};
	for (const [attrName, r] of Object.entries(rule.attributes) as [string, Rule][]) {
		const raw = b.attributes[attrName];
		if (raw === undefined) continue;
		const v = squeeze(raw).trim();
		if (r.objectKind === 'text') attributes[attrName] = v.slice(0, LIMITS.attribute);
		else if (r.objectKind === 'word' && r.words.includes(v)) attributes[attrName] = v;
		else if (r.objectKind === 'key' && /^[A-Za-z0-9_-]{1,24}$/.test(v)) attributes[attrName] = v;
		else if (r.objectKind === 'number' && /^-?[0-9]{1,6}(\.[0-9]{1,3})?$/.test(v)) {
			attributes[attrName] = Math.min(r.max, Math.max(r.min, Number(v)));
		} else if (r.objectKind === 'amount' && /^-?[0-9]{1,15}(\.[0-9]{1,6})?$/.test(v)) attributes[attrName] = Number(v);
	}
	const children: ViewNode[] = [];
	const pushText = (t: string) => {
		const s = squeeze(t);
		if (!s.trim()) return;
		const last = children[children.length - 1];
		if (last?.type === 'text') last.text += s;
		else children.push({ type: 'text', text: s });
	};
	for (const e of b.children) {
		if (rule.children === 'nothing') break;
		if (typeof e === 'string') {
			// Du texte entre deux pièces d'une liste ou d'un schéma : ignoré.
			if (rule.children === 'blocks' || rule.children === 'row') pushText(e);
			continue;
		}
		if (isObject(e.name)) {
			const id = squeeze(e.attributes.id ?? '').trim();
			const ok = e.name === 'Thread' ? /^[0-9]{1,12}$/.test(id) : id.length > 0 && id.length <= 200;
			if (ok && typeof rule.children === 'string') {
				children.push({
					type: 'object',
					object: { tag: e.name, id, label: squeeze(textOf(e)).trim().slice(0, 120) }
				});
			} else pushText(textOf(e));
			continue;
		}
		const allowed =
			isTag(e.name) &&
			(rule.children === 'blocks'
				? !NOT_BLOCKS.includes(e.name)
				: rule.children !== 'row' && (rule.children as readonly string[]).includes(e.name));
		if (allowed && isTag(e.name)) children.push(validate(e, e.name));
		// Inconnue, ou pas à sa place : seulement son texte.
		else if (rule.children === 'blocks' || rule.children === 'row') pushText(textOf(e));
	}
	return { type: 'tag', name, attributes, children };
}

/**
 * Le bloc lu et validé. `undefined` : mal formé ou trop gros, à rendre en
 * simple texte (`plainText`).
 */
export function parseView(source: string): Tag | undefined {
	if (source.length > LIMITS.source) return undefined;
	const raw = read(source.replace(/\u200B/g, '').trim());
	if (!raw || raw.name !== 'View') return undefined;
	const view = validate(raw, 'View');
	return view.children.length ? view : undefined;
}

/** Le texte d'un bloc sans aucune balise (repli). */
export function plainText(source: string): string {
	return decodeEntities(source.replace(/\u200B/g, '').replace(/<[^>]{0,400}>/g, ' '))
		.replace(/\s+/g, ' ')
		.trim();
}

// ---------------------------------------------------------------------------
// Schéma : des boîtes rangées par niveaux, de gauche à droite.

export interface Schema {
	boxes: { id: string; title: string; text: ViewNode[]; tone: string; column: number; rank: number }[];
	arrows: { from: string; to: string; label: string }[];
	columns: number;
	ranks: number;
}

/** Place les boîtes d'un `<Diagram>` : le niveau d'une boîte suit ses flèches. */
export function reposition(diagram: Tag): Schema {
	const boxes = diagram.children
		.filter((n): n is Tag => n.type === 'tag' && n.name === 'Box')
		.slice(0, LIMITS.boxes)
		.map((b, i) => ({
			id: String(b.attributes.id ?? `_${i}`),
			title: String(b.attributes.title ?? ''),
			text: b.children,
			tone: String(b.attributes.tone ?? 'neutral'),
			column: 0,
			rank: 0
		}));
	const known = new Map(boxes.map((b) => [b.id, b]));
	const arrows = diagram.children
		.filter((n): n is Tag => n.type === 'tag' && n.name === 'Arrow')
		.map((f) => ({
			from: String(f.attributes.from ?? ''),
			to: String(f.attributes.to ?? ''),
			label: String(f.attributes.label ?? '')
		}))
		.filter((f) => f.from !== f.to && known.has(f.from) && known.has(f.to))
		.slice(0, LIMITS.arrows);
	// Niveau = plus long chemin depuis une source ; borné, donc un cycle ne
	// fait pas tourner sans fin.
	for (let turn = 0; turn < boxes.length; turn++) {
		let moves = false;
		for (const f of arrows) {
			const from = known.get(f.from)!;
			const to = known.get(f.to)!;
			if (to.column < from.column + 1 && from.column + 1 < boxes.length) {
				to.column = from.column + 1;
				moves = true;
			}
		}
		if (!moves) break;
	}
	// Sans flèche du tout : une simple rangée, dans l'ordre.
	if (!arrows.length) boxes.forEach((b, i) => (b.column = i));
	// Pas de colonne vide, puis un rang par boîte dans sa colonne.
	const used = [...new Set(boxes.map((b) => b.column))].sort((a, b) => a - b);
	const byColumn = new Map<number, number>();
	for (const b of boxes) {
		b.column = used.indexOf(b.column);
		b.rank = byColumn.get(b.column) ?? 0;
		byColumn.set(b.column, b.rank + 1);
	}
	return {
		boxes,
		arrows,
		columns: used.length,
		ranks: Math.max(0, ...byColumn.values())
	};
}
