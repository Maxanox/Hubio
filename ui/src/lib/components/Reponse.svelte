<script lang="ts">
	// Le texte d'une réponse d'agent, rendu en Markdown (svelte-streamdown :
	// il supporte un texte encore incomplet, qui arrive par morceaux).
	import { Streamdown, type Extension } from 'svelte-streamdown';
	import { resolve } from '$app/paths';
	import { ink } from '#lib/palette.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';

	/** Pose son numéro sur chaque élément d'une liste ordonnée. */
	function numeroter(node: HTMLElement) {
		const poser = () => {
			for (const ol of node.querySelectorAll('ol')) {
				let n = Number(ol.getAttribute('start') ?? 1);
				for (const li of ol.children) {
					if (li.tagName !== 'LI') continue;
					const valeur = String(n++);
					if (li.getAttribute('data-n') !== valeur) li.setAttribute('data-n', valeur);
				}
			}
		};
		poser();
		const veille = new MutationObserver(poser);
		veille.observe(node, { childList: true, subtree: true });
		return { destroy: () => veille.disconnect() };
	}

	let {
		texte,
		streaming = false,
		onthread
	}: {
		texte: string;
		/** Le texte arrive encore. */
		streaming?: boolean;
		/** Ouvrir un thread cité dans la réponse (`<Thread id={12}>`). */
		onthread?: (id: number) => void;
	} = $props();

	// Les objets de l'OS qu'un agent peut citer dans sa réponse : une liste
	// fermée (un hub, une app, un thread), rendus en pastilles cliquables.
	//   <Hub id="voyage">Voyage à Lisbonne</Hub>   <App id="org.hubio.notes" />
	//   <Thread id={12}>Rangement</Thread>
	// Tout autre nom de balise reste du texte : un agent ne pose pas
	// d'interface de son cru.
	const NOMS = ['Hub', 'App', 'Thread'];
	const OBJET = /^<(Hub|App|Thread)\s+id=(?:"([^"<>]{1,120})"|\{([0-9]{1,12})\})\s*(?:\/>|>([^<]{0,120})<\/\1>)/;
	const objets: Extension = {
		name: 'hubio-objet',
		level: 'inline',
		start: (src) => {
			const i = src.search(/<(Hub|App|Thread)\s/);
			return i < 0 ? undefined : i;
		},
		tokenizer(src) {
			const m = OBJET.exec(src);
			if (!m) return undefined;
			return { type: 'hubio-objet', raw: m[0], tag: m[1], id: m[2] ?? m[3], label: (m[4] ?? '').trim() };
		}
	};
</script>

{#snippet objet(tag: string, id: string, label: string)}
	{#if tag === 'Hub'}
		<a class="objet" href={resolve('/hub') + '?id=' + encodeURIComponent(id)} title="Ouvrir le hub">
			<LayersIcon class="size-3.5" color={ink.accent} />
			<span>{label || id}</span>
		</a>
	{:else if tag === 'App'}
		<a class="objet" href={resolve('/app') + '?id=' + encodeURIComponent(id)} title="Ouvrir l'app">
			<AppWindowIcon class="size-3.5" color={ink.accent} />
			<span>{label || id}</span>
		</a>
	{:else if tag === 'Thread' && onthread && /^[0-9]+$/.test(id)}
		<button class="objet" onclick={() => onthread(Number(id))} title="Ouvrir le thread">
			<BotIcon class="size-3.5" color={ink.accent} />
			<span>{label || `thread ${id}`}</span>
		</button>
	{:else}{label}{/if}
{/snippet}

<div class="reponse-md" use:numeroter>
	<Streamdown content={texte} baseTheme="shadcn" static={!streaming} extensions={[objets]}>
		<!-- Dans une phrase : notre extension. -->
		{#snippet children({ token })}
			{#if token.type === 'hubio-objet'}
				{@render objet(String(token.tag), String(token.id), String(token.label ?? ''))}
			{/if}
		{/snippet}
		<!-- Seule sur sa ligne : une balise est un bloc pour svelte-streamdown.
		     Un nom hors de la liste ne rend que son texte. -->
		{#snippet mdx({ token, props, children })}
			{@const id = typeof props?.id === 'string' || typeof props?.id === 'number' ? String(props.id) : ''}
			{#if NOMS.includes(token.tagName) && id}
				<p>{@render objet(token.tagName, id, typeof props?.label === 'string' ? props.label : '')}</p>
			{:else if children}
				{@render children()}
			{/if}
		{/snippet}
	</Streamdown>
</div>

<style>
	.reponse-md {
		min-width: 0;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	/* Servo 0.8 numérote « 0. » chaque élément d'une liste ordonnée, et ses
	   compteurs CSS restent à zéro : le numéro vient de `numeroter`. */
	.reponse-md :global(ol),
	.reponse-md :global(ol > li) {
		list-style-type: none !important;
	}
	.reponse-md :global(ol > li[data-n])::before {
		content: attr(data-n) '. ';
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
	/* Un objet de l'OS cité dans la réponse (hub, app, thread) : une
	   pastille cliquable, dans le fil du texte. */
	.reponse-md :global(.objet) {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		margin: 0 0.0625rem;
		padding: 0 0.4375rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		font: inherit;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.6;
		color: var(--hb-text);
		text-decoration: none;
		vertical-align: baseline;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.reponse-md :global(.objet:hover) {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.reponse-md :global(.objet p) {
		display: inline;
		margin: 0;
	}
</style>
