<script lang="ts" module>
	/** Ce qu'un segment du fil montre : un libellé, une icône (composant Lucide)
	 *  et, pour un hub, sa teinte (carré teinté comme HubIcon). */
	export interface Etiquette {
		cle: string;
		libelle: string;
		icone?: typeof import('@lucide/svelte/icons/layers').default;
		couleur?: string;
	}
	let numero = 0;
</script>

<script lang="ts">
	// Un segment du fil d'Ariane. Quand son libellé change (on change de hub
	// ou d'onglet), il roule : l'ancien sort vers le haut en 160 ms, le
	// nouveau monte (règle 5 : ne bouge que ce qui change) ; la largeur suit,
	// avec un léger dépassement en grandissant, jamais en rétrécissant.
	import { untrack } from 'svelte';
	import { ink } from '#lib/palette.js';

	let {
		etiquette,
		dernier,
		ouvert,
		entre,
		onclick,
		onwheel
	}: {
		etiquette: Etiquette;
		dernier: boolean;
		ouvert: boolean;
		/** Le segment vient d'apparaître (il glisse en place). */
		entre: boolean;
		onclick: (e: MouseEvent) => void;
		onwheel: (sens: 1 | -1) => void;
	} = $props();

	interface Couche {
		id: number;
		e: Etiquette;
		sort: boolean;
	}
	// Plusieurs SVG identiques à l'écran : chacun son data-n (Servo).
	let n = 0;
	let couches: Couche[] = $state([{ id: n, e: untrack(() => etiquette), sort: false }]);
	const courante = $derived(couches[couches.length - 1]);
	const cleDe = (e: Etiquette) => `${e.cle}|${e.libelle}|${e.couleur ?? ''}`;

	$effect.pre(() => {
		const e = etiquette;
		const avant = couches[couches.length - 1];
		if (cleDe(e) === cleDe(avant.e)) return;
		const partante = { ...avant, sort: true };
		couches = [...couches.slice(0, -1), partante, { id: ++n, e, sort: false }];
		setTimeout(() => (couches = couches.filter((c) => c.id !== partante.id)), 180);
	});

	// La largeur : celle du libellé courant, mesuré par un double caché.
	let mesure = $state(0);
	let avant = 0;
	let retrecit = $state(false);
	$effect(() => {
		retrecit = mesure < avant;
		avant = mesure;
	});
	const ident = ++numero;
	/** La teinte du hub, en fond léger (`rgb(…)` → `rgba(…, 0.16)`). */
	const voile = (c: string) => c.replace('rgb(', 'rgba(').replace(')', ', 0.16)');

	let derniereMolette = 0;
	function molette(e: WheelEvent) {
		e.preventDefault();
		const t = performance.now();
		// Un pas toutes les 250 ms au plus, comme Dia entre ses Spaces.
		if (t - derniereMolette < 250 || e.deltaY === 0) return;
		derniereMolette = t;
		onwheel(e.deltaY > 0 ? 1 : -1);
	}
</script>

{#snippet libelle(e: Etiquette, k: number)}
	{#if e.icone}
		{@const Icone = e.icone}
		{#if e.couleur}
			<span class="teinte" style:background={voile(e.couleur)}>
				<Icone class="size-3" color={e.couleur} strokeWidth={2} data-n="seg-{ident}-{k}" />
			</span>
		{:else}
			<Icone class="size-3.5" color={dernier ? ink.text : ink.muted} data-n="seg-{ident}-{k}" />
		{/if}
	{/if}
	<span class="mot">{e.libelle}</span>
{/snippet}

<button
	class={['seg', dernier && 'dernier', ouvert && 'ouvert', entre && 'entre', retrecit && 'retrecit']}
	style:width={mesure ? `${mesure + 16}px` : undefined}
	aria-haspopup="menu"
	aria-expanded={ouvert}
	{onclick}
	onwheel={molette}
>
	<span class="double" aria-hidden="true" bind:offsetWidth={mesure}>{@render libelle(etiquette, -1)}</span>
	{#each couches as c (c.id)}
		<span class={['lab', c.sort ? 'sort' : c.id !== 0 && 'arrive']}>{@render libelle(c.e, c.id)}</span>
	{/each}
</button>

<style>
	.seg {
		--grow: cubic-bezier(0.3, 1.18, 0.5, 1);
		position: relative;
		display: inline-flex;
		align-items: center;
		flex: none;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		white-space: nowrap;
		overflow: hidden;
		cursor: pointer;
		transition:
			width var(--hb-motion-2) var(--grow),
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	.seg.retrecit {
		transition:
			width var(--hb-motion-2) var(--hb-ease-out),
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	.seg:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.seg.dernier {
		color: var(--hb-text);
		font-weight: 500;
	}
	.seg.ouvert {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	.seg.entre {
		animation: seg-entre var(--hb-motion-2) var(--hb-ease-out) both;
		animation-delay: 110ms;
	}
	@keyframes seg-entre {
		from {
			opacity: 0;
			transform: translateX(-8px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.double {
		position: absolute;
		visibility: hidden;
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		white-space: nowrap;
	}
	.lab {
		position: absolute;
		left: 0.5rem;
		top: 0;
		height: 1.75rem;
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
	}
	.lab.arrive {
		animation: roule-entre var(--hb-motion-1) var(--hb-ease-out) both;
		animation-delay: 60ms;
	}
	.lab.sort {
		animation: roule-sort var(--hb-motion-out) var(--hb-ease-out) both;
	}
	@keyframes roule-entre {
		from {
			transform: translateY(70%);
			opacity: 0;
		}
		to {
			transform: none;
			opacity: 1;
		}
	}
	@keyframes roule-sort {
		to {
			transform: translateY(-70%);
			opacity: 0;
		}
	}
	.teinte {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.375rem;
		flex: none;
	}
	.mot {
		line-height: 1.25rem;
	}
	:global(html.hb-reduce-motion) .lab.arrive,
	:global(html.hb-reduce-motion) .lab.sort,
	:global(html.hb-reduce-motion) .seg.entre {
		animation-duration: 1ms;
		animation-delay: 0ms;
	}
</style>
