<script lang="ts">
	// Les hubs sur l'accueil : une carte par lieu de travail (un voyage, un
	// projet), avec ce qu'il contient, ce qui y tourne et ce qui y attend ton
	// accord. « Nouveau » en crée un sur place.
	import { resolve } from '$app/paths';
	import type { HubSummary } from '#lib/hubs.js';
	import HubIcon from '../hub/HubIcon.svelte';
	import { ink } from '#lib/palette.svelte.js';
	import MapIcon from '@lucide/svelte/icons/map';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import { n } from '../hub/Block.svelte';

	let {
		hubs,
		pending,
		oncreate
	}: {
		hubs: HubSummary[];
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

	function open() {
		creation = true;
		error = '';
		setTimeout(() => field?.focus(), 0);
	}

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

	const plural = (n: number, word: string) => `${n} ${word}${n > 1 ? 's' : ''}`;
</script>

<section class="flex flex-col gap-3" aria-label="Your hubs">
	<header class="header">
		<h2 class="hb-label">Your hubs</h2>
		<span class="flex gap-1">
			<a class="hb-btn quiet" href={resolve('/map')} title="Everything Hubio knows">
				<MapIcon class="size-3.5" color={ink.muted} data-n={n()} /> Map
			</a>
			<button class="hb-btn quiet" onclick={open}>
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
					<span class="meta">
						{plural(h.members, 'resource')}
						<span class="sep">·</span>
						{#if h.live_tasks > 0}
							{h.live_tasks} running
						{:else if h.tasks > 0}
							{plural(h.tasks, 'task')}, nothing running
						{:else}
							no tasks
						{/if}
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
		grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr));
		gap: 0.75rem;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 1rem;
		padding: 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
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
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		outline: none;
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
	.meta {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.sep {
		margin: 0 0.25rem;
	}
</style>
