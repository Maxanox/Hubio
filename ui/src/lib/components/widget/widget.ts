// Les widgets vus de l'interface : la vue d'un widget est un arbre de
// briques (JSON) que le cœur a vérifié (crates/hubio-core/src/widget.rs) et
// que Brick.svelte dessine. Ici : les types, les couleurs et les formats.
// Voir docs/widgets.md.

import { ink, isLight } from '#lib/palette.svelte.js';
import THEMES from '../../../../theme/widget-themes.json';

export type WidgetSize = 'S' | 'M' | 'L';

/** Une couleur : un jeton du thème ou `#rrggbb(aa)`. */
export type Paint = string | { linear: string[]; angle?: number };

/** Une brique, telle que le cœur la rend (normalisée). */
export interface WidgetNode {
	type: string;
	children?: WidgetNode[];
	[key: string]: unknown;
}

/** Les jetons du thème, en rgb() : Servo dessine un SVG sans la cascade CSS
 *  de la page. Mêmes valeurs que `TOKENS` du cœur et les --hb-* du thème. */
const TOKENS: Record<string, string> = {
	text: 'rgb(236, 237, 241)',
	muted: 'rgb(160, 163, 175)',
	faint: 'rgb(112, 115, 128)',
	accent: 'rgb(142, 150, 255)',
	'accent-2': 'rgb(240, 196, 110)',
	track: 'rgba(255, 255, 255, 0.1)',
	warn: 'rgb(238, 184, 92)',
	ok: 'rgb(112, 208, 150)',
	danger: 'rgb(240, 128, 128)',
	bg: 'rgb(13, 14, 18)',
	panel: 'rgb(17, 18, 23)',
	surface: 'rgba(255, 255, 255, 0.04)',
	'surface-strong': 'rgba(255, 255, 255, 0.1)',
	line: 'rgba(255, 255, 255, 0.08)',
	'on-light': 'rgb(19, 20, 26)',
	white: 'rgb(255, 255, 255)',
	black: 'rgb(0, 0, 0)',
	clear: 'rgba(0, 0, 0, 0)'
};

/** Ce qui habille tout le widget : la valeur de chaque jeton dans son
 *  thème, son fond, et la police des textes qui n'en disent pas. */
export interface Look {
	tokens: Record<string, string>;
	background?: string;
	/** Un fond clair, à l'encre sombre. */
	bright?: boolean;
	/** Un fond de couleur sombre, qui peut encore se foncer. */
	deep?: boolean;
	font?: string;
}

// `#rrggbbaa` en rgba() : ce que comprennent aussi bien le CSS que le SVG.
function rgba(hex: string): string {
	const n = (i: number) => parseInt(hex.slice(i, i + 2), 16);
	return hex.length === 9 ? `rgba(${n(1)}, ${n(3)}, ${n(5)}, ${(n(7) / 255).toFixed(3)})` : hex;
}

const looks: Record<string, Omit<Look, 'font'>> = Object.fromEntries(
	THEMES.map((t) => {
		const { background, angle, name, hint: _hint, bright, ...inks } = t;
		const tokens = { ...TOKENS, ...Object.fromEntries(Object.entries(inks).map(([k, v]) => [k, rgba(v)])) };
		tokens.bg = tokens.panel = background[0];
		// Une encre plus discrète que `muted` ne se lirait plus sur une couleur.
		tokens.faint = tokens.muted;
		const css = background.length > 1 ? `linear-gradient(${angle}deg, ${background.join(', ')})` : background[0];
		const deep = !bright && !['night', 'ink'].includes(name);
		return [name, { tokens, background: css, bright, deep }];
	})
);

