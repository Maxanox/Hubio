// What opens over the rest (a menu of the bar, Pulse unfolded, Hubio,
// Settings) is drawn by the home page, and the app in front is drawn over
// the home page. So the shell shows that part of the home page over the app
// (`shell.popup`), which stays on screen behind, and gives the home page
// every click and key until it closes.
//
// The shell shows one thing at a time: the last one opened. What was open
// before and closes later leaves it alone. What a page asks (PageAsks.svelte)
// comes over all of these, and gives them their place back.

import { windows } from './floating.svelte.js';
import { shell, type Rect, type WindowInfo } from './shell.js';

/** Something of the shell covers the home page: behind a menu, only half of
 *  the screen would darken. */
export const covered = () => windows.list.some((w) => w.focused && !w.home);

const inFront = (list: WindowInfo[]) => list.find((w) => w.focused && !w.home)?.id ?? null;

/** How much what is behind darkens: as much as the theme's own scrim. */
function scrim(): number {
	const colour = getComputedStyle(document.documentElement).getPropertyValue('--hb-scrim');
	return parseFloat(/[/,]\s*([\d.]+)\s*\)\s*$/.exec(colour)?.[1] ?? '') || 0.5;
}
/** How long it takes to darken (ms), as the scrim of the home page. */
const DARKENS = 160;

export class OverApp {
	/** The one the shell shows, or showed last. */
	static #shown: OverApp | null = null;

	/** Something a page asks is over everything. */
	static #asking = false;
	/** Closes what a page asks: something else opens. Set by PageAsks. */
	static closeAsks: (() => void) | null = null;

	/** Closes the frozen screen (Capture.svelte): something else opens. */
	static closeCapture: (() => void) | null = null;
	/** The frozen screen is over everything, or no longer is. */
	static frozen(on: boolean) {
		if (!on) return OverApp.#answered();
		OverApp.closeAsks?.();
		OverApp.#asking = true;
		const all = { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight };
		shell.popup(all, { dim: 0, radius: 0 }).catch(() => {});
	}

	/** The shell shows only the app in front again, unless a page asks: the
	 *  question stays, and gives it back itself. */
	static #clear(back: boolean) {
		if (!OverApp.#asking) shell.popup(null, { back }).catch(() => {});
	}

	/** Where the question of a page is; null: answered, the page has the
	 *  keyboard again, or what was open under the question. */
	static ask(at: Rect | null, dim = 0, radius = 12) {
		if (!at) return OverApp.#answered();
		OverApp.closeCapture?.();
		OverApp.#asking = true;
		shell.popup(at, { dim, radius }).catch(() => {});
	}

