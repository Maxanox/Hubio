// What the user is looking at on a Web page of a hub's Web tab when they
// open Hubio over it (lot W4, docs/web.md). The shell reads the page's text
// and selection, the core keeps them in memory, and the request only
// carries a reference to the page: Hubio reads it with os_open, as
// untrusted text from the site (Settings › Safety decides).

import { core } from './core.js';
import { shell, type WindowInfo } from './shell.js';

export interface PageContext {
	/** The page's id in the core's list (`p3`). */
	page: string;
	/** Its registrable domain, from the engine. */
	site: string;
	/** For the chip only: the page's title (never sent to Hubio). */
	label: string;
	selection: string;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Reads the page in front, or null (not a page, unreadable, core away). */
export async function readPageContext(win: WindowInfo): Promise<PageContext | null> {
	const web = win.web;
	if (!web?.page || !web.url) return null;
	try {
		await shell.pageRead(win.id);
		for (let i = 0; i < 25; i++) {
			await sleep(60);
			const t = await shell.pageText(win.id);
			if (t.pending) continue;
			if (!t.ok) return null;
			const saved = await core.webPageTextSet({
				id: web.page,
				url: web.url,
				text: t.text ?? '',
				selection: t.selection ?? '',
				truncated: !!t.truncated
			});
			return {
				page: web.page,
				site: web.site ?? web.host ?? '',
				label: saved.name || web.title || web.site || web.url,
				selection: t.selection ?? ''
			};
		}
	} catch {
		// Outside the shell, or the page went away.
	}
	return null;
}

const attr = (v: string) => v.replace(/["<>\n\r]/g, ' ').trim();

/** The tag sent with the request: a reference, no text from the site. */
export function pageTag(c: PageContext): string {
	return `<Viewing app="Web" page="page:${attr(c.page)}" site="${attr(c.site)}"></Viewing>\n\n`;
}
