import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

type Cell = { v: string; t?: string; n?: number; date?: boolean };
type Place = { r1: number; c1: number; r2: number; c2: number };
type Chart = { why?: string; names: string[]; along: string; time: boolean; total: boolean; cut: boolean; series: { name: string; values: (number | null)[]; percent: boolean }[] };
type CellAt = (r: number, c: number) => Cell | undefined;
interface Charts {
	around(at: { r: number; c: number }, cellAt: CellAt, last: { r: number; c: number }): Place;
	readChart(p: Place, cellAt: CellAt, letter: (c: number) => string): Chart;
	hiddenAtFirst(c: Chart): string[];
	kindFor(c: Chart): string;
	ticks(least: number, most: number, about?: number): number[];
}

// A plain script of the Tables app, read as its page does.
const page: { charts?: Charts } = {};
new Function('window', readFileSync(new URL('../../components/org.hubio.tables/charts.js', import.meta.url), 'utf8'))(page);
const { around, readChart, hiddenAtFirst, kindFor, ticks } = page.charts!;

/** A sheet from what its cells show: "12", "12%", "d:46000" for a date. */
function sheet(rows: (string | number | null)[][]) {
	const cellAt: CellAt = (r, c) => {
		const v = rows[r - 1]?.[c - 1];
		if (v == null) return undefined;
		if (typeof v === 'number') return { v: String(v), t: 'n', n: v };
		if (v.endsWith('%')) return { v, t: 'n', n: parseFloat(v) / 100 };
		if (v.startsWith('d:')) return { v: `day ${v.slice(2)}`, t: 'n', n: +v.slice(2), date: true };
		return { v, t: 's' };
	};
	const all = { r1: 1, c1: 1, r2: rows.length, c2: Math.max(...rows.map((r) => r.length)) };
	return { cellAt, chart: readChart(all, cellAt, (c) => String.fromCharCode(64 + c)) };
}

test('a table with its names, its headers and its total', () => {
	const { chart } = sheet([
		['Category', 'Planned', 'Spent', 'Used'],
		['Rent', 850, 850, '100%'],
		['Food', 320, null, '0%'],
		['', null, null, null],
		['Total', 1170, 850, '73%']
	]);
	assert.deepEqual(chart.names, ['Rent', 'Food']);
	assert.equal(chart.along, 'Category');
	assert.deepEqual(chart.series.map((s) => s.name), ['Planned', 'Spent', 'Used']);
	assert.deepEqual(chart.series[1].values, [850, null]);
	assert.equal(chart.total, true);
	// Not on the same axis as the amounts.
	assert.deepEqual(hiddenAtFirst(chart), ['Used']);
	assert.equal(kindFor(chart), 'columns');
});

test('what the first column is', () => {
	const years = sheet([['Year', 'Sales'], [2023, 5], [2024, 7], [2025, 6]]).chart;
	assert.deepEqual(years.names, ['2023', '2024', '2025']);
	assert.equal(years.series.length, 1);
	const dates = sheet([['d:46000', 3], ['d:46007', 4], ['d:46031', 1], ['d:46032', 1]]).chart;
	assert.equal(kindFor(dates), 'lines');
	assert.equal(dates.series[0].name, 'Column B');
	const dated = sheet([['What', 'Day', 'Cost'], ['Hotel', 'd:46000', 420], ['Tram', 'd:46001', 3]]).chart;
	assert.deepEqual(dated.series.map((s) => s.name), ['Cost']);
	const amounts = sheet([['In', 'Out'], [12, 5], [40, 7], [3, 6]]).chart;
	assert.deepEqual(amounts.series.map((s) => s.name), ['In', 'Out']);
	assert.deepEqual(amounts.names, ['2', '3', '4']);
	assert.deepEqual(sheet([[4], [8]]).chart.series[0].values, [4, 8]);
});

test('nothing to draw is said', () => {
	assert.match(sheet([['a', 'b'], ['c', 'd']]).chart.why!, /no number/);
	assert.match(sheet([[null]]).chart.why!, /empty/);
});

test('the table around a cell stops at what is empty', () => {
	const { cellAt } = sheet([['a', 1, null, 'x'], ['b', 2], [null, null], ['Total', 3]]);
	assert.deepEqual(around({ r: 2, c: 2 }, cellAt, { r: 4, c: 4 }), { r1: 1, c1: 1, r2: 2, c2: 2 });
});

test('an axis goes by round steps, zero included', () => {
	assert.deepEqual(ticks(214, 850), [0, 250, 500, 750, 1000]);
	assert.deepEqual(ticks(-30, 45), [-40, -20, 0, 20, 40, 60]);
	assert.deepEqual(ticks(0, 1), [0, 0.25, 0.5, 0.75, 1]);
	assert.deepEqual(ticks(0, 0.3), [0, 0.1, 0.2, 0.3]);
	assert.equal(ticks(0, 0).length > 1, true);
});
