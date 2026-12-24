<script lang="ts">
	// A line of the agenda: ticked off on the left, opened on a click to
	// change it in place.
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { memo } from '#lib/memo.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { atOf, dayName, draftFrom, hour, isLate, repeatText, REPEATS, sameDay, whenText } from '#lib/agenda.js';
	import { readWhen } from '#lib/when.js';
	import type { AgendaItem, AgendaRepeat } from '#lib';
	import { n } from '#lib/svg-number.js';
	import EventRow from './EventRow.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import RepeatIcon from '@lucide/svelte/icons/repeat';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import { hubIcon } from '../hub/HubIcon.svelte';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';

	let {
		item,
		open = false,
		day,
		plain = false,
		ontoggle
	}: {
		item: AgendaItem;
		open?: boolean;
		/** The day of the section: only the hour is shown then. */
		day?: Date;
		/** No editing (the Home's block). */
		plain?: boolean;
		ontoggle?: () => void;
	} = $props();

	const at = $derived(atOf(item));
	const end = $derived(item.end_ms ? new Date(item.end_ms) : null);
	const late = $derived(isLate(item, session.now));
	const live = $derived(!!at && !item.all_day && item.kind === 'event' && at <= session.now && !item.done_ms);
	const when = $derived(
		!at
			? ''
			: item.done_ms
				? dayName(new Date(item.done_ms), session.now)
				: day && sameDay(day, at)
					? item.all_day
						? 'All day'
						: end
							? `${hour(at)} – ${hour(end)}`
							: hour(at)
					: whenText(at, !!item.all_day, end, session.now)
	);
	/** The same thing may be on several pages kept ready: each its icons. */
	const number = n();
	const hub = $derived(item.hub ? memo.hubs.find((h) => h.id === item.hub)?.name : undefined);
	const hubLook = $derived(hubIcon(item.hub ?? '', hub ?? ''));

	// ---- Changing it
	let title = $state('');
	let whenField = $state('');
	let note = $state('');
	let error = $state('');
	let wasOpen = false;
	$effect(() => {
		if (open && !wasOpen) {
			title = item.title;
			note = item.note ?? '';
			whenField = '';
			error = '';
		}
		wasOpen = open;
	});
	const reading = $derived(whenField.trim() ? readWhen(whenField, session.now) : null);

	async function change(patch: Partial<ReturnType<typeof draftFrom>>) {
		error = '';
		try {
			await agenda.save({ ...draftFrom(item), ...patch }, item.id);
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}
	async function save(e: Event) {
		e.preventDefault();
		if (!title.trim()) return;
		if (reading && !reading.at) {
			error = 'This is not a day or an hour: write “tomorrow at 5pm”, “Friday”, “24/12 14:00”.';
			return;
		}
		const patch: Partial<ReturnType<typeof draftFrom>> = { title, note };
		if (reading?.at) {
			patch.at_ms = reading.at.getTime();
			patch.all_day = reading.allDay;
			patch.repeat = reading.repeat ?? item.repeat;
			// Moved: it keeps its length.
			const length = item.at_ms !== undefined && item.end_ms !== undefined ? item.end_ms - item.at_ms : 0;
			patch.end_ms = reading.end ? reading.end.getTime() : length && reading.allDay === !!item.all_day ? reading.at.getTime() + length : undefined;
		}
		if (await change(patch)) ontoggle?.();
	}
	const tick = () => agenda.mark(item.id, item.done_ms ? 'not_done' : 'done', undefined, !item.done_ms).catch((e) => (error = (e as Error).message));
	async function remove() {
		await agenda.mark(item.id, 'delete', undefined, true).catch((e) => (error = (e as Error).message));
	}
</script>

{#if item.calendar}
	<EventRow {item} {open} {plain} {when} {live} {ontoggle} />
{:else}
<li class={['item', open && 'open', !!item.done_ms && 'done']}>
	<div class="line">
		<button
			class={['tick', item.kind === 'event' && 'event', !!item.done_ms && 'on']}
			aria-label={item.done_ms ? 'Not done' : 'Done'}
			title={item.done_ms ? 'Not done after all' : 'Done'}
			onclick={tick}
		>
			{#if item.done_ms}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="done-{number}" />
			{:else if item.kind === 'event'}<CalendarIcon class="size-3.5" color={ink.accent} data-n="event-{number}" />{/if}
		</button>
		<svelte:element this={plain ? 'span' : 'button'} class="what" role={plain ? undefined : 'button'} onclick={plain ? undefined : ontoggle}>
			<span class="name">{item.title}</span>
			{#if item.note && !plain && !open}<span class="note">{item.note}</span>{/if}
		</svelte:element>
		{#if hub && !plain}{@const HubMark = hubLook.icon}<span class="hb-chip"><HubMark class="size-3" color={hubLook.color} data-n="hub-{number}" /> {hub}</span>{/if}
		{#if item.repeat && at}<span class="mini" title={repeatText(item.repeat, at)}><RepeatIcon class="size-3" color={ink.faint} data-n="rep-{number}" /></span>{/if}
		{#if item.by !== 'user' && !plain}<span class="mini" title={item.by === 'hubio' ? 'Added by Hubio' : 'Added by a connected agent'}><SparklesIcon class="size-3" color={ink.accent} data-n="by-{number}" /></span>{/if}
		{#if live}<span class="when now">now</span>{:else if when}<span class={['when', late && 'late']}>{when}</span>{/if}
	</div>
	{#if open}
		<form class="editor" onsubmit={save}>
			<input class="hb-input" bind:value={title} aria-label="Title" />
			<div class="fields">
				<label class="hb-field">
					<span class="hb-label">When</span>
					<input
						class="hb-input"
						bind:value={whenField}
						placeholder={at ? whenText(at, !!item.all_day, end, session.now) : 'tomorrow at 5pm'}
						autocomplete="off"
					/>
				</label>
				<label class="hb-field">
					<span class="hb-label">Repeats</span>
					<select
						class="hb-input"
						value={item.repeat ?? ''}
						disabled={!at}
						onchange={(e) => change({ repeat: (e.currentTarget.value || undefined) as AgendaRepeat | undefined })}
					>
						<option value="">Never</option>
						{#each REPEATS as r (r.id)}<option value={r.id}>{r.label}</option>{/each}
					</select>
				</label>
				<label class="hb-field">
					<span class="hb-label">Hub</span>
					<select class="hb-input" value={item.hub ?? ''} onchange={(e) => change({ hub: e.currentTarget.value || undefined })}>
						<option value="">None</option>
						{#each memo.hubs as h (h.id)}<option value={h.id}>{h.name}</option>{/each}
					</select>
				</label>
			</div>
			{#if reading?.at}<p class="hb-hint">{whenText(reading.at, reading.allDay, reading.end, session.now)}</p>{/if}
			<textarea class="hb-input" rows="2" bind:value={note} placeholder="Notes" aria-label="Notes"></textarea>
			{#if error}<p class="hb-error">{error}</p>{/if}
			<div class="foot">
				<button class="hb-btn primary" type="submit">Save</button>
				{#if at && item.kind === 'todo'}<button class="hb-btn quiet" type="button" onclick={() => change({ at_ms: undefined, all_day: undefined, end_ms: undefined, repeat: undefined })}>No date</button>{/if}
				<span class="spacer"></span>
				<button class="hb-btn quiet" type="button" onclick={remove}><Trash2Icon class="size-3.5" color={ink.muted} data-n="del-{item.id}" /> Delete</button>
			</div>
		</form>
	{:else if error}<p class="hb-error">{error}</p>{/if}
</li>
{/if}

<style>
	.item {
		border-radius: var(--hb-radius-md);
	}
	.item.open {
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		min-height: 2.25rem;
		padding: 0 0.5rem;
		border-radius: var(--hb-radius-md);
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.item:not(.open) > .line:hover {
		background: var(--hb-surface);
	}
	.tick {
		display: inline-grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		padding: 0;
		border: 1.5px solid var(--hb-text-3);
		border-radius: 999px;
		background: none;
		cursor: pointer;
		transition:
			border-color var(--hb-motion-1) var(--hb-ease-out),
			background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.tick:hover {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.tick.event {
		border-color: transparent;
	}
	.tick.on {
		border-color: var(--hb-accent);
		background: var(--hb-accent);
	}
	.what {
		display: flex;
		align-items: baseline;
		gap: 0.625rem;
		flex: 1;
		min-width: 0;
		padding: 0.4rem 0;
		border: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
	}
	button.what {
		cursor: pointer;
	}
	.name {
		flex: none;
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.done .name {
		color: var(--hb-text-3);
		text-decoration: line-through;
	}
	.note {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.mini {
		display: inline-flex;
		flex: none;
	}
	.when {
		flex: none;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		color: var(--hb-text-2);
	}
	.when.late {
		color: var(--hb-danger);
	}
	.when.now {
		font-weight: 500;
		color: var(--hb-accent);
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		padding: 0.25rem 0.75rem 0.75rem 2.25rem;
	}
	.fields {
		display: grid;
		grid-template-columns: 1.4fr 1fr 1fr;
		gap: 0.625rem;
	}
	.foot {
		display: flex;
		gap: 0.375rem;
	}
	.spacer {
		flex: 1;
	}
</style>
