// The agenda as it is shown: sections, days, hours in words. Pure, on the
// machine's clock.
import type { AgendaDraft, AgendaItem, AgendaRepeat } from './core.js';
import type { Reading } from './when.js';

const DAY = 86_400_000;
export const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
export const plusDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
export const sameDay = (a: Date, b: Date) => startOfDay(a).getTime() === startOfDay(b).getTime();
/** Days from `now` to `d`, counted on the calendar. */
const daysTo = (d: Date, now: Date) => Math.round((startOfDay(d).getTime() - startOfDay(now).getTime()) / DAY);

export const hour = (d: Date) => d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });

/** "Today", "Tomorrow", "Friday", "Fri 8 Jan", "8 Jan 2028". */
export function dayName(d: Date, now: Date): string {
	const n = daysTo(d, now);
	if (n === 0) return 'Today';
	if (n === 1) return 'Tomorrow';
	if (n === -1) return 'Yesterday';
	if (n > 1 && n < 7) return d.toLocaleDateString('en-GB', { weekday: 'long' });
	return d.toLocaleDateString(
		'en-GB',
		d.getFullYear() === now.getFullYear() || Math.abs(n) < 180
			? { weekday: 'short', day: 'numeric', month: 'short' }
			: { day: 'numeric', month: 'short', year: 'numeric' }
	);
}

/** "Tomorrow, 17:00", "Friday", "Today, 14:00 – 16:00", "12 – 15 Mar". */
export function whenText(at: Date, allDay: boolean, end: Date | null, now: Date): string {
	const day = dayName(at, now);
	if (allDay) {
		// Whole days end where the next one starts.
		const last = end && plusDays(end, -1);
		if (!last || last <= at) return day;
		const near = Math.abs(daysTo(at, now)) < 7;
		const month = at.getMonth() === last.getMonth() && at.getFullYear() === last.getFullYear();
		return `${month && !near ? at.getDate() : day} – ${dayName(last, now).replace(/^\w{3} (?=\d)/, '')}`;
	}
	if (!end) return `${day}, ${hour(at)}`;
	return `${day}, ${hour(at)} – ${sameDay(at, end) ? '' : `${dayName(end, now)}, `}${hour(end)}`;
}

/** How often, with its day: "Every Monday", "Every month on the 5th". */
export function repeatText(repeat: AgendaRepeat, at: Date): string {
	const nth = (n: number) => `${n}${n % 10 === 1 && n !== 11 ? 'st' : n % 10 === 2 && n !== 12 ? 'nd' : n % 10 === 3 && n !== 13 ? 'rd' : 'th'}`;
	switch (repeat) {
		case 'daily':
			return 'Every day';
		case 'weekdays':
			return 'Monday to Friday';
		case 'weekly':
			return `Every ${at.toLocaleDateString('en-GB', { weekday: 'long' })}`;
		case 'monthly':
			return `Every month on the ${nth(at.getDate())}`;
		case 'yearly':
			return `Every ${at.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}`;
	}
}

export const REPEATS: { id: AgendaRepeat; label: string }[] = [
	{ id: 'daily', label: 'Every day' },
	{ id: 'weekdays', label: 'Monday to Friday' },
	{ id: 'weekly', label: 'Every week' },
	{ id: 'monthly', label: 'Every month' },
	{ id: 'yearly', label: 'Every year' }
];

export const atOf = (i: AgendaDraft) => (i.at_ms === undefined ? null : new Date(i.at_ms));

/** The last day it takes. */
const lastDay = (i: AgendaItem) => (i.end_ms === undefined ? null : new Date(Math.max(i.end_ms - 1, i.at_ms ?? 0)));

/** An event of another calendar that is over. */
const isOver = (i: AgendaItem, now: Date) => !!i.calendar && (i.end_ms ?? 0) <= now.getTime() && (i.at_ms ?? 0) < now.getTime();

/** Days ahead that the list shows of the other calendars; the month has the rest. */
const CALENDAR_DAYS = 30;

/** A todo whose time is past. */
export function isLate(i: AgendaItem, now: Date): boolean {
	const at = atOf(i);
	if (!at || i.kind !== 'todo' || i.done_ms) return false;
	return i.all_day ? startOfDay(at) < startOfDay(now) : at < now;
}

