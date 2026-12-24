import { test } from 'node:test';
import assert from 'node:assert/strict';
import { daysAhead } from '../src/lib/days-ahead.ts';

test('a name takes the days after its own, or before when there is no room', () => {
	const [a, b] = daysAhead([{ id: 'late', day: 13, name: 'Flight to Lisbon' }, { id: 'soon', day: 5, name: 'Send her two colour ideas' }], 48);
	assert.deepEqual(a, { id: 'soon', from: 5, span: 4, lane: 0, back: false });
	assert.deepEqual(b, { id: 'late', from: 11, span: 3, lane: 0, back: true });
});

test('two things that meet take two lines, a fourth is left out', () => {
	const at = (id: string) => ({ id, day: 2, name: 'Something long' });
	assert.deepEqual(daysAhead(['a', 'b', 'c', 'd'].map(at), 48).map((p) => [p.id, p.lane]), [['a', 0], ['b', 1], ['c', 2]]);
});

test('what is past or further than two weeks is not drawn', () => {
	assert.deepEqual(daysAhead([{ id: 'a', day: -1, name: 'x' }, { id: 'b', day: 14, name: 'y' }], 48), []);
});
