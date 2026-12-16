<script lang="ts" module>
	import type LayersIcon from '@lucide/svelte/icons/layers';
	/** Une ligne d'un menu de la barre. */
	export interface Ligne {
		id: string;
		libelle: string;
		icone: typeof LayersIcon;
		/** La teinte d'un hub : l'icône dans un carré teinté. */
		couleur?: string;
		/** À droite, discret (« 3 tabs », « 12 min », « Ctrl 2 »). */
		droite?: string;
		/** À droite, en vert (ce qui tourne : « 18:42 left »). */
		vivant?: string;
		/** La touche, à droite. */
		touche?: string;
		/** C'est là qu'on est. */
		actuel?: boolean;
		/** Un accord attend (point ambre). */
		attente?: boolean;
		/** Un titre de groupe avant cette ligne. */
		groupe?: string;
	}
	let numero = 0;
</script>

<script lang="ts">
	// Les lignes d'un menu de la barre (fil d'Ariane, Go anywhere). Elles
	// entrent tard et échelonnées (110 ms puis 28 ms chacune, règle 1) ; la
	// ligne surlignée suit les flèches du clavier comme le pointeur.
	import { ink } from '#lib/palette.js';

	let {
		lignes,
		surligne,
		retard = 110,
		onchoose,
		onhover
	}: {
		lignes: Ligne[];
		surligne: number;
		/** Le retard de la première ligne (ms). */
		retard?: number;
		onchoose: (l: Ligne) => void;
		onhover: (i: number) => void;
	} = $props();

	const ident = ++numero;
	const voile = (c: string) => c.replace('rgb(', 'rgba(').replace(')', ', 0.16)');
</script>

{#each lignes as l, i (l.id)}
	{@const Icone = l.icone}
	{#if l.groupe}<div class="groupe">{l.groupe}</div>{/if}
	<button
		class={['ligne', l.actuel && 'actuel', i === surligne && 'surligne']}
		role="menuitem"
		style:animation-delay="{retard + 28 * Math.min(i, 12)}ms"
		onclick={() => onchoose(l)}
		onmousemove={() => i !== surligne && onhover(i)}
	>
		<span class="ic" style:background={l.couleur ? voile(l.couleur) : undefined}>
			<Icone class="size-3.5" color={l.couleur ?? (l.actuel ? ink.text : ink.muted)} data-n="lm-{ident}-{i}" />
		</span>
		<span class="nom">{l.libelle}</span>
		{#if l.attente}<span class="point" title="Needs your approval"></span>{/if}
		<span class="droite">
			{#if l.vivant}<span class="vivant">{l.vivant}</span>{/if}
			{#if l.droite}<span>{l.droite}</span>{/if}
			{#if l.touche}<span class="hb-kbd">{l.touche}</span>{/if}
		</span>
	</button>
{/each}

<style>
	.groupe {
		padding: 0.5rem 0.625rem 0.2rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.ligne {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		min-height: 2.375rem;
		padding: 0.375rem 0.625rem;
		border: 0;
		border-radius: 0.5625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
		animation: ligne-entre var(--hb-motion-1) var(--hb-ease-out) both;
	}
	@keyframes ligne-entre {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.ligne.actuel {
		color: var(--hb-text);
		font-weight: 500;
	}
	.ligne.surligne {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.ic {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.4375rem;
		background: var(--hb-surface-hover);
	}
	.nom {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.point {
		flex: none;
		width: 0.4rem;
		height: 0.4rem;
		border-radius: 50%;
		background: var(--hb-warn);
	}
	.droite {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		margin-left: auto;
		padding-left: 0.75rem;
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-text-3);
		white-space: nowrap;
	}
	.vivant {
		color: var(--hb-ok);
	}
	:global(html.hb-reduce-motion) .ligne {
		animation-duration: 1ms;
		animation-delay: 0ms !important;
	}
</style>
