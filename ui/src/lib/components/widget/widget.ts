// Les widgets vus de l'interface : la vue d'un widget est un arbre de
// briques (JSON) que le cœur a vérifié (crates/hubio-core/src/widget.rs) et
// que Brick.svelte dessine. Ici : les types, les couleurs et les formats.
// Voir docs/widgets.md.

import { ink, isLight } from '#lib/palette.svelte.js';

export type WidgetSize = 'S' | 'M' | 'L';

/** Une couleur : un jeton du thème ou `#rrggbb(aa)`. */
export type Paint = string | { linear: string[]; angle?: number };

/** Une brique, telle que le cœur la rend (normalisée). */
export interface WidgetNode {
	type: string;
	children?: WidgetNode[];
	[key: string]: unknown;
}

/** The theme's tokens, in rgb(): Servo draws an SVG without the page's
 *  cascade. The dark ones are those of the core (`TOKENS`), which checked the
 *  contrast with them. */
const DARK: Record<string, string> = {
	text: 'rgb(236, 237, 241)',
	muted: 'rgb(160, 163, 175)',
	faint: 'rgb(112, 115, 128)',
	accent: 'rgb(142, 150, 255)',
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
const LIGHT: Record<string, string> = {
	...DARK,
	bg: 'rgb(245, 245, 248)',
	panel: 'rgb(255, 255, 255)',
	surface: 'rgba(24, 26, 48, 0.04)',
	'surface-strong': 'rgba(24, 26, 48, 0.1)',
	line: 'rgba(24, 26, 48, 0.1)'
};

/** The tokens as the user's theme has them now. */
function themed(): Record<string, string> {
	return {
		...(isLight() ? LIGHT : DARK),
		text: ink.text,
		muted: ink.muted,
		faint: ink.faint,
		accent: ink.accent,
		warn: ink.warn,
		ok: ink.ok,
		danger: ink.danger,
		'on-light': ink.onLight
	};
}

// The core checked the colours; here too, only a known one goes in a style (a
// token or #hex), never any string.
const HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
const linear = (p: unknown) =>
	p && typeof p === 'object' && Array.isArray((p as { linear?: unknown }).linear) ? (p as { linear: string[]; angle?: number }) : null;

/** Whether a widget brings colours of its own: they were chosen, and checked,
 *  on the dark panel. It keeps it, as a picture would, in the light too. */
export function ownColors(n: WidgetNode | undefined): boolean {
	if (!n) return false;
	const own = (p: unknown): boolean => (typeof p === 'string' ? p[0] === '#' || p === 'white' || p === 'black' : !!linear(p));
	return ['color', 'background', 'border', 'track', 'empty', 'fill', 'stroke'].some((k) => own(n[k])) || (n.children ?? []).some(ownColors);
}

/** Turns the colours of a widget into CSS. */
export class Painter {
	#tokens: Record<string, string>;
	constructor(own: boolean) {
		this.#tokens = own ? DARK : themed();
	}
	/** A plain colour (a gradient gives its first one). `fallback`: a token. */
	color(p: unknown, fallback = 'text'): string {
		if (typeof p === 'string') return this.#tokens[p] ?? (HEX.test(p) ? p : this.#tokens[fallback]);
		const g = linear(p);
		return g ? this.color(g.linear[0], fallback) : this.#tokens[fallback];
	}
	/** What fills a shape (`background`). */
	fill(p: unknown, fallback?: string): string | undefined {
		if (p === undefined) return fallback && this.#tokens[fallback];
		const g = linear(p);
		if (!g) return this.color(p);
		const angle = Number.isFinite(g.angle) ? g.angle : 180;
		return `linear-gradient(${angle}deg, ${g.linear.map((c) => this.color(c)).join(', ')})`;
	}
}

const px = (v: unknown) => (v === 'fill' ? '100%' : typeof v === 'number' ? `${v}px` : undefined);

/** Le style des propriétés communes à toutes les briques. */
export function frame(paint: Painter, n: WidgetNode, fallback: { width?: string; height?: string } = {}): string {
	const s: string[] = [];
	if (typeof n.padding === 'number') s.push(`padding: ${n.padding}px`);
	const bg = paint.fill(n.background);
	if (bg) s.push(`background: ${bg}`);
	if (n.radius === 'full') s.push('border-radius: 9999px');
	else if (typeof n.radius === 'number') s.push(`border-radius: ${n.radius}px`);
	const w = px(n.width) ?? fallback.width;
	const h = px(n.height) ?? fallback.height;
	if (w) s.push(`width: ${w}`, 'flex-shrink: 0');
	if (h) s.push(`height: ${h}`);
	if (typeof n.grow === 'number') s.push(`flex-grow: ${n.grow}`, 'flex-basis: 0');
	if (typeof n.opacity === 'number') s.push(`opacity: ${n.opacity}`);
	if (n.border !== undefined) s.push(`border: 1px solid ${paint.color(n.border)}`);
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

/** Le widget se dessine-t-il en briques (le bloc lui laisse alors tout le cadre) ? */
export function inBricks(card: Parameters<typeof viewFor>[0]): boolean {
	return viewFor(card, 'M') !== undefined;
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
