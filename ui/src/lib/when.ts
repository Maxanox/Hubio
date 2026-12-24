// Reads a line such as "call mum tomorrow at 5pm" or "déjeuner avec Sam
// vendredi à midi": what, when, and how often. Everything is on the
// machine's clock. What it does not understand stays in the title, and the
// line is always shown back before it is kept.
import type { AgendaKind, AgendaRepeat } from './core.js';

export interface Reading {
	title: string;
	/** An event if it has an end or sounds planned with someone; else something to do. */
	kind: Exclude<AgendaKind, 'routine'>;
	at: Date | null;
	allDay: boolean;
	end: Date | null;
	repeat: AgendaRepeat | null;
	/** "remind me to…": asked in so many words. */
	asked: boolean;
}

/** A word on its own, accents included (`\b` stops at them). */
const word = (source: string) => new RegExp(`(?<![\\p{L}\\p{N}])(?:${source})(?![\\p{L}\\p{N}])`, 'iu');

const DAYS = [
	['sunday', 'sun', 'dimanche'],
	['monday', 'mon', 'lundi'],
	['tuesday', 'tue', 'tues', 'mardi'],
	['wednesday', 'wed', 'mercredi'],
	['thursday', 'thu', 'thur', 'thurs', 'jeudi'],
	['friday', 'fri', 'vendredi'],
	['saturday', 'sat', 'samedi']
];
const MONTHS = [
	['january', 'jan', 'janvier'],
	['february', 'feb', 'février', 'fevrier'],
	['march', 'mar', 'mars'],
	['april', 'apr', 'avril'],
	['may', 'mai'],
	['june', 'jun', 'juin'],
	['july', 'jul', 'juillet'],
	['august', 'aug', 'août', 'aout'],
	['september', 'sep', 'sept', 'septembre'],
	['october', 'oct', 'octobre'],
	['november', 'nov', 'novembre'],
	['december', 'dec', 'décembre', 'decembre']
];
/** Short names ("sat", "mar") are too common alone: they need "on" or a number. */
const LONG = (names: string[]) => names.filter((n) => n.length > 3 || n === 'may' || n === 'mai');
const DAY = DAYS.map(LONG).flat().join('|');
const SHORT_DAY = DAYS.flat().join('|');
const MONTH = MONTHS.flat().sort((a, b) => b.length - a.length).join('|');
const indexIn = (table: string[][], name: string) => table.findIndex((names) => names.includes(name.toLowerCase()));

