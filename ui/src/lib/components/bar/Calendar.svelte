<script lang="ts">
	// The top of the clock's menu: the date in figures, then this week with
	// today marked. A click on the week opens the month around it (arrows
	// for the other months); another click goes back to the week.
	import { ink } from '#lib/palette.svelte.js';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let { now }: { now: Date } = $props();

	// Plain numbers: nothing is redrawn until the day changes.
	const year = $derived(now.getFullYear());
	const month = $derived(now.getMonth());
	const day = $derived(now.getDate());

	let open = $state(false);
	/** Months away from this one, in the month view. */
	let offset = $state(0);
	const shown = $derived(new Date(year, month + offset, 1));

	const figures = $derived(
		new Date(year, month, day).toLocaleDateString('en-GB', { day: '2-digit', month: '2-digit', year: 'numeric' })
	);
	const monthName = $derived(shown.toLocaleDateString('en-GB', { month: 'short', year: 'numeric' }));

	/** Days since Monday. */
	const weekday = (d: Date) => (d.getDay() + 6) % 7;
	interface Day {
		n: number;
		today: boolean;
		outside: boolean;
	}
	const weeks = $derived.by((): { key: string; current: boolean; days: Day[] }[] => {
		const y = shown.getFullYear();
		const m = shown.getMonth();
		// The month: from the Monday of its first week. The week: from its Monday.
		const first = open ? 1 - weekday(shown) : day - weekday(new Date(year, month, day));
		const count = open ? Math.ceil((weekday(shown) + new Date(y, m + 1, 0).getDate()) / 7) : 1;
		return Array.from({ length: count }, (_, w) => {
			const days = Array.from({ length: 7 }, (_, i) => {
				const d = new Date(y, m, first + w * 7 + i);
				return {
					n: d.getDate(),
					today: d.getFullYear() === year && d.getMonth() === month && d.getDate() === day,
					outside: open && d.getMonth() !== m
				};
			});
			return { key: `${y}-${m}-${first + w * 7}`, current: days.some((d) => d.today), days };
		});
	});

	function toggle() {
		open = !open;
		offset = 0;
	}
</script>

<div class="head">
	<span class="figures">{figures}</span>
	{#if open}
		<span class="nav">
			<button aria-label="Previous month" onclick={() => offset--}><ChevronLeftIcon class="size-3.5" color={ink.muted} data-n="cal-prev" /></button>
			<span class="month">{monthName}</span>
			<button aria-label="Next month" onclick={() => offset++}><ChevronRightIcon class="size-3.5" color={ink.muted} data-n="cal-next" /></button>
		</span>
	{/if}
</div>
<button class="calendar" aria-expanded={open} aria-label={open ? 'Back to this week' : 'This week: show the month'} onclick={toggle}>
	<span class="week names">
		{#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as name, i (i)}<span>{name}</span>{/each}
	</span>
	{#each weeks as w (w.key)}
		<span class={['week', !w.current && 'enter']}>
			{#each w.days as d, i (i)}
				<span class={['day', d.today && 'today', d.outside && 'outside']} aria-current={d.today ? 'date' : undefined}>{d.n}</span>
			{/each}
		</span>
	{/each}
</button>

<style>
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 2rem;
		padding: 0 0.375rem 0 0.625rem;
	}
	.figures {
		font-weight: 500;
		font-variant-numeric: tabular-nums;
		color: var(--hb-text);
	}
	.nav {
		display: inline-flex;
		align-items: center;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.month {
		width: 4.25rem;
		text-align: center;
	}
	.nav button {
		display: grid;
		place-items: center;
		width: 1.5rem;
		height: 1.5rem;
		padding: 0;
		border: 0;
		border-radius: 0.4375rem;
		background: none;
		cursor: pointer;
	}
	.nav button:hover {
		background: var(--hb-surface-hover);
	}
	.calendar {
		display: block;
		width: 100%;
		padding: 0.25rem;
		border: 0;
		border-radius: 0.5625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.calendar:hover {
		background: var(--hb-surface);
	}
	.week {
		display: flex;
		justify-content: space-between;
	}
	.week > span {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 1.75rem;
		height: 1.75rem;
		border-radius: 50%;
	}
	.names > span {
		height: 1.25rem;
		color: var(--hb-text-3);
	}
	.week > .outside {
		color: var(--hb-text-3);
		opacity: 0.6;
	}
	.week > .today {
		background: var(--hb-accent);
		color: var(--hb-on-accent);
		font-weight: 600;
	}
	/* The other weeks come in around the current one, which stays. */
	.enter {
		animation: week-in var(--hb-motion-2) var(--hb-ease-out) both;
	}
	@keyframes week-in {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
	:global(html.hb-reduce-motion) .enter {
		animation-duration: 1ms;
	}
</style>
