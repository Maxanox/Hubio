import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fitWidths } from '../src/lib/home-fit.ts';

test('a full grid changes nothing', () => {
	assert.deepEqual(fitWidths(['L', 'S', 'S', 'M', 'S']), [2, 1, 1, 2, 1]);
	assert.deepEqual(fitWidths([]), []);
});

test('blocks with nothing at their right take the rest of the row', () => {
	// L, then two S beside it, then two M with a hole beside each.
	assert.deepEqual(fitWidths(['L', 'M', 'M', 'S', 'S']), [2, 3, 3, 1, 1]);
	assert.deepEqual(fitWidths(['S']), [3]);
	assert.deepEqual(fitWidths(['S', 'S']), [1, 2]);
});

test('a block beside a half-filled column keeps its size', () => {
	// The S stands beside the first row of the L only.
	assert.deepEqual(fitWidths(['L', 'S']), [2, 1]);
	assert.deepEqual(fitWidths(['L']), [3]);
});

test('a narrow page has two columns', () => {
	assert.deepEqual(fitWidths(['L', 'M', 'S', 'S', 'S'], 2), [2, 2, 1, 1, 2]);
});
