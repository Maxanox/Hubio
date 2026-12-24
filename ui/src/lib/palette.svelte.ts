// Les couleurs des icônes de l'accueil, en rgb() : Servo dessine un SVG sans la
// cascade CSS de la page, une icône reçoit donc sa couleur à la création.
// Mêmes valeurs que les jetons --hb-* de ui/theme/hubio.css.
//
// They follow the theme and the accent (Settings › Appearance,
// #lib/appearance.svelte.ts): read `ink` and `tint()` from a template or a
// `$derived`, never once into a constant.

export type AccentName = 'periwinkle' | 'sky' | 'teal' | 'green' | 'rose' | 'violet' | 'coral' | 'graphite';
type Rgb = readonly [number, number, number];

/** Each accent on a dark page, and on a light one. The same numbers are in
 *  ui/theme/hubio.css (`data-accent`). */
export const accents: Record<AccentName, { name: string; dark: Rgb; light: Rgb }> = {
	periwinkle: { name: 'Periwinkle', dark: [142, 150, 255], light: [84, 88, 214] },
	sky: { name: 'Sky', dark: [110, 190, 250], light: [14, 116, 190] },
	teal: { name: 'Teal', dark: [94, 208, 188], light: [10, 128, 116] },
	green: { name: 'Green', dark: [124, 210, 128], light: [38, 130, 62] },
	rose: { name: 'Rose', dark: [244, 140, 178], light: [196, 50, 106] },
	violet: { name: 'Violet', dark: [184, 152, 250], light: [126, 74, 206] },
	coral: { name: 'Coral', dark: [248, 150, 118], light: [196, 78, 38] },
	graphite: { name: 'Graphite', dark: [186, 190, 204], light: [88, 92, 108] }
};

const DARK = {
	text: 'rgb(236, 237, 241)',
	muted: 'rgb(160, 163, 175)',
	faint: 'rgb(112, 115, 128)',
	warn: 'rgb(238, 184, 92)',
	ok: 'rgb(112, 208, 150)',
	danger: 'rgb(240, 128, 128)',
	onLight: 'rgb(19, 20, 26)'
};
const LIGHT: typeof DARK = {
	text: 'rgb(28, 29, 36)',
	muted: 'rgb(92, 95, 108)',
	faint: 'rgb(132, 135, 148)',
	warn: 'rgb(166, 104, 8)',
	ok: 'rgb(28, 134, 78)',
	danger: 'rgb(200, 52, 60)',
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

const now = $state<{ light: boolean; accent: AccentName }>({ light: false, accent: 'periwinkle' });

/** Set by #lib/appearance.svelte.ts. */
export function paint(light: boolean, accent: AccentName) {
	now.light = light;
	now.accent = accent;
}

export const isLight = () => now.light;
const base = $derived(now.light ? LIGHT : DARK);
export const ink = {
	get text() {
		return base.text;
	},
	get muted() {
		return base.muted;
	},
	get faint() {
		return base.faint;
	},
	get accent() {
		return `rgb(${accents[now.accent][now.light ? 'light' : 'dark'].join(', ')})`;
	},
	get warn() {
		return base.warn;
	},
	get ok() {
		return base.ok;
	},
	get danger() {
		return base.danger;
	},
	/** On a button filled with the text's colour. */
	get onLight() {
		return base.onLight;
	}
};

/** One of the accents by its name, whatever the user's own is. */
export const accentOf = (name: string): string => {
	const accent = accents[name as AccentName] ?? accents.graphite;
	return `rgb(${accent[now.light ? 'light' : 'dark'].join(', ')})`;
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