export interface Section {
	id: 'late' | 'today' | 'tomorrow' | 'week' | 'later' | 'someday' | 'done';
	name: string;
	items: AgendaItem[];
}

/** Everything but the routines, in the order it matters. */
export function sections(items: AgendaItem[], now: Date): Section[] {
	const all: Section[] = [
		{ id: 'late', name: 'Late', items: [] },
		{ id: 'today', name: 'Today', items: [] },
		{ id: 'tomorrow', name: 'Tomorrow', items: [] },
		{ id: 'week', name: 'In the next days', items: [] },
		{ id: 'later', name: 'Later', items: [] },
		{ id: 'someday', name: 'No date', items: [] },
		{ id: 'done', name: 'Done', items: [] }
	];
	const into = (id: Section['id'], i: AgendaItem) => all.find((s) => s.id === id)!.items.push(i);
	for (const i of items) {
		if (i.kind === 'routine' || isOver(i, now)) continue;
		const at = atOf(i);
		if (i.done_ms) into('done', i);
		else if (!at) into('someday', i);
		else if (isLate(i, now)) into('late', i);
		else {
			const n = daysTo(at, now);
			if (i.calendar && n > CALENDAR_DAYS) continue;
			into(n <= 0 ? 'today' : n === 1 ? 'tomorrow' : n < 7 ? 'week' : 'later', i);
		}
	}
	for (const s of all)
		s.items.sort((a, b) =>
			s.id === 'done'
				? b.done_ms! - a.done_ms!
				: (a.at_ms ?? 0) - (b.at_ms ?? 0) || Number(!!b.all_day) - Number(!!a.all_day) || b.created_ms - a.created_ms
		);
	return all.filter((s) => s.items.length > 0);
}

/** What is still to come among these, the nearest first and a series once;
 *  then what has no date. */
export function comingUp(items: AgendaItem[], now: Date): AgendaItem[] {
	const seen = new Set<string>();
	return items
		.filter((i) => i.kind !== 'routine' && !i.done_ms && !isOver(i, now))
		.sort((a, b) => (a.at_ms ?? Infinity) - (b.at_ms ?? Infinity) || 0)
		.filter((i) => {
			const same = `${i.calendar ?? i.id}\n${i.title}`;
			return !seen.has(same) && !!seen.add(same);
		});
}

/** Does it fall on that day? A series falls on each of its days. */
export function fallsOn(i: AgendaItem, day: Date): boolean {
	const at = atOf(i);
	if (!at || i.done_ms) return false;
	if (sameDay(at, day)) return true;
	// What lasts several days is on each.
	const last = lastDay(i);
	if (last && day > at && startOfDay(day) <= startOfDay(last)) return true;
	if (!i.repeat || day < at) return false;
	switch (i.repeat) {
		case 'daily':
			return true;
		case 'weekdays':
			return day.getDay() % 6 !== 0;
		case 'weekly':
			return day.getDay() === at.getDay();
		default: {
			if (i.repeat === 'yearly' && day.getMonth() !== at.getMonth()) return false;
			const last = new Date(day.getFullYear(), day.getMonth() + 1, 0).getDate();
			return day.getDate() === Math.min(i.month_day ?? at.getDate(), last);
		}
	}
}

/** What was read, as the core keeps it. */
export const draftOf = (r: Reading, kind = r.kind): AgendaDraft => ({
	kind,
	title: r.title,
	...(r.at ? { at_ms: r.at.getTime(), all_day: r.allDay } : {}),
	...(r.end && kind === 'event' ? { end_ms: r.end.getTime() } : {}),
	...(r.repeat ? { repeat: r.repeat } : {})
});

/** The fields of an item, without what the core adds: to change one. */
export const draftFrom = (i: AgendaItem): AgendaDraft => ({
	kind: i.kind,
	title: i.title,
	...(i.note ? { note: i.note } : {}),
	...(i.hub ? { hub: i.hub } : {}),
	...(i.at_ms !== undefined ? { at_ms: i.at_ms, all_day: !!i.all_day } : {}),
	...(i.end_ms !== undefined ? { end_ms: i.end_ms } : {}),
	...(i.repeat ? { repeat: i.repeat } : {}),
	...(i.prompt ? { prompt: i.prompt } : {}),
	...(i.cloud ? { cloud: true } : {})
});
