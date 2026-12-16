<script lang="ts">
	// Settings › Safety (décision 45, docs/securite.md) : le curseur
	// Strict / Balanced / Open, puis chaque case. Les étiquettes restent
	// toujours calculées et montrées ; ici se règle seulement ce qu'elles
	// déclenchent. Le cœur valide tout et refuse une case rouge sans
	// confirmation (`needs_confirmation`) : la page ne fait que la montrer.
	import { onMount } from 'svelte';
	import {
		core,
		type LabelSource,
		type ModelSource,
		type SafetyCell,
		type SafetyChoice,
		type SafetyProfile,
		type SafetyRisk,
		type SafetyRule,
		type SafetyView
	} from '#lib';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';

	let { focus = '' }: { focus?: string } = $props();

	let vue = $state<SafetyView | null>(null);
	let erreur = $state('');
	let message = $state('');
	type Changement = Parameters<typeof core.setSafety>[0];
	/** Un changement rouge en attente de confirmation : `id` dit où
	 *  l'afficher (une case, ou `labels` pour les sources d'étiquettes). */
	let aConfirmer = $state<{ id: string; label: string; risks: SafetyRisk[]; change: Changement } | null>(
		null
	);

	const PROFILS: [SafetyProfile, string, string][] = [
		['strict', 'Strict', 'Agents ask before almost anything. Nothing private or untrusted reaches the cloud.'],
		['balanced', 'Balanced', 'The default. Agents ask before changing your files; private content stays on this machine.'],
		['open', 'Open', 'Everything allowed, in the cloud too, memory included. Never switches to the local model by itself. For testing, or if you want no interruptions.']
	];

	const CHOIX: Record<SafetyChoice, string> = {
		allow: 'Allow',
		ask: 'Ask me',
		deny: 'Never',
		cloud: 'Cloud',
		local_first: 'Local first',
		local_only: 'Local only',
		switch_to_local: 'Switch to local',
		stop: 'Stop',
		wait: 'Wait and retry'
	};

	type Ligne = [id: string, titre: string, aide: string];
	const GROUPES: [string, string, Ligne[]][] = [
		[
			'What agents can do',
			'When nothing they read is private or untrusted.',
			[
				['base.write', 'Create and edit files', 'Write, rename and move files and folders.'],
				['base.delete', 'Delete files', 'Moved to the trash, and can be undone.'],
				['base.shell', 'Run commands', 'In the sandbox, away from your files.'],
				['base.delegate', 'Start threads', 'Hand part of the work to another agent.'],
				['base.apps', 'Create apps', 'Apps get no rights until you approve them.'],
				['base.hubs', 'Organise hubs', 'Create, rename and fill hubs, attach a thread to a hub.'],
				['base.agents', 'Agents and components', 'Create, change or delete agents; install components.'],
				['base.network', 'Send to the network', 'Any request an agent sends out.']
			]
		],
		[
			'Untrusted content',
			'After a task read something you did not write (a download, a page, a note written by an agent).',
			[
				['untrusted.write', 'Create and edit files', ''],
				['untrusted.shell', 'Run commands', ''],
				['untrusted.destructive', 'Delete, or start threads', ''],
				['untrusted.agents', 'Agents and components', ''],
				['untrusted.network', 'Send to the network', ''],
				['untrusted.undo', 'Undo its own changes', ''],
				[
					'untrusted.hubio_read',
					'Hubio reads it itself',
					'To answer you about a note an agent wrote or a page a thread read. Hubio can’t start threads for the rest of that reply.'
				]
			]
		],
		[
			'Private content',
			'After a task read your personal files.',
			[
				['private.network', 'Send to the network', ''],
				['both.network', 'Send to the network, after untrusted content too', 'The combination used to leak data.']
			]
		],
		[
			'Model',
			'Where agents think. “Local only” without a local model asks you first for a private task.',
			[
				['model.private', 'Private task', 'Your files’ content would go to the cloud provider.'],
				['model.untrusted', 'Untrusted task', '“Local first” uses the cloud when there is no local model.'],
				['model.both', 'Private and untrusted task', ''],
				['model.spend_cap', 'Daily cloud spend reached', 'Settings › Limits.'],
				['model.quota', 'Provider quota reached', 'The provider refuses for now (too many requests, free tier used up).'],
				['model.offline', 'Cloud unreachable', 'No network, or the provider does not answer.']
			]
		]
	];

	const cases = $derived(new Map((vue?.cells ?? []).map((c) => [c.id, c])));

	async function charger() {
		try {
			vue = await core.getSafety();
		} catch (e) {
			erreur = String(e);
		}
	}

	async function envoyer(change: Changement, quoi: { id: string; label: string } | null) {
		erreur = '';
		message = '';
		try {
			const r = await core.setSafety(change);
			if ('needs_confirmation' in r) {
				if (quoi) aConfirmer = { ...quoi, risks: r.needs_confirmation, change };
				else erreur = 'This change needs a confirmation: change the red settings one by one.';
				return false;
			}
			vue = r;
			aConfirmer = null;
			message = 'Saved.';
			return true;
		} catch (e) {
			erreur = String(e);
			return false;
		}
	}

	const choisirProfil = (profile: SafetyProfile) => envoyer({ profile }, null);
	const leverRouges = () => envoyer({ lift_red: true, confirm_red: true }, null);
	const garderRouges = () => envoyer({ lift_red: false }, null);
	function choisir(c: SafetyCell, value: SafetyChoice) {
		if (value === c.value) return;
		envoyer({ overrides: { [c.id]: value } }, { id: c.id, label: `${CHOIX[value]} anyway` });
	}
	async function confirmer() {
		if (!aConfirmer) return;
		const sources = aConfirmer.id === 'labels';
		if ((await envoyer({ ...aConfirmer.change, confirm_red: true }, null)) && sources) {
			dossier = '';
			prive = 'leave';
			nonFiable = 'leave';
		}
	}
	const remettre = (c: SafetyCell) =>
		envoyer({ overrides: { [c.id]: null } }, { id: c.id, label: `${CHOIX[c.profile_value]} anyway` });

	// --- Exceptions et sources d'étiquettes (S3) ---------------------------

	const ORIGINE: Record<string, string> = {
		system: 'Built in',
		'policy.toml': 'Set by policy.toml'
	};
	const DECISION: Record<SafetyRule['decision'], string> = { allow: 'Allow', ask: 'Ask me', deny: 'Never' };

	const miennes = $derived((vue?.rules ?? []).filter((r) => r.origin === 'settings'));
	const sources = $derived((vue?.label_sources ?? []).filter((l) => l.origin === 'settings'));
	const propre = (r: SafetyRule): SafetyRule => ({
		capability: r.capability,
		decision: r.decision,
		...(r.agent ? { agent: r.agent } : {})
	});
	const propreSource = (l: LabelSource): LabelSource => ({ scope: l.scope, add: l.add, remove: l.remove });

	/** Ce qu'une source fait, en clair. */
	function effet(l: LabelSource): string {
		const parts: string[] = [];
		if (l.add.length) parts.push('marks it ' + l.add.join(' and '));
		if (l.remove.length) parts.push('not ' + l.remove.join(' nor '));
		return parts.join(', ');
	}

	let nouvelle = $state<{ capability: string; agent: string; decision: SafetyRule['decision'] }>({
		capability: '',
		agent: '',
		decision: 'ask'
	});
	/** Relit les listes avant de les remplacer : un « Always » donné sur une
	 *  carte pendant que la page est ouverte ne doit pas être effacé. */
	async function relire() {
		vue = await core.getSafety();
	}

	async function ajouterException() {
		const capability = nouvelle.capability.trim();
		if (!capability) return;
		await relire();
		const regle: SafetyRule = { capability, decision: nouvelle.decision };
		if (nouvelle.agent.trim()) regle.agent = nouvelle.agent.trim();
		if (await envoyer({ rules: [...miennes.map(propre), regle] }, null))
			nouvelle = { capability: '', agent: '', decision: 'ask' };
	}
	async function retirerException(r: SafetyRule) {
		await relire();
		const garde = miennes.filter((x) => !(x.capability === r.capability && x.agent === r.agent && x.decision === r.decision));
		await envoyer({ rules: garde.map(propre) }, null);
	}

	type Effet = 'mark' | 'leave' | 'unmark';
	let dossier = $state('');
	let prive = $state<Effet>('leave');
	let nonFiable = $state<Effet>('leave');
	const EFFETS: [Effet, string][] = [
		['unmark', 'Not'],
		['leave', 'As usual'],
		['mark', 'Mark']
	];
	async function ajouterSource() {
		let path = dossier.trim().replace(/\/+$/, '');
		if (!path) return;
		if (!path.startsWith('~/')) {
			erreur = 'Give a folder in your home folder, like ~/Documents/Public.';
			return;
		}
		await relire();
		const source: LabelSource = { scope: 'fs:' + path, add: [], remove: [] };
		for (const [label, e] of [
			['private', prive],
			['untrusted', nonFiable]
		] as const) {
			if (e === 'mark') source.add.push(label);
			if (e === 'unmark') source.remove.push(label);
		}
		const autres = sources.filter((l) => l.path !== path).map(propreSource);
		const ok = await envoyer(
			{ labels: [...autres, source] },
			{ id: 'labels', label: 'Remove “untrusted” anyway' }
		);
		if (ok) {
			dossier = '';
			prive = 'leave';
			nonFiable = 'leave';
		}
	}
	// --- Sources du modèle local (S4) ---------------------------------------

	const MODELE: Record<ModelSource['model'], string> = { local_only: 'Local only', local_first: 'Local first' };
	const GENRES: [string, string, string][] = [
		['hub', 'Hub', 'hub id'],
		['agent', 'Agent', 'org.example.agent']
	];
	let genre = $state('hub');
	let cible = $state('');
	let modele = $state<ModelSource['model']>('local_first');
	/** Une source en clair. */
	function sourceEnClair(m: ModelSource): string {
		const [kind, ...rest] = m.scope.split(':');
		const quoi = rest.join(':');
		if (kind === 'hub') return `Tasks in the hub ${quoi}`;
		return `Tasks done by ${quoi}`;
	}
	async function ajouterSourceModele() {
		let quoi = cible.trim().replace(/\/+$/, '');
		if (!quoi) return;
		await relire();
		const autres = (vue?.model_sources ?? []).filter((m) => m.scope !== `${genre}:${quoi}`);
		if (await envoyer({ model_sources: [...autres, { scope: `${genre}:${quoi}`, model: modele }] }, null)) cible = '';
	}
	async function retirerSourceModele(m: ModelSource) {
		await relire();
		await envoyer({ model_sources: (vue?.model_sources ?? []).filter((x) => x.scope !== m.scope) }, null);
	}

	async function retirerSource(l: LabelSource) {
		await relire();
		await envoyer({ labels: sources.filter((x) => x.path !== l.path).map(propreSource) }, null);
	}

	onMount(async () => {
		await charger();
		if (focus) document.getElementById('safety-' + focus)?.scrollIntoView({ block: 'center' });
	});
