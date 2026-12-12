<script lang="ts" module>
	/** Ce qu'affiche le corps de la page d'un hub. */
	export type HubTab =
		| { kind: 'overview' }
		| { kind: 'member'; key: string }
		| { kind: 'threads' }
		| { kind: 'activity' };
</script>

<script lang="ts">
	// Les onglets d'un hub : la vue d'ensemble, puis une ressource par onglet
	// (fichiers, notes, apps, vues ; les agents travaillent, ils n'ont pas
	// d'onglet), « + » pour en ranger une ; à droite les threads et
	// l'activité du hub, et « Ranger » pour arranger la vue d'ensemble.
	import type { Component } from '#lib';
	import { isResource, memberKey, memberName, type HubMember, type Member, type NameOf } from '#lib/hubs.js';
	import { ink } from '#lib/palette.js';
	import { glisse } from '#lib/glisse.js';
	import { n } from './Block.svelte';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		tab,
		members,
		components,
		threads,
		waiting,
		waitingByMember,
		arranging,
		agentName,
		onselect,
		onadd,
		onremove,
		onarrange
	}: {
		tab: HubTab;
		members: Member[];
		/** Les apps et agents installés, pour « + ». */
		components: Component[];
		threads: number;
		/** Accords en attente dans tout le hub. */
		waiting: number;
		/** Accords en attente par ressource (clé du membre). */
		waitingByMember: Record<string, number>;
		arranging: boolean;
		agentName: NameOf;
		onselect: (tab: HubTab) => void;
		/** Range un membre ; rend un message d'erreur, ou rien. */
		onadd: (m: HubMember) => Promise<string | void>;
		onremove: (m: HubMember) => void;
		onarrange: (on: boolean) => void;
	} = $props();

	const ressources = $derived(members.filter(isResource));
	const agents = $derived(members.filter((m) => m.kind === 'agent'));
	const actif = (t: HubTab) =>
		t.kind === tab.kind && (t.kind !== 'member' || (tab.kind === 'member' && t.key === tab.key));

	// « + » : ranger un fichier, une app ou un agent, ou étiqueter une note
	// (elle n'est pas rangée : la vue Notes du hub la montre).
	let ajout = $state(false);
	let sorte: HubMember['kind'] = $state('note');
	let cible = $state('');
	let erreur = $state('');
	const apps = $derived(components.filter((c) => c.kind === 'app'));
	const agentsConnus = $derived(components.filter((c) => c.kind === 'agent'));

	async function ajouter(event: SubmitEvent) {
		event.preventDefault();
		const target = cible.trim();
		if (!target) return;
		erreur = (await onadd({ kind: sorte, target })) ?? '';
		if (!erreur) {
			ajout = false;
			cible = '';
		}
	}

	function changerSorte(k: HubMember['kind']) {
		sorte = k;
		cible = k === 'app' ? (apps[0]?.id ?? '') : k === 'agent' ? (agentsConnus[0]?.id ?? '') : '';
		erreur = '';
	}
</script>

