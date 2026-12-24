<script lang="ts">
	// A hub that holds nothing yet: what Hubio can start in it, in its
	// colours. Each one writes the request in the field, to change and send.
	import { hubTheme, nextTheme } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { breadcrumb } from '#lib/breadcrumb.svelte.js';
	import type { Hub } from '#lib/hubs.js';
	import { art, artWidth } from '../widget/art.js';
	import { blockLook } from '../widget/block-look.js';
	import { n } from '#lib/svg-number.js';

	let { hub }: { hub: Hub } = $props();

	function ask(text: string) {
		session.draft = text;
		session.openModal('chat');
	}
	const name = $derived(`“${hub.name}”`);
	const starts = $derived([
		{
			title: 'Get it going',
			text: 'Hubio asks you two questions, then writes a first checklist here.',
			art: 'rocket',
			theme: hubTheme(hub.id),
			run: () => ask(`Help me start the hub ${name}: ask me what it is for, then write a first checklist in it`)
		},
		{
			title: 'Set the date',
			text: 'A day to go to, and this page counts down to it.',
			art: 'calendar',
			theme: nextTheme(hubTheme(hub.id)),
			run: () => ask(`Add a date to the hub ${name}: `)
		},
		{
			title: 'Bring what you have',
			text: 'Docs, tables, files, apps and Web pages.',
			art: 'suitcase',
			theme: nextTheme(nextTheme(hubTheme(hub.id))),
			run: () => breadcrumb.openTabMenu()
		}
	]);
</script>

<div class="starts">
	{#each starts as s (s.title)}
		{@const look = blockLook(s.theme)}
		<button onclick={s.run} style="background: {look.background}; color: {look.tokens.text}; --muted: {look.tokens.muted}">
			{#key look}
				<svg viewBox="0 0 {artWidth(s.art)} 100" data-n={n()}>{@html art(s.art, undefined, look.bright ? look.tokens.text : undefined)}</svg>
			{/key}
			<span class="title">{s.title}</span>
			<span class="text">{s.text}</span>
		</button>
	{/each}
</div>

<style>
	.starts {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(15rem, 1fr));
		gap: 1rem;
	}
	button {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		min-height: 14rem;
		padding: 1.25rem;
		border: 0;
		border-radius: var(--hb-radius-lg);
		font-family: inherit;
		text-align: left;
		cursor: pointer;
		transition: opacity 160ms;
	}
	button:hover {
		opacity: 0.9;
	}
	svg {
		width: 6.5rem;
		height: 6.5rem;
		margin-bottom: auto;
	}
	.title {
		margin-top: 1rem;
		font-size: 1.25rem;
		font-weight: 650;
		letter-spacing: -0.02em;
	}
	.text {
		margin-top: 0.25rem;
		font-size: var(--hb-text-sm);
		color: var(--muted);
	}
</style>
