<script lang="ts">
	import { onMount } from 'svelte';
	import { core, type AuditEntry, type Component, type PendingRequest, type Task } from '#lib';
	import Tasks from '#lib/components/Tasks.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import Audit from '#lib/components/Audit.svelte';

	let status = $state('…');
	let tasks: Task[] = $state([]);
	let agents: Component[] = $state([]);
	let pending: PendingRequest[] = $state([]);
	let audit: AuditEntry[] = $state([]);

	async function refresh() {
		try {
			const pong = await core.ping();
			status = `cœur ${pong.version}`;
			[tasks, pending, audit] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				core.auditTail(30)
			]);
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

<main>
	<h1>Hubio <small>{status}</small></h1>
	<Tasks {tasks} {agents} onchange={refresh} />
	<Pending {pending} onchange={refresh} />
	<Audit entries={audit} />
</main>

<style>
	main {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 1rem;
		padding: 1rem;
	}
	h1 {
		grid-column: 1 / -1;
		margin: 0;
		font-size: 1.25rem;
	}
</style>
