<script lang="ts">
	// Un menu qui grandit depuis ce qu'on a cliqué dans la barre (continuité
	// de forme, règle 4) : il part du rectangle du segment ou du logo, puis
	// prend sa taille sous la barre avec un léger dépassement (360 ms). Il se
	// referme en 160 ms, sans dépassement. Le contenu entre en retard,
	// échelonné (les éléments portent leur animation-delay).
	//
	// Le parent le monte quand le menu s'ouvre et le démonte après `ferme`
	// (180 ms), le temps de rétrécir.
	import { onMount, type Snippet } from 'svelte';

	let {
		depuis,
		ferme,
		rayon = 8,
		children
	}: {
		/** Le rectangle d'où il part (le segment, le logo). */
		depuis: { x: number; y: number; width: number; height: number };
		/** Il se referme (rétrécit vers son point de départ). */
		ferme: boolean;
		/** Le rayon de départ (celui de ce qu'on a cliqué). */
		rayon?: number;
		children: Snippet;
	} = $props();

	let corps: HTMLElement | undefined = $state();
	let ouvert = $state(false);
	let largeur = $state(0);
	let hauteur = $state(0);

	onMount(() => {
		// Deux images : la première pose la forme de départ, la seconde lance
		// la transition vers la taille du contenu.
		let a = requestAnimationFrame(() => {
			a = requestAnimationFrame(() => (ouvert = true));
		});
		return () => cancelAnimationFrame(a);
	});
	$effect(() => {
		if (!corps) return;
		const el = corps;
		const lire = () => {
			largeur = el.offsetWidth;
			hauteur = el.offsetHeight;
		};
		lire();
		// Le filtre change la hauteur : la forme suit.
		const suivi = new ResizeObserver(lire);
		suivi.observe(el);
		return () => suivi.disconnect();
	});

	const grand = $derived(ouvert && !ferme);
</script>

<div
	class={['menu', grand && 'grand', ferme && 'ferme']}
	role="menu"
	tabindex="-1"
	style:left="{depuis.x}px"
	style:top={grand ? '2.75rem' : `${depuis.y}px`}
	style:width="{grand ? largeur : depuis.width}px"
	style:height="{grand ? hauteur : ferme ? 0 : depuis.height}px"
	style:border-radius="{grand ? 14 : rayon}px"
>
	<div class="corps" bind:this={corps}>
		{@render children()}
	</div>
</div>

<style>
	.menu {
		--grow: cubic-bezier(0.3, 1.18, 0.5, 1);
		position: fixed;
		z-index: 40;
		overflow: hidden;
		background: var(--hb-menu);
		border: 1px solid var(--hb-line-strong);
		box-shadow: 0 24px 60px rgb(0 0 0 / 0.6);
		transition:
			width var(--hb-motion-2) var(--grow),
			height var(--hb-motion-2) var(--grow),
			top var(--hb-motion-2) var(--hb-ease-out),
			border-radius var(--hb-motion-2) var(--hb-ease-out),
			opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.menu.ferme {
		opacity: 0;
		transition:
			width var(--hb-motion-out) var(--hb-ease-out),
			height var(--hb-motion-out) var(--hb-ease-out),
			top var(--hb-motion-out) var(--hb-ease-out),
			opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.corps {
		position: absolute;
		top: 0;
		left: 0;
		padding: 0.375rem;
	}
</style>
