<script lang="ts" module>
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import type { OsItem } from '#lib';
	// Les choses du catalogue déjà retrouvées par leur identifiant
	// (`<Item id="…"/>`) : une même pastille revient souvent.
	const found = new Map<string, Promise<OsItem | undefined>>();
</script>

<script lang="ts">
	// Un objet de l'OS cité dans un message (voir #lib/objects.ts) : une
	// pastille dans le fil du texte. Un hub, une app et un thread s'ouvrent
	// d'un clic ; un agent et un fichier sont seulement nommés.
	import { resolve } from '$app/paths';
	import { core } from '#lib';
	import { fileUrl, kindOf } from '#lib/files.js';
	import { openPath } from '#lib/open-path.js';
	import { stripTags, type CitedObject } from '#lib/objects.js';
	import Self from './ObjectChip.svelte';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import AppIcon from './home/AppIcon.svelte';
	import { ink } from '#lib/palette.svelte.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import MessagesIcon from '@lucide/svelte/icons/messages-square';
	import BotIcon from '@lucide/svelte/icons/bot';
	import FileIcon from '@lucide/svelte/icons/file';
	import FileTextIcon from '@lucide/svelte/icons/file-text';

	let {
		object,
		onthread,
		pictures = false
	}: {
		object: CitedObject;
		onthread?: (id: number) => void;
		/** A picture of the user shows itself, not only its name. */
		pictures?: boolean;
	} = $props();

	// Le nom : celui que l'auteur a écrit, sinon celui que l'OS connaît (un
	// agent cite parfois l'identifiant seul), jamais l'identifiant brut
	// quand on peut l'éviter.
	const known = $derived.by(() => {
		if (object.tag === 'App') return memo.apps.find((a) => a.id === object.id)?.name;
		if (object.tag === 'Hub') return memo.hubs.find((h) => h.id === object.id)?.name;
		if (object.tag === 'Agent') return memo.components.find((c) => c.id === object.id)?.name;
		if (object.tag === 'Thread') return memo.tasks.find((t) => String(t.id) === object.id)?.description;
		return undefined;
	});
	const name = $derived(
		(object.label && object.label !== object.id ? object.label : '') ||
			(known ? stripTags(known).slice(0, 60) : '') ||
			(object.tag === 'Thread' ? `thread ${object.id}` : object.id)
	);
	// `<Item id="…"/>` : le cœur dit ce que c'est. Un hub, une app, un agent
	// ou un thread deviennent leur pastille ; un doc ou un fichier
	// s'ouvrent dans leur hub.
	let thing = $state<OsItem | undefined>();
	let looked = $state(false);
	$effect(() => {
		if (object.tag !== 'Item') return;
		const id = object.id;
		// Seulement l'identifiant opaque du catalogue : une référence en
		// clair (`file:~/…`) ferait dire à la pastille ce que l'agent veut.
		if (!/^x[0-9a-f]{16}$/.test(id)) {
			looked = true;
			return;
		}
		let p = found.get(id);
		if (!p) {
			p = core.osRelated(id, { limit: 1 }).then(
				(r) => r.item,
				() => {
					// Un échec n'est pas gardé : la prochaine pastille réessaie.
					found.delete(id);
					return undefined;
				}
			);
			found.set(id, p);
		}
		p.then((c) => {
			if (object.id === id) {
				thing = c;
				looked = true;
			}
		});
	});
	const key = $derived(thing ? thing.ref.slice(thing.kind.length + 1) : '');
	const asObject = $derived.by((): CitedObject | undefined => {
		// A path where the identifier goes: that file, by its own name.
		const path = object.id.match(/^(?:(?:file|doc):)?(~\/.+)$/)?.[1];
		if (object.tag === 'Item' && path) return { tag: 'File', id: path, label: path.split('/').pop() ?? path };
		if (!thing) return undefined;
		// Ce qu'une app a donné à chercher : la pastille de l'app, à son titre.
		if (thing.kind === 'item') return { tag: 'App', id: thing.scope, label: thing.title };
		const tag = ({ hub: 'Hub', app: 'App', agent: 'Agent', service: 'Agent', thread: 'Thread' } as const)[
			thing.kind as 'hub' | 'app' | 'agent' | 'service' | 'thread'
		];
		return tag ? { tag, id: key, label: thing.kind === 'thread' ? '' : thing.title } : undefined;
	});
	const inHub = $derived(thing?.hubs?.[0]);
	const picture = $derived.by(() => {
		if (!pictures) return '';
		const path = object.tag === 'File' ? object.id : thing?.kind === 'file' ? key : '';
		return path.startsWith('~/') && kindOf({ name: path, dir: false }) === 'image' ? path : '';
	});
	/** The picture that can't be drawn: its chip instead. */
	let broken = $state('');

	/** L'icône que l'app fournit (toujours en <img> : son SVG ne s'exécute pas). */
	const icon = $derived(object.tag === 'App' ? memo.apps.find((a) => a.id === object.id)?.icon : undefined);
