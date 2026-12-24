<script lang="ts">
	import { proposal } from '#lib/hubs.js';
	import { session } from '#lib/session.svelte.js';
	// Les threads : les tâches menées par les agents (lancées par Hubio ou
	// par vous), rangées par état. Ceux qui vous attendent passent en premier,
	// avec l'accord à donner sur place.
	import type { PendingRequest, Resolution, Task } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import Counter from '../Counter.svelte';
	import { liveList } from '#lib/live-list.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.svelte.js';
	import { threadTitle } from '#lib/thread-list.js';

	let {
		threads,
		pending,
		agentName,
		hubName,
		onopen,
		onresolve
	}: {
		threads: Task[];
		pending: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		/** Le nom du hub d'un thread (sur l'accueil, où les hubs se mêlent). */
		hubName?: (id?: string) => string | undefined;
		onopen: (id: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
	} = $props();

	const waitingThreads = $derived(
		threads.filter((t) => t.state === 'suspended' && t.suspended !== 'paused')
	);
	const running = $derived(threads.filter((t) => t.state === 'running'));
	const idle = $derived(
		threads.filter((t) => t.state === 'suspended' && t.suspended === 'paused')
	);
	const resolved = $derived(
		threads
			.filter((t) => t.state === 'done' || t.state === 'cancelled' || t.state === 'failed')
			.sort((a, b) => b.id - a.id)
			.slice(0, 5)
	);

	const sections = $derived([
		{ key: 'pending', title: 'Waiting for you', items: waitingThreads, empty: 'No thread is waiting for you.' },
		{ key: 'running', title: 'Running', items: running, empty: '' },
		{ key: 'idle', title: 'Idle', items: idle, empty: '' },
		{ key: 'resolved', title: 'Resolved', items: resolved, empty: '' }
	]);

	const status = (t: Task): string => {
		if (t.state === 'suspended')
			return t.suspended === 'budget'
				? 'paused at its limit'
				: t.suspended === 'paused'
					? 'paused'
					: t.questions?.some((q) => q.choice === undefined)
						? 'needs your answer'
						: 'needs your approval';
		return { running: 'running', done: 'done', cancelled: 'stopped', failed: 'failed' }[t.state];
	};

	// Un thread où l'on a écrit : l'accord attendu est celui de son dernier tour.
	const requestOf = (t: Task) => pending.find((p) => p.task === (t.turn ?? t.id));
</script>

<section id="threads" class="threads" use:liveList>
	<header class="header">
		<h2>Threads</h2>
		{#if threads.length > 0}<span class="total"><Counter value={threads.length} /></span>{/if}
	</header>
	{#if threads.length === 0}
		<p class="empty">
			No threads yet. Ask Hubio for something: it will hand the work to the right agent.
		</p>
	{/if}
	{#each sections as s (s.key)}
		{#if s.items.length > 0 || (s.key === 'pending' && threads.length > 0)}
			<div class="group">
				<h3 class="title">
					{#if s.key === 'pending' && s.items.length > 0}<span class="point"></span>{/if}
					{#if s.key === 'running'}<span class="point work hb-breathe"></span>{/if}
					{s.title}
					{#if s.items.length > 0}<span class="count"><Counter value={s.items.length} /></span>{/if}
				</h3>
				{#if s.items.length === 0}
					<p class="nothing">{s.empty}</p>
				{/if}
				{#each s.items as t (t.id)}
					{@const p = requestOf(t)}
					<article data-live={t.id} class={['card', s.key === 'pending' && 'pending', s.key === 'resolved' && 'finished']}>
						<button class="body" onclick={() => onopen(t.id)} title="Open the thread's log">
							<AppIcon id={t.agent ?? ''} kind="agent" size="sm" />
							<span class="flex min-w-0 flex-1 flex-col text-left">
								<span class="description" title={t.description}>{threadTitle(t)}</span>
								<span class="meta">
									<span class="truncate">{agentName(t.agent) ?? 'no agent'}</span>
									<span class="sep">·</span>
									<span class={['flex-none', s.key === 'pending' && 'hot']}>{status(t)}</span>
									<!-- Pas de budget affiché : un thread n'en a plus (décision 31). -->
									{#if t.hub && hubName}
										<span class="hub" title="Hub {hubName(t.hub)}">{hubName(t.hub)}</span>
									{/if}
								</span>
							</span>
						</button>
						{#if p}
							<div class="request">
								<p title={proposal(p, session.hubName)}>{proposal(p, session.hubName)}</p>
								<div class="flex gap-2">
									<button class="button yes" onclick={() => onresolve(p.request, 'once')}>
										<CheckIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Allow
									</button>
									<button class="button no" onclick={() => onresolve(p.request, 'deny')}>
										<XIcon class="size-3.5" color={ink.muted} /> Deny
									</button>
								</div>
							</div>
						{/if}
					</article>
				{/each}
			</div>
		{/if}
	{/each}
</section>

<style>
	.threads {
		display: flex;
		flex-direction: column;
		gap: 1.5rem;
	}
	.header {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
	}
	.header h2 {
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
		color: var(--hb-text);
	}
	.total,
	.count {
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.empty,
	.nothing {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.nothing {
		padding: 0 0.5rem;
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0 0.5rem 0.25rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.point.work {
		background: var(--hb-accent);
	}
	.card {
		display: flex;
		flex-direction: column;
		border-radius: var(--hb-radius-md);
		border: 1px solid transparent;
	}
	.card:hover {
		background: var(--hb-surface);
	}
	.card.pending {
		margin-bottom: 0.25rem;
		background: var(--hb-surface);
		border-color: var(--hb-line);
	}
	.card.finished .description {
		color: var(--hb-text-2);
	}
	.body {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.5rem;
		color: var(--hb-text);
		cursor: pointer;
		text-align: left;
		border-radius: var(--hb-radius-md);
	}
	.body:focus-visible {
		outline: 1px solid var(--hb-accent);
	}
	.description {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.35;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		display: flex;
		align-items: baseline;
		gap: 0.3rem;
		margin-top: 0.125rem;
		font-size: var(--hb-text-xs);
		line-height: 1.35;
		color: var(--hb-text-3);
	}
	.hot {
		color: var(--hb-warn);
	}
	.hub {
		margin-left: auto;
		flex: none;
		max-width: 7rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text-3);
	}
	.request {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		margin: 0 0.5rem;
		padding: 0.625rem 0 0.5rem;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	/* Trois lignes au plus ; la raison entière est dans le fil du thread. */
	.request p {
		max-height: 4.5em;
		overflow: hidden;
	}
	.button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 0.35rem;
		height: 1.875rem;
		padding: 0 0.75rem;
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
		font-weight: 500;
		cursor: pointer;
	}
	.yes {
		background: var(--hb-text);
		color: var(--hb-on-light);
	}
	.yes:hover {
		background: var(--hb-text-strong);
	}
	.no {
		color: var(--hb-text-2);
		border: 1px solid var(--hb-line-strong);
	}
	.no:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
</style>
