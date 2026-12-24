<script lang="ts">
	// The files on their way from the Web, and the last ones that came: a
	// chip at the right of the bar, there only when there are some.
	import { DOWNLOADS_MENU, breadcrumb } from '#lib/breadcrumb.svelte.js';
	import { downloads } from '#lib/downloads.svelte.js';
	import { nameOf, sizeText } from '#lib/files.js';
	import { files } from '#lib/files.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import type { Download } from '#lib';
	import FileIcon from '../files/FileIcon.svelte';
	import GrowingMenu from './GrowingMenu.svelte';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import FolderIcon from '@lucide/svelte/icons/folder-open';
	import XIcon from '@lucide/svelte/icons/x';

	let chip: HTMLElement | undefined = $state();
	let from = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	let closing = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	const open = $derived(breadcrumb.menu === DOWNLOADS_MENU);
	$effect(() => {
		if (!open || !chip) return;
		clearTimeout(timer);
		closing = false;
		const r = chip.getBoundingClientRect();
		from = { x: r.x, y: r.y, width: r.width, height: r.height };
		return () => {
			closing = true;
			timer = setTimeout(() => {
				from = null;
				closing = false;
			}, 180);
		};
	});

	const percent = $derived(downloads.progress === null ? null : Math.round(downloads.progress * 100));
	function says(d: Download): string {
		if (d.state === 'coming')
			return d.total ? `${sizeText(d.received)} of ${sizeText(d.total)}` : sizeText(d.received);
		if (d.state === 'failed') return d.why ?? 'It didn’t download';
		if (d.state === 'stopped') return 'Stopped';
		return `${sizeText(d.received)} · ${d.from}`;
	}
	async function choose(d: Download) {
		if (d.state !== 'done') return;
		breadcrumb.close();
		await downloads.open(d);
	}
	async function folder(path: string) {
		breadcrumb.close();
		if (windows.visit) await windows.closeVisit();
		await files.show(path);
	}
	function keydown(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		e.preventDefault();
		breadcrumb.close();
	}
</script>

<svelte:window onkeydown={keydown} />

{#if downloads.list.length}
	<button bind:this={chip} class={['chip', open && 'open']} aria-haspopup="menu" aria-expanded={open} title="Downloads" onclick={() => breadcrumb.open(DOWNLOADS_MENU)}>
		{#key downloads.coming.length > 0}
			<DownloadIcon class="size-3.5" color={downloads.coming.length ? ink.accent : ink.muted} data-n="dl-{downloads.coming.length > 0}" />
		{/key}
		{#if downloads.coming.length && percent !== null}<span class="figures">{percent} %</span>{/if}
	</button>
{/if}

{#if from}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['scrim', !closing && 'on']} onclick={() => breadcrumb.close()}></div>
	<GrowingMenu {from} {closing}>
		<div class="downloads">
			<div class="head">
				<span class="hb-row-title grow">Downloads</span>
				{#if downloads.list.some((d) => d.state !== 'coming')}
					<button class="hb-btn quiet small" title="The files stay where they are" onclick={() => downloads.forget()}>Clear the list</button>
				{/if}
			</div>
			<ul>
				{#each downloads.list as d (d.id)}
					<li class={d.state}>
						<button class="file" disabled={d.state !== 'done'} onclick={() => choose(d)}>
							<FileIcon entry={{ path: d.path ?? d.name, name: d.name, dir: false, size: d.received, modified_ms: 0, id: String(d.id) }} />
							<span class="words">
								<span class="hb-row-title name">{d.path ? nameOf(d.path) : d.name}</span>
								<span class="hb-row-meta figures">{says(d)}</span>
								{#if d.state === 'coming' && d.total}
									<span class="rail"><span class="fill" style:width="{Math.min(100, (100 * d.received) / d.total)}%"></span></span>
								{/if}
							</span>
						</button>
						{#if d.state === 'coming'}
							<button class="hb-btn quiet icon" aria-label="Stop" title="Stop" onclick={() => downloads.stop(d)}><XIcon class="size-3.5" color={ink.muted} data-n="dl-x-{d.id}" /></button>
						{:else if d.path}
							<button class="hb-btn quiet icon" aria-label="Show in its folder" title="Show in its folder" onclick={() => folder(d.path!)}><FolderIcon class="size-3.5" color={ink.muted} data-n="dl-f-{d.id}" /></button>
						{/if}
					</li>
				{/each}
			</ul>
		</div>
	</GrowingMenu>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 39;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
	}
	.chip:hover,
	.chip.open {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.figures {
		font-variant-numeric: tabular-nums;
	}
	.downloads {
		width: 22rem;
		padding: 0.5rem;
	}
	.head {
		display: flex;
		align-items: center;
		min-height: 2rem;
		padding: 0 0.25rem 0 0.5rem;
	}
	.grow {
		flex: 1;
	}
	ul {
		max-height: 22rem;
		margin: 0.25rem 0 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		padding-right: 0.25rem;
		border-radius: var(--hb-radius-sm);
	}
	li.done:hover {
		background: var(--hb-surface-hover);
	}
	li.failed .hb-row-meta {
		color: var(--hb-danger);
	}
	.file {
		display: flex;
		flex: 1;
		align-items: center;
		gap: 0.75rem;
		min-width: 0;
		padding: 0.5rem;
		border: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
	}
	.words {
		display: grid;
		flex: 1;
		gap: 0.125rem;
		min-width: 0;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.stopped .name,
	.failed .name {
		color: var(--hb-text-3);
	}
	.rail {
		height: 0.1875rem;
		margin-top: 0.25rem;
		overflow: hidden;
		border-radius: 0.125rem;
		background: var(--hb-surface-strong);
	}
	.fill {
		display: block;
		height: 100%;
		border-radius: 0.125rem;
		background: var(--hb-accent);
	}
</style>
