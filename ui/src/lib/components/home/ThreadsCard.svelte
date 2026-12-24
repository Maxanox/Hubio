<script lang="ts">
	// The Threads card of the Home page: what needs you (answered in place),
	// what is working, what is done, like Claude's thread list (see
	// ../threads/ThreadList).
	import type { PendingRequest, Resolution, Task } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { n } from '../hub/Block.svelte';
	import ThreadList from '../threads/ThreadList.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let {
		threads,
		pending,
		hubName,
		onopen,
		onresolve,
		onall
	}: {
		threads: Task[];
		pending: PendingRequest[];
		hubName: (id?: string) => string | undefined;
		onopen: (id: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
		onall: () => void;
	} = $props();
</script>

<section id="threads" class="card">
	<header class="head">
		<h2>Threads</h2>
		<button class="all" onclick={onall}>
			All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} />
		</button>
	</header>

	{#if threads.length === 0}
		<p class="empty">No threads yet. Ask Hubio for something and it will show up here.</p>
	{:else}
		<ThreadList {threads} tasks={session.tasks} {pending} {hubName} actions doneShown={4} {onopen} {onresolve} />
	{/if}
</section>

<style>
	.card {
		display: flex;
		flex-direction: column;
		min-height: 0;
		overflow-y: auto;
		padding: 1.1rem 0.6rem 1rem;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.head {
		display: flex;
		align-items: center;
		padding: 0 0.5rem;
		margin-bottom: 0.25rem;
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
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
	.empty {
		margin: 0.5rem 0.5rem 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>