<nav class="onglets" aria-label="Hub resources" use:glisse={{ actif: '.onglet.actif:not(.plus)' }}>
	<div class="gauche">
		<button class={['onglet', actif({ kind: 'overview' }) && 'actif']} onclick={() => onselect({ kind: 'overview' })}>
			<LayersIcon class="size-3.5" color={ink.muted} data-n={n()} /> Overview
		</button>
		{#each ressources as m (memberKey(m))}
			{@const t = { kind: 'member', key: memberKey(m) } as HubTab}
			<span class={['onglet', actif(t) && 'actif']}>
				<button class="libelle" onclick={() => onselect(t)} title={m.target}>
					{#if m.kind === 'note'}
						<StickyNoteIcon class="size-3.5" color={ink.ok} data-n={n()} />
					{:else if m.kind === 'file'}
						<FolderIcon class="size-3.5" color={ink.accent} data-n={n()} />
					{:else}
						<AppWindowIcon class="size-3.5" color={ink.muted} data-n={n()} />
					{/if}
					<span class="nom">{memberName(m, agentName)}</span>
					{#if waitingByMember[memberKey(m)]}<span class="point" title="Needs your approval"></span>{/if}
				</button>
				{#if arranging}
					<button class="retirer" onclick={() => onremove(m)} aria-label="Remove from the hub" title="Remove from the hub (nothing is deleted)">
						<XIcon class="size-3" color={ink.faint} data-n={n()} />
					</button>
				{/if}
			</span>
		{/each}
		{#if arranging}
			{#each agents as m (memberKey(m))}
				<span class="onglet agent">
					<span class="libelle">{memberName(m, agentName)}</span>
					<button class="retirer" onclick={() => onremove(m)} aria-label="Remove the agent from the hub">
						<XIcon class="size-3" color={ink.faint} data-n={n()} />
					</button>
				</span>
			{/each}
		{/if}
		<button class={['onglet', 'plus', ajout && 'actif']} onclick={() => (ajout = !ajout)} aria-label="Put a resource in this hub" title="Put a resource in this hub">
			<PlusIcon class="size-3.5" color={ink.muted} data-n={n()} />
		</button>
	</div>
	<div class="droite">
		<button class={['onglet', actif({ kind: 'threads' }) && 'actif']} onclick={() => onselect({ kind: 'threads' })}>
			<MessagesSquareIcon class="size-3.5" color={ink.muted} data-n={n()} /> Threads
			{#if threads > 0}<span class="compte">{threads}</span>{/if}
			{#if waiting > 0}<span class="point"></span>{/if}
		</button>
		<button class={['onglet', actif({ kind: 'activity' }) && 'actif']} onclick={() => onselect({ kind: 'activity' })}>
			<HistoryIcon class="size-3.5" color={ink.muted} data-n={n()} /> Activity
		</button>
		<button class={['hb-btn', arranging ? 'primary' : 'quiet']} onclick={() => onarrange(!arranging)}>
			{arranging ? 'Done' : 'Arrange'}
		</button>
	</div>
</nav>

{#if ajout}
	<form class="ajout" onsubmit={ajouter}>
		<div class="sortes" role="radiogroup" aria-label="What to add">
			{#each [['note', 'Tag a note'], ['file', 'A file or folder'], ['app', 'An app'], ['agent', 'An agent']] as [k, label] (k)}
				<button type="button" class={['hb-chip', sorte === k && 'accent']} role="radio" aria-checked={sorte === k} onclick={() => changerSorte(k as HubMember['kind'])}>{label}</button>
			{/each}
		</div>
		{#if sorte === 'app'}
			<select class="hb-input" bind:value={cible} aria-label="The app">
				{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
			</select>
		{:else if sorte === 'agent'}
			<select class="hb-input" bind:value={cible} aria-label="The agent">
				{#each agentsConnus as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
			</select>
		{:else}
			<input
				class="hb-input"
				bind:value={cible}
				placeholder={sorte === 'note' ? '~/Documents/Notes/Lisbon.md' : '~/Documents/Lisbon'}
				aria-label="The path, under ~"
				autocomplete="off"
			/>
		{/if}
		<button type="submit" class="hb-btn primary" disabled={!cible.trim()}>{sorte === 'note' ? 'Tag' : 'Add here'}</button>
		<button type="button" class="hb-btn quiet" onclick={() => (ajout = false)}>Cancel</button>
		<p class="hb-hint aide">
			{#if sorte === 'note'}
				The note gets this hub's tag and shows in the hub's Notes view. A note can be in several hubs.
			{:else}
				It's only a link: nothing is moved or copied. A file lives in one hub only.
			{/if}
		</p>
		{#if erreur}<p class="hb-error aide">{erreur}</p>{/if}
	</form>
{/if}

<style>
	.onglets {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		flex: none;
		height: 3rem;
		padding: 0 0.75rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.gauche,
	.droite {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		min-width: 0;
	}
	.gauche {
		overflow: hidden;
	}
	.droite {
		flex: none;
	}
	.onglet {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		flex: none;
		height: 2.125rem;
		padding: 0 0.75rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text-2);
		white-space: nowrap;
		cursor: pointer;
		position: relative;
		z-index: 1;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	.onglet:hover {
		color: var(--hb-text);
		background: var(--hb-surface);
	}
	.onglet.actif {
		color: var(--hb-text);
		background: var(--hb-surface-strong);
	}
	/* Le fond de l'onglet actif est le surlignage qui glisse (action glisse). */
	.onglets:global(.hb-glide-host) .onglet.actif:not(.plus) {
		background: none;
	}
	span.onglet {
		padding: 0 0.25rem 0 0;
	}
	.onglet.agent {
		color: var(--hb-text-3);
		padding-left: 0.75rem;
		cursor: default;
	}
	.libelle {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		height: 100%;
		padding: 0 0.5rem 0 0.75rem;
		border: 0;
		background: none;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.nom {
		max-width: 12rem;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.retirer {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.25rem;
		height: 1.25rem;
		border: 0;
		border-radius: 0.3rem;
		background: none;
		cursor: pointer;
	}
	.retirer:hover {
		background: var(--hb-surface-hover);
	}
	.plus {
		padding: 0 0.5rem;
	}
	.point {
		width: 0.375rem;
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.compte {
		min-width: 1.25rem;
		padding: 0 0.3rem;
		border-radius: 0.3rem;
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-xs);
		text-align: center;
		color: var(--hb-text-2);
	}
	.ajout {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		flex: none;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-panel);
	}
	.ajout .hb-input {
		width: 22rem;
		max-width: 100%;
	}
	.sortes {
		display: flex;
		gap: 0.375rem;
		margin-right: 0.5rem;
	}
	.sortes .hb-chip {
		height: 1.75rem;
		padding: 0 0.625rem;
		border: 0;
		font-family: inherit;
		cursor: pointer;
	}
	.aide {
		flex-basis: 100%;
	}
</style>
