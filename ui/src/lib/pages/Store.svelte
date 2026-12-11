<script lang="ts">
	// Le Store (/store), la page de base à côté des hubs et des apps
	// (maquette store/s1, docs/store.md). Le catalogue vient du cœur, qui l'a
	// vérifié lui-même (signatures du registre et de ses éditeurs) ;
	// hubio-stored ne fait que télécharger. Installer passe par le chemin
	// habituel : une app attend l'approbation de ses droits, un agent ou un
	// service arrive désactivé, une mise à jour qui demande plus attend ton
	// accord sur la page Composants.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { core, type StoreCatalog, type StorePackage } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.js';
	import { memo } from '#lib/memo.js';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import BadgeCheckIcon from '@lucide/svelte/icons/badge-check';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import StoreIcon from '@lucide/svelte/icons/store';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). `active` dit si elle est à l'écran.
	let { active = true }: { active?: boolean } = $props();

	let catalogue: StoreCatalog | null = $state(memo.store);
	let filtre = $state('');
	let rechercheActive = $state(false);
	let sorte: 'all' | 'app' | 'agent' | 'service' | 'updates' = $state('all');
	let actualisation = $state(false);
	let enCours = $state('');
	let erreur = $state('');
	/** Après une installation : ce qu'il reste à faire, par paquet. */
	let notes: Record<string, { text: string; href?: string; lien?: string }> = $state({});
	let actualiseUneFois = false;

	const sansAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();

	const paquets = $derived(catalogue?.packages ?? []);
	const misesAJour = $derived(paquets.filter((p) => p.update));
	const visibles = $derived(
		paquets
			.filter((p) =>
				sorte === 'all' ? true : sorte === 'updates' ? p.update : p.kind === sorte
			)
			.filter((p) => {
				const f = sansAccents(filtre.trim());
				return !f || sansAccents(`${p.name} ${p.summary} ${p.publisher}`).includes(f);
			})
			.sort((a, b) => a.name.localeCompare(b.name, 'en'))
	);
	const groupes = $derived(
		(
			[
				['app', 'Apps', 'open full screen, and some can serve as a view in a hub'],
				['agent', 'Agents', 'work for you, within the rights you give them'],
				['service', 'Services', 'tools for your agents and apps, no interface']
			] as const
		)
			.map(([kind, titre, sous]) => ({ kind, titre, sous, items: visibles.filter((p) => p.kind === kind) }))
			.filter((g) => g.items.length > 0)
	);

	const filtres = $derived([
		{ id: 'all', label: 'All' },
		{ id: 'app', label: 'Apps' },
		{ id: 'agent', label: 'Agents' },
		{ id: 'service', label: 'Services' },
		...(misesAJour.length ? [{ id: 'updates', label: `Updates · ${misesAJour.length}` }] : [])
	] as { id: typeof sorte; label: string }[]);

	function quand(ms: number | null | undefined): string {
		if (!ms) return 'never checked';
		const min = Math.round((Date.now() - ms) / 60000);
		if (min < 1) return 'checked just now';
		if (min < 60) return `checked ${min} min ago`;
		return `checked at ${new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`;
	}

	function taille(octets: number): string {
		if (octets < 1024) return `${octets} B`;
		if (octets < 1024 * 1024) return `${Math.round(octets / 1024)} KB`;
		return `${(octets / 1024 / 1024).toFixed(1)} MB`;
	}

	const sorteNom = { app: 'app', agent: 'agent', service: 'service' } as const;

	async function lire() {
		try {
			const c = await core.storeCatalog();
			memo.store = c;
			if (JSON.stringify(c) !== JSON.stringify(catalogue)) catalogue = c;
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	async function actualiser() {
		actualisation = true;
		erreur = '';
		try {
			catalogue = memo.store = await core.storeRefresh();
		} catch (e) {
			erreur = `Check failed: ${(e as Error).message}`;
			await lire();
		} finally {
			actualisation = false;
		}
	}

	async function installer(p: StorePackage) {
		enCours = p.id;
		erreur = '';
		try {
			const v = await core.storeInstall(p.id);
			if (v.pending_update) {
				notes[p.id] = {
					text: `Version ${v.pending_update.version} can do more than ${v.version}: approve it first.`,
					href: resolve('/components'),
					lien: 'Review in Components'
				};
			} else if (v.kind === 'app') {
				notes[p.id] = v.approved
					? { text: 'Installed.', href: resolve('/apps'), lien: 'Open in Apps' }
					: { text: 'Installed. Approve its rights before you open it.', href: resolve('/apps'), lien: 'Go to Apps' };
			} else {
				notes[p.id] = {
					text: `Installed and turned off: check what it can do, then turn it on.`,
					href: resolve('/components'),
					lien: 'Review in Components'
				};
			}
			await lire();
		} catch (e) {
			notes[p.id] = { text: (e as Error).message };
		} finally {
			enCours = '';
		}
	}

	function creer() {
		session.brouillon = 'Make me an app that ';
		setTimeout(() => session.focus(), 0);
	}

	/** La boîte du contenu, où se centre la barre d'intention. */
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
		lire().then(() => {
			// Une fois par session : le catalogue du registre, s'il n'a jamais
			// été vérifié depuis le démarrage du cœur.
			if (!actualiseUneFois && catalogue?.configured && catalogue.connected && !catalogue.refreshed_ms) {
				actualiseUneFois = true;
				actualiser();
			}
		});
		mesurer();
		const sondage = setInterval(() => {
			lire();
			mesurer();
		}, 5000);
		window.addEventListener('resize', mesurer);
		return () => {
			clearInterval(sondage);
			window.removeEventListener('resize', mesurer);
		};
	});

	let numero = 0;
	const n = () => ++numero;
