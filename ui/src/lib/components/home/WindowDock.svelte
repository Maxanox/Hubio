<script lang="ts">
	// Le basculeur : l'accueil et les apps ouvertes, toujours visible en bas
	// (le shell affiche les apps au-dessus, dans la zone centrale). Un clic
	// ramène une app devant, la croix la ferme.
	import type { WindowInfo } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import HouseIcon from '@lucide/svelte/icons/house';
	import { ink } from '#lib/palette.svelte.js';

	let {
		available,
		windows,
		onfocus,
		onclose,
		onhome
	}: {
		available: boolean;
		windows: WindowInfo[];
		onfocus: (w: WindowInfo) => void;
		onclose: (w: WindowInfo) => void;
		onhome: () => void;
	} = $props();

	const apps = $derived(windows.filter((w) => !w.home));
	const overHome = $derived(!windows.some((w) => w.focused && !w.home));
</script>

<footer class="dock">
	<button class="window body home-shell" class:active={overHome} onclick={onhome} title="Back to home">
		<HouseIcon class="size-3.5" color={ink.muted} />
		<span>Home</span>
	</button>
	{#if !available}
		<span class="note">This shell doesn't manage apps.</span>
	{:else if apps.length === 0}
		<span class="note">No open apps.</span>
	{:else}
		<ul class="flex min-w-0 flex-1 gap-1.5 overflow-x-auto">
			{#each apps as w (w.id)}
				<li class="window" class:active={w.focused}>
					<button class="body" onclick={() => onfocus(w)} title="Show {w.title || w.app_id}">
						<AppIcon id={w.app_id} kind="app" size="xs" />
						<span class="truncate">{w.title || w.app_id || 'Untitled'}</span>
					</button>
					<button class="close" onclick={() => onclose(w)} title="Close" aria-label="Close {w.title}">
						<XIcon class="size-3.5" color={ink.muted} />
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	<span class="shortcuts">
		<span class="shortcut"><kbd>Ctrl</kbd><kbd>Alt</kbd><kbd>H</kbd> Home</span>
		<span class="shortcut"><kbd>Alt</kbd><kbd>Tab</kbd> Next app</span>
	</span>
</footer>

<style>
	.dock {
		display: flex;
		align-items: center;
		gap: 1rem;
		flex: none;
		height: 2.75rem;
		padding: 0 1rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text);
		border-top: 1px solid var(--hb-line);
	}
	.note {
		color: var(--hb-text-3);
	}
	.window {
		display: flex;
		align-items: center;
		flex: none;
		max-width: 16rem;
		height: 2rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.window:hover {
		background: var(--hb-surface-hover);
	}
	.window.active {
		border-color: var(--hb-accent);
		background: var(--hb-surface-hover);
	}
	.home-shell {
		flex: none;
		padding: 0 0.6rem;
	}
	.body {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		padding: 0 0.375rem 0 0.3rem;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
		cursor: pointer;
	}
	.close {
		display: inline-flex;
		padding: 0.3rem;
		margin-right: 0.2rem;
		border-radius: 0.375rem;
		cursor: pointer;
	}
	.close:hover {
		background: var(--hb-danger-soft);
	}
	.shortcuts {
		display: flex;
		gap: 1.25rem;
		margin-left: auto;
		flex: none;
		color: var(--hb-text-3);
	}
	.shortcut {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
	}
	kbd {
		font-family: inherit;
		font-size: 0.6875rem;
		line-height: 1;
		padding: 0.2rem 0.35rem;
		border-radius: 0.3rem;
		background: var(--hb-surface-hover);
		color: var(--hb-text-2);
	}
	kbd:last-of-type {
		margin-right: 0.25rem;
	}
</style>
