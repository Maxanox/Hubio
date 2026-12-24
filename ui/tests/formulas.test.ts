import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// The Tables app is made of plain scripts: this one is read as the page does.
const page: { formulas?: { moved(f: string, dr: number, dc: number): string; series(cells: { in: string; date?: boolean }[], along: string): (i: number) => string } } = {};
new Function('window', readFileSync(new URL('../../components/org.hubio.tables/formulas.js', import.meta.url), 'utf8'))(page);
const { moved, series } = page.formulas!;

test('the addresses of a formula follow it', () => {
	assert.equal(moved('=B2*C2', 1, 0), '=B3*C3');
	assert.equal(moved('=SUM(B2:$B$9)+Z1', 1, 1), '=SUM(C3:$B$9)+AA2');
	assert.equal(moved('=$A1&A$1', 2, 2), '=$A3&C$1');
	assert.equal(moved('=LOG10(A1)&"B2"', 1, 0), '=LOG10(A2)&"B2"');
	assert.equal(moved("='Q1 A1'!B2+Sheet2!B2", 1, 0), "='Q1 A1'!B3+Sheet2!B3");
	assert.equal(moved('=SUM(A:B)+SUM(2:$3)', 1, 1), '=SUM(B:C)+SUM(3:$3)');
	assert.equal(moved('=A1', -1, 0), '=#REF!');
	assert.equal(moved('=1.5*tax2024a+E1', 1, 0), '=1.5*tax2024a+E2');
	assert.equal(moved('B2', 1, 0), 'B2');
});

test('a few cells pulled further go on', () => {
	const next = (texts: string[], along = 'row', date = false) => {
		const f = series(texts.map((t) => ({ in: t, date })), along);
		return [f(-1), f(texts.length), f(texts.length + 1)];
	};
	assert.deepEqual(next(['1', '2']), ['0', '3', '4']);
	assert.deepEqual(next(['0.1', '0.2']), ['0', '0.3', '0.4']);
	assert.deepEqual(next(['5']), ['5', '5', '5']);
	assert.deepEqual(next(['46000'], 'row', true), ['45999', '46001', '46002']);
	assert.deepEqual(next(['1', '2', '4']), ['4', '1', '2']);
	assert.deepEqual(next(['Mon']), ['Sun', 'Tue', 'Wed']);
	assert.deepEqual(next(['novembre']), ['octobre', 'décembre', 'janvier']);
	assert.deepEqual(next(['Week 1', 'Week 3']), ['Week 1', 'Week 5', 'Week 7']);
	assert.deepEqual(next(['Item 09']), ['Item 08', 'Item 10', 'Item 11']);
	assert.deepEqual(next(['007']), ['006', '008', '009']);
	assert.deepEqual(next(["'2026-01-31"]), ["'2026-01-30", "'2026-02-01", "'2026-02-02"]);
	assert.deepEqual(next(['2026-01-05', '2026-01-12']), ['2025-12-29', '2026-01-19', '2026-01-26']);
	assert.deepEqual(next(['=B2*2']), ['=B1*2', '=B3*2', '=B4*2']);
	assert.deepEqual(next(['=B2*2'], 'col'), ['=A2*2', '=C2*2', '=D2*2']);
	assert.deepEqual(next(['a', 'b']), ['b', 'a', 'b']);
});
