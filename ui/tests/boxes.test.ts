import assert from 'node:assert/strict';
import { test } from 'node:test';
import { boxes } from '../src/lib/boxes.ts';

test('the boxes of a doc, in order, without those of its code', () => {
	assert.deepEqual(boxes('# Move\n```\n- [ ] no\n```\n- [ ] Boxes\n  1. [x] Truck \n- [y] odd\n- [ ]\n* [X] **Keys**'), [
		{ text: 'Boxes', done: false },
		{ text: 'Truck', done: true },
		{ text: '**Keys**', done: true }
	]);
});
