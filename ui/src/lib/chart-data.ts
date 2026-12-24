// A chart: its points, gathered by name and by series, as ui/theme/charts.js
// draws them.

import type { Tag } from './view.js';

const MOST_NAMES = 60;
const MOST_SERIES = 6;

export interface ChartData {
	names: string[];
	/** The names are a count (years, days): a line reads better. */
	time: boolean;
	series: { name: string; values: (number | null)[]; texts: string[]; percent: boolean }[];
}

/** What a `<Chart>` says; `undefined` when there is nothing to draw. */
export function chartData(chart: Tag): ChartData | undefined {
	const unit = String(chart.attributes.unit ?? '').trim().slice(0, 8);
	const said = (v: number) => {
		const n = Math.abs(v).toLocaleString('en', { maximumFractionDigits: 2 });
		// A sign before the amount for money, anything else after.
		return (v < 0 ? '-' : '') + (/^[$€£¥₹]$/.test(unit) ? unit + n : unit === '%' ? `${n}%` : unit ? `${n} ${unit}` : n);
	};
	const names: string[] = [];
	const series: ChartData['series'] = [];
	for (const p of chart.children) {
		if (p.type !== 'tag' || p.name !== 'Point' || typeof p.attributes.value !== 'number') continue;
		const value = p.attributes.value;
		const name = String(p.attributes.name ?? '');
		const of = String(p.attributes.series ?? '');
		let i = names.indexOf(name);
		if (i < 0) {
			if (names.length === MOST_NAMES) continue;
			i = names.push(name) - 1;
			for (const s of series) (s.values.push(null), s.texts.push(''));
		}
		let s = series.find((x) => x.name === of);
		if (!s) {
			if (series.length === MOST_SERIES) continue;
			s = { name: of, values: names.map(() => null), texts: names.map(() => ''), percent: false };
			series.push(s);
		}
		s.values[i] = value;
		s.texts[i] = said(value);
	}
	if (!names.length) return undefined;
	return { names, time: names.length > 2 && names.every((n) => /^\d{1,4}$/.test(n)), series };
}
