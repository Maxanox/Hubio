import assert from 'node:assert/strict';
import { test } from 'node:test';
import { between, shotName } from '../src/lib/capture.ts';

test('the part is the same whichever way it is dragged, and stays on the screen', () => {
	const part = { x: 10, y: 20, width: 90, height: 40 };
	assert.deepEqual(between({ x: 10, y: 20 }, { x: 100, y: 60 }, 500, 300), part);
	assert.deepEqual(between({ x: 100, y: 60 }, { x: 10, y: 20 }, 500, 300), part);
	assert.deepEqual(between({ x: 480, y: 290 }, { x: 900, y: -5 }, 500, 300), { x: 480, y: 0, width: 20, height: 290 });
});

test('names sort by date', () => {
	assert.equal(shotName(new Date(2026, 11, 4, 7, 5, 9)), 'Screenshot 2026-12-04 at 07.05.09.png');
});
