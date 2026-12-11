<script lang="ts">
	// La ligne d'activité d'un agent au travail : trois points qui passent, ce
	// qu'il fait (voir #lib/activite.js) et depuis combien de temps. La durée
	// part de l'heure que le cœur donne à l'activité (`since`) : quitter la
	// conversation et y revenir ne remet pas le compte à zéro.
	import { onMount } from 'svelte';
	import { duree } from '#lib/activite.js';

	let {
		label,
		since
	}: {
		label: string;
		/** Quand cette activité a commencé (heure du cœur, ms). Absente : depuis l'affichage. */
		since?: number;
	} = $props();

	let maintenant = $state(Date.now());
	// Sans heure du cœur, on compte depuis le changement d'activité vu ici.
	let local = $state(Date.now());
	let vu = '';
	$effect(() => {
		if (label !== vu) {
			vu = label;
			local = Date.now();
		}
	});
	const debut = $derived(since ?? local);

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
