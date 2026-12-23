// Settings › Appearance: dark, light or by the hour, one accent, a backdrop.
//
// The core keeps the choice (`interface.theme`, `accent`, `backdrop`). The
// interface sets it on its own <html> (the tokens of ui/theme/hubio.css and
// the icons' colours follow) and tells the shell, which does the same in
// every open app and in the ones to come.

import { untrack } from 'svelte';
import { core, type InterfacePreferences } from './core.js';
import { accents, paint, type AccentName } from './palette.svelte.js';
import { shell } from './shell.js';

export type ThemeChoice = 'dark' | 'light' | 'auto';
export const BACKDROPS = {
	glow: 'Glow',
	plain: 'Plain',
	aurora: 'Aurora',
	dusk: 'Dusk',
	meadow: 'Meadow',
	paper: 'Paper'
} as const;
export type Backdrop = keyof typeof BACKDROPS;

/** "Auto" is light from 7:00 to 19:00. */
const DAY = [7, 19];

const chosen = $state<{ theme: ThemeChoice; accent: AccentName; backdrop: Backdrop }>({
	theme: 'dark',
	accent: 'periwinkle',
	backdrop: 'glow'
});
/** What is on screen now, by the hour or not. */
let lit = $state(false);
export const appearance = {
	get light() {
		return lit;
	},
	get theme() {
		return chosen.theme;
	},
	get accent() {
		return chosen.accent;
	},
	get backdrop() {
		return chosen.backdrop;
	}
};

const KEPT = 'hubio:appearance';
let applied = '';

/** Takes the core's settings, after a read or a change. */
export function applyAppearance(p: InterfacePreferences | null | undefined, now = new Date()) {
	untrack(() => {
		if (p) {
			chosen.theme = p.theme ?? 'dark';
			chosen.accent = p.accent && p.accent in accents ? p.accent : 'periwinkle';
			chosen.backdrop = p.backdrop && p.backdrop in BACKDROPS ? p.backdrop : 'glow';
		}
		const hour = now.getHours();
		const light = chosen.theme === 'light' || (chosen.theme === 'auto' && hour >= DAY[0] && hour < DAY[1]);
		lit = light;
		const look = { theme: light ? 'light' : 'dark', accent: chosen.accent, backdrop: chosen.backdrop };
		if (JSON.stringify(look) === applied) return;
		applied = JSON.stringify(look);
		const root = document.documentElement;
		Object.assign(root.dataset, look);
		root.classList.toggle('dark', !light);
		paint(light, chosen.accent);
		shell.appearance(look).catch(() => {});
		try {
			localStorage.setItem(KEPT, JSON.stringify(chosen));
		} catch {
			// Only the first frame after a start would tell.
		}
	});
}

/** At start: how it was last time, right away, then what the core says. */
export function loadAppearance() {
	try {
		applyAppearance(JSON.parse(localStorage.getItem(KEPT) ?? 'null'));
	} catch {
		// Never applied yet.
	}
	core.getSettings().then(
		(s) => applyAppearance(s.interface),
		() => {}
	);
}
