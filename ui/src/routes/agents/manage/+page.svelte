<script lang="ts">
	// Gérer ses agents : les voir (infos, droits, instructions), en créer,
	// les modifier, les supprimer. Les agents du système se consultent et se
	// dupliquent ; seuls ceux de l'utilisateur se modifient. Le cœur vérifie
	// tout (crates/hubio-core/src/agents.rs) : cette page affiche ses erreurs.
	import { resolve } from '$app/paths';
	import { parametres } from '#lib/navigation.js';
	import { onMount } from 'svelte';
	import {
		core,
		type AgentDraft,
		type ComponentDetails,
		type ComponentView,
		type ToolInfo
	} from '#lib';
	import PageBar from '#lib/components/PageBar.svelte';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import { ink } from '#lib/palette.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import CheckIcon from '@lucide/svelte/icons/check';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import LockIcon from '@lucide/svelte/icons/lock';

	// Libellés courts : sous Servo, un select ne coupe pas son texte.
	const TIERS = [
		['small', 'Petit'],
		['default', 'Normal'],
		['large', 'Grand']
	];
	const PLANS = [
		['never', 'Jamais'],
		['sensitive', 'Si sensible'],
		['always', 'Toujours']
	];
	const MODELE: AgentDraft = {
		name: '',
		instructions:
			'# Mon agent\n\nTu es un agent de Hubio. Décris ici ta mission, ta méthode et tes règles.\n',
		capabilities: ['model:local:invoke', 'model:cloud:invoke'],
		tools: [],
		provides: [],
		tier: 'small',
		plan: 'never',
		turns: 15
	};

	let agents: ComponentView[] = $state([]);
	let outils: ToolInfo[] = $state([]);
	let choisi: string | null = $state(parametres().get('id'));
	let detail: ComponentDetails | null = $state(null);
	// Le formulaire : null = consultation ; sinon création (id null) ou modification.
	let form: (AgentDraft & { id: string | null }) | null = $state(null);
	let droits = $state('');
	let sait = $state('');
	let erreur = $state('');
	let message = $state('');
	let confirmer = $state(false);
	let occupe = $state(false);

	// Garde l'agent choisi dans l'adresse. Servo 0.8 refuse de réécrire une
	// adresse hubio:// (« Document cannot have URL rewritten ») : sans gravité.
	function adresse(query: string) {
		// Routeur par fragment : réécrire l'adresse sortirait du routeur
		// (et Servo le refuse sur hubio://). Le choix n'est plus gardé dans l'adresse.
		void query;
	}

	// La liste, les tiens d'abord, puis les installés, puis ceux du système
	// (provenance donnée par le cœur ; les désactivés y sont aussi).
	const groupes = $derived([
		{ titre: 'À toi', agents: agents.filter((a) => a.origin === 'user') },
		{ titre: 'Installés', agents: agents.filter((a) => a.origin === 'external') },
		{ titre: 'Système', agents: agents.filter((a) => a.origin === 'system') }
	]);

	async function charger() {
		const o = await core.componentsOverview();
		agents = o.components
			.filter((c) => c.kind === 'agent')
			.sort((a, b) => a.name.localeCompare(b.name));
	}

	async function voir(id: string) {
		choisi = id;
		form = null;
		erreur = '';
		message = '';
		confirmer = false;
		adresse(`?id=${encodeURIComponent(id)}`);
		try {
			detail = await core.getComponent(id);
		} catch (e) {
			detail = null;
			erreur = (e as Error).message;
		}
	}

	function brouillon(d: ComponentDetails): AgentDraft {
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

	function ouvrir(d: AgentDraft, id: string | null) {
		form = { ...d, id };
		droits = d.capabilities.join('\n');
		sait = d.provides.join('\n');
		erreur = '';
		message = '';
		confirmer = false;
	}

	function nouveau() {
		choisi = null;
		detail = null;
		ouvrir(structuredClone(MODELE), null);
	}

	function dupliquer() {
		if (!detail) return;
		const d = brouillon(detail);
		choisi = null;
		ouvrir({ ...d, name: `Copie de ${d.name}` }, null);
	}

	const lignes = (t: string) =>
		t
			.split('\n')
			.map((l) => l.trim())
			.filter(Boolean);

	function basculer(nom: string) {
		if (!form) return;
		form.tools = form.tools.includes(nom)
			? form.tools.filter((t) => t !== nom)
			: [...form.tools, nom];
	}

	// Les droits que les outils cochés demandent et qui manquent encore.
	let manquants = $derived.by(() => {
		if (!form) return [] as string[];
		const declares = lignes(droits).map((c) => c.split(':'));
		const out: string[] = [];
		for (const nom of form.tools) {
			const t = outils.find((o) => o.name === nom);
			if (!t) continue;
			for (const action of t.needs.actions) {
				const ok = declares.some(
					(c) => c[0] === t.needs.kind && (c[c.length - 1] === action || c[c.length - 1] === '*')
				);
				const besoin = `${t.needs.kind} : ${action}`;
				if (!ok && !out.includes(besoin)) out.push(besoin);
			}
		}
		return out;
	});

	async function enregistrer() {
		if (!form) return;
		occupe = true;
		erreur = '';
		const draft: AgentDraft = {
			name: form.name,
			instructions: form.instructions,
			capabilities: lignes(droits),
			tools: form.tools,
			provides: lignes(sait),
			tier: form.tier,
			plan: form.plan,
			turns: Number(form.turns) || 0
		};
		try {
			const d = form.id ? await core.updateAgent(form.id, draft) : await core.createAgent(draft);
			await charger();
			await voir(d.manifest.id);
			message = 'Enregistré. La prochaine tâche de cet agent suivra cette version.';
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			occupe = false;
		}
	}

	async function supprimer() {
		if (!detail) return;
		if (!confirmer) {
			confirmer = true;
			return;
		}
		occupe = true;
		try {
			await core.deleteAgent(detail.manifest.id);
			message = `${detail.manifest.name} supprimé.`;
			detail = null;
			choisi = null;
			adresse('?');
			await charger();
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			occupe = false;
			confirmer = false;
		}
	}

	onMount(() => {
		charger().catch((e) => (erreur = (e as Error).message));
		core
			.toolCatalog()
			.then((t) => (outils = t))
			.catch(() => {});
		if (choisi) voir(choisi);
	});
</script>

<div class="hb-page">
	<PageBar title="Agents" note="Les voir, en créer, les modifier.">
		<a class="hb-btn quiet" href={resolve('/components')}>Tous les composants</a>
		<button class="hb-btn primary" onclick={nouveau}>
			<PlusIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} /> Nouvel agent
		</button>
	</PageBar>

	<div class="hb-body side-left">
		<!-- La liste -->
		<nav class="hb-side">
			{#each groupes as g (g.titre)}
				{#if g.agents.length > 0}
					<div class="flex flex-col gap-1">
						<h2 class="hb-label px-2 pb-1">
							{g.titre} <span class="compte">{g.agents.length}</span>
						</h2>
						{#each g.agents as a (a.id)}
							<button class={['hb-row', choisi === a.id && 'active']} onclick={() => voir(a.id)}>
								<AppIcon id={a.id} kind="agent" size="sm" />
								<span class="min-w-0 flex-1">
									<span class="hb-row-title">{a.name}</span>
									<span class="hb-row-meta">{a.id}{a.enabled ? '' : ' · désactivé'}</span>
								</span>
							</button>
						{/each}
					</div>
				{/if}
			{/each}
			{#if agents.length === 0}
				<p class="hb-hint px-2">Aucun agent.</p>
			{/if}
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if erreur}<p class="hb-error">{erreur}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if form}
					<!-- Créer ou modifier -->
					<h1 class="hb-title">{form.id ? `Modifier ${form.name}` : 'Nouvel agent'}</h1>

					<div class="flex flex-col gap-5">
						<div class="hb-field">
							<label class="hb-label" for="nom">Nom</label>
							<input id="nom" class="hb-input" bind:value={form.name} placeholder="Résumé des mails" autocomplete="off" />
						</div>
						<div class="hb-field">
							<label class="hb-label" for="instr">Instructions (AGENTS.md)</label>
							<textarea id="instr" class="hb-input hb-mono" bind:value={form.instructions} rows="14"></textarea>
						</div>
						<div class="hb-field">
							<span class="hb-label">Outils</span>
							<div class="grid gap-1.5 sm:grid-cols-2">
								{#each outils as t (t.name)}
									{@const coche = form.tools.includes(t.name)}
									<!-- Sous Servo, une case non cochée ne se voit pas : la tuile
									     entière est le bouton, et montre l'état. -->
									<button
										type="button"
										class={['outil', coche && 'coche']}
										aria-pressed={coche}
										onclick={() => basculer(t.name)}
									>
										<span class="min-w-0 flex-1">
											<span class="hb-mono block">{t.name}</span>
											<span class="hb-hint block">{t.description}</span>
										</span>
										<span class="case">
											{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
										</span>
									</button>
								{/each}
							</div>
						</div>
						<div class="hb-field">
							<label class="hb-label" for="droits">Droits, un par ligne (type:portée:action)</label>
							<textarea
								id="droits"
								class="hb-input hb-mono"
								bind:value={droits}
								rows="4"
								placeholder="fs:~/Documents:read"
							></textarea>
							{#if manquants.length}
								<p class="hb-hint">
									Les outils cochés demandent aussi : {manquants.join(', ')} (par exemple
									<span class="hb-mono">fs:~/Documents:read</span>).
								</p>
							{/if}
							<p class="hb-hint">
								Un droit ne fait pas tout : chaque action passe encore par tes règles d’autonomie
								(autoriser, demander, refuser).
							</p>
						</div>
						<div class="grid gap-4 sm:grid-cols-3">
							<div class="hb-field">
								<label class="hb-label" for="palier">Modèle</label>
								<select id="palier" class="hb-input" bind:value={form.tier}>
									{#each TIERS as [v, l] (v)}<option value={v}>{l}</option>{/each}
								</select>
							</div>
							<div class="hb-field">
								<label class="hb-label" for="plan">Plan à approuver</label>
								<select id="plan" class="hb-input" bind:value={form.plan}>
									{#each PLANS as [v, l] (v)}<option value={v}>{l}</option>{/each}
								</select>
							</div>
							<div class="hb-field">
								<label class="hb-label" for="tours">Tours au plus</label>
								<input id="tours" class="hb-input" type="number" min="0" max="200" bind:value={form.turns} />
							</div>
						</div>
						<p class="hb-hint -mt-2">
							Modèle : petit (rapide, local), normal ou grand (le plus capable). Plan : jamais (chaque
							action sensible est demandée), si une action sensible est prévue, ou toujours (un plan à
							approuver avant d’agir).
						</p>
						<div class="hb-field">
							<label class="hb-label" for="sait">Ce qu’il sait faire, pour Hubio (un par ligne)</label>
							<textarea
								id="sait"
								class="hb-input hb-mono"
								bind:value={sait}
								rows="2"
								placeholder="task:resume-mails"
							></textarea>
						</div>
						<div class="flex gap-2">
							<button class="hb-btn primary" onclick={enregistrer} disabled={occupe}>Enregistrer</button>
							<button
								class="hb-btn quiet"
								onclick={() => (form?.id ? voir(form.id) : ((form = null), (erreur = '')))}>Annuler</button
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
									À toi
								{:else if detail.origin === 'external'}
									<LockIcon class="size-3" color={ink.muted} /> Installé
								{:else}
									<LockIcon class="size-3" color={ink.muted} /> Système
								{/if}
								· v{m.version}
							</p>
						</div>
					</header>

					<div class="flex flex-wrap gap-2">
						{#if detail.editable}
							<button class="hb-btn" onclick={() => detail && ouvrir(brouillon(detail), m.id)}>
								<PencilIcon class="size-3.5" color={ink.text} /> Modifier
							</button>
						{/if}
						{#if m.agent}
							<button class="hb-btn" onclick={dupliquer}>
								<CopyIcon class="size-3.5" color={ink.text} /> Dupliquer
							</button>
						{/if}
						{#if detail.editable || detail.origin === 'external'}
							<button class={['hb-btn', confirmer ? 'danger' : 'quiet']} onclick={supprimer} disabled={occupe}>
								<Trash2Icon class="size-3.5" color={confirmer ? ink.danger : ink.muted} />
								{confirmer ? 'Confirmer la suppression' : 'Supprimer'}
							</button>
						{/if}
					</div>

					<dl class="fiche">
						<dt>Identifiant</dt>
						<dd class="hb-mono">{m.id}</dd>
						<dt>Tâches</dt>
						<dd>{detail.tasks.total} au total, {detail.tasks.active} en cours</dd>
						{#if m.agent}
							<dt>Modèle</dt>
							<dd>{TIERS.find(([v]) => v === m.agent?.tier)?.[1] ?? m.agent.tier}</dd>
							<dt>Plan à approuver</dt>
							<dd>{PLANS.find(([v]) => v === m.agent?.plan)?.[1] ?? m.agent.plan}</dd>
							<dt>Tours au plus</dt>
							<dd>{m.agent.limits.turns || 'limite du système'}</dd>
							<dt>Outils</dt>
							<dd class="flex flex-wrap gap-1">
								{#each m.agent.tools as t (t)}<span class="hb-chip hb-mono">{t}</span>{:else}tous ceux que ses droits permettent{/each}
							</dd>
						{/if}
						<dt>Droits</dt>
						<dd class="flex flex-wrap gap-1">
							{#each m.capabilities as c (c)}<span class="hb-chip hb-mono">{c}</span>{:else}aucun{/each}
						</dd>
						<dt>Sait faire</dt>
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
								? 'Un agent installé ne se modifie pas ici : il se met à jour en installant une version plus grande (page Composants).'
								: 'Les agents du système ne se modifient pas.'}
							Duplique-le pour en faire une version à toi.
						</p>
					{/if}
				{:else}
					<div class="vide">
						<h1 class="hb-heading">Aucun agent choisi</h1>
						<p class="hb-text">
							Choisis un agent à gauche pour voir ce qu’il fait, ses droits et ses instructions, ou
							crées-en un.
						</p>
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
	/* La fiche d'un agent : une ligne par propriété, séparées d'un trait. */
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
	.outil {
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
	.outil:hover {
		background: var(--hb-surface);
	}
	.outil.coche {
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
	.coche .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.vide {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding-top: 4rem;
		text-align: center;
	}
</style>
