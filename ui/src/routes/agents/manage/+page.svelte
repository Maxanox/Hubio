<script lang="ts">
	// Gérer ses agents : les voir (infos, droits, instructions), en créer,
	// les modifier, les supprimer. Les agents du système se consultent et se
	// dupliquent ; seuls ceux de l'utilisateur se modifient. Le cœur vérifie
	// tout (crates/hubio-core/src/agents.rs) : cette page affiche ses erreurs.
	import { resolve } from '$app/paths';
	import { params } from '#lib/navigation.js';
	import { onMount } from 'svelte';
	import {
		core,
		isConnected,
		type AgentDraft,
		type ComponentDetails,
		type ComponentView,
		type ToolInfo
	} from '#lib';
	import PageBar from '#lib/components/PageBar.svelte';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import { ink } from '#lib/palette.svelte.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import CheckIcon from '@lucide/svelte/icons/check';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import LockIcon from '@lucide/svelte/icons/lock';

	// Libellés courts : sous Servo, un select ne coupe pas son texte.
	const MODEL_TIERS = [
		['small', 'Small'],
		['default', 'Normal'],
		['large', 'Large']
	];
	const PLANS = [
		['never', 'Never'],
		['sensitive', 'If sensitive'],
		['always', 'Always']
	];
	const MODEL: AgentDraft = {
		name: '',
		instructions:
			'# My agent\n\nYou are a Hubio agent. Describe your mission, your method and your rules here.\n',
		capabilities: ['model:local:invoke', 'model:cloud:invoke'],
		tools: [],
		provides: [],
		tier: 'small',
		plan: 'never',
		turns: 15
	};

	let agents: ComponentView[] = $state([]);
	let tools: ToolInfo[] = $state([]);
	let chosen: string | null = $state(params().get('id'));
	let detail: ComponentDetails | null = $state(null);
	// Le formulaire : null = consultation ; sinon création (id null) ou modification.
	let form: (AgentDraft & { id: string | null }) | null = $state(null);
	let rights = $state('');
	let provides = $state('');
	let error = $state('');
	let message = $state('');
	let confirm = $state(false);
	let busy = $state(false);

	// Garde l'agent choisi dans l'adresse. Servo 0.8 refuse de réécrire une
	// adresse hubio:// (« Document cannot have URL rewritten ») : sans gravité.
	function address(query: string) {
		// Routeur par fragment : réécrire l'adresse sortirait du routeur
		// (et Servo le refuse sur hubio://). Le choix n'est plus gardé dans l'adresse.
		void query;
	}

	// La liste, les tiens d'abord, puis les installés, puis ceux du système
	// (provenance donnée par le cœur ; les désactivés y sont aussi).
	const groups = $derived([
		{ title: 'Yours', agents: agents.filter((a) => a.origin === 'user') },
		{ title: 'Installed', agents: agents.filter((a) => a.origin === 'external') },
		{ title: 'System', agents: agents.filter((a) => a.origin === 'system') }
	]);

	async function load() {
		const o = await core.componentsOverview();
		agents = o.components
			.filter((c) => c.kind === 'agent' && !isConnected(c.id))
			.sort((a, b) => a.name.localeCompare(b.name));
	}

	async function view(id: string) {
		chosen = id;
		form = null;
		error = '';
		message = '';
		confirm = false;
		address(`?id=${encodeURIComponent(id)}`);
		try {
			detail = await core.getComponent(id);
		} catch (e) {
			detail = null;
			error = (e as Error).message;
		}
	}

	function draft(d: ComponentDetails): AgentDraft {
		const a = d.manifest.agent;
		return {
			name: d.manifest.name,
			instructions: d.instructions ?? '',
			capabilities: [...d.manifest.capabilities],
			tools: [...(a?.tools ?? [])],
			provides: [...d.manifest.provides],
			tier: a?.tier ?? 'default',
			plan: a?.plan ?? 'never',
			turns: a?.limits.turns ?? 0
		};
	}

	function open(d: AgentDraft, id: string | null) {
		form = { ...d, id };
		rights = d.capabilities.join('\n');
		provides = d.provides.join('\n');
		error = '';
		message = '';
		confirm = false;
	}

	function newItem() {
		chosen = null;
		detail = null;
		open(structuredClone(MODEL), null);
	}

	function duplicate() {
		if (!detail) return;
		const d = draft(detail);
		chosen = null;
		open({ ...d, name: `Copy of ${d.name}` }, null);
	}

	const rows = (t: string) =>
		t
			.split('\n')
			.map((l) => l.trim())
			.filter(Boolean);

	function toggle(name: string) {
		if (!form) return;
		form.tools = form.tools.includes(name)
			? form.tools.filter((t) => t !== name)
			: [...form.tools, name];
	}

	// Les droits que les outils cochés demandent et qui manquent encore.
	let missing = $derived.by(() => {
		if (!form) return [] as string[];
		const declares = rows(rights).map((c) => c.split(':'));
		const out: string[] = [];
		for (const name of form.tools) {
			const t = tools.find((o) => o.name === name);
			if (!t) continue;
			for (const action of t.needs.actions) {
				const ok = declares.some(
					(c) => c[0] === t.needs.kind && (c[c.length - 1] === action || c[c.length - 1] === '*')
				);
				const needText = `${t.needs.kind}: ${action}`;
				if (!ok && !out.includes(needText)) out.push(needText);
			}
		}
		return out;
	});

	async function save() {
		if (!form) return;
		busy = true;
		error = '';
		const draft: AgentDraft = {
			name: form.name,
			instructions: form.instructions,
			capabilities: rows(rights),
			tools: form.tools,
			provides: rows(provides),
			tier: form.tier,
			plan: form.plan,
			turns: Number(form.turns) || 0
		};
		try {
			const d = form.id ? await core.updateAgent(form.id, draft) : await core.createAgent(draft);
			await load();
			await view(d.manifest.id);
			message = 'Saved. This agent’s next task will follow this version.';
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	async function remove() {
		if (!detail) return;
		if (!confirm) {
			confirm = true;
			return;
		}
		busy = true;
		try {
			await core.deleteAgent(detail.manifest.id);
			message = `${detail.manifest.name} deleted.`;
			detail = null;
			chosen = null;
			address('?');
			await load();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
			confirm = false;
		}
	}

	onMount(() => {
		load()
			.then(() => {
				// The first of the user's own, else the one that does the work.
				const first = groups[0].agents[0]?.id ?? agents.find((a) => a.id === 'org.hubio.general-agent')?.id;
				if (first && !chosen && !form) void view(first);
			})
			.catch((e) => (error = (e as Error).message));
		core
			.toolCatalog()
			.then((t) => (tools = t))
			.catch(() => {});
		if (chosen) view(chosen);
	});
</script>

<div class="hb-page">
	<PageBar title="Agents" note="See them, create them, edit them.">
		<a class="hb-btn quiet" href={resolve('/components')}>All components</a>
		<button class="hb-btn primary" onclick={newItem}>
			<PlusIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> New agent
		</button>
	</PageBar>

	<div class="hb-body side-left">
		<!-- La liste -->
		<nav class="hb-side">
			{#each groups as g (g.title)}
				{#if g.agents.length > 0}
					<div class="flex flex-col gap-1">
						<h2 class="hb-label px-2 pb-1">
							{g.title} <span class="count">{g.agents.length}</span>
						</h2>
						{#each g.agents as a (a.id)}
							<button class={['hb-row', chosen === a.id && 'active']} onclick={() => view(a.id)}>
								<AppIcon id={a.id} kind="agent" size="sm" />
								<span class="min-w-0 flex-1">
									<span class="hb-row-title">{a.name}</span>
									<span class="hb-row-meta">{a.id}{a.enabled ? '' : ' · disabled'}</span>
								</span>
							</button>
						{/each}
					</div>
				{/if}
			{/each}
			{#if agents.length === 0}
				<p class="hb-hint px-2">No agents.</p>
			{/if}
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if error}<p class="hb-error">{error}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if form}
					<!-- Créer ou modifier -->
					<h1 class="hb-title">{form.id ? `Edit ${form.name}` : 'New agent'}</h1>

					<div class="flex flex-col gap-5">
						<div class="hb-field">
							<label class="hb-label" for="name">Name</label>
							<input id="name" class="hb-input" bind:value={form.name} placeholder="Email digest" autocomplete="off" />
						</div>
						<div class="hb-field">
							<label class="hb-label" for="instr">Instructions (AGENTS.md)</label>
							<textarea id="instr" class="hb-input hb-mono" bind:value={form.instructions} rows="14"></textarea>
						</div>
						<div class="hb-field">
							<span class="hb-label">Tools</span>
							<div class="grid gap-1.5 sm:grid-cols-2">
								{#each tools as t (t.name)}
									{@const checked = form.tools.includes(t.name)}
									<!-- Sous Servo, une case non cochée ne se voit pas : la tuile
									     entière est le bouton, et montre l'état. -->
									<button
										type="button"
										class={['tool', checked && 'checked']}
										aria-pressed={checked}
										onclick={() => toggle(t.name)}
									>
										<span class="min-w-0 flex-1">
											<span class="hb-mono block">{t.name}</span>
											<span class="hb-hint block">{t.description}</span>
										</span>
										<span class="case">
											{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
										</span>
									</button>
								{/each}
							</div>
						</div>
						<div class="hb-field">
							<label class="hb-label" for="rights">Rights, one per line (type:scope:action)</label>
							<textarea
								id="rights"
								class="hb-input hb-mono"
								bind:value={rights}
								rows="4"
								placeholder="fs:~/Documents:read"
							></textarea>
							{#if missing.length}
								<p class="hb-hint">
									The checked tools also need: {missing.join(', ')} (for example
									<span class="hb-mono">fs:~/Documents:read</span>).
								</p>
							{/if}
							<p class="hb-hint">
								A right isn't everything: each action still goes through your autonomy rules
								(allow, ask, deny).
							</p>
						</div>
						<div class="grid gap-4 sm:grid-cols-3">
							<div class="hb-field">
								<label class="hb-label" for="tier">Model</label>
								<select id="tier" class="hb-input" bind:value={form.tier}>
									{#each MODEL_TIERS as [v, l] (v)}<option value={v}>{l}</option>{/each}
								</select>
							</div>
							<div class="hb-field">
								<label class="hb-label" for="plan">Plan to approve</label>
								<select id="plan" class="hb-input" bind:value={form.plan}>
									{#each PLANS as [v, l] (v)}<option value={v}>{l}</option>{/each}
								</select>
							</div>
							<div class="hb-field">
								<label class="hb-label" for="turns">Max turns</label>
								<input id="turns" class="hb-input" type="number" min="0" max="200" bind:value={form.turns} />
							</div>
						</div>
						<p class="hb-hint -mt-2">
							Model: small (fast, local), normal or large (most capable). Plan: never (each sensitive
							action is asked for), if a sensitive action is planned, or always (a plan to approve
							before acting).
						</p>
						<div class="hb-field">
							<label class="hb-label" for="provides">What it can do, for Hubio (one per line)</label>
							<textarea
								id="provides"
								class="hb-input hb-mono"
								bind:value={provides}
								rows="2"
								placeholder="task:email-digest"
							></textarea>
						</div>
						<div class="flex gap-2">
							<button class="hb-btn primary" onclick={save} disabled={busy}>Save</button>
							<button
								class="hb-btn quiet"
								onclick={() => (form?.id ? view(form.id) : ((form = null), (error = '')))}>Cancel</button
							>
						</div>
					</div>
				{:else if detail}
					<!-- Consulter -->
					{@const m = detail.manifest}
					<header class="flex items-center gap-3.5">
						<AppIcon id={m.id} kind="agent" />
						<div class="min-w-0 flex-1">
							<h1 class="hb-title">{m.name}</h1>
							<p class="hb-text flex items-center gap-1.5">
								{#if detail.editable}
									Yours
								{:else if detail.origin === 'external'}
									<LockIcon class="size-3" color={ink.muted} /> Installed
								{:else}
									<LockIcon class="size-3" color={ink.muted} /> System
								{/if}
								· v{m.version}
							</p>
						</div>
					</header>

					<div class="flex flex-wrap gap-2">
						{#if detail.editable}
							<button class="hb-btn" onclick={() => detail && open(draft(detail), m.id)}>
								<PencilIcon class="size-3.5" color={ink.text} /> Edit
							</button>
						{/if}
						{#if m.agent}
							<button class="hb-btn" onclick={duplicate}>
								<CopyIcon class="size-3.5" color={ink.text} /> Duplicate
							</button>
						{/if}
						{#if detail.editable || detail.origin === 'external'}
							<button class={['hb-btn', confirm ? 'danger' : 'quiet']} onclick={remove} disabled={busy}>
								<Trash2Icon class="size-3.5" color={confirm ? ink.danger : ink.muted} />
								{confirm ? 'Confirm deletion' : 'Delete'}
							</button>
						{/if}
					</div>

					<dl class="card">
						<dt>Identifier</dt>
						<dd class="hb-mono">{m.id}</dd>
						<dt>Tasks</dt>
						<dd>{detail.tasks.total} in total, {detail.tasks.active} running</dd>
						{#if m.agent}
							<dt>Model</dt>
							<dd>{MODEL_TIERS.find(([v]) => v === m.agent?.tier)?.[1] ?? m.agent.tier}</dd>
							<dt>Plan to approve</dt>
							<dd>{PLANS.find(([v]) => v === m.agent?.plan)?.[1] ?? m.agent.plan}</dd>
							<dt>Max turns</dt>
							<dd>{m.agent.limits.turns || 'system limit'}</dd>
							<dt>Tools</dt>
							<dd class="flex flex-wrap gap-1">
								{#each m.agent.tools as t (t)}<span class="hb-chip hb-mono">{t}</span>{:else}all those its rights allow{/each}
							</dd>
						{/if}
						<dt>Rights</dt>
						<dd class="flex flex-wrap gap-1">
							{#each m.capabilities as c (c)}<span class="hb-chip hb-mono">{c}</span>{:else}none{/each}
						</dd>
						<dt>Can do</dt>
						<dd class="hb-mono">{m.provides.join(', ') || '—'}</dd>
					</dl>

					{#if detail.instructions !== null}
						<div class="hb-field">
							<span class="hb-label">Instructions (AGENTS.md)</span>
							<pre class="hb-code">{detail.instructions}</pre>
						</div>
					{/if}
					{#if !detail.editable}
						<p class="hb-hint">
							{detail.origin === 'external'
								? 'An installed agent isn’t edited here: it is updated by installing a higher version (Components page).'
								: 'System agents can’t be edited.'}
							Duplicate it to make your own version.
						</p>
					{/if}
				{:else}
					<div class="empty">
						<h1 class="hb-heading">No agent selected</h1>
						<p class="hb-text">
							Pick an agent on the left to see what it does, its rights and its instructions, or
							create one.
						</p>
					</div>
				{/if}
			</div>
		</main>
	</div>
</div>

<style>
	.count {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	/* La fiche d'un agent : une ligne par propriété, séparées d'un trait. */
	.card {
		display: grid;
		grid-template-columns: 10rem minmax(0, 1fr);
		font-size: var(--hb-text-sm);
	}
	.card dt,
	.card dd {
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.card dt {
		color: var(--hb-text-2);
	}
	.tool {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		padding: 0.5rem 0.625rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
	}
	.tool:hover {
		background: var(--hb-surface);
	}
	.tool.checked {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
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
	.empty {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding-top: 4rem;
		text-align: center;
	}
</style>
