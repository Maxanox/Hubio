// How the tiles of a hub's overview fill their grid: placed in order and as
// high as they fit, then grown into what would be a hole. Nothing is left
// empty between two tiles, and no tile moves for another to grow.

import type { BlockSize } from './hubs.js';

export interface Place {
	row: number;
	col: number;
	w: number;
	h: number;
}

const SPAN: Record<BlockSize, [number, number]> = { small: [1, 1], wide: [2, 1], tall: [1, 2], large: [2, 2] };

/**
 * How many columns, up to what the width allows: the count at which the tiles
 * stay closest to the size they asked for. A tile stretched over twice its
 * room is mostly empty.
 */
export function bestColumns(sizes: BlockSize[], most: number, roomy?: boolean[]): number {
	const asked = sizes.reduce((n, s) => n + SPAN[s][0] * SPAN[s][1], 0);
	let best = most;
	let waste = Infinity;
	for (let columns = most; columns >= Math.max(1, Math.ceil(most / 2)); columns--) {
		const places = placeTiles(sizes, columns, roomy);
		const rows = Math.max(0, ...places.map((p) => p.row + p.h));
		// A longer page costs a little too: what is below is not seen.
		const cost = places.reduce((n, p) => n + p.w * p.h, 0) - asked + Math.max(0, rows - 3) * 2;
		if (cost < waste) [best, waste] = [columns, cost];
	}
	return best;
}

/** `roomy`: the tiles that have more to say in more room; they grow first. */
export function placeTiles(sizes: BlockSize[], columns: number, roomy: boolean[] = []): Place[] {
	const taken: boolean[][] = [];
	const free = (r: number, c: number) => c < columns && !taken[r]?.[c];
	const take = (p: Place) => {
		for (let r = p.row; r < p.row + p.h; r++) for (let c = p.col; c < p.col + p.w; c++) (taken[r] ??= [])[c] = true;
	};
	const fits = (p: Place) => {
		for (let r = p.row; r < p.row + p.h; r++) for (let c = p.col; c < p.col + p.w; c++) if (!free(r, c)) return false;
		return true;
	};
	const placed = sizes.map((size) => {
		const [w, h] = [Math.min(SPAN[size][0], columns), SPAN[size][1]];
		for (let row = 0; ; row++)
			for (let col = 0; col + w <= columns; col++) {
				const p = { row, col, w, h };
				if (!fits(p)) continue;
				take(p);
				return p;
			}
	});
	const rows = Math.max(0, ...placed.map((p) => p.row + p.h));
	const growing = [...placed.filter((_, i) => roomy[i]), ...placed.filter((_, i) => !roomy[i])];
	// To the right first: a line reads better wide than high.
	for (const p of growing) {
		while (fits({ row: p.row, col: p.col + p.w, w: 1, h: p.h }) && p.col + p.w < columns) {
			take({ row: p.row, col: p.col + p.w, w: 1, h: p.h });
			p.w++;
		}
	}
	for (const p of growing) {
		while (p.row + p.h < rows && fits({ row: p.row + p.h, col: p.col, w: p.w, h: 1 })) {
			take({ row: p.row + p.h, col: p.col, w: p.w, h: 1 });
			p.h++;
		}
	}
	return placed;
}

/** The size a tile was given in the end, for what it draws. */
export const sizeOf = (p: Place): BlockSize => (p.w > 1 ? (p.h > 1 ? 'large' : 'wide') : p.h > 1 ? 'tall' : 'small');
