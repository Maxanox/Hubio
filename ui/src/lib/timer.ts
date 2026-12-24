// Reads "timer 10 min", "10 minute timer for the pasta" or "minuteur 1h30":
// how long, and what for. Nothing else is one: "timer" alone, or an app
// called Timer, is searched for.

export interface TimerAsked {
	ms: number;
	/** What it is for, if said. */
	title: string;
}

const N = '\\d+(?:[.,]\\d+)?';
const HOURS = `(?:${N}|an?|une)\\s*(?:hours?|hrs?|heures?|h)`;
const MINUTES = `${N}[\\s-]*(?:minutes?|mins?|mn|m)`;
const SECONDS = `${N}\\s*(?:seconds?|secs?|secondes?|s)`;
const AND = '\\s*(?:and|et|,)?\\s*';
/** "1h30", "4:30", "1 h 5 min", "90 s"; a bare number is in minutes. */
const LONG = `(?:\\d{1,2}\\s*h\\s*\\d{1,2}|\\d{1,3}:\\d{2}|${HOURS}(?:${AND}${MINUTES})?(?:${AND}${SECONDS})?|${MINUTES}(?:${AND}${SECONDS})?|${SECONDS})`;
const NAME = '(?:timer|countdown|minuteur|minuterie|compte à rebours)';
const FOR = '(?:for|of|to|pour|de)';

const FIRST = new RegExp(`^(?:(?:set|start|lance|mets|démarre)\\s+)?(?:an?\\s+|une?\\s+)?${NAME}\\s*:?\\s*(?:${FOR}\\s+)?(${LONG}|\\d{1,3})(?![\\p{L}\\p{N}]|[:.,]\\d)\\s*(.*)$`, 'iu');
const LAST = new RegExp(`^(?:(?:set|start)\\s+)?(?:an?\\s+)?(${LONG})[\\s-]+${NAME}(?![\\p{L}\\p{N}])\\s*(.*)$`, 'iu');

const DAY = 24 * 3600_000;

function length(text: string): number {
	const t = text.toLowerCase().replace(/,(?=\d)/g, '.');
	const clock = /^(\d+):(\d{2})$/.exec(t);
	if (clock) return (+clock[1] * 60 + +clock[2]) * 1000;
	const short = /^(\d+)\s*h\s*(\d{1,2})$/.exec(t);
	if (short) return (+short[1] * 60 + +short[2]) * 60_000;
	if (/^\d+$/.test(t)) return +t * 60_000;
	let ms = 0;
	for (const [, n, unit] of t.matchAll(/(\d+(?:\.\d+)?|an?|une)[\s-]*(h|m|s)[a-z]*/g))
		ms += (parseFloat(n) || 1) * { h: 3600_000, m: 60_000, s: 1000 }[unit as 'h' | 'm' | 's'];
	return Math.round(ms);
}

export function readTimer(text: string): TimerAsked | null {
	const found = FIRST.exec(text.trim()) ?? LAST.exec(text.trim());
	if (!found) return null;
	const ms = length(found[1]);
	if (ms < 1000 || ms >= DAY) return null;
	const title = found[2].replace(new RegExp(`^(?:${FOR}\\s|[:-])\\s*`, 'iu'), '').trim();
	return { ms, title: title && title[0].toUpperCase() + title.slice(1) };
}

/** "1 h 30 min", "10 min", "45 s". */
export function lasting(ms: number): string {
	const s = Math.round(ms / 1000);
	const parts = [
		[Math.floor(s / 3600), 'h'],
		[Math.floor((s % 3600) / 60), 'min'],
		[s % 60, 's']
	];
	return parts.filter(([n]) => n).map(([n, unit]) => `${n} ${unit}`).join(' ');
}
