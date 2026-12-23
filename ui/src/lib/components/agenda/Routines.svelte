<script lang="ts">
	// What Hubio does by itself: a request, and when it comes back. A few to
	// start from when there is none.
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { core, type AgendaDraft, type AgendaItem, type AgendaRepeat } from '#lib';
	import { atOf, draftFrom, hour, repeatText, REPEATS, whenText } from '#lib/agenda.js';
	import { readWhen } from '#lib/when.js';
	import Toggle from '../home/Toggle.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import PlayIcon from '@lucide/svelte/icons/play';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';

	let { items }: { items: AgendaItem[] } = $props();

	const IDEAS: { title: string; when: string; prompt: string }[] = [
		{
			title: 'Morning brief',
			when: 'every weekday at 8:30',
			prompt: "Give me my day in five lines: what is in my agenda today, what is late, and which threads finished or wait for me."
		},
		{
			title: 'Friday wrap-up',
			when: 'every Friday at 17:00',
			prompt: 'Look at what I worked on this week in Hubio and sum it up in a few lines. End with what is still open for Monday.'
		},
		{
			title: 'Word of the day',
			when: 'every day at 9:00',
			prompt: 'Teach me one uncommon English word: its meaning, where it comes from, and one good sentence. Not one you already gave me.'
		}
	];

	/** The one being written: an id, "new", or none. */
	let editing: string | null = $state(null);
	let title = $state('');
	let prompt = $state('');
	let when = $state('');
	let cloud = $state(false);
	let error = $state('');
	/** What `when` said on opening: left alone, the routine keeps its time. */
	let whenWas = '';

	const reading = $derived(readWhen(when, session.now));
	const ideas = $derived(IDEAS.filter((i) => !items.some((r) => r.title === i.title)));

	function begin(from?: { title: string; when: string; prompt: string }) {
		editing = 'new';
		title = from?.title ?? '';
		prompt = from?.prompt ?? '';
		when = from?.when ?? 'every weekday at 9:00';
		cloud = false;
		error = '';
	}
	function edit(r: AgendaItem) {
		if (editing === r.id) return void (editing = null);
		editing = r.id;
		title = r.title;
		prompt = r.prompt ?? '';
		cloud = !!r.cloud;
		const at = atOf(r);
		// Written so that it can be read back.
		when = at ? `${r.repeat ? repeatWords(r.repeat, at) : at.toLocaleDateString('en-GB')} at ${hour(at)}` : '';
		whenWas = when;
		error = '';
	}
	const repeatWords = (r: AgendaRepeat, at: Date) =>
		r === 'weekly' ? `every ${at.toLocaleDateString('en-GB', { weekday: 'long' })}` : r === 'weekdays' ? 'every weekday' : r === 'monthly' ? `every month on the ${at.getDate()}th` : r === 'yearly' ? `every year on ${at.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}` : (REPEATS.find((x) => x.id === r)?.label.toLowerCase() ?? '');

	async function save(e: Event) {
		e.preventDefault();
		error = '';
		if (!prompt.trim()) return void (error = 'Say what Hubio should do.');
		if (!reading.at || reading.allDay) return void (error = 'Say when, with an hour: “every weekday at 8:30”.');
		const before = items.find((r) => r.id === editing);
		const draft: AgendaDraft = {
			...(before ? draftFrom(before) : {}),
			kind: 'routine',
			title: title.trim() || prompt.trim().split(/\s+/).slice(0, 5).join(' '),
			prompt,
			cloud,
			...(before?.at_ms && when === whenWas ? {} : { at_ms: reading.at.getTime(), repeat: reading.repeat ?? undefined }),
			all_day: false
		};
		try {
			await agenda.save(draft, before?.id);
			editing = null;
		} catch (err) {
			error = (err as Error).message;
		}
	}
	async function run(r: AgendaItem) {
		try {
			await core.agendaRun(r.id);
			session.openModal('chat');
		} catch (e) {
			editing = r.id;
			error = (e as Error).message;
		}
	}
	const next = (r: AgendaItem) => {
		const at = atOf(r);
		if (r.done_ms) return 'Done';
		if (r.paused || !at) return 'Paused';
		return r.repeat ? `${repeatText(r.repeat, at)}, ${hour(at)}` : whenText(at, false, null, session.now);
	};
