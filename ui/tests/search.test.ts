import assert from 'node:assert/strict';
import { test } from 'node:test';
import { groupResults, says, type SearchData } from '../src/lib/components/modal/search.ts';

const hub = { id: 'lyon', name: 'Déménagement Lyon', description: '', archived: false, created_ms: 0, updated_ms: 0, members: 1, tasks: 0, live_tasks: 0, grants: 0 };
const data = (query: string, things: unknown[]): SearchData =>
	({
		query,
		here: null,
		hubs: [hub],
		things,
		apps: [],
		recent: [],
		threads: [],
		waits: {},
		agent: () => undefined,
		state: { theme: 'dark', calm: false, reducedMotion: false }
	}) as unknown as SearchData;
const near = { kind: 'hub', ref: 'hub:lyon', title: hub.name };
const table = { kind: 'file', ref: 'file:~/Documents/Tables/Budget déménagement.xlsx', title: 'Budget déménagement.xlsx', hubs: [{ id: 'lyon', name: hub.name }] };

test('the words are found in any order, at the start of a word', () => {
	assert.ok(says('Budget for Lyon', 'lyon budget'));
	assert.ok(says('Déménagement', 'demenag'));
	assert.ok(!says('Budget for Lyon', 'lyon trip'));
	assert.ok(!says('Budget', 'udg x'));
});

test('what has every word comes before a hub close to one of them', () => {
	const first = (q: string) => groupResults(data(q, [near, table]))[0].results[0].title;
	assert.equal(first('budget démén'), 'Budget déménagement.xlsx');
	assert.equal(first('déménagement'), 'Déménagement Lyon');
	assert.equal(groupResults(data('demenager', [near]))[0].results[0].title, 'Déménagement Lyon');
});
