<script lang="ts" module>
	/** Where a file was chosen last: one often sends several from there. */
	let lastDir = '';
</script>

<script lang="ts">
	// Choosing a file for a page: the user's folders, as Files shows them.
	// The page learns nothing of them but what is chosen.
	import { onMount } from 'svelte';
	import { core, type FileEntry } from '#lib';
	import { dateText, extension, matches, nameOf, parentOf, sizeText, sorted, trail } from '#lib/files.js';
	import { RECENT } from '#lib/files.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import FileIcon from '#lib/components/files/FileIcon.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	let {
		from,
		multiple,
		endings,
		choose,
		cancel
	}: {
		from: string;
		multiple: boolean;
		/** What the page takes ("png", ".pdf"); empty: everything. */
		endings: string[];
		choose: (paths: string[]) => Promise<void>;
		cancel: () => void;
	} = $props();

	let dir = $state('');
	let entries: FileEntry[] = $state([]);
	let chosen: string[] = $state([]);
	let filter = $state('');
	let error = $state('');
	let sending = $state(false);
	let all = $state(false);
	const now = new Date();

	const wanted = $derived(endings.map((e) => e.replace(/^\*?\./, '').toLowerCase()).filter(Boolean));
	const fits = (e: FileEntry) => !wanted.length || wanted.includes(extension(e.name));
	const kept = $derived(entries.filter((e) => (e.dir || all || fits(e)) && (!filter.trim() || matches(e.name, filter))));
	const shown = $derived(
		dir === RECENT ? kept : sorted(kept, { by: filter.trim() || dir !== '~/Downloads' ? 'name' : 'date', back: false })
	);
	const hidden = $derived(entries.filter((e) => !e.dir && !fits(e)).length);

	async function go(to: string): Promise<boolean> {
		try {
			const l = to === RECENT ? { dir: to, ...(await core.filesRecent()) } : await core.files(to);
			dir = l.dir;
			entries = l.entries;
			chosen = [];
			filter = '';
			at = -1;
			error = '';
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}
	onMount(async () => {
		// What was just made or saved is often what one sends.
		if ((await go(RECENT)) && shown.length) return;
		for (const d of [lastDir, '~/Downloads', '~']) if (d && (await go(d))) break;
	});

	function press(e: FileEntry) {
		if (e.dir) return void go(e.path);
		if (!multiple) chosen = [e.path];
		else chosen = chosen.includes(e.path) ? chosen.filter((p) => p !== e.path) : [...chosen, e.path];
	}
	async function send(paths = chosen) {
		if (!paths.length || sending) return;
		sending = true;
		error = '';
		try {
			if (dir !== RECENT) lastDir = dir;
			await choose(paths);
		} catch (e) {
			error = (e as Error).message;
			sending = false;
		}
	}
	/** The line the arrows are on. */
	let at = $state(-1);
	let list: HTMLElement | undefined = $state();
	function key(e: KeyboardEvent) {
		const el = e.target as HTMLElement;
		const onLine = shown.findIndex((s) => s.path === el.dataset.path);
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			if (!shown.length) return;
			at = Math.max(0, Math.min(shown.length - 1, (onLine >= 0 ? onLine : at) + (e.key === 'ArrowDown' ? 1 : -1)));
			const s = shown[at];
			if (!multiple) chosen = s.dir ? [] : [s.path];
			list?.querySelectorAll<HTMLElement>('.entry')[at]?.focus();
		} else if (e.key === 'Enter' && onLine >= 0) {
			// On a folder: into it. On a file: it is the answer.
			const s = shown[onLine];
			if (s.dir) go(s.path);
			else send(chosen.length ? chosen : [s.path]);
		} else if (e.key === 'Backspace' && !filter && dir.includes('/')) go(parentOf(dir)!);
		else return;
		e.preventDefault();
	}

	const focus = (el: HTMLElement) => el.focus({ preventScroll: true });
</script>

<!-- The keys of its list and its field, wherever the focus is in it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form
	class="chooser"
	onkeydown={key}
	onsubmit={(e) => {
		e.preventDefault();
		// One name left by the filter: that one.
		if (!chosen.length && filter.trim() && shown[0]) press(shown[0]);
		else send();
	}}
