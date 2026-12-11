<script lang="ts">
	// Un objet de l'OS cité dans un message (voir #lib/objets.ts) : une
	// pastille dans le fil du texte. Un hub, une app et un thread s'ouvrent
	// d'un clic ; un agent et un fichier sont seulement nommés.
	import { resolve } from '$app/paths';
	import type { ObjetCite } from '#lib/objets.js';
	import { ink } from '#lib/palette.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import MessagesIcon from '@lucide/svelte/icons/messages-square';
	import BotIcon from '@lucide/svelte/icons/bot';
	import FileIcon from '@lucide/svelte/icons/file';

	let { objet, onthread }: { objet: ObjetCite; onthread?: (id: number) => void } = $props();

	const nom = $derived(objet.label || (objet.tag === 'Thread' ? `thread ${objet.id}` : objet.id));
</script>

{#if objet.tag === 'Hub'}
	<a class="hb-object" href={resolve('/hub') + '?id=' + encodeURIComponent(objet.id)} title="Ouvrir le hub">
		<LayersIcon class="size-3.5" color={ink.accent} /><span>{nom}</span>
	</a>
{:else if objet.tag === 'App'}
	<a class="hb-object" href={resolve('/app') + '?id=' + encodeURIComponent(objet.id)} title="Ouvrir l'app">
		<AppWindowIcon class="size-3.5" color={ink.accent} /><span>{nom}</span>
	</a>
{:else if objet.tag === 'Thread' && onthread && /^[0-9]+$/.test(objet.id)}
	<button type="button" class="hb-object" onclick={() => onthread(Number(objet.id))} title="Ouvrir le thread">
		<MessagesIcon class="size-3.5" color={ink.accent} /><span>{nom}</span>
	</button>
{:else}
	<span class="hb-object inerte" title={objet.id}>
		{#if objet.tag === 'Agent'}
			<BotIcon class="size-3.5" color={ink.accent} />
		{:else if objet.tag === 'File'}
			<FileIcon class="size-3.5" color={ink.accent} />
		{:else}
			<MessagesIcon class="size-3.5" color={ink.accent} />
		{/if}<span>{nom}</span>
	</span>
{/if}
