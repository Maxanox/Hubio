<script lang="ts">
	// Une app ouverte seule, en plein écran (/app?id=…), depuis la galerie
	// (maquette paradigmes/j2) : une barre fine « Apps › Notes », l'app dans
	// tout le reste (sa vue, dans le même moteur, avec sa portée normale), et
	// la barre d'intention en bas, centrée sous la colonne que l'app déclare
	// (Notes : sous l'éditeur, pas sous liste + éditeur).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { onMount, untrack } from 'svelte';
	import { parametres } from '#lib/navigation.js';
	import { core, findView, shell, type AppInfo, type WindowInfo } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { memo } from '#lib/memo.js';

	const id = $derived(parametres().get('id') ?? '');

	// Démarre sur les dernières données lues (memo) : le nom de l'app
	// s'affiche tout de suite, le cœur confirme ensuite.
	let app: AppInfo | null = $state(memo.apps.find((x) => x.id === parametres().get('id')) ?? null);
	// Pas les fenêtres du memo : une vue vue « derrière » depuis l'accueil
	// passerait un instant pour cachée.
	let windows: WindowInfo[] = $state([]);
	let erreur = $state('');
	let lancement = 0;

	const vue = $derived(findView(windows, id));
	/** Ctrl+Alt+H ou le basculeur a fait passer autre chose devant. */
	const cachee = $derived(!!vue && !vue.focused && Date.now() - lancement > 3000);

	/** La zone de l'app : tout sous la barre (Hubio s'ouvre par-dessus, Super+K). */
	let zone: HTMLElement | undefined = $state();
	let viewport = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	function declarerZone() {
		if (!zone) return;
		const r = zone.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		if (r.width > 0 && JSON.stringify(rect) !== JSON.stringify(viewport)) {
			viewport = rect;
			shell.viewport(rect).catch(() => (viewport = null));
		}
	}

	/** Hubio (Super+K) est ouvert par-dessus : l'app s'ouvrira à sa fermeture. */
	let apresModal = false;
	async function ouvrir() {
		if (!id) return;
		if (session.modal) return void (apresModal = true);
		erreur = '';
		lancement = Date.now();
		declarerZone();
		try {
			const deja = findView(windows, id);
			// Un repère (une ligne d'un widget) : l'app s'ouvre dessus.
			const item = parametres().get('item') ?? '';
			// Une seule vue par app : celle déjà ouverte se ferme d'abord.
			if (item && deja) await shell.close(deja.id).catch(() => {});
			await (item ? shell.launch(id, { item }) : deja ? shell.focus(deja.id) : shell.launch(id));
			// Hubio s'est ouvert pendant le lancement : l'app passerait devant lui.
			if (session.modal) {
				apresModal = true;
				await shell.home();
			}
		} catch (e) {
			erreur = (e as Error).message;
		}
	}
	$effect(() => {
		if (!session.modal && apresModal) {
			apresModal = false;
			untrack(ouvrir);
		}
	});

	async function rafraichir() {
		try {
			const w = await shell.windows();
			if (JSON.stringify(w.windows) !== JSON.stringify(windows)) windows = w.windows;
			if (erreur.startsWith('Reading: ')) erreur = '';
		} catch (e) {
			erreur = 'Reading: ' + (e as Error).message;
		}
		declarerZone();
	}

	onMount(() => {
		// L'app ne s'ouvre qu'une fois connue et ses droits approuvés.
		const pret = core
			.listApps()
			.then((a) => {
				app = a.find((x) => x.id === id) ?? null;
				if (!app) erreur = `Unknown app: ${id}`;
				else if (!app.approved) goto(resolve('/apps'));
				return !!app?.approved;
			})
			.catch((e) => {
				erreur = (e as Error).message;
				return false;
			});
		Promise.all([pret, rafraichir()]).then(([ok]) => {
			if (ok) ouvrir();
		});
		const sondage = setInterval(rafraichir, 1500);
		window.addEventListener('resize', declarerZone);
		return () => {
			clearInterval(sondage);
			window.removeEventListener('resize', declarerZone);
		};
	});
</script>

<div class="page">
	<div class="corps">
		<main class="zone" bind:this={zone}>
			{#if erreur}
				<p class="hb-error">{erreur}</p>
			{:else if session.modal}
				<!-- Hubio est ouvert par-dessus : l'app revient quand il se ferme. -->
				<p class="hb-hint">{app?.name ?? id}</p>
			{:else if vue?.floating}
				<p class="hb-hint">{app?.name ?? id} is floating on top of your screen.</p>
				<button class="hb-btn" onclick={ouvrir}>Bring it back here</button>
			{:else if cachee}
				<button class="hb-btn" onclick={ouvrir}>Back to {app?.name ?? id}</button>
			{:else}
				<p class="hb-hint">Opening {app?.name ?? id}…</p>
			{/if}
		</main>
	</div>
</div>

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
	.corps {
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
