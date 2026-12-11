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
		system: 'Système',
		user: 'Créé par toi',
		external: 'Externe'
	};
	const ETATS = {
		enabled: ['Activé', ''],
		disabled: ['Désactivé', 'danger'],
		pending: ['Droits à approuver', 'warn']
	} as const;
	const SYSTEME = {
		running: ['En marche', 'accent'],
		unreachable: ['Injoignable', 'danger'],
		not_configured: ['Non configuré', '']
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
				? `${c.name} est désactivé. Il reste installé : tu peux le réactiver ici.`
				: `${c.name} est réactivé.`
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
				? `La v${c.pending_update.version} de ${c.name} peut faire plus que la version en place : elle attend ton accord ci-dessous. La v${c.version} reste en place.`
				: c.kind === 'app'
					? `${c.name} est installée. Elle n’a aucun droit tant que tu ne les as pas approuvés.`
					: c.state === 'disabled'
						? `${c.name} (v${c.version}) est installé, désactivé : vérifie ses droits ci-dessous, puis active-le.`
						: `${c.name} est mis à jour (v${c.version}).`;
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
		await agir(() => core.deleteComponent(c.id), `${c.name} est supprimé.`);
		if (!erreur) {
			choisi = null;
			panneau = 'systeme';
			adresse('?');
		}
	}

	const sorte = (k: string) =>
		k === 'app' ? 'App' : k === 'agent' ? 'Agent' : 'Service (outils pour les agents)';
	const date = (ms: number) =>
		new Date(ms).toLocaleString('fr-FR', { dateStyle: 'medium', timeStyle: 'short' });
	const outilsService = (c: ComponentView) =>
		(c.tools ?? []) as { name: string; description: string }[];
	const outilsAgent = (c: ComponentView) => (c.tools ?? []) as string[];

	onMount(() => {
		charger().catch((e) => (erreur = (e as Error).message));
	});
</script>

