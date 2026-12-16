<script lang="ts" module>
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import type { OsItem } from '#lib';
	// Les choses du catalogue déjà retrouvées par leur identifiant
	// (`<Item id="…"/>`) : une même pastille revient souvent.
	const trouvees = new Map<string, Promise<OsItem | undefined>>();
</script>

<script lang="ts">
	// Un objet de l'OS cité dans un message (voir #lib/objets.ts) : une
	// pastille dans le fil du texte. Un hub, une app et un thread s'ouvrent
	// d'un clic ; un agent et un fichier sont seulement nommés.
	import { resolve } from '$app/paths';
	import { core } from '#lib';
	import { sansBalises, type ObjetCite } from '#lib/objets.js';
	import Self from './Objet.svelte';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import AppIcon from './home/AppIcon.svelte';
	import { ink } from '#lib/palette.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import MessagesIcon from '@lucide/svelte/icons/messages-square';
	import BotIcon from '@lucide/svelte/icons/bot';
	import FileIcon from '@lucide/svelte/icons/file';
	import FileTextIcon from '@lucide/svelte/icons/file-text';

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
	// `<Item id="…"/>` : le cœur dit ce que c'est. Un hub, une app, un agent
	// ou un thread deviennent leur pastille ; un doc ou un fichier
	// s'ouvrent dans leur hub.
	let chose = $state<OsItem | undefined>();
	let cherchee = $state(false);
	$effect(() => {
		if (objet.tag !== 'Item') return;
		const id = objet.id;
		// Seulement l'identifiant opaque du catalogue : une référence en
		// clair (`file:~/…`) ferait dire à la pastille ce que l'agent veut.
		if (!/^x[0-9a-f]{16}$/.test(id)) {
			cherchee = true;
			return;
		}
		let p = trouvees.get(id);
		if (!p) {
			p = core.osRelated(id, { limit: 1 }).then(
				(r) => r.item,
				() => {
					// Un échec n'est pas gardé : la prochaine pastille réessaie.
					trouvees.delete(id);
					return undefined;
				}
			);
			trouvees.set(id, p);
		}
		p.then((c) => {
			if (objet.id === id) {
				chose = c;
				cherchee = true;
			}
		});
	});
	const cle = $derived(chose ? chose.ref.slice(chose.kind.length + 1) : '');
	const comme = $derived.by((): ObjetCite | undefined => {
		if (!chose) return undefined;
		// Ce qu'une app a donné à chercher : la pastille de l'app, à son titre.
		if (chose.kind === 'item') return { tag: 'App', id: chose.scope, label: chose.title };
		const tag = ({ hub: 'Hub', app: 'App', agent: 'Agent', service: 'Agent', thread: 'Thread' } as const)[
			chose.kind as 'hub' | 'app' | 'agent' | 'service' | 'thread'
		];
		return tag ? { tag, id: cle, label: chose.kind === 'thread' ? '' : chose.title } : undefined;
	});
	const dansHub = $derived(chose?.hubs?.[0]);

	/** L'icône que l'app fournit (toujours en <img> : son SVG ne s'exécute pas). */
	const icone = $derived(objet.tag === 'App' ? memo.apps.find((a) => a.id === objet.id)?.icon : undefined);
</script>

{#if objet.tag === 'Item'}
	{#if comme}
		<Self objet={comme} {onthread} />
	{:else if chose && chose.kind === 'page'}
		<!-- A Web page of a hub's Web tab (lot W4): its name, from the core. -->
		{#if chose.scope}
			<a
				class="hb-object"
				href={resolve('/hub') + '?id=' + encodeURIComponent(chose.scope) + '&tab=web&page=' + encodeURIComponent(cle)}
				title="Open the page"
				onclick={() => session.modal && session.fermerSansRetour()}
			>
				<GlobeIcon class="size-3.5" color={ink.accent} /><span>{chose.title}</span>
			</a>
		{:else}
			<!-- A page without a hub: Home's Web tab (lot W6). -->
			<a
				class="hb-object"
				href={resolve('/web') + '?page=' + encodeURIComponent(cle)}
				title="Open the page"
				onclick={() => session.modal && session.fermerSansRetour()}
			>
				<GlobeIcon class="size-3.5" color={ink.accent} /><span>{chose.title}</span>
			</a>
		{/if}
	{:else if chose && dansHub}
		<a
			class="hb-object"
			href={resolve('/hub') +
				'?id=' +
				encodeURIComponent(dansHub.id) +
				'&member=' +
				encodeURIComponent(chose.kind === 'doc' ? 'app:org.hubio.docs' : 'file:' + cle)}
			title={`Open in ${dansHub.name}`}
		>
			{#if chose.kind === 'doc'}<FileTextIcon class="size-3.5" color={ink.accent} />{:else}<FileIcon class="size-3.5" color={ink.accent} />{/if}<span>{chose.title}</span>
		</a>
	{:else if chose}
		<span class="hb-object inerte" title={cle}>
			{#if chose.kind === 'doc'}<FileTextIcon class="size-3.5" color={ink.accent} />{:else}<FileIcon class="size-3.5" color={ink.accent} />{/if}<span>{chose.title}</span>
		</span>
	{:else if cherchee}
		<!-- Plus rien sous cet identifiant : le nom donné, s'il y en a un. -->
		{objet.label || 'an item that is no longer there'}
	{:else}
		<span class="hb-object inerte"><span>…</span></span>
	{/if}
{:else if !objet.id}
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
