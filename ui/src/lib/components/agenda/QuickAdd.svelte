<script lang="ts">
	// One line to add anything: what is understood shows under the field
	// while typing, and Enter keeps it.
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { draftOf, repeatText, whenText } from '#lib/agenda.js';
	import { readWhen } from '#lib/when.js';
	import type { AgendaKind } from '#lib';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import CircleIcon from '@lucide/svelte/icons/circle';
	import RepeatIcon from '@lucide/svelte/icons/repeat';

	let {
		compact = false,
		focus = false,
		day = null,
		hub,
		placeholder = 'Call mum tomorrow at 5pm, lunch with Sam on Friday at noon…'
	}: {
		compact?: boolean;
		/** Takes the keyboard as soon as it is true (its page is shown). */
		focus?: boolean;
		/** The day chosen in the month: used when the line gives none. */
		day?: Date | null;
		/** The hub it is for. */
		hub?: string;
		placeholder?: string;
	} = $props();

	let text = $state('');
	let forced: Exclude<AgendaKind, 'routine'> | null = $state(null);
	let error = $state('');
	let busy = false;
	let field: HTMLInputElement | undefined = $state();
	$effect(() => {
		if (focus) setTimeout(() => field?.focus({ preventScroll: true }), 60);
	});

	const reading = $derived.by(() => {
		const r = readWhen(text, session.now);
		return !r.at && day && text.trim() ? { ...r, at: day, allDay: true } : r;
	});
	const kind = $derived(reading.at ? (forced ?? reading.kind) : 'todo');

	async function add(e: Event) {
		e.preventDefault();
		if (busy || !reading.title) return;
		busy = true;
		error = '';
		try {
			await agenda.add({ ...draftOf(reading, kind), ...(hub ? { hub } : {}) });
			text = '';
			forced = null;
		} catch (err) {
			error = (err as Error).message;
		} finally {
			busy = false;
		}
	}
</script>

<form class={['quick', compact && 'compact']} onsubmit={add}>
	<span class="plus"><PlusIcon class="size-4" color={ink.muted} data-n="agenda-plus" /></span>
	<input class="hb-input" bind:this={field} bind:value={text} {placeholder} aria-label="Add to the agenda" autocomplete="off" />
	{#if text.trim()}
		<div class="reading" aria-live="polite">
			{#if reading.title}
				{#if reading.at}
					<button
						type="button"
						class="hb-chip accent"
						title={kind === 'event' ? 'Planned: the bar says it 10 minutes before. Click for a reminder' : 'A reminder: it waits until it is done. Click for an event'}
						onclick={() => (forced = kind === 'event' ? 'todo' : 'event')}
					>
						{#key kind}
							{#if kind === 'event'}<CalendarIcon class="size-3" color={ink.accent} data-n="qa-event" /> Event
							{:else}<CircleIcon class="size-3" color={ink.accent} data-n="qa-todo" /> To do{/if}
						{/key}
					</button>
					<span class="hb-chip">{whenText(reading.at, reading.allDay, reading.end, session.now)}</span>
					{#if reading.repeat}
						<span class="hb-chip"><RepeatIcon class="size-3" color={ink.muted} data-n="qa-repeat" /> {repeatText(reading.repeat, reading.at)}</span>
					{/if}
				{:else}
					<span class="hb-chip">No date</span>
				{/if}
				<span class="title">{reading.title}</span>
				<span class="hb-kbd">Enter</span>
			{:else}
				<span class="hb-hint">What is it?</span>
			{/if}
		</div>
	{/if}
	{#if error}<p class="hb-error">{error}</p>{/if}
</form>

<style>
	.quick {
		position: relative;
	}
	.plus {
		position: absolute;
		left: 0.75rem;
		top: 0.875rem;
		display: inline-flex;
	}
	.hb-input {
		height: 2.75rem;
		padding-left: 2.375rem;
		border-radius: var(--hb-radius-md);
		font-size: var(--hb-text-md);
	}
	.compact .plus {
		top: 0.5rem;
		left: 0.5rem;
	}
	.compact .hb-input {
		height: 2rem;
		padding-left: 1.875rem;
		font-size: var(--hb-text-sm);
	}
	.reading {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		min-width: 0;
		padding: 0.5rem 0.25rem 0;
	}
	.reading button {
		border: 0;
		font-family: inherit;
		cursor: pointer;
	}
	.title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
</style>
