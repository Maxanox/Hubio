<script lang="ts">
	// Le texte d'une réponse d'agent, rendu en Markdown (svelte-streamdown :
	// il supporte un texte encore incomplet, qui arrive par morceaux).
	import { Streamdown, type Extension } from 'svelte-streamdown';
	// Les formules ($…$, $$…$$, \(…\), \[…\]) rendues par KaTeX, en
	// HTML et CSS seulement (pas de MathML).
	import KatexMath from 'svelte-streamdown/math';
	import { DEBUT_OBJET, NOMS, objetAuDebut } from '#lib/objets.js';
	import { decouperVues, lireVue, texteSeul } from '#lib/view.js';
	import Objet from './Objet.svelte';
	import AgentView from './AgentView.svelte';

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
	function preparerFormules(node: HTMLElement) {
		const poser = () => {
			for (const svg of node.querySelectorAll('.katex svg')) {
				const boite = svg.parentElement;
				if (!boite) continue;
				const style = getComputedStyle(boite);
				if (svg.getAttribute('fill') !== style.color) svg.setAttribute('fill', style.color);
				const em = parseFloat(style.fontSize);
				const hauteur = /^([\d.]+)em$/.exec(svg.getAttribute('height') ?? '');
				if (hauteur) svg.setAttribute('height', `${Number(hauteur[1]) * em}px`);
				if (/em$/.test(svg.getAttribute('width') ?? '') && boite.offsetWidth > 0) {
					svg.setAttribute('width', `${Math.ceil(boite.offsetWidth)}px`);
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

	// En tête de ligne (ou de puce), une balise serait un bloc pour
	// svelte-streamdown : le texte qui la suit partirait à la ligne. Une
	// espace sans chasse devant elle la garde dans la phrase.
	const EN_TETE = new RegExp(
		`^([ \\t]*(?:(?:[-*+]|\\d+[.)])[ \\t]+)?)(?=<(?:${NOMS.join('|')})\\b)`,
		'gm'
	);
	const lisible = (md: string) => md.replace(EN_TETE, '$1\u200B');

	// Les objets de l'OS qu'un agent peut citer dans sa réponse : la liste
	// fermée de #lib/objets.ts, rendue en pastilles. Tout autre nom de
	// balise reste du texte : un agent ne pose pas d'interface de son cru.
	const objets: Extension = {
		name: 'hubio-objet',
		level: 'inline',
		start: (src) => {
			const i = src.search(DEBUT_OBJET);
			return i < 0 ? undefined : i;
		},
		tokenizer(src) {
			const o = objetAuDebut(src);
			return o ? { type: 'hubio-objet', ...o } : undefined;
		}
	};

	// Les petites mises en page (`<View>` de #lib/view.ts) sont sorties du
	// texte avant le Markdown : elles ne passent jamais par son analyseur.
	const morceaux = $derived(decouperVues(texte));
</script>

<div class="reponse-md" use:numeroter use:preparerFormules>
	{#each morceaux as m, i (i)}
		{#if m.type === 'vue'}
			{@const vue = m.complet ? lireVue(m.source) : undefined}
			{#if vue}
				<AgentView noeud={vue} {onthread} />
			{:else if !m.complet && streaming}
				<p class="vue-attente"><span class="hb-dots"><i></i><i></i><i></i></span> Laying out…</p>
			{:else}
				<!-- Mal formée ou trop grosse : seulement son texte. -->
				<p>{texteSeul(m.source)}</p>
			{/if}
		{:else}
			<Streamdown content={lisible(m.texte)} baseTheme="shadcn" static={!streaming} extensions={[objets]} components={{ math: KatexMath }} katexConfig={{ throwOnError: false }}>
				<!-- Dans une phrase : notre extension. -->
				{#snippet children({ token })}
					{#if token.type === 'hubio-objet'}
						<Objet objet={{ tag: token.tag, id: String(token.id), label: String(token.label ?? '') }} {onthread} />
					{/if}
				{/snippet}
				<!-- Seule sur sa ligne : une balise est un bloc pour svelte-streamdown.
				     Un nom hors de la liste ne rend que son texte. -->
				{#snippet mdx({ token, props, children })}
					{@const id = typeof props?.id === 'string' || typeof props?.id === 'number' ? String(props.id) : ''}
					{@const tag = NOMS.find((n) => n === token.tagName)}
					{@const nom = [props?.label, props?.name, props?.title].find((v) => typeof v === 'string')}
					{#if tag && id}
						<!-- Pas de paragraphe : dans une puce de liste, la pastille reste sur la ligne de la puce. -->
						<Objet objet={{ tag, id, label: typeof nom === 'string' ? nom : '' }} {onthread} />
					{:else if children}
						{@render children()}
					{:else if typeof nom === 'string'}
						<!-- Sans identifiant ni contenu : au moins le nom. -->
						{nom}
					{/if}
				{/snippet}
			</Streamdown>
		{/if}
	{/each}
</div>

<style>
	.reponse-md {
		min-width: 0;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	/* Links in the DA's link colour (--hb-accent), as in an open doc
	   (Docs: .markdown .lien): the shadcn theme drew them near-white. */
	.reponse-md :global(a[href]:not(.hb-object)) {
		color: var(--hb-accent) !important;
		text-decoration-color: var(--hb-accent-line) !important;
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
	.vue-attente {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	/* Liste « lâche » (lignes vides entre les éléments) : chaque élément
	   commence par un paragraphe, et la puce (à l'intérieur) restait seule sur
	   sa ligne au-dessus du texte. */
	.reponse-md :global(li > p:first-child) {
		display: inline;
	}
	.reponse-md :global(.hb-object p) {
		display: inline;
		margin: 0;
	}
</style>
