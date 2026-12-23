<script lang="ts">
	// A file shown whole, over the page: arrows go to the next one, Escape
	// comes back. A text can be written in place.
	import { core, type FileEntry, type FilePreview } from '#lib';
	import { files } from '#lib/files.svelte.js';
	import { kindOf } from '#lib/files.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import FileBody from './FileBody.svelte';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import XIcon from '@lucide/svelte/icons/x';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';

	let { entry, onask, onclose }: { entry: FileEntry; onask: (paths: string[]) => void; onclose: () => void } = $props();

	const others = $derived(files.shown.filter((e) => !e.dir));
	const at = $derived(others.findIndex((e) => e.path === entry.path));
	const kind = $derived(kindOf(entry));
	let read = $state<FilePreview | null>(null);
	const editable = $derived(read?.path === entry.path && typeof read.text === 'string' && !read.truncated && !read.extracted && !files.inTrash);
	let editing = $state(false);
	let draft = $state('');
	let saving = $state(false);
	let field: HTMLTextAreaElement | undefined = $state();
	const changed = $derived(editing && draft !== read?.text);

	function step(by: number) {
		const next = others[at + by];
		if (!next || editing) return;
		files.open = next.path;
		files.selected = [next.path];
		files.focus = next.path;
	}
	function edit() {
		if (!editable || !read) return;
		draft = read.text ?? '';
		editing = true;
		setTimeout(() => field?.focus(), 0);
	}
	async function save() {
		if (!read || saving) return;
		saving = true;
		const text = draft;
		const done = await files.change({ action: 'write', path: entry.path, text, modified_ms: read.modified_ms }, () => `${entry.name} saved`);
		if (done) {
			read = await core.filePreview(entry.path).catch(() => read);
			editing = false;
		}
		saving = false;
	}
	let stage: HTMLElement | undefined = $state();
	/** How far a key goes in a document, in screens. */
	const SCROLL: Record<string, number> = { ArrowDown: 0.12, ArrowUp: -0.12, PageDown: 0.9, PageUp: -0.9, Home: -1e4, End: 1e4 };
	function key(e: KeyboardEvent) {
		if (session.modal || session.settingsModal) return;
		if (e.key === 's' && (e.ctrlKey || e.metaKey) && editing) void save();
		else if (e.key === 'Escape') {
			// What is written isn't lost by a key: Escape first says so.
			if (changed) files.say('Not saved yet: Save, or Cancel to drop it', undefined, true);
			else if (editing) editing = false;
			else onclose();
		} else if (editing) return;
		else if (e.key === 'ArrowRight') step(1);
		else if (e.key === 'ArrowLeft') step(-1);
		else if (kind !== 'image' && e.key in SCROLL) stage?.scrollBy(0, SCROLL[e.key] * stage.clientHeight);
		else if (e.key === 'ArrowDown') step(1);
		else if (e.key === 'ArrowUp') step(-1);
		else if (e.key === ' ') onclose();
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
	$effect(() => {
		window.addEventListener('keydown', key, true);
		return () => window.removeEventListener('keydown', key, true);
	});
</script>

<div class="viewer hb-scrim-in" role="dialog" aria-label={entry.name}>
	<header>
		<span class="name">{entry.name}</span>
		{#if others.length > 1 && at >= 0}<span class="hb-hint">{at + 1} of {others.length}</span>{/if}
		<span class="space"></span>
		{#if editing}
			<button class="hb-btn quiet" onclick={() => (editing = false)}>Cancel</button>
			<button class="hb-btn primary" disabled={!changed || saving} onclick={save}>{saving ? 'Saving…' : 'Save'}</button>
		{:else}
			{#if editable}
				<button class="hb-btn quiet" onclick={edit}><PencilIcon class="size-3.5" color={ink.text} data-n="edit-text" /> Edit</button>
			{/if}
			{#if !files.inTrash}
				<button class="hb-btn quiet" onclick={() => onask([entry.path])}><SparklesIcon class="size-3.5" color={ink.accent} data-n="ask-whole" /> Ask Hubio</button>
			{/if}
			<button class="hb-btn quiet" aria-label="Close" onclick={onclose}><XIcon class="size-4" color={ink.text} data-n="close-whole" /></button>
		{/if}
	</header>
	<div class="stage" bind:this={stage} data-scrolls>
		{#if editing}
			<div class="paper"><textarea bind:this={field} bind:value={draft} spellcheck="false" aria-label="The text"></textarea></div>
		{:else}
			{#key entry.path}
				<div class={kind === 'image' ? 'picture' : kind === 'pdf' ? 'pages' : 'paper'}>
					<FileBody {entry} whole onread={(p) => (read = p)} />
				</div>
			{/key}
		{/if}
	</div>
	{#if !editing}
		{#if at > 0}
			<button class="side left" aria-label="Previous" onclick={() => step(-1)}><ChevronLeftIcon class="size-6" color={ink.text} data-n="previous-file" /></button>
		{/if}
		{#if at >= 0 && at < others.length - 1}
			<button class="side right" aria-label="Next" onclick={() => step(1)}><ChevronRightIcon class="size-6" color={ink.text} data-n="next-file" /></button>
		{/if}
	{/if}
</div>

<style>
	.viewer {
		position: absolute;
		inset: var(--hb-topbar) 0 0;
		z-index: 20;
		display: flex;
		flex-direction: column;
		background: var(--hb-bg);
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		flex: none;
		height: 3rem;
		padding: 0 1rem 0 1.25rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		font-weight: 600;
		color: var(--hb-text);
	}
	.space {
		flex: 1;
	}
	.stage {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
	.picture {
		box-sizing: border-box;
		display: flex;
		align-items: center;
		justify-content: center;
		height: 100%;
		padding: 1.25rem 4rem;
	}
	.picture :global(.body) {
		height: 100%;
		display: flex;
		align-items: center;
	}
	.paper {
		box-sizing: border-box;
		max-width: 48rem;
		min-height: 100%;
		margin: 0 auto;
		padding: 2rem 2rem 4rem;
	}
	.pages {
		padding: 1.25rem 4rem 3rem;
	}
	textarea {
		box-sizing: border-box;
		display: block;
		width: 100%;
		height: calc(100vh - var(--hb-topbar) - 10rem);
		padding: 0;
		border: 0;
		outline: none;
		resize: none;
		background: none;
		color: var(--hb-text);
		font-family: var(--hb-font-mono);
		font-size: var(--hb-text-sm);
		line-height: 1.6;
	}
	.side {
		position: absolute;
		top: 50%;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 2.5rem;
		height: 2.5rem;
		border: 1px solid var(--hb-line);
		border-radius: 50%;
		background: var(--hb-menu);
		cursor: pointer;
	}
	.side.left {
		left: 1rem;
	}
	.side.right {
		right: 1rem;
	}
</style>
