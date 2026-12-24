// The two weeks ahead drawn from left to right, a column a day: where each
// thing goes and on which line. Pure, for DaysAhead.svelte.

export interface Ahead {
	id: string;
	/** Days from today. */
	day: number;
	name: string;
}

export interface PlacedAhead {
	id: string;
	/** First column and how many its name takes. */
	from: number;
	span: number;
	lane: number;
	/** No room on the right: the name ends on its day instead. */
	back: boolean;
}

export const DAYS = 14;
const LANES = 3;

/** `column`: pixels of a day; `letter`: of a letter of the name. What finds
 *  no line is left out, the soonest are placed first. */
export function daysAhead(things: Ahead[], column: number, letter = 6.8): PlacedAhead[] {
	const taken: boolean[][] = [];
	const out: PlacedAhead[] = [];
	for (const t of [...things].sort((a, b) => a.day - b.day)) {
		if (t.day < 0 || t.day >= DAYS || column <= 0) continue;
		const span = Math.min(6, Math.max(1, Math.ceil((t.name.length * letter + 22) / column)));
		const back = t.day + span > DAYS;
		const from = back ? Math.max(0, t.day - span + 1) : t.day;
		const free = (lane: number) => !taken[lane]?.slice(from, from + span).some(Boolean);
		let lane = 0;
		while (lane < LANES && !free(lane)) lane++;
		if (lane === LANES) continue;
		taken[lane] ??= Array(DAYS).fill(false);
		taken[lane].fill(true, from, from + span);
		out.push({ id: t.id, from, span, lane, back });
	}
	return out;
}
