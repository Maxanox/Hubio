<script lang="ts" module>
	// The icon of a file by its kind; a picture shows itself.
	import type { Component } from 'svelte';
	import { entryOf, fileUrl, kindOf, type FileKind } from '#lib/files.js';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import ImageIcon from '@lucide/svelte/icons/image';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import FileTypeIcon from '@lucide/svelte/icons/file-type';
	import FileCodeIcon from '@lucide/svelte/icons/file-code';
	import FileSpreadsheetIcon from '@lucide/svelte/icons/file-spreadsheet';
	import MusicIcon from '@lucide/svelte/icons/music';
	import FilmIcon from '@lucide/svelte/icons/film';
	import FileArchiveIcon from '@lucide/svelte/icons/file-archive';
	import FileIconPlain from '@lucide/svelte/icons/file';
	import NotebookTextIcon from '@lucide/svelte/icons/notebook-text';

	const ICONS: Record<FileKind, Component<Record<string, unknown>>> = {
		folder: FolderIcon,
		image: ImageIcon,
		pdf: FileTypeIcon,
		doc: NotebookTextIcon,
		office: FileTextIcon,
		text: FileTextIcon,
		code: FileCodeIcon,
		sheet: FileSpreadsheetIcon,
		audio: MusicIcon,
		video: FilmIcon,
		archive: FileArchiveIcon,
		other: FileIconPlain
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
		{#key color}<Icon class={size === 'lg' ? 'size-10' : size === 'xs' ? 'size-3.5' : 'size-4'} {color} strokeWidth={size === 'lg' ? 1.25 : 1.75} data-n="file-{n}-{color}" />{/key}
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