/** The neutral block in the user's theme (Settings › Appearance). */
function neutral(): Pick<Look, 'tokens' | 'bright'> {
	const own = { accent: ink.accent };
	if (!isLight()) return { tokens: { ...TOKENS, ...own } };
	const { text, muted, faint, warn, ok, danger } = ink;
	const soft = {
		track: 'rgba(24, 26, 48, 0.1)',
		surface: 'rgba(24, 26, 48, 0.04)',
		'surface-strong': 'rgba(24, 26, 48, 0.1)',
		line: 'rgba(24, 26, 48, 0.1)',
		bg: 'rgb(245, 245, 248)',
		panel: 'rgb(255, 255, 255)',
		'accent-2': warn
	};
	return { tokens: { ...TOKENS, ...soft, ...own, text, muted, faint, warn, ok, danger, 'on-light': ink.onLight }, bright: true };
}

/** Whether a view brings colours of its own: they were chosen, and checked,
 *  on a dark ground. It keeps one in a light theme. */
export function ownColors(n: WidgetNode | undefined): boolean {
	if (!n) return false;
	const own = (p: unknown): boolean =>
		typeof p === 'string' ? p[0] === '#' || p === 'white' || p === 'black' : !!p && typeof p === 'object' && 'linear' in p;
	return ['color', 'background', 'border', 'track', 'empty', 'fill', 'stroke'].some((k) => own(n[k])) || (n.children ?? []).some(ownColors);
}

/** L'habillage d'un thème (`ocean`, `taxi`…), ou celui du bloc neutre. Sert
 *  aussi aux blocs du shell qui veulent les mêmes couleurs. */
export function lookOf(theme?: string, font?: string): Look {
	return { ...(theme && Object.hasOwn(looks, theme) ? looks[theme] : neutral()), font };
}

/** The colours of the page itself, for Hubio's own blocks and for simple
 *  cards when the user wants quiet blocks (Settings › Appearance). */
export function pageLook(font?: string): Look {
	return { ...neutral(), font };
}

/** Une couleur pleine en CSS (un dégradé donne sa première couleur). */
// Le cœur a vérifié les couleurs ; ici, seule une couleur connue va dans
// un style (jeton ou #hex), jamais une chaîne quelconque.
const HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
export function color(look: Look, p: unknown, fallback = 'text'): string {
	if (typeof p === 'string') return Object.hasOwn(look.tokens, p) ? look.tokens[p] : HEX.test(p) ? rgba(p) : look.tokens[fallback];
	if (p && typeof p === 'object' && Array.isArray((p as { linear?: unknown }).linear))
		return color(look, (p as { linear: string[] }).linear[0], fallback);
	return look.tokens[fallback];
}

/** The shapes of a `drawing` brick, ready to show: the names of colours
 *  become colours, and the ids become this drawing's own (two drawings of a
 *  page may both have a `jar`). The core wrote the text from what it
 *  understood (crates/hubio-core/src/drawing.rs). */
export function drawn(look: Look, svg: unknown, id: string): string {
	if (typeof svg !== 'string') return '';
	return svg
		.replace(/ (fill|stroke|stop-color)="([a-z][a-z0-9-]*|#[0-9a-f]+)"/g, (all, key: string, name: string) =>
			name === 'none' ? all : ` ${key}="${color(look, name)}"`
		)
		.replace(/ id="([\w-]+)"/g, ` id="${id}-$1"`)
		.replace(/"url\(#([\w-]+)\)"/g, `"url(#${id}-$1)"`);
}

/** Un remplissage en CSS (`background`). */
export function fillStyle(look: Look, p: unknown): string | undefined {
	if (p === undefined) return undefined;
	if (p && typeof p === 'object' && Array.isArray((p as { linear?: unknown }).linear)) {
		const g = p as { linear: string[]; angle?: number };
		const angle = Number.isFinite(g.angle) ? g.angle : 180;
		return `linear-gradient(${angle}deg, ${g.linear.map((c) => color(look, c)).join(', ')})`;
	}
	return color(look, p);
}

