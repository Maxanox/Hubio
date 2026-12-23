import assert from 'node:assert/strict';
import { test } from 'node:test';
import { appFor, kindOf, parentOf, sizeText, sorted, stemEnd, trail, fileUrl } from '../src/lib/files.ts';

const e = (name: string, dir = false, size = 1, modified_ms = 1) => ({ path: `~/${name}`, name, dir, size, modified_ms, id: name });

test('kinds, sizes and names', () => {
	assert.equal(kindOf(e('a.JPG')), 'image');
	assert.equal(kindOf(e('Makefile')), 'other');
	assert.equal(kindOf(e('photos.zip', true)), 'folder');
	assert.equal(sizeText(999), '999 B');
	assert.equal(sizeText(1500), '1.5 kB');
	assert.equal(sizeText(999_900), '1.0 MB');
	assert.equal(stemEnd('report.final.pdf', false), 12);
	assert.equal(stemEnd('.env', false), 4);
	assert.equal(stemEnd('v1.2', true), 4);
});

test('folders come first and numbers count', () => {
	const list = [e('b10.txt'), e('b2.txt'), e('z', true), e('A.txt', false, 9, 9)];
	assert.deepEqual(sorted(list, { by: 'name', back: false }).map((x) => x.name), ['z', 'A.txt', 'b2.txt', 'b10.txt']);
	assert.deepEqual(sorted(list, { by: 'name', back: true }).map((x) => x.name), ['z', 'b10.txt', 'b2.txt', 'A.txt']);
	assert.equal(sorted(list, { by: 'size', back: false })[1].name, 'A.txt');
});

test('paths', () => {
	assert.equal(parentOf('~'), null);
	assert.equal(parentOf('~/a/b'), '~/a');
	assert.deepEqual(trail('~/a/b').map((t) => t.path), ['~', '~/a', '~/a/b']);
	assert.equal(fileUrl({ path: '~/a b/#1?.png', modified_ms: 5 }), 'hubio://file/~/a%20b/%231%3F.png?v=5');
	assert.equal(appFor('~/Documents/Docs/x.md'), 'org.hubio.docs');
	assert.equal(appFor('~/Documents/x.md'), null);
});
