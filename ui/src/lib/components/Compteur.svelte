<script lang="ts">
	// Un nombre qui change : le nouveau chiffre monte à sa place (classe
	// `.hb-tick` du thème). Rien au premier affichage.
	let { valeur }: { valeur: number | string } = $props();

	let premier = true;
	let change = $state(false);
	$effect(() => {
		void valeur;
		if (premier) premier = false;
		else change = true;
	});
</script>

{#key valeur}
	<span class={['tabular-nums', change && 'hb-tick']}>{valeur}</span>
{/key}