<div class="hb-page">
	<PageBar title="Composants" note="Apps, agents et services : les voir, les gérer.">
		<button class="hb-btn primary" onclick={() => installer()}>
			<DownloadIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Installer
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
									{ORIGINES[c.origin]}{c.state !== 'enabled' ? ` · ${ETATS[c.state][0]}` : ''}{c.pending_update ? ' · mise à jour à approuver' : ''}
								</span>
							</span>
						</button>
					{:else}
						<p class="hb-hint px-2">Aucun.</p>
					{/each}
				</div>
			{/each}
			<div class="flex flex-col gap-1">
				<h2 class="hb-label px-2 pb-1">Système</h2>
				<button class={['hb-row', panneau === 'systeme' && 'active']} onclick={systeme}>
					<span class="pastille"><ServerIcon class="size-4" color={ink.muted} strokeWidth={1.75} /></span>
					<span class="min-w-0 flex-1">
						<span class="hb-row-title">Services du système</span>
						<span class="hb-row-meta">Cœur, modèles, bac à sable</span>
					</span>
				</button>
			</div>
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if erreur}<p class="hb-error">{erreur}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if panneau === 'installer'}
					<h1 class="hb-title">Installer un composant</h1>
					<p class="hb-text">
						Une app, un agent ou un service, depuis un dossier de ton dossier personnel qui contient
						son <span class="hb-mono">hubio.toml</span>. Hubio le copie chez lui et le marque
						« externe ». Le même composant en version plus grande le met à jour.
					</p>
					<div class="hb-field">
						<label class="hb-label" for="source">Dossier</label>
						<input id="source" class="hb-input hb-mono" bind:value={source} placeholder="~/Téléchargements/mon-service" autocomplete="off" />
					</div>
					<div class="flex gap-2">
						<button class="hb-btn primary" onclick={lancerInstallation} disabled={occupe || source.trim().length < 3}>
							Installer
						</button>
						<button class="hb-btn quiet" onclick={systeme}>Annuler</button>
					</div>
					<p class="hb-hint">
						Une app installée n’a aucun droit avant ton approbation. Un agent ou un service arrive
						désactivé : tu vois ses droits, puis tu l’actives ; chacune de ses actions passe ensuite
						par tes règles d’autonomie. Un agent installé est toujours déclaratif (ses instructions
						en Markdown), jamais un programme.
						{#if vue && !(vue.install.app && vue.install.agent && vue.install.service)}
							Ce cœur n’a pas de dossier pour :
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
						{#if c.essential}<span class="hb-chip accent">Essentiel</span>{/if}
					</div>

					{#if c.pending_update}
						{@const u = c.pending_update}
						<div class="hb-card attente flex flex-col gap-3 p-4">
							<p class="hb-text">
								La <strong>v{u.version}</strong> peut faire plus que la v{c.version}, toujours en place :
							</p>
							<div class="flex flex-wrap gap-1">
								{#each u.added as cap, i (i)}<span class="hb-chip warn hb-mono">{cap}</span>{/each}
							</div>
							<div class="flex flex-wrap gap-2">
								<button class="hb-btn quiet" disabled={occupe}
									onclick={() => agir(() => core.resolveComponentUpdate(c.id, u.version, false), `${c.name} reste en v${c.version}.`)}>
									Refuser
								</button>
								<button class="hb-btn primary" disabled={occupe}
									onclick={() => agir(() => core.resolveComponentUpdate(c.id, u.version, true), `${c.name} passe en v${u.version}.`)}>
									<ShieldCheckIcon class="size-3.5" color={ink.onLight} /> Autoriser et mettre à jour
								</button>
							</div>
						</div>
					{/if}

					<div class="flex flex-wrap gap-2">
						{#if !c.essential}
							<button class="hb-btn" onclick={() => basculer(c)} disabled={occupe}>
								<PowerIcon class="size-3.5" color={c.enabled ? ink.muted : ink.ok} />
								{c.enabled ? 'Désactiver' : 'Activer'}
							</button>
						{/if}
						{#if c.kind === 'app' && c.state === 'pending'}
							<button class="hb-btn primary" disabled={occupe}
								onclick={() => agir(() => core.approveApp(c.id), `Les droits de ${c.name} sont approuvés.`)}>
								<ShieldCheckIcon class="size-3.5" color={ink.onLight} /> Approuver ses droits
							</button>
						{/if}
						{#if c.kind === 'agent'}
							<a class="hb-btn" href={resolve('/agents/manage') + '?id=' + encodeURIComponent(c.id)}>
								<PencilIcon class="size-3.5" color={ink.text} />
								{c.origin === 'user' ? 'Modifier' : 'Instructions'}
							</a>
						{/if}
						{#if c.origin === 'external' && c.installed}
							<button class="hb-btn" onclick={() => installer(c.installed?.source)}>
								<RefreshCwIcon class="size-3.5" color={ink.text} /> Mettre à jour
							</button>
						{/if}
						{#if c.origin !== 'system'}
							<button class={['hb-btn', confirmer ? 'danger' : 'quiet']} onclick={() => supprimer(c)} disabled={occupe}>
								<Trash2Icon class="size-3.5" color={confirmer ? ink.danger : ink.muted} />
								{confirmer ? 'Confirmer la suppression' : 'Supprimer'}
							</button>
						{/if}
					</div>

					<dl class="fiche">
						<dt>Identifiant</dt>
						<dd class="hb-mono">{c.id}</dd>
						<dt>Provenance</dt>
						<dd>
							{#if c.origin === 'system'}Livré avec Hubio : il ne se supprime pas, il se désactive.
							{:else if c.origin === 'user'}Créé par toi (ou par un agent, à ta demande).
							{:else if c.installed}Installé depuis <span class="hb-mono">{c.installed.source}</span>, le
								{date(c.installed.installed_ms)}.
							{:else}Installé depuis une autre source.{/if}
						</dd>
						{#if c.kind === 'service'}
							<dt>Outils fournis</dt>
							<dd class="flex flex-col gap-1.5">
								{#each outilsService(c) as t (t.name)}
									<span class="flex items-start gap-2"
										><span class="hb-chip hb-mono">{t.name}</span>
										<span class="hb-hint">{t.description}</span></span
									>
								{:else}aucun{/each}
								{#if !c.enabled}<span class="hb-hint">Désactivé : les agents ne voient plus ces outils.</span>{/if}
							</dd>
							<dt>Exécution</dt>
							<dd>{c.runtime === 'wasm' ? 'WebAssembly, isolé (Wasmtime)' : c.runtime}</dd>
						{/if}
						{#if c.kind === 'agent'}
							<dt>Tâches</dt>
							<dd>{c.tasks?.total ?? 0} au total, {c.tasks?.active ?? 0} en cours</dd>
							<dt>Outils utilisés</dt>
							<dd class="flex flex-wrap gap-1">
								{#each outilsAgent(c) as t, i (i)}<span class="hb-chip hb-mono">{t}</span>{:else}tous ceux que ses droits permettent{/each}
							</dd>
						{/if}
						<dt>Droits</dt>
						<dd class="flex flex-wrap gap-1">
							{#each c.capabilities as cap, i (i)}<span class="hb-chip hb-mono">{cap}</span>{:else}aucun{/each}
						</dd>
						<dt>Fournit</dt>
						<dd class="hb-mono">{c.provides.join(', ') || '—'}</dd>
					</dl>
					{#if c.kind === 'app' && c.state === 'pending'}
						<p class="hb-hint">Tant que tu n’as pas approuvé ses droits, l’app ne lit ni ne modifie rien.</p>
					{/if}
				{:else}
					<h1 class="hb-title">Services du système</h1>
					<p class="hb-text">
						Ils viennent avec Hubio et tournent en permanence ; le cœur les sonde ici. Les services
						installables, eux, sont dans la liste : des outils que les agents peuvent utiliser.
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
