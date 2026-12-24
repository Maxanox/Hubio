<script lang="ts">
	// One file or folder of the folder on screen: a line, or a tile. A click
	// selects it, a double click opens it; it can be dragged onto a folder.
	import { tick, untrack } from 'svelte';
	import type { FileEntry } from '#lib';
	import { files } from '#lib/files.svelte.js';
	import { dateText, kindName, nameOf, sizeText, stemEnd, parentOf } from '#lib/files.js';
	import { drag } from '#lib/drag.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import FileIcon from './FileIcon.svelte';
	import LayersIcon from '@lucide/svelte/icons/layers';

	let {
		entry,
		renaming = false,
		onselect,
		onopen,
		onmenu,
		onrenamed
	}: {
		entry: FileEntry & { from?: string; at_ms?: number };
		renaming?: boolean;
		onselect: (e: MouseEvent, entry: FileEntry) => void;
		onopen: (entry: FileEntry) => void;
		onmenu: (e: MouseEvent, entry: FileEntry) => void;
		/** The new name, or null: it stays as it was. */
		onrenamed: (name: string | null) => void;
	} = $props();

	const grid = $derived(files.grid);
	const selected = $derived(files.selected.includes(entry.path));
	const cut = $derived(!!files.held?.cut && files.held.paths.includes(entry.path));
	let element: HTMLElement | undefined = $state();
	let field: HTMLInputElement | undefined = $state();
	let name = $state('');

	// Once, when it starts: the folder is read again while a name is typed.
	let wasRenaming = false;
	$effect(() => {
		const begins = renaming && !wasRenaming;
		wasRenaming = renaming;
		if (!begins) return;
		name = untrack(() => entry.name);
		void tick().then(() => {
			field?.focus();
			field?.setSelectionRange(0, stemEnd(name, entry.dir));
		});
	});
	// A folder takes what is dragged onto it.
	$effect(() => {
		if (!entry.dir || files.inTrash) return;
		const path = entry.path;
		return drag.register('files:' + path, {
			element: () => element,
			label: () => nameOf(path),
			verb: 'to',
			accepts: (i) => !!i.paths && !i.paths.some((p) => path === p || path.startsWith(p + '/')),
			drop: (i) => void files.move(i.paths!, path)
		});
	});
	const target = $derived(drag.over === 'files:' + entry.path);

	function press(e: MouseEvent) {
		if (renaming || files.inTrash) return;
		const paths = selected ? files.chosen.map((x) => x.path) : [entry.path];
		drag.press(e, {
			member: { kind: 'file', target: entry.path },
			label: paths.length === 1 ? entry.name : `${paths.length} items`,
			paths
		});
	}
	let done = false;
	function finish(ok: boolean) {
		if (done) return;
		done = true;
		const next = name.trim();
		onrenamed(ok && next && next !== entry.name ? next : null);
		setTimeout(() => (done = false), 0);
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<!-- The keys are those of the page (arrows, Enter, F2…): see Files.svelte. -->
<div
	bind:this={element}
	class={['item', grid ? 'tile' : 'line', selected && 'selected', target && 'target', cut && 'cut']}
	role="option"
	aria-selected={selected}
	tabindex="-1"
	data-path={entry.path}
	onmousedown={press}
	onclick={(e) => !drag.justEnded() && onselect(e, entry)}
	ondblclick={() => !renaming && onopen(entry)}
	oncontextmenu={(e) => onmenu(e, entry)}
>
	<span class="picture"><FileIcon {entry} size={grid ? 'lg' : 'sm'} thumb={grid ? 240 : 48} /></span>
	{#if renaming}
		<input
			class="hb-input"
			bind:this={field}
			bind:value={name}
			aria-label="New name"
			onclick={(e) => e.stopPropagation()}
			onmousedown={(e) => e.stopPropagation()}
			onblur={() => finish(true)}
			onkeydown={(e) => {
				e.stopPropagation();
				if (e.key === 'Enter') finish(true);
				else if (e.key === 'Escape') finish(false);
			}}
		/>
	{:else}
		<span class="name" title={entry.name}>{entry.name}</span>
	{/if}
	{#if !grid}
		{#if entry.hubs?.length}
			<span class="hub" title="In a hub"><LayersIcon class="size-3.5" color={ink.faint} data-n="in-hub-{entry.id}" /></span>
		{/if}
		{#if files.inTrash}
			<span class="meta wide">{entry.from ? nameOf(parentOf(entry.from) ?? '~') : ''}</span>
			<span class="meta">{entry.at_ms ? dateText(entry.at_ms, session.now) : ''}</span>
		{:else}
			<span class="meta wide">{files.inRecent ? nameOf(parentOf(entry.path) ?? '~') : kindName(entry)}</span>
			<span class="meta">{dateText(entry.modified_ms, session.now)}</span>
		{/if}
		<span class="meta size">{entry.dir ? '' : sizeText(entry.size)}</span>
	{/if}
</div>

<style>
	.item {
		box-sizing: border-box;
		border: 1px solid transparent;
		border-radius: var(--hb-radius-sm);
		cursor: default;
		user-select: none;
		outline: none;
	}
	.item:hover {
		background: var(--hb-surface);
	}
	.item.selected {
		background: var(--hb-accent-soft);
	}
	.item.target {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.cut {
		opacity: 0.5;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		height: 2.25rem;
		padding: 0 0.625rem;
	}
	.line .picture {
		display: inline-flex;
		flex: none;
	}
	.line .name {
		flex: 1 1 auto;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.hub {
		display: inline-flex;
		flex: none;
	}
	.meta {
		flex: none;
		width: 8rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.meta.size {
		width: 4rem;
		text-align: right;
	}
	.tile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		width: 8.5rem;
		padding: 0.625rem 0.5rem 0.5rem;
	}
	.tile .picture {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 7.25rem;
		height: 5.5rem;
	}
	.tile .name {
		max-width: 100%;
		text-align: center;
	}
	.item :global(.hb-input) {
		flex: 1 1 auto;
		height: 1.75rem;
		padding: 0 0.375rem;
	}
	.tile :global(.hb-input) {
		flex: none;
	}
	:global(.is-tight) .meta.wide {
		display: none;
	}
</style>
