<script lang="ts">
	// Composants : les apps, les agents et les services de Hubio, au même
	// endroit et gérés de la même façon. Voir ce que chacun est (provenance,
	// état, droits, outils fournis), l'activer ou le désactiver, en installer
	// un depuis un dossier, le mettre à jour, le supprimer. Plus l'état des
	// services du système, que le cœur sonde sans les gérer (ils viennent avec
	// l'image). Le cœur vérifie tout (crates/hubio-core/src/components.rs) :
	// la page affiche ses erreurs.
	import { resolve } from '$app/paths';
	import { parametres } from '#lib/navigation.js';
	import { onMount } from 'svelte';
	import {
		core,
		type AppData,
		type ComponentView,
		type ComponentsOverview,
		type Origin,
		type SystemService
	} from '#lib';
	import PageBar from '#lib/components/PageBar.svelte';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import { ink } from '#lib/palette.js';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import PowerIcon from '@lucide/svelte/icons/power';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import ServerIcon from '@lucide/svelte/icons/server';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';

	const SORTES = [
		['app', 'Apps'],
		['agent', 'Agents'],
		['service', 'Services']
	] as const;
	const ORIGINES: Record<Origin, string> = {
		system: 'System',
		user: 'Made by you',
		external: 'External'
	};
	const ETATS = {
		enabled: ['Enabled', ''],
		disabled: ['Disabled', 'danger'],
		pending: ['Rights to approve', 'warn']
	} as const;
	const SYSTEME = {
		running: ['Running', 'accent'],
		unreachable: ['Unreachable', 'danger'],
		not_configured: ['Not set up', '']
	} as const;

	let vue = $state<ComponentsOverview | null>(null);
	// Ce qui est montré à droite : un composant, les services du système, ou
	// le formulaire d'installation.
	let choisi: string | null = $state(parametres().get('id'));
	let panneau: 'composant' | 'systeme' | 'installer' = $state(
		parametres().get('id') ? 'composant' : 'systeme'
	);
	let source = $state('~/');
	let erreur = $state('');
	let message = $state('');
	let confirmer = $state(false);
	let occupe = $state(false);
	// Les données propres de l'app choisie (clé-valeur, base), et la
	// confirmation avant de les effacer.
	let donnees = $state<AppData | null>(null);
	let effacer = $state(false);

	const detail = $derived(vue?.components.find((c) => c.id === choisi) ?? null);
	const groupes = $derived(
		SORTES.map(([kind, titre]) => ({
			kind,
			titre,
			liste: (vue?.components ?? [])
				.filter((c) => c.kind === kind)
				.sort(
					(a, b) =>
						ordre(a.origin) - ordre(b.origin) || a.name.localeCompare(b.name)
				)
		}))
	);
	$effect(() => {
		const c = detail;
		donnees = null;
		effacer = false;
		if (c?.kind === 'app') {
			core.appData(c.id).then(
				(d) => {
					if (choisi === c.id) donnees = d;
				},
				() => {}
			);
		}
	});

	const taille = (n: number) =>
		n < 1024
			? `${n} B`
			: n < 1024 * 1024
				? `${Math.round(n / 1024)} KiB`
				: `${(n / (1024 * 1024)).toFixed(1)} MiB`;

	async function surDonnees(f: () => Promise<AppData>, ok: string) {
		occupe = true;
		erreur = '';
		message = '';
		try {
			donnees = await f();
			message = ok;
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			occupe = false;
			effacer = false;
		}
	}

	const ordre = (o: Origin) => (o === 'user' ? 0 : o === 'external' ? 1 : 2);

	// Servo 0.8 refuse de réécrire une adresse hubio:// : sans gravité.
	function adresse(query: string) {
		// Routeur par fragment : réécrire l'adresse sortirait du routeur
		// (et Servo le refuse sur hubio://). Le choix n'est plus gardé dans l'adresse.
		void query;
	}

	async function charger() {
		vue = await core.componentsOverview();
	}

	function reset() {
		erreur = '';
		message = '';
		confirmer = false;
	}

	function voir(id: string) {
		reset();
		choisi = id;
		panneau = 'composant';
		adresse(`?id=${encodeURIComponent(id)}`);
	}

	function systeme() {
		reset();
		choisi = null;
		panneau = 'systeme';
		adresse('?');
	}

	function installer(depuis = '~/') {
		reset();
		choisi = null;
		source = depuis;
		panneau = 'installer';
	}

	async function agir(f: () => Promise<unknown>, ok: string) {
		occupe = true;
		erreur = '';
		message = '';
		try {
			await f();
			await charger();
			message = ok;
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			occupe = false;
			confirmer = false;
		}
	}

	function basculer(c: ComponentView) {
		agir(
			() => core.setComponentEnabled(c.id, !c.enabled),
			c.enabled
				? `${c.name} is disabled. It stays installed: you can turn it back on here.`
				: `${c.name} is enabled again.`
		);
	}

	async function lancerInstallation() {
		occupe = true;
		erreur = '';
		message = '';
		try {
			const c = await core.installComponent(source.trim());
			await charger();
			voir(c.id);
			message = c.pending_update
				? `v${c.pending_update.version} of ${c.name} can do more than the current version: it needs your approval below. v${c.version} stays in place.`
				: c.kind === 'app'
					? `${c.name} is installed. It has no rights until you approve them.`
					: c.state === 'disabled'
						? `${c.name} (v${c.version}) is installed, disabled: check its rights below, then enable it.`
						: `${c.name} is updated (v${c.version}).`;
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			occupe = false;
		}
	}

	async function supprimer(c: ComponentView) {
		if (!confirmer) {
			confirmer = true;
			return;
		}
		await agir(() => core.deleteComponent(c.id), `${c.name} is deleted.`);
		if (!erreur) {
			choisi = null;
			panneau = 'systeme';
			adresse('?');
		}
	}

	const sorte = (k: string) =>
		k === 'app' ? 'App' : k === 'agent' ? 'Agent' : 'Service (tools for agents)';
	const date = (ms: number) =>
		new Date(ms).toLocaleString('en-GB', { dateStyle: 'medium', timeStyle: 'short' });
	const outilsService = (c: ComponentView) =>
		(c.tools ?? []) as { name: string; description: string }[];
	const outilsAgent = (c: ComponentView) => (c.tools ?? []) as string[];

	onMount(() => {
		charger().catch((e) => (erreur = (e as Error).message));
	});
