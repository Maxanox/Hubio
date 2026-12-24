// Les couleurs des icônes de l'accueil, en rgb() : Servo dessine un SVG sans la
// cascade CSS de la page, une icône reçoit donc sa couleur à la création.
// Mêmes valeurs que les jetons --hb-* du thème.
//
// They follow Settings › Appearance (#lib/appearance.svelte.ts): read `ink`
// and the tints from a template or a `$derived`, never once into a constant.

import type { Painted, Rgb } from './look.js';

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
type Ink = typeof DARK & { text: string; accent: string };

let light = $state(false);
let current = $state.raw<Ink>({ ...DARK, text: 'rgb(236, 237, 241)', accent: 'rgb(142, 150, 255)' });

/** Set by #lib/appearance.svelte.ts. */
export function setPalette(p: Painted): void {
	light = p.light;
	current = { ...(p.light ? LIGHT : DARK), text: rgb(p.text), accent: rgb(p.accent) };
}
export const isLight = () => light;

/** On a coloured block, whose ground stays dark in every theme. Its text is
 *  a hair off the dark theme's, so that `repaintIcons` never takes one for
 *  the other. */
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
	/** On what is filled with the text's colour. */
	get onLight() {
		return current.onLight;
	}
};

/** Les teintes des icônes d'apps et d'agents : douces, de même clarté. */
const tints: readonly Rgb[] = [
	[142, 150, 255],
	[110, 190, 245],
	[104, 205, 180],
	[232, 180, 100],
	[236, 140, 178],
	[180, 150, 245],
	[240, 150, 115],
	[140, 200, 120]
];
/** The same ones, on a light page. */
const deepTints: readonly Rgb[] = [
	[84, 88, 214],
	[14, 116, 190],
	[10, 128, 116],
	[166, 104, 8],
	[196, 50, 106],
	[126, 74, 206],
	[196, 78, 38],
	[58, 128, 40]
];

/** Le thème de widget (ui/theme/widget-themes.json) proche de chaque teinte :
 *  toujours un fond profond, où l'icône claire se lit. */
const THEME_OF_TINT = ['indigo', 'cobalt', 'lagoon', 'ink', 'berry', 'plum', 'ember', 'forest'] as const;

function tintIndex(id: string, seed: number): number {
	let h = seed;
	for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
	return h % tints.length;
}

/** `deep`: on a coloured block, whose ground stays dark in every theme.
 *  La teinte d'une app ou d'un agent, tirée de son identifiant : la même
 *  d'un démarrage à l'autre, pour son icône et pour son widget. */
export const appTint = (id: string, deep = false) => (light && !deep ? deepTints : tints)[tintIndex(id, 0)];
export const appTheme = (id: string) => THEME_OF_TINT[tintIndex(id, 0)];
/** La teinte et le thème d'un hub, de la même façon. */
export const hubTint = (id: string, deep = false) => (light && !deep ? deepTints : tints)[tintIndex(id, 7)];
export const hubTheme = (id: string) => THEME_OF_TINT[tintIndex(id, 7)];
