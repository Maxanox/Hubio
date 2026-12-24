<script lang="ts">
	// The trace of a message between hubs, in the conversation that sent it:
	// "Sent to Lisbon trip" under the reply that wrote it, then "2 messages
	// with Lisbon trip" above the reply that brings the answer. A click
	// unfolds the exact messages, and leads to the other conversation.
	import type { Task } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import HubIcon from './hub/HubIcon.svelte';
	import Reply from './Reply.svelte';
	import { n } from './hub/Block.svelte';

	let {
		message,
		back = false
	}: {
		/** The task the message started in the other hub. */
		message: Task;
		/** Above the reply that brings the answer, not under the one that sent it. */
		back?: boolean;
	} = $props();

	let unfolded = $state(false);
	const hub = $derived(message.conversation ?? '');
	const name = $derived(session.hubName(message.conversation));
	const answer = $derived(message.message?.answer);
	const status = $derived.by(() => {
		if (back || answer !== undefined) return '';
		if (message.state === 'cancelled') return 'stopped';
		if (message.state === 'failed') return 'failed';
		if (session.waitingTasks.has(message.id)) return 'needs you there';
		if (message.suspended === 'budget') return 'paused at its limit';
		if (message.suspended === 'paused') return 'paused';
		return 'waiting for the answer';
	});
</script>

<div class="between">
	<button class="line" aria-expanded={unfolded} onclick={() => (unfolded = !unfolded)}>
		<span class="what">{back && answer ? '2 messages with' : 'Sent to'}</span>
		<HubIcon id={hub} {name} size="xs" />
		<span class="name">{name}</span>
		{#if status}<span class="status">· {status}</span>{/if}
		{#if unfolded}<ChevronDownIcon class="size-3.5" color={ink.faint} data-n={n()} />{:else}<ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} />{/if}
	</button>
	{#if unfolded}
		<div class="messages hb-enter">
			<p class="who">{message.message?.from_agent ?? `Hubio, from ${session.hubName(message.message?.from_hub)}`}</p>
			<p class="text">{message.description}</p>
			{#if answer}
				<p class="who">Hubio, in {name}</p>
				<div class="text"><Reply text={answer} streaming={false} onthread={(id) => session.openThread(id)} /></div>
			{/if}
			<button class="open" onclick={() => session.openConversation(message.conversation)}>Open the conversation in {name}</button>
		</div>
	{/if}
</div>

<style>
	.between {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.375rem;
		min-width: 0;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		max-width: 100%;
		margin: 0;
		padding: 0.125rem 0;
		border: 0;
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-3);
		text-align: left;
		cursor: pointer;
	}
	.what,
	.status {
		flex: none;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.line:hover .name,
	.line:focus-visible .name {
		color: var(--hb-text);
	}
	.messages {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.25rem;
		padding-left: 0.75rem;
		border-left: 2px solid var(--hb-line-strong);
	}
	.who {
		margin: 0;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.text {
		margin: 0 0 0.375rem;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
		overflow-wrap: anywhere;
	}
	/* The answer reads as a quote here, not as this conversation's reply. */
	.text :global(.reply-md) {
		font-size: inherit;
		line-height: inherit;
		color: inherit;
	}
	p.text {
		white-space: pre-wrap;
	}
	.open {
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		text-decoration: underline;
		cursor: pointer;
	}
	.open:hover {
		color: var(--hb-text);
	}
</style>
