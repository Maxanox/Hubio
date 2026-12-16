<script lang="ts">
	// Ranger quelque chose dans un hub : un fichier, une app, un agent, ou
	// étiqueter une note (elle n'est pas rangée : la vue Notes du hub la
	// montre). S'ouvre en haut de la page du hub, depuis le menu des onglets
	// du fil d'Ariane (« Put something here »).
	import type { Component } from '#lib';
	import type { HubMember } from '#lib/hubs.js';

	let {
		components,
		onadd,
		onclose
	}: {
		/** Les apps et agents installés. */
		components: Component[];
		/** Range un membre ; rend un message d'erreur, ou rien. */
		onadd: (m: HubMember) => Promise<string | void>;
		onclose: () => void;
	} = $props();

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
			cible = '';
			onclose();
		}
	}

	function changerSorte(k: HubMember['kind']) {
		sorte = k;
		cible = k === 'app' ? (apps[0]?.id ?? '') : k === 'agent' ? (agentsConnus[0]?.id ?? '') : '';
		erreur = '';
	}
</script>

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
		<button type="button" class="hb-btn quiet" onclick={onclose}>Cancel</button>
		<p class="hb-hint aide">
			{#if sorte === 'note'}
				The note gets this hub's tag and shows in the hub's Notes view. A note can be in several hubs.
			{:else}
				It's only a link: nothing is moved or copied. A file lives in one hub only.
			{/if}
		</p>
		{#if erreur}<p class="hb-error aide">{erreur}</p>{/if}
	</form>

<style>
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
