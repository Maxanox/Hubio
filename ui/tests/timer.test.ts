import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lasting, readTimer } from '../src/lib/timer.ts';

test('how long, and what for', () => {
	const cases: [string, string, string][] = [
		['timer 10 min', '10 min', ''],
		['Timer 10', '10 min', ''],
		['set a timer for 10 minutes', '10 min', ''],
		['timer 90s', '1 min 30 s', ''],
		['timer 4:30', '4 min 30 s', ''],
		['minuteur 1h30', '1 h 30 min', ''],
		['timer 1 hour and 5 minutes', '1 h 5 min', ''],
		['timer an hour', '1 h', ''],
		['timer 1.5h', '1 h 30 min', ''],
		['timer 8 min pasta', '8 min', 'Pasta'],
		['10 minute timer for the oven', '10 min', 'The oven'],
		['25-min timer', '25 min', ''],
		['timer 12 min: tea', '12 min', 'Tea'],
		['timer 5 m', '5 min', '']
	];
	for (const [text, long, title] of cases) {
		const read = readTimer(text);
		assert.ok(read, text);
		assert.equal(lasting(read.ms), long, text);
		assert.equal(read.title, title, text);
	}
});

test('what is not a timer', () => {
	for (const text of ['timer', 'focus timer', 'timer app', 'timer 0', 'timer 30 h', 'timer 2048 game', 'timer 10x', '10 min'])
		assert.equal(readTimer(text), null, text);
});
