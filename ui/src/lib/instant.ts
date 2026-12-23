// Answers Hubio gives while you type (Super+K), with no model and no network:
// sums, unit conversions, the time somewhere else, dates, colours. Pure and
// on its own, so that `node --test` runs it as is (ui/tests/instant.test.ts).
//
// The rule: answer only when the text can't mean anything else. "2024" is not
// a sum, "5 km" is not a question; "5 km in miles" is.

import { plusMonths } from './when.ts';

export interface Instant {
	kind: 'sum' | 'units' | 'time' | 'date' | 'colour';
	/** The answer, as large text. */
	answer: string;
	/** What was understood ("18 % of 240"). */
	about: string;
	/** What Enter copies. */
	copy: string;
	/** A colour to show. */
	swatch?: string;
}

export function instantAnswer(text: string, now = new Date()): Instant | null {
	const t = text.trim().replace(/\s+/g, ' ').replace(/\s*[=?]\s*$/, '');
	if (!t || t.length > 200) return null;
	return colour(t) ?? timeSomewhere(t, now) ?? dates(t, now) ?? conversion(t) ?? sum(t);
}

// ---- Numbers ----------------------------------------------------------------

/** A number as people type it: `1,234.5`, `1 234,5`, `3,5`. */
function readNumber(s: string): number {
	let t = s.replace(/[\s\u00a0\u202f]/g, '');
	const comma = t.lastIndexOf(',');
	const dot = t.lastIndexOf('.');
	if (comma >= 0 && dot >= 0) {
		// The last one is the decimal mark.
		t = comma > dot ? t.replace(/\./g, '').replace(',', '.') : t.replace(/,/g, '');
	} else if (comma >= 0) {
		// "1,234" and "1,234,567" are thousands, "3,5" and "0,125" decimals.
		t = /^[1-9]\d{0,2}(,\d{3})+$/.test(t) ? t.replace(/,/g, '') : t.replace(',', '.');
	}
	return /^\d*\.?\d+(e[+-]?\d+)?$|^\d+\.$/i.test(t) ? Number(t) : NaN;
}

/** A number to read: up to `digits` significant digits, thin groups. */
export function showNumber(n: number, digits = 10): string {
	if (!Number.isFinite(n)) return '';
	if (n === 0) return '0';
	const size = Math.abs(n);
	if (size >= 1e15 || size < 1e-6) {
		return n.toExponential(6).replace(/\.?0+e/, 'e').replace('e+', 'e');
	}
	const [whole, part] = String(Number(n.toPrecision(digits))).split('.');
	const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
	return part ? `${grouped}.${part}` : grouped;
}

const plain = (n: number, digits = 12) => String(Number(n.toPrecision(digits)));

// ---- Sums -------------------------------------------------------------------

const FUNCTIONS: Record<string, (x: number) => number> = {
	sqrt: Math.sqrt,
	cbrt: Math.cbrt,
	abs: Math.abs,
	round: Math.round,
	floor: Math.floor,
	ceil: Math.ceil,
	exp: Math.exp,
	ln: Math.log,
	log: Math.log10,
	log2: Math.log2,
	sin: Math.sin,
	cos: Math.cos,
	tan: Math.tan,
	asin: Math.asin,
	acos: Math.acos,
	atan: Math.atan
};
const CONSTANTS: Record<string, number> = { pi: Math.PI, π: Math.PI, tau: 2 * Math.PI, e: Math.E };

type Token = { kind: 'number'; value: number } | { kind: 'word' | 'sign'; value: string };

function tokens(s: string): Token[] | null {
	const out: Token[] = [];
	let i = 0;
	while (i < s.length) {
		const rest = s.slice(i);
		const space = /^\s+/.exec(rest);
		if (space) {
			i += space[0].length;
			continue;
		}
		const number = /^(\d{1,3}([ \u00a0\u202f]\d{3})+(?!\d)([.,]\d+)?|[\d.,]*\d(e[+-]?\d+)?)/i.exec(rest);
		if (number) {
			const value = readNumber(number[0]);
			if (Number.isNaN(value)) return null;
			out.push({ kind: 'number', value });
			i += number[0].length;
			continue;
		}
		const word = /^(log2|[a-zπ]+)/i.exec(rest);
		if (word) {
			out.push({ kind: 'word', value: word[0].toLowerCase() });
			i += word[0].length;
			continue;
		}
		if ('+-*/^()%!'.includes(rest[0])) {
			out.push({ kind: 'sign', value: rest[0] });
			i += 1;
			continue;
		}
		return null;
	}
	return out;
}

