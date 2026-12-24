<script lang="ts">
	// Le texte d'une réponse d'agent, rendu en Markdown (svelte-streamdown :
	// il supporte un texte encore incomplet, qui arrive par morceaux).
	import { Streamdown, type Extension } from 'svelte-streamdown';
	// Les formules ($…$, $$…$$, \(…\), \[…\]) rendues par KaTeX, en
	// HTML et CSS seulement (pas de MathML).
	import KatexMath from 'svelte-streamdown/math';
	import { linkedFiles, picturesIn } from '#lib/file-links.js';
	import { fileUrl } from '#lib/files.js';
	import { OBJECT_START, NAMES, leadingObject } from '#lib/objects.js';
	import { splitViews, parseView, plainText } from '#lib/view.js';
	import ObjectChip from './ObjectChip.svelte';
	import AgentView from './AgentView.svelte';

	/** Pose son numéro sur chaque élément d'une liste ordonnée. */
	function numberSvgs(node: HTMLElement) {
		const put = () => {
			for (const ol of node.querySelectorAll('ol')) {
				let n = Number(ol.getAttribute('start') ?? 1);
				for (const li of ol.children) {
					if (li.tagName !== 'LI') continue;
					const value = String(n++);
					if (li.getAttribute('data-n') !== value) li.setAttribute('data-n', value);
				}
			}
		};
		put();
		const mutationObserver = new MutationObserver(put);
		mutationObserver.observe(node, { childList: true, subtree: true });
		return { destroy: () => mutationObserver.disconnect() };
	}

	/**
	 * Prépare les SVG de KaTeX (trait des racines, flèches, grandes
	 * accolades) pour Servo, qui les dessine à part, sans la feuille de style
	 * de la page. Même code que fixMath dans
	 * components/org.hubio.docs/markdown.js.
	 * - Couleur du texte en attribut : leur `fill: currentColor` n'y arrive
	 *   pas (le trait sortirait noir).
	 * - Tailles en `em` en pixels, et largeur ramenée à celle de leur boîte :
	 *   KaTeX les fait larges de 400em, rognées par leur boîte ; Servo réduit
	 *   une image aussi large et le symbole de la racine disparaît.
	 */
	function prepareFormulas(node: HTMLElement) {
		const put = () => {
			for (const svg of node.querySelectorAll('.katex svg')) {
				const box = svg.parentElement;
				if (!box) continue;
				const style = getComputedStyle(box);
				if (svg.getAttribute('fill') !== style.color) svg.setAttribute('fill', style.color);
				const em = parseFloat(style.fontSize);
				const height = /^([\d.]+)em$/.exec(svg.getAttribute('height') ?? '');
				if (height) svg.setAttribute('height', `${Number(height[1]) * em}px`);
				if (/em$/.test(svg.getAttribute('width') ?? '') && box.offsetWidth > 0) {
					svg.setAttribute('width', `${Math.ceil(box.offsetWidth)}px`);
				}
			}
		};
		put();
		const mutationObserver = new MutationObserver(put);
		mutationObserver.observe(node, { childList: true, subtree: true });
		return { destroy: () => mutationObserver.disconnect() };
	}

	let {
		text,
		streaming = false,
		preview = false,
		onthread
	}: {
		text: string;
		/** Le texte arrive encore. */
		streaming?: boolean;
		/** Only a look at a doc: no buttons on its tables and code. */
		preview?: boolean;
		/** Ouvrir un thread cité dans la réponse (`<Thread id={12}>`). */
		onthread?: (id: number) => void;
	} = $props();

	// En tête de ligne (ou de puce), une balise serait un bloc pour
	// svelte-streamdown : le texte qui la suit partirait à la ligne. Une
	// espace sans chasse devant elle la garde dans la phrase.
	const FRONT = new RegExp(
		`^([ \\t]*(?:(?:[-*+]|\\d+[.)])[ \\t]+)?)(?=<(?:${NAMES.join('|')})\\b)`,
		'gm'
	);
	const readable = (md: string) => linkedFiles(picturesIn(md, (path) => fileUrl({ path, modified_ms: 0 }))).replace(FRONT, '$1\u200B');

	// Les objets de l'OS qu'un agent peut citer dans sa réponse : la liste
	// fermée de #lib/objects.ts, rendue en pastilles. Tout autre nom de
	// balise reste du texte : un agent ne pose pas d'interface de son cru.
	const objects: Extension = {
		name: 'hubio-object',
		level: 'inline',
		start: (src) => {
			const i = src.search(OBJECT_START);
			return i < 0 ? undefined : i;
		},
		tokenizer(src) {
			const o = leadingObject(src);
			return o ? { type: 'hubio-object', ...o } : undefined;
		}
	};

	// Les petites mises en page (`<View>` de #lib/view.ts) sont sorties du
	// texte avant le Markdown : elles ne passent jamais par son analyseur.
	const pieces = $derived(splitViews(text));
