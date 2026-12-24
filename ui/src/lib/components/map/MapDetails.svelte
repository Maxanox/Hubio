<script lang="ts">
	// The map's side card: what a search found, or what a thing is, what it is
	// tied to and what its labels change for Hubio.
	import type { OsItem, OsLink } from '#lib';
	import { groupTitle } from '#lib/map.js';
	import { ink } from '#lib/palette.svelte.js';
	import HubIcon, { hubIcon } from '../hub/HubIcon.svelte';
	import { KINDS } from './kinds.js';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';

	let {
		found,
		query,
		selected,
		details,
		ago,
		nameOf,
		onselect,
		onback,
		onclose,
		onopen,
		onask
	}: {
		found: OsItem[] | null;
		query: string;
		selected: string | null;
		details: { item: OsItem; links: OsLink[] } | null;
		ago: (ms: number) => string;
		nameOf: (item: OsItem) => string;
		onselect: (ref: string) => void;
		onback: () => void;
		onclose: () => void;
		onopen: (item: OsItem) => void;
		onask: (item: OsItem) => void;
	} = $props();

	const kindName = (i: OsItem) => (i.kind === 'hub' ? 'Hub' : KINDS[i.kind].one);
	const key = (i: OsItem) => i.ref.slice(i.kind.length + 1);
	const isPath = (i: OsItem) => i.kind === 'doc' || i.kind === 'file';
	/** Where it is, in a few words. */
	function where(i: OsItem): string {
		if (i.hubs?.length) return i.hubs.map((h) => h.name).join(', ');
		if (isPath(i)) return key(i).split('/').slice(0, -1).join('/') || groupTitle('folder:~');
		return '';
	}
	const TIES: Record<string, [out: string, back: string]> = {
		contains: ['Holds', 'In'],
		tags: ['Holds', 'In'],
		has_thread: ['Threads', 'In'],
		has_page: ['Web pages', 'In'],
		runs: ['Its threads', 'Done by']
	};
	const ties = $derived.by(() => {
		const out: { title: string; items: OsItem[] }[] = [];
		for (const l of details?.links ?? []) {
			const title = TIES[l.rel]?.[l.direction === 'out' ? 0 : 1] ?? 'Tied to';
			let g = out.find((x) => x.title === title);
			if (!g) out.push((g = { title, items: [] }));
			if (!g.items.some((i) => i.ref === l.item.ref)) g.items.push(l.item);
		}
		return out;
	});
	// `os_related` gives the hubs as ties, not on the thing itself.
	const item = $derived.by((): OsItem | undefined => {
		if (!details) return undefined;
		const hubs = details.links
			.filter((l) => l.direction === 'in' && l.item.kind === 'hub' && l.item.state !== 'archived')
			.map((l) => ({ id: key(l.item), name: l.item.title }));
		return { ...details.item, hubs };
	});
	const canOpen = $derived(!!item && !(item.kind === 'file' && !item.hubs?.length));
</script>

