import test from 'node:test';
import assert from 'node:assert/strict';
import { dayStrip } from '../src/lib/day-strip.ts';

const near = (a: number, b: number) => assert.ok(Math.abs(a - b) < 0.01, `${a} ≠ ${b}`);

test('the day is drawn from now, wider when something falls outside', () => {
	const span = (now: number) => [dayStrip([], now).start, dayStrip([], now).end];
	assert.deepEqual([span(9.5), span(15), span(23.5)], [[8, 19], [11, 19], [16, 24]]);
	// Over since long: it takes no room.
	const over = dayStrip([{ id: 'early', from: 3, to: 3.5 }, { id: 'then', from: 7, to: 9 }], 9.5);
	assert.deepEqual([over.start, over.placed.map((p) => [p.id, p.left])], [8, [['then', 0]]]);
	const late = dayStrip([{ id: 'a', from: 21, to: 22.5 }], 6.5);
	assert.deepEqual([late.start, late.end], [5, 23]);
	near(late.placed[0].left, (16 / 18) * 100);
});

test('what runs at the same time is one above the other', () => {
	const s = dayStrip(
		[
			{ id: 'review', from: 14, to: 15 },
			{ id: 'deep', from: 14, to: 15.5 },
			{ id: 'next', from: 15, to: 16 }
		],
		9
	);
	assert.deepEqual(s.placed.map((p) => [p.id, p.lane]), [['deep', 0], ['review', 1], ['next', 1]]);
	assert.equal(s.lanes, 2);
});

test('nothing goes past midnight, and a crowd is cut', () => {
	const s = dayStrip([{ id: 'a', from: 23, to: 25 }], 9);
	near(s.placed[0].left + s.placed[0].width, 100);
	const crowd = Array.from({ length: 5 }, (_, i) => ({ id: String(i), from: 9, to: 10 }));
	assert.equal(dayStrip(crowd, 9).placed.length, 3);
});
