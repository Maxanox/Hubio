<script lang="ts">
	// The app beside: its title bar and the edge that is dragged to share the
	// width. The shell draws the app under the title bar (docs/cote-a-cote.md).
	import { beside, EDGE, TITLE } from '#lib/beside.svelte.js';
	import { memo } from '#lib/memo.js';
	import { WEB_PAGE_APP } from '#lib/shell.js';
	import { ink } from '#lib/palette.svelte.js';
	import AppIcon from './AppIcon.svelte';
	import ReaderButton from '../hub/ReaderButton.svelte';
	import ProofMark from '../hub/ProofMark.svelte';
	import SiteMark from '../hub/SiteMark.svelte';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import XIcon from '@lucide/svelte/icons/x';

	const view = $derived(beside.view);
	const site = $derived(view?.app_id === WEB_PAGE_APP ? view.web : undefined);
	const name = $derived(
		site ? site.title || site.host || 'Web page' : (memo.apps.find((a) => a.id === view?.app_id)?.name ?? view?.title ?? '')
	);

	/** What it has open: its icon already says which app it is. */
	const item = $derived(site ? undefined : view?.trail?.title);

	let dragging = $state(false);

	$effect(() => {
		if (view) void beside.follow(view.id, beside.place);
	});
</script>

<svelte:window
	onmousemove={(e) => dragging && beside.resize(e.clientX)}
	onmouseup={() => {
		if (!dragging) return;
		dragging = false;
		beside.keep();
	}}
/>

{#if view}
	<aside class="beside" style:width="{beside.width}px" aria-label="Beside: {name}">
		<header style:height="{TITLE}px">
			{#if site}
				<SiteMark host={site.host ?? ''} />
			{:else}
				<AppIcon id={view.app_id} kind="app" size="xs" />
			{/if}
			<span class="name">{item || name}</span>
			{#if site?.host}<span class="host">{site.host}</span>{/if}
			{#if site?.proven === false}
				<ProofMark proven={false} site={site.host ?? ''} /><span class="not-secure">Not secure</span>
			{/if}
			<span class="room"></span>
			{#if site}<ReaderButton view={view.id} url={site.url} />{/if}
			<button title="Give it the whole screen" aria-label="Give it the whole screen" onclick={() => beside.show(view)}>
				<Maximize2Icon class="size-3.5" color={ink.muted} data-n="beside-1" />
			</button>
			<button title="Close" aria-label="Close {name}" onclick={() => beside.close(view)}>
				<XIcon class="size-3.5" color={ink.muted} data-n="beside-2" />
			</button>
		</header>
	</aside>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class={['edge', dragging && 'dragging']}
		style:right="{beside.width - EDGE}px"
		style:width="{EDGE}px"
		title="Drag to share the width"
		onmousedown={(e) => {
			if (e.button !== 0) return;
			e.preventDefault();
			dragging = true;
		}}
		ondblclick={() => {
			beside.share = 0.5;
			beside.keep();
		}}
	></div>
{/if}

<style>
	.beside {
		position: absolute;
		top: var(--hb-topbar);
		right: 0;
		bottom: 0;
		box-sizing: border-box;
		border-left: 1px solid var(--hb-line);
		background: var(--hb-bg);
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		box-sizing: border-box;
		padding: 0 0.375rem 0 0.75rem;
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-weight: 500;
		color: var(--hb-text);
	}
	.not-secure {
		flex: none;
		color: var(--hb-danger);
	}
	.host {
		flex: none;
		color: var(--hb-text-3);
	}
	.room {
		flex: 1;
	}
	button {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.625rem;
		height: 1.625rem;
		padding: 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		cursor: pointer;
	}
	button:hover {
		background: var(--hb-surface-hover);
	}
	.edge {
		position: absolute;
		top: var(--hb-topbar);
		bottom: 0;
		cursor: ew-resize;
		z-index: 2;
	}
	.edge:hover,
	.edge.dragging {
		background: linear-gradient(to right, transparent 2px, var(--hb-accent) 2px, var(--hb-accent) 4px, transparent 4px);
	}
</style>
