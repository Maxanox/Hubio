<script lang="ts" module>
	import type { Component } from 'svelte';

	/** Une pastille du contexte de la conversation : ce que Hubio a sous les
	 *  yeux quand on lui écrit ici (le hub, la ressource ouverte, ses threads…). */
	export interface Pastille {
		/** Unique dans la liste. */
		cle: string;
		libelle: string;
		/** Une icône Lucide. */
		icone: Component<Record<string, unknown>>;
		/** Couleur de l'icône (#lib/palette.js) ; ink.muted par défaut. */
		encre?: string;
		/** « attend ton accord » : la pastille prend l'ambre. */
		attention?: boolean;
		titre?: string;
		/** Ce que fait un clic (sinon la pastille n'est qu'une étiquette). */
		onclick?: () => void;
	}
</script>

<script lang="ts">
	// Les pastilles flottantes en bas du fil de la conversation, juste
	// au-dessus du champ (comme dans l'app Claude), et le bouton pour
	// redescendre quand on a remonté le fil.
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import { ink } from '#lib/palette.js';
	import { n } from '../hub/Block.svelte';

	let {
		pastilles,
		loin,
		onbas
	}: {
		pastilles: Pastille[];
		/** On a remonté le fil au-delà du seuil : le bouton pour redescendre apparaît. */
		loin: boolean;
		onbas: () => void;
	} = $props();
</script>

{#if pastilles.length > 0 || loin}
	<div class="pastilles">
		{#each pastilles as p (p.cle)}
			{@const Icone = p.icone}
			{#if p.onclick}
				<button type="button" class={['pastille', p.attention && 'attention']} title={p.titre} onclick={p.onclick}>
					<Icone class="size-3.5" color={p.attention ? ink.warn : (p.encre ?? ink.muted)} data-n={n()} />
					<span>{p.libelle}</span>
				</button>
			{:else}
				<span class={['pastille', p.attention && 'attention']} title={p.titre}>
					<Icone class="size-3.5" color={p.attention ? ink.warn : (p.encre ?? ink.muted)} data-n={n()} />
					<span>{p.libelle}</span>
				</span>
			{/if}
		{/each}
		{#if loin}
			<button type="button" class="pastille bas hb-rise-in" aria-label="Scroll to the latest message" title="Scroll to the latest message" onclick={onbas}>
				<ArrowDownIcon class="size-4" color={ink.text} data-n={n()} />
			</button>
		{/if}
	</div>
{/if}

<style>
	/* Posées par-dessus le bas du fil (le conteneur est en position: relative) :
	   le texte défile dessous, les pastilles restent juste au-dessus du champ. */
	.pastilles {
		position: absolute;
		left: 0.75rem;
		right: 0.75rem;
		bottom: 0.625rem;
		z-index: 1;
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		align-items: center;
		gap: 0.375rem;
		/* Les clics passent entre les pastilles, vers le fil. */
		pointer-events: none;
	}
	.pastille {
		pointer-events: auto;
		display: inline-flex;
		align-items: center;
		gap: 0.4375rem;
		flex: none;
		max-width: 16rem;
		height: 2rem;
		padding: 0 0.75rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-menu);
		box-shadow: 0 0.375rem 1.25rem rgb(0 0 0 / 0.35);
		color: var(--hb-text-2);
		font-family: inherit;
		font-size: var(--hb-text-sm);
		white-space: nowrap;
	}
	.pastille > span {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	button.pastille {
		cursor: pointer;
	}
	button.pastille:hover {
		color: var(--hb-text);
		border-color: var(--hb-text-3);
	}
	.pastille.attention {
		color: var(--hb-warn);
	}
	/* Le bouton pour redescendre : un rond, à la suite des pastilles. */
	.pastille.bas {
		justify-content: center;
		width: 2rem;
		padding: 0;
		color: var(--hb-text);
	}
</style>
