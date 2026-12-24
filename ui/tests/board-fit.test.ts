import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bestColumns, placeTiles, sizeOf } from '../src/lib/board-fit.ts';
import type { BlockSize } from '../src/lib/hubs.ts';

const cells = (sizes: BlockSize[], columns: number) => {
	const seen = new Map<string, number>();
	const placed = placeTiles(sizes, columns);
	placed.forEach((p, i) => {
		for (let r = p.row; r < p.row + p.h; r++)
			for (let c = p.col; c < p.col + p.w; c++) {
				assert.ok(c < columns, 'inside the grid');
				assert.ok(!seen.has(`${r} ${c}`), 'no two tiles on one cell');
				seen.set(`${r} ${c}`, i);
			}
	});
	return { placed, count: seen.size, rows: Math.max(...placed.map((p) => p.row + p.h)) };
};

test('tiles leave no hole', () => {
	const all: BlockSize[][] = [
		['tall', 'small', 'small', 'small'],
		['large', 'small', 'tall', 'wide', 'small'],
		['small'],
		['wide', 'wide', 'small', 'tall']
	];
	for (const sizes of all)
		for (const columns of [1, 2, 3, 4]) {
			const { count, rows } = cells(sizes, columns);
			assert.equal(count, rows * columns, `${sizes} on ${columns}`);
		}
});

test('a tile alone on its line takes it all', () => {
	const [p] = placeTiles(['small'], 3);
	assert.deepEqual(p, { row: 0, col: 0, w: 3, h: 1 });
	assert.equal(sizeOf(p), 'wide');
});

test('fewer columns rather than stretched tiles', () => {
	assert.equal(bestColumns(['tall', 'small', 'small', 'small'], 4), 3);
	assert.equal(bestColumns(['small', 'small', 'small', 'small'], 4), 4);
	assert.equal(bestColumns(['small', 'small'], 4), 2);
	assert.equal(bestColumns([], 4), 4);
});
