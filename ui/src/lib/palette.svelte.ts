// Les couleurs des icônes de l'accueil, en rgb() : Servo dessine un SVG sans la
// cascade CSS de la page, une icône reçoit donc sa couleur à la création.
// Mêmes valeurs que les jetons --hb-* de ui/theme/hubio.css.
//
// They follow the theme and the accent (Settings › Appearance,
// #lib/appearance.svelte.ts): read `ink` and `tint()` from a template or a
// `$derived`, never once into a constant.

import { ACCENTS, type Painted, type Rgb } from './look.js';

const rgb = (c: Rgb) => `rgb(${c.join(', ')})`;
const DARK = {
	muted: 'rgb(160, 163, 175)',
	faint: 'rgb(112, 115, 128)',
	warn: 'rgb(238, 184, 92)',
	ok: 'rgb(112, 208, 150)',
	danger: 'rgb(240, 128, 128)',
	onLight: 'rgb(19, 20, 26)'
};
const LIGHT: typeof DARK = {
	muted: 'rgb(88, 91, 104)',
	faint: 'rgb(124, 127, 140)',
	warn: 'rgb(148, 90, 4)',
	ok: 'rgb(22, 118, 66)',
	danger: 'rgb(192, 46, 54)',
	onLight: 'rgb(255, 255, 255)'
};

/** Les teintes des icônes d'apps et d'agents : douces, de même clarté. */
const TINTS: readonly { dark: Rgb; light: Rgb }[] = [
	{ dark: [142, 150, 255], light: [84, 88, 214] },
	{ dark: [110, 190, 245], light: [14, 116, 190] },
	{ dark: [104, 205, 180], light: [10, 128, 116] },
	{ dark: [232, 180, 100], light: [166, 104, 8] },
	{ dark: [236, 140, 178], light: [196, 50, 106] },
	{ dark: [180, 150, 245], light: [126, 74, 206] },
	{ dark: [240, 150, 115], light: [196, 78, 38] },
	{ dark: [140, 200, 120], light: [58, 128, 40] }
];

type Ink = typeof DARK & { text: string; accent: string };

const now = $state({ light: false });
let current = $state.raw<Ink>({ ...DARK, text: 'rgb(236, 237, 241)', accent: rgb(ACCENTS.periwinkle.dark) });

/** Set by #lib/appearance.svelte.ts. */
export function setPalette(p: Painted): void {
	now.light = p.light;
	current = { ...(p.light ? LIGHT : DARK), text: rgb(p.text), accent: rgb(p.accent) };
}
export const isLight = () => now.light;

/** On a picture that stays dark in every theme (a game's). Its text is a hair
 *  off the dark theme's, so that `repaintIcons` never takes one for the other. */
export const deepInk: Readonly<Ink> = { ...DARK, text: 'rgb(237, 238, 242)', accent: 'rgb(255, 255, 255)' };

export const ink: Readonly<Ink> = {
	get text() {
		return current.text;
	},
	get muted() {
		return current.muted;
	},
	get faint() {
		return current.faint;
	},
	get accent() {
		return current.accent;
	},
	get warn() {
		return current.warn;
	},
	get ok() {
		return current.ok;
	},
	get danger() {
		return current.danger;
	},
	/** On a button filled with the text's colour. */
	get onLight() {
		return current.onLight;
	}
};

/** One of the accents by its name, whatever the user's own is. */
export const accentOf = (name: string): string => {
	return rgb((ACCENTS[name] ?? ACCENTS.graphite)[now.light ? 'light' : 'dark']);
};

/** One of the tints by its place, for the parts of a drawing: in this order. */
export const hue = (i: number): Rgb => TINTS[i % TINTS.length][now.light ? 'light' : 'dark'];

/** The widget theme (ui/theme/widget-themes.json) near each tint: deep in the
 *  dark, bright in the light, so that the icon reads on it in both. */
const THEMES: readonly { dark: string; light: string }[] = [
	{ dark: 'indigo', light: 'lilac' },
	{ dark: 'cobalt', light: 'ice' },
	{ dark: 'lagoon', light: 'ice' },
	{ dark: 'ink', light: 'cream' },
	{ dark: 'berry', light: 'rose' },
	{ dark: 'plum', light: 'lilac' },
	{ dark: 'ember', light: 'cream' },
	{ dark: 'forest', light: 'lime' }
];

function place(id: string, seed: number): number {
	let h = seed;
	for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
	return h % TINTS.length;
}
const mode = () => (now.light ? 'light' : 'dark');

/** The tint of an app or an agent, and the theme of its widget: always the
 *  same for the same id. */
export const appTint = (id: string): Rgb => TINTS[place(id, 0)][mode()];
export const appTheme = (id: string): string => THEMES[place(id, 0)][mode()];
/** The same for a hub. */
export const hubTint = (id: string): Rgb => TINTS[place(id, 7)][mode()];
export const hubTheme = (id: string): string => THEMES[place(id, 7)][mode()];
/** Another one, always the same after a given one: things side by side. */
export const nextTheme = (theme: string): string => {
	const all = [...new Set(THEMES.map((t) => t[mode()]))];
	return all[(all.indexOf(theme) + 1) % all.length];
};