</script>

<div class="hb-page">
	<PageBar title="Components" note="Apps, agents and services: see them, manage them.">
		<button class="hb-btn primary" onclick={() => installer()}>
			<DownloadIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Install
		</button>
	</PageBar>

	<div class="hb-body side-left">
		<!-- La liste -->
		<nav class="hb-side">
			{#each groupes as g (g.kind)}
				<div class="flex flex-col gap-1">
					<h2 class="hb-label px-2 pb-1">
						{g.titre} <span class="compte">{g.liste.length}</span>
					</h2>
					{#each g.liste as c (c.id)}
						<button class={['hb-row', choisi === c.id && 'active', !c.enabled && 'eteint']} onclick={() => voir(c.id)}>
							<AppIcon id={c.id} kind={c.kind} size="sm" />
							<span class="min-w-0 flex-1">
								<span class="hb-row-title">{c.name}</span>
								<span class="hb-row-meta">
									{ORIGINES[c.origin]}{c.state !== 'enabled' ? ` · ${ETATS[c.state][0]}` : ''}{c.pending_update ? ' · update to approve' : ''}
								</span>
							</span>
						</button>
					{:else}
						<p class="hb-hint px-2">None.</p>
					{/each}
				</div>
			{/each}
			<div class="flex flex-col gap-1">
				<h2 class="hb-label px-2 pb-1">System</h2>
				<button class={['hb-row', panneau === 'systeme' && 'active']} onclick={systeme}>
					<span class="pastille"><ServerIcon class="size-4" color={ink.muted} strokeWidth={1.75} /></span>
					<span class="min-w-0 flex-1">
						<span class="hb-row-title">System services</span>
						<span class="hb-row-meta">Core, models, sandbox</span>
					</span>
				</button>
			</div>
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if erreur}<p class="hb-error">{erreur}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if panneau === 'installer'}
					<h1 class="hb-title">Install a component</h1>
					<p class="hb-text">
						An app, an agent or a service, from a folder in your home folder that contains its
						<span class="hb-mono">hubio.toml</span>. Hubio copies it to its own place and marks it
						“external”. The same component with a higher version updates it.
					</p>
					<div class="hb-field">
						<label class="hb-label" for="source">Folder</label>
						<input id="source" class="hb-input hb-mono" bind:value={source} placeholder="~/Downloads/my-service" autocomplete="off" />
					</div>
					<div class="flex gap-2">
						<button class="hb-btn primary" onclick={lancerInstallation} disabled={occupe || source.trim().length < 3}>
							Install
						</button>
						<button class="hb-btn quiet" onclick={systeme}>Cancel</button>
					</div>
					<p class="hb-hint">
						An installed app has no rights until you approve it. An agent or a service arrives
						disabled: you see its rights, then you enable it; each of its actions then goes
						through your autonomy rules. An installed agent is always declarative (its instructions
						in Markdown), never a program.
						{#if vue && !(vue.install.app && vue.install.agent && vue.install.service)}
							This core has no folder for:
							{SORTES.filter(([k]) => !vue?.install[k])
								.map(([, t]) => t.toLowerCase())
								.join(', ')}.
						{/if}
					</p>
				{:else if panneau === 'composant' && detail}
					{@const c = detail}
					<header class="flex items-center gap-3.5">
						<AppIcon id={c.id} kind={c.kind} />
						<div class="min-w-0 flex-1">
							<h1 class="hb-title">{c.name}</h1>
							<p class="hb-text">{sorte(c.kind)} · v{c.version}</p>
						</div>
					</header>

					<div class="flex flex-wrap gap-1.5">
						<span class="hb-chip">{ORIGINES[c.origin]}</span>
						<span class={['hb-chip', ETATS[c.state][1]]}>{ETATS[c.state][0]}</span>
						{#if c.essential}<span class="hb-chip accent">Essential</span>{/if}
					</div>

					{#if c.pending_update}
						{@const u = c.pending_update}
						<div class="hb-card attente flex flex-col gap-3 p-4">
							<p class="hb-text">
								<strong>v{u.version}</strong> can do more than v{c.version}, which is still in place:
							</p>
							<div class="flex flex-wrap gap-1">
								{#each u.added as cap, i (i)}<span class="hb-chip warn hb-mono">{cap}</span>{/each}
							</div>
							<div class="flex flex-wrap gap-2">
								<button class="hb-btn quiet" disabled={occupe}
									onclick={() => agir(() => core.resolveComponentUpdate(c.id, u.version, false), `${c.name} stays at v${c.version}.`)}>
									Deny
								</button>
								<button class="hb-btn primary" disabled={occupe}
									onclick={() => agir(() => core.resolveComponentUpdate(c.id, u.version, true), `${c.name} moves to v${u.version}.`)}>
									<ShieldCheckIcon class="size-3.5" color={ink.onLight} /> Allow and update
								</button>
							</div>
						</div>
					{/if}

					<div class="flex flex-wrap gap-2">
						{#if !c.essential}
							<button class="hb-btn" onclick={() => basculer(c)} disabled={occupe}>
								<PowerIcon class="size-3.5" color={c.enabled ? ink.muted : ink.ok} />
								{c.enabled ? 'Disable' : 'Enable'}
							</button>
						{/if}
						{#if c.kind === 'app' && c.state === 'pending'}
							<button class="hb-btn primary" disabled={occupe}
								onclick={() => agir(() => core.approveApp(c.id), `${c.name}'s rights are approved.`)}>
								<ShieldCheckIcon class="size-3.5" color={ink.onLight} /> Approve its rights
							</button>
						{/if}
						{#if c.kind === 'agent'}
							<a class="hb-btn" href={resolve('/agents/manage') + '?id=' + encodeURIComponent(c.id)}>
								<PencilIcon class="size-3.5" color={ink.text} />
								{c.origin === 'user' ? 'Edit' : 'Instructions'}
							</a>
						{/if}
						{#if c.origin === 'external' && c.installed}
							<button class="hb-btn" onclick={() => installer(c.installed?.source)}>
								<RefreshCwIcon class="size-3.5" color={ink.text} /> Update
							</button>
						{/if}
						{#if c.origin !== 'system'}
							<button class={['hb-btn', confirmer ? 'danger' : 'quiet']} onclick={() => supprimer(c)} disabled={occupe}>
								<Trash2Icon class="size-3.5" color={confirmer ? ink.danger : ink.muted} />
								{confirmer ? 'Confirm deletion' : 'Delete'}
							</button>
						{/if}
					</div>

					<dl class="fiche">
						<dt>Identifier</dt>
						<dd class="hb-mono">{c.id}</dd>
						<dt>Origin</dt>
						<dd>
							{#if c.origin === 'system'}Ships with Hubio: it can't be deleted, only disabled.
							{:else if c.origin === 'user'}Made by you (or by an agent, at your request).
							{:else if c.installed}Installed from <span class="hb-mono">{c.installed.source}</span> on
								{date(c.installed.installed_ms)}.
							{:else}Installed from another source.{/if}
						</dd>
						{#if c.kind === 'service'}
							<dt>Tools provided</dt>
							<dd class="flex flex-col gap-1.5">
								{#each outilsService(c) as t (t.name)}
									<span class="flex items-start gap-2"
										><span class="hb-chip hb-mono">{t.name}</span>
										<span class="hb-hint">{t.description}</span></span
									>
								{:else}none{/each}
								{#if !c.enabled}<span class="hb-hint">Disabled: agents no longer see these tools.</span>{/if}
							</dd>
							<dt>Runtime</dt>
							<dd>{c.runtime === 'wasm' ? 'WebAssembly, isolated (Wasmtime)' : c.runtime}</dd>
						{/if}
						{#if c.kind === 'agent'}
							<dt>Tasks</dt>
							<dd>{c.tasks?.total ?? 0} in total, {c.tasks?.active ?? 0} running</dd>
							<dt>Tools used</dt>
							<dd class="flex flex-wrap gap-1">
								{#each outilsAgent(c) as t, i (i)}<span class="hb-chip hb-mono">{t}</span>{:else}all those its rights allow{/each}
							</dd>
						{/if}
						<dt>Rights</dt>
						<dd class="flex flex-wrap gap-1">
							{#each c.capabilities as cap, i (i)}<span class="hb-chip hb-mono">{cap}</span>{:else}none{/each}
						</dd>
						<dt>Provides</dt>
						<dd class="hb-mono">{c.provides.join(', ') || '—'}</dd>
						{#if c.kind === 'app' && donnees}
							<dt>Its data</dt>
							<dd class="flex flex-col gap-1.5">
								<span
									>Settings and state: {taille(donnees.kv.bytes)} of {taille(donnees.kv.quota)} ·
									Database: {taille(donnees.db.bytes)} of {taille(donnees.db.quota)}</span
								>
								<span class="hb-hint"
									>Kept by Hubio for this app only, apart from your files. A copy is saved each day, for
									7 days.</span
								>
								{#if donnees.snapshots.length || donnees.before_restore}
									<span class="flex flex-wrap items-center gap-1">
										<span class="hb-hint">Restore as it was on</span>
										{#each donnees.snapshots as s (s.id)}
											<button
												class="hb-btn quiet"
												disabled={occupe}
												onclick={() =>
													surDonnees(
														() => core.restoreAppData(c.id, s.id),
														`${c.name}'s data is back as it was on ${s.date}.`
													)}>{s.date}</button
											>
										{/each}
										{#if donnees.before_restore}
											<button
												class="hb-btn quiet"
												disabled={occupe}
												onclick={() =>
													surDonnees(
														() => core.restoreAppData(c.id, 'before-restore'),
														`${c.name}'s data is back as it was before the last restore.`
													)}>before the last restore</button
											>
										{/if}
									</span>
								{/if}
								{#if donnees.kv.bytes || donnees.db.bytes || donnees.snapshots.length}
									<span>
										<button
											class={['hb-btn', effacer ? 'danger' : 'quiet']}
											disabled={occupe}
											onclick={() =>
												effacer
													? surDonnees(() => core.clearAppData(c.id), `${c.name}'s data is cleared.`)
													: (effacer = true)}
										>
											<Trash2Icon size={14} />
											{effacer ? 'Confirm: clear its data and copies' : 'Clear its data'}
										</button>
									</span>
								{/if}
							</dd>
						{/if}
					</dl>
					{#if c.kind === 'app' && c.state === 'pending'}
						<p class="hb-hint">Until you approve its rights, the app reads and changes nothing.</p>
					{/if}
				{:else}
					<h1 class="hb-title">System services</h1>
					<p class="hb-text">
						They ship with Hubio and run all the time; the core checks on them here. Installable
						services are in the list: tools that agents can use.
					</p>
					<div class="flex flex-col">
						{#each vue?.system ?? [] as s (s.id)}
							{@const e = SYSTEME[(s as SystemService).state]}
							<div class="ligne">
								<div class="min-w-0 flex-1">
									<p class="hb-row-title">{s.name} <span class="hb-mono hb-hint">{s.id}</span></p>
									<p class="hb-hint">{s.role} · {s.detail}</p>
								</div>
								<span class={['hb-chip', e[1]]}>{e[0]}</span>
							</div>
						{/each}
					</div>
				{/if}
			</div>
		</main>
	</div>
</div>

<style>
	.compte {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.attente {
		border-style: dashed;
		border-color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.eteint {
		opacity: 0.55;
	}
	.pastille {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.75rem;
		height: 1.75rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface-hover);
		flex: none;
	}
	.fiche {
		display: grid;
		grid-template-columns: 10rem minmax(0, 1fr);
		font-size: var(--hb-text-sm);
	}
	.fiche dt,
	.fiche dd {
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.fiche dt {
		color: var(--hb-text-2);
	}
	.ligne {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.75rem 0;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
</style>