class Unreadable extends Error {}

/** Precedence climbing: `+ -`, then `* / mod of`, then the unary minus, then
 *  `^`, then `% !` after a value. */
class Sum {
	private at = 0;
	/** What was computed (a lone number is not a sum). */
	done = 0;
	private readonly t: Token[];
	constructor(t: Token[]) {
		this.t = t;
	}

	run(): number {
		const v = this.terms();
		if (this.at !== this.t.length) throw new Unreadable();
		return v;
	}
	private sign(...values: string[]): string | null {
		const n = this.t[this.at];
		if (n && n.kind !== 'number' && values.includes(n.value)) {
			this.at++;
			return n.value;
		}
		return null;
	}
	private terms(): number {
		let left = this.factors();
		for (;;) {
			const s = this.sign('+', '-', 'plus', 'minus');
			if (!s) return left;
			const start = this.at;
			let right = this.factors();
			// "350 + 20%" adds 20 % of 350.
			if (this.percentAlone(start)) right *= left;
			left = s === '+' || s === 'plus' ? left + right : left - right;
			this.done++;
		}
	}
	/** From `start`, there was only `<number> %`. */
	private percentAlone(start: number): boolean {
		const [a, b] = [this.t[start], this.t[start + 1]];
		return this.at === start + 2 && a.kind === 'number' && b.kind === 'sign' && b.value === '%';
	}
	private factors(): number {
		let left = this.unary();
		for (;;) {
			const s = this.sign('*', '/', 'x', 'times', 'mod', 'of', 'de');
			if (s) {
				const right = this.unary();
				if (s === '/') {
					if (right === 0) throw new Unreadable();
					left /= right;
				} else if (s === 'mod') left = ((left % right) + right) % right;
				else left *= right;
				this.done++;
				continue;
			}
			// "2(3+4)", "2 pi".
			const n = this.t[this.at];
			if (n && (n.value === '(' || (n.kind === 'word' && (n.value in CONSTANTS || n.value in FUNCTIONS)))) {
				left *= this.power();
				this.done++;
				continue;
			}
			return left;
		}
	}
	private unary(): number {
		if (this.sign('-')) return -this.unary();
		if (this.sign('+')) return this.unary();
		return this.power();
	}
	private power(): number {
		const base = this.after();
		if (!this.sign('^')) return base;
		this.done++;
		return Math.pow(base, this.unary());
	}
	private after(): number {
		let v = this.value();
		for (;;) {
			if (this.sign('!')) {
				if (!Number.isInteger(v) || v < 0 || v > 170) throw new Unreadable();
				let f = 1;
				for (let k = 2; k <= v; k++) f *= k;
				v = f;
				this.done++;
			} else if (this.sign('%')) {
				v /= 100;
			} else return v;
		}
	}
	private value(): number {
		const n = this.t[this.at++];
		if (!n) throw new Unreadable();
		if (n.kind === 'number') return n.value;
		if (n.value === '(') {
			const v = this.terms();
			if (!this.sign(')') && this.at < this.t.length) throw new Unreadable();
			return v;
		}
		if (n.value in CONSTANTS) return CONSTANTS[n.value];
		const f = FUNCTIONS[n.value];
		if (!f) throw new Unreadable();
		this.done++;
		// "sqrt 2" as well as "sqrt(2)".
		return f(this.after());
	}
}

