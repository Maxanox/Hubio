<script lang="ts">
	// L'en-tête d'une page de Hubio hors des lieux (Components, Agents) : le
	// titre, une note, puis les actions de la page. La barre du haut (et son
	// fil d'Ariane) est au-dessus : on revient par elle, pas par un bouton ici.
	import type { Snippet } from 'svelte';

	let { title, note, children }: { title: string; note?: string; children?: Snippet } = $props();
</script>

<header class="hb-bar">
	<span class="hb-bar-title">{title}</span>
	{#if note}<span class="truncate">{note}</span>{/if}
	<span class="hb-bar-spacer"></span>
	{@render children?.()}
</header>