</script>

<div class="page">
	<main class="corps">
		<div class="colonne" bind:this={colonne}>
			<div class="tete">
				<div class="recherche" class:focus={rechercheActive}>
					<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
					<input
						bind:value={filtre}
						placeholder="Search for an app, an agent, a service…"
						aria-label="Search the Store"
						autocomplete="off"
						onfocus={() => (rechercheActive = true)}
						onblur={() => (rechercheActive = false)}
					/>
				</div>
				<div class="actions">
					{#if catalogue?.configured}
						<button class="hb-btn quiet" onclick={actualiser} disabled={actualisation || !catalogue.connected} title="Check the registry for new packages">
							<span class={['inline-flex', actualisation && 'tourne']}><RefreshCwIcon class="size-3.5" color={ink.muted} data-n={n()} /></span>
							{actualisation ? 'Checking…' : 'Check for updates'}
						</button>
					{/if}
					<a class="hb-btn quiet" href={resolve('/components')}>
						<BlocksIcon class="size-3.5" color={ink.muted} data-n={n()} />
						Manage in Components
					</a>
				</div>
			</div>

			{#if catalogue && !catalogue.configured}
				<div class="vide-store">
					<span class="vide-icone"><StoreIcon class="size-7" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span>
					<h2>The Store isn't set up on this machine</h2>
					<p>Hubio needs the registry's root key (shipped with the system image) to check what it installs. Until then, you can still create apps with Hubio.</p>
					<button class="hb-btn" onclick={creer}>Create an app with Hubio</button>
				</div>
			{:else if catalogue}
				<div class="filtres" role="tablist" aria-label="Kinds">
					{#each filtres as f (f.id)}
						<button role="tab" aria-selected={sorte === f.id} class={['filtre', sorte === f.id && 'actif']} onclick={() => (sorte = f.id)}>{f.label}</button>
					{/each}
					<span class="etat" title={catalogue.expires_ms ? `Signed list valid until ${new Date(catalogue.expires_ms).toLocaleString('en-GB')}` : ''}>
						<ShieldCheckIcon class="size-3.5" color={!catalogue.expires_ms ? ink.faint : catalogue.expired ? ink.warn : ink.ok} data-n={n()} />
						{catalogue.registry || 'Registry'} · {!catalogue.expires_ms ? 'no signed list yet' : catalogue.expired ? 'list out of date' : 'signatures checked'} · {quand(catalogue.refreshed_ms)}
					</span>
				</div>
				{#if catalogue.expired}
					<p class="hb-hint">The signed list is out of date: check for updates before installing.</p>
				{/if}
				{#each catalogue.warnings ?? [] as w (w)}
					<p class="hb-hint">A publisher was set aside, its packages are hidden: {w}</p>
				{/each}
				{#if !catalogue.connected}
					<p class="hb-hint">The downloader (hubio-stored) isn't running: you see the last checked list, and can't install for now.</p>
				{/if}

				{#each groupes as g (g.kind)}
					<section>
						<h2 class="titre">{g.titre} <span>{g.sous}</span></h2>
						<ul class="cartes">
							{#each g.items as p (p.id)}
								<li class="carte">
									<AppIcon id={p.id} kind={p.kind} size="lg" />
									<div class="texte">
										<span class="nom">{p.name}</span>
										{#if p.summary}<span class="resume">{p.summary}</span>{/if}
										<span class="meta">
											<span class="editeur" title={p.official ? 'Published by the registry itself' : 'Publisher vouched for by the registry; signs its own packages'}>
												<BadgeCheckIcon class="size-3" color={ink.accent} data-n={n()} />
												{p.publisher}
											</span>
											<span class="hb-chip">{sorteNom[p.kind]}</span>
											<span class="fin">v{p.version} · {taille(p.size)}</span>
										</span>
										{#if notes[p.id]}
											{@const note = notes[p.id]}
											<span class="note">
												{note.text}
												{#if note.href}<a href={note.href}>{note.lien}</a>{/if}
											</span>
										{/if}
									</div>
									<div class="bouton">
										{#if p.blocked}
											<span class="statut" title={p.blocked}>Unavailable</span>
										{:else if p.update}
											<button class="hb-btn primary" disabled={!!enCours || !catalogue.connected || catalogue.expired} onclick={() => installer(p)}>
												{enCours === p.id ? 'Updating…' : 'Update'}
											</button>
										{:else if p.installed}
											<span class="statut">Installed</span>
										{:else}
											<button class="hb-btn" disabled={!!enCours || !catalogue.connected || catalogue.expired} onclick={() => installer(p)}>
												{enCours === p.id ? 'Installing…' : 'Install'}
											</button>
										{/if}
									</div>
								</li>
							{/each}
						</ul>
					</section>
				{/each}

				{#if paquets.length === 0}
					<p class="hb-hint vide">{catalogue.refreshed_ms ? 'The registry has nothing to offer yet.' : 'Nothing here yet: check the registry for packages.'}</p>
				{:else if visibles.length === 0}
					<p class="hb-hint vide">Nothing in the Store matches.</p>
				{/if}

				<button class="creer" onclick={creer}>
					<span class="creer-icone"><SparklesIcon class="size-5" color="rgb(255, 255, 255)" data-n={n()} /></span>
					<span class="texte">
						<span class="nom">Nothing fits?</span>
						<span class="resume">Hubio can make the app for you.</span>
					</span>
					<span class="hb-btn">Create</span>
				</button>
			{/if}

			{#if erreur || catalogue?.error}<p class="hb-error">{erreur || `Last check failed: ${catalogue?.error}`}</p>{/if}
		</div>
	</main>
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
		background-image: radial-gradient(56rem 28rem at 50% -10rem, rgb(142 150 255 / 0.1), transparent 70%);
	}
	.corps {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 2.5rem 2rem 8rem;
	}
	.colonne {
		width: min(72rem, 100%);
		margin: 0 auto;
	}
	.tete {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		flex-wrap: wrap;
	}
	.actions {
		display: flex;
		gap: 0.5rem;
	}
	.actions .hb-btn {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		text-decoration: none;
	}
	.tourne {
		animation: hb-spin 1s linear infinite;
	}
	.recherche {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: min(30rem, 100%);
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
	.filtres {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex-wrap: wrap;
		margin: 1.25rem 0 0.5rem;
	}
	.filtre {
		padding: 0.3125rem 0.875rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line);
		background: transparent;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		cursor: pointer;
	}
	.filtre:hover {
		color: var(--hb-text);
	}
	.filtre.actif {
		background: var(--hb-surface-strong);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.etat {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		margin-left: auto;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	section {
		margin-top: 2rem;
	}
	.titre {
		font-size: var(--hb-text-md);
		font-weight: 600;
		margin: 0 0 0.875rem;
	}
	.titre span {
		margin-left: 0.5rem;
		font-size: var(--hb-text-sm);
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.cartes {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(21rem, 1fr));
		gap: 0.875rem;
	}
	.carte,
	.creer {
		display: flex;
		align-items: center;
		gap: 1rem;
		padding: 1rem 1.125rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.texte {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.nom {
		font-weight: 600;
		font-size: var(--hb-text-md);
	}
	.resume {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		line-height: 1.4;
	}
	.meta {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex-wrap: wrap;
		margin-top: 0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.editeur {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--hb-accent);
	}
	.note {
		margin-top: 0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.note a {
		margin-left: 0.25rem;
		color: var(--hb-accent);
	}
	.bouton {
		flex: none;
	}
	.statut {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.creer {
		width: 100%;
		margin-top: 2rem;
		border-style: dashed;
		border-color: var(--hb-line-strong);
		background: transparent;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.creer-icone {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2.75rem;
		height: 2.75rem;
		border-radius: 0.875rem;
		background: linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240));
	}
	.vide {
		margin-top: 2rem;
	}
	.vide-store {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.75rem;
		max-width: 30rem;
		margin: 5rem auto 0;
		text-align: center;
	}
	.vide-store h2 {
		font-size: 1.125rem;
		font-weight: 600;
	}
	.vide-store p {
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		line-height: 1.5;
	}
	.vide-icone {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 4rem;
		height: 4rem;
		border-radius: 1.25rem;
		border: 1px dashed var(--hb-line-strong);
	}
</style>
