<script lang="ts">
	// La galerie des apps (/apps), la seconde page d'entrée à côté des hubs
	// (maquette paradigmes/j1) : une grille d'icônes comme l'écran d'apps d'un
	// téléphone, pas un bureau (ni fenêtres, ni fichiers posés, ni barre des
	// tâches). Toucher une app l'ouvre seule, en plein écran (/app), avec sa
	// portée normale. Une pastille marque les apps qui savent aussi servir de
	// vue dans un hub (table [hub] de leur manifeste).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
		import { core, shell, type AppInfo, type NativeApp } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.js';
	import { memo } from '#lib/memo.js';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import AppRights from '#lib/components/home/AppRights.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import GamepadIcon from '@lucide/svelte/icons/gamepad-2';
	import BoxIcon from '@lucide/svelte/icons/box';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). `active` dit si elle est à l'écran.
	let { active = true }: { active?: boolean } = $props();

	// Au montage, les dernières données lues (memo, préchauffé au démarrage) :
	// la galerie s'affiche remplie dès le passage depuis les hubs.
	let apps: AppInfo[] = $state(memo.apps);
	/** Les apps Linux du système (Steam dans gamescope…), lancées par le compositeur. */
	let natives: NativeApp[] = $state(memo.natives);
	let launch = $state('');
	let filter = $state('');
	let searchActive = $state(false);
	let error = $state('');
	let rightsOf: string | null = $state(null);
	let note = $state('');

	const name = session.name;

	const rank = (a: AppInfo) => (a.origin === 'system' ? 0 : a.origin === 'user' ? 1 : 2);
	const stripAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();
	const visible = $derived(
		apps
			.filter((a) => !filter.trim() || stripAccents(a.name).includes(stripAccents(filter.trim())))
			.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name, 'en'))
	);
	const visibleNatives = $derived(
		natives.filter((a) => !filter.trim() || stripAccents(a.name).includes(stripAccents(filter.trim())))
	);
	const subtitle = (a: AppInfo) =>
		!a.approved ? 'to approve' : a.generated ? 'generated' : a.origin === 'external' ? 'external' : '';

	/** Les pages du système, en tuiles de la marque (le seul dégradé). */
	const system = [
		{ href: resolve('/agents/manage'), label: 'Agents', icon: BotIcon },
		{ href: resolve('/components'), label: 'Components', icon: BlocksIcon },
		{ href: resolve('/settings'), label: 'Settings', icon: SettingsIcon }
	];
	const systemVisible = $derived(
		system.filter((s) => !filter.trim() || stripAccents(s.label).includes(stripAccents(filter.trim())))
	);

	function open(a: AppInfo) {
		if (!a.approved) {
			rightsOf = a.id;
			return;
		}
		goto(resolve('/app') + '?id=' + encodeURIComponent(a.id));
	}

	async function openNative(a: NativeApp) {
		launch = a.id;
		note = '';
		try {
			await shell.launchNative(a.id);
		} catch (e) {
			note = (e as Error).message;
		} finally {
			// gamescope met quelques secondes à ouvrir sa fenêtre.
			setTimeout(() => (launch = ''), 4000);
		}
	}

	function create() {
		session.draft = 'Make me an app that ';
		setTimeout(() => session.focus(), 0);
	}

	async function refresh() {
		try {
			const a = await core.listApps();
			memo.apps = a;
			if (JSON.stringify(a) !== JSON.stringify(apps)) apps = a;
			error = '';
		} catch (e) {
			error = (e as Error).message;
		}
	}

	/** La boîte du contenu : la grille, où se centre la barre d'intention. */
	let grid: HTMLElement | undefined = $state();
	// Donnée à la session : la conversation est montée par le layout.
	let box: { x: number; width: number } | null = null;
	function measure() {
		if (!active) return;
		const r = grid?.getBoundingClientRect();
		if (r && r.width > 0 && (box?.x !== r.x || box?.width !== r.width)) session.center = box = { x: r.x, width: r.width };
	}

	$effect(() => {
		if (!active) return;
		box = null;
		shell
			.nativeApps()
			.then((n) => (natives = memo.natives = n))
			.catch(() => {});
		// Une app ouverte seule laissée devant (Ctrl+Alt+H ramène ici) : la galerie passe devant.
		shell.home().catch(() => {});
		refresh();
		measure();
		const polling = setInterval(() => {
			refresh();
			measure();
		}, 3000);
		window.addEventListener('resize', measure);
		return () => {
			clearInterval(polling);
			window.removeEventListener('resize', measure);
		};
	});

	const rightsApp = $derived(apps.find((a) => a.id === rightsOf));
	let number = 0;
	const n = () => ++number;
</script>