	static #answered() {
		if (!OverApp.#asking) return;
		OverApp.#asking = false;
		if (OverApp.#shown) OverApp.#shown.#watch();
		else shell.popup(null, { back: true }).catch(() => {});
	}

	/** After a button of the bar: the app in front goes on with the keyboard,
	 *  unless something opened over it. */
	static keyboardBack() {
		if (!OverApp.#shown && !OverApp.#asking) shell.popup(null, { back: true }).catch(() => {});
	}

	/** Darkens all the rest itself: the home page must not (it would darken
	 *  only its own part). */
	#dims: boolean;
	/** The app in front, behind this. */
	#app: number | null = null;
	/** Something is behind: an app in front, one that floats, a visit. */
	active = $state(false);
	#open = false;
	#since = 0;
	#el: HTMLElement | null = null;
	#frame = 0;

	/** Closes it when another opens: only one is open at a time. */
	#gives: (() => void) | null;
	static #opened: OverApp | null = null;

	constructor({ dims = false, gives = null }: { dims?: boolean; gives?: (() => void) | null } = {}) {
		this.#dims = dims;
		this.#gives = gives;
	}

	/** It opens. Returns what is behind, or null outside the shell. */
	async begin() {
		OverApp.closeAsks?.();
		OverApp.closeCapture?.();
		const before = OverApp.#opened;
		OverApp.#opened = this;
		if (before && before !== this && before.#open) before.#gives?.();
		this.#open = true;
		this.#since = performance.now();
		this.#behind(windows);
		try {
			// The last look may be a second old.
			const now = await shell.windows();
			if (this.#open) this.#behind({ list: now.windows, visit: now.visit ?? null });
			return now;
		} catch {
			// Outside the shell: nothing in front.
			return null;
		}
	}

	#behind({ list, visit }: { list: WindowInfo[]; visit: unknown }) {
		this.#app = inFront(list);
		this.active = this.#app !== null || !!visit || list.some((w) => w.floating || w.beside);
		if (this.active) OverApp.#shown = this;
		else if (OverApp.#shown) {
			// Left by what was there before.
			OverApp.#shown = null;
			OverApp.#clear(false);
		}
		this.#watch();
	}

	#stop() {
		this.#open = false;
		this.active = false;
		cancelAnimationFrame(this.#frame);
	}

	/** It closes. `back`: to the app behind, which gets the keyboard again;
	 *  otherwise the home page goes somewhere else, and the app leaves: it is
	 *  returned, for who wants to bring it back. */
	end(back: boolean): number | null {
		if (!this.#open) return null;
		this.#stop();
		const app = this.#app;
		this.#app = null;
		if (OverApp.#shown !== this) return null;
		OverApp.#shown = null;
		if (!back && app !== null) shell.home().catch(() => {});
		OverApp.#clear(back);
		return back ? null : app;
	}

	/** It closes because another opens in its place, over the same things. */
	pass() {
		if (!this.#open) return;
		this.#stop();
		// Nothing came after all: the app behind is not left under it.
		setTimeout(() => {
			if (OverApp.#shown !== this || this.#open) return;
			OverApp.#shown = null;
			this.#app = null;
			OverApp.#clear(true);
		}, 1500);
	}

	/** The app in front, behind this. */
	get app() {
		return this.#open ? this.#app : null;
	}

	/** Set on what opens (`{@attach over.place}`): the shell follows it while
	 *  it grows, and when its content changes. When it is made of two cards
	 *  side by side, each carries `data-over`. */
	place = (el: HTMLElement) => {
		this.#el = el;
		this.#watch();
		const sizes = new ResizeObserver(() => this.#watch());
		const observe = () => {
			sizes.observe(el);
			for (const child of el.children) sizes.observe(child);
		};
		observe();
		const cards = new MutationObserver(() => (observe(), this.#watch()));
		cards.observe(el, { childList: true });
		return () => {
			sizes.disconnect();
			cards.disconnect();
			if (this.#el === el) this.#el = null;
		};
	};

	#last = '';
	#watch() {
		cancelAnimationFrame(this.#frame);
		this.#last = '';
		let still = 0;
		const look = () => {
			const el = this.#el;
			if (!this.#open || !this.active || !el || OverApp.#shown !== this || OverApp.#asking) return;
			const cards = [...el.querySelectorAll<HTMLElement>(':scope > [data-over]')];
			const parts = (cards.length ? cards : [el]).slice(0, 2);
			const at: Rect[] = parts
				.map((p) => p.getBoundingClientRect())
				.filter((r) => r.width && r.height)
				.map((r) => ({ x: r.left, y: r.top, width: r.width, height: r.height }));
			const dark = this.#dims ? scrim() * Math.min(1, (performance.now() - this.#since) / DARKENS) : 0;
			const dim = Math.round(dark * 100) / 100;
			const now = JSON.stringify([at, dim]);
			if (now !== this.#last && at.length) {
				still = 0;
				this.#last = now;
				const radius = parseFloat(getComputedStyle(parts[0]).borderTopLeftRadius) || 0;
				shell.popup(at[0], { beside: at[1], radius, dim }).catch(() => {});
			} else still++;
			// What opens moves for less than that.
			if (still < 40) this.#frame = requestAnimationFrame(look);
		};
		this.#frame = requestAnimationFrame(look);
	}
}
