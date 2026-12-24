// How Hubio looks, as numbers: from the choices of Settings › Appearance to
// the values of every --hb-* token (docs/appearance.md). Nothing here touches
// the page: #lib/appearance.svelte.ts applies the result to the interface and
// gives it to the shell, which passes it on to the apps.
//
// Any colour works: only its hue and some of its strength are kept, and its
// lightness is moved until texts and marks can be read (WCAG 4.5:1).

export type ThemeChoice = 'dark' | 'light' | 'auto';
export type Backdrop = 'glow' | 'plain' | 'aurora' | 'dusk' | 'meadow' | 'paper';
export type LookFont = 'clean' | 'rounded' | 'serif' | 'mono';
export type Corners = 'soft' | 'round' | 'square';
export type Blocks = 'colourful' | 'quiet';

/** What the core keeps (hubio-protocol, appearance.rs). */
export interface Appearance {
	theme: ThemeChoice;
	/** A name of ACCENTS, or `#rrggbb`. */
	accent: string;
	/** A name of GROUNDS, or `#rrggbb`. */
	ground: string;
	backdrop: Backdrop;
	font: LookFont;
	corners: Corners;
	blocks: Blocks;
	/** The user's own words about the mood they want. */
	notes: string;
}

export const DEFAULT_LOOK: Omit<Appearance, 'notes'> = {
	theme: 'dark',
	accent: 'periwinkle',
	ground: 'slate',
	backdrop: 'glow',
	font: 'clean',
	corners: 'soft',
	blocks: 'colourful'
};

export type Rgb = readonly [number, number, number];

/** Each accent on a dark page, and on a light one. */
export const ACCENTS: Record<string, { name: string; dark: Rgb; light: Rgb }> = {
	periwinkle: { name: 'Periwinkle', dark: [142, 150, 255], light: [84, 88, 214] },
	sky: { name: 'Sky', dark: [110, 190, 250], light: [14, 108, 180] },
	teal: { name: 'Teal', dark: [94, 208, 188], light: [10, 116, 106] },
	green: { name: 'Green', dark: [124, 210, 128], light: [36, 118, 56] },
	rose: { name: 'Rose', dark: [244, 140, 178], light: [190, 46, 102] },
	violet: { name: 'Violet', dark: [184, 152, 250], light: [126, 74, 206] },
	coral: { name: 'Coral', dark: [248, 150, 118], light: [180, 68, 30] },
	graphite: { name: 'Graphite', dark: [186, 190, 204], light: [88, 92, 108] }
};

/** The hue and the strength of a ground; `slate` and `black` are special. */
export const GROUNDS: Record<string, { name: string; hue: number; strength: number }> = {
	slate: { name: 'Slate', hue: 275, strength: 0.01 },
	black: { name: 'Black', hue: 0, strength: 0 },
	ocean: { name: 'Ocean', hue: 240, strength: 0.034 },
	forest: { name: 'Forest', hue: 158, strength: 0.026 },
	plum: { name: 'Plum', hue: 312, strength: 0.036 },
	wine: { name: 'Wine', hue: 12, strength: 0.036 },
	cocoa: { name: 'Cocoa', hue: 55, strength: 0.026 },
	stone: { name: 'Stone', hue: 90, strength: 0.007 }
};

const HEX = /^#[0-9a-f]{6}$/i;
export const isHex = (c: string) => HEX.test(c);
export const fromHex = (c: string): Rgb => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16)) as unknown as Rgb;
export const toHex = (c: Rgb) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');

// ---- Colours: OKLCH, where the same lightness looks as light in every hue ----

const linear = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const gamma = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);

function toOklch(rgb: Rgb): [number, number, number] {
	const [r, g, b] = rgb.map((v) => linear(v / 255));
	const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
	const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
	const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
	const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
	const bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
	return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, Math.hypot(a, bb), (Math.atan2(bb, a) * 180) / Math.PI];
}

function raw(L: number, C: number, h: number): number[] {
	const [a, b] = [C * Math.cos((h * Math.PI) / 180), C * Math.sin((h * Math.PI) / 180)];
	const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
	const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
	const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
	return [
		4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
		-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
		-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s
	];
}

/** The closest colour a screen can show: less strong, never another hue. */
function oklch(L: number, C: number, h: number): Rgb {
	let c = C;
	while (c > 0 && raw(L, c, h).some((v) => v < -0.0005 || v > 1.0005)) c -= 0.004;
	return raw(L, Math.max(0, c), h).map((v) => Math.round(gamma(Math.min(1, Math.max(0, v))) * 255)) as unknown as Rgb;
}

