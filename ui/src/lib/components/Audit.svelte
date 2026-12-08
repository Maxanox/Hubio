<script lang="ts">
	import type { AuditEntry } from '#lib';

	let { entries }: { entries: AuditEntry[] } = $props();

	function describe(e: AuditEntry): string {
		const { type, ...rest } = e.event;
		return `${type} ${JSON.stringify(rest)}`;
	}
</script>

<section class="audit">
	<h2>Journal d'audit</h2>
	<ul>
		{#each entries as e (e.seq)}
			<li><span class="seq">{e.seq}</span> <strong>{e.actor}</strong> {describe(e)}</li>
		{/each}
	</ul>
</section>

<style>
	.audit {
		grid-column: 1 / -1;
	}
	ul {
		list-style: none;
		padding: 0;
		font-family: ui-monospace, monospace;
		font-size: 0.8rem;
		max-height: 20rem;
		overflow: auto;
	}
	.seq {
		color: #888;
		display: inline-block;
		min-width: 2.5rem;
		text-align: right;
	}
</style>
