<script lang="ts">
	// The hubs on the Home, the most pressing first: how far the day is, what
	// is late, what to do first in each. A hub with nothing to say is only
	// its name, in small.
	import { resolve } from '$app/paths';
	import { plainWords, type HubGlance } from '#lib/board.js';
	import type { HubSummary } from '#lib/hubs.js';
	import { hubTheme, hubTint, ink } from '#lib/palette.svelte.js';
	import { blockLook } from '../widget/block-look.js';
	import HubIcon from '../hub/HubIcon.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import { n } from '#lib/svg-number.js';

	let { hubs, glances, columns }: { hubs: HubSummary[]; glances: HubGlance[]; /** Cards side by side. */ columns: number } = $props();

	const alive = $derived(new Set(hubs.map((h) => h.id)));
	const says = (g: HubGlance) => !!g.day || g.glance.length > 0 || !!g.first || g.call.length > 0;
	const known = $derived(glances.filter((g) => alive.has(g.hub)));
	const telling = $derived(known.filter(says).slice(0, columns > 1 ? columns : 2));
	// Then the ones that say something, in their order, and the others.
	const quiet = $derived.by(() => {
		const rank = new Map(known.filter(says).map((g, i) => [g.hub, i]));
		const at = (h: HubSummary) => rank.get(h.id) ?? rank.size;
		return hubs
			.filter((h) => !telling.some((g) => g.hub === h.id))
			.sort((a, b) => at(a) - at(b))
			.slice(0, telling.length ? 5 : 8);
	});
	const of = (id: string) => known.find((g) => g.hub === id);
	const daysTo = (id: string) => of(id)?.day?.days;
	/** What is late or over there, else the days left. */
	const wrong = (id: string) => {
		const bad = of(id)?.glance.find((x) => x.tone === 'bad')?.text.split(': ')[0];
		return bad ?? (of(id)?.first?.late ? 'late' : undefined);
	};
	const href = (id: string) => resolve('/hub') + '?id=' + encodeURIComponent(id);
	/** The hub's colour, flat, and the inks that read on it. */
	function dress(id: string): string {
		const { tokens: t, background } = blockLook(hubTheme(id));
		return `background: ${background}; --hub: ${hubTint(id).join(' ')}; --hb-text: ${t.text}; --hb-text-strong: ${t.text}; --hb-text-2: ${t.muted}; --hb-surface-strong: ${t.track}; --hb-danger: ${t.danger}; --hb-danger-soft: ${t.track}`;
	}
	/** One line: what to do first there. */
	const line = (g: HubGlance) =>
		g.first ? plainWords(g.first.text) : g.call.length ? `No answer yet from ${g.call.join(', ')}` : g.day ? g.day.title : '';
</script>

<header>
	<h2>Hubs</h2>
	<a class="all" href={resolve('/hubs')}>All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} /></a>
</header>
{#if telling.length}
	<div class={['cards', columns > 1 && 'side']} style:--columns={Math.min(columns, telling.length)}>
		{#each telling as g (g.hub)}
			<a class={['card', columns === 1 && telling.length > 1 && 'small']} href={href(g.hub)} style={dress(g.hub)}>
				<span class="top">
					<HubIcon id={g.hub} name={g.name} size="sm" />
					<span class="name">{g.name}</span>
					{#if g.day}
						<span class="days" title={g.day.title}>
							{#if g.day.days === 0}<b>Today</b>{:else if g.day.days === 1}<b>Tomorrow</b>{:else}<b>{g.day.days}</b> days{/if}
						</span>
					{/if}
				</span>
				{#if line(g)}<span class="line">{line(g)}</span>{/if}
				<span class="foot">
					{#each g.glance.slice(0, 2) as x (x.tile + x.text)}<span class={['chip', x.tone]}>{x.text.split(": ")[0]}</span>{/each}
				</span>
				{#if g.steps && g.steps.all > 0}
					<span class="bar" title="{g.steps.done} of {g.steps.all} done"><i style:width="{(g.steps.done / g.steps.all) * 100}%"></i></span>
				{/if}
			</a>
		{/each}
	</div>
{/if}
{#if quiet.length}
	<div class={['quiet', telling.length && 'line-one']}>
		{#each quiet as h (h.id)}
			<a href={href(h.id)}><HubIcon id={h.id} name={h.name} size="sm" /><span class="name">{h.name}</span>{#if wrong(h.id)}<span class="days bad">{wrong(h.id)}</span>{:else if daysTo(h.id) !== undefined}<span class="days">{daysTo(h.id) === 0 ? 'today' : `${daysTo(h.id)} d`}</span>{/if}</a>
		{/each}
	</div>
{/if}

<style>
	header {
		display: flex;
		align-items: center;
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.all {
		display: inline-flex;
		align-items: center;
		gap: 0.15rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.all:hover {
		color: var(--hb-text-2);
	}
	.cards {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		flex: 1;
	}
	.cards.side {
		display: grid;
		grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		min-width: 0;
		padding: 0.75rem 0.875rem;
		border-radius: 0.8rem;
		border: 1px solid transparent;
		color: var(--hb-text);
	}
	.card:hover {
		border-color: rgb(var(--hub) / 0.5);
	}
	.card.small {
		padding: 0.5rem 0.625rem;
	}
	.card.small .bar,
	.card.small .foot {
		display: none;
	}
	.top {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-md);
		font-weight: 550;
	}
	.days {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.days.bad {
		color: var(--hb-danger);
	}
	.days b {
		font-size: 1.25rem;
		font-weight: 650;
		letter-spacing: -0.03em;
		color: var(--hb-text-strong);
		font-variant-numeric: tabular-nums;
	}
	.line {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.foot {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
		margin-top: auto;
	}
	.chip {
		padding: 0.0625rem 0.5rem;
		border-radius: 1rem;
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.chip.bad {
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.bar {
		height: 0.25rem;
		border-radius: 0.125rem;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.bar i {
		display: block;
		height: 100%;
		border-radius: 0.125rem;
		background: rgb(var(--hub));
	}
	.quiet {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem 1rem;
	}
	/* Under cards, one row: "All" has the others. */
	.quiet.line-one {
		height: 1.5rem;
		overflow: hidden;
	}
	.quiet a {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		color: var(--hb-text-2);
	}
	.quiet a:hover {
		color: var(--hb-text);
	}
	.quiet .name {
		font-size: var(--hb-text-sm);
		font-weight: 500;
	}
</style>
