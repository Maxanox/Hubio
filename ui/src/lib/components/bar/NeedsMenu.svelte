<script lang="ts">
	// The bell: how many answers the user owes, and, on a click, the requests
	// themselves with their buttons. They can come from a thread, from the chat
	// or from another hub, so no single page shows them all; this menu does.
	import { NEEDS_MENU, breadcrumb } from '#lib/breadcrumb.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import type { PendingRequest, Question, Resolution, Task } from '#lib';
	import ChoiceCard from '../ChoiceCard.svelte';
	import Counter from '../Counter.svelte';
	import ApprovalRow from '../hub/ApprovalRow.svelte';
	import GrowingMenu from './GrowingMenu.svelte';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';

	let chip: HTMLElement | undefined = $state();
	let from = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	let closing = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	/** The questions an agent asked, still without an answer. */
	const questions: { q: Question; t: Task }[] = $derived(
		session.tasks
			.filter((t) => t.state === 'suspended')
			.flatMap((t) => (t.questions ?? []).filter((q) => q.choice === undefined).map((q) => ({ q, t })))
	);
	const count = $derived(session.pending.length + questions.length);

	const open = $derived(breadcrumb.menu === NEEDS_MENU);
	$effect(() => {
		if (!open || !chip) return;
		clearTimeout(timer);
		closing = false;
		const r = chip.getBoundingClientRect();
		from = { x: r.x, y: r.y, width: r.width, height: r.height };
		return () => {
			closing = true;
			timer = setTimeout(() => {
				from = null;
				closing = false;
			}, 180);
		};
	});

	// One more request: the bell shakes once (not when the page arrives).
	let before: number | undefined;
	let ringing = $state(false);
	$effect(() => {
		if (before !== undefined && count > before) ringing = true;
		before = count;
	});

	async function answer(request: number, decision: Resolution) {
		await session.resolveRequest(request, decision);
		// The last one answered: nothing left to look at.
		if (!session.pending.length && !questions.length) breadcrumb.close();
	}
	/** Where it was asked: its thread, or the conversation with Hubio. */
	function view(id: number) {
		breadcrumb.pass();
		if (session.threads.some((t) => t.id === id || t.turn === id)) session.openThread(id);
		else session.openConversationOf(id);
	}
	const hubOf = (p: PendingRequest) => session.tasks.find((t) => t.id === p.task)?.hub;
	function keydown(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		e.preventDefault();
		breadcrumb.close();
	}
</script>

<svelte:window onkeydown={keydown} />

<button
	bind:this={chip}
	class={['chip', open && 'open', count > 0 && 'alert']}
	aria-haspopup="menu"
	aria-expanded={open}
	title={count > 0 ? `${count} waiting for your answer` : 'Nothing is waiting for you'}
	onclick={() => breadcrumb.open(NEEDS_MENU)}
>
	{#if count > 0}
		<span class={['inline-flex', ringing && 'hb-nudge']} onanimationend={() => (ringing = false)}>
			<BellRingIcon class="size-3.5" color={ink.warn} />
		</span>
		<Counter value={count} />
	{:else}
		<BellIcon class="size-3.5" color={ink.muted} />
	{/if}
</button>

{#if from}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="scrim" onclick={() => breadcrumb.close()}></div>
	<GrowingMenu {from} {closing}>
		<div class="needs">
			<p class="hb-row-title head">{count > 0 ? 'Waiting for you' : 'Nothing is waiting for you'}</p>
			{#if count > 0}
				<div class="list">
					{#each session.pending as p (p.request)}
						<ApprovalRow request={p} agentName={session.name} inHub={!!hubOf(p)} hub={session.hubName(hubOf(p))} onresolve={answer} onopen={view} />
					{/each}
					{#each questions as { q, t } (q.request)}
						<ChoiceCard question={q} title={t.title ?? t.description} onanswered={() => session.refresh()} />
					{/each}
				</div>
			{:else}
				<p class="hb-hint none">When an agent needs your go-ahead or an answer, it shows here.</p>
			{/if}
		</div>
	</GrowingMenu>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 39;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-variant-numeric: tabular-nums;
	}
	.chip:hover,
	.chip.open {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.chip.alert {
		background: var(--hb-warn-soft);
		font-weight: 500;
		color: var(--hb-warn);
	}
	.needs {
		width: 25rem;
		padding: 0.5rem;
	}
	.head {
		padding: 0.25rem 0.25rem 0.5rem;
	}
	.none {
		padding: 0 0.25rem 0.25rem;
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		max-height: 26rem;
		overflow-y: auto;
	}
</style>
