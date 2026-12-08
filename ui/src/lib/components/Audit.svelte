<script lang="ts">
	import type { AuditEntry } from '#lib';
	import * as Card from '#lib/components/ui/card/index.js';
	import ScrollTextIcon from '@lucide/svelte/icons/scroll-text';

	let { entries }: { entries: AuditEntry[] } = $props();

	function describe(e: AuditEntry): string {
		const { type: _, ...rest } = e.event;
		return JSON.stringify(rest);
	}
</script>

<Card.Root class="md:col-span-2">
	<Card.Header>
		<Card.Title class="flex items-center gap-2"><ScrollTextIcon class="size-4" /> Journal d'audit</Card.Title>
		<Card.Description>Chaque demande, décision et action, chaînée par empreintes SHA-256.</Card.Description>
	</Card.Header>
	<Card.Content>
		<ul class="max-h-80 overflow-auto font-mono text-xs">
			{#each entries as e (e.seq)}
				<li class="flex gap-2 border-b py-1 last:border-0">
					<span class="text-muted-foreground w-8 shrink-0 text-right">{e.seq}</span>
					<span class="w-40 shrink-0 truncate font-semibold">{e.actor}</span>
					<span class="w-40 shrink-0">{e.event.type}</span>
					<span class="text-muted-foreground break-all">{describe(e)}</span>
				</li>
			{/each}
		</ul>
	</Card.Content>
</Card.Root>
