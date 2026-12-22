// Ce que l'utilisateur regarde dans l'app devant quand il ouvre Hubio
// par-dessus (Super+K) : le document ouvert et le texte sélectionné, tels
// que l'app les a donnés au cœur (`hubio.context.set`, voir
// crates/hubio-core/src/app_context.rs). Le modal le montre en pastille et
// le joint à la demande, en tête, dans une balise `<Viewing>` que Hubio lit
// comme une donnée et que `RequestText.svelte` affiche en citation.

import { core } from './core.js';

export interface AppContext {
	app: string;
	/** Le nom de l'app (« Docs »). */
	name: string;
	context: {
		title?: string;
		path?: string;
		selection?: string;
		truncated?: boolean;
		updated_ms: number;
	} | null;
}

/** Le contexte de l'app, ou null si elle n'a rien dit (ou hors du cœur). */
export async function readContext(app: string): Promise<AppContext | null> {
	try {
		const c = await core.appContext(app);
		return c.context ? c : null;
	} catch {
		return null;
	}
}

const attr = (v: string) => v.replace(/["<>\n\r]/g, ' ').trim();

/** La balise jointe à la demande. */
export function contextTag(c: AppContext): string {
	const ctx = c.context;
	if (!ctx) return '';
	const attrs = [`app="${attr(c.name)}"`, `id="${attr(c.app)}"`];
	if (ctx.path) attrs.push(`path="${attr(ctx.path)}"`);
	if (ctx.title) attrs.push(`title="${attr(ctx.title)}"`);
	if (ctx.truncated) attrs.push('truncated="true"');
	// Le texte ne peut ni fermer la balise ni citer un objet (une balise
	// <File>, <Thread>… venue de l'app n'est pas une référence choisie).
	const body = (ctx.selection ?? '').replace(/<(?=\s*\/?\s*(Viewing|Hub|App|Thread|Agent|File|Item)\b)/gi, '‹');
	return body ? `<Viewing ${attrs.join(' ')}>\n${body}\n</Viewing>\n\n` : `<Viewing ${attrs.join(' ')}></Viewing>\n\n`;
}

export interface Viewing {
	app: string;
	path?: string;
	title?: string;
	selection: string;
}

const VIEWING = /^<Viewing((?:\s+[a-z]+="[^"]*")*)>\n?([\s\S]*?)\n?<\/Viewing>\s*/;

/** La balise en tête d'une demande, lue pour l'affichage. */
export function parseViewing(text: string): { seen: Viewing | null; rest: string } {
	const m = VIEWING.exec(text);
	if (!m) return { seen: null, rest: text };
	const a: Record<string, string> = {};
	for (const x of m[1].matchAll(/([a-z]+)="([^"]*)"/g)) a[x[1]] = x[2];
	return {
		// A Web page (lot W4) is named by its site.
		seen: { app: a.app ?? 'App', path: a.path, title: a.title ?? a.site, selection: m[2] },
		rest: text.slice(m[0].length)
	};
}

/** Un extrait sur une ligne, pour une pastille. */
export function excerpt(t: string, max = 48): string {
	const l = t.replace(/\s+/g, ' ').trim();
	return l.length > max ? l.slice(0, max - 1).trimEnd() + '…' : l;
}
