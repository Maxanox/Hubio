<script lang="ts">
	// The calendars the user already has elsewhere: shown in the agenda,
	// never written to. A click on the colour hides one, on its name opens
	// what can be set.
	import { accentOf, ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { core, type CalendarInfo } from '#lib';
	import { hour, sameDay } from '#lib/agenda.js';
	import Toggle from '../home/Toggle.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CalendarDaysIcon from '@lucide/svelte/icons/calendar-days';
	import FileIcon from '@lucide/svelte/icons/file';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';

	const COLORS = ['coral', 'teal', 'violet', 'sky', 'rose', 'green', 'graphite'];
	const WHERE: { name: string; steps: string }[] = [
		{ name: 'Google', steps: 'calendar.google.com, Settings, your calendar, “Secret address in iCal format”.' },
		{ name: 'Apple', steps: 'iCloud Calendar, the share icon beside a calendar, “Public Calendar”, copy the link.' },
		{ name: 'Outlook', steps: 'Settings, Calendar, Shared calendars, “Publish a calendar”, copy the ICS link.' }
	];

	/** An id, "new", or none. */
	let open: string | null = $state(null);
	let address = $state('');
	let where = $state('Google');
	let error = $state('');
	let busy = $state(false);
	/** Calendar files among the downloads. */
	let found: { path: string; name: string }[] = $state([]);

	async function begin() {
		open = open === 'new' ? null : 'new';
		address = error = '';
		found = [];
		if (open !== 'new') return;
		const { entries } = await core.files('~/Downloads').catch(() => ({ entries: [] }));
		const known = new Set(agenda.calendars.map((c) => c.from));
		found = entries.filter((e) => !e.dir && /\.ics$/i.test(e.name) && !known.has(e.path)).slice(0, 4);
	}
	async function add(source: string) {
		if (busy || !source.trim()) return;
		busy = true;
		error = '';
		try {
			await agenda.calendar({ action: 'add', source: source.trim() });
			open = null;
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}
	let name = $state('');
	function edit(c: CalendarInfo) {
		error = '';
		name = c.name;
		open = open === c.id ? null : c.id;
	}
	async function change(c: CalendarInfo, patch: { name?: string; color?: string; hidden?: boolean; remind?: boolean }) {
		error = '';
		await agenda.calendar({ action: 'change', id: c.id, ...patch }).catch((e) => (error = (e as Error).message));
	}
	const say = (c: CalendarInfo) => {
		if (c.reading) return 'Reading…';
		if (c.error) return `Not read: ${c.error}`;
		const read = new Date(c.read_ms ?? 0);
		return `Read ${sameDay(read, session.now) ? 'at' : `on ${read.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })} at`} ${hour(read)}`;
	};
	const focus = (el: HTMLElement) => void setTimeout(() => el.focus({ preventScroll: true }), 30);
</script>

