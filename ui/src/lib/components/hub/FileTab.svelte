<script lang="ts">
	// A file of the hub in its tab: its pages, its picture or its text, as in
	// Files. A folder shows what is in it, each a click away.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import type { FileEntry } from '#lib';
	import type { HubMember, Preview } from '#lib/hubs.js';
	import { when } from '#lib/hubs.js';
	import { appFor, kindOf, nameOf } from '#lib/files.js';
	import { files } from '#lib/files.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import FileBody from '../files/FileBody.svelte';
	import FileIcon from '../files/FileIcon.svelte';
	import FolderOpenIcon from '@lucide/svelte/icons/folder-open';

	let { member, name, preview, now, onremove }: {
		member: HubMember;
		name: string;
		preview?: Preview;
		now: Date;
		onremove: () => void;
	} = $props();

	const entryOf = (path: string, dir: boolean, size = 0, modified_ms = 0): FileEntry => ({ path, name: nameOf(path), dir, size, modified_ms, id: path });
	const entry = $derived(entryOf(member.target, !!preview?.dir, preview?.size, preview?.modified_ms));
	const kind = $derived(kindOf(entry));
	/** Drawn as wide as there is room: the rest is a column to read. */
	const drawn = $derived(kind === 'pdf' || kind === 'image');
	const app = $derived(appFor(member.target));

	function openIn(e: FileEntry) {
		const its = e.dir ? null : appFor(e.path);
		if (its) void goto(`${resolve('/app')}?id=${its}&item=${encodeURIComponent(e.path)}`);
		else void files.show(e.path, !e.dir);
	}
</script>

<div class={['file hb-enter', drawn && 'drawn']} data-box>
	<header>
		<div class="about">
			<h1 class="hb-title">{name}</h1>
			<p class="hb-hint hb-mono">{member.target}</p>
		</div>
		{#if preview?.exists && !preview.error}
			<button class="hb-btn" onclick={() => (app ? openIn(entry) : files.show(member.target))}>
				<FolderOpenIcon class="size-3.5" color={ink.muted} data-n="file-tab-open" />
				{app ? 'Open to edit' : 'Show in Files'}
			</button>
		{/if}
		<button class="hb-btn quiet" onclick={onremove}>Remove from the hub</button>
	</header>

	{#if !preview}
		<p class="hb-hint">…</p>
	{:else if preview.error}
		<p class="hb-text">No preview: {preview.error}</p>
	{:else if !preview.exists}
		<p class="hb-text">This file no longer exists. You can remove it from the hub.</p>
	{:else if preview.dir}
		{#if (preview.entries ?? []).length === 0}<p class="hb-hint">Nothing in it yet.</p>{/if}
		<ul>
			{#each preview.entries ?? [] as e (e.name)}
				{@const f = entryOf(`${member.target}/${e.name}`, e.dir, e.size, e.modified_ms)}
				<li>
					<button class="hb-row" onclick={() => openIn(f)}>
						<FileIcon entry={f} size="sm" />
						<span class="hb-row-title what">{e.name}</span>
						<span class="hb-hint">{when(e.modified_ms, now)}</span>
					</button>
				</li>
			{/each}
		</ul>
		{#if (preview.total ?? 0) > (preview.entries?.length ?? 0)}
			<p class="hb-hint">The {preview.entries?.length} most recent of {preview.total}. <button class="link" onclick={() => files.show(member.target)}>See them all in Files</button></p>
		{/if}
	{:else}
		<FileBody {entry} whole />
	{/if}
</div>

<style>
	.file {
		max-width: 46rem;
		margin: 0 auto;
		padding-top: 0.5rem;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
	}
	.file.drawn {
		max-width: 56rem;
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.about {
		flex: 1;
		min-width: 0;
	}
	.about > * {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.what {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.link {
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: var(--hb-accent);
		cursor: pointer;
	}
</style>
