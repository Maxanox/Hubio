<script lang="ts">
	// Le texte d'une demande de l'utilisateur : tel qu'il l'a écrit, avec
	// en pastilles les objets qu'il a mentionnés (@ ou #).
	import { decouper } from '#lib/objets.js';
	import Objet from './Objet.svelte';

	let { texte, onthread }: { texte: string; onthread?: (id: number) => void } = $props();
	const morceaux = $derived(decouper(texte));
</script>

{#each morceaux as m, i (i)}{#if typeof m === 'string'}{m}{:else}<Objet objet={m} {onthread} />{/if}{/each}
