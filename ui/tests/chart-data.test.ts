import test from 'node:test';
import assert from 'node:assert/strict';
import { chartData } from '../src/lib/chart-data.ts';

const point = (name: string, value: number, series?: string) => ({
	type: 'tag' as const,
	name: 'Point' as const,
	attributes: { name, value, ...(series ? { series } : {}) },
	children: []
});
const chart = (unit: string, ...children: ReturnType<typeof point>[]) => ({ type: 'tag' as const, name: 'Chart' as const, attributes: { unit }, children });

test('amounts are said with their unit', () => {
	assert.deepEqual(chartData(chart('€', point('Flights', 1240.5)))?.series[0].texts, ['€1,240.5']);
	assert.deepEqual(chartData(chart('km', point('Day 1', -12)))?.series[0].texts, ['-12 km']);
	assert.deepEqual(chartData(chart('%', point('Done', 64)))?.series[0].texts, ['64%']);
});

test('points are gathered by name and by series, a missing one is a gap', () => {
	const d = chartData(chart('', point('Jan', 1, 'Plan'), point('Feb', 2, 'Plan'), point('Feb', 3, 'Real'), point('Mar', 4, 'Real')));
	assert.deepEqual(d?.names, ['Jan', 'Feb', 'Mar']);
	assert.deepEqual(d?.series.map((s) => s.values), [[1, 2, null], [null, 3, 4]]);
});

test('years make a line, and nothing makes no chart', () => {
	assert.equal(chartData(chart('', point('2024', 1), point('2025', 2), point('2026', 3)))?.time, true);
	assert.equal(chartData(chart('', point('A', 1), point('B', 2), point('C', 3)))?.time, false);
	assert.equal(chartData(chart('')), undefined);
});
