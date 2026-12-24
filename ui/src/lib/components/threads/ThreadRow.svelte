<script lang="ts">
	// One thread in a list, the way Claude lists its threads: a short title,
	// one line under it (the step in progress, what it waits for, how it
	// ended), its age on the right, or a dot when there is something new.
	// A thread that needs you can be answered in place (Allow / Deny).
	import type { PendingRequest, Resolution, Task } from '#lib';
	import { n } from '#lib/svg-number.js';
	import { ink } from '#lib/palette.svelte.js';
	import {
		age,
		isUnread,
		pendingOf,
		progress,
		statusLine,
		threadTitle,
		type ThreadKind
	} from '#lib/thread-list.js';

	let {
		t,
		kind,
		pending,
		now,
		where,
		actions = false,
		onopen,
		onresolve
	}: {
		t: Task;
		kind: ThreadKind;
		pending: PendingRequest[];
		/** The current time, ticked by the list (for the age). */
		now: number;
		/** The hub's name, when the list mixes hubs. */
		where?: string;
		/** Show Allow / Deny under a thread that waits for an approval. */
		actions?: boolean;
		onopen: (id: number) => void;
		onresolve?: (request: number, decision: Resolution) => void;
	} = $props();

	const line = $derived(statusLine(t, kind, pending));
	const steps = $derived(kind === 'working' ? progress(t) : null);
	const unread = $derived(isUnread(t, kind, now));
	const request = $derived(actions && kind === 'waiting' ? pendingOf(t, pending) : undefined);
	const ended = $derived(kind === 'done' || kind === 'stopped');
	// One SVG number per row and state (Servo draws only one of two identical SVGs).
	const num = n();
</script>

<div class={['row', kind, ended && 'ended']} data-live={t.id}>
	<button class="main" onclick={() => onopen(t.id)} title={t.description}>
		<span class="icon" aria-hidden="true">
			{#if kind === 'working'}
				<svg viewBox="0 0 18 18" width="18" height="18" data-n={num}>
					<circle cx="9" cy="9" r="6.5" fill="none" stroke={ink.accent} stroke-opacity="0.25" stroke-width="1.6" />
					<path d="M9 2.5a6.5 6.5 0 0 1 6.5 6.5" fill="none" stroke={ink.accent} stroke-width="1.6" stroke-linecap="round" />
				</svg>
			{:else if kind === 'waiting'}
				<svg viewBox="0 0 18 18" width="18" height="18" data-n={num}>
					<circle cx="9" cy="9" r="6.5" fill={ink.warn} fill-opacity="0.16" stroke={ink.warn} stroke-width="1.6" />
					<circle cx="9" cy="9" r="2" fill={ink.warn} />
				</svg>
			{:else if kind === 'done'}
				<svg viewBox="0 0 18 18" width="18" height="18" data-n={num}>
					<circle cx="9" cy="9" r="6.5" fill="none" stroke={ink.ok} stroke-opacity="0.6" stroke-width="1.6" />
					<path d="M6 9.2l2 2 4-4.2" fill="none" stroke={ink.ok} stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
				</svg>
			{:else if kind === 'queued' || kind === 'paused'}
				<svg viewBox="0 0 18 18" width="18" height="18" data-n={num}>
					<circle cx="9" cy="9" r="6.5" fill="none" stroke={ink.faint} stroke-width="1.6" stroke-dasharray="2 3" />
				</svg>
			{:else}
				<svg viewBox="0 0 18 18" width="18" height="18" data-n={num}>
					<circle cx="9" cy="9" r="6.5" fill="none" stroke={ink.faint} stroke-width="1.6" />
					<path d="M6.5 9h5" stroke={ink.muted} stroke-width="1.6" stroke-linecap="round" />
				</svg>
			{/if}
		</span>
		<span class="text">
			<span class="title">{threadTitle(t)}</span>
			<span class="line">{[line, where].filter(Boolean).join(' · ')}</span>
		</span>
		{#if unread}
			<span class="new" title="New since you last opened it"></span>
		{:else}
			<span class="age">{age(t.updated_ms, now)}</span>
		{/if}
	</button>
	{#if steps}
		<span class="gauge" title="{steps[0]} of {steps[1]} steps">
			{#each Array(steps[1]) as _, i (i)}<i class={[i < steps[0] && 'on']}></i>{/each}
		</span>
	{/if}
	{#if request && onresolve}
		<div class="actions">
			<button class="hb-btn primary small" onclick={() => onresolve(request.request, 'once')}>Allow</button>
			<button class="hb-btn small" onclick={() => onresolve(request.request, 'deny')}>Deny</button>
		</div>
	{/if}
</div>

<style>
	.row {
		display: flex;
		flex-direction: column;
		border-radius: 0.625rem;
	}
	.row:hover {
		background: var(--hb-surface);
	}
	.main {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		width: 100%;
		padding: 0.5rem;
		text-align: left;
		color: var(--hb-text);
		border-radius: 0.625rem;
		cursor: pointer;
	}
	.main:focus-visible {
		outline: 1px solid var(--hb-accent);
	}
	.icon {
		flex: none;
		display: flex;
		width: 18px;
		height: 18px;
		margin-top: 1px;
	}
	.text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 0.1rem;
	}
	.title,
	.line {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.title {
		font-size: var(--hb-text-md);
		font-weight: 500;
		line-height: 1.35;
	}
	.ended .title {
		color: var(--hb-text-2);
	}
	.line {
		font-size: var(--hb-text-sm);
		line-height: 1.4;
		color: var(--hb-text-3);
	}
	.waiting .line {
		color: var(--hb-warn);
	}
	.age {
		flex: none;
		padding-top: 0.15rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.new {
		flex: none;
		width: 0.45rem;
		height: 0.45rem;
		margin: 0.4rem 0.1rem 0 0.5rem;
		border-radius: 50%;
		background: var(--hb-accent);
	}
	.gauge {
		display: flex;
		gap: 3px;
		height: 3px;
		margin: -0.1rem 0.5rem 0.5rem calc(0.5rem + 18px + 0.625rem);
	}
	.gauge i {
		flex: 1;
		border-radius: 2px;
		background: var(--hb-surface-strong);
		transition: background-color 360ms ease;
	}
	.gauge i.on {
		background: var(--hb-accent);
	}
	.actions {
		display: flex;
		gap: 0.4rem;
		margin: 0 0.5rem 0.6rem calc(0.5rem + 18px + 0.625rem);
	}
	.small {
		height: 1.75rem;
		padding: 0 0.8rem;
	}
</style>
