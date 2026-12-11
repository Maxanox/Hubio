// Les objets de l'OS qu'on peut citer dans un message : dans la réponse
// d'un agent, et dans une demande de l'utilisateur (mention @, voir
// `mentions.ts`). Une liste fermée de balises, rendues en pastilles
// (`Objet.svelte`) ; toute autre balise reste du texte.
//
//   <Hub id="voyage">Voyage à Lisbonne</Hub>     <App id="org.hubio.notes">Notes</App>
//   <Thread id={12}>Rangement</Thread>           <Agent id="org.hubio.file-sorter">Rangement</Agent>
//   <File id="~/Documents/budget.txt">budget.txt</File>

export const NOMS = ['Hub', 'App', 'Thread', 'Agent', 'File'] as const;
export type NomObjet = (typeof NOMS)[number];

export interface ObjetCite {
	tag: NomObjet;
	id: string;
	label: string;
}

const CORPS =
	'<(Hub|App|Thread|Agent|File)\\s+id=(?:"([^"<>]{1,200})"|\\{([0-9]{1,12})\\})\\s*(?:\\/>|>([^<]{0,120})<\\/\\1>)';
/** Une balise au début du texte (pour l'extension de svelte-streamdown). */
export const OBJET_AU_DEBUT = new RegExp('^' + CORPS);
/** Où une balise peut commencer. */
export const DEBUT_OBJET = /<(Hub|App|Thread|Agent|File)\s/;

function lire(m: RegExpExecArray): ObjetCite {
	return { tag: m[1] as NomObjet, id: m[2] ?? m[3], label: (m[4] ?? '').trim() };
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
	return decouper(texte)
		.map((p) => (typeof p === 'string' ? p : p.label || p.id))
		.join('');
}

/** La balise d'un objet. */
export function balise(o: ObjetCite): string {
	const id = o.tag === 'Thread' ? `{${o.id}}` : `"${o.id.replace(/["<>]/g, '')}"`;
	return `<${o.tag} id=${id}>${o.label.replace(/[<>]/g, '')}</${o.tag}>`;
}
