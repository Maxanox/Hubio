<script lang="ts">
	// What follows the pointer while something is dragged into a hub
	// (#lib/drag.svelte.ts): its name, then "+ Lisbon trip" over a place
	// that takes it. Above everything, Hubio's modal included.
	import { drag } from '#lib/drag.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import FileIcon from '@lucide/svelte/icons/file';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';

	const ICONS = { doc: FileTextIcon, file: FileIcon, app: AppWindowIcon, view: AppWindowIcon, agent: BotIcon };
</script>

{#if drag.item}
	{@const Icon = ICONS[drag.item.member.kind]}
	<div class="ghost" style:transform="translate({drag.x + 14}px, {drag.y + 10}px)">
		<span class="ic"><Icon class="size-3.5" color={ink.muted} data-n="drag-ghost" /></span>
		<span class="name">{drag.item.label}</span>
		{#if drag.over}<span class="to">{drag.overVerb} {drag.overLabel}</span>{/if}
	</div>
{/if}

<style>
	.ghost {
		position: fixed;
		left: 0;
		top: 0;
		z-index: 100;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		max-width: 22rem;
		padding: 0.375rem 0.625rem 0.375rem 0.375rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.625rem;
		background: var(--hb-menu);
		box-shadow: 0 16px 40px var(--hb-shadow);
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
		pointer-events: none;
		animation: lift var(--hb-motion-1) var(--hb-ease-out) both;
	}
	@keyframes lift {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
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
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.to {
		flex: none;
		padding: 0.0625rem 0.4375rem;
		border-radius: 0.375rem;
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
		font-size: var(--hb-text-xs);
		white-space: nowrap;
	}
	:global(html.hb-dragging),
	:global(html.hb-dragging *) {
		cursor: grabbing !important;
		user-select: none !important;
	}
</style>
