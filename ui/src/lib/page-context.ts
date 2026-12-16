// What the user is looking at on a Web page of a hub's Web tab when they
// open Hubio over it (lot W4, docs/web.md). The shell reads the page's text
// and selection; only when the user sends a request with the page's chip
// does the core keep them (in memory), and the request only carries a
// reference to the page: Hubio reads it with os_open, as untrusted text
// from the site (Settings › Safety decides).

import { core } from './core.js';
import { shell, type WindowInfo } from './shell.js';

export interface PageContext {
	/** The page's id in the core's list (`p3`). */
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
	try {
		await shell.pageRead(win.id);
		for (let i = 0; i < 25; i++) {
			await sleep(60);
			const t = await shell.pageText(win.id);
			if (t.pending) continue;
			if (!t.ok) return null;
			return {
				page: web.page,
				site: web.site ?? web.host ?? '',
				label: name || web.title || web.site || web.url,
				url: t.url || web.url,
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
