<script lang="ts">
	// What there is to know in this hub: Hubio's words, or the facts alone
	// while it hasn't written any. And who composed the page.
	import type { Board, BoardAction } from '#lib/board.js';
	import { when } from '#lib/hubs.js';
	import HubioMark from '../home/HubioMark.svelte';

	let {
		board,
		now,
		onact,
		ontile
	}: {
		board: Board;
		now: Date;
		onact: (action: BoardAction) => void;
		/** Shows the tile a fact is about. */
		ontile: (id: string) => void;
	} = $props();
</script>

{#if board.brief || board.glance.length || board.working}
	<section class="brief">
		<span class="mark"><HubioMark size="sm" /></span>
		<div class="words">
			{#if board.brief}
				<p class="headline">{board.brief.headline}</p>
				{#if board.brief.points.length}
					<ul>
						{#each board.brief.points as p, i (i)}<li>{p}</li>{/each}
					</ul>
				{/if}
			{:else}
				<p class="facts">
					{#each board.glance as g (g.tile + g.text)}
						<button class={g.tone} onclick={() => ontile(g.tile)}>{g.text}</button>
					{/each}
				</p>
			{/if}
		</div>
		<span class="by">
			{#if board.working}
				Hubio is looking at this hub…
			{:else if board.rests && !board.brief}
				<span title="The free or paid limit of your cloud model is reached. Hubio tries again in an hour.">Your model's limit is reached</span>
			{:else if board.mode === 'hubio' || board.brief}
				{board.brief ? `${board.brief.by ?? 'Hubio'}, ${when(board.brief.at_ms, now)}` : 'Arranged by Hubio'}
				{#if board.undo}<button onclick={() => onact('undo')}>Undo</button>{/if}
			{/if}
			{#if board.names_only && !board.working}
				<button
					onclick={() => onact('tell')}
					title="Hubio knows the names of what is here, not what the files say. Let it read this hub, and what they say goes to your cloud model when it composes this page and your Home."
				>Let Hubio read this hub</button>
			{/if}
		</span>
	</section>
{/if}

<style>
	.brief {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
		margin: -0.25rem 0 1.25rem;
	}
	.mark {
		flex: none;
		margin-top: 0.1875rem;
	}
	.words {
		flex: 1;
		min-width: 0;
	}
	p,
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.headline {
		font-size: 1.125rem;
		font-weight: 550;
		line-height: 1.4;
		letter-spacing: -0.01em;
		color: var(--hb-text);
		max-width: 62rem;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		margin-top: 0.375rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.facts {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
	}
	.facts button {
		padding: 0.1875rem 0.625rem;
		border: 0;
		border-radius: 1rem;
		background: var(--hb-surface-hover);
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		cursor: pointer;
	}
	.facts button:hover {
		background: var(--hb-surface-strong);
	}
	.facts .bad {
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.facts .soon {
		background: var(--hb-accent-soft);
	}
	.by {
		flex: none;
		display: flex;
		gap: 0.5rem;
		margin-top: 0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.by button {
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		font-size: inherit;
		color: var(--hb-text-2);
		cursor: pointer;
	}
	.by button:hover {
		color: var(--hb-text);
	}
</style>
