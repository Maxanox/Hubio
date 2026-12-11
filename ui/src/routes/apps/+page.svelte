<script lang="ts">
	// La galerie des apps (/apps), la seconde page d'entrée à côté des hubs
	// (maquette paradigmes/j1) : une grille d'icônes comme l'écran d'apps d'un
	// téléphone, pas un bureau (ni fenêtres, ni fichiers posés, ni barre des
	// tâches). Toucher une app l'ouvre seule, en plein écran (/app), avec sa
	// portée normale. Une pastille marque les apps qui savent aussi servir de
	// vue dans un hub (table [hub] de leur manifeste).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { core, shell, type AppInfo, type Component, type NativeApp, type SystemInfo } from '#lib';
	import { ink } from '#lib/palette.js';
	import { memo } from '#lib/memo.js';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import AppRights from '#lib/components/home/AppRights.svelte';
	import IntentionBar from '#lib/components/home/IntentionBar.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import GamepadIcon from '@lucide/svelte/icons/gamepad-2';
	import BoxIcon from '@lucide/svelte/icons/box';

	let now = $state(new Date());
	// Au montage, les dernières données lues (memo, préchauffé au démarrage) :
	// la galerie s'affiche remplie dès le passage depuis les hubs.
	let system: SystemInfo | null = $state(memo.system);
	let components: Component[] = $state(memo.components);
	let apps: AppInfo[] = $state(memo.apps);
	/** Les apps Linux du système (Steam dans gamescope…), lancées par le compositeur. */
	let natives: NativeApp[] = $state(memo.natives);
	let lancement = $state('');
	let running = $state(memo.tasks.filter((x) => x.state === 'running').length);
	let pending = $state(memo.pending.length);
	let filtre = $state('');
	let rechercheActive = $state(false);
	let erreur = $state('');
	let droitsDe: string | null = $state(null);
	let demande = $state('');
	let note = $state('');
	let barre: IntentionBar | undefined = $state();

	const hubio = $derived(
		components.find((c) => c.kind === 'agent' && c.capabilities.includes('task:*:delegate'))
	);
	const nom = (id?: string) => components.find((c) => c.id === id)?.name ?? id;

	const rang = (a: AppInfo) => (a.origin === 'system' ? 0 : a.origin === 'user' ? 1 : 2);
	const sansAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();
	const visibles = $derived(
		apps
			.filter((a) => !filtre.trim() || sansAccents(a.name).includes(sansAccents(filtre.trim())))
			.sort((a, b) => rang(a) - rang(b) || a.name.localeCompare(b.name, 'fr'))
	);
	const nativesVisibles = $derived(
		natives.filter((a) => !filtre.trim() || sansAccents(a.name).includes(sansAccents(filtre.trim())))
	);
	const sousTitre = (a: AppInfo) =>
		!a.approved ? 'à approuver' : a.generated ? 'générée' : a.origin === 'external' ? 'externe' : '';

	/** Les pages du système, en tuiles de la marque (le seul dégradé). */
	const systeme = [
		{ href: resolve('/agents/manage'), label: 'Agents', icone: BotIcon },
		{ href: resolve('/components'), label: 'Composants', icone: BlocksIcon },
		{ href: resolve('/settings'), label: 'Réglages', icone: SettingsIcon },
		{ href: resolve('/agents'), label: 'Activité', icone: HistoryIcon }
	];
	const systemeVisible = $derived(
		systeme.filter((s) => !filtre.trim() || sansAccents(s.label).includes(sansAccents(filtre.trim())))
	);

	function ouvrir(a: AppInfo) {
		if (!a.approved) {
			droitsDe = a.id;
			return;
		}
		goto(resolve('/app') + '?id=' + encodeURIComponent(a.id));
	}

	async function ouvrirNative(a: NativeApp) {
		lancement = a.id;
		note = '';
		try {
			await shell.launchNative(a.id);
		} catch (e) {
			note = (e as Error).message;
		} finally {
			// gamescope met quelques secondes à ouvrir sa fenêtre.
			setTimeout(() => (lancement = ''), 4000);
		}
	}

	function creer() {
		demande = 'Crée-moi une app qui ';
		setTimeout(() => barre?.focus(), 0);
	}

	async function envoyer(texte: string) {
		if (!hubio) return;
		try {
			await core.createTask(texte, 10, hubio.id);
			// La réponse de Hubio arrive dans la conversation de l'accueil.
			goto(resolve('/'));
		} catch (e) {
			note = (e as Error).message;
		}
	}

	async function rafraichir() {
		try {
			const [a, t, p] = await Promise.all([core.listApps(), core.listTasks(), core.listPending()]);
			memo.apps = a;
			memo.tasks = t;
			memo.pending = p;
			if (JSON.stringify(a) !== JSON.stringify(apps)) apps = a;
			running = t.filter((x) => x.state === 'running').length;
			pending = p.length;
			erreur = '';
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	/** La boîte du contenu : la grille, où se centre la barre d'intention. */
	let grille: HTMLElement | undefined = $state();
	let boite: { x: number; width: number } | null = $state(null);
	function mesurer() {
		const r = grille?.getBoundingClientRect();
		if (r && r.width > 0 && (boite?.x !== r.x || boite?.width !== r.width)) boite = { x: r.x, width: r.width };
	}

	onMount(() => {
		core
			.listComponents()
			.then((c) => (components = memo.components = c))
			.catch((e) => (erreur = (e as Error).message));
		shell
			.system()
			.then((s) => (system = memo.system = s))
			.catch(() => {});
		shell
			.nativeApps()
			.then((n) => (natives = memo.natives = n))
			.catch(() => {});
		// Une app ouverte seule laissée devant (Ctrl+Alt+H ramène ici) : la galerie passe devant.
		shell.home().catch(() => {});
		rafraichir();
		mesurer();
		const sondage = setInterval(() => {
			rafraichir();
			mesurer();
		}, 3000);
		const horloge = setInterval(() => {
			const d = new Date();
			if (d.getMinutes() !== now.getMinutes()) now = d;
		}, 1000);
		window.addEventListener('resize', mesurer);
		return () => {
			clearInterval(sondage);
			clearInterval(horloge);
			window.removeEventListener('resize', mesurer);
		};
	});

	const appDroits = $derived(apps.find((a) => a.id === droitsDe));
	let numero = 0;
	const n = () => ++numero;
</script>

<div class="page">
	<TopBar {now} {system} {running} {pending} section="apps" />

	<main class="corps hb-enter">
		<div class="recherche" class:focus={rechercheActive}>
			<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
			<input
				bind:value={filtre}
				placeholder="Chercher une app"
				aria-label="Chercher une app"
				autocomplete="off"
				onfocus={() => (rechercheActive = true)}
				onblur={() => (rechercheActive = false)}
			/>
		</div>

		<ul class="grille" bind:this={grille}>
			{#each visibles as a (a.id)}
				<li>
					<button class="tuile" onclick={() => ouvrir(a)} title={a.id}>
						<span class="icone">
							{#if a.icon}
								<!-- Toujours un <img> : le SVG vient de l'app, il ne s'exécute pas. -->
								<img class="icone-app" src={a.icon} alt="" />
							{:else}
								<AppIcon id={a.id} kind="app" size="xl" />
							{/if}
							{#if a.hub}
								<span class="vue-hub" title="Sait aussi servir de vue dans un hub">
									<LayersIcon class="size-3" color={ink.muted} data-n={n()} />
								</span>
							{/if}
						</span>
						<span class="nom">{a.name}</span>
						{#if sousTitre(a)}<span class={['sous', !a.approved && 'attente']}>{sousTitre(a)}</span>{/if}
					</button>
				</li>
			{/each}
			{#each nativesVisibles as a (a.id)}
				{@const Icone = a.category === 'games' ? GamepadIcon : BoxIcon}
				<li>
					<button class="tuile" onclick={() => ouvrirNative(a)} title={a.description || a.id} disabled={lancement === a.id}>
						<span class="icone"><span class="linux"><Icone class="size-8" color={ink.muted} strokeWidth={1.6} data-n={n()} /></span></span>
						<span class="nom">{a.name}</span>
						<span class="sous">{lancement === a.id ? 'ouverture…' : 'app Linux'}</span>
					</button>
				</li>
			{/each}
			{#each systemeVisible as s (s.href)}
				{@const Icone = s.icone}
				<li>
					<a class="tuile" href={s.href}>
						<span class="icone"><span class="marque"><Icone class="size-8" color="rgb(255, 255, 255)" strokeWidth={1.75} data-n={n()} /></span></span>
						<span class="nom">{s.label}</span>
					</a>
				</li>
			{/each}
			{#if !filtre.trim()}
				<li>
					<button class="tuile" onclick={creer}>
						<span class="icone"><span class="creer"><PlusIcon class="size-7" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span></span>
						<span class="nom">Créer une app</span>
						<span class="sous">avec Hubio</span>
					</button>
				</li>
			{/if}
		</ul>

		{#if visibles.length === 0 && nativesVisibles.length === 0 && systemeVisible.length === 0}
			<p class="hb-hint vide">Aucune app ne s'appelle ainsi.</p>
		{/if}
		{#if apps.some((a) => a.hub)}
			<p class="legende">
				<span class="vue-hub statique"><LayersIcon class="size-3" color={ink.muted} data-n={n()} /></span>
				sait aussi servir de vue dans un hub
			</p>
		{/if}
		{#if erreur}<p class="hb-error">{erreur}</p>{/if}
	</main>

	<IntentionBar bind:this={barre} bind:texte={demande} available={!!hubio} centre={boite} {note} onsend={envoyer} />
</div>

{#if appDroits}
	<AppRights
		app={appDroits}
		agentName={nom}
		onclose={() => (droitsDe = null)}
		onopen={(a) => goto(resolve('/app') + '?id=' + encodeURIComponent(a.id))}
		onchange={rafraichir}
	/>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		height: 100vh;
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: radial-gradient(56rem 28rem at 50% -10rem, rgb(142 150 255 / 0.1), transparent 70%);
	}
	.corps {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		align-items: center;
		padding: 3rem 2rem 8rem;
	}
	.recherche {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: min(36rem, 100%);
		height: 2.5rem;
		padding: 0 0.875rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	/* Une classe et non :focus-within, que Servo 0.8 ne connaît pas. */
	.recherche.focus {
		border-color: var(--hb-accent);
		box-shadow: var(--hb-focus-ring);
	}
	.recherche input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.recherche input::placeholder {
		color: var(--hb-text-3);
	}
	.recherche input:placeholder-shown::selection {
		background: transparent;
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, 7.5rem);
		justify-content: center;
		gap: 1.5rem 1rem;
		width: min(60rem, 100%);
		margin-top: 3rem;
	}
	.tuile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.25rem;
		width: 7.5rem;
		padding: 0.5rem 0.25rem;
		border-radius: var(--hb-radius-lg);
		background: transparent;
		color: var(--hb-text);
		text-decoration: none;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-move-1) var(--hb-ease-out);
	}
	.tuile:active {
		transform: scale(0.97);
		transition-duration: 60ms;
	}
	.tuile:hover,
	.tuile:focus-visible {
		background: var(--hb-surface);
		outline: none;
	}
	.icone {
		position: relative;
		display: inline-flex;
		margin-bottom: 0.5rem;
	}
	.icone-app {
		width: 4.5rem;
		height: 4.5rem;
		border-radius: 1.25rem;
		object-fit: cover;
	}
	.marque,
	.creer,
	.linux {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 4.5rem;
		height: 4.5rem;
		border-radius: 1.25rem;
	}
	/* Les pages du système : la marque de Hubio, le seul dégradé. */
	.marque {
		background: linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240));
	}
	.creer {
		border: 1px dashed var(--hb-line-strong);
	}
	/* Une app Linux : une tuile neutre, sans la marque de Hubio. */
	.linux {
		background: var(--hb-surface-strong);
		border: 1px solid var(--hb-line);
	}
	.vue-hub {
		position: absolute;
		right: -0.375rem;
		bottom: -0.375rem;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 999px;
		background: var(--hb-panel);
		border: 1px solid var(--hb-line-strong);
	}
	.vue-hub.statique {
		position: static;
	}
	.nom {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.3;
		text-align: center;
		max-height: 2.6em;
		overflow: hidden;
	}
	.sous {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.sous.attente {
		color: var(--hb-warn);
	}
	.legende {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-top: 2.5rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.vide {
		margin-top: 2rem;
	}
</style>
