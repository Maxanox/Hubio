<script lang="ts">
	import { onMount } from 'svelte';
	import { core, type AuditEntry, type Component, type PendingRequest, type Task } from '#lib';
	import Tasks from '#lib/components/Tasks.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import Audit from '#lib/components/Audit.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';

	// Depuis l'accueil, « Confier à un agent » arrive ici avec la tâche à remplir.
	const proposee = new URLSearchParams(location.search).get('tache') ?? '';

	let status = $state('…');
	let tasks: Task[] = $state([]);
	let agents: Component[] = $state([]);
	let pending: PendingRequest[] = $state([]);
	let audit: AuditEntry[] = $state([]);

	// On ne remplace une liste que si elle a changé : le sondage toutes les 2 s ne
	// touche alors pas au DOM quand rien ne bouge.
	let vu = { tasks: '', pending: '', audit: '' };
	function change(cle: keyof typeof vu, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === vu[cle]) return false;
		vu[cle] = json;
		return true;
	}

	async function refresh() {
		try {
			const pong = await core.ping();
			const s = `cœur ${pong.version}`;
			if (status !== s) status = s;
			const [t, p, a] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				core.auditTail(30)
			]);
			if (change('tasks', t)) tasks = t;
			if (change('pending', p)) pending = p;
			if (change('audit', a)) audit = a;
		} catch (e) {
			status = `erreur : ${(e as Error).message}`;
		}
	}

	onMount(() => {
		core
			.listComponents()
			.then((c) => (agents = c.filter((c) => c.kind === 'agent')))
			.catch(() => {});
		refresh();
		const timer = setInterval(refresh, 2000);
		return () => clearInterval(timer);
	});
</script>

<main class="bg-background text-foreground mx-auto grid min-h-screen max-w-6xl content-start gap-4 p-4 md:grid-cols-2">
	<header class="flex items-center gap-2 md:col-span-2">
		<Button variant="ghost" size="sm" href="/"><ArrowLeftIcon /> Accueil</Button>
		<h1 class="text-xl font-semibold">Activité</h1>
		<Badge variant="secondary">{status}</Badge>
		<Button variant="outline" size="sm" href="/agents/manage" class="ml-auto">Gérer les agents</Button>
	</header>
	<Tasks {tasks} {agents} initial={proposee} onchange={refresh} />
	<Pending {pending} onchange={refresh} />
	<Audit entries={audit} />
</main>
