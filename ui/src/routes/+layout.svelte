<script lang="ts">
	import type { LayoutProps } from './$types';
	import { onMount } from 'svelte';
	import { afterNavigate, preloadCode } from '$app/navigation';
	import { page } from '$app/state';
	import { champsAJour, couleurIcones } from '#lib/servo-compat.js';
	import { core, shell, type UseKind } from '#lib';
	import { memo, prechauffer } from '#lib/memo.js';
	import { chargerMouvement } from '#lib/mouvement.js';
	import { parametres } from '#lib/navigation.js';
	import { session } from '#lib/session.svelte.js';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import { PAGES_DE_BASE, pageDeBase } from '#lib/pages/base.js';
	import HubioModal from '#lib/components/modal/HubioModal.svelte';
	import SettingsModal from '#lib/components/modal/SettingsModal.svelte';
	import FloatingFrames from '#lib/components/home/FloatingFrames.svelte';
	import VisitSheet from '#lib/components/home/VisitSheet.svelte';
	import DragGhost from '#lib/components/DragGhost.svelte';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import '../app.css';

	let { children }: LayoutProps = $props();

	// Sous Servo, les icônes prennent par défaut la couleur du texte du thème.
	couleurIcones('foreground');
	// Sous Servo, Entrée ne doit pas partir avant les dernières lettres tapées.
	champsAJour();

	// Une page de l'accueil qui s'ouvre doit se voir : le shell ramène
	// l'accueil devant les apps (dans une app seule, l'appel est refusé).
	// Le layout survit aux changements de page (routeur par fragment) : on le
	// fait après chaque navigation, pas seulement au chargement.
	afterNavigate(() => {
		shell.home().catch(() => {});
		noterUsage();
	});

	/** Ce que l'on vient d'ouvrir, pour « reprendre » sur la page Home. */
	const OUTILS: Record<string, string> = {
		'/agents/manage': 'agents',
		'/components': 'components'
	};
	function noterUsage() {
		const r = page.route.id ?? '';
		const id = parametres().get('id');
		const usage: [UseKind, string] | null =
			r === '/app' && id ? ['app', id] : r === '/hub' && id ? ['hub', id] : OUTILS[r] ? ['tool', OUTILS[r]] : null;
		if (usage) core.noteUse(...usage).catch(() => {});
	}

	// Les réglages sont un modal (Super+S) : un lien #/settings?section=…
	// (la roue crantée, « Noted », une carte d'accord) l'ouvre par-dessus la
	// page au lieu d'en changer.
	function lienReglages(e: MouseEvent) {
		if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
		const a = (e.target as Element | null)?.closest?.('a[href]');
		const href = a?.getAttribute('href') ?? '';
		const i = href.indexOf('#/settings');
		if (i < 0) return;
		const reste = href.slice(i + '#/settings'.length);
		if (reste !== '' && !reste.startsWith('?')) return;
		e.preventDefault();
		const p = new URLSearchParams(reste.slice(1));
		session.ouvrirReglages(p.get('section') ?? '', p.get('cell') ?? '');
	}

	onMount(() => {
		// Les pages d'entrée prêtes d'avance (code et dernières données) :
		// passer des hubs aux apps n'attend ni le réseau interne ni le cœur.
		for (const id of ['/', '/apps', '/games', '/store', '/hub', '/app'] as const) preloadCode(id).catch(() => {});
		prechauffer();
		chargerMouvement();
		// Un seul sondage du cœur pour la barre système et la conversation avec
		// Hubio, continues d'une page à l'autre ; un de la session pour les
		// apps qui flottent.
		const sessionFinie = session.suivre();
		const fenetresFinies = fenetres.suivre();
		const pulseFini = pulse.suivre();
		window.addEventListener('click', lienReglages, true);
		return () => {
			sessionFinie();
			fenetresFinies();
			pulseFini();
			window.removeEventListener('click', lienReglages, true);
		};
	});

	// Une page change de paramètres (#/hub?id=a → #/hub?id=b) : on la recrée,
	// comme le faisait le rechargement complet (les pages lisent leurs
	// paramètres une fois, au montage).
	const cle = $derived(page.url.hash || '#/');

	// La barre système appartient au layout : passer des hubs aux apps (ou à
	// une app ouverte seule) ne change que la page dessous, la barre et ses
	// icônes restent en place. Elle est la même sur toutes les pages.
	const route = $derived(page.route.id);
	const base = $derived(pageDeBase(route));

	// Les pages de base (Hubs, Apps…) sont montées une fois et gardées en
	// mémoire : passer de l'une à l'autre montre une page déjà prête. La
	// première est montée tout de suite, les autres juste après le premier
	// affichage (elles restent cachées et ne sondent rien tant qu'on n'y est pas).
	let montees: string[] = $state([]);
	$effect(() => {
		if (base && !montees.includes(base.route)) montees = [...montees, base.route];
	});
	onMount(() => {
		const plusTard = setTimeout(() => (montees = PAGES_DE_BASE.map((p) => p.route)), 800);
		return () => clearTimeout(plusTard);
	});
	const app = $derived.by(() => {
		if (route !== '/app') return undefined;
		const id = parametres().get('id') ?? '';
		return { id, name: memo.apps.find((a) => a.id === id)?.name ?? id };
	});
	// La même barre partout (décision 57) : le fil d'Ariane dit où l'on est.
	// Les pages qui ne sont ni de base ni une app seule s'ouvrent sous elle.
	const sousLaBarre = $derived(!base && route !== '/app');
