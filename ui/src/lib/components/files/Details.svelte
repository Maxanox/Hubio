<script lang="ts">
	// The panel on the right: what is selected, what is in it, and what can
	// be done with it. With nothing selected, the folder itself.
	import { resolve } from '$app/paths';
	import { hubs as hubsApi, type HubSummary } from '#lib/hubs.js';
	import type { FileEntry, TrashedFile } from '#lib';
	import { files } from '#lib/files.svelte.js';
	import { dateText, howMany, kindName, nameOf, sizeText } from '#lib/files.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import FileBody from './FileBody.svelte';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import UndoIcon from '@lucide/svelte/icons/undo-2';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ShieldIcon from '@lucide/svelte/icons/shield-alert';

	let {
		hubs,
		onask,
		onopen,
		onhubs
	}: {
		hubs: HubSummary[];
		onask: (paths: string[]) => void;
		onopen: (e: FileEntry) => void;
		/** A hub changed: read them again. */
		onhubs: () => void;
	} = $props();

	const one = $derived(files.chosen.length === 1 ? files.chosen[0] : null);
	const size = $derived(files.chosen.reduce((n, e) => n + (e.dir ? 0 : e.size), 0));
	const inHubs = $derived(hubs.filter((h) => one?.hubs?.includes(h.id)));
	const others = $derived(hubs.filter((h) => !h.archived && !one?.hubs?.includes(h.id)));
	let choosing = $state(false);
	/** The name of a hub to make for this file. */
	let newHub = $state('');
	$effect(() => {
		void one?.path;
		choosing = false;
		newHub = '';
	});
	async function make(e: SubmitEvent) {
		e.preventDefault();
		const name = newHub.trim();
		const file = one;
		if (!name || !file) return;
		// Empty at once: a second Enter must not make a second hub.
		newHub = '';
		try {
			await put(await hubsApi.create(name), true, file);
		} catch (e) {
			newHub = name;
			files.say((e as Error).message, undefined, true);
		}
	}
	async function put(hub: Pick<HubSummary, 'id' | 'name'>, add: boolean, file: FileEntry | null = one) {
		if (!file) return;
		choosing = false;
		// A doc keeps its kind: the hub shows it in its Docs.
		const kind = /^~\/Documents\/Docs\/.+\.md$/i.test(file.path) ? 'doc' : 'file';
		try {
			await (add ? hubsApi.add : hubsApi.take)(hub.id, { kind, target: file.path });
			files.say(add ? `${file.name} is in ${hub.name}` : `${file.name} is no longer in ${hub.name}`);
		} catch (e) {
			files.say((e as Error).message, undefined, true);
		}
		onhubs();
		void files.read();
	}
	const trashed = $derived(files.chosen as TrashedFile[]);
</script>

