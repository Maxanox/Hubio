<script lang="ts">
	// La page Hubs : tous les hubs, les lieux de travail, chacun avec sa page
	// (/hub), et les threads rangés par état. On parle à Hubio par-dessus
	// n'importe quelle page (Super+K, #lib/components/modal). Les apps
	// tournent dans le même moteur : le shell les affiche par-dessus la zone
	// centrale (entre la barre système et le basculeur, qui restent visibles).
	// Ctrl+Alt+H ou un clic sur la barre ramène ici.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
		import { core, shell, WEB_PAGE_APP, type Resolution, type WindowInfo } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import WindowDock from '#lib/components/home/WindowDock.svelte';
	import HubGrid from '#lib/components/home/HubGrid.svelte';
	import { hubs as hubsApi, pendingOf, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). `active` dit si elle est à l'écran : cachée, elle
	// ne sonde rien et n'écoute rien.
	let { active = true }: { active?: boolean } = $props();

	// La barre système, les tâches, les accords et la conversation avec Hubio
	// sont tenus par la session (le layout les sonde) ; la page ne lit en plus
	// que les fenêtres et les hubs.
	const now = $derived(session.now);
	const tasks = $derived(session.tasks);
	const pending = $derived(session.pending);
	const hubio = $derived(session.hubio);
	const threads = $derived(session.threads);
	const name = session.name;
	let windows: WindowInfo[] = $state(memo.windows);
	let compositor = $state(memo.compositor);
	let error = $state('');
	let hubs: HubSummary[] = $state(memo.hubs);
	/** Le thread ouvert par-dessus l'accueil. */
	let open: number | null = $state(null);

	// Le sondage ne remplace une liste que si elle a changé (pas de travail
	// inutile pour Servo quand rien ne bouge).
	const seen: Record<string, string> = {};
	function change(key: string, value: unknown): boolean {
		const json = JSON.stringify(value);
		if (json === seen[key]) return false;
		seen[key] = json;
		return true;
	}

	const hubLabel = (id?: string) => (id ? (hubs.find((h) => h.id === id)?.name ?? id) : undefined);
	/** Les accords en attente, par hub, pour les cartes. */
	const waitingByHub = $derived(
		Object.fromEntries(hubs.map((h) => [h.id, pendingOf(h.id, tasks, pending).length]))
	);


	/** Après une action : tout relire tout de suite. */
	async function refresh() {
		await Promise.all([session.refresh(), poll()]);
	}

	/** Le sondage de la page : les fenêtres et les hubs (le reste, c'est la session). */
	async function poll() {
		try {
			const [w, h] = await Promise.all([shell.windows(), hubsApi.list().catch(() => [] as HubSummary[])]);
			if (change('hubs', h)) hubs = memo.hubs = h;
			declareZone();
			if (change('windows', w)) {
				windows = memo.windows = w.windows;
				compositor = memo.compositor = w.available;
			}
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function createHub(name: string, description: string): Promise<string | void> {
		try {
			const h = await hubsApi.create(name, description);
			goto(resolve('/hub') + '?id=' + encodeURIComponent(h.id));
		} catch (e) {
			return (e as Error).message;
		}
	}

	async function resolveRequest(request: number, decision: Resolution) {
		await core.resolve(request, decision).catch((e) => (error = (e as Error).message));
		refresh();
	}

	/** Une app ouverte se rouvre comme partout : dans sa vue d'app seule
	 *  (« Apps › Notes », /app), ou dans son hub si c'est une vue de hub. Pas
	 *  par-dessus l'accueil, qui gardait sa barre Hubs | Apps et son basculeur. */
	async function display(w: WindowInfo) {
		// A Web page: its hub's Web tab, or Home's for a page without a hub.
		if (w.app_id === WEB_PAGE_APP) {
			if (w.hub) return void goto(resolve('/hub') + '?id=' + encodeURIComponent(w.hub) + '&tab=web');
			return void goto(resolve('/web'));
		}
		if (w.hub) return void goto(resolve('/hub') + '?id=' + encodeURIComponent(w.hub));
		if (!w.guest && w.app_id) return void goto(resolve('/app') + '?id=' + encodeURIComponent(w.app_id));
		// Une app Linux invitée a sa propre fenêtre : le compositeur la passe devant.
		await shell.focus(w.id).catch((e) => (error = (e as Error).message));
		refresh();
	}

	async function close(w: WindowInfo) {
		await shell.close(w.id).catch((e) => (error = (e as Error).message));
		refresh();
	}

	async function goHome() {
		await shell.home().catch((e) => (error = (e as Error).message));
		refresh();
	}

	/** La zone centrale, où le shell affiche l'app du premier plan. */
	let zone: HTMLElement | undefined = $state();
	function declareZone() {
		if (!zone || !active) return;
		const r = zone.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		// Redéclarée à chaque sondage, envoyée seulement si elle a bougé.
		if (r.width > 0 && r.height > 0 && change('zone', rect)) {
			shell.viewport(rect).catch(() => delete seen['zone']);
		}
	}

	/** Quand une app est devant, la barre système de l'accueil reste
	 *  visible : un clic dessus ramène l'accueil. (Sans regarder la liste des
	 *  fenêtres, qui peut avoir 1,5 s de retard après un raccourci ; ramener
	 *  l'accueil quand il est déjà devant ne fait rien.) */
	function onHomeClick(e: PointerEvent) {
		if (!(e.target as Element | null)?.closest?.('.topbar')) return;
		shell.home().catch(() => {});
	}

	$effect(() => {
		if (!active) return;
		poll();
		const polling = setInterval(poll, 1500);
		declareZone();
		window.addEventListener('resize', declareZone);
		document.addEventListener('pointerdown', onHomeClick, true);
		return () => {
			window.removeEventListener('resize', declareZone);
			document.removeEventListener('pointerdown', onHomeClick, true);
			clearInterval(polling);
			// Au retour, la zone est redéclarée même si elle n'a pas bougé
			// (une autre page a pu en déclarer une autre entre-temps).
			delete seen['zone'];
		};
	});

	const openTask = $derived(tasks.find((t) => t.id === open));
</script>

<div class="desktop">
	<div class="columns" bind:this={zone}>
		<main class="main-part">
			<div class="content">
				<HubGrid {hubs} pending={waitingByHub} oncreate={createHub} />
				{#if error || session.error}<p class="error">{error || session.error}</p>{/if}
			</div>
		</main>
		<aside class="lateral">
			<ThreadBoard
				{threads}
				{pending}
				agentName={name}
				hubName={hubLabel}
				onopen={(id) => (open = id)}
				onresolve={resolveRequest}
			/>
		</aside>
	</div>

	<WindowDock
		available={compositor}
		{windows}
		onfocus={display}
		onclose={close}
		onhome={goHome}
	/>
</div>

{#if openTask}
	<ThreadDetail
		task={openTask}
		{pending}
		agentName={name}
		onclose={() => (open = null)}
		onopen={(id) => (open = id)}
		onchange={refresh}
	/>
{/if}

<style>
	/* L'accueil : la barre système, puis Hubio au centre et les threads dans un
	   panneau à droite, puis le basculeur. Chaque colonne défile à part. */
	.desktop {
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		height: 100%;
		/* La barre système (layout) est posée par-dessus le haut de la page. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: radial-gradient(56rem 28rem at 30% -8rem, rgb(142 150 255 / 0.13), transparent 70%);
	}
	.columns {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(19rem, 24rem);
		flex: 1;
		min-height: 0;
	}
	.main-part,
	.lateral {
		min-height: 0;
		overflow-y: auto;
	}
	.content {
		display: flex;
		flex-direction: column;
		gap: 2.5rem;
		max-width: 44rem;
		margin: 0 auto;
		padding: 3rem 2rem;
	}
	.lateral {
		padding: 1.5rem 1rem;
		background: rgb(255 255 255 / 0.02);
		border-left: 1px solid var(--hb-line);
	}
	.error {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	@media (max-width: 900px) {
		.columns {
			display: block;
			overflow-y: auto;
		}
		.main-part,
		.lateral {
			overflow: visible;
		}
		.lateral {
			border-left: 0;
			border-top: 1px solid var(--hb-line);
		}
	}
</style>
