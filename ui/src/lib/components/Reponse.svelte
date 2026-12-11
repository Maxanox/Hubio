<script lang="ts">
	// Le texte d'une réponse d'agent, rendu en Markdown (svelte-streamdown :
	// il supporte un texte encore incomplet, qui arrive par morceaux).
	import { Streamdown } from 'svelte-streamdown';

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

	let { texte, streaming = false }: { texte: string; /** Le texte arrive encore. */ streaming?: boolean } = $props();
</script>

<div class="reponse-md" use:numeroter>
	<Streamdown content={texte} baseTheme="shadcn" static={!streaming} />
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
</style>
