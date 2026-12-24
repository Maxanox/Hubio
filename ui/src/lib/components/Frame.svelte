<script lang="ts">
	// What stays on every page: the bar, the base pages, the modals, what
	// floats, and the one poll of the core behind them.
	import { onMount, untrack, type Snippet } from 'svelte';
	import { afterNavigate, preloadCode } from '$app/navigation';
	import { page } from '$app/state';
	import { syncFields, iconColors } from '#lib/servo-compat.js';
	import { core, shell, type UseKind } from '#lib';
	import { provideClipboard } from '#lib/clipboard.js';
	import { memo, preheat } from '#lib/memo.js';
	import { loadMotion } from '#lib/motion.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import { params } from '#lib/navigation.js';
	import { wentTo } from '#lib/places.js';
	import { session } from '#lib/session.svelte.js';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import { BASE_PAGES, basePage } from '#lib/pages/base.js';
	import HubioModal from '#lib/components/modal/HubioModal.svelte';
	import SettingsModal from '#lib/components/modal/SettingsModal.svelte';
	import FloatingFrames from '#lib/components/home/FloatingFrames.svelte';
	import VisitSheet from '#lib/components/home/VisitSheet.svelte';
	import FindBar from '#lib/components/asks/FindBar.svelte';
	import { openPath } from '#lib/open-path.js';
	import Capture from '#lib/components/asks/Capture.svelte';
	import PageAsks from '#lib/components/asks/PageAsks.svelte';
	import DragGhost from '#lib/components/DragGhost.svelte';
	import { downloads } from '#lib/downloads.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { beside } from '#lib/beside.svelte.js';
	import Beside from '#lib/components/home/Beside.svelte';
	import { pulse } from '#lib/pulse.svelte.js';

	let { children }: { children: Snippet } = $props();

	// Sous Servo, les icônes prennent par défaut la couleur du texte du thème.
	iconColors('foreground');
	// Sous Servo, Entrée ne doit pas partir avant les dernières lettres tapées.
	syncFields();
	provideClipboard();
	$effect(() => {
		const list = windows.downloads;
		untrack(() => downloads.follow(list));
	});

	// Une page de l'accueil qui s'ouvre doit se voir : le shell ramène
	// l'accueil devant les apps (dans une app seule, l'appel est refusé).
	// Le layout survit aux changements de page (routeur par fragment) : on le
	// fait après chaque navigation, pas seulement au chargement.
	afterNavigate(({ type }) => {
		wentTo(page.url.hash);
		shell.home().catch(() => {});
		// A page only visited lies over the place it was opened from.
		if (type !== 'enter' && windows.visit) void windows.closeVisit();
		recordUsage();
	});

	/** Ce que l'on vient d'ouvrir, pour « reprendre » sur la page Home. */
	const TOOLS: Record<string, string> = {
		'/map': 'map',
		'/agents/manage': 'agents',
		'/components': 'components'
	};
	function recordUsage() {
		const r = page.route.id ?? '';
		const id = params().get('id');
		const usage: [UseKind, string] | null =
			r === '/app' && id ? ['app', id] : r === '/hub' && id ? ['hub', id] : TOOLS[r] ? ['tool', TOOLS[r]] : null;
		if (usage) core.noteUse(...usage).catch(() => {});
	}

	// Les réglages sont un modal (Super+S) : un lien #/settings?section=…
	// (la roue crantée, « Noted », une carte d'accord) l'ouvre par-dessus la
	// page au lieu d'en changer.
	function settingsLink(e: MouseEvent) {
		if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
		const a = (e.target as Element | null)?.closest?.('a[href]');
		const href = a?.getAttribute('href') ?? '';
		const i = href.indexOf('#/settings');
		if (i < 0) return;
		const rest = href.slice(i + '#/settings'.length);
		if (rest !== '' && !rest.startsWith('?')) return;
		e.preventDefault();
		const p = new URLSearchParams(rest.slice(1));
		session.openSettings(p.get('section') ?? '', p.get('cell') ?? '');
	}

	onMount(() => {
		// Les pages d'entrée prêtes d'avance (code et dernières données) :
		// passer des hubs aux apps n'attend ni le réseau interne ni le cœur.
		for (const id of ['/', '/agenda', '/files', '/apps', '/games', '/store', '/hub', '/app'] as const) preloadCode(id).catch(() => {});
		preheat();
		loadMotion();
		// The first picture already has the user's look; never blank for long
		// if the core is slow.
		const root = document.documentElement;
		root.style.visibility = 'hidden';
		const visible = () => (root.style.visibility = '');
		setTimeout(visible, 600);
		appearance.load().catch(() => {}).finally(visible);
		const stopLook = appearance.watch();
		// Un seul sondage du cœur pour la barre système et la conversation avec
		// Hubio, continues d'une page à l'autre ; un de la session pour les
		// apps qui flottent.
		const stopSession = session.watch();
		const stopWindows = windows.watch();
		const stopPulse = pulse.watch();
		const stopBeside = beside.watch();
		window.addEventListener('click', settingsLink, true);
		// A file named in a document, clicked in an app of the system.
		const w = window as unknown as { __hubioOpenFile?: (file: { path: string }) => void };
		w.__hubioOpenFile = ({ path }) => openPath(path);
		return () => {
			delete w.__hubioOpenFile;
			stopSession();
			stopWindows();
			stopPulse();
			stopBeside();
			stopLook();
			window.removeEventListener('click', settingsLink, true);
		};
	});

	// Une page change de paramètres (#/hub?id=a → #/hub?id=b) : on la recrée,
	// comme le faisait le rechargement complet (les pages lisent leurs
	// paramètres une fois, au montage).
	const key = $derived(page.url.hash || '#/');

	// La barre système appartient au layout : passer des hubs aux apps (ou à
	// une app ouverte seule) ne change que la page dessous, la barre et ses
	// icônes restent en place. Elle est la même sur toutes les pages.
	/** What the pages have for themselves: narrow, they fold (`.is-tight`). */
	let width = $state(typeof window === 'undefined' ? 1440 : window.innerWidth);
	const route = $derived(page.route.id);
	const base = $derived(basePage(route));

	// Les pages de base (Hubs, Apps…) sont montées une fois et gardées en
	// mémoire : passer de l'une à l'autre montre une page déjà prête. La
	// première est montée tout de suite, les autres juste après le premier
	// affichage (elles restent cachées et ne sondent rien tant qu'on n'y est pas).
	let mounted: string[] = $state([]);
	$effect(() => {
		if (base && !mounted.includes(base.route)) mounted = [...mounted, base.route];
	});
	onMount(() => {
		const later = setTimeout(() => (mounted = BASE_PAGES.map((p) => p.route)), 800);
		return () => clearTimeout(later);
	});
	const app = $derived.by(() => {
		if (route !== '/app') return undefined;
		const id = params().get('id') ?? '';
		return { id, name: memo.apps.find((a) => a.id === id)?.name ?? id };
	});
	// La même barre partout (décision 57) : le fil d'Ariane dit où l'on est.
	// Les pages qui ne sont ni de base ni une app seule s'ouvrent sous elle.
	const underBar = $derived(!base && route !== '/app');
