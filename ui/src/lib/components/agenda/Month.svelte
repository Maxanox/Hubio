<script lang="ts">
	// The month: a dot on the days that have something, a click to see one.
	import { accentOf, ink } from '#lib/palette.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { fallsOn, plusDays, sameDay } from '#lib/agenda.js';
	import type { AgendaItem } from '#lib';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let { items, chosen, onchoose }: { items: AgendaItem[]; chosen: Date | null; onchoose: (d: Date | null) => void } = $props();

	let shift = $state(0);
	const first = $derived(new Date(session.now.getFullYear(), session.now.getMonth() + shift, 1));
	const days = $derived.by(() => {
		// Weeks start on Monday.
		const start = plusDays(first, -((first.getDay() + 6) % 7));
		return Array.from({ length: 42 }, (_, n) => plusDays(start, n));
	});
	const dated = $derived(items.filter((i) => i.kind !== 'routine' && i.at_ms !== undefined && !i.done_ms));
	const colors = $derived(new Map(agenda.calendars.map((c) => [c.id, accentOf(c.color)])));
	/** The colours of that day, each calendar once. */
	const on = (d: Date) => {
		const there = dated.filter((i) => fallsOn(i, d));
		return { count: there.length, dots: [...new Set(there.map((i) => (i.calendar ? colors.get(i.calendar) : ink.accent)))].slice(0, 4) };
	};
	const name = $derived(first.toLocaleDateString('en-GB', { month: 'long', year: 'numeric' }));
</script>

<section>
	<header>
		<button class="title" onclick={() => ((shift = 0), onchoose(null))} title="Back to this month">{name}</button>
		<button class="hb-btn quiet icon" aria-label="Previous month" onclick={() => shift--}><ChevronLeftIcon class="size-4" color={ink.muted} data-n="month-prev" /></button>
		<button class="hb-btn quiet icon" aria-label="Next month" onclick={() => shift++}><ChevronRightIcon class="size-4" color={ink.muted} data-n="month-next" /></button>
	</header>
	<div class="grid">
		{#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as d, i (i)}<span class="week">{d}</span>{/each}
		{#each days as d (d.getTime())}
			{@const { count, dots } = on(d)}
			<button
				class={['day', d.getMonth() !== first.getMonth() && 'out', sameDay(d, session.now) && 'today', chosen && sameDay(d, chosen) && 'chosen']}
				aria-label={`${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}${count ? `, ${count} in the agenda` : ''}`}
				onclick={() => onchoose(chosen && sameDay(d, chosen) ? null : d)}
			>
				{d.getDate()}
				<span class="dots">{#each dots as color (color)}<i style:background={color}></i>{/each}</span>
			</button>
		{/each}
	</div>
</section>

<style>
	header {
		display: flex;
		align-items: center;
		padding: 0 0 0.5rem 0.5rem;
	}
	.title {
		flex: 1;
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		font-weight: 600;
		text-align: left;
		cursor: pointer;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(7, minmax(0, 1fr));
		gap: 0.125rem;
	}
	.week {
		padding-bottom: 0.25rem;
		font-size: 0.6875rem;
		text-align: center;
		color: var(--hb-text-3);
	}
	.day {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.1875rem;
		height: 2.25rem;
		padding: 0.25rem 0 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		line-height: 1;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.day:hover {
		background: var(--hb-surface-hover);
	}
	.day.out {
		color: var(--hb-text-3);
	}
	.day.today {
		font-weight: 600;
		color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.day.chosen {
		color: var(--hb-on-light);
		background: var(--hb-accent);
	}
	.dots {
		display: flex;
		gap: 0.125rem;
		height: 0.25rem;
	}
	.dots i {
		width: 0.25rem;
		height: 0.25rem;
		border-radius: 999px;
	}
	/* On the accent, the colours would be lost. */
	.day.chosen .dots {
		opacity: 0;
	}
</style>