const luminance = (c: Rgb) => {
	const [r, g, b] = c.map((v) => linear(v / 255));
	return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
export function contrast(a: Rgb, b: Rgb): number {
	const [x, y] = [luminance(a), luminance(b)];
	return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `c`, moved towards white (or black) until it can be read on `on`. */
function readable(c: Rgb, on: Rgb, light: boolean, least = 4.5): Rgb {
	let [L, C, h] = toOklch(c);
	let out = c;
	while (contrast(out, on) < least && (light ? L > 0 : L < 1)) {
		L += light ? -0.01 : 0.01;
		out = oklch(L, C, h);
	}
	return out;
}

/** A colour of a strip of Settings › Appearance: a hue and a strength. */
export const hueColor = (hue: number, strength: number): Rgb => oklch(0.7, strength, hue);
/** The hue and the strength of a colour, for the strips. */
export function pickOf(c: Rgb, full: number): [number, number] {
	const [, strength, hue] = toOklch(c);
	return [(hue + 360) % 360, Math.min(full, strength)];
}

// ---- The look ----

export interface Painted {
	light: boolean;
	accent: Rgb;
	/** The strongest text, and the page behind it. */
	text: Rgb;
	bg: Rgb;
	/** Every token the look sets: always the same ones, so that a look
	 *  replaces the one before it. */
	tokens: Record<string, string>;
}

/** Light by day, dark in the evening, for "auto". */
export const DAY = [7, 19] as const;
export function isLightAt(theme: ThemeChoice, hour: number): boolean {
	return theme === 'light' || (theme === 'auto' && hour >= DAY[0] && hour < DAY[1]);
}

const FAMILY: Record<LookFont, string> = {
	clean: "'Hubio Sans', 'Inter', ui-sans-serif, system-ui, sans-serif",
	rounded: "'Hubio Soft', 'Hubio Sans', ui-rounded, sans-serif",
	serif: "'Hubio Book', Georgia, serif",
	mono: "'DejaVu Sans Mono', ui-monospace, 'SFMono-Regular', Menlo, monospace"
};
export const fontFamily = (f: LookFont) => FAMILY[f] ?? FAMILY.clean;

const RADII: Record<Corners, [number, number, number]> = {
	soft: [0.5, 0.75, 1],
	round: [0.75, 1.125, 1.5],
	square: [0.125, 0.1875, 0.25]
};

const css = (c: Rgb, alpha?: number) => `rgb(${c.join(' ')}${alpha === undefined ? '' : ` / ${alpha}`})`;

/** The page, the panel and the menu of a ground. */
export function groundOf(ground: string, light: boolean): [Rgb, Rgb, Rgb] {
	let hue: number, strength: number;
	if (isHex(ground)) {
		const [, c, h] = toOklch(fromHex(ground));
		[hue, strength] = [h, Math.min(0.04, c * 0.4)];
	} else {
		const g = GROUNDS[ground] ?? GROUNDS.slate;
		if (g === GROUNDS.slate) {
			return light
				? [[245, 245, 248], [255, 255, 255], [255, 255, 255]]
				: [[13, 14, 18], [17, 18, 23], [27, 28, 35]];
		}
		if (g === GROUNDS.black) {
			return light
				? [[255, 255, 255], [250, 250, 250], [255, 255, 255]]
				: [[0, 0, 0], [8, 8, 9], [22, 22, 24]];
		}
		({ hue, strength } = g);
	}
	return light
		? [oklch(0.962, strength * 0.42, hue), oklch(0.988, strength * 0.2, hue), oklch(0.995, strength * 0.1, hue)]
		: [oklch(0.175, strength, hue), oklch(0.2, strength, hue), oklch(0.25, strength * 1.05, hue)];
}

/** An accent on this ground, readable. */
export function accentOn(accent: string, light: boolean, ground = 'slate'): Rgb {
	const named = ACCENTS[accent] ?? (isHex(accent) ? null : ACCENTS.periwinkle);
	const base = named ? named[light ? 'light' : 'dark'] : fromHex(accent);
	// The hardest of the page, the panel and the menu.
	const [hard] = [...groundOf(ground, light)].sort((a, b) => (light ? 1 : -1) * (luminance(a) - luminance(b)));
	return readable(base, hard, light);
}

function backdrop(kind: Backdrop, light: boolean): string {
	// On a light page a colour shows less: the same gradients, stronger.
	const k = light ? 1.35 : 1;
	const spot = (size: string, at: string, c: string, a: number) =>
		`radial-gradient(${size} at ${at}, rgb(${c} / ${+(a * k).toFixed(3)}), transparent 70%)`;
	switch (kind) {
		case 'plain':
			return 'none';
		case 'aurora':
			return [
				spot('48rem 30rem', '12% -10rem', '70 210 180', 0.2),
				spot('52rem 32rem', '58% -14rem', '110 130 255', 0.22),
				spot('44rem 34rem', '104% 4rem', '190 110 240', 0.16)
			].join(', ');
		case 'dusk':
			return [
				spot('60rem 30rem', '82% 112%', '250 130 90', 0.2),
				spot('54rem 34rem', '20% 116%', '220 80 150', 0.17),
				spot('60rem 30rem', '50% -12rem', '90 100 230', 0.16)
			].join(', ');
		case 'meadow':
			return [
				spot('60rem 34rem', '8% 110%', '120 200 90', 0.15),
				spot('54rem 30rem', '90% -10rem', '80 190 230', 0.17)
			].join(', ');
		case 'paper':
			return light
				? 'linear-gradient(180deg, rgb(250 240 218 / 0.55), rgb(244 230 204 / 0.35))'
				: 'linear-gradient(180deg, rgb(230 200 150 / 0.06), rgb(230 190 130 / 0.03))';
		default:
			return `radial-gradient(56rem 28rem at 30% -8rem, rgb(var(--hb-accent-c) / ${light ? 0.12 : 0.13}), transparent 70%)`;
	}
}

/** The mark of Hubio: the accent, then a hue a little further. */
function mark(look: Pick<Appearance, 'accent'>, accent: Rgb): string {
	if (look.accent === 'periwinkle') return 'linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240))';
	const [, c, h] = toOklch(accent);
	// White is drawn on it.
	return `linear-gradient(140deg, ${css(oklch(0.62, c, h))}, ${css(oklch(0.56, c, h + 32))})`;
}

export function paint(look: Omit<Appearance, 'notes'>, light: boolean): Painted {
	const [bg, panel, menu] = groundOf(look.ground, light);
	const accent = accentOn(look.accent, light, look.ground);
	const text: Rgb = light ? [28, 29, 36] : [236, 237, 241];
	const over: Rgb = light ? [24, 26, 48] : [255, 255, 255];
	const [warn, ok, danger]: Rgb[] = light
		? [[148, 90, 4], [22, 118, 66], [192, 46, 54]]
		: [[238, 184, 92], [112, 208, 150], [240, 128, 128]];
	const [sm, md, lg] = RADII[look.corners] ?? RADII.soft;
	const dark: Rgb = [19, 20, 26];
	const white: Rgb = [255, 255, 255];
	return {
		light,
		accent,
		text,
		bg,
		tokens: {
			'--hb-accent-c': accent.join(' '),
			'--hb-bg': css(bg),
			'--hb-panel': css(panel),
			'--hb-menu': css(menu),
			'--hb-surface': css(over, 0.04),
			'--hb-field': light ? css(white, 0.85) : css(over, 0.04),
			'--hb-field-focus': light ? css(white) : css(over, 0.07),
			'--hb-surface-hover': css(over, light ? 0.065 : 0.07),
			'--hb-surface-strong': css(over, 0.1),
			'--hb-line': css(over, light ? 0.1 : 0.08),
			'--hb-line-strong': css(over, light ? 0.18 : 0.14),
			'--hb-text': css(text),
			'--hb-text-2': css(text, light ? 0.74 : 0.64),
			'--hb-text-3': css(text, light ? 0.6 : 0.42),
			'--hb-accent-soft': `rgb(var(--hb-accent-c) / ${light ? 0.11 : 0.16})`,
			'--hb-accent-line': `rgb(var(--hb-accent-c) / ${light ? 0.45 : 0.55})`,
			'--hb-warn': css(warn),
			'--hb-warn-soft': css(warn, light ? 0.12 : 0.14),
			'--hb-warn-line': css(warn, light ? 0.45 : 0.55),
			'--hb-ok': css(ok),
			'--hb-ok-soft': css(ok, light ? 0.12 : 0.14),
			'--hb-ok-line': css(ok, light ? 0.45 : 0.5),
			'--hb-danger': css(danger),
			'--hb-danger-soft': css(danger, light ? 0.1 : 0.14),
			'--hb-danger-line': css(danger, light ? 0.45 : 0.55),
			'--hb-on-light': css(light ? white : dark),
			'--hb-on-accent': css(contrast(accent, white) >= 4.5 ? white : dark),
			'--hb-text-strong': css(light ? [0, 0, 0] : white),
			'--hb-sunken': css(over, 0.02),
			'--hb-scrim': light ? 'rgb(40 42 60 / 0.3)' : 'rgb(6 7 10 / 0.62)',
			'--hb-shadow': light ? 'rgb(30 32 60 / 0.2)' : 'rgb(0 0 0 / 0.5)',
			'--hb-mark': mark(look, accent),
			'--hb-backdrop': backdrop(look.backdrop, light),
			'--hb-font': fontFamily(look.font),
			'--hb-radius-sm': `${sm}rem`,
			'--hb-radius-md': `${md}rem`,
			'--hb-radius-lg': `${lg}rem`
		}
	};
}
