<script lang="ts" module>
	import type { Component } from 'svelte';

	/** Une pastille du contexte de la conversation : ce que Hubio a sous les
	 *  yeux quand on lui écrit ici (le hub, la ressource ouverte, ses threads…). */
	export interface Chip {
		/** Unique dans la liste. */
		key: string;
		label: string;
		/** Une icône Lucide. */
		icon: Component<Record<string, unknown>>;
		/** Couleur de l'icône (#lib/palette.svelte.js) ; ink.muted par défaut. */
		tint?: string;
		/** « attend ton accord » : la pastille prend l'ambre. */
		attention?: boolean;
		title?: string;
		/** Ce que fait un clic (sinon la pastille n'est qu'une étiquette). */
		onclick?: () => void;
		/** That click takes the chip away: it wears a small cross. */
		removes?: boolean;
	}
</script>

<script lang="ts">
	// Les pastilles flottantes en bas du fil de la conversation, juste
	// au-dessus du champ (comme dans l'app Claude), et le bouton pour
	// redescendre quand on a remonté le fil.
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.svelte.js';
	import { n } from '../hub/Block.svelte';

	let {
		chips,
		far,
		ondown
	}: {
		chips: Chip[];
		/** On a remonté le fil au-delà du seuil : le bouton pour redescendre apparaît. */
		far: boolean;
		ondown: () => void;
	} = $props();
</script>

{#if chips.length > 0 || far}
	<div class="chips">
		{#each chips as p (p.key)}
			{@const Icon = p.icon}
			{#if p.onclick}
				<button type="button" class={['chip', p.attention && 'attention']} title={p.title} onclick={p.onclick}>
					<Icon class="size-3.5" color={p.attention ? ink.warn : (p.tint ?? ink.muted)} data-n={n()} />
					<span>{p.label}</span>
					{#if p.removes}<XIcon class="size-3.5" color={ink.muted} data-n={n()} />{/if}
				</button>
			{:else}
				<span class={['chip', p.attention && 'attention']} title={p.title}>
					<Icon class="size-3.5" color={p.attention ? ink.warn : (p.tint ?? ink.muted)} data-n={n()} />
					<span>{p.label}</span>
				</span>
			{/if}
		{/each}
		{#if far}
			<button type="button" class="chip bottom hb-rise-in" aria-label="Scroll to the latest message" title="Scroll to the latest message" onclick={ondown}>
				<ArrowDownIcon class="size-4" color={ink.text} data-n={n()} />
			</button>
		{/if}
	</div>
{/if}

<style>
	/* Posées par-dessus le bas du fil (le conteneur est en position: relative) :
	   le texte défile dessous, les pastilles restent juste au-dessus du champ. */
	.chips {
		position: absolute;
		left: 0.75rem;
		right: 0.75rem;
		bottom: 0.625rem;
		z-index: 1;
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		align-items: center;
		gap: 0.375rem;
		/* Les clics passent entre les pastilles, vers le fil. */
		pointer-events: none;
	}
	.chip {
		pointer-events: auto;
		display: inline-flex;
		align-items: center;
		gap: 0.4375rem;
		flex: none;
		max-width: 16rem;
		height: 2rem;
		padding: 0 0.75rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-menu);
		box-shadow: 0 0.375rem 1.25rem var(--hb-shadow);
		color: var(--hb-text-2);
		font-family: inherit;
		font-size: var(--hb-text-sm);
		white-space: nowrap;
	}
	.chip > :global(svg) {
		flex: none;
	}
	.chip > span {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	button.chip {
		cursor: pointer;
	}
	button.chip:hover {
		color: var(--hb-text);
		border-color: var(--hb-text-3);
	}
	.chip.attention {
		color: var(--hb-warn);
	}
	/* Le bouton pour redescendre : un rond, à la suite des pastilles. */
	.chip.bottom {
		justify-content: center;
		width: 2rem;
		padding: 0;
		color: var(--hb-text);
	}
</style>
