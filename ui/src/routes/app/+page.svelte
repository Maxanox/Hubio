<script lang="ts">
	// Une app ouverte seule, en plein écran (/app?id=…), depuis la galerie
	// (maquette paradigmes/j2) : une barre fine « Apps › Notes », l'app dans
	// tout le reste (sa vue, dans le même moteur, avec sa portée normale), et
	// la barre d'intention en bas, centrée sous la colonne que l'app déclare
	// (Notes : sous l'éditeur, pas sous liste + éditeur).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { parametres } from '#lib/navigation.js';
	import { core, findView, shell, type AppInfo, type Component, type SystemInfo, type WindowInfo } from '#lib';
	import { ink } from '#lib/palette.js';
	import { memo } from '#lib/memo.js';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import IntentionBar from '#lib/components/home/IntentionBar.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';

	const id = $derived(parametres().get('id') ?? '');

	let now = $state(new Date());
	// Démarre sur les dernières données lues (memo) : la barre et le nom de
	// l'app s'affichent tout de suite, le cœur confirme ensuite.
	let system: SystemInfo | null = $state(memo.system);
	let components: Component[] = $state(memo.components);
	let app: AppInfo | null = $state(memo.apps.find((x) => x.id === parametres().get('id')) ?? null);
	// Pas les fenêtres du memo : une vue vue « derrière » depuis l'accueil
	// passerait un instant pour cachée.
	let windows: WindowInfo[] = $state([]);
	let running = $state(memo.tasks.filter((x) => x.state === 'running').length);
	let pending = $state(memo.pending.length);
	let erreur = $state('');
	let note = $state('');
	let lancement = 0;

	const hubio = $derived(
		components.find((c) => c.kind === 'agent' && c.capabilities.includes('task:*:delegate'))
	);
	const vue = $derived(findView(windows, id));
	/** Ctrl+Alt+H ou le basculeur a fait passer autre chose devant. */
	const cachee = $derived(!!vue && !vue.focused && Date.now() - lancement > 3000);

	/** La zone de l'app : tout sous la barre, moins la place de la barre d'intention. */
	let zone: HTMLElement | undefined = $state();
	let viewport = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	function declarerZone() {
		if (!zone) return;
		const r = zone.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: Math.max(0, r.height - 88) };
		if (r.width > 0 && JSON.stringify(rect) !== JSON.stringify(viewport)) {
			viewport = rect;
			shell.viewport(rect).catch(() => (viewport = null));
		}
	}

	const boite = $derived(
		vue?.content && viewport
			? { x: viewport.x + vue.content.x, width: Math.min(vue.content.width, viewport.width) }
			: null
	);

	async function ouvrir() {
		if (!id) return;
		erreur = '';
		lancement = Date.now();
		declarerZone();
		try {
			const deja = findView(windows, id);
			await (deja ? shell.focus(deja.id) : shell.launch(id));
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	async function versGalerie(event: MouseEvent) {
		event.preventDefault();
		await shell.home().catch(() => {});
		goto(resolve('/apps'));
	}

	async function envoyer(texte: string) {
		if (!hubio) return;
		try {
			await core.createTask(texte, 10, hubio.id);
			note = "Envoyé à Hubio : sa réponse t'attend à l'accueil.";
			setTimeout(() => (note = ''), 6000);
		} catch (e) {
			note = (e as Error).message;
		}
	}

	async function rafraichir() {
		try {
			const [w, t, p] = await Promise.all([shell.windows(), core.listTasks(), core.listPending()]);
			if (JSON.stringify(w.windows) !== JSON.stringify(windows)) windows = w.windows;
			running = t.filter((x) => x.state === 'running').length;
			pending = p.length;
			if (erreur.startsWith('Lecture : ')) erreur = '';
		} catch (e) {
			erreur = 'Lecture : ' + (e as Error).message;
		}
		declarerZone();
	}

	onMount(() => {
		core
			.listComponents()
			.then((c) => (components = c))
			.catch(() => {});
		// L'app ne s'ouvre qu'une fois connue et ses droits approuvés.
		const pret = core
			.listApps()
			.then((a) => {
				app = a.find((x) => x.id === id) ?? null;
				if (!app) erreur = `App inconnue : ${id}`;
				else if (!app.approved) goto(resolve('/apps'));
				return !!app?.approved;
			})
			.catch((e) => {
				erreur = (e as Error).message;
				return false;
			});
		shell
			.system()
			.then((s) => (system = s))
			.catch(() => {});
		Promise.all([pret, rafraichir()]).then(([ok]) => {
			if (ok) ouvrir();
		});
		const sondage = setInterval(rafraichir, 1500);
		const horloge = setInterval(() => {
			const d = new Date();
			if (d.getMinutes() !== now.getMinutes()) now = d;
		}, 1000);
		window.addEventListener('resize', declarerZone);
		return () => {
			clearInterval(sondage);
			clearInterval(horloge);
			window.removeEventListener('resize', declarerZone);
		};
	});
</script>

<div class="page">
	<TopBar {now} {system} {running} {pending}>
		<a class="miette" href={resolve('/apps')} onclick={versGalerie}>Apps</a>
		<ChevronRightIcon class="size-3.5" color={ink.faint} />
		{#if id}<AppIcon {id} kind="app" size="xs" />{/if}
		<span class="nom">{app?.name ?? id}</span>
	</TopBar>

	<main class="zone" bind:this={zone}>
		{#if erreur}
			<p class="hb-error">{erreur}</p>
		{:else if cachee}
			<button class="hb-btn" onclick={ouvrir}>Revenir à {app?.name ?? id}</button>
		{:else}
			<p class="hb-hint">{app?.name ?? id} s'ouvre…</p>
		{/if}
	</main>

	<IntentionBar available={!!hubio} centre={boite} {note} onsend={envoyer} />
</div>

<style>
	.page {
		display: flex;
		flex-direction: column;
		height: 100vh;
		color: var(--hb-text);
		background: var(--hb-bg);
	}
	.zone {
		flex: 1;
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	.miette {
		color: var(--hb-text-2);
		text-decoration: none;
	}
	.miette:hover {
		color: var(--hb-text);
	}
	.nom {
		font-weight: 500;
		color: var(--hb-text);
	}
</style>
