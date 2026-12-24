<script lang="ts">
	// Les hubs sur l'accueil : une carte par lieu de travail (un voyage, un
	// projet), avec ce qu'il contient, ce qui y tourne et ce qui y attend ton
	// accord. « Nouveau » en crée un sur place.
	import { resolve } from '$app/paths';
	import type { WebPageRecord } from '#lib';
	import { memberName, type HubSummary, type NameOf } from '#lib/hubs.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { sections, whenText } from '#lib/agenda.js';
	import { nameOf } from '#lib/files.js';
	import { session } from '#lib/session.svelte.js';
	import HubIcon from '../hub/HubIcon.svelte';
	import AppIcon from './AppIcon.svelte';
	import FileIcon from '../files/FileIcon.svelte';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import { ink } from '#lib/palette.svelte.js';
	import PlaneIcon from '@lucide/svelte/icons/plane';
	import HammerIcon from '@lucide/svelte/icons/hammer';
	import BookIcon from '@lucide/svelte/icons/book-open';
	import HouseIcon from '@lucide/svelte/icons/house';
	import MapIcon from '@lucide/svelte/icons/map';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import { n } from '../hub/Block.svelte';

	let {
		hubs,
		pages,
		name: nameOfApp,
		pending,
		oncreate
	}: {
		hubs: HubSummary[];
		/** The Web pages of all of them. */
		pages: WebPageRecord[];
		name: NameOf;
		/** Les accords en attente, par hub. */
		pending: Record<string, number>;
		/** Crée un hub ; rend un message d'erreur, ou rien. */
		oncreate: (name: string, description: string) => Promise<string | void>;
	} = $props();

	let creation = $state(false);
	let name = $state('');
	let description = $state('');
	let error = $state('');
	let field: HTMLInputElement | undefined = $state();

	function open(start = '') {
		creation = true;
		error = '';
		name = start;
		setTimeout(() => field?.focus(), 0);
	}

	/** What a first hub could be: its name, begun. */
	const IDEAS = [
		{ title: 'A trip', what: 'Bookings, a budget, the pages you found.', start: 'Trip to ', icon: PlaneIcon },
		{ title: 'A project', what: 'Its docs, its files, the threads at work on it.', start: 'Project ', icon: HammerIcon },
		{ title: 'A course', what: 'Notes, readings, what is due and when.', start: 'Course: ', icon: BookIcon },
		{ title: 'The house', what: 'Bills, repairs, the papers of each year.', start: 'House', icon: HouseIcon }
	];

	async function create(event: SubmitEvent) {
		event.preventDefault();
		if (!name.trim()) return;
		error = (await oncreate(name.trim(), description.trim())) ?? '';
		if (!error) {
			creation = false;
			name = '';
			description = '';
		}
	}

	$effect(() => agenda.follow());
	/** What comes first in each hub. */
	const next = $derived.by(() => {
		const first: Record<string, { title: string; when: string }> = {};
		for (const s of sections(agenda.items, session.now)) {
			if (s.id === 'done') continue;
			for (const i of s.items)
				if (i.hub && !first[i.hub])
					first[i.hub] = { title: i.title, when: i.at_ms === undefined ? '' : whenText(new Date(i.at_ms), !!i.all_day, null, session.now) };
		}
		return first;
	});
	const pagesOf = (id: string) => pages.filter((p) => p.hub === id).length;

	const plural = (n: number, word: string) => `${n} ${word}${n > 1 ? 's' : ''}`;
</script>

