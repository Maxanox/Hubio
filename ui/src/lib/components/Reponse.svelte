<script lang="ts">
	// Le texte d'une réponse d'agent, rendu en Markdown (svelte-streamdown :
	// il supporte un texte encore incomplet, qui arrive par morceaux).
	import { Streamdown, type Extension } from 'svelte-streamdown';
	import { DEBUT_OBJET, NOMS, objetAuDebut } from '#lib/objets.js';
	import Objet from './Objet.svelte';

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

	// En tête de ligne (ou de puce), une balise serait un bloc pour
	// svelte-streamdown : le texte qui la suit partirait à la ligne. Une
	// espace sans chasse devant elle la garde dans la phrase.
	const EN_TETE = new RegExp(
		`^([ \\t]*(?:(?:[-*+]|\\d+[.)])[ \\t]+)?)(?=<(?:${NOMS.join('|')})\\b)`,
		'gm'
	);
	const contenu = $derived(texte.replace(EN_TETE, '$1\u200B'));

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
</script>

<div class="reponse-md" use:numeroter>
	<Streamdown content={contenu} baseTheme="shadcn" static={!streaming} extensions={[objets]}>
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
			{#if tag && id}
				<!-- Pas de paragraphe : dans une puce de liste, la pastille reste sur la ligne de la puce. -->
				<Objet objet={{ tag, id, label: typeof props?.label === 'string' ? props.label : '' }} {onthread} />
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
	.reponse-md :global(.hb-object p) {
		display: inline;
		margin: 0;
	}
</style>
