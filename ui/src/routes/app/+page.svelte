<script lang="ts">
	// Une app ouverte seule, en plein écran (/app?id=…), depuis la galerie
	// (maquette paradigmes/j2) : une barre fine « Apps › Notes », l'app dans
	// tout le reste (sa vue, dans le même moteur, avec sa portée normale), et
	// la barre d'intention en bas, centrée sous la colonne que l'app déclare
	// (Notes : sous l'éditeur, pas sous liste + éditeur).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { onMount, untrack } from 'svelte';
	import { params } from '#lib/navigation.js';
	import { core, findView, shell, type AppInfo, type WindowInfo } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { memo } from '#lib/memo.js';
	import { placeBefore } from '#lib/places.js';
	import { page } from '$app/state';
	import { sayAppError } from '#lib/app-errors.js';
	import AppRights from '#lib/components/home/AppRights.svelte';

	const id = $derived(params().get('id') ?? '');

	// Démarre sur les dernières données lues (memo) : le nom de l'app
	// s'affiche tout de suite, le cœur confirme ensuite.
	let app: AppInfo | null = $state(memo.apps.find((x) => x.id === params().get('id')) ?? null);
	// Pas les fenêtres du memo : une vue vue « derrière » depuis l'accueil
	// passerait un instant pour cachée.
	let windows: WindowInfo[] = $state([]);
	let error = $state('');
	let launch = 0;

	const view = $derived(findView(windows, id));
	/** Ctrl+Alt+H ou le basculeur a fait passer autre chose devant. */
	const hidden = $derived(!!view && !view.focused && Date.now() - launch > 3000);

	/** La zone de l'app : tout sous la barre (Hubio s'ouvre par-dessus, Super+K). */
	let zone: HTMLElement | undefined = $state();
	let viewport = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	function declareZone() {
		if (!zone) return;
		const r = zone.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		if (r.width > 0 && JSON.stringify(rect) !== JSON.stringify(viewport)) {
			viewport = rect;
			shell.viewport(rect).catch(() => (viewport = null));
		}
	}

	/** Hubio (Super+K) est ouvert par-dessus : l'app s'ouvrira à sa fermeture. */
	let afterModal = false;
	async function open() {
		if (!id) return;
		if (session.modal) return void (afterModal = true);
		error = '';
		launch = Date.now();
		opening = true;
		declareZone();
		try {
			let already = findView(windows, id);
			// Un repère (une ligne d'un widget) : l'app s'ouvre dessus.
			const item = params().get('item') ?? '';
			if (already && app && already.version && already.version !== app.version) {
				await shell.close(already.id).catch(() => {});
				already = undefined;
			}
			// Une seule vue par app : celle déjà ouverte se ferme d'abord.
			if (item && already) await shell.close(already.id).catch(() => {});
			if (item || !already) {
				await shell.launch(id, item ? { item } : {});
			} else await shell.focus(already.id);
			// Hubio s'est ouvert pendant le lancement : l'app passerait devant lui.
			if (session.modal) await session.overAgain();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			shown = undefined;
			opening = false;
			void refresh();
		}
	}

	/** The app closed (Ctrl+W, the menu of what is open): back to where one
	 *  was. Closed to open again (another version), it stays. */
	let opening = false;
	let shown: number | undefined;
	function leaveIfClosed() {
		const closed = !opening && shown !== undefined && !windows.some((w) => w.id === shown);
		shown = view?.id;
		if (!closed || view || toApprove) return;
		const isOpen = (app: string) => windows.some((w) => w.app_id === app && !w.beside);
		void goto(placeBefore(page.url.hash, isOpen));
	}
	$effect(() => {
		if (!session.modal && afterModal) {
			afterModal = false;
			untrack(() => void reread().then(open));
		} else if (!session.modal) {
			// Hubio may have just rewritten it: the open view runs the old one.
			untrack(async () => {
				if (!app?.generated) return;
				const old = view && (view.version ?? app?.version);
				await reread();
				if (old && app && app.version !== old && !session.modal) void open();
			});
		}
	});

	/** Not approved yet: what it asks for is shown here, and it opens at once. */
	const toApprove = $derived(!!app && !app.approved && !session.modal);
	async function reread() {
		const all = await core.listApps().catch(() => null);
		if (!all) return;
		memo.apps = all;
		app = all.find((x) => x.id === id) ?? null;
	}

	async function refresh() {
		try {
			const w = await shell.windows();
			if (JSON.stringify(w.windows) !== JSON.stringify(windows)) windows = w.windows;
			sayAppError(view, app);
			leaveIfClosed();
			if (error.startsWith('Reading: ')) error = '';
		} catch (e) {
			error = 'Reading: ' + (e as Error).message;
		}
		declareZone();
	}

	onMount(() => {
		// L'app ne s'ouvre qu'une fois connue et ses droits approuvés.
		const ready = core
			.listApps()
			.then((a) => {
				app = a.find((x) => x.id === id) ?? null;
				if (!app) error = `Unknown app: ${id}`;
				return !!app?.approved;
			})
			.catch((e) => {
				error = (e as Error).message;
				return false;
			});
		Promise.all([ready, refresh()]).then(([ok]) => {
			if (ok) open();
		});
		const polling = setInterval(refresh, 1500);
		window.addEventListener('resize', declareZone);
		window.addEventListener('hubio:closed', refresh);
		return () => {
			clearInterval(polling);
			window.removeEventListener('resize', declareZone);
			window.removeEventListener('hubio:closed', refresh);
		};
	});
</script>

<div class="page">
	<div class="body">
		<main class="zone" bind:this={zone}>
			{#if error}
				<p class="hb-error">{error}</p>
			{:else if session.modal}
				<!-- Hubio est ouvert par-dessus : l'app revient quand il se ferme. -->
				<p class="hb-hint">{app?.name ?? id}</p>
			{:else if view?.floating}
				<p class="hb-hint">{app?.name ?? id} is floating on top of your screen.</p>
				<button class="hb-btn" onclick={open}>Bring it back here</button>
			{:else if hidden}
				<button class="hb-btn" onclick={open}>Back to {app?.name ?? id}</button>
			{:else}
				<p class="hb-hint">{app && !app.approved ? `${app.name} needs your approval to open.` : `Opening ${app?.name ?? id}…`}</p>
			{/if}
		</main>
	</div>
</div>

{#if toApprove && app}
	<AppRights
		{app}
		agentName={(a) => memo.components.find((c) => c.id === a)?.name}
		onclose={() => goto(resolve('/apps'))}
		onopen={(a) => {
			app = a;
			void open();
		}}
		onchange={reread}
	/>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		height: 100%;
		/* La barre système (layout) est posée par-dessus le haut de la page. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background: var(--hb-bg);
	}
	.body {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		flex: 1;
		min-height: 0;
	}
	.zone {
		min-height: 0;
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		align-items: center;
		justify-content: center;
	}
</style>
