// An app beside what one does (docs/cote-a-cote.md): it stays at the right
// of the screen while one goes from place to place at its left. The home
// page makes room for it and draws its title bar (Beside.svelte); the shell
// draws the app in the place it is given.

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { page } from '$app/state';
import { breadcrumb } from './breadcrumb.svelte.js';
import { windows } from './floating.svelte.js';
import { params } from './navigation.js';
import { session } from './session.svelte.js';
import { core, type WebPageRecord } from './core.js';
import { shell, WEB_PAGE_APP, type Rect, type VisitInfo, type WindowInfo } from './shell.js';

/** A visit becomes a page of a hub's Web tab (none: Home's). Its site's
 *  sign-in stays: the core keeps the page, and its site, before the visit
 *  closes, so closing forgets nothing of it. */
export async function visitAsTab(v: VisitInfo, hub: string): Promise<WebPageRecord> {
	// Already a tab of that hub: that one, not a second.
	const there = (await core.webPages(hub)).open.find((r) => r.hub === hub && r.url === v.url);
	const kept = await core.webPageSave({
		id: there?.id,
		hub: there ? undefined : hub,
		url: v.url,
		title: v.title ?? undefined,
		sites: v.site ? [v.site] : []
	});
	await windows.closeVisit();
	return kept;
}

const KEPT = 'hubio.beside';
/** The least width of each side, in pixels. */
export const LEAST = 320;
/** The height of its title bar. */
export const TITLE = 34;
/** The edge one drags, between the two: the apps leave it to the home page. */
export const EDGE = 6;
/** The bar of the system, above both sides (`--hb-topbar`). */
const TOP = 40;

class Beside {
	/** The part of the width it takes, from 0 to 1. */
	share = $state(0.5);
	#width = $state(typeof window === 'undefined' ? 1440 : window.innerWidth);
	#height = $state(typeof window === 'undefined' ? 900 : window.innerHeight);

	/** The app beside, if there is one. */
	view = $derived(windows.list.find((w) => w.beside));
	width = $derived(Math.round(Math.max(LEAST, Math.min(this.#width - LEAST, this.#width * this.share))));
	/** Where the app itself goes: under its title bar, after the edge. */
	place: Rect = $derived({
		x: this.#width - this.width + EDGE,
		y: TOP + TITLE,
		width: this.width - EDGE,
		height: this.#height - TOP - TITLE
	});

	constructor() {
		try {
			const kept = Number(localStorage.getItem(KEPT));
			if (kept > 0.1 && kept < 0.9) this.share = kept;
		} catch {
			// Nothing kept: half and half.
		}
	}

	watch(): () => void {
		const measure = () => {
			this.#width = window.innerWidth;
			this.#height = window.innerHeight;
		};
		measure();
		window.addEventListener('resize', measure);
		const w = window as unknown as { __hubioBeside?: () => void; __hubioOpenLink?: (link: { view: number; url: string }) => void };
		w.__hubioBeside = () => void this.toggle();
		w.__hubioOpenLink = (link) => {
			for (const takes of this.linkTakers) if (takes(link)) return;
			void this.#openLink(link);
		};
		return () => {
			window.removeEventListener('resize', measure);
			delete w.__hubioBeside;
			delete w.__hubioOpenLink;
		};
	}

	/** Those who open the links of their own pages themselves (the Web tab
	 *  of a hub): true when the link was one of theirs. */
	linkTakers = new Set<(link: { view: number; url: string }) => boolean>();

	/** The app in front, that could go beside. */
	front = $derived(windows.list.find((w) => w.focused && !w.home && !w.guest));

	/** The shortcut: the app in front goes beside (in the place of the one
	 *  that is there, which comes in front); with nothing in front, the one
	 *  beside takes the whole screen. */
	async toggle() {
		if (session.modal || session.settingsModal) return;
		if (windows.visit) return this.keepVisit();
		await windows.refresh();
		const { front, view } = this;
		if (front) {
			await this.put(front.id);
			if (view) await this.show(view);
			else await this.#leave(front);
		} else if (view) await this.show(view);
	}

	/** The page being visited stays, beside: a tab of the hub one is in, or
	 *  of Home. */
	async keepVisit() {
		const v = windows.visit;
		if (!v?.url || this.#keeping) return;
		this.#keeping = true;
		try {
			const hub = page.route.id === '/hub' ? (params().get('id') ?? '') : '';
			const rec = await visitAsTab(v, hub);
			const open = windows.list.find((w) => w.web?.page === rec.id);
			await this.put(open?.id ?? (await shell.pageOpen(rec.url, hub, rec.id)));
		} catch (e) {
			session.error = (e as Error).message;
		} finally {
			this.#keeping = false;
		}
	}
	#keeping = false;

	async put(id: number) {
		await shell.beside(id, this.place).catch(() => {});
		await windows.refresh();
	}

	/** Gives it the whole screen again, at its own place. */
	async show(w: WindowInfo) {
		const q = encodeURIComponent;
		const web = w.app_id === WEB_PAGE_APP;
		if (web) await shell.focus(w.id).catch(() => {});
		if (web && !w.hub) {
			await goto(resolve('/web'));
		} else if (w.hub) {
			const tab = web
				? w.web?.page
					? `&page=${q(w.web.page)}`
					: '&tab=web'
				: `&member=${q(w.open ?? w.app_id)}`;
			// A page of its own each time: the same address changes nothing.
			await goto(`${resolve('/hub')}?id=${q(w.hub)}${tab}&back=${Date.now()}`);
		} else await goto(`${resolve('/app')}?id=${q(w.app_id)}&back=${Date.now()}`);
		await windows.refresh();
	}

	/** A link of the page beside that wants a page of its own: it opens in
	 *  front, in the same hub. */
	async #openLink({ view, url }: { view: number; url: string }) {
		const from = windows.list.find((w) => w.id === view);
		if (!from?.beside || from.app_id !== WEB_PAGE_APP) return;
		const hub = from.hub ?? '';
		const page = await core.webPageSave({ hub, url }).catch(() => null);
		if (!page) return;
		const asked = `page=${encodeURIComponent(page.id)}`;
		await goto(hub ? `${resolve('/hub')}?id=${encodeURIComponent(hub)}&${asked}` : `${resolve('/web')}?${asked}`);
	}

	async close(w: WindowInfo) {
		await windows.close(w.id);
	}

	/** The app has gone beside: its page shows something else. */
	async #leave(w: WindowInfo) {
		if (page.route.id === '/app') {
			if (history.length > 1) history.back();
			else await goto(resolve('/'));
		} else if (w.app_id !== WEB_PAGE_APP && breadcrumb.hub) breadcrumb.hub.choose('overview');
	}

	/** While its edge is dragged. */
	resize(x: number) {
		const width = Math.max(LEAST, Math.min(this.#width - LEAST, this.#width - x));
		this.share = width / this.#width;
	}
	keep() {
		try {
			localStorage.setItem(KEPT, String(this.share));
		} catch {
			// Kept until the shell closes.
		}
	}

	#sending = false;
	#wanted = '';
	#sent = '';
	/** Tells the shell where it is, one at a time while it moves. */
	async follow(id: number, place: Rect) {
		this.#wanted = JSON.stringify([id, place]);
		if (this.#sending) return;
		this.#sending = true;
		while (this.#wanted !== this.#sent) {
			const now = this.#wanted;
			const [to, at] = JSON.parse(now) as [number, Rect];
			if (!windows.list.some((w) => w.id === to && w.beside)) break;
			await shell.beside(to, at).catch(() => {});
			this.#sent = now;
		}
		this.#sending = false;
	}
}

export const beside = new Beside();
