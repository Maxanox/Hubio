<script lang="ts">
	// L'ancienne page Activity (tâches, budgets, audit) n'existe plus
	// (décision 31) : les threads s'ouvrent dans Hubio (Super+K), et l'audit
	// est dans Settings. Un vieux lien mène à l'accueil, threads ouverts.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { session } from '#lib/session.svelte.js';

	onMount(() => {
		goto(resolve('/'), { replaceState: true });
		session.ouvrirThread();
	});
</script>
