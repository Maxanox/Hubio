<script lang="ts">
	// La barre d'une page de Hubio autre que l'accueil : retour à l'accueil, le
	// titre, une note, puis les actions de la page. Même hauteur et même trait
	// que la barre système de l'accueil.
	import { resolve } from '$app/paths';
	import type { Snippet } from 'svelte';
	import { ink } from '#lib/palette.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';

	let { title, note, children }: { title: string; note?: string; children?: Snippet } = $props();
</script>

<header class="hb-bar">
	<a class="hb-btn quiet" href={resolve('/')}><ArrowLeftIcon class="size-3.5" color={ink.muted} /> Accueil</a>
	<span class="hb-bar-title">{title}</span>
	{#if note}<span class="truncate">{note}</span>{/if}
	<span class="hb-bar-spacer"></span>
	{@render children?.()}
</header>
