<script lang="ts">
	// The two weeks ahead on Home, when nothing has an hour today: what the
	// agenda holds, and what the hubs want done by a day (a promise in a doc, a
	// part of a list). Nothing ahead: nothing is drawn.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { agenda } from '#lib/agenda.svelte.js';
	import { atOf, fallsOn, startOfDay } from '#lib/agenda.js';
	import { DAYS, daysAhead } from '#lib/days-ahead.js';
	import { plainWords, type HubGlance } from '#lib/board.js';
	import { hubTint } from '#lib/palette.svelte.js';

	let { now, glances }: { now: Date; glances: HubGlance[] } = $props();

	interface Thing {
		id: string;
		day: number;
		name: string;
		hub?: string;
		open: () => void;
	}
	const today = $derived(startOfDay(now));
	const days = $derived(
		Array.from({ length: DAYS }, (_, i) => {
			const d = new Date(today);
			d.setDate(d.getDate() + i);
			return d;
		})
	);
	const dayOf = (d: Date) => Math.round((startOfDay(d).getTime() - today.getTime()) / 86_400_000);

	const things = $derived.by(() => {
		const out: Thing[] = [];
		for (const i of agenda.all) {
			if (i.kind === 'routine' || i.timer || i.done_ms || i.at_ms === undefined) continue;
			// What repeats shows its next time only.
			const day = i.repeat ? days.findIndex((d) => fallsOn(i, d)) : dayOf(atOf(i)!);
			if (day < 0 || day >= DAYS) continue;
			out.push({
				id: i.id,
				day,
				name: i.title,
				hub: i.hub,
				open: () => {
					agenda.shown = i.id;
					void goto(resolve('/agenda'));
				}
			});
		}
		for (const g of glances) {
			const by = g.first?.by_ms;
			if (!by || g.first!.late) continue;
			const day = dayOf(new Date(by));
			const name = plainWords(g.first!.text);
			if (day < 0 || out.some((t) => t.day === day && t.name === name)) continue;
			out.push({ id: `hub:${g.hub}`, day, name, hub: g.hub, open: () => void goto(resolve('/hub') + '?id=' + encodeURIComponent(g.hub)) });
		}
		return out;
	});
	let width = $state(0);
	const placed = $derived(daysAhead(things, width / DAYS));
	const byId = $derived(new Map(things.map((t) => [t.id, t])));
	const busy = $derived(new Set(things.map((t) => t.day)));
	const lanes = $derived(Math.max(0, ...placed.map((p) => p.lane + 1)));

	const letter = new Intl.DateTimeFormat('en-GB', { weekday: 'short' });
	const full = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
</script>

{#if things.length}
	<div class="ahead" role="group" aria-label="The two weeks ahead" bind:clientWidth={width}>
		<div class="days">
			{#each days as d, i (i)}
				<span class={['d', i === 0 && 'today', busy.has(i) && 'busy', (d.getDay() === 0 || d.getDay() === 6) && 'off']}>
					<small>{i === 0 ? 'Today' : letter.format(d)}</small>
					<b>{d.getDate()}</b>
				</span>
			{/each}
		</div>
		<div class="lines" style:height="{lanes * 1.75}rem">
			{#each placed as p (p.id)}
				{@const t = byId.get(p.id)}
				{#if t}
					<button
						class={['thing', p.back && 'back']}
						title="{t.name}, {full.format(days[t.day])}"
						style:left="{(p.from / DAYS) * 100}%"
						style:width="{(p.span / DAYS) * 100}%"
						style:top="{p.lane * 1.75}rem"
						onclick={t.open}
					>
						<i style:background={t.hub ? `rgb(${hubTint(t.hub).join(', ')})` : 'var(--hb-accent)'}></i>
						<span>{t.name}</span>
					</button>
				{/if}
			{/each}
		</div>
	</div>
{/if}

<style>
	.ahead {
		margin-top: auto;
		padding-top: 0.5rem;
	}
	.days {
		display: grid;
		grid-template-columns: repeat(14, minmax(0, 1fr));
		margin-bottom: 0.375rem;
	}
	.d {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		padding-left: 0.25rem;
		border-left: 1px solid var(--hb-line);
		font-size: var(--hb-text-xs);
		line-height: 1.3;
		color: var(--hb-text-2);
	}
	.d small {
		font-size: 0.6875rem;
	}
	.d b {
		font-size: var(--hb-text-md);
		font-weight: 500;
		font-variant-numeric: tabular-nums;
	}
	.d.off {
		opacity: 0.6;
	}
	.d.today,
	.d.busy {
		opacity: 1;
		color: var(--hb-text);
	}
	.d.busy b,
	.d.today b {
		font-weight: 700;
	}
	.lines {
		position: relative;
	}
	.thing {
		position: absolute;
		display: flex;
		align-items: center;
		gap: 0.3125rem;
		box-sizing: border-box;
		height: 1.5rem;
		padding: 0 0.375rem 0 0.25rem;
		border: 0;
		border-radius: 0.4375rem;
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-xs);
		text-align: left;
		cursor: pointer;
	}
	.thing:hover span {
		text-decoration: underline;
	}
	.thing.back {
		flex-direction: row-reverse;
		padding: 0 0.25rem 0 0.375rem;
	}
	.thing i {
		flex: none;
		width: 3px;
		height: 1rem;
		border-radius: 999px;
	}
	.thing span {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
