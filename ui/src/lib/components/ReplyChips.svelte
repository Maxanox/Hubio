<script lang="ts">
	// The replies to selected passages (SelectionReply.svelte), waiting inside
	// the conversation's field: they all go out with the next message.
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.svelte.js';
	import { excerpt } from '#lib/app-context.js';
	import type { QuotedReply } from '#lib/quotes.js';
	import { n } from './hub/Block.svelte';

	let { replies, onremove }: { replies: QuotedReply[]; onremove: (key: number) => void } = $props();
</script>

{#if replies.length > 0}
	<div class="replies">
		{#each replies as r (r.key)}
			<div class="reply-chip hb-rise-in" title={`“${excerpt(r.quote, 300)}”\n\n${r.reply}`}>
				<span class="text">
					<span class="own">{excerpt(r.reply, 80)}</span>
					<span class="passage">{excerpt(r.quote, 60)}</span>
				</span>
				<button type="button" aria-label="Remove this reply" title="Remove this reply" onclick={() => onremove(r.key)}>
					<XIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
			</div>
		{/each}
	</div>
{/if}

<style>
	/* A full row above the text, in a field that wraps (.has-replies). */
	.replies {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
		flex: 0 0 100%;
		min-width: 0;
		max-height: 9rem;
		overflow-y: auto;
	}
	.reply-chip {
		display: flex;
		align-items: flex-start;
		gap: 0.375rem;
		box-sizing: border-box;
		max-width: 15rem;
		padding: 0.4375rem 0.375rem 0.4375rem 0.75rem;
		border-radius: 0.625rem;
		background: var(--hb-surface-strong);
	}
	.text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 1.4;
	}
	.own,
	.passage {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.own {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
	}
	.passage {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	button {
		display: inline-flex;
		flex: none;
		padding: 0.1875rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
	button:hover {
		background: var(--hb-surface-hover);
	}
</style>
