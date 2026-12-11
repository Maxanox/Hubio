<script lang="ts">
	// Home, la page d'ouverture : la vue d'ensemble de tout l'OS, vivante.
	// Une mosaïque de blocs alignés sur une grille : ce qui avance (avec son
	// « n/N »), de quoi reprendre en un clic (hubs, apps, outils, le jeu en
	// cours), et à droite la carte des threads, fixe. Pas de conversation ici :
	// on parle à Hubio par le panneau flottant.
	//
	// Premier lot : l'arrangement par défaut, lu sur les données du cœur et du
	// shell. Viendront ensuite le mode « Modifier le Home », l'arrangement par
	// Hubio (avec le brief) et les vues Home des apps transversales.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { core, shell, type Game, type RecentUse, type Resolution, type Task, type WindowInfo } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { hubs as hubsApi, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';
	import { ink } from '#lib/palette.js';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import HubIcon from '#lib/components/hub/HubIcon.svelte';
	import ThreadsCard from '#lib/components/home/ThreadsCard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import { n } from '#lib/components/hub/Block.svelte';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import GamepadIcon from '@lucide/svelte/icons/gamepad-2';
	import CheckIcon from '@lucide/svelte/icons/check';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). Cachée, elle ne sonde rien.
	let { active = true }: { active?: boolean } = $props();

	const now = $derived(session.now);
	const tasks = $derived(session.tasks);
	const pending = $derived(session.pending);
	const threads = $derived(session.threads);

	let recents: RecentUse[] = $state([]);
	let hubs: HubSummary[] = $state(memo.hubs);
	let windows: WindowInfo[] = $state(memo.windows);
	let jeux: Game[] = $state(memo.steam?.games ?? []);
	let ouvert: number | null = $state(null);
	let erreur = $state('');
	let lancement = $state(false);

	const salutation = $derived(
		now.getHours() < 5 || now.getHours() >= 18 ? 'Good evening' : now.getHours() < 12 ? 'Good morning' : 'Hello'
	);

	// ---- Les outils du système (pages de l'OS) ----
	const OUTILS: Record<string, { nom: string; route: '/settings' | '/agents' | '/components'; icone: typeof SettingsIcon }> = {
		settings: { nom: 'Settings', route: '/settings', icone: SettingsIcon },
		agents: { nom: 'Agents', route: '/agents', icone: BotIcon },
		components: { nom: 'Components', route: '/components', icone: BlocksIcon }
	};

	const nomApp = (id: string) =>
		memo.apps.find((a) => a.id === id)?.name ?? memo.natives.find((a) => a.id === id)?.name ?? id;
	const hubDe = (id?: string) => hubs.find((h) => h.id === id);
	const ouverte = (u: RecentUse) =>
		windows.some((w) => !w.home && (u.kind === 'native' ? w.guest && w.app_id === u.id : !w.guest && w.app_id === u.id));

	/** Ce qui existe encore (une app désinstallée ne revient pas). */
	const connus = $derived(
		recents.filter((u) =>
			u.kind === 'hub'
				? !!hubDe(u.id)
				: u.kind === 'tool'
					? !!OUTILS[u.id]
					: u.kind === 'app'
						? memo.apps.some((a) => a.id === u.id)
						: memo.natives.some((a) => a.id === u.id)
		)
	);
	/** « Pick up » : les derniers hubs et apps ouverts. */
	const reprendre = $derived(connus.filter((u) => u.kind !== 'tool').slice(0, 4));
	/** Apps et outils récents, en icônes. */
	const icones = $derived(connus.filter((u) => u.kind !== 'hub').slice(0, 8));

	/** Le jeu en cours : le dernier lancé dans Steam. */
	const jeu = $derived(jeux.filter((g) => g.last_played > 0).sort((a, b) => b.last_played - a.last_played)[0]);

	/** Les hubs, du dernier ouvert au plus ancien. */
	const hubsTries = $derived.by(() => {
		const rang = (h: HubSummary) => {
			const u = recents.find((r) => r.kind === 'hub' && r.id === h.id);
			return u ? u.at_ms : h.updated_ms;
		};
		return [...hubs].sort((a, b) => rang(b) - rang(a)).slice(0, 4);
	});

	// ---- La vue d'ensemble : ce qui attend, ce qui avance ----
	const attendent = $derived(threads.filter((t) => t.state === 'suspended' && t.suspended !== 'paused'));
	const avancent = $derived(threads.filter((t) => t.state === 'running').slice(0, 4));
	const finis = $derived(threads.filter((t) => t.state === 'done').length);
	const titre = $derived(
		attendent.length === 1
			? 'One thread is waiting for you.'
			: attendent.length > 1
				? `${attendent.length} threads are waiting for you.`
				: avancent.length > 0
					? 'Your agents are on it.'
					: 'All quiet.'
	);
	const sousTitre = $derived(
		attendent.length > 0
			? avancent.length > 0
				? 'Everything else is on track.'
				: 'Nothing else is running.'
			: avancent.length > 0
				? `${avancent.length} ${avancent.length === 1 ? 'thread' : 'threads'} working.`
				: 'Ask Hubio for something to get started.'
	);
	function avancement(t: Task): [number, number] | null {
		const items = t.todo;
		if (!items || items.length === 0) return null;
		return [items.filter((i) => i.status === 'done').length, items.length];
	}

	// ---- Temps ----
	function ilYa(ms: number): string {
		const s = Math.max(0, Math.round((now.getTime() - ms) / 1000));
		if (s < 90) return 'just now';
		const m = Math.round(s / 60);
		if (m < 60) return `${m} min ago`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h ago`;
		const j = Math.round(h / 24);
		return j === 1 ? 'yesterday' : `${j} days ago`;
	}
	const duree = (min: number) => (min < 60 ? `${min} min` : `${Math.round(min / 60)} h`);

	// ---- Actions ----
	function ouvrir(u: RecentUse) {
		if (u.kind === 'hub') return void goto(resolve('/hub') + '?id=' + encodeURIComponent(u.id));
		if (u.kind === 'app') return void goto(resolve('/app') + '?id=' + encodeURIComponent(u.id));
		if (u.kind === 'tool') return void goto(resolve(OUTILS[u.id].route));
		shell.launchNative(u.id).catch((e) => (erreur = (e as Error).message));
	}
	async function jouer(g: Game) {
		if (lancement) return;
		lancement = true;
		try {
			await shell.launchGame(g.id);
		} catch (e) {
			erreur = (e as Error).message;
		}
		setTimeout(() => (lancement = false), 5000);
	}
	async function resoudre(request: number, decision: Resolution) {
		await session.resoudre(request, decision);
	}
	function revoir() {
		const t = attendent[0];
		if (t) ouvert = t.id;
	}

	// ---- Sondage (seulement à l'écran) ----
	const vu: Record<string, string> = {};
	function change(cle: string, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === vu[cle]) return false;
		vu[cle] = json;
		return true;
	}
	async function sonder() {
		const [r, h, w] = await Promise.all([
			core.recentUses(24).catch(() => recents),
			hubsApi.list().catch(() => hubs),
			shell.windows().catch(() => ({ available: false, windows }))
		]);
		if (change('recents', r)) recents = r;
		if (change('hubs', h)) hubs = memo.hubs = h;
		if (change('windows', w.windows)) windows = memo.windows = w.windows;
	}
	async function sonderJeux() {
		try {
			const s = await shell.games();
			memo.steam = s;
			if (change('jeux', s.games)) jeux = s.games;
		} catch {
			// Hors du shell, ou Steam jamais lancé : pas de jeu en cours.
		}
	}
	$effect(() => {
		if (!active) return;
		sonder();
		sonderJeux();
		const a = setInterval(sonder, 3000);
		const b = setInterval(sonderJeux, 30000);
		return () => {
			clearInterval(a);
			clearInterval(b);
		};
	});

	const tacheOuverte = $derived(tasks.find((t) => t.id === ouvert));
	const art = (g: Game) =>
		g.art.includes('header') ? shell.gameArt(g.id, 'header') : g.art.includes('hero') ? shell.gameArt(g.id, 'hero') : null;
</script>

<div class="home">
	<header class="tete">
		<h1>{salutation}</h1>
		{#if erreur || session.erreur}<p class="erreur">{erreur || session.erreur}</p>{/if}
	</header>

	<div class="grille">
		<!-- Vue d'ensemble : ce qui attend, ce qui avance. -->
		<section class="bloc apercu">
			<h2 class="etiquette">Today</h2>
			<p class="titre">{titre}<br /><span class="sous">{sousTitre}</span></p>
			{#if attendent.length + avancent.length > 0}
				<ul class="points">
					{#each attendent.slice(0, 2) as t (t.id)}
						<li>
							<button onclick={() => (ouvert = t.id)}>
								<span class="puce attente"></span>
								<span class="texte">{t.description}</span>
								<span class="nN attente">waiting for you</span>
							</button>
						</li>
					{/each}
					{#each avancent as t (t.id)}
						{@const a = avancement(t)}
						<li>
							<button onclick={() => (ouvert = t.id)}>
								<span class="puce"></span>
								<span class="texte">{t.description}</span>
								{#if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>{:else}<span class="nN">working</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
			<footer class="pied">
				{#if attendent.length > 0}
					<button class="hb-btn primary" onclick={revoir}>Review</button>
				{/if}
				<span class="discret">
					{#if finis > 0}<CheckIcon class="size-3.5" color={ink.ok} data-n={n()} /> {finis} done{/if}
				</span>
			</footer>
		</section>

		<!-- Reprendre : les derniers hubs et apps ouverts. -->
		<section class="bloc reprendre">
			<h2 class="etiquette">Pick up</h2>
			{#if reprendre.length === 0}
				<p class="vide">The hubs and apps you open will show up here.</p>
			{:else}
				<ul class="lignes">
					{#each reprendre as u (u.kind + u.id)}
						<li>
							<button onclick={() => ouvrir(u)}>
								{#if u.kind === 'hub'}
									<HubIcon id={u.id} name={hubDe(u.id)?.name ?? u.id} size="sm" />
									<span class="texte">{hubDe(u.id)?.name}</span>
								{:else}
									<AppIcon id={u.id} kind="app" size="xs" />
									<span class="texte">{nomApp(u.id)}</span>
								{/if}
								{#if ouverte(u)}<span class="vivant">open</span>{:else}<span class="quand">{ilYa(u.at_ms)}</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<!-- Apps et outils récents. -->
		<section class="bloc icones">
			<header class="entete">
				<h2 class="etiquette">Recent apps and tools</h2>
				<a class="tout" href={resolve('/apps')}>All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} /></a>
			</header>
			{#if icones.length === 0}
				<p class="vide">Nothing opened yet.</p>
			{:else}
				<div class="tuiles">
					{#each icones as u (u.kind + u.id)}
						<button class="tuile" onclick={() => ouvrir(u)} title={u.kind === 'tool' ? OUTILS[u.id].nom : nomApp(u.id)}>
							<span class="icone">
								{#if u.kind === 'tool'}
									{@const Icone = OUTILS[u.id].icone}
									<span class="outil"><Icone class="size-5" color={ink.muted} data-n={n()} /></span>
								{:else}
									<AppIcon id={u.id} kind="app" size="lg" />
								{/if}
								{#if ouverte(u)}<i class="ouverte"></i>{/if}
							</span>
							<span class="nom">{u.kind === 'tool' ? OUTILS[u.id].nom : nomApp(u.id)}</span>
						</button>
					{/each}
				</div>
			{/if}
		</section>

		<!-- Le jeu en cours, à reprendre en un clic. -->
		{#if jeu}
			{@const image = art(jeu)}
			<section class="bloc jeu">
				<header class="entete">
					<h2 class="etiquette"><GamepadIcon class="size-3.5" color={ink.muted} data-n={n()} /> Games</h2>
					<span class="quand">{ilYa(jeu.last_played * 1000)}</span>
				</header>
				<div class="affiche">
					{#if image}<img src={image} alt="" />{:else}<span class="sans-image">{jeu.name}</span>{/if}
				</div>
				<p class="nom-jeu">{jeu.name}</p>
				<p class="sous">{jeu.minutes > 0 ? `${duree(jeu.minutes)} played` : 'Not played yet'}</p>
				<footer class="pied">
					<button class="hb-btn primary" disabled={!jeu.installed || lancement} onclick={() => jouer(jeu)}>
						<PlayIcon class="size-3.5" color={ink.onLight} data-n={n()} />
						{lancement ? 'Starting…' : jeu.installed ? 'Play' : 'Installing'}
					</button>
					<a class="discret" href={resolve('/games')}>Library</a>
				</footer>
			</section>
		{/if}

		<!-- Les hubs, avec leurs threads faits sur le total. -->
		<section class="bloc hubs">
			<header class="entete">
				<h2 class="etiquette">Hubs</h2>
				<a class="tout" href={resolve('/hubs')}>All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} /></a>
			</header>
			{#if hubsTries.length === 0}
				<p class="vide">No hubs yet.</p>
			{:else}
				<ul class="lignes">
					{#each hubsTries as h (h.id)}
						<li>
							<a href={resolve('/hub') + '?id=' + encodeURIComponent(h.id)}>
								<HubIcon id={h.id} name={h.name} size="sm" />
								<span class="texte">{h.name}</span>
								{#if h.tasks > 0}
									<span class="nN" title="Threads done"><b>{h.tasks - h.live_tasks}</b>/{h.tasks}</span>
								{/if}
							</a>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<!-- La dernière app ouverte, en grand. -->
		{#if icones.find((u) => u.kind !== 'tool')}
			{@const u = icones.find((u) => u.kind !== 'tool')!}
			<section class="bloc derniere">
				<header class="entete">
					<h2 class="etiquette">Continue</h2>
					{#if ouverte(u)}<span class="vivant">open</span>{:else}<span class="quand">{ilYa(u.at_ms)}</span>{/if}
				</header>
				<div class="grande">
					<AppIcon id={u.id} kind="app" size="xl" />
				</div>
				<p class="nom-jeu">{nomApp(u.id)}</p>
				<p class="sous">Opened {u.count} {u.count === 1 ? 'time' : 'times'}</p>
				<footer class="pied">
					<button class="hb-btn" onclick={() => ouvrir(u)}>
						<ArrowRightIcon class="size-3.5" color={ink.text} data-n={n()} /> Resume
					</button>
				</footer>
			</section>
		{/if}

		<div class="threads">
			<ThreadsCard
				{threads}
				{pending}
				hubName={(id) => hubDe(id)?.name}
				onopen={(id) => (ouvert = id)}
				onresolve={resoudre}
				onall={() => goto(resolve('/agents'))}
			/>
		</div>
	</div>
</div>

{#if tacheOuverte}
	<ThreadDetail
		task={tacheOuverte}
		{pending}
		agentName={session.nom}
		onclose={() => (ouvert = null)}
		onchange={() => session.rafraichir()}
	/>
{/if}

<style>
	.home {
		box-sizing: border-box;
		height: 100%;
		overflow-y: auto;
		/* La barre système (layout) est posée par-dessus le haut de la page ;
		   en bas, la place de la barre de Hubio. */
		padding: calc(var(--hb-topbar) + 1.75rem) 2rem 6.5rem;
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: radial-gradient(56rem 28rem at 30% -8rem, rgb(142 150 255 / 0.13), transparent 70%);
	}
	.tete {
		display: flex;
		align-items: baseline;
		gap: 1rem;
		max-width: 96rem;
		margin: 0 auto 1.25rem;
	}
	h1 {
		margin: 0;
		font-size: 1.6rem;
		font-weight: 600;
		letter-spacing: -0.02em;
	}
	.erreur {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}

	/* Douze colonnes : les blocs sur les neuf premières, la carte des threads
	   sur les trois dernières, du haut en bas. */
	.grille {
		display: grid;
		grid-template-columns: repeat(12, minmax(0, 1fr));
		grid-auto-rows: minmax(11.5rem, auto);
		gap: 0.9rem;
		max-width: 96rem;
		margin: 0 auto;
	}
	.apercu {
		grid-column: 1 / span 5;
		grid-row: 1 / span 2;
	}
	.reprendre {
		grid-column: 6 / span 4;
		grid-row: 1;
	}
	.icones {
		grid-column: 6 / span 4;
		grid-row: 2;
	}
	.jeu,
	.hubs,
	.derniere {
		grid-column: span 3;
		grid-row: 3;
	}
	.threads {
		grid-column: 10 / span 3;
		grid-row: 1 / span 3;
		display: flex;
		flex-direction: column;
		min-height: 0;
	}
	.threads > :global(*) {
		flex: 1;
	}

	.bloc {
		display: flex;
		flex-direction: column;
		gap: 0.6rem;
		min-width: 0;
		padding: 1.1rem 1.2rem;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.entete {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.etiquette {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.entete .etiquette {
		flex: 1;
	}
	.tout {
		display: inline-flex;
		align-items: center;
		gap: 0.15rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.tout:hover {
		color: var(--hb-text-2);
	}
	.vide,
	.sous,
	.quand,
	.discret {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.discret {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		margin-left: auto;
	}
	.vivant {
		font-size: var(--hb-text-sm);
		color: var(--hb-ok);
	}
	.pied {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		margin-top: auto;
	}

	/* Vue d'ensemble */
	.apercu {
		gap: 1rem;
		background: linear-gradient(160deg, rgb(142 150 255 / 0.08), transparent 55%), var(--hb-panel);
		border-color: rgb(142 150 255 / 0.2);
	}
	.titre {
		margin: 0.25rem 0 0;
		font-size: 1.65rem;
		font-weight: 600;
		line-height: 1.2;
		letter-spacing: -0.02em;
	}
	.titre .sous {
		font-size: inherit;
		color: var(--hb-text-2);
	}
	.points {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.points li + li {
		border-top: 1px solid var(--hb-line);
	}
	.points button {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		width: 100%;
		padding: 0.6rem 0;
		text-align: left;
	}
	.puce {
		flex: none;
		width: 0.35rem;
		height: 0.35rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.puce.attente {
		background: var(--hb-warn);
	}

	.texte {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text);
	}
	.nN {
		flex: none;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.nN b {
		font-weight: 600;
		color: var(--hb-text);
	}
	.nN.attente {
		color: var(--hb-warn);
	}

	/* Lignes (Pick up, Hubs) */
	.lignes {
		display: flex;
		flex-direction: column;
		gap: 0.15rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.lignes button,
	.lignes a {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		width: 100%;
		padding: 0.45rem 0.5rem;
		margin: 0 -0.5rem;
		box-sizing: content-box;
		border-radius: 0.6rem;
		text-align: left;
	}
	.lignes button:hover,
	.lignes a:hover {
		background: var(--hb-surface);
	}

	/* Tuiles d'apps */
	.tuiles {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 0.6rem 0.4rem;
	}
	.tuile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		padding: 0.4rem 0.2rem;
		border-radius: 0.75rem;
	}
	.tuile:hover {
		background: var(--hb-surface);
	}
	.icone {
		position: relative;
		display: grid;
	}
	.outil {
		display: grid;
		place-items: center;
		width: 3rem;
		height: 3rem;
		box-sizing: border-box;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface-strong);
	}
	.ouverte {
		position: absolute;
		top: -0.15rem;
		right: -0.15rem;
		width: 0.55rem;
		height: 0.55rem;
		border-radius: 50%;
		background: var(--hb-ok);
		box-shadow: 0 0 0 2px var(--hb-panel);
	}
	.tuile .nom {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}

	/* Jeu en cours, dernière app */
	.affiche,
	.grande {
		display: grid;
		place-items: center;
		height: 7.5rem;
		overflow: hidden;
		border-radius: 0.75rem;
		background: var(--hb-surface);
	}
	.affiche img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.sans-image {
		padding: 0 1rem;
		font-weight: 600;
		color: var(--hb-text-2);
		text-align: center;
	}
	.nom-jeu {
		margin: 0.2rem 0 -0.4rem;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* Fenêtre étroite : une colonne. */
	@media (max-width: 1000px) {
		.grille {
			grid-template-columns: minmax(0, 1fr);
		}
		.grille > * {
			grid-column: 1 !important;
			grid-row: auto !important;
		}
	}
</style>
