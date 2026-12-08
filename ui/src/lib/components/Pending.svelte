<script lang="ts">
	import { core, type PendingRequest } from '#lib';

	let { pending, onchange }: { pending: PendingRequest[]; onchange: () => void } = $props();

	async function resolve(request: number, approve: boolean) {
		await core.resolve(request, approve);
		onchange();
	}
</script>

<section>
	<h2>À approuver</h2>
	{#if pending.length === 0}
		<p class="empty">Rien en attente.</p>
	{/if}
	<ul>
		{#each pending as p (p.request)}
			<li>
				<!-- Les boutons avant le texte : ils restent au même endroit d'une demande à l'autre. -->
				<button onclick={() => resolve(p.request, true)}>Autoriser</button>
				<button onclick={() => resolve(p.request, false)}>Refuser</button>
				{p.component} : {p.reason} <code>{p.capability}</code>
			</li>
		{/each}
	</ul>
</section>

<style>
	.empty {
		color: #888;
	}
	code {
		font-size: 0.8rem;
		color: #888;
	}
</style>
