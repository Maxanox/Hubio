<script lang="ts">
	import { resolve } from '$app/paths';
	import { parametres } from '#lib/navigation.js';
	import { onMount } from 'svelte';
	import { core, type AuditEntry, type Component, type PendingRequest, type Task } from '#lib';
	import Tasks from '#lib/components/Tasks.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import Audit from '#lib/components/Audit.svelte';
	import PageBar from '#lib/components/PageBar.svelte';

	// Depuis l'accueil, « Confier à un agent » arrive ici avec la tâche à remplir.
	const proposee = parametres().get('tache') ?? '';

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

<div class="hb-page">
	<PageBar title="Activité" note={status}>
		<a class="hb-btn" href={resolve('/components')}>Composants</a>
		<a class="hb-btn" href={resolve('/agents/manage')}>Gérer les agents</a>
	</PageBar>

	<div class="hb-body side-right">
		<main class="hb-main">
			<div class="hb-column hb-enter">
				<Tasks {tasks} {agents} initial={proposee} onchange={refresh} />
				<Audit entries={audit} />
			</div>
		</main>
		<aside class="hb-side">
			<Pending {pending} agentName={(id) => agents.find((a) => a.id === id)?.name} onchange={refresh} />
		</aside>
	</div>
</div>
