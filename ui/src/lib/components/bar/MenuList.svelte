<script lang="ts" module>
	import type LayersIcon from '@lucide/svelte/icons/layers';
	/** A row of a bar menu. */
	export interface MenuRow {
		id: string;
		label: string;
		icon: typeof LayersIcon;
		/** A hub's tint: the icon in a tinted square. */
		color?: string;
		/** What it is in Hubio (`app:<id>`, `file:<path>`, `doc:<path>`): shown
		 *  with the icon it has everywhere else. */
		ref?: string;
		/** On the right, quiet ("3 tabs", "12 min", "Ctrl 2"). */
		right?: string;
		/** On the right, in green (what is running: "18:42 left"). */
		live?: string;
		/** The key, on the right. */
		key?: string;
		/** This is where you are. */
		current?: boolean;
		/** An approval is waiting (amber dot). */
		waiting?: boolean;
		/** A group title before this row. */
		group?: string;
	}
	let count = 0;
</script>

<script lang="ts">
	// The rows of a bar menu (breadcrumb, Go anywhere). They come in late and
	// staggered (110 ms then 28 ms each, rule 1); the highlighted row follows
	// the arrow keys as well as the pointer.
	import { ink } from '#lib/palette.svelte.js';
	import { entryOf } from '#lib/files.js';
	import FileIcon from '../files/FileIcon.svelte';
	import AppIcon from '../home/AppIcon.svelte';

	let {
		rows,
		highlighted,
		delay = 110,
		onchoose,
		onhover
	}: {
		rows: MenuRow[];
		highlighted: number;
		/** The first row's delay (ms). */
		delay?: number;
		onchoose: (r: MenuRow) => void;
		onhover: (i: number) => void;
	} = $props();

	const uid = ++count;
	const tint = (c: string) => c.replace('rgb(', 'rgba(').replace(')', ', 0.16)');
</script>

{#each rows as r, i (r.id)}
	{@const Icon = r.icon}
	{#if r.group}<div class="group">{r.group}</div>{/if}
	<button
		class={['row', r.current && 'current', i === highlighted && 'highlighted']}
		role="menuitem"
		style:animation-delay="{delay + 28 * Math.min(i, 12)}ms"
		onclick={() => onchoose(r)}
		onmousemove={() => i !== highlighted && onhover(i)}
	>
		{#if r.ref?.startsWith('app:')}
			<span class="ic own"><AppIcon id={r.ref.slice(4)} kind="app" size="xs" /></span>
		{:else if r.ref}
			<span class="ic own"><FileIcon entry={entryOf(r.ref.slice(r.ref.indexOf(':') + 1))} thumb={48} /></span>
		{:else}
		<span class="ic" style:background={r.color ? tint(r.color) : undefined}>
			<Icon class="size-3.5" color={r.color ?? (r.current ? ink.text : ink.muted)} data-n="lm-{uid}-{i}" />
		</span>
		{/if}
		<span class="name">{r.label}</span>
		{#if r.waiting}<span class="dot" title="Needs your approval"></span>{/if}
		<span class="right">
			{#if r.live}<span class="live">{r.live}</span>{/if}
			{#if r.right}<span>{r.right}</span>{/if}
			{#if r.key}<span class="hb-kbd">{r.key}</span>{/if}
		</span>
	</button>
{/each}

<style>
	.group {
		padding: 0.5rem 0.625rem 0.2rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		min-height: 2.375rem;
		padding: 0.375rem 0.625rem;
		border: 0;
		border-radius: 0.5625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
		animation: row-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	@keyframes row-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.row.current {
		color: var(--hb-text);
		font-weight: 500;
	}
	.row.highlighted {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.ic {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.4375rem;
		background: var(--hb-surface-hover);
	}
	.ic.own {
		background: none;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dot {
		flex: none;
		width: 0.4rem;
		height: 0.4rem;
		border-radius: 50%;
		background: var(--hb-warn);
	}
	.right {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		margin-left: auto;
		padding-left: 0.75rem;
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-text-3);
		white-space: nowrap;
	}
	.live {
		color: var(--hb-ok);
	}
	:global(html.hb-reduce-motion) .row {
		animation-duration: 1ms;
		animation-delay: 0ms !important;
	}
</style>
