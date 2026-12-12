<script lang="ts">
	// Ce qu'un agent a fait dans un thread (ou Hubio dans sa conversation),
	// lisible : tiré de l'audit chaîné (`thread_activity`). L'audit complet
	// est dans Settings › Audit log.
	import type { AuditEntry } from '#lib';
	import { decrire } from '#lib/journal.js';

	let {
		entries,
		agentName
	}: { entries: AuditEntry[]; agentName: (id?: string) => string | undefined } = $props();
	const lignes = $derived(entries.map((e) => decrire(e, agentName)));
</script>

<ol class="journal">
	{#each lignes as l (l.seq)}
		<li class={l.ton}>
			<span class="heure">{l.heure}</span>
			<span class="min-w-0">
				<span class="texte">{l.texte}</span>
				{#if l.detail}<span class="detail">{l.detail}</span>{/if}
			</span>
		</li>
	{:else}
		<li class="rien">Nothing yet.</li>
	{/each}
</ol>

<style>
	.journal {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		margin: 0;
		padding: 0.625rem 0.75rem;
		list-style: none;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		font-size: var(--hb-text-sm);
		line-height: 1.45;
	}
	li {
		display: flex;
		gap: 0.625rem;
	}
	.heure {
		flex: none;
		font-variant-numeric: tabular-nums;
		color: var(--hb-text-3);
	}
	.texte {
		color: var(--hb-text);
	}
	.detail {
		display: block;
		color: var(--hb-text-3);
		overflow-wrap: anywhere;
	}
	.ok .texte {
		color: var(--hb-ok, var(--hb-text));
	}
	.attention .texte {
		color: var(--hb-warn, var(--hb-text));
	}
	.danger .texte {
		color: var(--hb-danger);
	}
	.rien {
		color: var(--hb-text-3);
	}
</style>
