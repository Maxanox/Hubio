<script lang="ts">
	// Le widget d'une app, dans un bloc du Home ou d'un hub. Deux formes :
	// une vue en briques (`view`, ou `views.S|M|L` pour une taille), que
	// Brick.svelte dessine ; sinon la carte simple (titre, valeur, légende,
	// barre, lignes), qui montre plus de lignes quand le bloc grandit. Un
	// clic ouvre l'app. Le widget ne reçoit que des données vérifiées par le
	// cœur : jamais de HTML ni de code.
	import type { PreviewCard } from '#lib/hubs.js';
	import Brick from './Brick.svelte';
	import { cartePour, heure, prochainChangement, seconde, vivant, vuePour, type WidgetSize } from './widget.js';

	let {
		card: brute,
		label,
		size,
		updated = null,
		onopen
	}: {
		card: PreviewCard | null;
		/** Quand l'app a donné la carte (ms), pour « Updated 3 h ago ». */
		updated?: number | null;
		/** Ce que montre le widget (table [widget] du manifeste). */
		label: string;
		size: WidgetSize;
		onopen: () => void;
	} = $props();

	// L'heure vivante (comptes à rebours, « il y a 5 min ») avance sans
	// l'app : à la seconde pour un compte à rebours de moins d'une heure, à
	// la minute sinon ; pas d'horloge sans heure dans l'arbre.
	let now = $state(Date.now());
	// La carte du moment : les entrées passées de la timeline appliquées.
	const card = $derived(cartePour(brute, now));
	const vue = $derived(vuePour(card, size));
	// La carte change d'elle-même (timeline, péremption) : un réveil juste
	// à ce moment-là, sans attendre l'app ni le relevé du Home.
	const prochain = $derived(prochainChangement(brute, now));
	$effect(() => {
		if (prochain === null) return;
		const cible = prochain;
		let t: ReturnType<typeof setTimeout>;
		// Réarmé tant que l'heure n'est pas là (un délai de plus de 24 jours
		// est coupé, une horloge peut reculer).
		const armer = () => {
			const dans = Math.min(Math.max(cible - Date.now(), 0) + 50, 2 ** 31 - 1);
			t = setTimeout(() => {
				now = Date.now();
				if (now < cible) armer();
			}, dans);
		};
		armer();
		return () => clearTimeout(t);
	});
	const perime = $derived(typeof brute?.expires_ms === 'number' && now >= brute.expires_ms);
	const etat = $derived(
		brute?.error
			? brute.error
			: perime
				? updated
					? `Out of date · updated ${heure(updated, 'relative', now).replace(/^now$/, 'just now')}`
					: 'Out of date'
				: null
	);
	// Relu à chaque tic : sous l'heure, le compte à rebours passe à la
	// seconde ; fini, il revient à la minute.
	const rapide = $derived(vivant(vue) && seconde(vue, now));
	// Périmée : « updated 3 h ago » avance aussi.
	const vieillit = $derived(typeof brute?.expires_ms === 'number' && now >= brute.expires_ms && !!updated);
	$effect(() => {
		if (!vivant(vue) && !vieillit) return;
		const pas = rapide ? 1000 : 30000;
		const t = setInterval(() => (now = Date.now()), pas);
		return () => clearInterval(t);
	});

	// Sans padding à la racine, le cadre en donne un.
	const racine = $derived(vue && typeof vue.padding !== 'number' ? { ...vue, padding: 16 } : vue);
	const lignes = $derived(size === 'L' ? 6 : size === 'M' ? 3 : 2);
</script>

<button class={['widget', racine ? 'briques' : 'carte', etat && 'pale']} onclick={onopen} title="Open">
	{#if racine}
		<span class="racine"><Brick node={{ ...racine, width: 'fill', height: 'fill' }} {now} /></span>
	{:else}
		<span class="titre">{card?.title ?? label}</span>
		{#if !card}
			<span class="hb-hint">Nothing yet: the app shows it here once it has run.</span>
		{:else}
			{#if card.value}
				<span class="valeur">{card.value}</span>
			{/if}
			{#if card.caption}
				<span class="hb-hint">{card.caption}</span>
			{/if}
			{#if typeof card.progress === 'number'}
				<span class="barre"><span style="width: {Math.round(card.progress * 100)}%"></span></span>
			{/if}
			{#if (card.items ?? []).length > 0}
				<span class="lignes">
					{#each (card.items ?? []).slice(0, lignes) as l, i (i)}
						<span class="ligne">
							<span class="nom">{l.label}</span>
							{#if l.value}<span class="quand">{l.value}</span>{/if}
						</span>
					{/each}
					{#if (card.items ?? []).length > lignes}
						<span class="hb-hint">+{(card.items ?? []).length - lignes} more</span>
					{/if}
				</span>
			{/if}
		{/if}
	{/if}
	{#if etat}
		<span class={['etat', brute?.error && 'erreur']}>{etat}</span>
	{/if}
</button>

<style>
	.widget {
		display: flex;
		flex-direction: column;
		flex: 1;
		width: 100%;
		min-width: 0;
		min-height: 0;
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.carte {
		gap: 0.35rem;
	}
	/* Périmée ou en erreur : la carte d'avant reste, pâlie, avec une ligne
	   qui dit pourquoi (la ligne, elle, reste nette). */
	.pale > :not(.etat) {
		opacity: 0.5;
	}
	.etat {
		display: block;
		padding: 0.3rem 0.75rem 0.4rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.carte .etat {
		padding: 0.2rem 0 0;
	}
	.etat.erreur {
		color: rgb(240, 180, 90);
	}
	.briques {
		height: 100%;
		border-radius: inherit;
		overflow: hidden;
	}
	.racine {
		display: flex;
		flex: 1;
		min-height: 0;
		border-radius: inherit;
	}
	.titre {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}
	.valeur {
		font-size: 1.75rem;
		font-weight: 600;
		line-height: 1.1;
	}
	.barre {
		display: block;
		height: 0.35rem;
		border-radius: 9999px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.barre span {
		display: block;
		height: 100%;
		border-radius: 9999px;
		background: var(--hb-accent);
	}
	.lignes {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.15rem;
	}
	.ligne {
		display: flex;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.quand {
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
</style>
