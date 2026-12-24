// Les widgets que le shell fait lui-même, avec les mêmes briques que ceux
// des apps : la date du jour et son mois.
import type { PreviewCard } from '#lib/hubs.js';
import type { WidgetNode } from './widget.js';

const text = (t: string, size: number, more: Partial<WidgetNode> = {}): WidgetNode => ({ type: 'text', text: t, size, ...more });

/** Le jour en grand, et son mois en points (lundi d'abord), le jour cerclé. */
export function dayCard(now: Date): PreviewCard {
	const day = now.getDate();
	const lead = (new Date(now.getFullYear(), now.getMonth(), 1).getDay() + 6) % 7;
	const total = new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate();
	const name = (o: Intl.DateTimeFormatOptions) => now.toLocaleDateString('en-GB', o);
	const month: WidgetNode = {
		type: 'stack',
		gap: 8,
		width: 146,
		align_self: 'center',
		children: [
			{ type: 'grid', columns: 7, gap: 6, children: [...'MTWTFSS'].map((d) => text(d, 11, { color: 'muted', align: 'center', weight: 'semibold' })) },
			{
				type: 'dots',
				columns: 7,
				gap: 6,
				today: lead + day - 1,
				color: 'accent',
				data: [...Array(lead).fill(null), ...Array.from({ length: total }, (_, i) => (i < day ? 1 : 0))]
			}
		]
	};
	const today: WidgetNode = {
		type: 'stack',
		justify: 'center',
		children: [
			text(name({ weekday: 'long' }), 20, { weight: 'bold', color: 'accent' }),
			text(String(day), 80, { weight: 'bold', tabular: true }),
			text(name({ month: 'long', year: 'numeric' }), 13, { color: 'muted' })
		]
	};
	return {
		theme: 'cream',
		font: 'rounded',
		view: { type: 'stack', dir: 'h', padding: 18, gap: 12, children: [today, { type: 'spacer' }, month] }
	};
}
