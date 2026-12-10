<script lang="ts">
	import type { LayoutProps } from './$types';
	import { onMount } from 'svelte';
	import { couleurIcones } from '#lib/servo-compat.js';
	import { shell } from '#lib';
	import '../app.css';

	let { children }: LayoutProps = $props();

	// Sous Servo, les icônes prennent par défaut la couleur du texte du thème.
	couleurIcones('foreground');

	// Une page de l'accueil qui s'ouvre doit se voir : le shell ramène
	// l'accueil devant les apps (dans une app seule, l'appel est refusé).
	onMount(() => {
		shell.home().catch(() => {});
	});
</script>

{@render children()}
