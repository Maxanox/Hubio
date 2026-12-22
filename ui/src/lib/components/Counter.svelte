<script lang="ts">
	// Un nombre qui change : le nouveau chiffre monte à sa place (classe
	// `.hb-tick` du thème). Rien au premier affichage.
	let { value }: { value: number | string } = $props();

	let first = true;
	let change = $state(false);
	$effect(() => {
		void value;
		if (first) first = false;
		else change = true;
	});
</script>

{#key value}
	<span class={['tabular-nums', change && 'hb-tick']}>{value}</span>
{/key}