</script>

<header>
	<h1 class="hb-title">Safety</h1>
	<p class="hb-text">
		How much agents ask before acting, and what may reach the cloud. Hubio always marks what a task
		read (private, untrusted) and shows it; here you choose what those marks trigger.
	</p>
</header>

{#if erreur}<p class="hb-error">{erreur}</p>{/if}
{#if message}<p class="hb-hint">{message}</p>{/if}

{#if vue}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">
			Profile{#if vue.custom}<span class="custom">Custom</span>{/if}
		</h2>
		<div class="grid gap-2 sm:grid-cols-3">
			{#each PROFILS as [id, titre, aide] (id)}
				{@const coche = vue.profile === id}
				<button type="button" class={['tuile', coche && 'coche']} aria-pressed={coche} onclick={() => choisirProfil(id)}>
					<span class="min-w-0 flex-1">
						<span class="tuile-titre">{titre}</span>
						<span class="hb-hint block">{aide}</span>
					</span>
					<span class="case">
						{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
					</span>
				</button>
			{/each}
		</div>
		{#if vue.custom}
			<p class="hb-hint">Some settings differ from the profile. Pick a profile again to reset them.</p>
		{/if}

		{#if vue.red_candidates.length}
			<div class="alerte rouge">
				<p class="alerte-titre">
					<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
					Also lift the red settings?
				</p>
				<p class="hb-hint">
					Open still asks or refuses in these cases, where content you didn't write could take over an
					agent. Lift them for no interruptions at all:
				</p>
				<ul>
					{#each vue.red_candidates as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
				</ul>
				<div class="flex gap-2">
					<button class="hb-btn danger" onclick={leverRouges}>Lift them</button>
				</div>
			</div>
		{:else if vue.profile === 'open' && vue.lift_red}
			<div class="alerte rouge">
				<p class="hb-hint">
					Red settings are lifted: content you didn't write can act without asking.
				</p>
				<div class="flex gap-2"><button class="hb-btn" onclick={garderRouges}>Ask again in those cases</button></div>
			</div>
		{/if}
	</section>

	<p class="hb-hint">
		The profile also sets Settings › Memory: Strict asks before Hubio remembers anything and recalls
		only what you confirmed; Open recalls every memory you can trust, private ones included.
	</p>

	{#each GROUPES as [titre, aide, lignes] (titre)}
		<hr class="hb-separator" />
		<section class="flex flex-col gap-1">
			<h2 class="hb-label">{titre}</h2>
			<p class="hb-hint">{aide}</p>
			<div class="lignes">
				{#each lignes as [id, nom, note] (id)}
					{@const c = cases.get(id)}
					{#if c}
						<div id={'safety-' + id} class={['ligne', c.color, focus === id && 'vise']}>
							<div class="min-w-0 flex-1">
								<p class="ligne-titre">
									{nom}
									{#if c.color === 'red'}<span class="pastille rouge">Risky</span>{/if}
									{#if c.color === 'amber'}<span class="pastille ambre">Privacy</span>{/if}
								</p>
								{#if note}<p class="hb-hint">{note}</p>{/if}
								{#if c.value !== c.profile_value}
									<button class="lien hb-hint" onclick={() => remettre(c)}>
										Profile: {CHOIX[c.profile_value]} · reset
									</button>
								{/if}
							</div>
							<div class="segments" role="group" aria-label={nom}>
								{#each c.choices as v (v)}
									<button
										type="button"
										class={['segment', v === c.value && 'actif']}
										aria-pressed={v === c.value}
										onclick={() => choisir(c, v)}>{CHOIX[v]}</button
									>
								{/each}
							</div>
						</div>
						{#if aConfirmer?.id === id}
							<div class="alerte rouge">
								<p class="alerte-titre">
									<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
									This setting is risky
								</p>
								<ul>
									{#each aConfirmer.risks as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
								</ul>
								<div class="flex gap-2">
									<button class="hb-btn danger" onclick={confirmer}>{aConfirmer.label}</button>
									<button class="hb-btn" onclick={() => (aConfirmer = null)}>Cancel</button>
								</div>
							</div>
						{/if}
					{/if}
				{/each}
			</div>
		</section>
	{/each}

	<hr class="hb-separator" />
	<section id="safety-model-sources" class={['flex flex-col gap-1', focus === 'model-sources' && 'vise']}>
		<h2 class="hb-label">Model sources</h2>
		<p class="hb-hint">
			Keep some tasks on the local model, whatever the settings above: tasks in a hub, tasks an agent
			does. “Local only” refuses the cloud even without a local model. For a folder, mark it private
			in Label sources and set “Private task” to Local only: the mark follows what is read there.
		</p>
		<div class="lignes">
			{#each vue.model_sources as m (m.scope)}
				<div class="ligne">
					<div class="min-w-0 flex-1">
						<p class="ligne-titre">{sourceEnClair(m)}</p>
						<p class="hb-hint">{MODELE[m.model]}</p>
					</div>
					<button class="hb-btn quiet" onclick={() => retirerSourceModele(m)}>Remove</button>
				</div>
			{:else}
				<p class="hb-hint ligne">None: the settings above decide.</p>
			{/each}
		</div>
		<form
			class="ajout"
			onsubmit={(e) => {
				e.preventDefault();
				ajouterSourceModele();
			}}
		>
			<div class="segments" role="group" aria-label="Kind">
				{#each GENRES as [g, nom] (g)}
					<button type="button" class={['segment', genre === g && 'actif']} aria-pressed={genre === g} onclick={() => (genre = g)}
						>{nom}</button
					>
				{/each}
			</div>
			<input
				class="hb-input hb-mono"
				placeholder={GENRES.find(([g]) => g === genre)?.[2]}
				bind:value={cible}
			/>
			<div class="segments" role="group" aria-label="Model">
				{#each ['local_first', 'local_only'] as const as v (v)}
					<button type="button" class={['segment', modele === v && 'actif']} aria-pressed={modele === v} onclick={() => (modele = v)}
						>{MODELE[v]}</button
					>
				{/each}
			</div>
			<button class="hb-btn" type="submit" disabled={!cible.trim()}>Add</button>
		</form>
	</section>

	<hr class="hb-separator" />
	<section id="safety-exceptions" class={['flex flex-col gap-1', focus === 'exceptions' && 'vise']}>
		<h2 class="hb-label">Exceptions</h2>
		<p class="hb-hint">
			Answers for one action, for every agent or just one. “Always” on an approval card adds one here.
			They come before the settings above; labels still apply after them, and the strictest exception
			wins.
		</p>
		<div class="lignes">
			{#each vue.rules as r, i (String(r.origin) + i)}
				{@const mienne = r.origin === 'settings'}
				<div class="ligne">
					<div class="min-w-0 flex-1">
						<p class="ligne-titre hb-mono break-all">{r.capability}</p>
						<p class="hb-hint">
							{DECISION[r.decision]} · {r.agent ? r.agent : 'all agents'}
							{#if !mienne}· {ORIGINE[r.origin ?? ''] ?? r.origin}{/if}
						</p>
					</div>
					{#if mienne}
						<button class="hb-btn quiet" onclick={() => retirerException(r)}>Remove</button>
					{/if}
				</div>
			{:else}
				<p class="hb-hint ligne">No exception yet.</p>
			{/each}
		</div>
		<form
			class="ajout"
			onsubmit={(e) => {
				e.preventDefault();
				ajouterException();
			}}
		>
			<input class="hb-input hb-mono" placeholder="fs:~/Documents/Invoices:write" bind:value={nouvelle.capability} />
			<input class="hb-input" placeholder="Agent id (empty: all agents)" bind:value={nouvelle.agent} />
			<div class="segments" role="group" aria-label="Answer">
				{#each ['allow', 'ask', 'deny'] as const as d (d)}
					<button
						type="button"
						class={['segment', nouvelle.decision === d && 'actif']}
						aria-pressed={nouvelle.decision === d}
						onclick={() => (nouvelle.decision = d)}>{DECISION[d]}</button
					>
				{/each}
			</div>
			<button class="hb-btn" type="submit" disabled={!nouvelle.capability.trim()}>Add</button>
		</form>
	</section>

	<hr class="hb-separator" />
	<section id="safety-labels" class={['flex flex-col gap-1', focus === 'labels' && 'vise']}>
		<h2 class="hb-label">Label sources</h2>
		<p class="hb-hint">
			Which folders make a task private or untrusted. Set folder by folder; the most precise folder
			wins. Files an agent wrote keep the labels of its task.
		</p>
		<div class="lignes">
			{#each vue.label_sources as l, i (String(l.origin) + i)}
				{@const mienne = l.origin === 'settings'}
				<div class={['ligne', l.color]}>
					<div class="min-w-0 flex-1">
						<p class="ligne-titre">
							<span class="hb-mono">{l.path ?? l.scope}</span>
							{#if l.color === 'red'}<span class="pastille rouge">Risky</span>{/if}
							{#if l.color === 'amber'}<span class="pastille ambre">Privacy</span>{/if}
						</p>
						<p class="hb-hint">
							{effet(l)}{#if !mienne}&nbsp;· {ORIGINE[l.origin ?? ''] ?? l.origin}{/if}
						</p>
					</div>
					{#if mienne}
						<button class="hb-btn quiet" onclick={() => retirerSource(l)}>Remove</button>
					{/if}
				</div>
			{/each}
		</div>
		<form
			class="ajout"
			onsubmit={(e) => {
				e.preventDefault();
				ajouterSource();
			}}
		>
			<input class="hb-input hb-mono" placeholder="~/Documents/Public" bind:value={dossier} />
			{#each [['Private', 'private'], ['Untrusted', 'untrusted']] as const as [nom, quoi] (quoi)}
				{@const valeur = quoi === 'private' ? prive : nonFiable}
				<div class="segments" role="group" aria-label={nom}>
					<span class="segment etiquette">{nom}</span>
					{#each EFFETS as [e, texte] (e)}
						<button
							type="button"
							class={['segment', valeur === e && 'actif']}
							aria-pressed={valeur === e}
							onclick={() => (quoi === 'private' ? (prive = e) : (nonFiable = e))}>{texte}</button
						>
					{/each}
				</div>
			{/each}
			<button class="hb-btn" type="submit" disabled={!dossier.trim() || (prive === 'leave' && nonFiable === 'leave')}
				>Add</button
			>
		</form>
		{#if aConfirmer?.id === 'labels'}
			<div class="alerte rouge">
				<p class="alerte-titre">
					<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
					This label source is risky
				</p>
				<ul>
					{#each aConfirmer.risks as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
				</ul>
				<div class="flex gap-2">
					<button class="hb-btn danger" onclick={confirmer}>{aConfirmer.label}</button>
					<button class="hb-btn" onclick={() => (aConfirmer = null)}>Cancel</button>
				</div>
			</div>
		{/if}
	</section>
{:else if !erreur}
	<p class="hb-hint">Loading…</p>
{/if}

<style>
	header {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.custom {
		margin-left: 0.5rem;
		padding: 0.05rem 0.4rem;
		border-radius: 0.3rem;
		background: var(--hb-accent-soft);
		color: var(--hb-text);
		text-transform: none;
	}
	.tuile {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
	}
	.tuile:hover {
		background: var(--hb-surface);
	}
	.tuile.coche {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tuile-titre {
		display: block;
		font-weight: 500;
	}
	.case {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1rem;
		height: 1rem;
		margin-top: 0.125rem;
		border-radius: 0.3rem;
		border: 1px solid var(--hb-line-strong);
	}
	.coche .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.lignes {
		display: flex;
		flex-direction: column;
		margin-top: 0.5rem;
	}
	.ligne {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.625rem 0.5rem;
		border-top: 1px solid var(--hb-line);
		border-left: 2px solid transparent;
	}
	.ligne.red {
		border-left-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.ligne.amber {
		border-left-color: var(--hb-warn);
	}
	.ligne.vise {
		background: var(--hb-surface-hover);
	}
	.ligne-titre {
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		font-weight: 500;
	}
	.pastille {
		margin-left: 0.375rem;
		padding: 0.05rem 0.35rem;
		border-radius: 0.3rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
	}
	.pastille.rouge {
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.pastille.ambre {
		background: var(--hb-warn-soft);
		color: var(--hb-warn);
	}
	.segments {
		display: flex;
		flex: none;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
		overflow: hidden;
	}
	.segment {
		padding: 0.3rem 0.6rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		cursor: pointer;
		white-space: nowrap;
	}
	.segment + .segment {
		border-left: 1px solid var(--hb-line);
	}
	.segment:hover {
		background: var(--hb-surface);
	}
	.segment.actif {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}
	.ajout {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		margin-top: 0.5rem;
	}
	.ajout .hb-input {
		flex: 1 1 12rem;
		min-width: 0;
	}
	.segment.etiquette {
		color: var(--hb-text-3);
		cursor: default;
	}
	.segment.etiquette:hover {
		background: none;
	}
	section.vise {
		background: var(--hb-surface-hover);
	}
	.lien {
		text-align: left;
		cursor: pointer;
		text-decoration: underline;
	}
	.alerte {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
	}
	.alerte.rouge {
		border-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.alerte-titre {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
	}
	ul {
		margin: 0;
		padding-left: 1.25rem;
		list-style: disc;
	}
</style>
