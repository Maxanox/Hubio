<script lang="ts">
	// The corner of a table, as a preview: its first rows and columns.
	import type { TableCells } from '#lib';

	let { cells, rows = 8, columns = 4 }: { cells: TableCells; rows?: number; columns?: number } = $props();

	const width = $derived(Math.max(0, ...cells.rows.map((r) => r.length)));
	const shown = $derived(cells.rows.slice(0, rows).map((r) => r.slice(0, columns)));
	const moreRows = $derived(cells.rows.length - shown.length + cells.more_rows);
	const moreColumns = $derived(Math.max(0, width - columns) + cells.more_columns);
	const counted = (n: number, what: string) => (n > 0 ? `${n} more ${what}${n > 1 ? 's' : ''}` : '');
	const more = $derived([counted(moreRows, 'row'), counted(moreColumns, 'column')].filter(Boolean).join(', '));
</script>

<div class="peek">
	{#each shown as row, i (i)}
		<div class="line">
			{#each row as cell, j (j)}
				<span class={['cell', cell.n && 'number', cell.b && 'bold']}>{cell.v}</span>
			{/each}
		</div>
	{/each}
</div>
{#if more}<p class="hb-hint more">{more}</p>{/if}

<style>
	.peek {
		overflow: hidden;
		font-size: var(--hb-text-xs);
		line-height: 1.4;
		color: var(--hb-text-2);
	}
	.line {
		display: flex;
		border-bottom: 1px solid var(--hb-line);
	}
	.line:last-child {
		border-bottom: 0;
	}
	.cell {
		flex: 1 1 0;
		min-width: 0;
		min-height: 1.75rem;
		padding: 0.3125rem 0.375rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* What the row is about, then its figures. */
	.cell:first-child {
		flex-grow: 1.6;
		padding-left: 0;
		color: var(--hb-text);
	}
	.cell:last-child {
		padding-right: 0;
	}
	.number {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.bold {
		font-weight: 600;
		color: var(--hb-text);
	}
	.more {
		margin-top: 0.375rem;
	}
</style>
