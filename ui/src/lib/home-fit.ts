// How the blocks of Home fill their grid: three columns, two in a narrow page
// (S takes one, M and L two; L is two rows high), placed in order and as high as they
// fit, like CSS does with `grid-auto-flow: row dense`.

export type FitSize = 'S' | 'M' | 'L';

const WIDTH: Record<FitSize, number> = { S: 1, M: 2, L: 2 };
const HEIGHT: Record<FitSize, number> = { S: 1, M: 1, L: 2 };

/**
 * How many columns each block takes: its own size, or up to the edge when
 * nothing stands at its right, rather than leave a hole. No other block moves.
 */
export function fitWidths(sizes: FitSize[], columns = 3): number[] {
	const taken: boolean[][] = [];
	const free = (row: number, col: number) => !taken[row]?.[col];
	const placed = sizes.map((size) => {
		const [w, h] = [WIDTH[size], HEIGHT[size]];
		for (let row = 0; ; row++) {
			for (let col = 0; col + w <= columns; col++) {
				const cells = Array.from({ length: w * h }, (_, i) => [row + Math.floor(i / w), col + (i % w)]);
				if (!cells.every(([r, c]) => free(r, c))) continue;
				for (const [r, c] of cells) (taken[r] ??= [])[c] = true;
				return { row, col, w, h };
			}
		}
	});
	return placed.map(({ row, col, w, h }) => {
		for (let r = row; r < row + h; r++) for (let c = col + w; c < columns; c++) if (!free(r, c)) return w;
		return columns - col;
	});
}
