// Les objets de l'OS qu'on peut citer dans un message : dans la réponse
// d'un agent, et dans une demande de l'utilisateur (mention @ ou #, voir
// `mentions.ts`). Une liste fermée de balises, rendues en pastilles
// (`Objet.svelte`) ; toute autre balise reste du texte.
//
//   <Hub id="voyage">Voyage à Lisbonne</Hub>     <App id="org.hubio.notes">Notes</App>
//   <Thread id={12}>Rangement</Thread>           <Agent id="org.hubio.file-sorter">Rangement</Agent>
//   <File id="~/Documents/budget.txt">budget.txt</File>
//   <Item id="x3f2a91c04b7d"/> : n'importe quelle chose du catalogue de l'OS, par
//   l'identifiant opaque que `os_search` rend à un agent. C'est l'interface qui
//   retrouve son nom (un agent ne reçoit pas le nom de ce qui n'est pas fiable).

export const NOMS = ['Hub', 'App', 'Thread', 'Agent', 'File', 'Item'] as const;
export type NomObjet = (typeof NOMS)[number];

export interface ObjetCite {
	tag: NomObjet;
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
const CORPS = `<(Hub|App|Thread|Agent|File|Item)((?:${ATTR}){0,6})\\s*(?:\\/>|>([^<]{0,120})<\\/\\1\\s*>)`;
/** Une balise au début du texte (pour l'extension de svelte-streamdown). */
export const OBJET_AU_DEBUT = new RegExp('^' + CORPS);
/** Où une balise peut commencer. */
export const DEBUT_OBJET = /<(Hub|App|Thread|Agent|File|Item)[\s/>]/;

/** Les attributs d'une balise : nom → valeur (sans guillemets ni accolades). */
export function attributs(source: string): Record<string, string> {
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
function nomDAttribut(a: Record<string, string>): string {
	return a.label ?? a.name ?? a.title ?? '';
}

function lire(m: RegExpExecArray): ObjetCite {
	const a = attributs(m[2] ?? '');
	const label = (m[3] ?? '').trim() || nomDAttribut(a);
	return { tag: m[1] as NomObjet, id: a.id ?? '', label };
}

export function objetAuDebut(src: string): (ObjetCite & { raw: string }) | undefined {
	const m = OBJET_AU_DEBUT.exec(src);
	return m ? { ...lire(m), raw: m[0] } : undefined;
}

/** Le texte découpé en morceaux : du texte, et les objets cités. */
export function decouper(texte: string): (string | ObjetCite)[] {
	const out: (string | ObjetCite)[] = [];
	const re = new RegExp(CORPS, 'g');
	let fin = 0;
	for (let m = re.exec(texte); m; m = re.exec(texte)) {
		if (m.index > fin) out.push(texte.slice(fin, m.index));
		out.push(lire(m));
		fin = m.index + m[0].length;
	}
	if (fin < texte.length) out.push(texte.slice(fin));
	return out;
}

/** Le texte sans balises, chaque objet remplacé par son nom (titres, infobulles). */
export function sansBalises(texte: string): string {
	// Le contexte joint depuis une app (#lib/contexte-app) : pas un titre.
	texte = texte.replace(/^<Viewing\b[^>]*>[\s\S]*?<\/Viewing>\s*/, '');
	return decouper(texte)
		.map((p) => (typeof p === 'string' ? p : p.label || p.id))
		.join('');
}

/** La balise d'un objet. */
export function balise(o: ObjetCite): string {
	const id = o.tag === 'Thread' ? `{${o.id}}` : `"${o.id.replace(/["<>]/g, '')}"`;
	return `<${o.tag} id=${id}>${o.label.replace(/[<>]/g, '')}</${o.tag}>`;
}