const ASKED =
	/^\s*(?:(?:please\s+)?remind me(?:\s+(?:to|about|of|that))?|reminder\s*:?|(?:don'?t|do not) (?:let me )?forget(?:\s+to)?|remember to|to-?do\s*:?|rappelle[- ]moi(?:\s+(?:de|que))?|rappel\s*:|n'oublie pas(?:\s+de)?|pense à)(?=[\s:]|$)\s*/iu;
/** "rappelle-moi d'appeler": the elision sticks to the verb. */
const ASKED_ELIDED = /^\s*(?:rappelle[- ]moi|n'oublie pas) d['’]\s*/iu;
const PLANNED = word(
	"meeting|appointment|lunch|dinner|breakfast|brunch|drinks|exam|interview|flight|train|concert|party|wedding|birthday|class|lecture|visit|match|call with|coffee with|réunion|rdv|rendez-vous|déjeuner|dîner|examen|entretien|vol|soirée|mariage|anniversaire|cours|visite|café avec"
);

const HOUR = '(\\d{1,2})(?:(?::|h)(\\d{2})|h)?\\s*(am|pm|a\\.m\\.|p\\.m\\.)?';

interface Clock {
	h: number;
	m: number;
}
function clock(h?: string, m?: string, half?: string, loose = false): Clock | null {
	if (h === undefined) return null;
	let hour = Number(h);
	const minute = Number(m ?? 0);
	const p = half?.[0]?.toLowerCase();
	if (minute > 59 || hour > 24 || (p && (hour > 12 || hour === 0))) return null;
	if (p === 'p' && hour < 12) hour += 12;
	else if (p === 'a' && hour === 12) hour = 0;
	// "at 5" and "at 5:30" are the afternoon; "at 7:30", "à 5h" and "at 05:00"
	// are what they say.
	else if (!p && loose && hour >= 1 && hour <= (m === undefined ? 7 : 5)) hour += 12;
	return { h: hour % 24, m: minute };
}

/** An hour that leaves a doubt: no "am", no "h", no zero in front. */
const doubtful = (written: string) => /^\d(?::\d{2})?$/.test(written);

const MOMENTS: [RegExp, Clock][] = [
	[word('at noon|noon|at midday|midday|à midi|midi'), { h: 12, m: 0 }],
	[word('at midnight|midnight|à minuit|minuit'), { h: 0, m: 0 }],
	[word('in the morning|this morning|morning|ce matin|le matin|matin'), { h: 9, m: 0 }],
	[word("in the afternoon|this afternoon|afternoon|cet après-midi|l'après-midi|après-midi"), { h: 14, m: 0 }],
	[word('in the evening|this evening|evening|tonight|ce soir|le soir|soir'), { h: 19, m: 0 }]
];

const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
const plusDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
const at = (d: Date, c: Clock) => new Date(d.getFullYear(), d.getMonth(), d.getDate(), c.h, c.m);

/** The same day some months later, or the last day of a shorter month. */
export function plusMonths(d: Date, n: number): Date {
	const month = new Date(d.getFullYear(), d.getMonth() + n, 1);
	const last = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
	return new Date(month.getFullYear(), month.getMonth(), Math.min(d.getDate(), last));
}

export function readWhen(input: string, now = new Date()): Reading {
	let text = ` ${input.trim()} `;
	const asked = ASKED.test(text) || ASKED_ELIDED.test(text);
	text = ASKED_ELIDED.test(text) ? text.replace(ASKED_ELIDED, ' ') : text.replace(ASKED, ' ');

	/** Takes what `re` finds out of the text. */
	const take = (re: RegExp): RegExpExecArray | null => {
		const m = re.exec(text);
		if (m) text = `${text.slice(0, m.index)} ${text.slice(m.index + m[0].length)}`;
		return m;
	};
	const today = midnight(now);
	let day: Date | null = null;
	let time: Clock | null = null;
	let until: Clock | null = null;
	let exact: Date | null = null;
	let repeat: AgendaRepeat | null = null;
	let m: RegExpExecArray | null;
	const nextDay = (index: number, atLeast = 0) => plusDays(today, (index - today.getDay() + 7) % 7 || atLeast);
	let sameDay = false;
	/** The last of several days. */
	let lastDay = null as Date | null;

	// ---- How often
	if ((m = take(word(`(?:every|each|chaque|tous les|toutes les)\\s+(${DAY})s?|on (${DAY})s`)))) {
		const name = (m[1] ?? m[2]).toLowerCase();
		repeat = 'weekly';
		day = nextDay(indexIn(DAYS, name));
		sameDay = true;
	} else if (take(word('every weekday|on weekdays|weekdays|every working day|en semaine|chaque jour ouvré'))) repeat = 'weekdays';
	else if ((m = take(word('(?:every|each) (morning|evening|afternoon|night)|(?:chaque|tous les) (matin|soir)s?')))) {
		repeat = 'daily';
		const part = (m[1] ?? m[2]).toLowerCase();
		time = { h: part === 'morning' || part === 'matin' ? 8 : part === 'afternoon' ? 14 : part === 'night' ? 21 : 19, m: 0 };
	} else if (take(word('every day|each day|daily|chaque jour|tous les jours'))) repeat = 'daily';
	else if (take(word('every week|each week|weekly|chaque semaine|toutes les semaines'))) repeat = 'weekly';
	else if (take(word('every month|each month|monthly|chaque mois|tous les mois'))) repeat = 'monthly';
	else if (take(word('every year|each year|yearly|chaque année|tous les ans'))) repeat = 'yearly';

	// ---- In a while
	if ((m = take(word('(?:in|dans)\\s+(\\d+|an?|une?|half an?|une demi)[ -]?(min|mins|minutes?|h|hours?|heures?|days?|jours?|weeks?|semaines?|months?|mois)')))) {
		const n = /half|demi/i.test(m[1]) ? 0.5 : /^\d/.test(m[1]) ? Number(m[1]) : 1;
		const unit = m[2].toLowerCase();
		if (unit.startsWith('min')) exact = new Date(now.getTime() + n * 60_000);
		else if (unit.startsWith('h')) exact = new Date(now.getTime() + n * 3_600_000);
		else if (unit.startsWith('d') || unit.startsWith('j')) day = plusDays(today, n);
		else if (unit.startsWith('w') || unit.startsWith('s')) day = plusDays(today, n * 7);
		else day = plusMonths(today, n);
	}

	// ---- Which day
	if (!day && !exact) {
		const dated = (y: string | undefined, month: number, d: number): Date | null => {
			const year = y ? (y.length === 2 ? 2000 + Number(y) : Number(y)) : today.getFullYear();
			const found = new Date(year, month, d);
			if (found.getMonth() !== month || found.getDate() !== d) return null;
			return !y && found < today ? new Date(year + 1, month, d) : found;
		};
		const before = text;
		// "Monday 28 December": the date says it all.
		const lead = `(?:(?:on |le |this )?(?:${SHORT_DAY}),? )?(?:on |le )?`;
		const ORD = '(?:st|nd|rd|th|er)?';
		const TO = '\\s*(?:-|–|to(?: the)?|until|till|through|au|à|jusqu\'au)\\s*';
		const FROM = '(?:from |from the |on |du |le )?(?:the )?';
		/** Several days: the last one is the next there is, the first before it. */
		const days = (m1: string, d1: string, m2: string, d2: string, year?: string) => {
			const last = dated(year, indexIn(MONTHS, m2), Number(d2));
			if (!last) return;
			let first = new Date(last.getFullYear(), indexIn(MONTHS, m1), Number(d1));
			if (first > last) first = new Date(last.getFullYear() - 1, indexIn(MONTHS, m1), Number(d1));
			if (first.getDate() !== Number(d1) || first >= last) return;
			day = first;
			lastDay = last;
		};
		if ((m = take(word(`${FROM}(\\d{1,2})${ORD} (${MONTH})\\.?${TO}(\\d{1,2})${ORD}(?: of)? (${MONTH})\\.?(?:,? (\\d{4}))?`)))) days(m[2], m[1], m[4], m[3], m[5]);
		else if ((m = take(word(`${FROM}(\\d{1,2})${ORD}${TO}(\\d{1,2})${ORD}(?: of)? (${MONTH})\\.?(?:,? (\\d{4}))?`)))) days(m[3], m[1], m[3], m[2], m[4]);
		else if ((m = take(word(`${FROM}(${MONTH})\\.? (\\d{1,2})${ORD}${TO}(${MONTH})\\.? (\\d{1,2})${ORD}(?:,? (\\d{4}))?`)))) days(m[1], m[2], m[3], m[4], m[5]);
		else if ((m = take(word(`${FROM}(${MONTH})\\.? (\\d{1,2})${ORD}${TO}(\\d{1,2})${ORD}(?!\\s*(?:[:h/]|am|pm|a\\.m|p\\.m))(?:,? (\\d{4}))?`)))) days(m[1], m[2], m[1], m[3], m[4]);
		else if ((m = take(word(`(?:from |de |du )(${DAY}) (?:to|until|till|through|à|au) (${DAY})`)))) {
			const first = nextDay(indexIn(DAYS, m[1]));
			day = first;
			lastDay = plusDays(first, (indexIn(DAYS, m[2]) - first.getDay() + 7) % 7 || 7);
		} else if ((m = take(word(`${lead}(\\d{4})-(\\d{2})-(\\d{2})`)))) day = dated(m[1], Number(m[2]) - 1, Number(m[3]));
		else if ((m = take(word(`${lead}(?:the )?(\\d{1,2})(?:st|nd|rd|th|er)?(?: of)? (${MONTH})\\.?(?:,? (\\d{4}))?`))))
			day = dated(m[3], indexIn(MONTHS, m[2]), Number(m[1]));
		else if ((m = take(word(`${lead}(${MONTH})\\.? (\\d{1,2})(?:st|nd|rd|th)?(?:,? (\\d{4}))?`))))
			day = dated(m[3], indexIn(MONTHS, m[1]), Number(m[2]));
		// "1/2 lb of butter" is a half, "on 1/2" is a day.
		else if ((m = take(word(`(?!(?:1/[2348]|2/3|3/4) \\p{L})${lead}(\\d{1,2})/(\\d{1,2})(?:/(\\d{4}|\\d{2}))?`))))
			day = dated(m[3], Number(m[2]) - 1, Number(m[1]));
		else if ((m = take(word(`(?:on |le |this |next )?(${DAY}),? (the |le )?(\\d{1,2})(st|nd|rd|th|er)?(?!\\s*(?:[:h]|am|pm|a\\.m|p\\.m|-|–|to |à ))`)))) {
			// "Friday the 13th": the next one there is; a bare number, if it is near.
			const [index, n] = [indexIn(DAYS, m[1]), Number(m[3])];
			for (let i = 0; i <= (m[2] || m[4] ? 14 : 1) && !day; i++) {
				const d = new Date(today.getFullYear(), today.getMonth() + i, n);
				if (d.getDate() === n && d.getDay() === index && d >= today) day = d;
			}
			if (!day) {
				text = before;
				if ((m = take(word(`(?:on |le |this |next )?(${DAY})`)))) day = nextDay(index);
				sameDay = true;
			}
		}
		else if ((m = take(word('on the (\\d{1,2})(?:st|nd|rd|th)')))) {
			const d = Number(m[1]);
			const month = today.getMonth() + (d < today.getDate() ? 1 : 0);
			const found = new Date(today.getFullYear(), month, d);
			day = found.getDate() === d ? found : null;
		} else if (take(word('(?:the )?day after tomorrow|après-demain'))) day = plusDays(today, 2);
		else if (take(word('tomorrow|tmrw|demain'))) day = plusDays(today, 1);
		else if (take(word("today|aujourd['’]hui"))) day = today;
		else if (take(word('next week|la semaine prochaine|semaine prochaine'))) day = nextDay(1, 7);
		else if (take(word('next month|le mois prochain|mois prochain'))) day = new Date(today.getFullYear(), today.getMonth() + 1, 1);
		else if (take(word('(?:this |at the |on the )?weekend|ce week-?end'))) day = nextDay(6);
		else if ((m = take(word(`(?:next |on |this |by |le |ce )?(${DAY})(?: prochain)?`)) ?? take(word(`(?:next|on|this|by) (${SHORT_DAY})`)))) {
			day = nextDay(indexIn(DAYS, m[1]));
			sameDay = true;
		}
		// A date that does not exist: left as it was written.
		if (!day) text = before;
	}

	// ---- What time
	if (!exact) {
		if (
			(m = take(word(`(?:from |de )${HOUR}\\s*(?:to|until|till|-|–|à)\\s*${HOUR}`))) ??
			(m = take(new RegExp(`(?<![\\p{L}\\p{N}/-])(\\d{1,2})(?::|h)(\\d{2})()\\s*(?:-|–|to|à)\\s*(\\d{1,2})(?::|h)(\\d{2})()(?![\\p{L}\\p{N}/-])`, 'iu'))) ??
			(m = take(new RegExp(`(?<![\\p{L}\\p{N}/-])(\\d{1,2})()()\\s*(?:-|–|to)\\s*(\\d{1,2})()\\s*(am|pm)(?![\\p{L}\\p{N}])`, 'iu'))) ??
			// "1pm-2pm", "9h-10h30": both say they are hours.
			(m = take(/(?<![\p{L}\p{N}/-])(\d{1,2})(?::(\d{2}))?\s*(am|pm)\s*(?:-|–|to|until)\s*(\d{1,2})(?::(\d{2}))?\s*(am|pm)(?![\p{L}\p{N}])/iu)) ??
			(m = take(/(?<![\p{L}\p{N}/-])(\d{1,2})h(\d{2})?()\s*(?:-|–|à)\s*(\d{1,2})h(\d{2})?()(?![\p{L}\p{N}])/iu))
		) {
			// "from 2 to 4pm": both in the afternoon.
			const literal = /\dh|(?<!\d)0\d/i.test(m[0]);
			until = clock(m[4], m[5] || undefined, m[6] || undefined);
			time = clock(m[1], m[2] || undefined, m[3] || m[6] || undefined, !literal);
			const minutes = (c: Clock) => c.h * 60 + c.m;
			if (time && until && m[6] && !m[3] && time.h > until.h) time = clock(m[1], m[2] || undefined, 'am');
			// "from 9 to 5": the first 5 there is after 9.
			if (time && until && !m[6] && !literal && until.h < 12 && minutes(until) <= minutes(time) && minutes(until) + 720 > minutes(time))
				until = { ...until, h: until.h + 12 };
		} else if ((m = take(word(`(?:at|à|by|vers|@)\\s*${HOUR}`)) ?? take(/(?<!\S)@\s*(\d{1,2})(?:(?::|h)(\d{2})|h)?\s*(am|pm)?(?![\p{L}\p{N}])/iu)))
			time = clock(m[1], m[2], m[3], doubtful(m[0].replace(/[^\d:h]/giu, '')));
		else if ((m = take(/(?<![\p{L}\p{N}/:.-])(\d{1,2})(?::(\d{2}))?\s*(am|pm|a\.m\.|p\.m\.)(?![\p{L}\p{N}])/iu))) time = clock(m[1], m[2], m[3]);
		else if ((m = take(/(?<![\p{L}\p{N}/:.-])(\d{1,2})(?::|h)(\d{2})(?![\p{L}\p{N}:/])/iu))) time = clock(m[1], m[2]);
		else if ((m = take(/(?<![\p{L}\p{N}/:.-])(\d{1,2})h(?![\p{L}\p{N}]|\s+(?:of|de|d['’]))/iu))) time = clock(m[1]);
		// "tomorrow morning", "tonight"; "tonight at 8" is 20:00.
		for (const [re, moment] of MOMENTS) {
			const part = re.exec(text);
			if (!part) continue;
			// "Morning run" alone is a title, not a time.
			const alone = !/^(?:at|à|in|this|ce|cet|le|l'|tonight|noon|midday|midnight|midi|minuit)/i.test(part[0]);
			if (alone && !day) continue;
			take(re);
			if (!day && /tonight|this|^ce/i.test(part[0])) day = today;
			if (!time) time = moment;
			else if (moment.h === 19 && time.h >= 1 && time.h < 12) time = { ...time, h: time.h + 12 };
			else if (moment.h === 9 && time.h > 12) time = { ...time, h: time.h - 12 };
			break;
		}
	}

	// ---- Together
	let start: Date | null = exact;
	let allDay = false;
	if (!start && time) {
		const fixed = day !== null;
		start = at(day ?? today, time);
		// An hour already gone, with no day given: the next time it comes.
		if (start <= now && !fixed) start = at(plusDays(today, 1), time);
		else if (start <= now && sameDay) start = at(plusDays(day!, 7), time);
		if (repeat === 'weekdays') while (start.getDay() % 6 === 0) start = at(plusDays(start, 1), time);
	} else if (!start && (day || repeat)) {
		start = day ?? today;
		if (sameDay && !repeat && start.getTime() === today.getTime()) start = plusDays(start, 7);
		if (repeat === 'weekdays') while (start.getDay() % 6 === 0) start = plusDays(start, 1);
		allDay = true;
	}
	let end: Date | null = null;
	if (start && until && !allDay) {
		end = at(start, until);
		if (end <= start) end = at(plusDays(start, 1), until);
	} else if (allDay && lastDay) end = plusDays(lastDay, 1);

	const title = text
		.replace(/\s+/g, ' ')
		.trim()
		// What led to a date that is gone.
		.replace(/(?:\s+(?:on|at|by|le|à|for|pour|de|du|from|the))+$/iu, '')
		.replace(/^[\s,;:–-]+|[\s,;:–-]+$/gu, '')
		.trim();
	return {
		title: title.charAt(0).toUpperCase() + title.slice(1),
		kind: start && !asked && (end || PLANNED.test(title)) ? 'event' : 'todo',
		at: start,
		allDay,
		end,
		repeat,
		asked
	};
}