</script>

<!-- Toujours le même cadre : les pages de base y restent montées même quand
     une autre page (un hub, les réglages) est à l'écran. -->
<svelte:window bind:innerWidth={width} />

<div class={['frame', width - (beside.view ? beside.width : 0) < 1000 && 'is-tight']} style:--beside="{beside.view ? beside.width : 0}px">
	<div class={['bar', beside.view && 'is-split']}>
			<TopBar
				now={session.now}
				system={session.system}
				running={session.running.length}
				{app}
			/>
		</div>
	{#each BASE_PAGES as p (p.route)}
		{#if mounted.includes(p.route)}
			<div class={['base', p.route !== route && 'is-hidden']} aria-hidden={p.route !== route}>
				<p.component active={p.route === route} />
			</div>
		{/if}
	{/each}
	{#if !base}
		<div class={underBar ? 'under-bar' : 'full'}>
			{#key key}
				{@render children()}
			{/key}
		</div>
	{/if}
	<Beside />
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
	<!-- What a page asks (a list, a menu, a message, a file), over everything. -->
	<FindBar />
	<PageAsks />
	<!-- A picture of the screen, to choose a part of. -->
	<Capture />
</div>

<style>
	/* La barre est posée par-dessus le haut de la page (qui lui laisse sa
	   hauteur, --hb-topbar) : le fond de la page continue dessous. */
	.frame {
		position: relative;
		height: 100vh;
		--hb-topbar: 2.5rem;
		background-color: var(--hb-bg);
		background-image: var(--hb-backdrop);
		/* La largeur de la conversation rangée à droite d'une app. */
		--hb-chat-side: clamp(22rem, 30vw, 28rem);
	}
	/* Une page de base : toujours montée, à l'écran ou cachée. Cachée, elle
	   garde sa mise en page (visibility, pas display) : la montrer ne coûte
	   qu'un dessin. */
	.base {
		position: absolute;
		inset: 0 var(--beside) 0 0;
	}
	.base.is-hidden {
		visibility: hidden;
		pointer-events: none;
	}
	/* Une page qui n'est pas de base (un hub, Components…) : sous la barre. */
	.under-bar {
		position: absolute;
		inset: var(--hb-topbar) var(--beside) 0 0;
	}
	/* L'app : toute la hauteur (elle laisse elle-même la place de la barre). */
	.full {
		position: absolute;
		inset: 0 var(--beside) 0 0;
	}
	.under-bar :global(.hb-page) {
		height: 100%;
	}
	.bar {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: 1;
	}
	/* The page's backdrop stops at the app beside: the bar has one of its own. */
	.bar.is-split {
		background: var(--hb-bg);
	}
</style>
