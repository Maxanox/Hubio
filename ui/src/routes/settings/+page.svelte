<script lang="ts">
	// #/settings?section=…&cell=… : les réglages sont un modal (Super+S). Un
	// lien est d'ordinaire attrapé par le layout avant de naviguer ; une
	// navigation directe (goto, une adresse tapée) ouvre le modal et revient
	// à la page d'où l'on venait (Home s'il n'y en a pas).
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { parametres } from '#lib/navigation.js';
	import { session } from '#lib/session.svelte.js';

	onMount(() => {
		const p = parametres();
		session.ouvrirReglages(p.get('section') ?? '', p.get('cell') ?? '');
		if (history.length > 1) history.back();
		else goto(resolve('/'), { replaceState: true });
	});
</script>
