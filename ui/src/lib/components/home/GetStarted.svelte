<script lang="ts">
	// A Home that has just started: things to do right now, each one real.
	// It goes away by itself once there are hubs, apps and threads to show.
	import ModelSetup from '../ModelSetup.svelte';
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import BellIcon from '@lucide/svelte/icons/bell';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import PaletteIcon from '@lucide/svelte/icons/palette';
	import MessageCircleIcon from '@lucide/svelte/icons/message-circle';

	/** Written in the field, for the user to change and send. */
	function ask(text: string) {
		session.draft = text;
		session.openModal('chat');
	}
	const cards: { icon: typeof BlocksIcon; title: string; text: string; run: () => void }[] = [
		{
			icon: MessageCircleIcon,
			title: 'Ask anything',
			text: 'Hubio answers here, and hands long work to threads.',
			run: () => ask('Explain how a heat pump works, simply')
		},
		{
			icon: BlocksIcon,
			title: 'Make your own app',
			text: 'Describe it: it is built and opened for you.',
			run: () => ask('Make me a habit tracker app with a streak for each habit')
		},
		{
			icon: LayersIcon,
			title: 'Start a hub',
			text: 'A trip, a course, a project: everything in one place.',
			run: () => ask('Create a hub for my weekend in Lisbon, with a doc of ideas')
		},
		{
			icon: BellIcon,
			title: 'Stop keeping it in mind',
			text: 'Reminders and routines, in your own words.',
			run: () => void goto(resolve('/agenda'))
		},
		{
			icon: FileTextIcon,
			title: 'Write something',
			text: 'Docs is one key away, and Hubio can help in it.',
			run: () => void goto(resolve('/app') + '?id=org.hubio.docs')
		},
		{
			icon: PaletteIcon,
			title: 'Make it yours',
			text: 'Light or dark, colours, backdrop.',
			run: () => session.openSettings('interface')
		}
	];
</script>

<section>
	{#if session.needsModel}<ModelSetup />{/if}
	<header>
		<h2>Good first things</h2>
		<p>{shortcutKey('chat', ' ')} opens Hubio from anywhere: search, ask, compute, launch.</p>
	</header>
	<div class="cards">
		{#each cards as c, i (c.title)}
			<button onclick={c.run}>
				<span class="icon"><c.icon class="size-4" color={ink.accent} data-n="start-{i}" /></span>
				<span class="name">{c.title}</span>
				<span class="text">{c.text}</span>
			</button>
		{/each}
	</div>
</section>

<style>
	section {
		grid-column: 1 / -1;
		display: flex;
		flex-direction: column;
		gap: 0.875rem;
		padding-top: 0.75rem;
	}
	header {
		display: flex;
		align-items: baseline;
		gap: 0.75rem;
	}
	h2 {
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	p {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 0.75rem;
	}
	button {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.25rem;
		padding: 0.875rem 1rem 1rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	button:hover {
		border-color: var(--hb-accent-line);
		background: var(--hb-surface-hover);
	}
	.icon {
		display: inline-grid;
		place-items: center;
		width: 1.875rem;
		height: 1.875rem;
		margin-bottom: 0.375rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-accent-soft);
	}
	.name {
		font-size: var(--hb-text-sm);
		font-weight: 600;
	}
	.text {
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
	}
</style>
