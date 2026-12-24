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
	import { ink } from '#lib/palette.svelte.js';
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

	let catalog: StoreCatalog | null = $state(memo.store);
	let filter = $state('');
	let searchActive = $state(false);
	let kind: 'all' | 'app' | 'agent' | 'service' | 'updates' = $state('all');
	let refreshing = $state(false);
	let running = $state('');
	let error = $state('');
	/** Après une installation : ce qu'il reste à faire, par paquet. */
	let notes: Record<string, { text: string; href?: string; link?: string }> = $state({});
	let refreshedOnce = false;

	const stripAccents = (s: string) =>
		s
			.normalize('NFD')
			.replace(/[̀-ͯ]/g, '')
			.toLowerCase();

	const packages = $derived(catalog?.packages ?? []);
	const updates = $derived(packages.filter((p) => p.update));
	const visible = $derived(
		packages
			.filter((p) =>
				kind === 'all' ? true : kind === 'updates' ? p.update : p.kind === kind
			)
			.filter((p) => {
				const f = stripAccents(filter.trim());
				return !f || stripAccents(`${p.name} ${p.summary} ${p.publisher}`).includes(f);
			})
			.sort((a, b) => a.name.localeCompare(b.name, 'en'))
	);
	const groups = $derived(
		(
			[
				['app', 'Apps', 'open full screen, and some can serve as a view in a hub'],
				['agent', 'Agents', 'work for you, within the rights you give them'],
				['service', 'Services', 'tools for your agents and apps, no interface']
			] as const
		)
			.map(([kind, title, sub]) => ({ kind, title, sub, items: visible.filter((p) => p.kind === kind) }))
			.filter((g) => g.items.length > 0)
	);

	const filters = $derived([
		{ id: 'all', label: 'All' },
		{ id: 'app', label: 'Apps' },
		{ id: 'agent', label: 'Agents' },
		{ id: 'service', label: 'Services' },
		...(updates.length ? [{ id: 'updates', label: `Updates · ${updates.length}` }] : [])
	] as { id: typeof kind; label: string }[]);

	function when(ms: number | null | undefined): string {
		if (!ms) return 'never checked';
		const min = Math.round((Date.now() - ms) / 60000);
		if (min < 1) return 'checked just now';
		if (min < 60) return `checked ${min} min ago`;
		return `checked at ${new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`;
	}

	function size(bytes: number): string {
		if (bytes < 1024) return `${bytes} B`;
		if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
		return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
	}

	const kindName = { app: 'app', agent: 'agent', service: 'service' } as const;

	async function read() {
		try {
			const c = await core.storeCatalog();
			memo.store = c;
			if (JSON.stringify(c) !== JSON.stringify(catalog)) catalog = c;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function refreshCatalog() {
		refreshing = true;
		error = '';
		try {
			catalog = memo.store = await core.storeRefresh();
		} catch (e) {
			error = `Check failed: ${(e as Error).message}`;
			await read();
		} finally {
			refreshing = false;
		}
	}

	async function install(p: StorePackage) {
		running = p.id;
		error = '';
		try {
			const v = await core.storeInstall(p.id);
			if (v.pending_update) {
				notes[p.id] = {
					text: `Version ${v.pending_update.version} can do more than ${v.version}: approve it first.`,
					href: resolve('/components'),
					link: 'Review in Components'
				};
			} else if (v.kind === 'app') {
				notes[p.id] = { text: v.approved ? 'Installed.' : 'Installed. It says what it asks for when you first open it.' };
			} else {
				notes[p.id] = {
					text: `Installed and turned off: check what it can do, then turn it on.`,
					href: resolve('/components'),
					link: 'Review in Components'
				};
			}
			await read();
		} catch (e) {
			notes[p.id] = { text: (e as Error).message };
		} finally {
			running = '';
		}
	}

	function create() {
		session.draft = 'Make me an app that ';
		setTimeout(() => session.focus(), 0);
	}

	/** La boîte du contenu, où se centre la barre d'intention. */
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
		read().then(() => {
			// Une fois par session : le catalogue du registre, s'il n'a jamais
			// été vérifié depuis le démarrage du cœur.
			if (!refreshedOnce && catalog?.configured && catalog.connected && !catalog.refreshed_ms) {
				refreshedOnce = true;
				refreshCatalog();
			}
		});
		measure();
		const polling = setInterval(() => {
			read();
			measure();
		}, 5000);
		window.addEventListener('resize', measure);
		return () => {
			clearInterval(polling);
			window.removeEventListener('resize', measure);
		};
	});

	let number = 0;
	const n = () => ++number;
