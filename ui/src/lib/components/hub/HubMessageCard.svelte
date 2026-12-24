<script lang="ts">
	// Hubio wants to write from one hub's conversation to another's
	// (hub_message): the exact message, then once, always between these two
	// hubs, or not. Always is an exception of Settings › Safety.
	import type { Resolution } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import SendIcon from '@lucide/svelte/icons/send';
	import HubIcon from './HubIcon.svelte';
	import { n } from './Block.svelte';

	let {
		text,
		from,
		writer,
		to,
		untrusted = false,
		always,
		onanswer
	}: {
		text: string;
		/** The name of the conversation it leaves from. */
		from: string;
		/** The connected agent that writes, when it isn't Hubio. */
		writer?: string;
		/** The identifier of the hub it goes to. */
		to: string;
		/** The reply that wrote it read untrusted content. */
		untrusted?: boolean;
		/** "Always" makes sense here (not on a card asked by a label). */
		always: boolean;
		onanswer: (decision: Resolution) => void;
	} = $props();

	const target = $derived(session.hubName(to));
</script>

<div class="card" role="group" aria-label="Send this message to {target}?">
	<p class="title">
		<HubIcon id={to} name={target} size="sm" />
		<span>{#if writer}Let {writer} send{:else}Send{/if} this message to <b>{target}</b>?</span>
	</p>
	<p class="text">{text}</p>
	{#if untrusted}<p class="risk">Written after reading untrusted content.</p>{/if}
	<div class="actions">
		<button class="hb-btn primary" onclick={() => onanswer('once')}>
			<SendIcon class="size-3.5" color={ink.onLight} data-n={n()} /> Send once
		</button>
		{#if always}
			<button
				class="hb-btn"
				title="{writer ?? `Hubio in ${from}`} writes to {target} without asking. Remove it any time in Settings › Safety › Exceptions"
				onclick={() => onanswer('always')}>Always from {from} to {target}</button
			>
		{/if}
		<button class="hb-btn quiet" onclick={() => onanswer('deny')}>Don't send</button>
	</div>
</div>

<style>
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		padding: 0.75rem 0.875rem;
		border-radius: var(--hb-radius-md);
		border: 1px dashed var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.title {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.title b {
		font-weight: 500;
		color: var(--hb-text);
	}
	.text {
		margin: 0;
		max-height: 14rem;
		overflow-y: auto;
		padding-left: 0.75rem;
		border-left: 2px solid var(--hb-line-strong);
		font-size: var(--hb-text-md);
		line-height: 1.5;
		color: var(--hb-text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.risk {
		margin: 0;
		font-size: var(--hb-text-xs);
		color: var(--hb-danger);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
	}
</style>
