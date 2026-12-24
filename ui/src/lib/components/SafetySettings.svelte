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
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';

	let { focus = '' }: { focus?: string } = $props();

	let view = $state<SafetyView | null>(null);
	let error = $state('');
	let message = $state('');
	type SafetyChange = Parameters<typeof core.setSafety>[0];
	/** Un changement rouge en attente de confirmation : `id` dit où
	 *  l'afficher (une case, ou `labels` pour les sources d'étiquettes). */
	let toConfirm = $state<{ id: string; label: string; risks: SafetyRisk[]; change: SafetyChange } | null>(
		null
	);

	const PROFILES: [SafetyProfile, string, string][] = [
		['strict', 'Strict', 'Agents ask before almost anything. Nothing private or untrusted reaches the cloud.'],
		['balanced', 'Balanced', 'The default. Agents ask before changing your files; private content stays on this machine.'],
		['open', 'Open', 'Everything allowed, in the cloud too, memory included. Never switches to the local model by itself. For testing, or if you want no interruptions.']
	];

	const CHOICES: Record<SafetyChoice, string> = {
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

	type SafetyRow = [id: string, title: string, help: string];
	const GROUPS: [string, string, SafetyRow[]][] = [
		[
			'What agents can do',
			'When nothing they read is private or untrusted.',
			[
				['base.new_docs', 'Write new docs and tables', 'In your Docs and Tables folders, and go on with the ones the thread made. Never over one of yours.'],
				['base.write', 'Create and edit files', 'Everything else: change, rename and move files and folders.'],
				['base.delete', 'Delete files', 'Moved to the trash, and can be undone.'],
				['base.shell', 'Run commands', 'In the sandbox, away from your files.'],
				['base.delegate', 'Start threads', 'Hand part of the work to another agent.'],
				['base.apps', 'Create apps', 'Apps get no rights until you approve them.'],
				['base.hubs', 'Organise hubs', 'Create, rename and fill hubs, attach a thread to a hub.'],
				['base.hub_messages', 'Write to another hub', 'Hubio sends a message from one hub’s conversation to another’s, and brings the answer back.'],
				['base.agents', 'Agents and components', 'Create, change or delete agents; install components.'],
				['base.network', 'Send to the network', 'Any request an agent sends out.']
			]
		],
		[
			'Untrusted content',
			'After a task read something you did not write (a download, a page, a doc written by an agent).',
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
					'To answer you about a doc an agent wrote or a page a thread read. Hubio can’t start threads for the rest of that reply.'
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

	const cases = $derived(new Map((view?.cells ?? []).map((c) => [c.id, c])));

	async function load() {
		try {
			view = await core.getSafety();
		} catch (e) {
			error = String(e);
		}
	}

	async function send(change: SafetyChange, what: { id: string; label: string } | null) {
		error = '';
		message = '';
		try {
			const r = await core.setSafety(change);
			if ('needs_confirmation' in r) {
				if (what) toConfirm = { ...what, risks: r.needs_confirmation, change };
				else error = 'This change needs a confirmation: change the red settings one by one.';
				return false;
			}
			view = r;
			toConfirm = null;
			message = 'Saved.';
			return true;
		} catch (e) {
			error = String(e);
			return false;
		}
	}

	const chooseProfile = (profile: SafetyProfile) => send({ profile }, null);
	const liftRed = () => send({ lift_red: true, confirm_red: true }, null);
	const keepRed = () => send({ lift_red: false }, null);
	function choose(c: SafetyCell, value: SafetyChoice) {
		if (value === c.value) return;
		send({ overrides: { [c.id]: value } }, { id: c.id, label: `${CHOICES[value]} anyway` });
	}
	async function confirm() {
		if (!toConfirm) return;
		const sources = toConfirm.id === 'labels';
		if ((await send({ ...toConfirm.change, confirm_red: true }, null)) && sources) {
			folder = '';
			privateEffect = 'leave';
			untrustedEffect = 'leave';
		}
	}
	const reset = (c: SafetyCell) =>
		send({ overrides: { [c.id]: null } }, { id: c.id, label: `${CHOICES[c.profile_value]} anyway` });

	// --- Exceptions et sources d'étiquettes (S3) ---------------------------

	const ORIGIN: Record<string, string> = {
		system: 'Built in',
		'policy.toml': 'Set by policy.toml'
	};
	const DECISION: Record<SafetyRule['decision'], string> = { allow: 'Allow', ask: 'Ask me', deny: 'Never' };

	const mine = $derived((view?.rules ?? []).filter((r) => r.origin === 'settings'));
	const sources = $derived((view?.label_sources ?? []).filter((l) => l.origin === 'settings'));
	const clean = (r: SafetyRule): SafetyRule => ({
		capability: r.capability,
		decision: r.decision,
		...(r.agent ? { agent: r.agent } : {})
	});
	const cleanSource = (l: LabelSource): LabelSource => ({ scope: l.scope, add: l.add, remove: l.remove });

	/** Ce qu'une source fait, en clair. */
	function safetyEffect(l: LabelSource): string {
		const parts: string[] = [];
		if (l.add.length) parts.push('marks it ' + l.add.join(' and '));
		if (l.remove.length) parts.push('not ' + l.remove.join(' nor '));
		return parts.join(', ');
	}

	/** The two ends of an exception for messages between hubs
	 *  (`hub:<from>><to>:message`); `from` undefined: Hubio Omniscient. */
	function messagePair(capability: string): { from?: string; to: string } | undefined {
		const m = /^hub:([^>:]+)>([^>:]+):message$/.exec(capability);
		return m ? { from: m[1] === '@omniscient' ? undefined : m[1], to: m[2] } : undefined;
	}

	let newOne = $state<{ capability: string; agent: string; decision: SafetyRule['decision'] }>({
		capability: '',
		agent: '',
		decision: 'ask'
	});
	/** Relit les listes avant de les remplacer : un « Always » donné sur une
	 *  carte pendant que la page est ouverte ne doit pas être effacé. */
	async function reread() {
		view = await core.getSafety();
	}

	async function addException() {
		const capability = newOne.capability.trim();
		if (!capability) return;
		await reread();
		const rule: SafetyRule = { capability, decision: newOne.decision };
		if (newOne.agent.trim()) rule.agent = newOne.agent.trim();
		if (await send({ rules: [...mine.map(clean), rule] }, null))
			newOne = { capability: '', agent: '', decision: 'ask' };
	}
	async function removeException(r: SafetyRule) {
		await reread();
		const kept = mine.filter((x) => !(x.capability === r.capability && x.agent === r.agent && x.decision === r.decision));
		await send({ rules: kept.map(clean) }, null);
	}

	type SafetyEffect = 'mark' | 'leave' | 'unmark';
	let folder = $state('');
	let privateEffect = $state<SafetyEffect>('leave');
	let untrustedEffect = $state<SafetyEffect>('leave');
	const EFFECTS: [SafetyEffect, string][] = [
		['unmark', 'Not'],
		['leave', 'As usual'],
		['mark', 'Mark']
	];
	async function addSource() {
		let path = folder.trim().replace(/\/+$/, '');
		if (!path) return;
		if (!path.startsWith('~/')) {
			error = 'Give a folder in your home folder, like ~/Documents/Public.';
			return;
		}
		await reread();
		const source: LabelSource = { scope: 'fs:' + path, add: [], remove: [] };
		for (const [label, e] of [
			['private', privateEffect],
			['untrusted', untrustedEffect]
		] as const) {
			if (e === 'mark') source.add.push(label);
			if (e === 'unmark') source.remove.push(label);
		}
		const others = sources.filter((l) => l.path !== path).map(cleanSource);
		const ok = await send(
			{ labels: [...others, source] },
			{ id: 'labels', label: 'Remove “untrusted” anyway' }
		);
		if (ok) {
			folder = '';
			privateEffect = 'leave';
			untrustedEffect = 'leave';
		}
	}
	// --- Sources du modèle local (S4) ---------------------------------------

	const MODEL: Record<ModelSource['model'], string> = { local_only: 'Local only', local_first: 'Local first' };
	const SCOPE_KINDS: [string, string, string][] = [
		['hub', 'Hub', 'hub id'],
		['agent', 'Agent', 'org.example.agent']
	];
	let scopeKind = $state('hub');
	let target = $state('');
	let model = $state<ModelSource['model']>('local_first');
	/** Une source en clair. */
	function plainSource(m: ModelSource): string {
		const [kind, ...rest] = m.scope.split(':');
		const what = rest.join(':');
		if (kind === 'hub') return `Tasks in the hub ${what}`;
		return `Tasks done by ${what}`;
	}
	async function addModelSource() {
		let what = target.trim().replace(/\/+$/, '');
		if (!what) return;
		await reread();
		const others = (view?.model_sources ?? []).filter((m) => m.scope !== `${scopeKind}:${what}`);
		if (await send({ model_sources: [...others, { scope: `${scopeKind}:${what}`, model: model }] }, null)) target = '';
	}
	async function removeModelSource(m: ModelSource) {
		await reread();
		await send({ model_sources: (view?.model_sources ?? []).filter((x) => x.scope !== m.scope) }, null);
	}

	async function removeSource(l: LabelSource) {
		await reread();
		await send({ labels: sources.filter((x) => x.path !== l.path).map(cleanSource) }, null);
	}

	onMount(async () => {
		await load();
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

{#if error}<p class="hb-error">{error}</p>{/if}
{#if message}<p class="hb-hint">{message}</p>{/if}

{#if view}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">
			Profile{#if view.custom}<span class="custom">Custom</span>{/if}
		</h2>
		<div class="grid gap-2 sm:grid-cols-3">
			{#each PROFILES as [id, title, help] (id)}
				{@const checked = view.profile === id}
				<button type="button" class={['tile', checked && 'checked']} aria-pressed={checked} onclick={() => chooseProfile(id)}>
					<span class="min-w-0 flex-1">
						<span class="tile-title">{title}</span>
						<span class="hb-hint block">{help}</span>
					</span>
					<span class="case">
						{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
					</span>
				</button>
			{/each}
		</div>
		{#if view.custom}
			<p class="hb-hint">Some settings differ from the profile. Pick a profile again to reset them.</p>
		{/if}

		{#if view.red_candidates.length}
			<div class="alert is-red">
				<p class="alert-title">
					<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
					Also lift the red settings?
				</p>
				<p class="hb-hint">
					Open still asks or refuses in these cases, where content you didn't write could take over an
					agent. Lift them for no interruptions at all:
				</p>
				<ul>
					{#each view.red_candidates as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
				</ul>
				<div class="flex gap-2">
					<button class="hb-btn danger" onclick={liftRed}>Lift them</button>
				</div>
			</div>
		{:else if view.profile === 'open' && view.lift_red}
			<div class="alert is-red">
				<p class="hb-hint">
					Red settings are lifted: content you didn't write can act without asking.
				</p>
				<div class="flex gap-2"><button class="hb-btn" onclick={keepRed}>Ask again in those cases</button></div>
			</div>
		{/if}
	</section>

	<p class="hb-hint">
		The profile also sets Settings › Memory: Strict asks before Hubio remembers anything and recalls
		only what you confirmed; Open recalls every memory you can trust, private ones included.
	</p>

	{#each GROUPS as [title, help, rows] (title)}
		<hr class="hb-separator" />
		<section class="flex flex-col gap-1">
			<h2 class="hb-label">{title}</h2>
			<p class="hb-hint">{help}</p>
			<div class="rows">
				{#each rows as [id, name, note] (id)}
					{@const c = cases.get(id)}
					{#if c}
						<div id={'safety-' + id} class={['row', c.color, focus === id && 'targeted']}>
							<div class="min-w-0 flex-1">
								<p class="row-title">
									{name}
									{#if c.color === 'red'}<span class="chip is-red">Risky</span>{/if}
									{#if c.color === 'amber'}<span class="chip is-amber">Privacy</span>{/if}
								</p>
								{#if note}<p class="hb-hint">{note}</p>{/if}
								{#if c.value !== c.profile_value}
									<button class="link hb-hint" onclick={() => reset(c)}>
										Profile: {CHOICES[c.profile_value]} · reset
									</button>
								{/if}
							</div>
							<div class="segments" role="group" aria-label={name}>
								{#each c.choices as v (v)}
									<button
										type="button"
										class={['segment', v === c.value && 'active']}
										aria-pressed={v === c.value}
										onclick={() => choose(c, v)}>{CHOICES[v]}</button
									>
								{/each}
							</div>
						</div>
						{#if toConfirm?.id === id}
							<div class="alert is-red">
								<p class="alert-title">
									<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
									This setting is risky
								</p>
								<ul>
									{#each toConfirm.risks as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
								</ul>
								<div class="flex gap-2">
									<button class="hb-btn danger" onclick={confirm}>{toConfirm.label}</button>
									<button class="hb-btn" onclick={() => (toConfirm = null)}>Cancel</button>
								</div>
							</div>
						{/if}
					{/if}
				{/each}
			</div>
		</section>
	{/each}

	<hr class="hb-separator" />
	<section id="safety-model-sources" class={['flex flex-col gap-1', focus === 'model-sources' && 'targeted']}>
		<h2 class="hb-label">Model sources</h2>
		<p class="hb-hint">
			Keep some tasks on the local model, whatever the settings above: tasks in a hub, tasks an agent
			does. “Local only” refuses the cloud even without a local model. For a folder, mark it private
			in Label sources and set “Private task” to Local only: the mark follows what is read there.
		</p>
		<div class="rows">
			{#each view.model_sources as m (m.scope)}
				<div class="row">
					<div class="min-w-0 flex-1">
						<p class="row-title">{plainSource(m)}</p>
						<p class="hb-hint">{MODEL[m.model]}</p>
					</div>
					<button class="hb-btn quiet" onclick={() => removeModelSource(m)}>Remove</button>
				</div>
			{:else}
				<p class="hb-hint row">None: the settings above decide.</p>
			{/each}
		</div>
		<form
			class="add-form"
			onsubmit={(e) => {
				e.preventDefault();
				addModelSource();
			}}
		>
			<div class="segments" role="group" aria-label="Kind">
				{#each SCOPE_KINDS as [g, name] (g)}
					<button type="button" class={['segment', scopeKind === g && 'active']} aria-pressed={scopeKind === g} onclick={() => (scopeKind = g)}
						>{name}</button
					>
				{/each}
			</div>
			<input
				class="hb-input hb-mono"
				placeholder={SCOPE_KINDS.find(([g]) => g === scopeKind)?.[2]}
				bind:value={target}
			/>
			<div class="segments" role="group" aria-label="Model">
				{#each ['local_first', 'local_only'] as const as v (v)}
					<button type="button" class={['segment', model === v && 'active']} aria-pressed={model === v} onclick={() => (model = v)}
						>{MODEL[v]}</button
					>
				{/each}
			</div>
			<button class="hb-btn" type="submit" disabled={!target.trim()}>Add</button>
		</form>
	</section>

	<hr class="hb-separator" />
	<section id="safety-exceptions" class={['flex flex-col gap-1', focus === 'exceptions' && 'targeted']}>
		<h2 class="hb-label">Exceptions</h2>
		<p class="hb-hint">
			Answers for one action, for every agent or just one. “Always” on an approval card adds one here.
			They come before the settings above; labels still apply after them, and the strictest exception
			wins.
		</p>
		<div class="rows">
			{#each view.rules as r, i (String(r.origin) + i)}
				{@const isMine = r.origin === 'settings'}
				<div class="row">
					<div class="min-w-0 flex-1">
						{#if messagePair(r.capability)}
							{@const pair = messagePair(r.capability)!}
							<p class="row-title" title={r.capability}>Messages from {session.hubName(pair.from)} to {session.hubName(pair.to)}</p>
						{:else}
							<p class="row-title hb-mono break-all">{r.capability}</p>
						{/if}
						<p class="hb-hint">
							{DECISION[r.decision]} · {r.agent ? r.agent : 'all agents'}
							{#if !isMine}· {ORIGIN[r.origin ?? ''] ?? r.origin}{/if}
						</p>
					</div>
					{#if isMine}
						<button class="hb-btn quiet" onclick={() => removeException(r)}>Remove</button>
					{/if}
				</div>
			{:else}
				<p class="hb-hint row">No exception yet.</p>
			{/each}
		</div>
		<form
			class="add-form"
			onsubmit={(e) => {
				e.preventDefault();
				addException();
			}}
		>
			<input class="hb-input hb-mono" placeholder="fs:~/Documents/Invoices:write" bind:value={newOne.capability} />
			<input class="hb-input" placeholder="Agent id (empty: all agents)" bind:value={newOne.agent} />
			<div class="segments" role="group" aria-label="Answer">
				{#each ['allow', 'ask', 'deny'] as const as d (d)}
					<button
						type="button"
						class={['segment', newOne.decision === d && 'active']}
						aria-pressed={newOne.decision === d}
						onclick={() => (newOne.decision = d)}>{DECISION[d]}</button
					>
				{/each}
			</div>
			<button class="hb-btn" type="submit" disabled={!newOne.capability.trim()}>Add</button>
		</form>
	</section>

	<hr class="hb-separator" />
	<section id="safety-labels" class={['flex flex-col gap-1', focus === 'labels' && 'targeted']}>
		<h2 class="hb-label">Label sources</h2>
		<p class="hb-hint">
			Which folders make a task private or untrusted. Set folder by folder; the most precise folder
			wins. Files an agent wrote keep the labels of its task.
		</p>
		<div class="rows">
			{#each view.label_sources as l, i (String(l.origin) + i)}
				{@const isMine = l.origin === 'settings'}
				<div class={['row', l.color]}>
					<div class="min-w-0 flex-1">
						<p class="row-title">
							<span class="hb-mono">{l.path ?? l.scope}</span>
							{#if l.color === 'red'}<span class="chip is-red">Risky</span>{/if}
							{#if l.color === 'amber'}<span class="chip is-amber">Privacy</span>{/if}
						</p>
						<p class="hb-hint">
							{safetyEffect(l)}{#if !isMine}&nbsp;· {ORIGIN[l.origin ?? ''] ?? l.origin}{/if}
						</p>
					</div>
					{#if isMine}
						<button class="hb-btn quiet" onclick={() => removeSource(l)}>Remove</button>
					{/if}
				</div>
			{/each}
		</div>
		<form
			class="add-form"
			onsubmit={(e) => {
				e.preventDefault();
				addSource();
			}}
		>
			<input class="hb-input hb-mono" placeholder="~/Documents/Public" bind:value={folder} />
			{#each [['Private', 'private'], ['Untrusted', 'untrusted']] as const as [name, what] (what)}
				{@const value = what === 'private' ? privateEffect : untrustedEffect}
				<div class="segments" role="group" aria-label={name}>
					<span class="segment etiquette">{name}</span>
					{#each EFFECTS as [e, text] (e)}
						<button
							type="button"
							class={['segment', value === e && 'active']}
							aria-pressed={value === e}
							onclick={() => (what === 'private' ? (privateEffect = e) : (untrustedEffect = e))}>{text}</button
						>
					{/each}
				</div>
			{/each}
			<button class="hb-btn" type="submit" disabled={!folder.trim() || (privateEffect === 'leave' && untrustedEffect === 'leave')}
				>Add</button
			>
		</form>
		{#if toConfirm?.id === 'labels'}
			<div class="alert is-red">
				<p class="alert-title">
					<TriangleAlertIcon class="size-4 flex-none" color={ink.danger} />
					This label source is risky
				</p>
				<ul>
					{#each toConfirm.risks as r (r.id)}<li class="hb-hint">{r.risk}</li>{/each}
				</ul>
				<div class="flex gap-2">
					<button class="hb-btn danger" onclick={confirm}>{toConfirm.label}</button>
					<button class="hb-btn" onclick={() => (toConfirm = null)}>Cancel</button>
				</div>
			</div>
		{/if}
	</section>
{:else if !error}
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
	.tile {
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
	.tile:hover {
		background: var(--hb-surface);
	}
	.tile.checked {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tile-title {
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
	.checked .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.rows {
		display: flex;
		flex-direction: column;
		margin-top: 0.5rem;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.625rem 0.5rem;
		border-top: 1px solid var(--hb-line);
		border-left: 2px solid transparent;
	}
	.row.red {
		border-left-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.row.amber {
		border-left-color: var(--hb-warn);
	}
	.row.targeted {
		background: var(--hb-surface-hover);
	}
	.row-title {
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		font-weight: 500;
	}
	.chip {
		margin-left: 0.375rem;
		padding: 0.05rem 0.35rem;
		border-radius: 0.3rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
	}
	.chip.is-red {
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.chip.is-amber {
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
	.segment.active {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}
	.add-form {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		margin-top: 0.5rem;
	}
	.add-form .hb-input {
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
	section.targeted {
		background: var(--hb-surface-hover);
	}
	.link {
		text-align: left;
		cursor: pointer;
		text-decoration: underline;
	}
	.alert {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
	}
	.alert.is-red {
		border-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.alert-title {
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
