// Les widgets vus de l'interface : la vue d'un widget est un arbre de
// briques (JSON) que le cœur a vérifié (crates/hubio-core/src/widget.rs) et
// que Brick.svelte dessine. Ici : les types, les couleurs et les formats.
// Voir docs/widgets.md.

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
const JETONS: Record<string, string> = {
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

/** Une couleur pleine en CSS (un dégradé donne sa première couleur). */
// Le cœur a vérifié les couleurs ; ici, seule une couleur connue va dans
// un style (jeton ou #hex), jamais une chaîne quelconque.
const HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
export function couleur(p: unknown, defaut = JETONS.text): string {
	if (typeof p === 'string') return JETONS[p] ?? (HEX.test(p) ? p : defaut);
	if (p && typeof p === 'object' && Array.isArray((p as { linear?: unknown }).linear))
		return couleur((p as { linear: string[] }).linear[0], defaut);
	return defaut;
}

/** Un remplissage en CSS (`background`). */
export function remplissage(p: unknown): string | undefined {
	if (p === undefined) return undefined;
	if (p && typeof p === 'object' && Array.isArray((p as { linear?: unknown }).linear)) {
		const g = p as { linear: string[]; angle?: number };
		const angle = Number.isFinite(g.angle) ? g.angle : 180;
		return `linear-gradient(${angle}deg, ${g.linear.map((c) => couleur(c)).join(', ')})`;
	}
	return couleur(p);
}

const px = (v: unknown) => (v === 'fill' ? '100%' : typeof v === 'number' ? `${v}px` : undefined);

/** Le style des propriétés communes à toutes les briques. */
export function cadre(n: WidgetNode, defaut: { width?: string; height?: string } = {}): string {
	const s: string[] = [];
	if (typeof n.padding === 'number') s.push(`padding: ${n.padding}px`);
	const bg = remplissage(n.background);
	if (bg) s.push(`background: ${bg}`);
	if (n.radius === 'full') s.push('border-radius: 9999px');
	else if (typeof n.radius === 'number') s.push(`border-radius: ${n.radius}px`);
	const w = px(n.width) ?? defaut.width;
	const h = px(n.height) ?? defaut.height;
	if (w) s.push(`width: ${w}`, 'flex-shrink: 0');
	if (h) s.push(`height: ${h}`);
	if (typeof n.grow === 'number') s.push(`flex-grow: ${n.grow}`, 'flex-basis: 0');
	if (typeof n.opacity === 'number') s.push(`opacity: ${n.opacity}`);
	if (n.border !== undefined) s.push(`border: 1px solid ${couleur(n.border)}`);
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

export const GRAISSES: Record<string, number> = { regular: 400, medium: 500, semibold: 600, bold: 700 };

/** Le texte d'une brique `time` à l'instant `now`. */
export function heure(at: number, style: unknown, now: number): string {
	const d = new Date(at);
	if (style === 'clock') return d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	if (style === 'date') return d.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' });
	const ecart = at - now;
	if (style === 'relative') {
		const m = Math.round(Math.abs(ecart) / 60000);
		const quoi =
			m < 1 ? 'now' : m < 60 ? `${m} min` : m < 60 * 24 ? `${Math.round(m / 60)} h` : `${Math.round(m / 1440)} d`;
		if (quoi === 'now') return 'now';
		return ecart < 0 ? `${quoi} ago` : `in ${quoi}`;
	}
	// countdown
	if (ecart <= 0) return '0:00';
	const s = Math.floor(ecart / 1000);
	const j = Math.floor(s / 86400);
	const h = Math.floor((s % 86400) / 3600);
	const min = Math.floor((s % 3600) / 60);
	if (j > 0) return `${j}d ${h}h`;
	if (h > 0) return `${h}h ${String(min).padStart(2, '0')}m`;
	return `${min}:${String(s % 60).padStart(2, '0')}`;
}

/** Vrai si l'arbre a une heure vivante qui change à la seconde (un compte à
 *  rebours de moins d'une heure) ; sinon la minute suffit. */
export function seconde(n: WidgetNode | undefined, now: number): boolean {
	if (!n) return false;
	if (n.type === 'time' && (n.style ?? 'countdown') === 'countdown') {
		const ecart = (n.at as number) - now;
		if (ecart > 0 && ecart < 3600_000) return true;
	}
	return (n.children ?? []).some((c) => seconde(c, now));
}

/** Vrai si l'arbre a une heure vivante. */
export function vivant(n: WidgetNode | undefined): boolean {
	if (!n) return false;
	return n.type === 'time' || (n.children ?? []).some(vivant);
}

/** La vue à dessiner pour une taille : la sienne, sinon `view`, sinon la
 *  plus proche des autres tailles. */
export function vuePour(
	card: { view?: WidgetNode; views?: Partial<Record<WidgetSize, WidgetNode>> } | null | undefined,
	size: WidgetSize
): WidgetNode | undefined {
	if (!card) return undefined;
	const v = card.views ?? {};
	const ordre: WidgetSize[] = size === 'S' ? ['M', 'L'] : size === 'M' ? ['L', 'S'] : ['M', 'S'];
	return v[size] ?? card.view ?? v[ordre[0]] ?? v[ordre[1]];
}

/** Le widget se dessine-t-il en briques (le bloc lui laisse alors tout le cadre) ? */
export function enBriques(card: Parameters<typeof vuePour>[0]): boolean {
	return vuePour(card, 'M') !== undefined;
}

type Carte = import('#lib/hubs.js').PreviewCard;

/** La carte à montrer à l'instant `now` : la carte, puis chaque entrée
 *  passée de sa `timeline`, dans l'ordre. */
export function cartePour(card: Carte | null | undefined, now: number): Carte | null {
	if (!card) return null;
	const passees = (card.timeline ?? []).filter((e) => e.at <= now);
	if (passees.length === 0) return card;
	const c: Carte = { ...card };
	for (const e of passees) {
		const { at: _at, ...champs } = e;
		// Une entrée qui donne `view` remplace aussi les vues par taille
		// héritées (sinon elle ne se verrait pas).
		if (champs.view) delete c.views;
		Object.assign(c, champs);
	}
	return c;
}

/** La prochaine heure où la carte change d'elle-même (entrée de la
 *  timeline, péremption), ou null. */
export function prochainChangement(card: Carte | null | undefined, now: number): number | null {
	if (!card) return null;
	const heures = [...(card.timeline ?? []).map((e) => e.at), card.expires_ms ?? 0].filter((t) => t > now);
	return heures.length ? Math.min(...heures) : null;
}
