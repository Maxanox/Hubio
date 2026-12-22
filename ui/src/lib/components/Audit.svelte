<script lang="ts">
	import type { AuditEntry } from '#lib';

	let {
		entries,
		title = 'Audit log',
		hint = 'Every request, decision and action, chained by SHA-256 hashes.'
	}: { entries: AuditEntry[]; title?: string; hint?: string } = $props();

	function describe(e: AuditEntry): string {
		const { type: _, ...rest } = e.event;
		return JSON.stringify(rest);
	}
</script>

<section class="flex flex-col gap-2">
	<div>
		<h2 class="hb-heading">{title}</h2>
		<p class="hb-hint">{hint}</p>
	</div>
	<ul class="journal">
		{#each entries as e (e.seq)}
			<li>
				<span class="seq">{e.seq < 0 ? '' : e.seq}</span>
				<span class="actor">{e.actor}</span>
				<span class="type">{e.event.type}</span>
				<span class="detail">{describe(e)}</span>
			</li>
		{:else}
			<li class="nothing">Nothing yet.</li>
		{/each}
	</ul>
</section>

<style>
	.journal {
		max-height: 22rem;
		overflow: auto;
		padding: 0.25rem 0.75rem;
		border-radius: var(--hb-radius-md);
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
		font-family: var(--hb-font-mono);
		font-size: 0.6875rem;
		line-height: 1.5;
	}
	.journal li {
		display: flex;
		gap: 0.625rem;
		padding: 0.3rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.journal li:first-child {
		border-top: 0;
	}
	.seq {
		flex: none;
		width: 1.75rem;
		text-align: right;
		color: var(--hb-text-3);
	}
	.actor {
		flex: none;
		width: 9rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text);
	}
	.type {
		flex: none;
		width: 8.5rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text-2);
	}
	.detail {
		min-width: 0;
		word-break: break-all;
		color: var(--hb-text-3);
	}
	.nothing {
		font-family: var(--hb-font);
		color: var(--hb-text-3);
	}
</style>
