<script lang="ts">
	import { onMount } from 'svelte';
	import { core, type AuditEntry, type Component, type PendingRequest, type Task } from '#lib';
	import Tasks from '#lib/components/Tasks.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import Audit from '#lib/components/Audit.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';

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

<main class="mx-auto grid max-w-6xl gap-4 p-4 md:grid-cols-2">
	<header class="flex items-center gap-2 md:col-span-2">
		<h1 class="text-xl font-semibold">Hubio</h1>
		<Badge variant="secondary">{status}</Badge>
	</header>
	<Tasks {tasks} {agents} onchange={refresh} />
	<Pending {pending} onchange={refresh} />
	<Audit entries={audit} />
</main>