>
	<div class="head">
		<p class="title">Choose {multiple ? 'files' : 'a file'} for {from}</p>
		<input class="hb-input" bind:value={filter} placeholder="Filter" aria-label="Filter" {@attach focus} />
	</div>
	<div class="trail">
		<button type="button" class={[dir === RECENT && 'on']} onclick={() => go(RECENT)}>Recent</button>
		<span class="between"></span>
		{#each trail(dir && dir !== RECENT ? dir : '~') as t, i (t.path)}
			{#if i}<ChevronRightIcon class="size-3" color={ink.faint} data-n="chooser-{i}" />{/if}
			<button type="button" onclick={() => go(t.path)}>{t.name}</button>
		{/each}
	</div>
	<div class="entries" bind:this={list} role="listbox" aria-multiselectable={multiple}>
		{#each shown as e (e.path)}
			<button
				type="button"
				role="option"
				data-path={e.path}
				aria-selected={chosen.includes(e.path)}
				class={['entry', chosen.includes(e.path) && 'on']}
				onclick={() => press(e)}
				ondblclick={() => !e.dir && send([e.path])}
			>
				<FileIcon entry={e} thumb={64} />
				<span class="name">{e.name}</span>
				{#if dir === RECENT}<span class="date">{nameOf(parentOf(e.path) ?? '~')}</span>{/if}
				<span class="date">{dateText(e.modified_ms, now)}</span>
				<span class="size">{e.dir ? '' : sizeText(e.size)}</span>
			</button>
		{:else}
			<p class="nothing">
				{filter.trim() ? 'Nothing here has that name.' : hidden && !all ? 'Nothing here that this page takes.' : 'This folder is empty.'}
			</p>
		{/each}
	</div>
	<div class="foot">
		{#if error}
			<span class="error">{error}</span>
		{:else if hidden}
			<button type="button" class="hb-btn quiet" onclick={() => (all = !all)}>
				{all ? 'Only what this page takes' : `Show all files (${hidden} more)`}
			</button>
		{/if}
		<span class="gap"></span>
		<button type="button" class="hb-btn quiet" onclick={cancel}>Cancel</button>
		<button class="hb-btn primary" disabled={!chosen.length || sending}>
			{chosen.length > 1 ? `Give ${chosen.length} files` : 'Give this file'}
		</button>
	</div>
</form>

<style>
	.chooser {
		display: flex;
		flex-direction: column;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 1rem;
		padding: 0.875rem 1rem 0.5rem 1.25rem;
	}
	.title {
		flex: 1;
		min-width: 0;
		margin: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-weight: 600;
		font-size: 0.9375rem;
	}
	.head .hb-input {
		width: 11rem;
	}
	.trail {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		padding: 0 0.875rem 0.5rem;
		color: var(--hb-text-3);
	}
	.trail button {
		padding: 0.125rem 0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
	}
	.trail button.on {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	.between {
		width: 1px;
		height: 0.875rem;
		margin: 0 0.25rem;
		background: var(--hb-line-strong);
	}
	.trail button:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.entries {
		height: 22rem;
		max-height: 50vh;
		overflow-y: auto;
		padding: 0.375rem 0.625rem;
		border-top: 1px solid var(--hb-line);
		border-bottom: 1px solid var(--hb-line);
	}
	.entry {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		width: 100%;
		height: 2.25rem;
		padding: 0 0.625rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
	}
	.entry:hover {
		background: var(--hb-surface-hover);
	}
	.entry:focus {
		outline: none;
		background: var(--hb-surface-hover);
	}
	.entry.on,
	.entry.on:focus {
		background: var(--hb-accent-soft);
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.date,
	.size {
		flex: none;
		width: 6.5rem;
		text-align: right;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.size {
		width: 4rem;
	}
	.nothing {
		margin: 3rem 0;
		text-align: center;
		color: var(--hb-text-3);
	}
	.foot {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.75rem 1rem;
	}
	.gap {
		flex: 1;
	}
	.error {
		color: var(--hb-danger);
	}
</style>
