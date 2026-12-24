<script lang="ts">
	// What floats above the message field once one has scrolled up a
	// conversation: where the agent is in its task list (a click brings the
	// list into view), and the button back to the latest message. While the
	// agent works, that button's arrow gives way to the three dots that mean
	// "at work" everywhere else; pointing at it shows the arrow again.
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import { ink } from '#lib/palette.svelte.js';
	import type { CurrentWork } from '#lib/todo-lists.js';
	import { n } from './hub/Block.svelte';

	let {
		work,
		working = false,
		agent = 'Hubio',
		ondown,
		onlist
	}: {
		/** The list the agent is on, if it published one. */
		work?: CurrentWork;
		/** The agent is at work now (not waiting for the user). */
		working?: boolean;
		agent?: string;
		ondown: () => void;
		onlist: (id: string) => void;
	} = $props();

	const label = $derived(working ? `${agent} is working: scroll to the latest message` : 'Scroll to the latest message');
</script>

<div class={['status hb-rise-in', work && 'with-work']}>
	{#if work}
		<button type="button" class="pill work" title="Show the task list" onclick={() => onlist(work.id)}>
			<span class="mark" aria-hidden="true"></span>
			<span class="step">{work.step}</span>
			<span class="count">{work.done}/{work.total} done</span>
			{#if work.others > 0}<span class="count">+{work.others} {work.others === 1 ? 'list' : 'lists'}</span>{/if}
		</button>
	{/if}
	<button type="button" class={['pill down', working && 'working']} aria-label={label} title={label} onclick={ondown}>
		<span class="arrow"><ArrowDownIcon class="size-4" color={ink.text} data-n={n()} /></span>
		{#if working}<span class="hb-dots" aria-hidden="true"><i></i><i></i><i></i></span>{/if}
	</button>
</div>

<style>
	.status {
		display: flex;
		justify-content: center;
		align-items: center;
		gap: 0.375rem;
		min-width: 0;
		max-width: 100%;
		/* Clicks go through between the pills, to the conversation. */
		pointer-events: none;
	}
	/* With a task in it, a row of its own above the context chips. */
	.status.with-work {
		order: -1;
		flex: 1 0 100%;
	}
	.pill {
		pointer-events: auto;
		display: inline-flex;
		align-items: center;
		height: 2rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-menu);
		box-shadow: 0 0.375rem 1.25rem rgb(0 0 0 / 0.35);
		color: var(--hb-text);
		font-family: inherit;
		font-size: var(--hb-text-sm);
		white-space: nowrap;
		cursor: pointer;
		transition: border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.pill:hover {
		border-color: var(--hb-text-3);
	}
	.work {
		gap: 0.5rem;
		min-width: 0;
		max-width: 28rem;
		padding: 0 0.75rem;
	}
	/* Still: the dots of the button beside it already say it is alive. */
	.mark {
		flex: none;
		width: 0.875rem;
		height: 0.875rem;
		box-sizing: border-box;
		border-radius: 50%;
		border: 1.5px solid var(--hb-accent);
		border-right-color: transparent;
	}
	.step {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.count {
		flex: none;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.down {
		position: relative;
		flex: none;
		justify-content: center;
		width: 2rem;
		padding: 0;
	}
	.arrow,
	.down .hb-dots {
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	.arrow {
		display: inline-flex;
	}
	.down .hb-dots {
		position: absolute;
		inset: 0;
		justify-content: center;
	}
	.working .arrow,
	.working:hover .hb-dots,
	.working:focus-visible .hb-dots {
		opacity: 0;
	}
	.working:hover .arrow,
	.working:focus-visible .arrow {
		opacity: 1;
	}
</style>
