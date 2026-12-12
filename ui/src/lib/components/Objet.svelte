<script lang="ts">
	// Un objet de l'OS cité dans un message (voir #lib/objets.ts) : une
	// pastille dans le fil du texte. Un hub, une app et un thread s'ouvrent
	// d'un clic ; un agent et un fichier sont seulement nommés.
	import { resolve } from '$app/paths';
	import { sansBalises, type ObjetCite } from '#lib/objets.js';
	import { memo } from '#lib/memo.js';
	import AppIcon from './home/AppIcon.svelte';
	import { ink } from '#lib/palette.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import MessagesIcon from '@lucide/svelte/icons/messages-square';
	import BotIcon from '@lucide/svelte/icons/bot';
	import FileIcon from '@lucide/svelte/icons/file';

	let { objet, onthread }: { objet: ObjetCite; onthread?: (id: number) => void } = $props();

	// Le nom : celui que l'auteur a écrit, sinon celui que l'OS connaît (un
	// agent cite parfois l'identifiant seul), jamais l'identifiant brut
	// quand on peut l'éviter.
	const connu = $derived.by(() => {
		if (objet.tag === 'App') return memo.apps.find((a) => a.id === objet.id)?.name;
		if (objet.tag === 'Hub') return memo.hubs.find((h) => h.id === objet.id)?.name;
		if (objet.tag === 'Agent') return memo.components.find((c) => c.id === objet.id)?.name;
		if (objet.tag === 'Thread') return memo.tasks.find((t) => String(t.id) === objet.id)?.description;
		return undefined;
	});
	const nom = $derived(
		(objet.label && objet.label !== objet.id ? objet.label : '') ||
			(connu ? sansBalises(connu).slice(0, 60) : '') ||
			(objet.tag === 'Thread' ? `thread ${objet.id}` : objet.id)
	);
	/** L'icône que l'app fournit (toujours en <img> : son SVG ne s'exécute pas). */
	const icone = $derived(objet.tag === 'App' ? memo.apps.find((a) => a.id === objet.id)?.icon : undefined);
</script>

{#if !objet.id}
	<!-- Sans identifiant (balise mal formée) : seulement son nom, dans la phrase. -->
	{objet.label}
{:else if objet.tag === 'Hub'}
	<a class="hb-object" href={resolve('/hub') + '?id=' + encodeURIComponent(objet.id)} title="Open the hub">
		<LayersIcon class="size-3.5" color={ink.accent} /><span>{nom}</span>
	</a>
{:else if objet.tag === 'App'}
	<a class="hb-object" href={resolve('/app') + '?id=' + encodeURIComponent(objet.id)} title="Open the app">
		{#if icone}<img class="icone" src={icone} alt="" />{:else}<AppIcon id={objet.id} kind="app" size="xs" />{/if}<span>{nom}</span>
	</a>
{:else if objet.tag === 'Thread' && onthread && /^[0-9]+$/.test(objet.id)}
	<button type="button" class="hb-object" onclick={() => onthread(Number(objet.id))} title="Open the thread">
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

<style>
	.icone {
		width: 1rem;
		height: 1rem;
		border-radius: 0.25rem;
	}
</style>
