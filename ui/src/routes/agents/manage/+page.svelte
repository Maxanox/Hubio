<script lang="ts">
	// Gérer ses agents : les voir (infos, droits, instructions), en créer,
	// les modifier, les supprimer. Les agents du système se consultent et se
	// dupliquent ; seuls ceux de l'utilisateur se modifient. Le cœur vérifie
	// tout (crates/hubio-core/src/agents.rs) : cette page affiche ses erreurs.
	import { onMount } from 'svelte';
	import {
		core,
		type AgentDraft,
		type Component,
		type ComponentDetails,
		type ToolInfo
	} from '#lib';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { NativeSelect, NativeSelectOption } from '#lib/components/ui/native-select/index.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import SaveIcon from '@lucide/svelte/icons/save';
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
		capabilities: ['model:local:invoke'],
		tools: [],
		provides: [],
		tier: 'small',
		plan: 'never',
		turns: 15
	};

	let agents: Component[] = $state([]);
	let outils: ToolInfo[] = $state([]);
	let choisi: string | null = $state(new URLSearchParams(location.search).get('id'));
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
		try {
			history.replaceState(null, '', query);
		} catch {
			/* Servo */
		}
	}

	const origine = (id: string) => (id.startsWith('user.') ? 'user' : 'system');

	async function charger() {
		const c = await core.listComponents();
		agents = c.filter((c) => c.kind === 'agent').sort((a, b) => a.name.localeCompare(b.name));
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

<main
	class="bg-background text-foreground mx-auto grid min-h-screen max-w-6xl content-start gap-4 p-4 md:grid-cols-[18rem_1fr]"
>
	<header class="flex flex-wrap items-center gap-2 md:col-span-2">
		<Button variant="ghost" size="sm" href="/"><ArrowLeftIcon /> Accueil</Button>
		<h1 class="text-xl font-semibold">Agents</h1>
		<span class="text-muted-foreground text-sm">Les voir, en créer, les modifier.</span>
		<div class="grow"></div>
		<Button size="sm" onclick={nouveau}><PlusIcon /> Nouvel agent</Button>
	</header>

	<!-- La liste -->
	<nav class="flex flex-col gap-1">
		{#each agents as a (a.id)}
			<button
				class="hover:bg-accent flex items-center gap-2 rounded-md border px-3 py-2 text-left text-sm {choisi ===
				a.id
					? 'bg-accent border-ring'
					: 'border-border'}"
				onclick={() => voir(a.id)}
			>
				<span class="grow">
					<span class="block font-medium">{a.name}</span>
					<span class="text-muted-foreground block text-xs">{a.id}</span>
				</span>
				{#if origine(a.id) === 'user'}
					<Badge variant="secondary">à vous</Badge>
				{:else}
					<Badge variant="outline">système</Badge>
				{/if}
			</button>
		{:else}
			<p class="text-muted-foreground text-sm">Aucun agent.</p>
		{/each}
	</nav>

	<section class="flex flex-col gap-4">
		{#if erreur}
			<p class="border-destructive text-destructive rounded-md border px-3 py-2 text-sm">{erreur}</p>
		{/if}
		{#if message}
			<p class="text-muted-foreground text-sm">{message}</p>
		{/if}

		{#if form}
			<!-- Créer ou modifier -->
			<div class="flex flex-col gap-4 rounded-lg border p-4">
				<h2 class="text-lg font-semibold">
					{form.id ? `Modifier ${form.name}` : 'Nouvel agent'}
				</h2>
				<div class="grid gap-1.5">
					<Label for="nom">Nom</Label>
					<Input id="nom" bind:value={form.name} placeholder="Résumé des mails" />
				</div>
				<div class="grid gap-1.5">
					<Label for="instr">Instructions (AGENTS.md)</Label>
					<textarea
						id="instr"
						bind:value={form.instructions}
						rows="14"
						class="border-input focus-visible:border-ring w-full rounded-md border bg-transparent px-3 py-2 font-mono text-sm outline-none"
					></textarea>
				</div>
				<div class="grid gap-1.5">
					<span class="text-sm font-medium">Outils</span>
					<div class="grid gap-1 sm:grid-cols-2">
						{#each outils as t (t.name)}
							<!-- Sous Servo, une case non cochée ne se voit pas : la tuile
							     entière montre l'état (bordure, fond). -->
							<label
								class="hover:bg-accent flex items-start gap-2 rounded-md border p-2 text-sm {form.tools.includes(
									t.name
								)
									? 'bg-accent border-ring'
									: 'border-border'}"
							>
								<input
									type="checkbox"
									checked={form.tools.includes(t.name)}
									onchange={() => basculer(t.name)}
									class="mt-1"
								/>
								<span>
									<span class="font-mono">{t.name}</span>
									<span class="text-muted-foreground block text-xs">{t.description}</span>
								</span>
							</label>
						{/each}
					</div>
				</div>
				<div class="grid gap-1.5">
					<Label for="droits">Droits, un par ligne (type:portée:action)</Label>
					<textarea
						id="droits"
						bind:value={droits}
						rows="4"
						placeholder="fs:~/Documents:read"
						class="border-input focus-visible:border-ring w-full rounded-md border bg-transparent px-3 py-2 font-mono text-sm outline-none"
					></textarea>
					{#if manquants.length}
						<p class="text-muted-foreground text-xs">
							Les outils cochés demandent aussi : {manquants.join(', ')} (par exemple
							<span class="font-mono">fs:~/Documents:read</span>).
						</p>
					{/if}
					<p class="text-muted-foreground text-xs">
						Un droit ne fait pas tout : chaque action passe encore par vos règles d’autonomie
						(autoriser, demander, refuser).
					</p>
				</div>
				<div class="grid gap-4 sm:grid-cols-3">
					<div class="grid gap-1.5">
						<Label for="palier">Modèle</Label>
						<NativeSelect id="palier" bind:value={form.tier}>
							{#each TIERS as [v, l] (v)}<NativeSelectOption value={v}>{l}</NativeSelectOption>{/each}
						</NativeSelect>
					</div>
					<div class="grid gap-1.5">
						<Label for="plan">Plan à approuver</Label>
						<NativeSelect id="plan" bind:value={form.plan}>
							{#each PLANS as [v, l] (v)}<NativeSelectOption value={v}>{l}</NativeSelectOption>{/each}
						</NativeSelect>
					</div>
					<div class="grid gap-1.5">
						<Label for="tours">Tours au plus</Label>
						<Input id="tours" type="number" min="0" max="200" bind:value={form.turns} />
					</div>
				</div>
				<p class="text-muted-foreground -mt-2 text-xs">
					Modèle : petit (rapide, local), normal ou grand (le plus capable). Plan : jamais (chaque
					action sensible est demandée), si une action sensible est prévue, ou toujours (un plan à
					approuver avant d’agir).
				</p>
				<div class="grid gap-1.5">
					<Label for="sait">Ce qu’il sait faire, pour Hubio (un par ligne)</Label>
					<textarea
						id="sait"
						bind:value={sait}
						rows="2"
						placeholder="task:resume-mails"
						class="border-input focus-visible:border-ring w-full rounded-md border bg-transparent px-3 py-2 font-mono text-sm outline-none"
					></textarea>
				</div>
				<div class="flex gap-2">
					<Button onclick={enregistrer} disabled={occupe}><SaveIcon /> Enregistrer</Button>
					<Button
						variant="ghost"
						onclick={() => (form?.id ? voir(form.id) : ((form = null), (erreur = '')))}
						>Annuler</Button
					>
				</div>
			</div>
		{:else if detail}
			<!-- Consulter -->
			{@const m = detail.manifest}
			<div class="flex flex-col gap-4 rounded-lg border p-4">
				<div class="flex flex-wrap items-center gap-2">
					<h2 class="text-lg font-semibold">{m.name}</h2>
					<Badge variant="outline">v{m.version}</Badge>
					{#if detail.editable}
						<Badge variant="secondary">à vous</Badge>
					{:else}
						<Badge variant="outline"><LockIcon /> système</Badge>
					{/if}
					<div class="grow"></div>
					{#if detail.editable}
						<Button size="sm" variant="outline" onclick={() => detail && ouvrir(brouillon(detail), m.id)}
							><PencilIcon /> Modifier</Button
						>
						<Button size="sm" variant={confirmer ? 'destructive' : 'outline'} onclick={supprimer} disabled={occupe}>
							<Trash2Icon />
							{confirmer ? 'Confirmer la suppression' : 'Supprimer'}
						</Button>
					{/if}
					{#if m.agent}
						<Button size="sm" variant="outline" onclick={dupliquer}><CopyIcon /> Dupliquer</Button>
					{/if}
				</div>
				<dl class="grid gap-x-4 gap-y-2 text-sm sm:grid-cols-[10rem_1fr]">
					<dt class="text-muted-foreground">Identifiant</dt>
					<dd class="font-mono">{m.id}</dd>
					<dt class="text-muted-foreground">Tâches</dt>
					<dd>{detail.tasks.total} au total, {detail.tasks.active} en cours</dd>
					{#if m.agent}
						<dt class="text-muted-foreground">Modèle</dt>
						<dd>{TIERS.find(([v]) => v === m.agent?.tier)?.[1] ?? m.agent.tier}</dd>
						<dt class="text-muted-foreground">Plan à approuver</dt>
						<dd>{PLANS.find(([v]) => v === m.agent?.plan)?.[1] ?? m.agent.plan}</dd>
						<dt class="text-muted-foreground">Tours au plus</dt>
						<dd>{m.agent.limits.turns || 'limite du système'}</dd>
						<dt class="text-muted-foreground">Outils</dt>
						<dd class="flex flex-wrap gap-1">
							{#each m.agent.tools as t (t)}<Badge variant="outline" class="font-mono">{t}</Badge>{:else}tous ceux que ses droits permettent{/each}
						</dd>
					{/if}
					<dt class="text-muted-foreground">Droits</dt>
					<dd class="flex flex-wrap gap-1">
						{#each m.capabilities as c (c)}<Badge variant="secondary" class="font-mono">{c}</Badge>{:else}aucun{/each}
					</dd>
					<dt class="text-muted-foreground">Sait faire</dt>
					<dd class="font-mono">{m.provides.join(', ') || '—'}</dd>
				</dl>
				{#if detail.instructions !== null}
					<div class="grid gap-1.5">
						<span class="text-sm font-medium">Instructions (AGENTS.md)</span>
						<pre
							class="bg-muted max-h-[28rem] overflow-auto rounded-md p-3 font-mono text-xs whitespace-pre-wrap">{detail.instructions}</pre>
					</div>
				{/if}
				{#if !detail.editable}
					<p class="text-muted-foreground text-xs">
						Les agents du système ne se modifient pas. Dupliquez-le pour en faire une version à vous.
					</p>
				{/if}
			</div>
		{:else}
			<p class="text-muted-foreground text-sm">
				Choisissez un agent pour voir ce qu’il fait, ses droits et ses instructions, ou créez-en un.
			</p>
		{/if}
	</section>
</main>
