import assert from 'node:assert/strict';
import { test } from 'node:test';
import { commands, findCommands, isNamed } from '../src/lib/components/modal/commands.ts';

const now = { theme: 'dark', calm: false, reducedMotion: false } as const;
const ids = (q: string) => findCommands(q, now).map((c) => c.id);

test('places, settings and actions are found by name', () => {
	assert.equal(ids('files')[0], 'place:files');
	assert.equal(ids('settings')[0], 'settings:');
	assert.equal(ids('calm')[0], 'do:calm');
	assert.equal(ids('light')[0], 'do:light');
	assert.ok(isNamed('Files', findCommands('Files', now)[0]));
	assert.ok(!isNamed('fil', findCommands('fil', now)[0]));
});

test('French words lead there too, accents or not', () => {
	assert.equal(ids('corbeille')[0], 'place:trash');
	assert.equal(ids('theme clair')[0], 'do:light');
	assert.equal(ids('raccourcis')[0], 'settings:shortcuts');
	assert.equal(ids('nouveau dossier')[0], 'do:folder');
	assert.ok(ids('reglages').includes('settings:'));
});

test('a sentence or a letter brings nothing up', () => {
	assert.deepEqual(ids('a'), []);
	assert.deepEqual(ids('what files did I change yesterday'), []);
});

test('what is already so is not offered, and ids are unique', () => {
	assert.ok(!ids('dark theme').includes('do:dark'));
	assert.equal(findCommands('calm', { ...now, calm: true })[0].id, 'do:uncalm');
	const all = commands(now).map((c) => c.id);
	assert.equal(new Set(all).size, all.length);
});
