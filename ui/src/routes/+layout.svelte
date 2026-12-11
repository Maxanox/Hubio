<script lang="ts">
	import type { LayoutProps } from './$types';
	import { onMount } from 'svelte';
	import { afterNavigate, preloadCode } from '$app/navigation';
	import { page } from '$app/state';
	import { couleurIcones } from '#lib/servo-compat.js';
	import { shell } from '#lib';
	import { prechauffer } from '#lib/memo.js';
	import { chargerMouvement } from '#lib/mouvement.js';
	import '../app.css';

	let { children }: LayoutProps = $props();

	// Sous Servo, les icônes prennent par défaut la couleur du texte du thème.
	couleurIcones('foreground');

	// Une page de l'accueil qui s'ouvre doit se voir : le shell ramène
	// l'accueil devant les apps (dans une app seule, l'appel est refusé).
	// Le layout survit aux changements de page (routeur par fragment) : on le
	// fait après chaque navigation, pas seulement au chargement.
	afterNavigate(() => {
		shell.home().catch(() => {});
	});

	onMount(() => {
		// Les pages d'entrée prêtes d'avance (code et dernières données) :
		// passer des hubs aux apps n'attend ni le réseau interne ni le cœur.
		for (const id of ['/', '/apps', '/hub', '/app'] as const) preloadCode(id).catch(() => {});
		prechauffer();
		chargerMouvement();
	});

	// Une page change de paramètres (#/hub?id=a → #/hub?id=b) : on la recrée,
	// comme le faisait le rechargement complet (les pages lisent leurs
	// paramètres une fois, au montage).
	const cle = $derived(page.url.hash || '#/');
</script>

{#key cle}
	{@render children()}
{/key}