<div class="page">
	<main class="body">
		<div class="search" class:focus={searchActive}>
			<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
			<input
				bind:value={filter}
				placeholder="Search for an app"
				aria-label="Search for an app"
				autocomplete="off"
				onfocus={() => (searchActive = true)}
				onblur={() => (searchActive = false)}
			/>
		</div>

		<ul class="tile-grid" bind:this={grid}>
			{#each visible as a (a.id)}
				<li>
					<button class="tile" onclick={() => open(a)} title={a.id}>
						<span class="icon">
							{#if a.icon}
								<!-- Toujours un <img> : le SVG vient de l'app, il ne s'exécute pas. -->
								<img class="app-icon" src={a.icon} alt="" />
							{:else}
								<AppIcon id={a.id} kind="app" size="xl" />
							{/if}
							{#if a.hub}
								<span class="hub-view" title="Can also serve as a view in a hub">
									<LayersIcon class="size-3" color={ink.muted} data-n={n()} />
								</span>
							{/if}
						</span>
						<span class="name">{a.name}</span>
						{#if subtitle(a)}<span class={['sub', !a.approved && 'pending']}>{subtitle(a)}</span>{/if}
					</button>
				</li>
			{/each}
			{#each visibleNatives as a (a.id)}
				{@const Icon = a.category === 'games' ? GamepadIcon : BoxIcon}
				<li>
					<button class="tile" onclick={() => openNative(a)} title={a.description || a.id} disabled={launch === a.id}>
						<span class="icon"><span class="linux"><Icon class="size-8" color={ink.muted} strokeWidth={1.6} data-n={n()} /></span></span>
						<span class="name">{a.name}</span>
						<span class="sub">{launch === a.id ? 'opening…' : 'Linux app'}</span>
					</button>
				</li>
			{/each}
			{#each systemVisible as s (s.href)}
				{@const Icon = s.icon}
				<li>
					<a class="tile" href={s.href}>
						<span class="icon"><span class="mark"><Icon class="size-8" color="rgb(255, 255, 255)" strokeWidth={1.75} data-n={n()} /></span></span>
						<span class="name">{s.label}</span>
					</a>
				</li>
			{/each}
			{#if !filter.trim()}
				<li>
					<button class="tile" onclick={create}>
						<span class="icon"><span class="create"><PlusIcon class="size-7" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span></span>
						<span class="name">Create an app</span>
						<span class="sub">with Hubio</span>
					</button>
				</li>
			{/if}
		</ul>

		{#if visible.length === 0 && visibleNatives.length === 0 && systemVisible.length === 0}
			<p class="hb-hint empty">No app goes by that name.</p>
		{/if}
		{#if apps.some((a) => a.hub)}
			<p class="caption">
				<span class="hub-view is-static"><LayersIcon class="size-3" color={ink.muted} data-n={n()} /></span>
				can also serve as a view in a hub
			</p>
		{/if}
		{#if error || note || session.error}<p class="hb-error">{error || note || session.error}</p>{/if}
	</main>

</div>

{#if rightsApp}
	<AppRights
		app={rightsApp}
		agentName={name}
		onclose={() => (rightsOf = null)}
		onopen={(a) => goto(resolve('/app') + '?id=' + encodeURIComponent(a.id))}
		onchange={refresh}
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
		background-color: var(--hb-bg);
		background-image: radial-gradient(56rem 28rem at 50% -10rem, rgb(142 150 255 / 0.1), transparent 70%);
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		align-items: center;
		padding: 3rem 2rem 8rem;
	}
	.search {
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
	.search.focus {
		border-color: var(--hb-accent);
		box-shadow: var(--hb-focus-ring);
	}
	.search input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.search input::placeholder {
		color: var(--hb-text-3);
	}
	.search input:placeholder-shown::selection {
		background: transparent;
	}
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, 7.5rem);
		justify-content: center;
		gap: 1.5rem 1rem;
		width: min(60rem, 100%);
		margin-top: 3rem;
	}
	.tile {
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
	.tile:active {
		transform: scale(0.97);
		transition-duration: 60ms;
	}
	.tile:hover,
	.tile:focus-visible {
		background: var(--hb-surface);
		outline: none;
	}
	.icon {
		position: relative;
		display: inline-flex;
		margin-bottom: 0.5rem;
	}
	.app-icon {
		width: 4.5rem;
		height: 4.5rem;
		border-radius: 1.25rem;
		object-fit: cover;
	}
	.mark,
	.create,
	.linux {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 4.5rem;
		height: 4.5rem;
		border-radius: 1.25rem;
	}
	/* Les pages du système : la marque de Hubio, le seul dégradé. */
	.mark {
		background: linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240));
	}
	.create {
		border: 1px dashed var(--hb-line-strong);
	}
	/* Une app Linux : une tuile neutre, sans la marque de Hubio. */
	.linux {
		background: var(--hb-surface-strong);
		border: 1px solid var(--hb-line);
	}
	.hub-view {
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
	.hub-view.is-static {
		position: static;
	}
	.name {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.3;
		text-align: center;
		max-height: 2.6em;
		overflow: hidden;
	}
	.sub {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.sub.pending {
		color: var(--hb-warn);
	}
	.caption {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-top: 2.5rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.empty {
		margin-top: 2rem;
	}
</style>