</script>

{#snippet editor(existing?: AgendaItem)}
	<form class="hb-card editor" onsubmit={save}>
		<input class="hb-input" bind:value={title} placeholder="Name" aria-label="Name" />
		<textarea class="hb-input" rows="4" bind:value={prompt} placeholder="What should Hubio do? Write it as you would ask." aria-label="Request"></textarea>
		<input class="hb-input" bind:value={when} placeholder="every weekday at 8:30" aria-label="When" autocomplete="off" />
		{#if reading.at && !reading.allDay}
			<p class="hb-hint">
				{reading.repeat ? `${repeatText(reading.repeat, reading.at)}, ${hour(reading.at)}. First ` : 'Once, '}{whenText(reading.at, false, null, session.now).toLowerCase()}
			</p>
		{/if}
		<div class="cloud">
			<span>
				<span class="hb-row-title">May read my files for the cloud model</span>
				<span class="hb-hint">Off, it asks each time it has read something private.</span>
			</span>
			<Toggle label="May read my files for the cloud model" on={cloud} onchange={(on) => (cloud = on)} />
		</div>
		{#if error}<p class="hb-error">{error}</p>{/if}
		<div class="foot">
			<button class="hb-btn primary" type="submit">{existing ? 'Save' : 'Start'}</button>
			<button class="hb-btn quiet" type="button" onclick={() => (editing = null)}>Cancel</button>
			{#if existing}
				<span class="spacer"></span>
				<button class="hb-btn quiet" type="button" title="Run it now" onclick={() => run(existing)}><PlayIcon class="size-3.5" color={ink.muted} data-n="run-{existing.id}" /> Now</button>
				<button class="hb-btn quiet icon" type="button" aria-label="Delete" title="Delete" onclick={() => agenda.mark(existing.id, 'delete', undefined, true)}
					><Trash2Icon class="size-3.5" color={ink.muted} data-n="rdel-{existing.id}" /></button
				>
			{/if}
		</div>
	</form>
{/snippet}

<section>
	<header>
		<h2 class="hb-heading"><SparklesIcon class="size-3.5" color={ink.accent} data-n="routines" /> Routines</h2>
		<button class="hb-btn quiet icon" aria-label="New routine" title="New routine" onclick={() => begin()}><PlusIcon class="size-4" color={ink.muted} data-n="routine-add" /></button>
	</header>
	<p class="hb-hint">What Hubio does by itself, on time. The answer comes in your chat.</p>
	{#if editing === 'new'}{@render editor()}{/if}
	<ul>
		{#each items as r (r.id)}
			<li>
				<div class="line">
					<button class="what" onclick={() => edit(r)}>
						<span class="hb-row-title">{r.title}</span>
						<span class="hb-row-meta">{next(r)}</span>
					</button>
					{#if !r.done_ms}
						<Toggle label="{r.title} on" on={!r.paused} onchange={(on) => agenda.mark(r.id, on ? 'resume' : 'pause')} />
					{/if}
				</div>
				{#if editing === r.id}{@render editor(r)}{/if}
			</li>
		{/each}
	</ul>
	{#if editing !== 'new' && items.length < 2 && ideas.length}
		<div class="ideas">
			{#each ideas as i (i.title)}
				<button class="idea" onclick={() => begin(i)}>
					<span class="hb-row-title">{i.title}</span>
					<span class="hb-row-meta">{i.when.charAt(0).toUpperCase() + i.when.slice(1)}</span>
				</button>
			{/each}
		</div>
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	h2 {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	header,
	.hb-hint {
		padding-left: 0.5rem;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.375rem 0.5rem;
		border-radius: var(--hb-radius-md);
	}
	.line:hover {
		background: var(--hb-surface);
	}
	.what {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem;
	}
	.editor .hb-hint {
		padding: 0;
	}
	.cloud {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
	}
	.cloud > span:first-child {
		display: grid;
	}
	.foot {
		display: flex;
		gap: 0.25rem;
	}
	.spacer {
		flex: 1;
	}
	.ideas {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
	}
	.idea {
		padding: 0.5rem 0.75rem;
		border: 1px dashed var(--hb-line-strong);
		border-radius: var(--hb-radius-md);
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.idea:hover {
		background: var(--hb-surface-hover);
	}
</style>