/** Les polices d'un texte et la graisse la plus forte qu'elles ont. */
const FONTS: Record<string, { family: string; heavy: number }> = {
	mono: { family: 'var(--hb-font-mono)', heavy: 700 },
	rounded: { family: "'Hubio Rounded', var(--hb-font)", heavy: 800 },
	serif: { family: "'Hubio Serif', Georgia, serif", heavy: 600 },
	condensed: { family: "'Hubio Condensed', var(--hb-font)", heavy: 700 }
};
export function fontStyle(name: unknown, weight: number): string[] {
	const f = typeof name === 'string' && Object.hasOwn(FONTS, name) ? FONTS[name] : undefined;
	return f ? [`font-family: ${f.family}`, `font-weight: ${weight >= 700 ? f.heavy : weight}`] : [`font-weight: ${weight}`];
}

/** La courbe lisse qui passe par tous les points, sans dépasser (cubiques
 *  monotones) : un creux inventé serait une donnée fausse. */
export function smooth(points: [number, number][]): string {
	const n = points.length;
	if (n === 0) return '';
	if (n < 3) return 'M' + points.map((p) => p.join(' ')).join(' L');
	const dx = points[1][0] - points[0][0] || 1;
	const slope = points.slice(1).map((p, i) => (p[1] - points[i][1]) / dx);
	const m = points.map((_, i) => {
		if (i === 0) return slope[0];
		if (i === n - 1) return slope[n - 2];
		const [a, b] = [slope[i - 1], slope[i]];
		return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
	});
	let d = `M${points[0].join(' ')}`;
	for (let i = 0; i < n - 1; i++) {
		const [x, y] = points[i];
		const [u, v] = points[i + 1];
		const c = [x + dx / 3, y + (m[i] * dx) / 3, u - dx / 3, v - (m[i + 1] * dx) / 3, u, v];
		d += ` C${c.map((k) => k.toFixed(2)).join(' ')}`;
	}
	return d;
}

/** Où poser une couche d'une pile `z` : `place-self` (vertical, horizontal). */
export function placeStyle(n: WidgetNode, fallback: unknown): string {
	const p = typeof n.place === 'string' ? n.place : '';
	const v = p.startsWith('top') ? 'start' : p.startsWith('bottom') ? 'end' : 'center';
	const h = p.endsWith('left') ? 'start' : p.endsWith('right') ? 'end' : 'center';
	const free = flex(fallback ?? 'center').replace('flex-', '');
	// Une couche qui remplit la pile sur un axe s'y étire.
	const s = [`place-self: ${n.height === 'fill' ? 'stretch' : p ? v : free} ${n.width === 'fill' ? 'stretch' : p ? h : free}`];
	if (Array.isArray(n.offset)) s.push(`transform: translate(${Number(n.offset[0])}px, ${Number(n.offset[1])}px)`);
	return s.join('; ');
}

const px = (v: unknown) => (v === 'fill' ? '100%' : typeof v === 'number' ? `${v}px` : undefined);

/** Le style des propriétés communes à toutes les briques. */
export function frame(look: Look, n: WidgetNode, fallback: { width?: string; height?: string } = {}): string {
	const s: string[] = [];
	if (typeof n.padding === 'number') s.push(`padding: ${n.padding}px`);
	else if (Array.isArray(n.padding)) s.push(`padding: ${Number(n.padding[0])}px ${Number(n.padding[1])}px`);
	const bg = fillStyle(look, n.background);
	if (bg) s.push(`background: ${bg}`);
	if (n.radius === 'full') s.push('border-radius: 9999px');
	else if (typeof n.radius === 'number') s.push(`border-radius: ${n.radius}px`);
	const w = px(n.width) ?? fallback.width;
	const h = px(n.height) ?? fallback.height;
	if (w) s.push(`width: ${w}`, 'flex-shrink: 0');
	if (h) s.push(`height: ${h}`);
	if (typeof n.grow === 'number') s.push(`flex-grow: ${n.grow}`, 'flex-basis: 0');
	if (typeof n.opacity === 'number') s.push(`opacity: ${n.opacity}`);
	if (n.border !== undefined) s.push(`border: 1px solid ${color(look, n.border)}`);
	if (typeof n.align_self === 'string') s.push(`align-self: ${flex(n.align_self)}`);
	if (bg || n.radius !== undefined) s.push('overflow: hidden');
	return s.join('; ');
}