<section class="flex flex-col gap-3" aria-label="Your hubs">
	<header class="header">
		<h2 class="hb-label">Your hubs</h2>
		<span class="flex gap-1">
			<a class="hb-btn quiet" href={resolve('/map')} title="Everything Hubio knows">
				<MapIcon class="size-3.5" color={ink.muted} data-n={n()} /> Map
			</a>
			<button class="hb-btn quiet" onclick={() => open()}>
				<PlusIcon class="size-3.5" color={ink.muted} data-n={n()} /> New
			</button>
		</span>
	</header>

	{#if creation}
		<form class="hb-card creation" onsubmit={create}>
			<label class="hb-field">
				<span class="hb-label">Hub name</span>
				<input
					bind:this={field}
					bind:value={name}
					class="hb-input"
					placeholder="Trip to Lisbon"
					maxlength="80"
					autocomplete="off"
				/>
			</label>
			<label class="hb-field">
				<span class="hb-label">In a few words (optional)</span>
				<input
					bind:value={description}
					class="hb-input"
					placeholder="March 12 to 16, €900 budget"
					maxlength="500"
					autocomplete="off"
				/>
			</label>
			{#if error}<p class="hb-error">{error}</p>{/if}
			<div class="flex gap-2">
				<button type="submit" class="hb-btn primary" disabled={!name.trim()}>Create the hub</button>
				<button type="button" class="hb-btn quiet" onclick={() => (creation = false)}>Cancel</button>
			</div>
		</form>
	{/if}

	{#if hubs.length === 0 && !creation}
		<p class="empty">
			A hub gathers what serves one purpose: a trip, a project, a case. Its files, notes, apps
			and agents live there together.
		</p>
		<div class="tile-grid ideas">
			{#each IDEAS as idea (idea.title)}
				{@const Icon = idea.icon}
				<button type="button" class="card idea" onclick={() => open(idea.start)}>
					<Icon class="size-4" color={ink.accent} data-n={n()} />
					<span>
						<span class="name block">{idea.title}</span>
						<span class="fact-text">{idea.what}</span>
					</span>
				</button>
			{/each}
		</div>
	{/if}

	{#if hubs.length > 0}
		<div class="tile-grid">
			{#each hubs as h (h.id)}
				<a class="card" href={resolve('/hub') + '?id=' + encodeURIComponent(h.id)}>
					<span class="top">
						<HubIcon id={h.id} name={h.name} />
						<span class="flex min-w-0 flex-1 flex-col">
							<span class="name">{h.name}</span>
							{#if h.description}<span class="description">{h.description}</span>{/if}
						</span>
						{#if pending[h.id]}
							<span class="hb-chip warn approval"><span class="point"></span>{plural(pending[h.id], 'approval')}</span>
						{/if}
					</span>
					{#if h.inside?.length}
						<span class="inside">
							{#each h.inside as m (m.kind + m.target)}
								<span class="thing">
									{#if m.kind === 'app' || m.kind === 'view' || m.kind === 'agent'}
										<AppIcon id={m.target.split('#')[0]} kind={m.kind === 'agent' ? 'agent' : 'app'} size="xs" />
									{:else}
										<FileIcon entry={{ path: m.target, name: nameOf(m.target), dir: !/\.[^./]+$/.test(m.target), size: 0, modified_ms: 0, id: m.target }} />
									{/if}
									<span class="what">{memberName(m, nameOfApp)}</span>
								</span>
							{/each}
						</span>
					{/if}
					<span class="meta">
						{#if next[h.id]}
							<span class="fact next"><CalendarIcon class="size-3.5" color={ink.accent} data-n={n()} /><span class="what">{next[h.id].title}</span>{next[h.id].when}</span>
						{/if}
						{#if h.live_tasks > 0}<span class="fact live"><span class="point"></span>{h.live_tasks} at work</span>{/if}
						{#if pagesOf(h.id)}<span class="fact"><GlobeIcon class="size-3.5" color={ink.faint} data-n={n()} />{plural(pagesOf(h.id), 'page')}</span>{/if}
						{#if !next[h.id] && !h.live_tasks && !pagesOf(h.id) && !h.inside?.length}<span class="fact">Nothing in it yet</span>{/if}
					</span>
				</a>
			{/each}
		</div>
	{/if}
</section>

<style>
	.header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.empty {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.creation {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 1rem;
	}
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
		gap: 0.75rem;
	}
	.ideas {
		grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 1rem;
		padding: 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		border: 1px solid var(--hb-line);
		color: var(--hb-text);
		text-decoration: none;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-move-1) var(--hb-ease-out);
	}
	.card:active {
		transform: scale(0.98);
		transition-duration: 60ms;
	}
	.card:hover,
	.card:focus-visible {
		border-color: var(--hb-line-strong);
		outline: none;
	}
	.idea {
		gap: 0.625rem;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.fact-text {
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-3);
	}
	.top {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.name {
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
		line-height: 1.4;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.description {
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.approval {
		gap: 0.35rem;
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.inside {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
	}
	.thing {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.what {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* At the bottom, whatever the height of its neighbours. */
	.meta {
		display: flex;
		align-items: center;
		gap: 0.875rem;
		margin-top: auto;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.fact {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		flex: none;
	}
	.fact.next {
		flex: 0 1 auto;
		min-width: 0;
	}
	.fact.next .what {
		color: var(--hb-text-2);
	}
	.live {
		color: var(--hb-ok);
	}
	.live .point {
		background: var(--hb-ok);
	}
</style>