<section>
	<header>
		<h2 class="hb-heading"><CalendarDaysIcon class="size-3.5" color={ink.accent} data-n="calendars" /> Your calendars</h2>
		<button class="hb-btn quiet icon" aria-label="Add a calendar" title="Add a calendar" onclick={begin}><PlusIcon class="size-4" color={ink.muted} data-n="calendar-add" /></button>
	</header>
	{#if agenda.calendars.length === 0 && open !== 'new'}
		<button class="idea" onclick={begin}>
			<span class="hb-row-title">Bring your calendar</span>
			<span class="hb-row-meta">Google, Apple, Outlook, or an .ics file</span>
		</button>
	{/if}
	{#if open === 'new'}
		<form class="hb-card editor" onsubmit={(e) => (e.preventDefault(), void add(address))}>
			<label class="hb-field">
				<span class="hb-label">Its iCal address</span>
				<input class="hb-input" bind:value={address} placeholder="https://…/basic.ics" autocomplete="off" spellcheck="false" {@attach focus} />
			</label>
			<div class="where">
				{#each WHERE as w (w.name)}
					<button type="button" class={['hb-chip', where === w.name && 'on']} onclick={() => (where = w.name)}>{w.name}</button>
				{/each}
			</div>
			<p class="hb-hint">{WHERE.find((w) => w.name === where)?.steps}</p>
			{#if found.length}<span class="hb-label">Or a file you downloaded</span>{/if}
			{#each found as f (f.path)}
				<button type="button" class="hb-btn quiet file" onclick={() => add(f.path)}><FileIcon class="size-3.5" color={ink.muted} data-n="ics-{f.path}" /> {f.name}</button>
			{/each}
			{#if error}<p class="hb-error">{error}</p>{/if}
			<div class="foot">
				<button class="hb-btn primary" type="submit" disabled={busy || !address.trim()}>Add</button>
				<button class="hb-btn quiet" type="button" onclick={() => (open = null)}>Cancel</button>
			</div>
			<p class="hb-hint">Hubio only reads it, every half hour. The address stays on this computer.</p>
		</form>
	{/if}
	<ul>
		{#each agenda.calendars as c (c.id)}
			<li>
				<div class="line">
					<button
						class="dot"
						aria-label={c.hidden ? `Show ${c.name}` : `Hide ${c.name}`}
						title={c.hidden ? 'Show' : 'Hide'}
						onclick={() => change(c, { hidden: !c.hidden })}
						><i style:border-color={accentOf(c.color)} style:background={c.hidden ? 'transparent' : accentOf(c.color)}></i></button
					>
					<button class="what" onclick={() => edit(c)}>
						<span class={['hb-row-title', c.hidden && 'off']}>{c.name}</span>
						{#if c.error || c.reading}<span class={['hb-row-meta', c.error && 'failed']}>{c.error ? 'Not up to date' : 'Reading…'}</span>{/if}
					</button>
				</div>
				{#if open === c.id}
					<form class="hb-card editor" onsubmit={(e) => (e.preventDefault(), void change(c, { name }).then(() => error || (open = null)))}>
						<input class="hb-input" bind:value={name} aria-label="Name" />
						<div class="colors">
							{#each COLORS as color (color)}
								<button type="button" class={['swatch', c.color === color && 'on']} aria-label={color} onclick={() => change(c, { color })}
									><i style:background={accentOf(color)}></i></button
								>
							{/each}
						</div>
						<div class="setting">
							<span class="hb-row-title">Remind me 10 minutes before</span>
							<Toggle label="Remind me 10 minutes before" on={c.remind} onchange={(remind) => change(c, { remind })} />
						</div>
						<p class="hb-hint">{c.from}<br />{say(c)}</p>
						{#if error}<p class="hb-error">{error}</p>{/if}
						<div class="foot">
							<button class="hb-btn primary" type="submit">Save</button>
							<span class="spacer"></span>
							<button class="hb-btn quiet icon" type="button" aria-label="Read again" title="Read again now" disabled={c.reading} onclick={() => agenda.calendar({ action: 'read', id: c.id })}
								><RefreshCwIcon class="size-3.5" color={ink.muted} data-n="cread-{c.id}" /></button
							>
							<button class="hb-btn quiet icon" type="button" aria-label="Take it off" title="Take it off the agenda" onclick={() => agenda.calendar({ action: 'remove', id: c.id })}
								><Trash2Icon class="size-3.5" color={ink.muted} data-n="cdel-{c.id}" /></button
							>
						</div>
					</form>
				{/if}
			</li>
		{/each}
	</ul>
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
		padding-left: 0.5rem;
	}
	h2 {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		padding: 0.125rem 0.25rem;
		border-radius: var(--hb-radius-md);
	}
	.line:hover {
		background: var(--hb-surface);
	}
	.dot,
	.swatch {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		border-radius: 999px;
		background: none;
		cursor: pointer;
	}
	.dot:hover {
		background: var(--hb-surface-hover);
	}
	.dot i {
		box-sizing: border-box;
		width: 0.75rem;
		height: 0.75rem;
		border: 1.5px solid;
		border-radius: 999px;
	}
	.swatch {
		width: 1.5rem;
		height: 1.5rem;
		border: 1.5px solid transparent;
	}
	.swatch.on {
		border-color: var(--hb-text-2);
	}
	.swatch i {
		width: 0.875rem;
		height: 0.875rem;
		border-radius: 999px;
	}
	.what {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 0.5rem;
		flex: 1;
		min-width: 0;
		padding: 0.375rem 0.25rem;
		border: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.off {
		color: var(--hb-text-3);
	}
	.failed {
		color: var(--hb-warn);
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		padding: 0.75rem;
	}
	.where,
	.colors {
		display: flex;
		gap: 0.25rem;
	}
	.where button {
		cursor: pointer;
	}
	.where .on {
		color: var(--hb-text);
		border-color: var(--hb-accent);
	}
	.file {
		justify-content: flex-start;
	}
	.setting {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.75rem;
	}
	.hb-hint {
		overflow-wrap: anywhere;
	}
	.foot {
		display: flex;
		gap: 0.25rem;
	}
	.spacer {
		flex: 1;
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