function sum(text: string): Instant | null {
	const t = text
		.replace(/[×✕]/g, '*')
		.replace(/÷| : /g, '/')
		.replace(/[−–]/g, '-')
		.replace(/\*\*/g, '^')
		.replace(/√/g, ' sqrt ')
		.replace(/²/g, '^2')
		.replace(/³/g, '^3')
		.replace(/(what is|what's|combien font|calculate|calcule) /i, '');
	// A date or a phone number is not a subtraction.
	if (/^\d{4}-\d{1,2}(-\d{1,2})?$/.test(t) || /^\d{1,2}\/\d{1,2}\/\d{2,4}$/.test(t) || /^\+?\d+([-/. ]\d+){3,}$/.test(t)) return null;
	const list = tokens(t);
	if (!list || !list.some((n) => n.kind === 'number' || n.value in CONSTANTS)) return null;
	try {
		const s = new Sum(list);
		const v = s.run();
		if (s.done === 0 || !Number.isFinite(v)) return null;
		// 0.1 + 0.2: the noise of binary goes, not the digits asked for.
		const answer = showNumber(v, 12);
		return { kind: 'sum', answer, about: text, copy: plain(v) };
	} catch {
		return null;
	}
}

// ---- Units ------------------------------------------------------------------

interface Unit {
	/** What is measured: only like converts to like. */
	of: string;
	/** Its name, for one and for several. */
	one: string;
	many: string;
	/** In the base unit of its kind. */
	size: number;
	/** Temperatures don't start at the same zero. */
	zero?: number;
}

const UNITS: Record<string, Unit> = {};
function unit(of: string, size: number, one: string, many: string, names: string, zero?: number) {
	const u = { of, size, one, many, zero };
	for (const n of names.split(' ')) UNITS[n] = u;
	UNITS[one.toLowerCase()] = u;
	UNITS[many.toLowerCase()] = u;
}
unit('length', 1e-3, 'mm', 'mm', 'millimeter millimeters millimetre millimetres');
unit('length', 1e-2, 'cm', 'cm', 'centimeter centimeters centimetre centimetres');
unit('length', 1, 'm', 'm', 'meter meters metre metres mètre mètres');
unit('length', 1e3, 'km', 'km', 'kilometer kilometers kilometre kilometres kilomètre kilomètres kms');
unit('length', 0.0254, 'inch', 'inches', '" pouce pouces');
unit('length', 0.3048, 'foot', 'feet', "ft ' pied pieds");
unit('length', 0.9144, 'yard', 'yards', 'yd yds');
unit('length', 1609.344, 'mile', 'miles', 'mi');
unit('length', 1852, 'nautical mile', 'nautical miles', 'nmi');
unit('mass', 1e-6, 'mg', 'mg', 'milligram milligrams milligramme milligrammes');
unit('mass', 1e-3, 'g', 'g', 'gram grams gramme grammes');
unit('mass', 1, 'kg', 'kg', 'kilo kilos kilogram kilograms kilogramme kilogrammes kgs');
unit('mass', 1000, 'tonne', 'tonnes', 'ton tons');
unit('mass', 0.45359237, 'lb', 'lb', 'lbs pound pounds');
unit('mass', 0.028349523125, 'oz', 'oz', 'ounce ounces');
unit('mass', 6.35029318, 'stone', 'stone', 'stones');
unit('volume', 1e-3, 'ml', 'ml', 'milliliter milliliters millilitre millilitres');
unit('volume', 1e-2, 'cl', 'cl', 'centiliter centilitre centilitres');
unit('volume', 1, 'litre', 'litres', 'l liter liters');
unit('volume', 1000, 'm³', 'm³', 'm3');
unit('volume', 3.785411784, 'gallon', 'gallons', 'gal');
unit('volume', 0.473176473, 'pint', 'pints', 'pt');
unit('volume', 0.2365882365, 'cup', 'cups', '');
unit('volume', 0.0295735295625, 'fl oz', 'fl oz', 'floz');
unit('volume', 0.01478676478125, 'tbsp', 'tbsp', 'tablespoon tablespoons');
unit('volume', 0.00492892159375, 'tsp', 'tsp', 'teaspoon teaspoons');
unit('area', 1, 'm²', 'm²', 'm2 sqm');
unit('area', 1e6, 'km²', 'km²', 'km2');
unit('area', 1e4, 'hectare', 'hectares', 'ha');
unit('area', 4046.8564224, 'acre', 'acres', '');
unit('area', 0.09290304, 'ft²', 'ft²', 'ft2 sqft');
unit('speed', 1 / 3.6, 'km/h', 'km/h', 'kmh kph');
unit('speed', 1, 'm/s', 'm/s', '');
unit('speed', 0.44704, 'mph', 'mph', '');
unit('speed', 1852 / 3600, 'knot', 'knots', 'kt kts');
unit('time', 1e-3, 'ms', 'ms', 'millisecond milliseconds');
unit('time', 1, 'second', 'seconds', 's sec secs seconde secondes');
unit('time', 60, 'minute', 'minutes', 'min mins');
unit('time', 3600, 'hour', 'hours', 'h hr hrs heure heures');
unit('time', 86400, 'day', 'days', 'jour jours');
unit('time', 604800, 'week', 'weeks', 'semaine semaines');
unit('time', 31557600, 'year', 'years', 'yr yrs an ans année années');
unit('data', 1 / 8, 'bit', 'bits', '');
unit('data', 1, 'byte', 'bytes', 'b octet octets');
unit('data', 1e3, 'KB', 'KB', 'ko kilobyte kilobytes');
unit('data', 1e6, 'MB', 'MB', 'mo megabyte megabytes');
unit('data', 1e9, 'GB', 'GB', 'go gigabyte gigabytes');
unit('data', 1e12, 'TB', 'TB', 'to terabyte terabytes');
unit('data', 1024, 'KiB', 'KiB', '');
unit('data', 1024 ** 2, 'MiB', 'MiB', '');
unit('data', 1024 ** 3, 'GiB', 'GiB', '');
unit('data', 1024 ** 4, 'TiB', 'TiB', '');
unit('energy', 1, 'joule', 'joules', 'j');
unit('energy', 1e3, 'kJ', 'kJ', '');
unit('energy', 4184, 'kcal', 'kcal', 'calories calorie cal');
unit('energy', 3.6e6, 'kWh', 'kWh', '');
unit('pressure', 1e5, 'bar', 'bar', 'bars');
unit('pressure', 100, 'hPa', 'hPa', 'mbar');
unit('pressure', 6894.757293168, 'psi', 'psi', '');
unit('pressure', 101325, 'atm', 'atm', '');
unit('power', 1, 'watt', 'watts', 'w');
unit('power', 1e3, 'kW', 'kW', '');
unit('power', 735.49875, 'hp', 'hp', 'horsepower cv');
unit('temperature', 1, '°C', '°C', 'c celsius', 273.15);
unit('temperature', 5 / 9, '°F', '°F', 'f fahrenheit', 459.67 * (5 / 9));
unit('temperature', 1, 'K', 'K', 'kelvin', 0);
unit('angle', 1, 'radian', 'radians', 'rad');
unit('angle', Math.PI / 180, 'degree', 'degrees', 'deg °');
delete UNITS[''];

const unitOf = (name: string): Unit | undefined => {
	const n = name.trim().toLowerCase().replace(/^°\s*/, '°');
	// "5 to" is not five terabytes.
	return Object.hasOwn(UNITS, n) ? UNITS[n] : undefined;
};
const called = (u: Unit, n: number) => (Math.abs(n) === 1 ? u.one : u.many);

function conversion(text: string): Instant | null {
	const m = /^(?:convert |convertis |how (?:much|many) is )?(.+)\s*(?:\bin(?:to)?\b|\bto\b|\ben\b|→|->|=)\s*([^\d]+[²³23]?)$/i.exec(text);
	if (!m) return null;
	const to = unitOf(m[2]);
	if (!to) return null;
	// "5 ft 11 in", "2h30", "1 h 45 min": the parts add up.
	const asked = m[1].trim();
	const parts = [...asked.matchAll(/([+-]?\d[\d.,\s\u00a0\u202f]*(?:e[+-]?\d+)?)\s*((?:km|m|ft)[23]\b|[^\d\s.,+-][^\d]*?)?(?=\s*(?:\d|$|and\b|et\b))\s*(?:and|et)?/gi)];
	if (!parts.length || parts.map((p) => p[0]).join('').replace(/\s/g, '') !== asked.replace(/\s/g, '')) return null;
	let total = 0;
	const said: string[] = [];
	let previous: Unit | undefined;
	for (const [i, p] of parts.entries()) {
		const sign = p[1].startsWith('-') ? -1 : 1;
		const n = readNumber(p[1].replace(/^[+-]/, '').trim());
		let from = p[2] ? unitOf(p[2]) : undefined;
		// "5'11" and "2h30": what follows is the smaller unit.
		if (!p[2] && i > 0 && previous) from = { foot: UNITS['inch'], hour: UNITS['minute'] }[previous.one];
		if (p[2]?.trim().toLowerCase() === 'in') from = UNITS['inch'];
		if (!from || Number.isNaN(n) || from.of !== to.of) return null;
		if (from.zero !== undefined && parts.length > 1) return null;
		total += sign * n * from.size + (from.zero ?? 0);
		said.push(`${showNumber(sign * n)} ${called(from, n)}`);
		previous = from;
	}
	const v = (total - (to.zero ?? 0)) / to.size;
	const warmth = to.of === 'temperature';
	const shown = warmth ? Number(v.toFixed(2)) : Number(v.toPrecision(7));
	const answer = `${showNumber(shown, warmth ? 12 : 7)} ${called(to, v)}`;
	return { kind: 'units', answer, about: said.join(' '), copy: plain(shown) };
}

// ---- The time somewhere else --------------------------------------------------

/** Cities and countries people ask for, beyond the names of the zones
 *  themselves (`Europe/Paris` answers to "paris" on its own). */
const PLACES: Record<string, string> = {
	utc: 'UTC',
	gmt: 'UTC',
	france: 'Europe/Paris',
	lyon: 'Europe/Paris',
	marseille: 'Europe/Paris',
	uk: 'Europe/London',
	england: 'Europe/London',
	londres: 'Europe/London',
	edinburgh: 'Europe/London',
	portugal: 'Europe/Lisbon',
	lisbonne: 'Europe/Lisbon',
	porto: 'Europe/Lisbon',
	spain: 'Europe/Madrid',
	barcelona: 'Europe/Madrid',
	valencia: 'Europe/Madrid',
	germany: 'Europe/Berlin',
	munich: 'Europe/Berlin',
	italy: 'Europe/Rome',
	milan: 'Europe/Rome',
	geneva: 'Europe/Zurich',
	genève: 'Europe/Zurich',
	switzerland: 'Europe/Zurich',
	bruxelles: 'Europe/Brussels',
	nyc: 'America/New_York',
	boston: 'America/New_York',
	miami: 'America/New_York',
	washington: 'America/New_York',
	atlanta: 'America/New_York',
	est: 'America/New_York',
	dallas: 'America/Chicago',
	houston: 'America/Chicago',
	austin: 'America/Chicago',
	'san francisco': 'America/Los_Angeles',
	sf: 'America/Los_Angeles',
	'los angeles': 'America/Los_Angeles',
	la: 'America/Los_Angeles',
	seattle: 'America/Los_Angeles',
	'las vegas': 'America/Los_Angeles',
	california: 'America/Los_Angeles',
	pst: 'America/Los_Angeles',
	montreal: 'America/Toronto',
	montréal: 'America/Toronto',
	quebec: 'America/Toronto',
	québec: 'America/Toronto',
	brazil: 'America/Sao_Paulo',
	rio: 'America/Sao_Paulo',
	'rio de janeiro': 'America/Sao_Paulo',
	japan: 'Asia/Tokyo',
	japon: 'Asia/Tokyo',
	kyoto: 'Asia/Tokyo',
	osaka: 'Asia/Tokyo',
	china: 'Asia/Shanghai',
	beijing: 'Asia/Shanghai',
	pékin: 'Asia/Shanghai',
	shenzhen: 'Asia/Shanghai',
	india: 'Asia/Kolkata',
	mumbai: 'Asia/Kolkata',
	delhi: 'Asia/Kolkata',
	'new delhi': 'Asia/Kolkata',
	bangalore: 'Asia/Kolkata',
	korea: 'Asia/Seoul',
	vietnam: 'Asia/Ho_Chi_Minh',
	hanoi: 'Asia/Ho_Chi_Minh',
	bali: 'Asia/Makassar',
	'abu dhabi': 'Asia/Dubai',
	'tel aviv': 'Asia/Jerusalem',
	'cape town': 'Africa/Johannesburg',
	canberra: 'Australia/Sydney'
};
const REGIONS = ['Europe', 'America', 'Asia', 'Africa', 'Australia', 'Pacific', 'Atlantic', 'Indian'];

const zoneKnown = new Map<string, string | null>();
function zoneOf(place: string): string | null {
	const p = place.trim().toLowerCase();
	if (p.length < 2 || !/^[\p{L} .'-]+$/u.test(p)) return null;
	const known = zoneKnown.get(p);
	if (known !== undefined) return known;
	let found: string | null = PLACES[p] ?? null;
	if (!found) {
		const name = p.replace(/(^|[ -])\p{L}/gu, (c) => c.toUpperCase()).replace(/ /g, '_');
		for (const r of REGIONS) {
			try {
				new Intl.DateTimeFormat('en', { timeZone: `${r}/${name}` });
				found = `${r}/${name}`;
				break;
			} catch {
				// Not a zone of that region.
			}
		}
	}
	zoneKnown.set(p, found);
	return found;
}

/** What a clock shows there, as if it were UTC (ms). */
function wall(at: number, zone?: string): number {
	const parts = new Intl.DateTimeFormat('en-US', {
		timeZone: zone,
		hourCycle: 'h23',
		year: 'numeric',
		month: 'numeric',
		day: 'numeric',
		hour: 'numeric',
		minute: 'numeric',
		second: 'numeric'
	}).formatToParts(new Date(at));
	const n = (type: string) => Number(parts.find((p) => p.type === type)?.value);
	return Date.UTC(n('year'), n('month') - 1, n('day'), n('hour'), n('minute'), n('second'));
}

const clock = (w: number) => new Date(w).toISOString().slice(11, 16);
const DAY = 86_400_000;
const dayName = (w: number) =>
	new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', weekday: 'long', day: 'numeric', month: 'long' }).format(new Date(w)).replace(',', '');
const title = (s: string) => s.trim().replace(/(^|[ -])\p{L}/gu, (c) => c.toUpperCase());

function readClock(s: string): number | null {
	const m = /^(\d{1,2})(?:(?::|h)(\d{2})?)?\s*(am|pm)?$/i.exec(s.trim());
	if (!m || (!m[3] && !/[:h]/i.test(s))) return null;
	let h = Number(m[1]);
	const min = Number(m[2] ?? 0);
	if (m[3]) {
		if (h < 1 || h > 12) return null;
		h = (h % 12) + (/pm/i.test(m[3]) ? 12 : 0);
	}
	return h < 24 && min < 60 ? h * 60 + min : null;
}

function timeSomewhere(text: string, now: Date): Instant | null {
	// "time in tokyo", "tokyo time", "what time is it in tokyo", "heure à tokyo".
	const there =
		/^(?:(?:what(?:'s| is) the )?(?:current )?time|what time is it|quelle heure est[- ]il|(?:quelle )?heure) (?:in|at|à|a|en|au) (.+)$/i.exec(
			text
		) ?? /^(.+) time(?: now)?$/i.exec(text);
	if (there) {
		const zone = zoneOf(there[1]);
		if (!zone) return null;
		const w = wall(now.getTime(), zone);
		const here = wall(now.getTime());
		const gap = Math.round((w - here) / 60_000);
		const hours = `${Math.floor(Math.abs(gap) / 60)}${Math.abs(gap) % 60 ? `:${String(Math.abs(gap) % 60).padStart(2, '0')}` : ''} h`;
		return {
			kind: 'time',
			answer: clock(w),
			about: `${title(there[1])} · ${dayName(w)} · ${gap === 0 ? 'same time as here' : `${hours} ${gap > 0 ? 'ahead' : 'behind'}`}`,
			copy: clock(w)
		};
	}
	// "3pm paris in tokyo", "15h in new york" (from here), "9:00 sf to paris".
	const from = /^(\d{1,2}(?:[:h]\d{0,2})?\s*(?:am|pm)?)\s*(.*?)\s*(?:\bin\b|\bto\b|→|->|\bà\b)\s*(.+)$/i.exec(text);
	if (!from) return null;
	const minutes = readClock(from[1]);
	const target = zoneOf(from[3]);
	const source = from[2] ? zoneOf(from[2].replace(/^(?:in|at) /i, '').replace(/ time$/i, '')) : undefined;
	if (minutes === null || !target || source === null) return null;
	const today = Math.floor(wall(now.getTime(), source) / DAY) * DAY;
	const asked = today + minutes * 60_000;
	// The moment when clocks there show `asked` (twice: summer time changes).
	let at = asked;
	for (let k = 0; k < 2; k++) at += asked - wall(at, source);
	const w = wall(at, target);
	const shift = Math.floor(w / DAY) - Math.floor(asked / DAY);
	return {
		kind: 'time',
		answer: clock(w) + (shift > 0 ? ' the next day' : shift < 0 ? ' the day before' : ''),
		about: `${clock(asked)} ${from[2] ? title(from[2]) : 'here'} → ${title(from[3])}`,
		copy: clock(w)
	};
}

// ---- Dates --------------------------------------------------------------------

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
const NAMED: Record<string, [number, number]> = {
	christmas: [11, 25],
	noël: [11, 25],
	noel: [11, 25],
	'new year': [0, 1],
	halloween: [9, 31],
	"valentine's day": [1, 14]
};

/** A day (at midnight, here). Without a year, the next one to come. */
export function readDay(text: string, now: Date): Date | null {
	const t = text.trim().toLowerCase().replace(/(\d)(st|nd|rd|th|er)\b/g, '$1').replace(/,/g, ' ').replace(/\s+/g, ' ');
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
	if (t === 'today' || t === "aujourd'hui") return today;
	if (t === 'tomorrow' || t === 'demain') return addDays(today, 1);
	const make = (year: number | null, month: number, day: number): Date | null => {
		const d = new Date(year ?? today.getFullYear(), month, day);
		if (d.getMonth() !== month || d.getDate() !== day) return null;
		return year === null && d < today ? new Date(today.getFullYear() + 1, month, day) : d;
	};
	if (NAMED[t]) return make(null, ...NAMED[t]);
	let m = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(t);
	if (m) return make(+m[1], +m[2] - 1, +m[3]);
	m = /^(\d{1,2})[/.](\d{1,2})(?:[/.](\d{4}))?$/.exec(t);
	if (m) return make(m[3] ? +m[3] : null, +m[2] - 1, +m[1]);
	const month = (s: string) => MONTHS.findIndex((names) => names.includes(s));
	m = /^(\d{1,2}) (\p{L}+)\.?(?: (\d{4}))?$/u.exec(t);
	if (m && month(m[2]) >= 0) return make(m[3] ? +m[3] : null, month(m[2]), +m[1]);
	m = /^(\p{L}+)\.? (\d{1,2})(?: (\d{4}))?$/u.exec(t);
	if (m && month(m[1]) >= 0) return make(m[3] ? +m[3] : null, month(m[1]), +m[2]);
	return null;
}

const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
/** Whole days between two midnights (a day of 23 or 25 hours is a day). */
const daysBetween = (a: Date, b: Date) => Math.round((b.getTime() - a.getTime()) / DAY);
const longDay = (d: Date) =>
	new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' }).format(d).replace(',', '');
const isoDay = (d: Date) =>
	`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

function dates(text: string, now: Date): Instant | null {
	const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
	const day = (d: Date, about: string): Instant => ({ kind: 'date', answer: longDay(d), about, copy: isoDay(d) });
	let m = /^(?:how many )?(days?|weeks?|jours?|semaines?) (?:until|till|to|before|avant|jusqu'(?:à|au)) (.+)$/i.exec(text);
	if (m) {
		const d = readDay(m[2], now);
		if (!d) return null;
		const n = daysBetween(today, d);
		const weeks = /^(w|s)/i.test(m[1]) && n >= 7;
		const answer = n === 0 ? 'Today' : weeks ? `${count(Math.floor(n / 7), 'week')}${n % 7 ? ` and ${count(n % 7, 'day')}` : ''}` : count(n, 'day');
		return { kind: 'date', answer, about: `Until ${longDay(d)}`, copy: String(n) };
	}
	m = /^(?:days? )?(?:between|from) (.+?) (?:and|to) (.+)$/i.exec(text);
	if (m) {
		const [a, b] = [readDay(m[1], now), readDay(m[2], now)];
		if (!a || !b) return null;
		const n = Math.abs(daysBetween(a, b));
		return { kind: 'date', answer: count(n, 'day'), about: `${longDay(a)} → ${longDay(b)}`, copy: String(n) };
	}
	m = /^(?:in|dans) (\d{1,5}) (days?|weeks?|months?|years?|jours?|semaines?|mois|ans?)$/i.exec(text);
	const ago = m ? null : /^(\d{1,5}) (days?|weeks?|months?|years?) ago$/i.exec(text);
	if (m || ago) {
		const [, amount, what] = (m ?? ago)!;
		const n = Number(amount) * (ago ? -1 : 1);
		const w = what.toLowerCase();
		const d = /^(d|j)/.test(w)
			? addDays(today, n)
			: /^(w|s)/.test(w)
				? addDays(today, n * 7)
				: /^m/.test(w)
					? plusMonths(today, n)
					: plusMonths(today, n * 12);
		return Number.isNaN(d.getTime()) ? null : day(d, text);
	}
	m = /^(?:what day (?:is|was)|quel jour (?:est|était)|day of) (?:the |le )?(.+)$/i.exec(text);
	if (m) {
		const d = readDay(m[1], now);
		return d ? day(d, text) : null;
	}
	if (/^(week number|what week is it|numéro de semaine|quelle semaine)$/i.test(text)) {
		// ISO 8601: week 1 has the year's first Thursday.
		const thursday = addDays(today, 3 - ((today.getDay() + 6) % 7));
		const n = 1 + Math.floor(daysBetween(new Date(thursday.getFullYear(), 0, 1), thursday) / 7);
		return { kind: 'date', answer: `Week ${n}`, about: longDay(today), copy: String(n) };
	}
	return null;
}

// ---- Colours --------------------------------------------------------------------

function colour(text: string): Instant | null {
	const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(text);
	const f = /^rgb\(?\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*\)?$/i.exec(text);
	if (!m && !f) return null;
	let rgb: number[];
	if (m) {
		const h = m[1].length === 3 ? [...m[1]].map((c) => c + c).join('') : m[1];
		rgb = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
	} else rgb = f!.slice(1).map(Number);
	if (rgb.some((c) => c > 255)) return null;
	const hex = '#' + rgb.map((c) => c.toString(16).padStart(2, '0')).join('');
	const [r, g, b] = rgb.map((c) => c / 255);
	const [max, min] = [Math.max(r, g, b), Math.min(r, g, b)];
	const l = (max + min) / 2;
	const gap = max - min;
	const s = gap === 0 ? 0 : gap / (1 - Math.abs(2 * l - 1));
	const h = gap === 0 ? 0 : max === r ? ((g - b) / gap + 6) % 6 : max === g ? (b - r) / gap + 2 : (r - g) / gap + 4;
	const hsl = `hsl(${Math.round(h * 60)} ${Math.round(s * 100)}% ${Math.round(l * 100)}%)`;
	const asRgb = `rgb(${rgb.join(', ')})`;
	// The other way of writing it is the answer.
	const answer = m ? asRgb : hex;
	return { kind: 'colour', answer, about: `${m ? hex : asRgb} · ${hsl}`, copy: answer, swatch: hex };
}
