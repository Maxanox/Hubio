<script lang="ts">
	// Home, la page d'ouverture : la vue d'ensemble de tout l'OS, vivante.
	// Une mosaïque de blocs alignés sur une grille : ce qui avance (avec son
	// « n/N »), de quoi reprendre en un clic (hubs, apps, outils, le jeu en
	// cours), et à droite la carte des threads, fixe. Pas de conversation ici :
	// on parle à Hubio par le panneau flottant.
	//
	// L'arrangement est gardé par le cœur (docs/home.md). L'utilisateur le
	// modifie (Edit Home) ; Hubio l'arrange de lui-même quand la journée
	// change ou qu'un thread attend ou finit, et écrit le brief du bloc
	// Today. Chaque arrangement de Hubio s'annonce en haut, avec Undo, Keep
	// et Don't do this again ; « Arranged by Hubio » ouvre ses réglages.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { core, shell, type Game, type HomeAction, type HomeBlock, type HomeBlockSize, type HomeBriefPoint, type HomeLayout, type HomeSettings, type RecentUse, type Resolution, type Task, type WindowInfo } from '#lib';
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
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import PinIcon from '@lucide/svelte/icons/pin';
	import EyeOffIcon from '@lucide/svelte/icons/eye-off';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LockIcon from '@lucide/svelte/icons/lock';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import Undo2Icon from '@lucide/svelte/icons/undo-2';
	import Toggle from '#lib/components/home/Toggle.svelte';
	import Widget from '#lib/components/widget/Widget.svelte';
	import { enBriques } from '#lib/components/widget/widget.js';
	import { threadTitle } from '#lib/thread-list.js';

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

	// ---- L'arrangement : quels blocs, dans quel ordre, de quelle taille ----
	// S : 3 colonnes sur 1 rang ; M : 6 sur 1 ; L : 6 sur 2 (sur les 9
	// colonnes de gauche, la carte des threads tenant les 3 de droite).
	const GENRES: Record<string, { nom: string; quoi: string; tailles: HomeBlockSize[] }> = {
		today: { nom: 'Today', quoi: 'What waits for you, what moves forward', tailles: ['M', 'L'] },
		pickup: { nom: 'Pick up', quoi: 'The hubs and apps you opened last', tailles: ['S', 'M'] },
		recent: { nom: 'Recent apps and tools', quoi: 'Icons, one click away', tailles: ['S', 'M'] },
		game: { nom: 'Game in progress', quoi: 'The game you played last, with Play', tailles: ['S', 'M'] },
		hubs: { nom: 'Hubs', quoi: 'Your hubs and their threads done', tailles: ['S', 'M'] },
		continue: { nom: 'Continue', quoi: 'The last app you opened, in big', tailles: ['S', 'M'] }
	};
	const DEFAUT: HomeBlock[] = [
		{ kind: 'today', size: 'L' },
		{ kind: 'pickup', size: 'S' },
		{ kind: 'recent', size: 'S' },
		{ kind: 'game', size: 'S' },
		{ kind: 'hubs', size: 'S' },
		{ kind: 'continue', size: 'S' }
	];
	/** L'arrangement enregistré (null : celui par défaut). */
	let enregistre: HomeBlock[] | null = $state(null);
	/** Tout ce que le cœur garde du Home : réglages, brief, dernier changement de Hubio. */
	let home = $state<HomeLayout | null>(null);
	/** Le menu « Arranged by Hubio » est ouvert. */
	let reglages = $state(false);
	function recevoir(h: HomeLayout) {
		home = h;
		enregistre = h.blocks ?? null;
	}
	let edition = $state(false);
	/** Les widgets des apps (blocs `widget:<app>`), que le cœur donne avec le Home. */
	const widgets = $derived(home?.widgets ?? []);
	/** Tous les genres : les fixes, puis un par widget d'app (toutes les tailles). */
	const genres = $derived<Record<string, { nom: string; quoi: string; tailles: HomeBlockSize[] }>>({
		...GENRES,
		...Object.fromEntries(widgets.map((w) => [w.kind, { nom: w.name, quoi: w.app ? w.label : `Made by Hubio: ${w.request ?? w.name}`, tailles: ['S', 'M', 'L'] as HomeBlockSize[] }]))
	});
	const widgetDe = (kind: string) => widgets.find((w) => w.kind === kind);
	const blocs = $derived((enregistre ?? DEFAUT).filter((b) => genres[b.kind]));
	const absents = $derived(Object.keys(genres).filter((k) => !blocs.some((b) => b.kind === k)));

	async function enregistrer(liste: HomeBlock[] | null) {
		const avant = enregistre;
		enregistre = liste;
		try {
			recevoir(await core.setHomeLayout(liste));
		} catch (e) {
			enregistre = avant;
			erreur = (e as Error).message;
		}
	}
	const copie = () => blocs.map((b) => ({ ...b }));
	function deplacer(i: number, sens: -1 | 1) {
		const l = copie();
		[l[i], l[i + sens]] = [l[i + sens], l[i]];
		enregistrer(l);
	}
	function redimensionner(i: number, taille: HomeBlockSize) {
		const l = copie();
		l[i].size = taille;
		enregistrer(l);
	}
	function epingler(i: number) {
		const l = copie();
		l[i].pinned = !l[i].pinned;
		enregistrer(l);
	}
	function masquer(i: number) {
		const l = copie();
		l.splice(i, 1);
		enregistrer(l);
	}
	function ajouter(kind: string) {
		enregistrer([...copie(), { kind, size: genres[kind].tailles[0] }]);
	}
	function reinitialiser() {
		enregistrer(null);
	}

	// ---- Les outils du système (pages de l'OS) ----
	const OUTILS: Record<string, { nom: string; route: '/settings' | '/agents/manage' | '/components'; icone: typeof SettingsIcon }> = {
		settings: { nom: 'Settings', route: '/settings', icone: SettingsIcon },
		agents: { nom: 'Agents', route: '/agents/manage', icone: BotIcon },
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

	/** La dernière app ouverte (pas un outil). */
	const derniere = $derived(icones.find((u) => u.kind !== 'tool'));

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

	// ---- Le brief de Hubio, et ce qu'il fait du Home ----
	const reglage = $derived(home?.settings);
	/** Le brief s'affiche tant que Hubio a le droit de l'écrire. */
	const brief = $derived(home?.brief && (home.brief.asked || (reglage?.arrange && reglage.brief)) ? home.brief : undefined);
	const MOMENTS: Record<string, string> = { morning: 'Morning', afternoon: 'Afternoon', evening: 'Evening', night: 'Night' };
	const nomBrief = $derived(brief ? `${MOMENTS[brief.moment] ?? 'Your'} brief` : 'Today');
	/** Le thread dont parle un point, au dernier état connu. */
	const threadDe = (p: HomeBriefPoint) =>
		p.thread === undefined ? undefined : threads.find((t) => (t.follows ?? t.id) === p.thread);
	const enAttente = (t?: Task) => !!t && (session.attendent.has(t.id) || (t.state === 'suspended' && t.suspended !== 'paused'));
	/** Un point attend l'utilisateur : d'après l'état en direct de son thread s'il en a un. */
	const attendPoint = (p: HomeBriefPoint) => {
		const t = threadDe(p);
		return t ? enAttente(t) : !!p.waiting && p.thread === undefined;
	};
	const briefAttend = $derived(brief?.points.some(attendPoint) ?? false);
	/** Hubio passe sur le Home en ce moment. */
	const arrange = $derived(!!home?.last_run && !['done', 'failed', 'cancelled'].includes(home.last_run.state));
	const heure = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
	const NOMS = $derived(Object.fromEntries(Object.entries(genres).map(([k, g]) => [k, g.nom])));

	async function repondre(action: HomeAction) {
		try {
			recevoir(await core.homeRespond(action));
		} catch (e) {
			erreur = (e as Error).message;
		}
	}
	async function regler(r: Partial<HomeSettings> & { clear_hands_off?: boolean }) {
		try {
			recevoir(await core.setHomeSettings(r));
		} catch (e) {
			erreur = (e as Error).message;
		}
	}
	function revoirBrief() {
		const p = brief?.points.find(attendPoint);
		const t = p ? threadDe(p) : undefined;
		if (t) ouvert = t.id;
		else revoir();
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
		if (u.kind === 'tool' && u.id === 'settings') return session.ouvrirReglages();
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
		const [r, h, w, l] = await Promise.all([
			core.recentUses(24).catch(() => recents),
			hubsApi.list().catch(() => hubs),
			shell.windows().catch(() => ({ available: false, windows })),
			core.getHomeLayout().catch(() => null)
		]);
		// Hubio a pu arranger le Home ou réécrire le brief entre-temps.
		if (l && !edition && change('home', l)) recevoir(l);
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

<!-- Le contenu de chaque genre de bloc ; la grille les pose dans l'ordre de
     l'arrangement (le sien, sinon celui par défaut). -->
{#snippet today()}
		{#if brief}
			<header class="entete">
				<h2 class="etiquette"><span class="marque"><SparklesIcon class="size-3" color={ink.accent} data-n={n()} /></span> {nomBrief}</h2>
				<span class="par-hubio">Written by Hubio</span>
			</header>
			<p class="titre">{brief.headline}{#if brief.subline}<br /><span class="sous">{brief.subline}</span>{/if}</p>
			{#if brief.points.length > 0}
				<ul class="points">
					{#each brief.points as p, i (i)}
						{@const t = threadDe(p)}
						{@const a = t ? avancement(t) : null}
						{@const attend = attendPoint(p)}
						<li>
							<button disabled={!t} onclick={() => t && (ouvert = t.id)}>
								<span class={['puce', attend && 'attente']}></span>
								<span class="texte">{p.text}</span>
								{#if t && attend}<span class="nN attente">waiting for you</span>
								{:else if t && t.state === 'done'}<span class="nN"><CheckIcon class="size-3.5" color={ink.ok} data-n={n()} /> done</span>
								{:else if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
			<footer class="pied">
				{#if briefAttend}<button class="hb-btn primary" onclick={revoirBrief}>Review</button>{/if}
				<button class="hb-btn quiet" title="Put back the previous brief" onclick={() => repondre('undo_brief')}>
					<Undo2Icon class="size-3.5" color={ink.muted} data-n={n()} /> Undo
				</button>
				<span class="discret">Updated {heure(brief.updated_ms)}</span>
			</footer>
		{:else}
			<h2 class="etiquette">Today</h2>
			<p class="titre">{titre}<br /><span class="sous">{sousTitre}</span></p>
			{#if attendent.length + avancent.length > 0}
				<ul class="points">
					{#each attendent.slice(0, 2) as t (t.id)}
						<li>
							<button onclick={() => (ouvert = t.id)}>
								<span class="puce attente"></span>
								<span class="texte">{threadTitle(t)}</span>
								<span class="nN attente">waiting for you</span>
							</button>
						</li>
					{/each}
					{#each avancent as t (t.id)}
						{@const a = avancement(t)}
						<li>
							<button onclick={() => (ouvert = t.id)}>
								<span class="puce"></span>
								<span class="texte">{threadTitle(t)}</span>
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
		{/if}
{/snippet}

{#snippet pickup()}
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
{/snippet}

{#snippet recent()}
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
{/snippet}

{#snippet game()}
		{#if !jeu}
				<header class="entete">
					<h2 class="etiquette"><GamepadIcon class="size-3.5" color={ink.muted} data-n={n()} /> Games</h2>
				</header>
				<p class="vide">The game you played last will be here, ready to resume.</p>
				<footer class="pied"><a class="hb-btn" href={resolve('/games')}>Open Games</a></footer>
		{:else}
			{@const image = art(jeu)}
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
		{/if}
{/snippet}

{#snippet hubsBloc()}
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
{/snippet}

{#snippet continuer()}
		{#if !derniere}
				<header class="entete"><h2 class="etiquette">Continue</h2></header>
				<p class="vide">The last app you opened will be here.</p>
		{:else}
			{@const u = derniere}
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
		{/if}
{/snippet}

<svelte:window onkeydown={(e) => e.key === 'Escape' && reglages && (reglages = false)} />

<div class="home">
	<header class="tete">
		<h1>{salutation}</h1>
		{#if erreur || session.erreur}<p class="erreur">{erreur || session.erreur}</p>{/if}
		<span class="espace"></span>
		{#if edition}
			<span class="aide">Move blocks with the arrows. Pinned blocks stay put when Hubio arranges.</span>
			<button class="hb-btn quiet" onclick={reinitialiser}>
				<RotateCcwIcon class="size-3.5" color={ink.muted} data-n={n()} /> Reset to default
			</button>
			<button class="hb-btn primary" onclick={() => (edition = false)}>Done</button>
		{:else}
			{#if home?.change}
				{@const c = home.change}
				<div class="annonce">
					<span class="marque grande-marque"><SparklesIcon class="size-4" color={ink.accent} data-n={n()} /></span>
					<span class="dit">
						<span class="l1"><b>{c.summary.replace(/\.$/, '')}.</b>{#if c.reason}{' '}{c.reason.replace(/\.$/, '')}.{/if}</span>
						<span class="l2">{[...c.details, ...(c.pinned_untouched > 0 ? [`${c.pinned_untouched} pinned ${c.pinned_untouched === 1 ? 'block' : 'blocks'} untouched`] : [])].join(' · ')}</span>
					</span>
					<button class="hb-btn" onclick={() => repondre('undo')}><Undo2Icon class="size-3.5" color={ink.text} data-n={n()} /> Undo</button>
					<button class="hb-btn primary" onclick={() => repondre('keep')}>Keep</button>
					{#if !c.asked}
						<button class="non" title="Undo, and Hubio won't touch these blocks on its own again" onclick={() => repondre('stop')}>Don't do this again</button>
					{/if}
				</div>
			{/if}
			<span class="ancre">
				<button class={['par', reglage?.arrange && 'actif']} onclick={() => (reglages = !reglages)}>
					{#if reglage?.arrange}
						<SparklesIcon class="size-3.5" color={ink.accent} data-n={n()} />
						{arrange ? 'Hubio is arranging…' : home?.arranged_by === 'hubio' ? 'Arranged by Hubio' : 'Hubio arranges'}
					{:else}
						Arranged by me
					{/if}
					<ChevronDownIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
				{#if reglages && reglage}
					<button class="voile" aria-label="Close" onclick={() => (reglages = false)}></button>
					<div class="menu" role="dialog" aria-label="Let Hubio arrange my Home">
						<div class="ligne tete-menu">
							<span class="x"><b>Let Hubio arrange my Home</b><small>It keeps what matters now near the top.</small></span>
							<Toggle label="Let Hubio arrange my Home" on={reglage.arrange} onchange={(v) => regler({ arrange: v })} />
						</div>
						<p class="groupe">Hubio may</p>
						<div class="ligne"><span class="x">Move and resize blocks</span><Toggle label="Move and resize blocks" disabled={!reglage.arrange} on={reglage.move} onchange={(v) => regler({ move: v })} /></div>
						<div class="ligne"><span class="x">Add and hide blocks</span><Toggle label="Add and hide blocks" disabled={!reglage.arrange} on={reglage.add_hide} onchange={(v) => regler({ add_hide: v })} /></div>
						<div class="ligne"><span class="x">Write the brief</span><Toggle label="Write the brief" disabled={!reglage.arrange} on={reglage.brief} onchange={(v) => regler({ brief: v })} /></div>
						<p class="note"><PinIcon class="size-3.5" color={ink.accent} data-n={n()} /> Pinned blocks never move. Hubio's last change can always be undone.</p>
						{#if home?.hands_off?.length}
							<div class="ligne">
								<span class="x">Left alone<small>{home.hands_off.map((k) => NOMS[k] ?? k).join(', ')}</small></span>
								<button class="hb-btn quiet" onclick={() => regler({ clear_hands_off: true })}>Give back</button>
							</div>
						{/if}
						<p class="groupe">How often</p>
						<div class="ligne"><span class="x">When your day changes<small>Morning, afternoon, evening, and when a thread waits or finishes</small></span></div>
						<div class="ligne eteinte"><span class="x">Use my habits<small>e.g. games on Friday evening</small></span><span class="bientot">Coming with memory</span></div>
						<div class="pied-menu">
							<button class="hb-btn" disabled={arrange || !reglage.arrange} onclick={() => repondre('refresh')}>
								<SparklesIcon class="size-3.5" color={ink.accent} data-n={n()} /> {arrange ? 'Arranging…' : 'Arrange now'}
							</button>
							{#if home?.schedule?.last_run_ms}<span class="discret">Last {heure(home.schedule.last_run_ms)}</span>{/if}
							<button class="hb-btn quiet" onclick={() => ((reglages = false), (edition = true))}>
								<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} /> Edit Home
							</button>
						</div>
					</div>
				{/if}
			</span>
			{#if !reglages}
			<button class="hb-btn quiet" onclick={() => (edition = true)}>
				<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} /> Edit Home
			</button>
			{/if}
		{/if}
	</header>

	<div class="grille">
		<div class="blocs">
			{#each blocs as b, i (b.kind)}
				{@const w = widgetDe(b.kind)}
				<section class={['bloc', w ? (enBriques(w.card) ? 'b-briques' : 'b-widget') : `b-${b.kind}`, `t-${b.size}`, edition && 'edition', b.pinned && 'epingle']}>
					<div class="contenu" inert={edition}>
						{#if w}
							<Widget
								card={w.card}
								label={w.label}
								size={b.size}
								updated={w.updated_ms}
								app={w.app}
								ouvrable={!!w.app}
								onchange={() => void sonder()}
								onopen={(item) => {
									// Un widget fait par Hubio n'a pas d'app à ouvrir.
									if (w.app) goto(resolve('/app') + '?id=' + encodeURIComponent(w.app) + (item ? '&item=' + encodeURIComponent(item) : ''));
								}}
							/>
						{:else if b.kind === 'today'}{@render today()}
						{:else if b.kind === 'pickup'}{@render pickup()}
						{:else if b.kind === 'recent'}{@render recent()}
						{:else if b.kind === 'game'}{@render game()}
						{:else if b.kind === 'hubs'}{@render hubsBloc()}
						{:else if b.kind === 'continue'}{@render continuer()}{/if}
					</div>
					{#if edition}
						<div class="outils">
							<button class="outil-btn" title="Move earlier" disabled={i === 0} onclick={() => deplacer(i, -1)}>
								<ArrowLeftIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
							<button class="outil-btn" title="Move later" disabled={i === blocs.length - 1} onclick={() => deplacer(i, 1)}>
								<ArrowRightIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
							<span class="tailles">
								{#each genres[b.kind].tailles as t (t)}
									<button class={[t === b.size && 'choisie']} onclick={() => redimensionner(i, t)}>{t}</button>
								{/each}
							</span>
							<button class={['outil-btn', b.pinned && 'actif']} title={b.pinned ? 'Unpin' : 'Pin: Hubio will not move it'} onclick={() => epingler(i)}>
								<PinIcon class="size-3.5" color={b.pinned ? ink.accent : ink.muted} data-n={n()} />
							</button>
							<button class="outil-btn" title="Hide" onclick={() => masquer(i)}>
								<EyeOffIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
						</div>
					{:else if b.pinned}
						<span class="punaise" title="Pinned"><PinIcon class="size-3" color={ink.faint} data-n={n()} /></span>
					{/if}
				</section>
			{/each}
		</div>

		<div class="threads">
			{#if edition}
				<section class="catalogue">
					<h2>Add a block</h2>
					{#if absents.length === 0}<p class="vide">Every block is on Home.</p>{/if}
					<ul>
						{#each absents as k (k)}
							<li>
								<span class="texte">{genres[k].nom}<span class="sous">{genres[k].quoi}</span></span>
								<button class="outil-btn" title="Add" onclick={() => ajouter(k)}>
									<PlusIcon class="size-3.5" color={ink.text} data-n={n()} />
								</button>
							</li>
						{/each}
						<li class="verrou">
							<span class="texte">Threads<span class="sous">Always on Home, on the right</span></span>
							<LockIcon class="size-3.5" color={ink.faint} data-n={n()} />
						</li>
					</ul>
				</section>
			{:else}
			<ThreadsCard
				{threads}
				{pending}
				hubName={(id) => hubDe(id)?.name}
				onopen={(id) => (ouvert = id)}
				onresolve={resoudre}
				onall={() => session.ouvrirThread()}
			/>
			{/if}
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
		   */
		padding: calc(var(--hb-topbar) + 1.75rem) 2rem 2rem;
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

	/* Douze colonnes : les blocs sur les neuf premières (dans l'ordre de
	   l'arrangement, sans trou : dense), la carte des threads sur les trois
	   dernières, aussi haute que les blocs. */
	.grille {
		display: grid;
		grid-template-columns: repeat(12, minmax(0, 1fr));
		gap: 0.9rem;
		max-width: 96rem;
		margin: 0 auto;
	}
	.blocs {
		grid-column: 1 / span 9;
		display: grid;
		grid-template-columns: repeat(9, minmax(0, 1fr));
		grid-auto-rows: minmax(11.5rem, auto);
		grid-auto-flow: row dense;
		gap: 0.9rem;
	}
	.t-S {
		grid-column: span 3;
	}
	.t-M {
		grid-column: span 6;
	}
	.t-L {
		grid-column: span 6;
		grid-row: span 2;
	}
	.threads {
		grid-column: 10 / span 3;
		position: relative;
		min-height: 24rem;
	}
	.threads > :global(*) {
		position: absolute;
		inset: 0;
	}

	.bloc {
		position: relative;
		display: flex;
		min-width: 0;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.contenu {
		display: flex;
		flex-direction: column;
		gap: 0.6rem;
		flex: 1;
		min-width: 0;
		padding: 1.1rem 1.2rem;
		overflow: hidden;
	}
	/* Un widget en briques prend tout le bloc : son fond va jusqu'au bord. */
	.b-briques .contenu {
		padding: 0;
		border-radius: inherit;
	}
	.b-today .contenu {
		gap: 1rem;
	}
	.b-today {
		background: linear-gradient(160deg, rgb(142 150 255 / 0.08), transparent 55%), var(--hb-panel);
		border-color: rgb(142 150 255 / 0.2);
	}

	/* Ce que Hubio fait du Home */
	.tete {
		align-items: center;
		min-height: 2.75rem;
	}
	.marque {
		display: inline-grid;
		place-items: center;
		width: 1.35rem;
		height: 1.35rem;
		border-radius: 0.45rem;
		background: var(--hb-accent-soft);
	}
	.grande-marque {
		flex: none;
		width: 2rem;
		height: 2rem;
		border-radius: 0.6rem;
	}
	.par-hubio {
		font-size: var(--hb-text-sm);
		color: var(--hb-accent);
	}
	.annonce {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		min-width: 0;
		margin-left: auto;
		padding: 0.45rem 0.6rem 0.45rem 0.5rem;
		border: 1px solid rgb(142 150 255 / 0.3);
		border-radius: 0.9rem;
		background: rgb(142 150 255 / 0.08);
	}
	.annonce .dit {
		display: flex;
		flex-direction: column;
		min-width: 0;
		margin-right: 0.4rem;
		line-height: 1.35;
	}
	.annonce .l1 {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.annonce .l1 b {
		font-weight: 600;
		color: var(--hb-text);
	}
	.annonce .l2 {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.annonce .non {
		padding: 0 0.2rem 0 0.8rem;
		border-left: 1px solid var(--hb-line-strong);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.ancre {
		position: relative;
		flex: none;
	}
	.par {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		height: 2rem;
		padding: 0 0.6rem 0 0.7rem;
		border-radius: 0.55rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.par.actif {
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
	}
	.voile {
		position: fixed;
		inset: 0;
		z-index: 20;
		cursor: default;
	}
	.menu {
		position: absolute;
		top: calc(100% + 0.5rem);
		right: 0;
		z-index: 21;
		display: flex;
		flex-direction: column;
		width: 23rem;
		box-sizing: border-box;
		padding: 1.1rem 1.1rem 0.9rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 1rem;
		background: var(--hb-menu);
		box-shadow: 0 1.5rem 3.75rem rgb(0 0 0 / 0.55);
	}
	.menu .ligne {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		min-height: 2.25rem;
		font-size: var(--hb-text-md);
	}
	.menu .x {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		line-height: 1.3;
	}
	.menu .x b {
		font-weight: 600;
	}
	.menu small {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.menu .tete-menu {
		padding-bottom: 0.9rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.menu .groupe {
		margin: 0.9rem 0 0.2rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.menu .note {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0.5rem 0 0.3rem;
		padding: 0.55rem 0.7rem;
		border-radius: 0.6rem;
		background: var(--hb-surface);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.menu .eteinte .x {
		color: var(--hb-text-3);
	}
	.bientot {
		padding: 0.2rem 0.55rem;
		border: 1px dashed var(--hb-line-strong);
		border-radius: 0.45rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.pied-menu {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		margin-top: 0.7rem;
		padding-top: 0.8rem;
		border-top: 1px solid var(--hb-line);
	}
	.pied-menu .discret {
		margin-left: 0;
		white-space: nowrap;
	}
	.menu .ligne + .ligne {
		margin-top: 0.35rem;
	}
	.pied-menu > :last-child {
		margin-left: auto;
	}
	.points button:disabled {
		cursor: default;
	}

	/* Modifier le Home */
	.espace {
		flex: 1;
	}
	.aide {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.bloc.edition {
		border-style: dashed;
		border-color: var(--hb-line-strong);
	}
	.bloc.edition .contenu {
		opacity: 0.45;
	}
	.outils {
		position: absolute;
		top: 0.6rem;
		right: 0.6rem;
		display: flex;
		align-items: center;
		gap: 0.15rem;
		padding: 0.2rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.6rem;
		background: var(--hb-menu);
	}
	.outil-btn {
		display: grid;
		place-items: center;
		width: 1.6rem;
		height: 1.6rem;
		border-radius: 0.4rem;
	}
	.outil-btn:hover:not(:disabled),
	.outil-btn.actif {
		background: var(--hb-surface-strong);
	}
	.outil-btn:disabled {
		opacity: 0.35;
	}
	.tailles {
		display: inline-flex;
		margin: 0 0.15rem;
		padding: 0.1rem;
		border-radius: 0.45rem;
		background: var(--hb-surface);
	}
	.tailles button {
		min-width: 1.5rem;
		height: 1.4rem;
		border-radius: 0.35rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.tailles button.choisie {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	.punaise {
		position: absolute;
		top: 0.75rem;
		right: 0.75rem;
		display: grid;
	}
	.catalogue {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 1.1rem;
		overflow-y: auto;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.catalogue h2 {
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.catalogue ul {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.catalogue li {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.6rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.catalogue li .texte {
		display: flex;
		flex-direction: column;
		white-space: normal;
	}
	.catalogue .outil-btn {
		background: var(--hb-surface-strong);
	}
	.catalogue .verrou {
		opacity: 0.7;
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
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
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
		.grille,
		.blocs {
			grid-template-columns: minmax(0, 1fr);
		}
		.grille > *,
		.blocs > * {
			grid-column: 1 !important;
			grid-row: auto !important;
		}
		.threads > :global(*) {
			position: static;
		}
	}
</style>
