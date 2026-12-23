import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readWhen } from '../src/lib/when.ts';

// Wednesday 23 December 2026, 14:30.
const now = new Date(2026, 11, 23, 14, 30);
const show = (d: Date | null) =>
	d &&
	`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
const read = (text: string) => {
	const r = readWhen(text, now);
	return [r.title, show(r.at) && (r.allDay ? show(r.at)!.slice(0, 10) : show(r.at)), r.repeat, show(r.end)].filter(
		(x) => x !== null
	);
};

test('a day and an hour', () => {
	const cases: [string, ...string[]][] = [
		['remind me to call mum tomorrow at 5', 'Call mum', '2026-12-24 17:00'],
		['call mum tomorrow at 5pm', 'Call mum', '2026-12-24 17:00'],
		['tomorrow 9am dentist', 'Dentist', '2026-12-24 09:00'],
		['pay the rent on Friday', 'Pay the rent', '2026-12-25'],
		['review the draft wednesday at 16:00', 'Review the draft', '2026-12-23 16:00'],
		['review the draft wednesday at 10:00', 'Review the draft', '2026-12-30 10:00'],
		['stretch in 20 minutes', 'Stretch', '2026-12-23 14:50'],
		['check the oven in half an hour', 'Check the oven', '2026-12-23 15:00'],
		['renew passport in 2 weeks', 'Renew passport', '2027-01-06'],
		['party on 31 December at 9pm', 'Party', '2026-12-31 21:00'],
		['tax return Jan 5', 'Tax return', '2027-01-05'],
		['send the card 24/12', 'Send the card', '2026-12-24'],
		['movie tonight at 8', 'Movie', '2026-12-23 20:00'],
		['read tomorrow evening', 'Read', '2026-12-24 19:00'],
		['standup at 9:15', 'Standup', '2026-12-24 09:15'],
		['lunch at noon on Friday', 'Lunch', '2026-12-25 12:00']
	];
	for (const [text, ...expected] of cases) assert.deepEqual(read(text), expected, text);
});

test('in French', () => {
	const cases: [string, ...string[]][] = [
		['rappelle-moi d’appeler maman demain à 17h', 'Appeler maman', '2026-12-24 17:00'],
		['rappelle-moi de sortir les poubelles ce soir', 'Sortir les poubelles', '2026-12-23 19:00'],
		['déjeuner avec Sam vendredi à midi', 'Déjeuner avec Sam', '2026-12-25 12:00'],
		['réunion le 4 janvier à 14h30', 'Réunion', '2027-01-04 14:30'],
		['sortir le chien dans 2 heures', 'Sortir le chien', '2026-12-23 16:30'],
		['arroser les plantes tous les lundis', 'Arroser les plantes', '2026-12-28', 'weekly'],
		['acheter du pain après-demain', 'Acheter du pain', '2026-12-25']
	];
	for (const [text, ...expected] of cases) assert.deepEqual(read(text), expected, text);
});

test('what comes back, and what has an end', () => {
	const cases: [string, ...string[]][] = [
		['water the plants every monday at 8am', 'Water the plants', '2026-12-28 08:00', 'weekly'],
		['journal every evening', 'Journal', '2026-12-23 19:00', 'daily'],
		['timesheet every weekday at 17:30', 'Timesheet', '2026-12-23 17:30', 'weekdays'],
		['rent every month', 'Rent', '2026-12-23', 'monthly'],
		['meeting tomorrow from 2 to 4pm', 'Meeting', '2026-12-24 14:00', '2026-12-24 16:00'],
		['workshop friday 14:00-15:30', 'Workshop', '2026-12-25 14:00', '2026-12-25 15:30'],
		['class from 10 to 2pm', 'Class', '2026-12-24 10:00', '2026-12-24 14:00']
	];
	for (const [text, ...expected] of cases) assert.deepEqual(read(text), expected, text);
	assert.equal(readWhen('lunch with Sam tomorrow at noon', now).kind, 'event');
	assert.equal(readWhen('remind me of lunch tomorrow at noon', now).kind, 'todo');
	assert.equal(readWhen('buy milk tomorrow', now).kind, 'todo');
});

test('a plain line stays as it is', () => {
	for (const text of ['Buy milk', 'Read chapter 5', 'Morning run', 'Mark sat down', 'Version 2.10', 'Marché 30/14', 'Buy 12 eggs'])
		assert.deepEqual(read(text), [text], text);
});
