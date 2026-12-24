// Settings › Appearance, applied (docs/appearance.md).
//
// The core keeps the choices. This file works out the tokens (#lib/look.ts),
// sets them on <html>, gives the icons their colours, and tells the shell,
// which does the same in every app, open or to come. Hubio can change the
// look too: Pulse, read all the time, says when (`look_ms`).

import { untrack } from 'svelte';
import { core, type AppearanceView } from './core.js';
import { DEFAULT_LOOK, isLightAt, paint, type Appearance } from './look.js';
import { setPalette } from './palette.svelte.js';
import { repaintIcons } from './servo-compat.js';
import { shell } from './shell.js';

class Look {
	/** What the core keeps. */
	view = $state.raw<AppearanceView>({ look: { ...DEFAULT_LOOK, notes: '' }, updated_ms: 0, by_hubio: null });
	/** On screen now: "auto" is light by day only. */
	light = $state(false);
	#shown = '';
	#asked = 0;
	#pending = 0;

	get now(): Appearance {
		return this.view.look;
	}

	/** Draws a look, kept by the core or not yet (a colour being picked). */
	show(look: Appearance): void {
		untrack(() => {
			const p = paint(look, isLightAt(look.theme, new Date().getHours()));
			const key = JSON.stringify([p.light, p.tokens]);
			if (key === this.#shown) return;
			this.#shown = key;
			const root = document.documentElement;
			for (const [name, value] of Object.entries(p.tokens)) root.style.setProperty(name, value);
			root.style.setProperty('color-scheme', p.light ? 'light' : 'dark');
			root.classList.toggle('dark', !p.light);
			this.light = p.light;
			setPalette(p);
			repaintIcons();
			shell.appearance(p.light, p.tokens).catch(() => {});
		});
	}

	take(view: AppearanceView): void {
		if (view.updated_ms < this.view.updated_ms) return;
		this.view = view;
		this.show(view.look);
	}

	async load(): Promise<void> {
		this.take(await core.getAppearance());
	}

	/** Changes a part of it: on screen right away, then kept. */
	async change(change: Partial<Appearance>): Promise<void> {
		const before = this.view;
		this.view = { ...before, look: { ...before.look, ...change } };
		this.show(this.view.look);
		const n = ++this.#asked;
		this.#pending++;
		try {
			const view = await core.setAppearance(change);
			// A newer choice is already on screen.
			if (n === this.#asked) this.take(view);
		} catch (e) {
			if (n === this.#asked) {
				this.view = before;
				this.show(before.look);
			}
			throw e;
		} finally {
			this.#pending--;
		}
	}

	/** Back to the look before Hubio's last change. */
	async undoHubio(): Promise<void> {
		this.#asked++;
		this.take(await core.setAppearance({}, true));
	}

	/** From Pulse: when the look last changed. */
	noticed(ms: number | undefined): void {
		if (ms && !this.#pending && ms > this.view.updated_ms) this.load().catch(() => {});
	}

	/** Follows the hour, for "auto". */
	watch(): () => void {
		const t = setInterval(() => this.show(this.now), 60_000);
		return () => clearInterval(t);
	}
}

export const appearance = new Look();
