<script lang="ts">
	// La page Jeux (/games), page de base à côté des hubs et des apps (maquette
	// jeux/j5). C'est notre bibliothèque, pas l'interface de Steam : le shell
	// lit les fichiers de Steam (jeux installés, temps de jeu, jaquettes) et un
	// jeu se lance en passant steam://rungameid/<id> à Steam, qui tourne dans
	// gamescope. Restent dans Steam : connexion, achats, installation, réglages
	// des manettes.
	import { shell, type Game, type NativeApp, type SteamLibrary } from '#lib';
	import { ink } from '#lib/palette.js';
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
	let filtre = $state('');
	let rechercheActive = $state(false);
	let tri: 'recents' | 'nom' | 'temps' = $state('recents');
	let lancement: number | 'steam' | null = $state(null);
	let note = $state('');

	const steamApp = $derived(natives.find((a) => a.id === STEAM));
	const jeux = $derived(steam?.games ?? []);

	const sansAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();

	/** Le jeu à reprendre : le dernier lancé (sinon rien, pas de faux héros). */
	const reprendre = $derived(jeux.find((g) => g.last_played > 0));

	const JOUR = 86400;
	const maintenant = $derived(Math.floor(session.now.getTime() / 1000));
	/** Joués ces trente derniers jours, hors celui à reprendre. */
	const recents = $derived(
		jeux.filter((g) => g !== reprendre && g.last_played > 0 && maintenant - g.last_played < 30 * JOUR).slice(0, 8)
	);

	const visibles = $derived.by(() => {
		const q = sansAccents(filtre.trim());
		const liste = jeux.filter((g) => !q || sansAccents(g.name).includes(q));
		const parNom = (a: Game, b: Game) => a.name.localeCompare(b.name, 'fr');
		if (tri === 'nom') return liste.sort(parNom);
		if (tri === 'temps') return liste.sort((a, b) => b.minutes - a.minutes || parNom(a, b));
		return liste.sort((a, b) => b.last_played - a.last_played || parNom(a, b));
	});

	const telechargements = $derived(jeux.filter((g) => g.download));

	function duree(minutes: number): string {
		if (minutes < 1) return '';
		if (minutes < 60) return `${minutes} min`;
		const h = minutes / 60;
		return h < 10 ? `${h.toFixed(1).replace('.0', '')} h` : `${Math.round(h)} h`;
	}

	function quand(secondes: number): string {
		if (!secondes) return 'never played';
		const debut = new Date(session.now);
		debut.setHours(0, 0, 0, 0);
		const jours = Math.ceil((debut.getTime() / 1000 - secondes) / JOUR);
		if (jours <= 0) return 'today';
		if (jours === 1) return 'yesterday';
		if (jours < 7) return `${jours} days ago`;
		const d = new Date(secondes * 1000);
		const memeAnnee = d.getFullYear() === session.now.getFullYear();
		return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: memeAnnee ? undefined : 'numeric' });
	}

	function taille(octets: number): string {
		const go = octets / 1e9;
		if (go >= 100) return `${Math.round(go)} GB`;
		if (go >= 1) return `${go.toFixed(1)} GB`;
		return `${Math.max(1, Math.round(octets / 1e6))} MB`;
	}

	/** Sous la jaquette : ce qui aide à choisir. */
	function sousTitre(g: Game): string {
		if (g.download) return `downloading ${Math.floor((g.download[0] / g.download[1]) * 100)}%`;
		if (!g.installed) return g.update ? 'updating' : 'installing';
		const t = duree(g.minutes);
		if (tri === 'temps') return t || 'not played yet';
		return g.last_played ? (t ? `${t} · ${quand(g.last_played)}` : quand(g.last_played)) : 'not played yet';
	}

	async function jouer(g: Game) {
		if (lancement !== null) return;
		lancement = g.id;
		note = '';
		try {
			await shell.launchGame(g.id);
			// Steam et gamescope mettent quelques secondes à se montrer.
			setTimeout(() => (lancement = null), 5000);
		} catch (e) {
			note = (e as Error).message;
			lancement = null;
		}
	}

	async function ouvrirSteam() {
		if (lancement !== null) return;
		lancement = 'steam';
		note = '';
		try {
			await shell.launchNative(STEAM);
			setTimeout(() => (lancement = null), 4000);
		} catch (e) {
			note = (e as Error).message;
			lancement = null;
		}
	}

	async function rafraichir() {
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
	let colonne: HTMLElement | undefined = $state();
	let boite: { x: number; width: number } | null = null;
	function mesurer() {
		if (!active) return;
		const r = colonne?.getBoundingClientRect();
		if (r && r.width > 0 && (boite?.x !== r.x || boite?.width !== r.width)) session.centre = boite = { x: r.x, width: r.width };
	}

	$effect(() => {
		if (!active) return;
		boite = null;
		shell.home().catch(() => {});
		rafraichir();
		mesurer();
		const sondage = setInterval(() => {
			rafraichir();
			mesurer();
		}, 10000);
		window.addEventListener('resize', mesurer);
		return () => {
			clearInterval(sondage);
			window.removeEventListener('resize', mesurer);
		};
	});

	/** Une image manquante (cache de Steam vidé) : on retombe sur le nom. */
	let cassees: Record<string, boolean> = $state({});
	const image = (g: Game, kind: Game['art'][number]) =>
		g.art.includes(kind) && !cassees[`${g.id}:${kind}`] ? shell.gameArt(g.id, kind) : null;
	const casse = (g: Game, kind: string) => () => (cassees[`${g.id}:${kind}`] = true);

	let numero = 0;
	const n = () => ++numero;
</script>

{#snippet jaquette(g: Game)}
	{@const cover = image(g, 'cover')}
	{@const header = cover ? null : image(g, 'header')}
	<button
		class={['jeu', !g.installed && 'attente', lancement === g.id && 'lance']}
		onclick={() => jouer(g)}
		disabled={!g.installed}
		title={g.installed ? `Play ${g.name}` : `${g.name} is not ready yet`}
	>
		<span class="couverture">
			{#if cover}
				<img src={cover} alt="" loading="lazy" onerror={casse(g, 'cover')} />
			{:else}
				<span class="sans-image">
					{#if header}<img class="bandeau" src={header} alt="" loading="lazy" onerror={casse(g, 'header')} />{/if}
					<span class="titre-seul">{g.name}</span>
				</span>
			{/if}
			{#if g.download}
				<span class="pastille"><DownloadIcon class="size-3" color={ink.text} data-n={n()} />{Math.floor((g.download[0] / g.download[1]) * 100)}%</span>
				<span class="progression"><span style:width="{(g.download[0] / g.download[1]) * 100}%"></span></span>
			{:else if g.update}
				<span class="pastille"><RefreshIcon class="size-3" color={ink.text} data-n={n()} />update</span>
			{/if}
			{#if g.installed}
				<span class="jouer-survol">
					<span class="rond"><PlayIcon class="size-4" color={ink.onLight} fill={ink.onLight} data-n={n()} /></span>
				</span>
			{/if}
		</span>
		<span class="nom">{g.name}</span>
		<span class="sous">{lancement === g.id ? 'starting…' : sousTitre(g)}</span>
	</button>
{/snippet}

<div class="page">
	<div class="corps">
		<main class="colonne" bind:this={colonne}>
			{#if !steam?.found || jeux.length === 0}
				<section class="vide">
					<span class="vide-icone"><GamepadIcon class="size-8" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span>
					{#if !steamApp && !steam?.found}
						<h1>No games here yet</h1>
						<p>Steam is not installed on this machine. The Hubio system image ships with it; elsewhere, install it and come back.</p>
					{:else if !steam?.found}
						<h1>Sign in to Steam</h1>
						<p>Open Steam once to sign in. Your installed games will then show up here, with your play time.</p>
						<button class="hb-btn primary" onclick={ouvrirSteam} disabled={lancement === 'steam'}>
							{lancement === 'steam' ? 'Opening…' : 'Open Steam'}
						</button>
					{:else}
						<h1>No games installed</h1>
						<p>Install a game from Steam: it shows up here as soon as the download starts.</p>
						{#if steamApp}
							<button class="hb-btn primary" onclick={ouvrirSteam} disabled={lancement === 'steam'}>
								{lancement === 'steam' ? 'Opening…' : 'Open Steam'}
							</button>
						{/if}
					{/if}
				</section>
			{:else}
				{#if reprendre && !filtre.trim()}
					{@const hero = image(reprendre, 'hero') ?? image(reprendre, 'header')}
					{@const logo = image(reprendre, 'logo')}
					<section class="reprendre" aria-label="Continue playing">
						{#if hero}<img class="fond" src={hero} alt="" onerror={casse(reprendre, hero.includes('hero') ? 'hero' : 'header')} />{/if}
						<span class="voile"></span>
						<div class="reprendre-texte">
							<span class="surtitre">Continue playing</span>
							{#if logo}
								<img class="logo" src={logo} alt={reprendre.name} onerror={casse(reprendre, 'logo')} />
							{:else}
								<h1>{reprendre.name}</h1>
							{/if}
							<div class="etats">
								{#if reprendre.download}
									<span class="etat"><DownloadIcon class="size-3.5" color={ink.text} data-n={n()} />downloading {Math.floor((reprendre.download[0] / reprendre.download[1]) * 100)}%</span>
								{:else if reprendre.update}
									<span class="etat"><RefreshIcon class="size-3.5" color={ink.text} data-n={n()} />update needed</span>
								{:else if reprendre.installed}
									<span class="etat"><CheckIcon class="size-3.5" color={ink.ok} data-n={n()} />Ready</span>
								{/if}
								{#if reprendre.minutes}
									<span class="etat"><ClockIcon class="size-3.5" color={ink.text} data-n={n()} />{duree(reprendre.minutes)} played</span>
								{/if}
								<span class="etat discret">last played {quand(reprendre.last_played)}</span>
							</div>
						</div>
						<button class="jouer" onclick={() => jouer(reprendre)} disabled={!reprendre.installed || lancement !== null}>
							<PlayIcon class="size-4" color={ink.onLight} fill={ink.onLight} data-n={n()} />
							{lancement === reprendre.id ? 'Starting…' : 'Play'}
						</button>
					</section>
				{/if}

				{#if note}<p class="hb-error note">{note}</p>{/if}
				<div class="outils">
					<div class="recherche" class:focus={rechercheActive}>
						<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
						<input
							bind:value={filtre}
							placeholder={`Search ${jeux.length} game${jeux.length > 1 ? 's' : ''}`}
							aria-label="Search for a game"
							autocomplete="off"
							onfocus={() => (rechercheActive = true)}
							onblur={() => (rechercheActive = false)}
						/>
					</div>
					<div class="tri" role="group" aria-label="Sort">
						<button class:actif={tri === 'recents'} onclick={() => (tri = 'recents')}>Recent</button>
						<button class:actif={tri === 'nom'} onclick={() => (tri = 'nom')}>A to Z</button>
						<button class:actif={tri === 'temps'} onclick={() => (tri = 'temps')}>Play time</button>
					</div>
				</div>

				{#if recents.length > 0 && !filtre.trim() && tri === 'recents'}
					<section class="etagere">
						<h2>Recently played <span>last 30 days</span></h2>
						<div class="grille">
							{#each recents as g (g.id)}{@render jaquette(g)}{/each}
						</div>
					</section>
				{/if}

				<section class="etagere">
					<h2>
						{filtre.trim() ? 'Results' : 'All games'}
						<span>{visibles.length} game{visibles.length > 1 ? 's' : ''}</span>
					</h2>
					{#if visibles.length}
						<div class="grille">
							{#each visibles as g (g.id)}{@render jaquette(g)}{/each}
						</div>
					{:else}
						<p class="hb-hint">No game has that name.</p>
					{/if}
				</section>
			{/if}
			{#if note && (!steam?.found || jeux.length === 0)}<p class="hb-error">{note}</p>{/if}
		</main>

		{#if steam?.found}
			<aside class="cote">
				{#if telechargements.length}
					<section class="carte">
						<h3><DownloadIcon class="size-3.5" color={ink.muted} data-n={n()} />Downloads <span>Steam</span></h3>
						{#each telechargements as g (g.id)}
							{@const [recu, total] = g.download ?? [0, 1]}
							<div class="ligne">
								<span class="ligne-nom">{g.name}</span>
								<span class="ligne-val">{taille(recu)} of {taille(total)}</span>
							</div>
							<span class="barre"><span style:width="{(recu / total) * 100}%"></span></span>
						{/each}
					</section>
				{/if}

				<section class="carte">
					<h3><GamepadIcon class="size-3.5" color={ink.muted} data-n={n()} />Steam
						<span>{steamApp?.running ? 'open' : 'closed'}</span>
					</h3>
					<p class="explication">
						Sign-in, purchases, installs and controller settings happen in Steam.
					</p>
					{#if steamApp}
						<button class="hb-btn" onclick={ouvrirSteam} disabled={lancement === 'steam'}>
							<ExternalIcon class="size-3.5" color={ink.text} data-n={n()} />
							{lancement === 'steam' ? 'Opening…' : steamApp.running ? 'Back to Steam' : 'Open Steam'}
						</button>
					{/if}
					{#if !steam.signed_in}
						<p class="explication">No account signed in: play time is unknown.</p>
					{/if}
				</section>

				<section class="carte">
					<h3><HardDriveIcon class="size-3.5" color={ink.muted} data-n={n()} />Storage</h3>
					{#each steam.libraries as l, i (l.path)}
						{@const occupe = jeux.filter((g) => g.library === i).reduce((s, g) => s + g.size, 0)}
						<div class="ligne">
							<span class="ligne-nom" title={l.path}>{l.path.split('/').filter(Boolean).slice(-2).join('/')}</span>
							{#if l.free !== undefined}<span class="ligne-val">{taille(l.free)} free</span>{/if}
						</div>
						{#if l.total}
							<span class="barre"><span style:width="{((l.total - (l.free ?? 0)) / l.total) * 100}%"></span></span>
						{/if}
						<span class="ligne-sous">{taille(occupe)} of games</span>
					{/each}
				</section>
			</aside>
		{/if}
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
		background-color: var(--hb-bg);
	}
	.corps {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		justify-content: center;
		gap: 2rem;
		padding: 1.75rem 2rem 8rem;
	}
	.colonne {
		align-self: flex-start;
		flex: 1;
		min-width: 0;
		max-width: 68rem;
		display: flex;
		flex-direction: column;
		gap: 1.75rem;
	}
	.cote {
		align-self: flex-start;
		flex: none;
		width: 18rem;
		display: flex;
		flex-direction: column;
		gap: 1rem;
	}

	/* Reprendre : la bannière du dernier jeu, la seule grande image. */
	.colonne > *,
	.cote > * {
		flex: none;
	}
	.reprendre {
		position: relative;
		display: flex;
		align-items: flex-end;
		justify-content: space-between;
		gap: 1.5rem;
		height: 17rem;
		padding: 1.75rem 2rem;
		border-radius: var(--hb-radius-lg);
		overflow: hidden;
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.fond {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.voile {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		background: linear-gradient(90deg, rgb(13 14 18 / 0.85), rgb(13 14 18 / 0.35) 55%, rgb(13 14 18 / 0.1));
	}
	.reprendre-texte,
	.jouer {
		position: relative;
	}
	.reprendre-texte {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		min-width: 0;
	}
	.surtitre {
		font-size: var(--hb-text-xs);
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--hb-text-2);
	}
	.reprendre h1 {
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
	.etats {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.etat {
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
	.etat.discret {
		color: var(--hb-text-2);
	}
	.jouer {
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
	.jouer:hover {
		background: rgb(255 255 255);
	}
	.jouer:active {
		transform: scale(0.97);
	}
	.jouer:disabled {
		opacity: 0.6;
		cursor: default;
	}

	.note {
		margin: 0;
	}

	/* Recherche et tri */
	.outils {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.recherche {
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
	.tri {
		display: flex;
		gap: 0.125rem;
		padding: 0.125rem;
		margin-left: auto;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
	}
	.tri button {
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
	.tri button:hover {
		color: var(--hb-text);
	}
	.tri button.actif {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}

	/* Étagères */
	.etagere h2 {
		margin: 0 0 0.875rem;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.etagere h2 span {
		margin-left: 0.5rem;
		font-size: var(--hb-text-sm);
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
		gap: 1.25rem 1rem;
	}
	.jeu {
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
	.jeu:disabled {
		cursor: default;
	}
	.couverture {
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
	.couverture > img,
	.sans-image {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.sans-image {
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		background: var(--hb-surface-strong);
	}
	.bandeau {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0.55;
	}
	.titre-seul {
		position: relative;
		padding: 0.75rem;
		font-size: var(--hb-text-md);
		font-weight: 600;
		line-height: 1.25;
	}
	.jeu:hover .couverture,
	.jeu:focus-visible .couverture {
		transform: translateY(-2px);
		border-color: var(--hb-line-strong);
	}
	.jeu:focus-visible {
		outline: none;
	}
	.jeu:focus-visible .couverture {
		box-shadow: var(--hb-focus-ring);
		border-color: var(--hb-accent);
	}
	.jeu.attente .couverture > img {
		opacity: 0.55;
	}
	.jouer-survol {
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
	.jeu:hover .jouer-survol,
	.jeu:focus-visible .jouer-survol,
	.jeu.lance .jouer-survol {
		opacity: 1;
	}
	.rond {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 3rem;
		height: 3rem;
		border-radius: 999px;
		background: var(--hb-text);
	}
	.pastille {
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
	.progression {
		position: absolute;
		left: 0;
		bottom: 0;
		width: 100%;
		height: 0.25rem;
		background: rgb(13 14 18 / 0.7);
	}
	.progression span,
	.barre span {
		display: block;
		height: 100%;
		background: var(--hb-accent);
	}
	.nom {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.3;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.sous {
		font-size: var(--hb-text-xs);
		line-height: 1.4;
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	/* Colonne de côté */
	.carte {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		padding: 1rem 1.125rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.carte h3 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 600;
	}
	.carte h3 span {
		margin-left: auto;
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.carte .hb-btn {
		align-self: flex-start;
	}
	.explication {
		margin: 0;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.ligne {
		display: flex;
		justify-content: space-between;
		gap: 0.75rem;
		font-size: var(--hb-text-sm);
	}
	.ligne-nom {
		min-width: 0;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.ligne-val {
		flex: none;
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
	.ligne-sous {
		margin-top: -0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.barre {
		display: block;
		height: 0.25rem;
		border-radius: 999px;
		overflow: hidden;
		background: var(--hb-surface-strong);
	}

	/* Rien à montrer */
	.vide {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.75rem;
		max-width: 28rem;
		margin: 6rem auto 0;
		text-align: center;
	}
	.vide-icone {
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
	.vide h1 {
		margin: 0;
		font-size: 1.25rem;
		font-weight: 600;
	}
	.vide p {
		margin: 0 0 0.5rem;
		font-size: var(--hb-text-sm);
		line-height: 1.6;
		color: var(--hb-text-2);
	}

	@media (max-width: 60rem) {
		.cote {
			display: none;
		}
	}
</style>
