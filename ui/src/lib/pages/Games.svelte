<script lang="ts">
	// La page Jeux (/games), page de base à côté des hubs et des apps (maquette
	// jeux/j5). C'est notre bibliothèque, pas l'interface de Steam : le shell
	// lit les fichiers de Steam (jeux installés, temps de jeu, jaquettes) et un
	// jeu se lance en passant steam://rungameid/<id> à Steam, qui tourne dans
	// gamescope. Restent dans Steam : connexion, achats, installation, réglages
	// des manettes.
	import { shell, type Game, type NativeApp, type SteamLibrary } from '#lib';
	import { deepInk, ink } from '#lib/palette.svelte.js';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import CheckIcon from '@lucide/svelte/icons/check';
	import RefreshIcon from '@lucide/svelte/icons/refresh-cw';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import HardDriveIcon from '@lucide/svelte/icons/hard-drive';
	import GamepadIcon from '@lucide/svelte/icons/gamepad-2';
	import ExternalIcon from '@lucide/svelte/icons/square-arrow-out-up-right';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). `active` dit si elle est à l'écran.
	let { active = true }: { active?: boolean } = $props();

	const STEAM = 'com.valvesoftware.Steam';

	let steam: SteamLibrary | null = $state(memo.steam);
	let natives: NativeApp[] = $state(memo.natives);
	let filter = $state('');
	let searchActive = $state(false);
	let sorting: 'recent' | 'name' | 'time' = $state('recent');
	let launch: number | 'steam' | null = $state(null);
	let note = $state('');

	const steamApp = $derived(natives.find((a) => a.id === STEAM));
	const games = $derived(steam?.games ?? []);

	const stripAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();

	/** Le jeu à reprendre : le dernier lancé (sinon rien, pas de faux héros). */
	const continueList = $derived(games.find((g) => g.last_played > 0));

	const DAY = 86400;
	const now = $derived(Math.floor(session.now.getTime() / 1000));
	/** Joués ces trente derniers jours, hors celui à reprendre. */
	const recent = $derived(
		games.filter((g) => g !== continueList && g.last_played > 0 && now - g.last_played < 30 * DAY).slice(0, 8)
	);

	const visible = $derived.by(() => {
		const q = stripAccents(filter.trim());
		const list = games.filter((g) => !q || stripAccents(g.name).includes(q));
		const byName = (a: Game, b: Game) => a.name.localeCompare(b.name, 'fr');
		if (sorting === 'name') return list.sort(byName);
		if (sorting === 'time') return list.sort((a, b) => b.minutes - a.minutes || byName(a, b));
		return list.sort((a, b) => b.last_played - a.last_played || byName(a, b));
	});

	const downloads = $derived(games.filter((g) => g.download));

	function duration(minutes: number): string {
		if (minutes < 1) return '';
		if (minutes < 60) return `${minutes} min`;
		const h = minutes / 60;
		return h < 10 ? `${h.toFixed(1).replace('.0', '')} h` : `${Math.round(h)} h`;
	}

	function when(seconds: number): string {
		if (!seconds) return 'never played';
		const start = new Date(session.now);
		start.setHours(0, 0, 0, 0);
		const days = Math.ceil((start.getTime() / 1000 - seconds) / DAY);
		if (days <= 0) return 'today';
		if (days === 1) return 'yesterday';
		if (days < 7) return `${days} days ago`;
		const d = new Date(seconds * 1000);
		const sameYear = d.getFullYear() === session.now.getFullYear();
		return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: sameYear ? undefined : 'numeric' });
	}

	function size(bytes: number): string {
		const go = bytes / 1e9;
		if (go >= 100) return `${Math.round(go)} GB`;
		if (go >= 1) return `${go.toFixed(1)} GB`;
		return `${Math.max(1, Math.round(bytes / 1e6))} MB`;
	}

	/** Sous la jaquette : ce qui aide à choisir. */
	function subtitle(g: Game): string {
		if (g.download) return `downloading ${Math.floor((g.download[0] / g.download[1]) * 100)}%`;
		if (!g.installed) return g.update ? 'updating' : 'installing';
		const t = duration(g.minutes);
		if (sorting === 'time') return t || 'not played yet';
		return g.last_played ? (t ? `${t} · ${when(g.last_played)}` : when(g.last_played)) : 'not played yet';
	}

	async function play(g: Game) {
		if (launch !== null) return;
		launch = g.id;
		note = '';
		try {
			await shell.launchGame(g.id);
			// Steam et gamescope mettent quelques secondes à se montrer.
			setTimeout(() => (launch = null), 5000);
		} catch (e) {
			note = (e as Error).message;
			launch = null;
		}
	}

	async function openSteam() {
		if (launch !== null) return;
		launch = 'steam';
		note = '';
		try {
			await shell.launchNative(STEAM);
			setTimeout(() => (launch = null), 4000);
		} catch (e) {
			note = (e as Error).message;
			launch = null;
		}
	}

	async function refresh() {
		try {
			const s = await shell.games();
			memo.steam = s;
			if (JSON.stringify(s) !== JSON.stringify(steam)) steam = s;
		} catch {
			// Hors du shell (aperçu) : rien à lire.
		}
		shell
			.nativeApps()
			.then((n) => {
				memo.natives = n;
				if (JSON.stringify(n) !== JSON.stringify(natives)) natives = n;
			})
			.catch(() => {});
	}

	/** La boîte du contenu : la colonne des jeux, où se centre la barre d'intention. */
	let column: HTMLElement | undefined = $state();
	let box: { x: number; width: number } | null = null;
	function measure() {
		if (!active) return;
		const r = column?.getBoundingClientRect();
		if (r && r.width > 0 && (box?.x !== r.x || box?.width !== r.width)) session.center = box = { x: r.x, width: r.width };
	}

	$effect(() => {
		if (!active) return;
		box = null;
		shell.home().catch(() => {});
		refresh();
		measure();
		const polling = setInterval(() => {
			refresh();
			measure();
		}, 10000);
		window.addEventListener('resize', measure);
		return () => {
			clearInterval(polling);
			window.removeEventListener('resize', measure);
		};
	});

	/** Une image manquante (cache de Steam vidé) : on retombe sur le nom. */
	let brokenImages: Record<string, boolean> = $state({});
	const image = (g: Game, kind: Game['art'][number]) =>
		g.art.includes(kind) && !brokenImages[`${g.id}:${kind}`] ? shell.gameArt(g.id, kind) : null;
	const broken = (g: Game, kind: string) => () => (brokenImages[`${g.id}:${kind}`] = true);

	let number = 0;
	const n = () => ++number;