</script>

{#if picture && broken !== picture}
	<button type="button" class="picture" title={picture} onclick={() => openPath(picture)}>
		<img src={fileUrl({ path: picture, modified_ms: 0 }, 720)} alt={name} onerror={() => (broken = picture)} />
	</button>
{:else if object.tag === 'Item'}
	{#if asObject}
		<Self object={asObject} {onthread} {pictures} />
	{:else if thing && thing.kind === 'page'}
		<!-- A Web page of a hub's Web tab (lot W4): its name, from the core. -->
		{#if thing.scope}
			<a
				class="hb-object"
				href={resolve('/hub') + '?id=' + encodeURIComponent(thing.scope) + '&tab=web&page=' + encodeURIComponent(key)}
				title="Open the page"
				onclick={() => session.modal && session.closeWithoutReturn()}
			>
				<GlobeIcon class="size-3.5" color={ink.accent} /><span>{thing.title}</span>
			</a>
		{:else}
			<!-- A page without a hub: Home's Web tab (lot W6). -->
			<a
				class="hb-object"
				href={resolve('/web') + '?page=' + encodeURIComponent(key)}
				title="Open the page"
				onclick={() => session.modal && session.closeWithoutReturn()}
			>
				<GlobeIcon class="size-3.5" color={ink.accent} /><span>{thing.title}</span>
			</a>
		{/if}
	{:else if thing && inHub}
		<a
			class="hb-object"
			href={resolve('/hub') +
				'?id=' +
				encodeURIComponent(inHub.id) +
				'&member=' +
				encodeURIComponent(thing.kind === 'doc' ? 'app:org.hubio.docs' : 'file:' + key)}
			title={`Open in ${inHub.name}`}
		>
			{#if thing.kind === 'doc'}<FileTextIcon class="size-3.5" color={ink.accent} />{:else}<FileIcon class="size-3.5" color={ink.accent} />{/if}<span>{thing.title}</span>
		</a>
	{:else if thing}
		<button type="button" class="hb-object" title="Open" onclick={() => openPath(key)}>
			{#if thing.kind === 'doc'}<FileTextIcon class="size-3.5" color={ink.accent} />{:else}<FileIcon class="size-3.5" color={ink.accent} />{/if}<span>{thing.title}</span>
		</button>
	{:else if looked}
		<!-- Plus rien sous cet identifiant : le nom donné, s'il y en a un. -->
		{object.label}{#if !object.label}<span class="hb-object inert" title="Nothing is known under the identifier given"><span>unknown item</span></span>{/if}
	{:else}
		<span class="hb-object inert"><span>…</span></span>
	{/if}
{:else if !object.id}
	<!-- Sans identifiant (balise mal formée) : seulement son nom, dans la phrase. -->
	{object.label}
{:else if object.tag === 'Hub'}
	<a class="hb-object" href={resolve('/hub') + '?id=' + encodeURIComponent(object.id)} title="Open the hub" onclick={() => session.modal && session.closeWithoutReturn()}>
		<LayersIcon class="size-3.5" color={ink.accent} /><span>{name}</span>
	</a>
{:else if object.tag === 'App'}
	<a class="hb-object" href={resolve('/app') + '?id=' + encodeURIComponent(object.id)} title="Open the app" onclick={() => session.modal && session.closeWithoutReturn()}>
		{#if icon}<img class="icon" src={icon} alt="" />{:else}<AppIcon id={object.id} kind="app" size="xs" />{/if}<span>{name}</span>
	</a>
{:else if object.tag === 'Thread' && onthread && /^[0-9]+$/.test(object.id)}
	<button type="button" class="hb-object" onclick={() => onthread(Number(object.id))} title="Open the thread">
		<MessagesIcon class="size-3.5" color={ink.accent} /><span>{name}</span>
	</button>
{:else if object.tag === 'File' && /^~\//.test(object.id)}
	<button type="button" class="hb-object" title={object.id} onclick={() => openPath(object.id)}>
		<FileIcon class="size-3.5" color={ink.accent} /><span>{name}</span>
	</button>
{:else}
	<span class="hb-object inert" title={object.id}>
		{#if object.tag === 'Agent'}
			<BotIcon class="size-3.5" color={ink.accent} />
		{:else if object.tag === 'File'}
			<FileIcon class="size-3.5" color={ink.accent} />
		{:else}
			<MessagesIcon class="size-3.5" color={ink.accent} />
		{/if}<span>{name}</span>
	</span>
{/if}

<style>
	.picture {
		display: block;
		width: fit-content;
		max-width: min(100%, 22rem);
		margin: 0.5rem 0;
		padding: 0;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		overflow: hidden;
		cursor: pointer;
	}
	.picture:hover {
		border-color: var(--hb-accent-line);
	}
	.picture img {
		display: block;
		max-width: 100%;
		max-height: 15rem;
	}
	.icon {
		width: 1rem;
		height: 1rem;
		border-radius: 0.25rem;
	}
</style>