{#snippet row(i: OsItem, sub: string)}
	{@const h = i.kind === 'hub' ? hubIcon(key(i), i.title) : null}
	{@const Icon = h ? h.icon : KINDS[i.kind as keyof typeof KINDS].icon}
	<button class="row" onclick={() => onselect(i.ref)}>
		<span class="ic"><Icon class="size-3.5" color={h ? h.color : ink.muted} /></span>
		<span class="text">
			<span class="name">{nameOf(i)}</span>
			{#if sub}<span class="sub">{sub}</span>{/if}
		</span>
	</button>
{/snippet}

<aside class="card hb-panel-in" aria-label="Details">
	{#if selected}
		<header>
			{#if found}
				<button class="round" aria-label="Back to the results" onclick={onback}><ArrowLeftIcon class="size-4" color={ink.muted} /></button>
			{/if}
			<span class="what">{item ? kindName(item) : ''}</span>
			<button class="round" aria-label="Close" onclick={onclose}><XIcon class="size-4" color={ink.muted} /></button>
		</header>
		{#if item}
			{#key item.ref}
				<div class="body">
					<div class="lead">
						{#if item.kind === 'hub'}<HubIcon id={key(item)} name={item.title} />{/if}
						<h2>{nameOf(item)}</h2>
					</div>
					{#if item.detail && item.kind === 'hub'}<p class="note">{item.detail}</p>{/if}
					<p class="facts">
						{#if isPath(item)}<span class="path">{key(item)}</span>{/if}
						<span>
							{#if item.updated_ms}Changed {ago(item.updated_ms)}{/if}{#if item.used_ms}{item.updated_ms ? ' · ' : ''}Opened {ago(item.used_ms)}{/if}
						</span>
					</p>
					{#if item.labels.private || item.labels.untrusted || item.state === 'disabled'}
						<ul class="labels">
							{#if item.labels.private}<li><b>Private</b> A task that reads it becomes private too.</li>{/if}
							{#if item.labels.untrusted}<li><b>From outside</b> Hubio finds it without being given its name.</li>{/if}
							{#if item.state === 'disabled'}<li><b>Off</b> Turned off in Components.</li>{/if}
						</ul>
					{/if}
					<div class="actions">
						{#if canOpen}<button class="hb-btn primary" onclick={() => onopen(item)}>{item.kind === 'doc' && !item.hubs?.length ? 'Open Docs' : 'Open'}</button>{/if}
						<button class="hb-btn" onclick={() => onask(item)}>Ask Hubio</button>
					</div>
					{#each ties as t (t.title)}
						<section>
							<h3>{t.title}</h3>
							{#each t.items as i (i.ref)}{@render row(i, i.kind === 'hub' ? '' : kindName(i))}{/each}
						</section>
					{/each}
					{#if !ties.length && item.kind !== 'app' && item.kind !== 'agent' && item.kind !== 'service'}
						<p class="alone">Not in any hub yet.</p>
					{/if}
				</div>
			{/key}
		{/if}
	{:else if found}
		<header>
			<span class="what">{found.length === 0 ? 'Nothing found' : found.length >= 50 ? 'The 50 best results' : found.length === 1 ? '1 result' : `${found.length} results`}</span>
			<button class="round" aria-label="Close" onclick={onclose}><XIcon class="size-4" color={ink.muted} /></button>
		</header>
		<div class="body">
			{#if !found.length}<p class="alone">Hubio knows nothing named “{query.trim()}”, and no doc or text file says it.</p>{/if}
			{#each found as i (i.ref)}
				{@render row(i, i.snippet ? `“${i.snippet}”` : [kindName(i), where(i)].filter(Boolean).join(' · '))}
			{/each}
		</div>
	{/if}
</aside>

<style>
	.card {
		position: absolute;
		top: 1rem;
		right: 1rem;
		bottom: 1rem;
		display: flex;
		flex-direction: column;
		width: 19rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		overflow: hidden;
		user-select: text;
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		padding: 0.625rem 0.625rem 0.375rem 1rem;
	}
	.what {
		flex: 1;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.round {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		cursor: pointer;
	}
	.round:hover {
		background: var(--hb-surface-hover);
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 0 0.5rem 0.75rem;
	}
	.lead {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0 0.5rem;
	}
	h2 {
		margin: 0;
		min-width: 0;
		font-size: 1rem;
		font-weight: 600;
		letter-spacing: -0.01em;
		line-height: 1.4;
		overflow-wrap: anywhere;
	}
	.note,
	.facts,
	.alone {
		margin: 0.375rem 0 0;
		padding: 0 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.facts {
		display: flex;
		flex-direction: column;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.path {
		overflow-wrap: anywhere;
	}
	.labels {
		list-style: none;
		margin: 0.75rem 0.5rem 0;
		padding: 0;
		font-size: var(--hb-text-xs);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.labels b {
		font-weight: 600;
		color: var(--hb-text);
		margin-right: 0.25rem;
	}
	.actions {
		display: flex;
		gap: 0.5rem;
		padding: 0.875rem 0.5rem 0;
	}
	section {
		margin-top: 1rem;
	}
	h3 {
		margin: 0;
		padding: 0 0.5rem 0.125rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		padding: 0.375rem 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.row:hover,
	.row:focus-visible {
		background: var(--hb-surface-hover);
		outline: none;
	}
	.ic {
		display: inline-flex;
		flex: none;
	}
	.text {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.name {
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.sub {
		font-size: var(--hb-text-xs);
		line-height: 1.4;
		color: var(--hb-text-3);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