</script>

<!-- Toujours le même cadre : les pages de base y restent montées même quand
     une autre page (un hub, les réglages) est à l'écran. -->
<div class="cadre">
	<div class="barre">
			<TopBar
				now={session.now}
				system={session.system}
				running={session.enCours.length}
				pending={session.pending.length}
				{app}
			/>
		</div>
	{#each PAGES_DE_BASE as p (p.route)}
		{#if montees.includes(p.route)}
			<div class={['base', p.route !== route && 'cachee']} aria-hidden={p.route !== route}>
				<p.component active={p.route === route} />
			</div>
		{/if}
	{/each}
	{#if !base}
		<div class={sousLaBarre ? 'sous-barre' : 'pleine'}>
			{#key cle}
				{@render children()}
			{/key}
		</div>
	{/if}
	<!-- Les apps qui flottent, par-dessus tout, sur toutes les pages. -->
	<FloatingFrames />
	<!-- Une page Web en visite, par-dessus tout (apps flottantes comprises),
	     sur toutes les pages : un lien https de l'accueil l'ouvre. -->
	<VisitSheet />
	<!-- Hubio (chat, recherche, threads) par-dessus tout, sur toutes les pages :
	     Super+K ou le bouton de la barre. Monté ici, il survit aux changements
	     de page (la conversation, le texte tapé, la largeur choisie). Il cache
	     les apps qui flottent le temps d'être ouvert. -->
	<HubioModal />
	<!-- Les réglages, par-dessus tout eux aussi : Super+S, la roue crantée. -->
	<SettingsModal />
	<!-- Something dragged into a hub follows the pointer, above all. -->
	<DragGhost />
</div>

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
	/* Une page de base : toujours montée, à l'écran ou cachée. Cachée, elle
	   garde sa mise en page (visibility, pas display) : la montrer ne coûte
	   qu'un dessin. */
	.base {
		position: absolute;
		inset: 0;
	}
	.base.cachee {
		visibility: hidden;
		pointer-events: none;
	}
	/* Une page qui n'est pas de base (un hub, Components…) : sous la barre. */
	.sous-barre {
		position: absolute;
		inset: var(--hb-topbar) 0 0 0;
	}
	/* L'app : toute la hauteur (elle laisse elle-même la place de la barre). */
	.pleine {
		position: absolute;
		inset: 0;
	}
	.sous-barre :global(.hb-page) {
		height: 100%;
	}
	.barre {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: 1;
	}
</style>
