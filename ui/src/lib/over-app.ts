// What the bar opens (a menu, Pulse unfolded) is drawn by the home page, and
// the app in front is drawn over the home page. So the shell shows that part
// of the home page over the app (`shell.popup`), which stays on screen
// behind, and gives the home page every click and key until it closes.

import { windows } from './floating.svelte.js';
import { shell, type WindowInfo } from './shell.js';

/** Something of the shell covers the home page: behind a menu, only half of
 *  the screen would darken. */
export const covered = () => windows.list.some((w) => w.focused && !w.home);

const inFront = (list: WindowInfo[]) => list.find((w) => w.focused && !w.home)?.id ?? null;

export class OverApp {
	/** The app behind, or null: then there is nothing to be over. */
	#behind: number | null = null;
	#open = false;
	#el: HTMLElement | null = null;
	#frame = 0;

	/** It opens. */
	async begin() {
		this.#open = true;
		this.#behind = inFront(windows.list);
		this.#watch();
		try {
			// The last look may be a second old.
			const now = await shell.windows();
			if (!this.#open) return;
			this.#behind = inFront(now.windows);
			this.#watch();
		} catch {
			// Outside the shell: nothing in front.
		}
	}

	/** It closes. `back`: to the app behind, which gets the keyboard again;
	 *  otherwise the home page goes somewhere else, and the app leaves.
	 *  Returns that app, for a modal to bring back later. */
	end(back: boolean): number | null {
		if (!this.#open) return null;
		this.#open = false;
		cancelAnimationFrame(this.#frame);
		const id = this.#behind;
		this.#behind = null;
		if (id === null) return null;
		if (!back) shell.home().catch(() => {});
		shell.popup(null, { back }).catch(() => {});
		return back ? null : id;
	}

	/** Set on what opens (`{@attach over.place}`): the shell follows it while
	 *  it grows, and when its content changes. */
	place = (el: HTMLElement) => {
		this.#el = el;
		this.#watch();
		const sizes = new ResizeObserver(() => this.#watch());
		sizes.observe(el);
		if (el.firstElementChild) sizes.observe(el.firstElementChild);
		return () => {
			sizes.disconnect();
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
			if (!this.#open || this.#behind === null || !el) return;
			const r = el.getBoundingClientRect();
			const at = { x: r.left, y: r.top, width: r.width, height: r.height };
			const now = JSON.stringify(at);
			if (now !== this.#last && r.width && r.height) {
				still = 0;
				this.#last = now;
				const radius = parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
				shell.popup(at, { radius }).catch(() => {});
			} else still++;
			// The motions of the bar last less than that.
			if (still < 40) this.#frame = requestAnimationFrame(look);
		};
		this.#frame = requestAnimationFrame(look);
	}
}
