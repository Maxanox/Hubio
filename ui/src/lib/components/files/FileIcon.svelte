<script lang="ts" module>
	// The icon of a file by its kind; a picture shows itself.
	// Phosphor in two tones: what a thing is, not a command (docs/icons.md).
	import type { IconComponent } from '#lib/icon.js';
	import { entryOf, fileUrl, kindOf, type FileKind } from '#lib/files.js';
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import ImageIcon from 'phosphor-svelte/lib/ImageIcon';
	import FilePdfIcon from 'phosphor-svelte/lib/FilePdfIcon';
	import NotebookIcon from 'phosphor-svelte/lib/NotebookIcon';
	import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon';
	import FileCodeIcon from 'phosphor-svelte/lib/FileCodeIcon';
	import TableIcon from 'phosphor-svelte/lib/TableIcon';
	import MusicNoteIcon from 'phosphor-svelte/lib/MusicNoteIcon';
	import FilmStripIcon from 'phosphor-svelte/lib/FilmStripIcon';
	import FileArchiveIcon from 'phosphor-svelte/lib/FileArchiveIcon';
	import FileIcon from 'phosphor-svelte/lib/FileIcon';

	const ICONS: Record<FileKind, IconComponent> = {
		folder: FolderIcon,
		image: ImageIcon,
		pdf: FilePdfIcon,
		doc: NotebookIcon,
		office: FileTextIcon,
		text: FileTextIcon,
		code: FileCodeIcon,
		sheet: TableIcon,
		audio: MusicNoteIcon,
		video: FilmStripIcon,
		archive: FileArchiveIcon,
		other: FileIcon
	};
	/** The icon alone, for a place that draws it by itself. */
	export const iconOfPath = (path: string) => ICONS[kindOf(entryOf(path))];
	let number = 0;
</script>

<script lang="ts">
	import { appTint, ink } from '#lib/palette.svelte.js';

	let { entry, size = 'sm', thumb = 0 }: { entry: { id?: string; name: string; dir: boolean; path?: string; size?: number; modified_ms?: number }; size?: 'xs' | 'sm' | 'lg'; /** Pixels of the small picture; 0: the icon. */ thumb?: number } = $props();

	const kind = $derived(kindOf(entry));
	const Icon = $derived(ICONS[kind]);
	const color = $derived(kind === 'folder' ? ink.accent : kind === 'other' ? ink.muted : `rgb(${appTint('file:' + kind).join(', ')})`);
	/** The picture that can't be drawn (damaged, too large): its icon. */
	let broken = $state('');
	const src = $derived(thumb && entry.path && (kind === 'image' || (kind === 'pdf' && size === 'lg')) ? fileUrl({ path: entry.path ?? '', modified_ms: entry.modified_ms ?? 0 }, thumb) : '');
	const n = ++number;
</script>

{#if src && broken !== src}
	<img class={['thumb', size]} {src} alt="" onerror={() => (broken = src)} />
{:else}
	<span class={['icon', size]}>
		{#key color}<Icon class={size === 'lg' ? 'size-10' : size === 'xs' ? 'size-3.5' : 'size-4'} {color} weight={size === 'xs' ? 'regular' : 'duotone'} data-n="file-{n}-{color}" />{/key}
	</span>
{/if}

<style>
	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
	}
	.icon.sm {
		width: 1.5rem;
		height: 1.5rem;
	}
	.icon.lg {
		width: 100%;
		height: 100%;
	}
	.thumb {
		flex: none;
		object-fit: cover;
	}
	.thumb.sm {
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.25rem;
	}
	.thumb.lg {
		max-width: 100%;
		max-height: 100%;
		object-fit: contain;
		border-radius: 0.375rem;
	}
</style>
