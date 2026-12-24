// node --test tests/emoji.test.ts (npm test)
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { readEmoji, searchEmoji } from '../src/lib/emoji/search.ts';

const all = readEmoji(readFileSync(new URL('../src/lib/emoji/emoji.txt', import.meta.url), 'utf8'));
const first = (q: string) => searchEmoji(all, q)[0]?.emoji ?? null;

test('by name, in English and in French', () => {
	const cases: Record<string, string> = { 'red heart': '❤️', rocket: '🚀', fusée: '🚀', 'party popper': '🎉', pizza: '🍕', croissant: '🥐' };
	for (const [q, e] of Object.entries(cases)) assert.equal(first(q), e, q);
	const has = (q: string, e: string) => assert.ok(searchEmoji(all, q).some((x) => x.emoji === e), q);
	has('coeur rouge', '❤️');
	has('thumbs', '👍');
	has('pouce', '👍');
	has('fete', '🎉');
});

test('nothing for one letter, or for what is not one', () => {
	assert.equal(first('a'), null);
	assert.equal(first('zzqx'), null);
	assert.equal(first('  '), null);
});
