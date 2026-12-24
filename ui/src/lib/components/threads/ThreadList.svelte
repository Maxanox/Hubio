<script lang="ts">
	// The list of threads in the Threads card (Super+K and Home): what touches
	// the page you are on comes first (« Here · hub »), then the rest grouped
	// by state, like Claude's list: Needs you, Working, Done, with their count.
	// Done folds with its chevron, and shows its latest few.
	import type { PendingRequest, Resolution, Task } from '#lib';
	import { onMount } from 'svelte';
	import { liveList } from '#lib/live-list.js';
	import { n } from '#lib/svg-number.js';
	import { ink } from '#lib/palette.svelte.js';
	import { groupByState, withKinds } from '#lib/thread-list.js';
	import ThreadRow from './ThreadRow.svelte';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';

	let {
		threads,
		tasks,
		pending,
		hubName,
		here,
		hereName,
		actions = false,
		doneShown = 5,
		onopen,
		onresolve
	}: {
		/** The threads (folded: one per thread, see #lib/threads.js). */
		threads: Task[];
		/** All tasks, to tell a queued thread. */
		tasks: Task[];
		pending: PendingRequest[];
		hubName: (id?: string) => string | undefined;
		/** The hub of the page you are on: its threads come first. */
		here?: string;
		hereName?: string;
		/** Allow / Deny on a thread that waits for an approval. */
		actions?: boolean;
		/** Done threads shown before « N more done ». */
		doneShown?: number;
		onopen: (id: number) => void;
		onresolve?: (request: number, decision: Resolution) => void;
	} = $props();

	// The ages tick every half minute.
	let now = $state(Date.now());
	onMount(() => {
		const i = setInterval(() => (now = Date.now()), 30_000);
		return () => clearInterval(i);
	});

	const all = $derived(withKinds(threads, tasks));
	const hereItems = $derived(here ? all.filter((x) => x.t.hub === here) : []);
	const groups = $derived(groupByState(here ? all.filter((x) => x.t.hub !== here) : all));

	let doneOpen = $state(true);
	let doneAll = $state(false);
	const chevron = n();
</script>

<div class="list" use:liveList>
	{#if hereItems.length > 0}
		<p class="group here">Here · {hereName ?? hubName(here)}</p>
		<div class="here-box">
			{#each hereItems as { t, kind } (t.id)}
				<ThreadRow {t} {kind} {pending} {now} {actions} {onopen} {onresolve} />
			{/each}
		</div>
		{#if groups.length > 0}<p class="group elsewhere">Elsewhere</p>{/if}
	{/if}

	{#each groups as g (g.key)}
		{#if g.key === 'done'}
			<button class={['group', 'fold', hereItems.length > 0 && 'sub']} onclick={() => (doneOpen = !doneOpen)} aria-expanded={doneOpen}>
				{g.label} · {g.items.length}
				<span class={['chev', !doneOpen && 'shut']}><ChevronDownIcon class="size-3.5" color={ink.faint} data-n={chevron} /></span>
			</button>
		{:else}
			<p class={['group', g.key, hereItems.length > 0 && 'sub']}>{g.label} · {g.items.length}</p>
		{/if}
		{#if g.key !== 'done' || doneOpen}
			{@const shown = g.key === 'done' && !doneAll ? g.items.slice(0, doneShown) : g.items}
			{#if g.key === 'waiting' && actions}
				{#each shown as { t, kind } (t.id)}
					<div class="needs-you">
						<ThreadRow {t} {kind} {pending} {now} actions where={hubName(t.hub)} {onopen} {onresolve} />
					</div>
				{/each}
			{:else}
				{#each shown as { t, kind } (t.id)}
					<ThreadRow {t} {kind} {pending} {now} where={hubName(t.hub)} {onopen} {onresolve} />
				{/each}
			{/if}
			{#if g.key === 'done' && g.items.length > shown.length}
				<button class="more" onclick={() => (doneAll = true)}>{g.items.length - shown.length} more done</button>
			{/if}
		{/if}
	{/each}
</div>

<style>
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	.group {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		margin: 0.85rem 0.5rem 0.2rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
		text-align: left;
	}
	.list > .group:first-child {
		margin-top: 0.25rem;
	}
	.group.here {
		color: var(--hb-accent);
	}
	.group.waiting {
		color: var(--hb-warn);
	}
	.group.sub {
		margin-top: 0.5rem;
	}
	.fold {
		cursor: pointer;
	}
	.fold:hover {
		color: var(--hb-text-2);
	}
	.chev {
		display: flex;
		transition: transform 200ms ease;
	}
	.chev.shut {
		transform: rotate(-90deg);
	}
	.here-box {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		padding: 0.125rem;
		border: 1px solid var(--hb-line);
		border-radius: 0.75rem;
		background: var(--hb-surface);
	}
	.needs-you {
		margin-bottom: 0.25rem;
		border: 1px solid var(--hb-warn-line);
		border-radius: 0.75rem;
		background: var(--hb-warn-soft);
	}
	.more {
		align-self: flex-start;
		margin: 0.25rem 0 0 calc(0.5rem + 18px + 0.625rem);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.more:hover {
		color: var(--hb-text-2);
	}
</style>
