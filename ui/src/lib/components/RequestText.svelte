<script lang="ts">
	// Le texte d'une demande de l'utilisateur : tel qu'il l'a écrit, avec
	// en pastilles les objets qu'il a mentionnés (@ ou #).
	// La sélection jointe depuis une app (#lib/contexte-app) : une citation
	// au-dessus du texte.
	import { splitObjects } from '#lib/objects.js';
	import { parseViewing, excerpt } from '#lib/app-context.js';
	import ObjectChip from './ObjectChip.svelte';

	let { text, onthread }: { text: string; onthread?: (id: number) => void } = $props();
	const parsed = $derived(parseViewing(text));
	const pieces = $derived(splitObjects(parsed.rest));
</script>

{#if parsed.seen}<span class="seen" title={parsed.seen.selection || parsed.seen.path}
		>{#if parsed.seen.selection}“{excerpt(parsed.seen.selection, 160)}”{:else}{parsed.seen.title ?? parsed.seen.path}{/if}<span class="from">
			· {parsed.seen.selection && parsed.seen.title ? `${parsed.seen.title}, ` : ''}{parsed.seen.app}</span
		></span
	>{/if}{#each pieces as m, i (i)}{#if typeof m === 'string'}{m}{:else}<ObjectChip object={m} {onthread} />{/if}{/each}

<style>
	.seen {
		display: block;
		margin-bottom: 0.375rem;
		padding-left: 0.625rem;
		border-left: 2px solid var(--hb-line-strong);
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		white-space: normal;
	}
	.from {
		color: var(--hb-text-3);
	}
</style>
