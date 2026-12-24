<script lang="ts">
	// The agenda (docs/agenda.md): what is to do, what is planned, and what
	// Hubio does by itself. Everything goes in through one line, understood as
	// it is written.
	import { Fold } from '#lib/fold.svelte.js';
	import FoldButton from '#lib/components/FoldButton.svelte';
	import { session } from '#lib/session.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { dayName, fallsOn, plusDays, sections, startOfDay } from '#lib/agenda.js';
	import DayStrip from '#lib/components/agenda/DayStrip.svelte';
	import QuickAdd from '#lib/components/agenda/QuickAdd.svelte';
	import AgendaRow from '#lib/components/agenda/AgendaRow.svelte';
	import Month from '#lib/components/agenda/Month.svelte';
	import Calendars from '#lib/components/agenda/Calendars.svelte';
	import Routines from '#lib/components/agenda/Routines.svelte';

	let { active = true }: { active?: boolean } = $props();
	$effect(() => {
		if (active) return agenda.follow();
	});

	/** The month, the calendars, the routines. */
	const side = new Fold('agenda');

	let open: string | null = $state(null);
	let chosen: Date | null = $state(null);
	/** The long sections cut short, unless asked for in full. */
	const FEW: Record<string, number> = { done: 3, later: 6 };
	let whole: Record<string, boolean> = $state({});

	const groups = $derived(sections(agenda.all, session.now));
	const routines = $derived(agenda.items.filter((i) => i.kind === 'routine').sort((a, b) => a.created_ms - b.created_ms));
	const onDay = $derived.by(() => {
		const day = chosen;
		return day ? agenda.all.filter((i) => i.kind !== 'routine' && fallsOn(i, day)).sort((a, b) => a.at_ms! - b.at_ms!) : [];
	});
	$effect(() => {
		const item = agenda.shown && agenda.all.find((i) => i.id === agenda.shown);
		if (!active || !item) return;
		agenda.shown = null;
		open = item.id;
		// Its day, unless the list has it already.
		chosen = item.at_ms === undefined || groups.some((g) => g.id !== 'later' && g.items.includes(item)) ? null : startOfDay(new Date(item.at_ms));
	});
	const toggle = (id: string) => (open = open === id ? null : id);
	const dayOf = (id: string) =>
		id === 'today' ? startOfDay(session.now) : id === 'tomorrow' ? plusDays(session.now, 1) : undefined;
	const left = $derived(groups.filter((g) => g.id === 'late' || g.id === 'today').reduce((n, g) => n + g.items.length, 0));
	const date = $derived(session.now.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' }));
</script>

<svelte:window onkeydown={(e) => active && side.key(e)} />
<div class={['hb-body side-right agenda', side.on && 'alone']}>
	<div class="fold"><FoldButton fold={side} side="right" what="the month and the routines" keys /></div>
	<main class="hb-main">
		<div class="hb-column column">
			<header>
				<h1 class="hb-title">{date}</h1>
				<p class="hb-text">
					{!agenda.loaded ? '' : left === 0 ? 'Nothing left for today.' : left === 1 ? 'One thing for today.' : `${left} things for today.`}
				</p>
			</header>
			<QuickAdd day={chosen} focus={active} />
			{#if !chosen}<DayStrip now={session.now} />{/if}
			{#if chosen}
				<section>
					<h2 class="hb-label">{dayName(chosen, session.now)}<button class="all" onclick={() => (chosen = null)}>Show everything</button></h2>
					{#if onDay.length === 0}<p class="hb-hint none">Nothing on that day. What you add now goes there.</p>{/if}
					<ul>
						{#each onDay as i (i.id)}<AgendaRow item={i} day={chosen} open={open === i.id} ontoggle={() => toggle(i.id)} />{/each}
					</ul>
				</section>
			{:else}
				{#each groups as g (g.id)}
					<section>
						<h2 class={['hb-label', g.id === 'late' && 'late']}>{g.name} <span class="count">{g.items.length}</span></h2>
						<ul>
							{#each whole[g.id] ? g.items : g.items.slice(0, FEW[g.id] ?? g.items.length) as i (i.id)}
								<AgendaRow item={i} day={dayOf(g.id)} open={open === i.id} ontoggle={() => toggle(i.id)} />
							{/each}
						</ul>
						{#if g.items.length > (FEW[g.id] ?? g.items.length)}
							<button class="all" onclick={() => (whole[g.id] = !whole[g.id])}>{whole[g.id] ? 'Show less' : `Show all ${g.items.length}`}</button>
						{/if}
					</section>
				{:else}
					{#if agenda.loaded}
						<div class="empty">
							<p class="hb-heading">A clear head starts here</p>
							<p class="hb-text">
								Write anything you don't want to carry around, with or without a date. Hubio reminds you on time, and you can
								also just tell it: “remind me to call the dentist on Monday”.
							</p>
						</div>
					{/if}
				{/each}
			{/if}
		</div>
	</main>
	{#if !side.on}
		<aside class="hb-side">
			<Month items={agenda.all} {chosen} onchoose={(d) => (chosen = d)} />
			<Calendars />
			<Routines items={routines} />
		</aside>
	{/if}
</div>

<style>
	.agenda {
		position: relative;
		box-sizing: border-box;
		height: 100%;
		/* The system bar (layout) is laid over the top of the page. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: var(--hb-backdrop);
	}
	.agenda.alone {
		grid-template-columns: minmax(0, 1fr);
	}
	.agenda > :global(.hb-side) {
		padding-top: 2.75rem;
	}
	.fold {
		position: absolute;
		top: calc(var(--hb-topbar) + 0.375rem);
		right: 0.375rem;
		z-index: 2;
	}
	:global(.is-tight) .fold {
		display: none;
	}
	.column {
		gap: 1.5rem;
	}
	header {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	h2 {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		padding: 0 0.5rem 0.25rem;
	}
	h2.late {
		color: var(--hb-danger);
	}
	.count {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.none {
		padding: 0 0.5rem;
	}
	.all {
		padding: 0 0.5rem;
		border: 0;
		background: none;
		color: var(--hb-accent);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
	}
	.empty {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 2rem 0.5rem;
	}
	/* The month and the routines come after the list. */
	:global(.is-tight) .agenda {
		display: block;
		overflow-y: auto;
	}
	:global(.is-tight) .agenda > :global(*) {
		overflow: visible;
	}
	:global(.is-tight) .agenda > :global(.hb-side) {
		border-left: 0;
		border-top: 1px solid var(--hb-line);
	}
</style>
