// The overview of a hub as the core composed it (crates/hubio-core/src/board.rs):
// tiles with what they show, Hubio's brief, or a few facts without it.

import { call, type HubBlock, type PreviewCard } from './hubs.js';

export interface BoardStep {
	nth: number;
	text: string;
	part?: string;
	late?: boolean;
	by_ms?: number;
}
export interface StepsData {
	done: number;
	all: number;
	late: number;
	next: BoardStep[];
}
export interface FiguresData {
	planned?: number;
	spent?: number;
	cap?: number;
	limit?: number | null;
	over?: number | null;
	unit: string;
	parts: { label: string; planned?: number; spent?: number }[];
	lines: number;
}
export type Tone = 'good' | 'waiting' | 'late' | 'bad' | 'plain';
export interface StatesData {
	about: string;
	all: number;
	/** The currency of the amounts, when the table has some. */
	unit?: string;
	states: { name: string; tone: Tone; count: number; people?: number; amount?: number; who: string[] }[];
}
/** Prices to choose among, the lowest first. */
export interface OffersData {
	unit: string;
	prices: { name: string; price: number; also?: string }[];
	/** What a doc of the hub says there is to spend. */
	limit?: number;
	limit_from?: string;
}
/** A figure a table follows, day after day. */
export interface TrendData {
	about: string;
	unit: string;
	last: number;
	/** The day of the last one, as the table says it. */
	on: string;
	since: string;
	change: number;
	points: { at: string; n: number }[];
}
export interface BoardDay {
	id: string;
	title: string;
	at_ms: number;
	all_day: boolean;
	event: boolean;
	days: number;
}
/** Something a doc of the hub says is to be done by a day. */
export interface PromiseData extends BoardDay {
	/** The doc that says it. */
	path: string;
}
export interface NextData {
	/** With a `path`: the hub has no date of its own, its first promise is. */
	day?: BoardDay | PromiseData | null;
	promises: PromiseData[];
	late: number;
	then: BoardDay[];
	/** What the lists of the hub want done before the day. */
	marks: { name: string; left: number; by_ms: number }[];
}
export interface CardData {
	/** The connected agent that made it; none: Hubio. */
	by?: string | null;
	name: string;
	card: PreviewCard;
}

export interface BoardTile {
	id: string;
	block: HubBlock;
	why: string;
	data: unknown;
	/** In an overview the user arranged: it has nothing to show now. */
	empty: boolean;
}

export interface Board {
	hub: string;
	/** Who composed it: the user, Hubio, or the system while Hubio hasn't. */
	mode: 'you' | 'hubio' | 'auto';
	/** "Let Hubio compose the overview of my hubs" is off. */
	off: boolean;
	/** Hubio is at it. */
	working: boolean;
	/** The model's limit was reached a moment ago: Hubio writes again later. */
	rests?: boolean;
	undo: boolean;
	/** Hubio composes from the names alone: what the files say stays here. */
	names_only: boolean;
	/** The user let it read them, for this hub. */
	reads: boolean;
	brief: { headline: string; points: string[]; at_ms: number; /** The connected agent that wrote it; none: Hubio. */ by?: string | null } | null;
	glance: { text: string; tone: 'plain' | 'soon' | 'bad'; tile: string }[];
	tiles: BoardTile[];
	hidden: { id: string; name: string }[];
}

/** A hub in one look (`hub_glances`), the most pressing first. */
export interface HubGlance {
	/** A mark for what is to be done first: another once it is done. */
	key?: string | null;
	hub: string;
	name: string;
	day: { title: string; days: number; at_ms: number; event: boolean } | null;
	steps: { done: number; all: number } | null;
	/** What is to be done first. */
	first: { text: string; path: string; late: boolean; by_ms?: number | null } | null;
	/** Who hasn't answered yet. */
	call: string[];
	glance: Board['glance'];
}

export type BoardAction = 'hide' | 'show' | 'compose' | 'undo' | 'off' | 'on' | 'tell' | 'untell';

export const board = {
	get: (id: string) => call<Board>('hub_board', { id }),
	glances: () => call<{ hubs: HubGlance[] }>('hub_glances').then((r) => r.hubs),
	/** Something a doc promises: done (`hide`), or into the agenda for that day. */
	putAway: (id: string, promise: string, action: 'hide' | 'remind') => call<{ item: string | null }>('hub_board_act', { id, action, tile: promise }),
	act: (id: string, action: BoardAction, tile?: string) =>
		call<Board>('hub_board_act', { id, action, ...(tile ? { tile } : {}) })
};

/** 2630 and "€": "2 630 €"; with "$": "$2,630" (the same as the core). */
export function money(n: number, unit: string): string {
	const before = '$£¥'.includes(unit) && unit !== '';
	const cents = Math.round(Math.abs(n) * 100);
	const whole = String(Math.floor(cents / 100)).replace(/\B(?=(\d{3})+$)/g, before ? ',' : '\u00a0');
	const rest = cents % 100 ? (before ? '.' : ',') + String(cents % 100).padStart(2, '0') : '';
	const sign = n < 0 && cents ? '-' : '';
	return before ? `${sign}${unit}${whole}${rest}` : `${sign}${whole}${rest}${unit ? '\u00a0' + unit : ''}`;
}

/** The words of a line of Markdown. */
export const plainWords = (text: string) =>
	text.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/\*\*|__|`/g, '');