/** start/end en valeurs de flexbox. */
export function flex(v: unknown): string {
	if (v === 'start') return 'flex-start';
	if (v === 'end') return 'flex-end';
	if (v === 'between') return 'space-between';
	return v === 'center' || v === 'stretch' || v === 'baseline' ? v : 'flex-start';
}

export const WEIGHTS: Record<string, number> = { regular: 400, medium: 500, semibold: 600, bold: 700 };

/** Le texte d'une brique `time` à l'instant `now`. */
export function time(at: number, style: unknown, now: number): string {
	const d = new Date(at);
	if (style === 'clock') return d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	if (style === 'date') return d.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' });
	const gap = at - now;
	if (style === 'relative') {
		const m = Math.round(Math.abs(gap) / 60000);
		const what =
			m < 1 ? 'now' : m < 60 ? `${m} min` : m < 60 * 24 ? `${Math.round(m / 60)} h` : `${Math.round(m / 1440)} d`;
		if (what === 'now') return 'now';
		return gap < 0 ? `${what} ago` : `in ${what}`;
	}
	// countdown
	if (gap <= 0) return '0:00';
	const s = Math.floor(gap / 1000);
	const j = Math.floor(s / 86400);
	const h = Math.floor((s % 86400) / 3600);
	const min = Math.floor((s % 3600) / 60);
	if (j > 0) return `${j}d ${h}h`;
	if (h > 0) return `${h}h ${String(min).padStart(2, '0')}m`;
	return `${min}:${String(s % 60).padStart(2, '0')}`;
}

/** Vrai si l'arbre a une heure vivante qui change à la seconde (un compte à
 *  rebours de moins d'une heure) ; sinon la minute suffit. */
export function second(n: WidgetNode | undefined, now: number): boolean {
	if (!n) return false;
	if (n.type === 'time' && (n.style ?? 'countdown') === 'countdown') {
		const gap = (n.at as number) - now;
		if (gap > 0 && gap < 3600_000) return true;
	}
	return (n.children ?? []).some((c) => second(c, now));
}

/** Vrai si l'arbre a une heure vivante. */
export function live(n: WidgetNode | undefined): boolean {
	if (!n) return false;
	return n.type === 'time' || (n.children ?? []).some(live);
}

/** La vue à dessiner pour une taille : la sienne, sinon `view`, sinon la
 *  plus proche des autres tailles. */
export function viewFor(
	card: { view?: WidgetNode; views?: Partial<Record<WidgetSize, WidgetNode>> } | null | undefined,
	size: WidgetSize
): WidgetNode | undefined {
	if (!card) return undefined;
	const v = card.views ?? {};
	const order: WidgetSize[] = size === 'S' ? ['M', 'L'] : size === 'M' ? ['L', 'S'] : ['M', 'S'];
	return v[size] ?? card.view ?? v[order[0]] ?? v[order[1]];
}

type CardView = import('#lib/hubs.js').PreviewCard;

/** La carte à montrer à l'instant `now` : la carte, puis chaque entrée
 *  passée de sa `timeline`, dans l'ordre. */
export function cardFor(card: CardView | null | undefined, now: number): CardView | null {
	if (!card) return null;
	const past = (card.timeline ?? []).filter((e) => e.at <= now);
	if (past.length === 0) return card;
	const c: CardView = { ...card };
	for (const e of past) {
		const { at: _at, ...fields } = e;
		// Une entrée qui donne `view` remplace aussi les vues par taille
		// héritées (sinon elle ne se verrait pas).
		if (fields.view) delete c.views;
		Object.assign(c, fields);
	}
	return c;
}

/** La prochaine heure où la carte change d'elle-même (entrée de la
 *  timeline, péremption), ou null. */
export function nextChange(card: CardView | null | undefined, now: number): number | null {
	if (!card) return null;
	const hours = [...(card.timeline ?? []).map((e) => e.at), card.expires_ms ?? 0].filter((t) => t > now);
	return hours.length ? Math.min(...hours) : null;
}
