// Les objets de l'OS qu'on peut citer dans un message : dans la réponse
// d'un agent, et dans une demande de l'utilisateur (mention @ ou #, voir
// `mentions.ts`). Une liste fermée de balises, rendues en pastilles
// (`ObjectChip.svelte`) ; toute autre balise reste du texte.
//
//   <Hub id="voyage">Voyage à Lisbonne</Hub>     <App id="org.hubio.docs">Docs</App>
//   <Thread id={12}>Rangement</Thread>           <Agent id="org.hubio.file-sorter">Rangement</Agent>
//   <File id="~/Documents/budget.txt">budget.txt</File>
//   <Item id="x3f2a91c04b7d"/> : n'importe quelle chose du catalogue de l'OS, par
//   l'identifiant opaque que `os_search` rend à un agent. C'est l'interface qui
//   retrouve son nom (un agent ne reçoit pas le nom de ce qui n'est pas fiable).

import { withoutQuotes } from './quotes.js';

export const NAMES = ['Hub', 'App', 'Thread', 'Agent', 'File', 'Item'] as const;
export type ObjectName = (typeof NAMES)[number];

export interface CitedObject {
	tag: ObjectName;
	id: string;
	label: string;
}

// Une balise d'objet, tolérante : les modèles écrivent parfois des
// guillemets simples, un attribut de plus (`name`, `label`, `title`),
// l'attribut ailleurs qu'en premier, une balise vide ou fermée sur
// elle-même. Elle doit pourtant devenir une pastille, ou au moins garder
// son nom : sinon le Markdown la prend pour du HTML et l'efface, et la
// phrase perd le nom du hub ou de l'app (« I created the hub . »).
const ATTR = `\\s+[A-Za-z][\\w-]{0,30}\\s*=\\s*(?:"[^"<>]{0,200}"|'[^'<>]{0,200}'|\\{[^{}<>]{0,200}\\})`;
const BODY = `<(Hub|App|Thread|Agent|File|Item)((?:${ATTR}){0,6})\\s*(?:\\/>|>([^<]{0,120})<\\/\\1\\s*>)`;
/** Une balise au début du texte (pour l'extension de svelte-streamdown). */
export const LEADING_OBJECT = new RegExp('^' + BODY);
/** Où une balise peut commencer. */
export const OBJECT_START = /<(Hub|App|Thread|Agent|File|Item)[\s/>]/;

/** Les attributs d'une balise : nom → valeur (sans guillemets ni accolades). */
export function attributes(source: string): Record<string, string> {
	const out: Record<string, string> = {};
	const re = /([A-Za-z][\w-]{0,30})\s*=\s*(?:"([^"<>]*)"|'([^'<>]*)'|\{([^{}<>]*)\})/g;
	for (let m = re.exec(source); m; m = re.exec(source)) {
		let v = m[2] ?? m[3] ?? m[4] ?? '';
		// `id={"voyage"}` : les accolades d'une expression qui tient une chaîne.
		if (m[4] !== undefined) v = v.trim().replace(/^(["'])(.*)\1$/, '$2');
		if (!Object.hasOwn(out, m[1])) out[m[1]] = v.trim();
	}
	return out;
}

/** Le nom à montrer quand la balise n'en a pas entre ses deux moitiés. */
function nameFromAttributes(a: Record<string, string>): string {
	return a.label ?? a.name ?? a.title ?? '';
}

function read(m: RegExpExecArray): CitedObject {
	const a = attributes(m[2] ?? '');
	const label = (m[3] ?? '').trim() || nameFromAttributes(a);
	return { tag: m[1] as ObjectName, id: a.id ?? '', label };
}

export function leadingObject(src: string): (CitedObject & { raw: string }) | undefined {
	const m = LEADING_OBJECT.exec(src);
	return m ? { ...read(m), raw: m[0] } : undefined;
}

/** Le texte découpé en morceaux : du texte, et les objets cités. */
export function splitObjects(text: string): (string | CitedObject)[] {
	const out: (string | CitedObject)[] = [];
	const re = new RegExp(BODY, 'g');
	let end = 0;
	for (let m = re.exec(text); m; m = re.exec(text)) {
		if (m.index > end) out.push(text.slice(end, m.index));
		out.push(read(m));
		end = m.index + m[0].length;
	}
	if (end < text.length) out.push(text.slice(end));
	return out;
}

/** Le texte sans balises, chaque objet remplacé par son nom (titres, infobulles). */
export function stripTags(text: string): string {
	// Le contexte joint depuis une app (#lib/contexte-app) : pas un titre.
	text = text.replace(/^<Viewing\b[^>]*>[\s\S]*?<\/Viewing>\s*/, '');
	// Nor are the passages a message quotes.
	return splitObjects(withoutQuotes(text))
		.map((p) => (typeof p === 'string' ? p : p.label || p.id))
		.join('');
}

/** La balise d'un objet. */
export function tag(o: CitedObject): string {
	const id = o.tag === 'Thread' ? `{${o.id}}` : `"${o.id.replace(/["<>]/g, '')}"`;
	return `<${o.tag} id=${id}>${o.label.replace(/[<>]/g, '')}</${o.tag}>`;
}
