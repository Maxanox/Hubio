<script lang="ts">
	// Le texte d'une demande de l'utilisateur : tel qu'il l'a écrit, avec
	// en pastilles les objets qu'il a mentionnés (@ ou #).
	// La sélection jointe depuis une app (#lib/contexte-app) : une citation
	// au-dessus du texte.
	import { decouper } from '#lib/objets.js';
	import { lireVu, extrait } from '#lib/contexte-app.js';
	import Objet from './Objet.svelte';

	let { texte, onthread }: { texte: string; onthread?: (id: number) => void } = $props();
	const lu = $derived(lireVu(texte));
	const morceaux = $derived(decouper(lu.reste));
</script>

{#if lu.vu}<span class="vu" title={lu.vu.selection || lu.vu.path}
		>{#if lu.vu.selection}“{extrait(lu.vu.selection, 160)}”{:else}{lu.vu.title ?? lu.vu.path}{/if}<span class="de">
			· {lu.vu.selection && lu.vu.title ? `${lu.vu.title}, ` : ''}{lu.vu.app}</span
		></span
	>{/if}{#each morceaux as m, i (i)}{#if typeof m === 'string'}{m}{:else}<Objet objet={m} {onthread} />{/if}{/each}

<style>
	.vu {
		display: block;
		margin-bottom: 0.375rem;
		padding-left: 0.625rem;
		border-left: 2px solid var(--hb-line-strong);
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		white-space: normal;
	}
	.de {
		color: var(--hb-text-3);
	}
</style>
