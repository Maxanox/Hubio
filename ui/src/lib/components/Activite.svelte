<script lang="ts">
	// La ligne d'activité d'un agent au travail : trois points qui passent, ce
	// qu'il fait (voir #lib/activite.js) et depuis combien de temps. La durée
	// repart de zéro quand l'activité change.
	import { onMount } from 'svelte';
	import { duree } from '#lib/activite.js';

	let { label }: { label: string } = $props();

	let debut = $state(Date.now());
	let maintenant = $state(Date.now());
	let vu = '';

	$effect(() => {
		if (label !== vu) {
			vu = label;
			debut = Date.now();
			maintenant = debut;
		}
	});

	onMount(() => {
		const horloge = setInterval(() => (maintenant = Date.now()), 1000);
		return () => clearInterval(horloge);
	});
</script>

<p class="activite">
	<span class="hb-dots" aria-hidden="true"><i></i><i></i><i></i></span>
	<span class="quoi">{label}</span>
	<span class="depuis">{duree(maintenant - debut)}</span>
</p>

<style>
	.activite {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.quoi {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.depuis {
		flex: none;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
</style>
