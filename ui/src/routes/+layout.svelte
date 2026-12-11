<script lang="ts">
	import type { LayoutProps } from './$types';
	import { onMount } from 'svelte';
	import { afterNavigate, preloadCode } from '$app/navigation';
	import { page } from '$app/state';
	import { couleurIcones } from '#lib/servo-compat.js';
	import { shell } from '#lib';
	import { memo, prechauffer } from '#lib/memo.js';
	import { chargerMouvement } from '#lib/mouvement.js';
	import { parametres } from '#lib/navigation.js';
	import { session } from '#lib/session.svelte.js';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import HubioConversation from '#lib/components/home/HubioConversation.svelte';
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
		// Un seul sondage du cœur pour la barre système et la conversation avec
		// Hubio, continues d'une page à l'autre.
		return session.suivre();
	});

	// Une page change de paramètres (#/hub?id=a → #/hub?id=b) : on la recrée,
	// comme le faisait le rechargement complet (les pages lisent leurs
	// paramètres une fois, au montage).
	const cle = $derived(page.url.hash || '#/');

	// La barre système appartient au layout : passer des hubs aux apps (ou à
	// une app ouverte seule) ne change que la page dessous, la barre et ses
	// icônes restent en place. Les autres pages ont leur propre barre (PageBar).
	const route = $derived(page.route.id);
	const section = $derived(route === '/' ? 'hubs' : route === '/apps' ? 'apps' : undefined);
	const app = $derived.by(() => {
		if (route !== '/app') return undefined;
		const id = parametres().get('id') ?? '';
		return { id, name: memo.apps.find((a) => a.id === id)?.name ?? id };
	});
	const avecBarre = $derived(route === '/' || route === '/apps' || route === '/app');
</script>

{#if avecBarre}
	<div class="cadre">
		<div class="barre">
			<TopBar
				now={session.now}
				system={session.system}
				running={session.enCours.length}
				pending={session.pending.length}
				{section}
				{app}
			/>
		</div>
		{#key cle}
			{@render children()}
		{/key}
		<!-- La conversation avec Hubio hors de l'accueil (qui a la sienne dans la
		     page, sur le même état) : montée ici, elle survit au passage de la
		     galerie à une app. -->
		{#if route !== '/'}
			<HubioConversation side={route === '/app'} />
		{/if}
	</div>
{:else}
	{#key cle}
		{@render children()}
	{/key}
{/if}

<style>
	/* La barre est posée par-dessus le haut de la page (qui lui laisse sa
	   hauteur, --hb-topbar) : le fond de la page continue dessous. */
	.cadre {
		position: relative;
		height: 100vh;
		--hb-topbar: 2.5rem;
		/* La largeur de la conversation rangée à droite d'une app. */
		--hb-chat-side: clamp(22rem, 30vw, 28rem);
	}
	.barre {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: 1;
	}
</style>