</script>

<div class="page">
	<main class="body">
		<div class="column" bind:this={column}>
			<div class="head">
				<div class="search" class:focus={searchActive}>
					<SearchIcon class="size-3.5" color={ink.faint} data-n={n()} />
					<input
						bind:value={filter}
						placeholder="Search for an app, an agent, a service…"
						aria-label="Search the Store"
						autocomplete="off"
						onfocus={() => (searchActive = true)}
						onblur={() => (searchActive = false)}
					/>
				</div>
				<div class="actions">
					{#if catalog?.configured}
						<button class="hb-btn quiet" onclick={refreshCatalog} disabled={refreshing || !catalog.connected} title="Check the registry for new packages">
							<span class={['inline-flex', refreshing && 'spinning']}><RefreshCwIcon class="size-3.5" color={ink.muted} data-n={n()} /></span>
							{refreshing ? 'Checking…' : 'Check for updates'}
						</button>
					{/if}
					<a class="hb-btn quiet" href={resolve('/components')}>
						<BlocksIcon class="size-3.5" color={ink.muted} data-n={n()} />
						Manage in Components
					</a>
				</div>
			</div>

			{#if catalog && !catalog.configured}
				<div class="empty-store">
					<span class="empty-icon"><StoreIcon class="size-7" color={ink.muted} strokeWidth={1.5} data-n={n()} /></span>
					<h2>The Store isn't set up on this machine</h2>
					<p>Hubio needs the registry's root key (shipped with the system image) to check what it installs. Until then, you can still create apps with Hubio.</p>
					<button class="hb-btn" onclick={create}>Create an app with Hubio</button>
				</div>
			{:else if catalog}
				<div class="filters" role="tablist" aria-label="Kinds">
					{#each filters as f (f.id)}
						<button role="tab" aria-selected={kind === f.id} class={['filter-field', kind === f.id && 'active']} onclick={() => (kind = f.id)}>{f.label}</button>
					{/each}
					<span class="status" title={catalog.expires_ms ? `Signed list valid until ${new Date(catalog.expires_ms).toLocaleString('en-GB')}` : ''}>
						<ShieldCheckIcon class="size-3.5" color={!catalog.expires_ms ? ink.faint : catalog.expired ? ink.warn : ink.ok} data-n={n()} />
						{catalog.registry || 'Registry'} · {!catalog.expires_ms ? 'no signed list yet' : catalog.expired ? 'list out of date' : 'signatures checked'} · {when(catalog.refreshed_ms)}
					</span>
				</div>
				{#if catalog.expired}
					<p class="hb-hint">The signed list is out of date: check for updates before installing.</p>
				{/if}
				{#each catalog.warnings ?? [] as w (w)}
					<p class="hb-hint">A publisher was set aside, its packages are hidden: {w}</p>
				{/each}
				{#if !catalog.connected}
					<p class="hb-hint">The downloader (hubio-stored) isn't running: you see the last checked list, and can't install for now.</p>
				{/if}

				{#each groups as g (g.kind)}
					<section>
						<h2 class="title">{g.title} <span>{g.sub}</span></h2>
						<ul class="cards">
							{#each g.items as p (p.id)}
								<li class="card">
									<AppIcon id={p.id} kind={p.kind} size="lg" />
									<div class="text">
										<span class="name">{p.name}</span>
										{#if p.summary}<span class="resume">{p.summary}</span>{/if}
										<span class="meta">
											<span class="editor" title={p.official ? 'Published by the registry itself' : 'Publisher vouched for by the registry; signs its own packages'}>
												<BadgeCheckIcon class="size-3" color={ink.accent} data-n={n()} />
												{p.publisher}
											</span>
											<span class="hb-chip">{kindName[p.kind]}</span>
											<span class="end">v{p.version} · {size(p.size)}</span>
										</span>
										{#if notes[p.id]}
											{@const note = notes[p.id]}
											<span class="note">
												{note.text}
												{#if note.href}<a href={note.href}>{note.link}</a>{/if}
											</span>
										{/if}
									</div>
									<div class="button">
										{#if p.blocked}
											<span class="status-text" title={p.blocked}>Unavailable</span>
										{:else if p.update}
											<button class="hb-btn primary" disabled={!!running || !catalog.connected || catalog.expired} onclick={() => install(p)}>
												{running === p.id ? 'Updating…' : 'Update'}
											</button>
										{:else if p.installed}
											{#if p.kind === 'app'}
												<!-- Its rights, if it still waits for them, are asked there. -->
												<a class="hb-btn" href={resolve('/app') + '?id=' + encodeURIComponent(p.id)}>Open</a>
											{:else}
												<span class="status-text">Installed</span>
											{/if}
										{:else}
											<button class="hb-btn" disabled={!!running || !catalog.connected || catalog.expired} onclick={() => install(p)}>
												{running === p.id ? 'Installing…' : 'Install'}
											</button>
										{/if}
									</div>
								</li>
							{/each}
						</ul>
					</section>
				{/each}

				{#if packages.length === 0}
					<p class="hb-hint empty">{catalog.refreshed_ms ? 'The registry has nothing to offer yet.' : 'Nothing here yet: check the registry for packages.'}</p>
				{:else if visible.length === 0}
					<p class="hb-hint empty">Nothing in the Store matches.</p>
				{/if}

				<button class="create" onclick={create}>
					<span class="create-icon"><SparklesIcon class="size-5" color="rgb(255, 255, 255)" data-n={n()} /></span>
					<span class="text">
						<span class="name">Nothing fits?</span>
						<span class="resume">Hubio can make the app for you.</span>
					</span>
					<span class="hb-btn">Create</span>
				</button>
			{/if}

			{#if error || catalog?.error}<p class="hb-error">{error || `Last check failed: ${catalog?.error}`}</p>{/if}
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
		background-image: var(--hb-backdrop);
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 2.5rem 2rem 8rem;
	}
	.column {
		width: min(72rem, 100%);
		margin: 0 auto;
	}
	.head {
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
	.spinning {
		animation: hb-spin 1s linear infinite;
	}
	.search {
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
	.filters {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex-wrap: wrap;
		margin: 1.25rem 0 0.5rem;
	}
	.filter-field {
		padding: 0.3125rem 0.875rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line);
		background: transparent;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		cursor: pointer;
	}
	.filter-field:hover {
		color: var(--hb-text);
	}
	.filter-field.active {
		background: var(--hb-surface-strong);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.status {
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
	.title {
		font-size: var(--hb-text-md);
		font-weight: 600;
		margin: 0 0 0.875rem;
	}
	.title span {
		margin-left: 0.5rem;
		font-size: var(--hb-text-sm);
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(21rem, 1fr));
		gap: 0.875rem;
	}
	.card,
	.create {
		display: flex;
		align-items: center;
		gap: 1rem;
		padding: 1rem 1.125rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.name {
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
	.editor {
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
	.button {
		flex: none;
	}
	.status-text {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.create {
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
	.create-icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2.75rem;
		height: 2.75rem;
		border-radius: 0.875rem;
		background: var(--hb-mark);
	}
	.empty {
		margin-top: 2rem;
	}
	.empty-store {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.75rem;
		max-width: 30rem;
		margin: 5rem auto 0;
		text-align: center;
	}
	.empty-store h2 {
		font-size: 1.125rem;
		font-weight: 600;
	}
	.empty-store p {
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		line-height: 1.5;
	}
	.empty-icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 4rem;
		height: 4rem;
		border-radius: 1.25rem;
		border: 1px dashed var(--hb-line-strong);
	}
</style>
