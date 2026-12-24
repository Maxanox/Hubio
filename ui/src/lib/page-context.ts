// What the user is looking at on a Web page (of a hub's Web tab, or one they
// are visiting) when they
// open Hubio over it (lot W4, docs/web.md). The shell reads the page's text
// and selection; only when the user sends a request with the page's chip
// does the core keep them (in memory), and the request only carries a
// reference to the page: Hubio reads it with os_open, as untrusted text
// from the site (Settings › Safety decides).

import { core } from './core.js';
import { shell, type VisitInfo, type WindowInfo } from './shell.js';

export interface PageContext {
	/** The page's id in the core's list (`p3`), or `visit`. */
	page: string;
	/** Its registrable domain, from the engine. */
	site: string;
	/** For the chip only: the page's title (never sent to Hubio). */
	label: string;
	/** The address the page gave when read. */
	url: string;
	selection: string;
	text: string;
	truncated: boolean;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Reads the page in front, or null (not a page, unreadable). Nothing is
 *  kept anywhere until `sharePage`. */
export async function readPageContext(win: WindowInfo, name?: string): Promise<PageContext | null> {
	const web = win.web;
	if (!web?.page || !web.url) return null;
	return read(win.id, web.page, web.site ?? web.host ?? '', name || web.title || web.site || web.url, web.url);
}

/** The same for the page being visited, over everything else. */
export function readVisitContext(v: VisitInfo): Promise<PageContext | null> {
	return read(v.id, 'visit', v.site ?? v.host ?? '', v.title || v.site || v.url, v.url);
}

async function read(view: number, page: string, site: string, label: string, url: string): Promise<PageContext | null> {
	try {
		await shell.pageRead(view);
		for (let i = 0; i < 25; i++) {
			await sleep(60);
			const t = await shell.pageText(view);
			if (t.pending) continue;
			if (!t.ok) return null;
			return {
				page,
				site,
				label,
				url: t.url || url,
				selection: t.selection ?? '',
				text: t.text ?? '',
				truncated: !!t.truncated
			};
		}
	} catch {
		// Outside the shell, or the page went away.
	}
	return null;
}

const attr = (v: string) => v.replace(/["<>\n\r]/g, ' ').trim();

/** Gives the page to the core, then the tag sent with the request: a
 *  reference, no text from the site. Empty if the core refused (the page
 *  went elsewhere, or closed). */
export async function sharePage(c: PageContext): Promise<string> {
	try {
		await core.webPageTextSet({ id: c.page, url: c.url, text: c.text, selection: c.selection, truncated: c.truncated });
	} catch {
		return '';
	}
	return `<Viewing app="Web" page="page:${attr(c.page)}" site="${attr(c.site)}"></Viewing>\n\n`;
}