</script>

<div class="reply-md" use:numberSvgs use:prepareFormulas>
	{#each pieces as m, i (i)}
		{#if m.type === 'view'}
			{@const view = m.complete ? parseView(m.source) : undefined}
			{#if view}
				<AgentView viewNode={view} {onthread} />
			{:else if !m.complete && streaming}
				<p class="view-pending"><span class="hb-dots"><i></i><i></i><i></i></span> Laying out…</p>
			{:else}
				<!-- Mal formée ou trop grosse : seulement son texte. -->
				<p>{plainText(m.source)}</p>
			{/if}
		{:else}
			<Streamdown controls={!preview} blockedLink="label" allowedImagePrefixes={['hubio://file/']} content={readable(m.text)} baseTheme="shadcn" static={!streaming} extensions={[objects]} components={{ math: KatexMath }} katexConfig={{ throwOnError: false }}>
				<!-- Dans une phrase : notre extension. -->
				{#snippet children({ token })}
					{#if token.type === 'hubio-object'}
						<ObjectChip object={{ tag: token.tag, id: String(token.id), label: String(token.label ?? '') }} {onthread} pictures />
					{/if}
				{/snippet}
				<!-- Seule sur sa ligne : une balise est un bloc pour svelte-streamdown.
				     Un nom hors de la liste ne rend que son texte. -->
				{#snippet mdx({ token, props, children })}
					{@const id = typeof props?.id === 'string' || typeof props?.id === 'number' ? String(props.id) : ''}
					{@const tag = NAMES.find((n) => n === token.tagName)}
					{@const name = [props?.label, props?.name, props?.title].find((v) => typeof v === 'string')}
					{#if tag && id}
						<!-- Pas de paragraphe : dans une puce de liste, la pastille reste sur la ligne de la puce. -->
						<ObjectChip object={{ tag, id, label: typeof name === 'string' ? name : '' }} {onthread} pictures />
					{:else if children}
						{@render children()}
					{:else if typeof name === 'string'}
						<!-- Sans identifiant ni contenu : au moins le nom. -->
						{name}
					{/if}
				{/snippet}
			</Streamdown>
		{/if}
	{/each}
</div>

<style>
	.reply-md {
		min-width: 0;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	/* Tailwind's reset takes the margins away: paragraphs breathe again. */
	.reply-md :global(p),
	.reply-md :global(ul),
	.reply-md :global(ol) {
		margin-bottom: 0.75em;
	}
	.reply-md :global(li ul),
	.reply-md :global(li ol),
	.reply-md :global(li p),
	.reply-md :global(blockquote p:last-child) {
		margin-bottom: 0;
	}
	.reply-md {
		margin-bottom: -0.75em;
	}
	/* Links in the DA's link colour (--hb-accent), as in an open doc
	   (Docs: .markdown .lien): the shadcn theme drew them near-white. */
	.reply-md :global(a[href]:not(.hb-object)) {
		color: var(--hb-accent) !important;
		text-decoration-color: var(--hb-accent-line) !important;
	}
	/* Servo 0.8 numérote « 0. » chaque élément d'une liste ordonnée, et ses
	   compteurs CSS restent à zéro : le numéro vient de `numberSvgs`. */
	.reply-md :global(ol),
	.reply-md :global(ol > li) {
		list-style-type: none !important;
	}
	/* Bullets outside the text: a long item stays in line under itself. */
	.reply-md :global(ul) {
		margin-left: 0 !important;
		padding-left: 1.125rem;
		list-style-position: outside !important;
	}
	.reply-md :global(ol > li[data-n])::before {
		content: attr(data-n) '. ';
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
	/* Servo doesn't draw a checkbox that isn't checked: drawn here, as in an
	   open doc (Docs: .markdown .checkbox). */
	.reply-md :global(li > input[type='checkbox']) {
		appearance: none;
		display: inline-block;
		width: 0.9em;
		height: 0.9em;
		margin: 0 0.5em 0 0;
		border: 1.5px solid var(--hb-text-3);
		border-radius: 0.25em;
		vertical-align: -0.1em;
		background: none;
	}
	.reply-md :global(li > input[type='checkbox']:checked) {
		border-color: transparent;
		background: var(--hb-text-3);
	}
	.view-pending {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	/* Liste « lâche » (lignes vides entre les éléments) : chaque élément
	   commence par un paragraphe, et la puce (à l'intérieur) restait seule sur
	   sa ligne au-dessus du texte. */
	.reply-md :global(li > p:first-child) {
		display: inline;
	}
	.reply-md :global(.hb-object p) {
		display: inline;
		margin: 0;
	}
</style>
