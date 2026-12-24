<script lang="ts">
	// Today from left to right: what is planned, what overlaps, what is free,
	// and a line where we are. A click opens the thing in Agenda.
	import type { Snippet } from 'svelte';
	import { resolve } from '$app/paths';
	import { agenda } from '#lib/agenda.svelte.js';
	import { atOf, fallsOn, hour, startOfDay } from '#lib/agenda.js';
	import { dayStrip } from '#lib/day-strip.js';
	import { accentOf } from '#lib/palette.svelte.js';
	import type { AgendaItem } from '#lib';

	let { now, otherwise }: { now: Date; /** Shown when nothing is left with an hour today. */ otherwise?: Snippet } = $props();

	const HOUR = 3_600_000;
	const hours = (d: Date) => d.getHours() + d.getMinutes() / 60;
	/** What has an hour today. What lasts since yesterday is not placed. */
	const things = $derived(
		agenda.all.filter((i) => i.kind !== 'routine' && !i.all_day && !i.timer && !i.done_ms && i.at_ms !== undefined && fallsOn(i, now))
			.filter((i) => i.repeat || atOf(i)! >= startOfDay(now))
	);
	const length = (i: AgendaItem) => (i.end_ms === undefined ? 1 : (i.end_ms - i.at_ms!) / HOUR);
	const at = $derived(hours(now));
	const strip = $derived(
		dayStrip(
			things.map((i) => {
				const from = hours(atOf(i)!);
				return { id: i.id, from, to: i.kind === 'event' ? from + length(i) : undefined };
			}),
			at
		)
	);
	const byId = $derived(new Map(things.map((i) => [i.id, i])));
	const over = (i: AgendaItem) => i.kind === 'event' && hours(atOf(i)!) + length(i) <= at;
	const color = (i: AgendaItem) =>
		i.calendar ? accentOf(agenda.calendars.find((c) => c.id === i.calendar)?.color ?? '') : 'var(--hb-accent)';
	const said = (i: AgendaItem) =>
		`${i.title}, ${hour(atOf(i)!)}${i.end_ms === undefined ? '' : ` to ${hour(new Date(i.end_ms))}`}`;
</script>

{#if things.some((i) => !over(i))}
	<div class="day" role="group" aria-label="Your day">
		<div class="plan" style:height="{strip.lanes * 2.5}rem">
			{#each strip.hours as h (h.hour)}<i class="grid" style:left="{h.left}%"></i>{/each}
			<!-- Under the names, which stay readable. -->
			<i class="now" style:left="{((at - strip.start) / (strip.end - strip.start)) * 100}%"></i>
			{#each strip.placed as p (p.id)}
				{@const i = byId.get(p.id)!}
				<a
					class={['thing', i.kind, over(i) && 'over']}
					href={resolve('/agenda')}
					title={said(i)}
					aria-label={said(i)}
					style:left="{p.left}%"
					style:width="{p.width}%"
					style:top="{p.lane * 2.5}rem"
					onclick={() => (agenda.shown = i.id)}
				>
					<i class="tint" style:background={color(i)}></i>
					<span>{i.title}</span>
				</a>
			{/each}
		</div>
		<div class="hours">
			{#each strip.hours as h (h.hour)}<span style:left="{h.left}%">{h.hour}:00</span>{/each}
		</div>
	</div>
{:else}
	{@render otherwise?.()}
{/if}

<style>
	.day {
		margin-top: auto;
		padding-top: 0.5rem;
	}
	.plan {
		position: relative;
	}
	.grid {
		position: absolute;
		top: 0;
		bottom: 0;
		width: 1px;
		background: var(--hb-line);
	}
	.thing {
		position: absolute;
		display: flex;
		align-items: center;
		gap: 0.1875rem;
		box-sizing: border-box;
		height: 2.25rem;
		padding: 0 0 0 0.125rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.5rem;
		background: var(--hb-surface);
		color: var(--hb-text);
		font-size: var(--hb-text-xs);
		line-height: 1.15;
		overflow: hidden;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.thing:hover {
		background: var(--hb-surface-hover);
	}
	.thing.over {
		color: var(--hb-text-3);
	}
	.thing.over .tint {
		opacity: 0.4;
	}
	.thing span {
		min-width: 0;
		max-height: 2.3em;
		overflow: hidden;
		overflow-wrap: anywhere;
	}
	.tint {
		flex: none;
		width: 3px;
		height: 1.5rem;
		border-radius: 999px;
	}
	/* Something to do at a time: a point and its name, not a length. */
	.thing.todo {
		border-color: transparent;
		background: none;
	}
	.thing.todo:hover {
		background: var(--hb-surface);
	}
	.todo .tint {
		width: 0.4375rem;
		height: 0.4375rem;
	}
	.now {
		position: absolute;
		top: -0.25rem;
		bottom: -0.125rem;
		width: 2px;
		margin-left: -1px;
		border-radius: 999px;
		background: var(--hb-accent);
	}
	.hours {
		position: relative;
		height: 1rem;
		margin-top: 0.25rem;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		color: var(--hb-text-3);
	}
	.hours span {
		position: absolute;
		transform: translateX(-50%);
	}
	.hours span:first-child {
		transform: translateX(0);
	}
</style>