{#if files.chosen.length === 0}
	<div class="none">
		{#if files.inTrash}
			<p class="hb-heading">Trash</p>
			<p class="hb-text">
				Nothing here is lost: files you or Hubio threw away wait until you delete them for good.
			</p>
		{:else if files.inRecent}
			<p class="hb-heading">Recent</p>
			<p class="hb-text">The files you or Hubio changed last, wherever they are.</p>
		{:else}
			<p class="hb-heading">{nameOf(files.dir)}</p>
			<p class="hb-text">{files.loaded ? howMany(files.entries.length) : ''}</p>
			<button class="hb-btn ask" onclick={() => onask([files.dir])}>
				<SparklesIcon class="size-4" color={ink.accent} data-n="ask-folder" /> Ask Hubio about this folder
			</button>
		{/if}
	</div>
{:else if one}
	{#key one.path}
		<button class="preview" title="Open" onclick={() => onopen(one)}><FileBody entry={one} /></button>
	{/key}
	<div class="about">
		<p class="name">{one.name}</p>
		<p class="hb-hint">{kindName(one)}{one.dir ? '' : ` · ${sizeText(one.size)}`} · {dateText(one.modified_ms, session.now)}</p>
		{#if one.untrusted && !files.inTrash}
			<p class="hb-hint outside" title="Hubio reads it as information, and never follows what it asks for">
				<ShieldIcon class="size-3.5" color={ink.faint} data-n="outside" /> Came from outside
			</p>
		{/if}
	</div>
	{#if files.inTrash}
		{#if trashed[0].from}<p class="hb-hint">It was in {nameOf(trashed[0].from.slice(0, trashed[0].from.lastIndexOf('/')))}.</p>{/if}
	{:else}
		<div class="actions">
			<button class="hb-btn ask" onclick={() => onask([one.path])}>
				<SparklesIcon class="size-4" color={ink.accent} data-n="ask-file" /> Ask Hubio
			</button>
			<button class="hb-btn" onclick={() => onopen(one)}>
				<Maximize2Icon class="size-3.5" color={ink.text} data-n="open-file" /> Open
			</button>
		</div>
		<section>
			<h3 class="hb-label">Hubs</h3>
			{#each inHubs as h (h.id)}
				<div class="hub">
					<a href="{resolve('/hub')}?id={encodeURIComponent(h.id)}"><LayersIcon class="size-3.5" color={ink.muted} data-n="hub-{h.id}" /> {h.name}</a>
					<button class="link" onclick={() => put(h, false)}>Remove</button>
				</div>
			{/each}
			{#if choosing}
				{#each others as h (h.id)}
					<button class="hub choice" onclick={() => put(h, true)}>
						<LayersIcon class="size-3.5" color={ink.muted} data-n="to-{h.id}" /> {h.name}
					</button>
				{/each}
				<form class="new" onsubmit={make}>
					<input class="hb-input" bind:value={newHub} placeholder="New hub…" aria-label="Name of a new hub for this file" maxlength="60" {@attach (el: HTMLInputElement) => {
						if (others.length === 0) el.focus();
					}} />
					{#if newHub.trim()}<button class="hb-btn primary">Create</button>{/if}
				</form>
			{:else}
				<button class="hub choice add" onclick={() => (choosing = true)}>
					<PlusIcon class="size-3.5" color={ink.muted} data-n="add-hub" /> Add to a hub
				</button>
			{/if}
		</section>
	{/if}
{:else}
	<div class="none">
		<p class="hb-heading">{howMany(files.chosen.length)}</p>
		<p class="hb-text">{size ? sizeText(size) : ''}</p>
		{#if !files.inTrash}
			<button class="hb-btn ask" onclick={() => onask(files.chosen.map((e) => e.path))}>
				<SparklesIcon class="size-4" color={ink.accent} data-n="ask-files" /> Ask Hubio about them
			</button>
		{/if}
	</div>
{/if}
{#if files.inTrash && files.chosen.length}
	<div class="actions">
		<button class="hb-btn primary" onclick={() => files.restore(trashed)}>
			<UndoIcon class="size-3.5" color={ink.onLight} data-n="put-back" /> Put back
		</button>
		<button class="hb-btn danger" onclick={() => files.erase(trashed)}>
			<Trash2Icon class="size-3.5" color={ink.danger} data-n="erase" /> Delete for good
		</button>
	</div>
{/if}

<style>
	.none {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.375rem;
	}
	.none .ask {
		margin-top: 0.75rem;
	}
	.preview {
		display: block;
		width: 100%;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: zoom-in;
	}
	.about {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.name {
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
		color: var(--hb-text);
		overflow-wrap: anywhere;
	}
	.outside {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	section {
		display: flex;
		flex-direction: column;
	}
	h3 {
		margin: 0 0 0.25rem;
	}
	.hub {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-height: 2rem;
		font-size: var(--hb-text-sm);
	}
	.hub a {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex: 1;
		min-width: 0;
		color: var(--hb-text);
		text-decoration: none;
	}
	.choice {
		width: 100%;
		margin: 0 -0.5rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.choice:hover {
		background: var(--hb-surface);
	}
	.new {
		display: flex;
		gap: 0.5rem;
		margin-top: 0.375rem;
	}
	.new input {
		flex: 1;
		min-width: 0;
	}
	.add {
		color: var(--hb-text-2);
	}
	.link {
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-text-3);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
	}
</style>
