<script lang="ts">
	import { core, type PendingRequest } from '#lib';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import ShieldQuestionIcon from '@lucide/svelte/icons/shield-question';
	import CheckIcon from '@lucide/svelte/icons/check';
	import XIcon from '@lucide/svelte/icons/x';
	import CheckCheckIcon from '@lucide/svelte/icons/check-check';
	import type { Resolution } from '#lib/core.js';

	let { pending, onchange }: { pending: PendingRequest[]; onchange: () => void } = $props();

	async function resolve(request: number, decision: Resolution) {
		await core.resolve(request, decision);
		onchange();
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><ShieldQuestionIcon class="size-4" /> À approuver</Card.Title>
		<Card.Description>Les actions qu'un agent ne peut pas faire sans vous.</Card.Description>
	</Card.Header>
	<Card.Content>
		{#if pending.length === 0}
			<p class="text-muted-foreground text-sm">Rien en attente.</p>
		{/if}
		<ul class="flex flex-col gap-2">
			{#each pending as p (p.request)}
				<li class="flex flex-col gap-2 rounded-md border px-3 py-2 text-sm">
					<!-- Les boutons d'abord : ils restent au même endroit d'une demande à l'autre. -->
					<div class="flex gap-2">
						<Button size="sm" onclick={() => resolve(p.request, 'once')}><CheckIcon /> Autoriser</Button>
						<Button size="sm" variant="secondary" title="Autoriser aussi les demandes identiques jusqu'à la fin de la tâche" onclick={() => resolve(p.request, 'for_task')}><CheckCheckIcon /> Pour la tâche</Button>
						<Button size="sm" variant="outline" onclick={() => resolve(p.request, 'deny')}><XIcon /> Refuser</Button>
					</div>
					<div><span class="font-medium">{p.component}</span> : {p.reason}</div>
					{#if p.labels?.untrusted}
						<p class="text-destructive text-xs">Attention : cette tâche a lu du contenu non fiable ({p.untrusted_from ?? '?'}). Vérifiez que l'action correspond bien à ce que vous avez demandé.</p>
					{:else if p.labels?.private}
						<p class="text-muted-foreground text-xs">Tâche privée : ses données ne sortent pas de la machine.</p>
					{/if}
					<code class="text-muted-foreground text-xs">{p.capability}</code>
				</li>
			{/each}
		</ul>
	</Card.Content>
</Card.Root>
