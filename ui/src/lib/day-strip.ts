// The day drawn from left to right: when each thing falls, what runs at the
// same time, and where we are now. Pure, for DayStrip.svelte.

export interface Timed {
	id: string;
	/** Hours of the day, 14.5 for half past two. */
	from: number;
	/** Without an end (something to do at a time): its name takes the room. */
	to?: number;
}

export interface Placed {
	id: string;
	/** In hundredths of the width. */
	left: number;
	width: number;
	lane: number;
}

export interface Strip {
	/** First and last hour drawn. */
	start: number;
	end: number;
	/** The hours written under it. */
	hours: { hour: number; left: number }[];
	placed: Placed[];
	lanes: number;
}

/** The least it shows, and how late a day goes; the room a name needs; the
 *  most things one above the other. */
const SPAN = 8;
const EVENING = 19;
const NAME = 2;
const LANES = 3;

export function dayStrip(things: Timed[], now: number): Strip {
	const until = (t: Timed) => Math.min(24, t.to ?? t.from + NAME);
	const ahead = things.filter((t) => until(t) > now);
	const end = Math.min(24, Math.max(EVENING, Math.ceil(now), ...ahead.map((t) => Math.ceil(until(t)))));
	// The day moves on: an hour of what is over stays, what is to come is wider.
	const start = Math.max(0, Math.min(Math.floor(now) - 1, end - SPAN, ...ahead.map((t) => Math.floor(t.from))));
	const at = (h: number) => ((h - start) / (end - start)) * 100;

	/** When each lane is free again. */
	const free: number[] = [];
	const placed: Placed[] = [];
	const seen = things.filter((t) => until(t) > start);
	for (const t of seen.sort((a, b) => a.from - b.from || until(b) - until(a))) {
		let lane = free.findIndex((h) => h <= t.from);
		if (lane < 0) lane = free.length;
		if (lane >= LANES) continue;
		free[lane] = until(t);
		const left = at(Math.max(start, t.from));
		placed.push({ id: t.id, left, width: at(until(t)) - left, lane });
	}
	const step = end - start > 14 ? 3 : end - start > 9 ? 2 : 1;
	const hours = [];
	for (let h = Math.ceil(start / step) * step; h < end; h += step) hours.push({ hour: h, left: at(h) });
	return { start, end, hours, placed, lanes: free.length };
}