</script>

{#snippet coverArt(g: Game)}
	{@const cover = image(g, 'cover')}
	{@const header = cover ? null : image(g, 'header')}
	<button
		class={['game', !g.installed && 'pending', launch === g.id && 'launching']}
		onclick={() => play(g)}
		disabled={!g.installed}
		title={g.installed ? `Play ${g.name}` : `${g.name} is not ready yet`}
	>
		<span class="cover">
			{#if cover}
				<img src={cover} alt="" loading="lazy" onerror={broken(g, 'cover')} />
			{:else}
				<span class="no-image">
					{#if header}<img class="banner" src={header} alt="" loading="lazy" onerror={broken(g, 'header')} />{/if}
					<span class="title-only">{g.name}</span>
				</span>
			{/if}
			{#if g.download}
				<span class="chip"><DownloadIcon class="size-3" color={deepInk.text} data-n={n()} />{Math.floor((g.download[0] / g.download[1]) * 100)}%</span>
				<span class="progress"><span style:width="{(g.download[0] / g.download[1]) * 100}%"></span></span>
			{:else if g.update}
				<span class="chip"><RefreshIcon class="size-3" color={deepInk.text} data-n={n()} />update</span>
			{/if}
			{#if g.installed}
				<span class="play-hover">
					<span class="round"><PlayIcon class="size-4" color={deepInk.onLight} fill={deepInk.onLight} data-n={n()} /></span>
				</span>
			{/if}
		</span>
		<span class="name">{g.name}</span>
		<span class="sub">{launch === g.id ? 'starting…' : subtitle(g)}</span>
	</button>
{/snippet}

<div class="page">
	<div class="body">
		<main class="column" bind:this={column}>
			{#if !steam?.found || games.length === 0}
				<section class="empty">
					<span class="empty-icon"><GamepadIcon class="size-8" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span>
					{#if !steamApp && !steam?.found}
						<h1>No games here yet</h1>
						<p>Steam is not installed on this machine. Install it and come back. The published Hubio image doesn’t include it yet.</p>
					{:else if !steam?.found}
						<h1>Sign in to Steam</h1>
						<p>Open Steam once to sign in. Your installed games will then show up here, with your play time.</p>
						<button class="hb-btn primary" onclick={openSteam} disabled={launch === 'steam'}>
							{launch === 'steam' ? 'Opening…' : 'Open Steam'}
						</button>
					{:else}
						<h1>No games installed</h1>
						<p>Install a game from Steam: it shows up here as soon as the download starts.</p>
						{#if steamApp}
							<button class="hb-btn primary" onclick={openSteam} disabled={launch === 'steam'}>
								{launch === 'steam' ? 'Opening…' : 'Open Steam'}
							</button>
						{/if}
					{/if}
				</section>
			{:else}
				{#if continueList && !filter.trim()}
					{@const hero = image(continueList, 'hero') ?? image(continueList, 'header')}
					{@const logo = image(continueList, 'logo')}
					<section class="continueList" aria-label="Continue playing">
						{#if hero}<img class="background" src={hero} alt="" onerror={broken(continueList, hero.includes('hero') ? 'hero' : 'header')} />{/if}
						<span class="scrim"></span>
						<div class="continue-text">
							<span class="kicker">Continue playing</span>
							{#if logo}
								<img class="logo" src={logo} alt={continueList.name} onerror={broken(continueList, 'logo')} />
							{:else}
								<h1>{continueList.name}</h1>
							{/if}
							<div class="statuses">
								{#if continueList.download}
									<span class="status"><DownloadIcon class="size-3.5" color={deepInk.text} data-n={n()} />downloading {Math.floor((continueList.download[0] / continueList.download[1]) * 100)}%</span>
								{:else if continueList.update}
									<span class="status"><RefreshIcon class="size-3.5" color={deepInk.text} data-n={n()} />update needed</span>
								{:else if continueList.installed}
									<span class="status"><CheckIcon class="size-3.5" color={deepInk.ok} data-n={n()} />Ready</span>
								{/if}
								{#if continueList.minutes}
									<span class="status"><ClockIcon class="size-3.5" color={deepInk.text} data-n={n()} />{duration(continueList.minutes)} played</span>
								{/if}
								<span class="status subtle">last played {when(continueList.last_played)}</span>
							</div>
						</div>
						<button class="play" onclick={() => play(continueList)} disabled={!continueList.installed || launch !== null}>
							<PlayIcon class="size-4" color={deepInk.onLight} fill={deepInk.onLight} data-n={n()} />
							{launch === continueList.id ? 'Starting…' : 'Play'}
						</button>
					</section>
				{/if}

				{#if note}<p class="hb-error note">{note}</p>{/if}
				<div class="tools">
					<div class="search" class:focus={searchActive}>
						<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
						<input
							bind:value={filter}
							placeholder={`Search ${games.length} game${games.length > 1 ? 's' : ''}`}
							aria-label="Search for a game"
							autocomplete="off"
							onfocus={() => (searchActive = true)}
							onblur={() => (searchActive = false)}
						/>
					</div>
					<div class="sorting" role="group" aria-label="Sort">
						<button class:active={sorting === 'recent'} onclick={() => (sorting = 'recent')}>Recent</button>
						<button class:active={sorting === 'name'} onclick={() => (sorting = 'name')}>A to Z</button>
						<button class:active={sorting === 'time'} onclick={() => (sorting = 'time')}>Play time</button>
					</div>
				</div>

				{#if recent.length > 0 && !filter.trim() && sorting === 'recent'}
					<section class="shelf">
						<h2>Recently played <span>last 30 days</span></h2>
						<div class="tile-grid">
							{#each recent as g (g.id)}{@render coverArt(g)}{/each}
						</div>
					</section>
				{/if}

				<section class="shelf">
					<h2>
						{filter.trim() ? 'Results' : 'All games'}
						<span>{visible.length} game{visible.length > 1 ? 's' : ''}</span>
					</h2>
					{#if visible.length}
						<div class="tile-grid">
							{#each visible as g (g.id)}{@render coverArt(g)}{/each}
						</div>
					{:else}
						<p class="hb-hint">No game has that name.</p>
					{/if}
				</section>
			{/if}
			{#if note && (!steam?.found || games.length === 0)}<p class="hb-error">{note}</p>{/if}
		</main>

		{#if steam?.found}
			<aside class="side">
				{#if downloads.length}
					<section class="card">
						<h3><DownloadIcon class="size-3.5" color={ink.muted} data-n={n()} />Downloads <span>Steam</span></h3>
						{#each downloads as g (g.id)}
							{@const [received, total] = g.download ?? [0, 1]}
							<div class="row">
								<span class="row-name">{g.name}</span>
								<span class="row-value">{size(received)} of {size(total)}</span>
							</div>
							<span class="bar"><span style:width="{(received / total) * 100}%"></span></span>
						{/each}
					</section>
				{/if}

				<section class="card">
					<h3><GamepadIcon class="size-3.5" color={ink.muted} data-n={n()} />Steam
						<span>{steamApp?.running ? 'open' : 'closed'}</span>
					</h3>
					<p class="explanation">
						Sign-in, purchases, installs and controller settings happen in Steam.
					</p>
					{#if steamApp}
						<button class="hb-btn" onclick={openSteam} disabled={launch === 'steam'}>
							<ExternalIcon class="size-3.5" color={ink.text} data-n={n()} />
							{launch === 'steam' ? 'Opening…' : steamApp.running ? 'Back to Steam' : 'Open Steam'}
						</button>
					{/if}
					{#if !steam.signed_in}
						<p class="explanation">No account signed in: play time is unknown.</p>
					{/if}
				</section>

				<section class="card">
					<h3><HardDriveIcon class="size-3.5" color={ink.muted} data-n={n()} />Storage</h3>
					{#each steam.libraries as l, i (l.path)}
						{@const busy = games.filter((g) => g.library === i).reduce((s, g) => s + g.size, 0)}
						<div class="row">
							<span class="row-name" title={l.path}>{l.path.split('/').filter(Boolean).slice(-2).join('/')}</span>
							{#if l.free !== undefined}<span class="row-value">{size(l.free)} free</span>{/if}
						</div>
						{#if l.total}
							<span class="bar"><span style:width="{((l.total - (l.free ?? 0)) / l.total) * 100}%"></span></span>
						{/if}
						<span class="row-sub">{size(busy)} of games</span>
					{/each}
				</section>
			</aside>
		{/if}
	</div>
</div>

<style>
	/* On the art of a game: always a dark veil, so always the light inks. */
	.continueList,
	.chip,
	.round {
		--hb-text: rgb(236 237 241);
		--hb-text-2: rgb(236 237 241 / 0.72);
		--hb-text-strong: rgb(255 255 255);
		--hb-on-light: rgb(19 20 26);
		color: var(--hb-text);
	}
	.page {
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		height: 100%;
		/* La barre système (layout) est posée par-dessus le haut de la page. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		justify-content: center;
		gap: 2rem;
		padding: 1.75rem 2rem 8rem;
	}
	.column {
		align-self: flex-start;
		flex: 1;
		min-width: 0;
		max-width: 68rem;
		display: flex;
		flex-direction: column;
		gap: 1.75rem;
	}
	.side {
		align-self: flex-start;
		flex: none;
		width: 18rem;
		display: flex;
		flex-direction: column;
		gap: 1rem;
	}

	/* Reprendre : la bannière du dernier jeu, la seule grande image. */
	.column > *,
	.side > * {
		flex: none;
	}
	.continueList {
		position: relative;
		display: flex;
		align-items: flex-end;
		justify-content: space-between;
		gap: 1.5rem;
		height: 17rem;
		padding: 1.75rem 2rem;
		border-radius: var(--hb-radius-lg);
		overflow: hidden;
		background: rgb(27 28 35);
		border: 1px solid var(--hb-line);
	}
	.background {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.scrim {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		background: linear-gradient(90deg, rgb(13 14 18 / 0.85), rgb(13 14 18 / 0.35) 55%, rgb(13 14 18 / 0.1));
	}
	.continue-text,
	.play {
		position: relative;
	}
	.continue-text {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		min-width: 0;
	}
	.kicker {
		font-size: var(--hb-text-xs);
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--hb-text-2);
	}
	.continueList h1 {
		margin: 0;
		font-size: 2.25rem;
		font-weight: 600;
		letter-spacing: -0.02em;
		line-height: 1.15;
	}
	.logo {
		max-width: 22rem;
		max-height: 6rem;
		object-fit: contain;
		object-position: left bottom;
	}
	.statuses {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.status {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		height: 1.75rem;
		padding: 0 0.625rem;
		border-radius: var(--hb-radius-sm);
		background: rgb(13 14 18 / 0.55);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.status.subtle {
		color: var(--hb-text-2);
	}
	.play {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		height: 3rem;
		padding: 0 1.75rem;
		border: 0;
		border-radius: var(--hb-radius-md);
		background: var(--hb-text);
		color: var(--hb-on-light);
		font: inherit;
		font-size: var(--hb-text-md);
		font-weight: 600;
		cursor: pointer;
		transition: transform var(--hb-move-1) var(--hb-ease-out);
	}
	.play:hover {
		background: var(--hb-text-strong);
	}
	.play:active {
		transform: scale(0.97);
	}
	.play:disabled {
		opacity: 0.6;
		cursor: default;
	}

	.note {
		margin: 0;
	}

	/* Recherche et tri */
	.tools {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: 1;
		max-width: 24rem;
		height: 2.25rem;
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
	.sorting {
		display: flex;
		gap: 0.125rem;
		padding: 0.125rem;
		margin-left: auto;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
	}
	.sorting button {
		height: 1.75rem;
		padding: 0 0.75rem;
		border: 0;
		border-radius: calc(var(--hb-radius-sm) - 0.125rem);
		background: transparent;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		cursor: pointer;
	}
	.sorting button:hover {
		color: var(--hb-text);
	}
	.sorting button.active {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}

	/* Étagères */
	.shelf h2 {
		margin: 0 0 0.875rem;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.shelf h2 span {
		margin-left: 0.5rem;
		font-size: var(--hb-text-sm);
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
		gap: 1.25rem 1rem;
	}
	.game {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		min-width: 0;
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.game:disabled {
		cursor: default;
	}
	.cover {
		position: relative;
		display: block;
		width: 100%;
		/* 2:3, comme les jaquettes de Steam (padding plutôt qu'aspect-ratio, pour Servo). */
		height: 0;
		padding-bottom: 150%;
		margin-bottom: 0.5rem;
		border-radius: var(--hb-radius-md);
		overflow: hidden;
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
		transition:
			transform var(--hb-move-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.cover > img,
	.no-image {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.no-image {
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		background: var(--hb-surface-strong);
	}
	.banner {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0.55;
	}
	.title-only {
		position: relative;
		padding: 0.75rem;
		font-size: var(--hb-text-md);
		font-weight: 600;
		line-height: 1.25;
	}
	.game:hover .cover,
	.game:focus-visible .cover {
		transform: translateY(-2px);
		border-color: var(--hb-line-strong);
	}
	.game:focus-visible {
		outline: none;
	}
	.game:focus-visible .cover {
		box-shadow: var(--hb-focus-ring);
		border-color: var(--hb-accent);
	}
	.game.pending .cover > img {
		opacity: 0.55;
	}
	.play-hover {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		display: flex;
		align-items: center;
		justify-content: center;
		background: rgb(13 14 18 / 0.35);
		opacity: 0;
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	.game:hover .play-hover,
	.game:focus-visible .play-hover,
	.game.launching .play-hover {
		opacity: 1;
	}
	.round {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 3rem;
		height: 3rem;
		border-radius: 999px;
		background: var(--hb-text);
	}
	.chip {
		position: absolute;
		left: 0.5rem;
		top: 0.5rem;
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		height: 1.375rem;
		padding: 0 0.5rem;
		border-radius: 0.375rem;
		background: rgb(13 14 18 / 0.8);
		font-size: var(--hb-text-xs);
		color: var(--hb-text);
	}
	.progress {
		position: absolute;
		left: 0;
		bottom: 0;
		width: 100%;
		height: 0.25rem;
		background: rgb(13 14 18 / 0.7);
	}
	.progress span,
	.bar span {
		display: block;
		height: 100%;
		background: var(--hb-accent);
	}
	.name {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.3;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.sub {
		font-size: var(--hb-text-xs);
		line-height: 1.4;
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	/* Colonne de côté */
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		padding: 1rem 1.125rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.card h3 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 600;
	}
	.card h3 span {
		margin-left: auto;
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.card .hb-btn {
		align-self: flex-start;
	}
	.explanation {
		margin: 0;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.row {
		display: flex;
		justify-content: space-between;
		gap: 0.75rem;
		font-size: var(--hb-text-sm);
	}
	.row-name {
		min-width: 0;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.row-value {
		flex: none;
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
	.row-sub {
		margin-top: -0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.bar {
		display: block;
		height: 0.25rem;
		border-radius: 999px;
		overflow: hidden;
		background: var(--hb-surface-strong);
	}

	/* Rien à montrer */
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.75rem;
		max-width: 28rem;
		margin: 6rem auto 0;
		text-align: center;
	}
	.empty-icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 4.5rem;
		height: 4.5rem;
		margin-bottom: 0.5rem;
		border-radius: 1.25rem;
		background: var(--hb-surface-strong);
		border: 1px solid var(--hb-line);
	}
	.empty h1 {
		margin: 0;
		font-size: 1.25rem;
		font-weight: 600;
	}
	.empty p {
		margin: 0 0 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.6;
		color: var(--hb-text-2);
	}

	@media (max-width: 60rem) {
		.side {
			display: none;
		}
	}
</style>
