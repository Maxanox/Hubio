<script lang="ts">
	// What is in a file: the picture, the text, the document. In the side
	// panel (small) or whole (the viewer).
	import { untrack } from 'svelte';
	import { core, type FileEntry, type FilePreview } from '#lib';
	import { placed } from '#lib/file-links.js';
	import { fileUrl, kindOf, parentOf } from '#lib/files.js';
	import Reply from '../Reply.svelte';
	import { tick } from '#lib/tick.js';
	import FileIcon from './FileIcon.svelte';
	import PdfView from './PdfView.svelte';
	import TablePeek from './TablePeek.svelte';

	let { entry, whole = false, onread }: { entry: FileEntry; whole?: boolean; onread?: (p: FilePreview) => void } = $props();

	const kind = $derived(kindOf(entry));
	let preview = $state<FilePreview | null>(null);
	let error = $state('');
	/** The picture that can't be drawn. */
	let broken = $state(false);

	// The entries are new objects each time the folder is read: only another
	// file, or a change in this one, reads it again.
	const path = $derived(entry.path);
	const changed = $derived(entry.modified_ms);
	const dir = $derived(entry.dir);
	$effect(() => {
		const asked = path;
		void changed;
		broken = false;
		error = '';
		if (untrack(() => preview?.path) !== asked) preview = null;
		if (dir || kind === 'image' || kind === 'pdf') return;
		core.filePreview(asked).then(
			(p) => {
				if (path !== asked) return;
				preview = p;
				onread?.(p);
			},
			(e) => path === asked && (error = (e as Error).message)
		);
	});
	const SLIDE = /^--- (Slide \d+) ---$/gm;
	const text = $derived(preview?.text ?? null);
	// The panel shows the beginning; a very long text is heavy to lay out.
	const shown = $derived(text === null ? '' : whole ? text : text.slice(0, 4000));
</script>

<div class={['body', whole && 'whole']}>
	{#if kind === 'image' && !broken}
		<img src={whole ? fileUrl(entry) : fileUrl(entry, 560)} alt={entry.name} onerror={() => (broken = true)} />
	{:else if kind === 'pdf'}
		<PdfView {entry} {whole} />
	{:else if error}
		<p class="hb-hint">{error}</p>
	{:else if preview?.cells}
		<TablePeek cells={preview.cells} rows={whole ? 24 : 9} columns={whole ? 8 : 3} />
	{:else if text === '' && !preview?.note}
		<p class="hb-hint nothing">Nothing in it yet.</p>
	{:else if text && (kind === 'doc' || kind === 'office')}
		<div class="doc"><Reply preview ontick={kind === 'office' ? undefined : (nth, done) => tick(entry.path, shown, nth, done)} text={kind === 'office' ? shown.replace(SLIDE, '###### $1') : placed(shown, parentOf(entry.path) ?? '~')} /></div>
	{:else if text}
		<pre class={kind === 'text' ? 'prose' : ''}>{shown}{#if !whole && text.length > shown.length}…{/if}</pre>
	{:else}
		<div class="big"><FileIcon {entry} size="lg" /></div>
		{#if whole && preview?.note}<p class="hb-hint">{preview.note[0].toUpperCase() + preview.note.slice(1)}.</p>
		{:else if whole && preview}<p class="hb-hint">Hubio can't show this kind of file yet.</p>{/if}
	{/if}
	{#if whole && text && preview?.extracted}<p class="hb-hint">These are its words, without its pictures and its layout.</p>{/if}
	{#if whole && preview?.truncated}<p class="hb-hint">Only the beginning is shown.</p>{/if}
</div>

<style>
	.body {
		min-width: 0;
	}
	img {
		display: block;
		max-width: 100%;
		max-height: 18rem;
		margin: 0 auto;
		border-radius: var(--hb-radius-sm);
	}
	.big {
		height: 7rem;
	}
	pre {
		margin: 0;
		max-height: 18rem;
		overflow: hidden;
		padding: 0.75rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		color: var(--hb-text-2);
		font-family: var(--hb-font-mono);
		font-size: var(--hb-text-xs);
		line-height: 1.55;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	pre.prose {
		font-family: inherit;
	}
	.doc {
		max-height: 18rem;
		overflow: hidden;
		font-size: var(--hb-text-sm);
	}
	/* In the panel, a title at the size of the panel. */
	.body:not(.whole) .doc :global(h1) {
		margin: 0 0 0.5rem !important;
		font-size: 1.125rem !important;
		line-height: 1.3 !important;
	}
	.body:not(.whole) .doc :global(h2),
	.body:not(.whole) .doc :global(h3) {
		margin: 0.75rem 0 0.25rem !important;
		font-size: var(--hb-text-md) !important;
		line-height: 1.35 !important;
	}
	.body:not(.whole) .doc :global(.reply-md) {
		font-size: var(--hb-text-sm);
		line-height: 1.5;
	}
	.nothing {
		padding: 2rem 0;
		text-align: center;
	}
	.whole img {
		max-height: 100%;
		border-radius: 0;
	}
	.whole pre {
		max-height: none;
		padding: 0;
		background: none;
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
	}
	.whole pre.prose {
		font-size: var(--hb-text-md);
	}
	.whole .doc {
		max-height: none;
		font-size: var(--hb-text-md);
	}
	.whole .big {
		height: 9rem;
		padding-top: 4rem;
	}
	.whole > .hb-hint {
		padding: 1rem 0;
		text-align: center;
	}
</style>
