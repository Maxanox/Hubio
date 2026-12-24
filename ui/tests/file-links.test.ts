import assert from 'node:assert/strict';
import { test } from 'node:test';
import { linkedFiles } from '../src/lib/file-links.ts';

const chip = (path: string, label: string) => `<File id="${path}">${label}</File>`;

test('a link to a file becomes its chip', () => {
	const cases: [string, string][] = [
		['[List.md](~/Docs/List.md)', chip('~/Docs/List.md', 'List.md')],
		['* **[My list](~/Docs/My%20list.md)**', `* **${chip('~/Docs/My list.md', 'My list')}**`],
		['see [My list](~/Docs/My list.md), and', `see ${chip('~/Docs/My list.md', 'My list')}, and`],
		['[a](<~/a b (1).md>)', chip('~/a b (1).md', 'a')],
		['[a](~/a (1).md) (b)', chip('~/a (1).md', 'a') + ' (b)'],
		['[a](file:///Users/username/Documents/My%20list.md)', chip('~/Documents/My list.md', 'a')],
		['[a](/home/me/a.md)', chip('~/a.md', 'a')],
		['[a](file:///~/a.md)', chip('~/a.md', 'a')],
		['[`a.md`](~/a.md)', chip('~/a.md', 'a.md')],
		['[snake_case.md](~/snake_case.md)', chip('~/snake_case.md', 'snake_case.md')]
	];
	for (const [md, expected] of cases) assert.equal(linkedFiles(md), expected, md);
});

test('a file written as code becomes its chip', () => {
	assert.equal(linkedFiles('at `~/Docs/Weekly hours.md`.'), `at ${chip('~/Docs/Weekly hours.md', 'Weekly hours.md')}.`);
	for (const md of ['in `~/Documents/Docs`', '`rm ~/a.md`', '`~/a/*.md`', '```\n~/a.md\n```']) assert.equal(linkedFiles(md), md);
});

test('the rest is left alone', () => {
	for (const md of [
		'[a](https://example.com/~/a)',
		'![a](~/a.png)',
		'`[a](~/a.md)`',
		'```\n[a](~/a.md)\n```\n',
		'in ~/Documents',
		'[a](~/a"b.md)'
	])
		assert.equal(linkedFiles(md), md, md);
	assert.equal(linkedFiles('```\n[a](~/a)\n```\n[b](~/b)'), '```\n[a](~/a)\n```\n' + chip('~/b', 'b'));
});
