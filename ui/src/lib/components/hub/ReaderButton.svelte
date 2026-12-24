<script lang="ts">
	// Reading mode of a page of the Web: its article alone, or the page again.
	import { shell } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import { n } from '#lib/svg-number.js';
	import BookOpenTextIcon from '@lucide/svelte/icons/book-open-text';

	let { view, url }: { view: number; url: string } = $props();
	const on = $derived(windows.reading(view, url));
	const key = $derived(shortcutKey('reading_mode'));
	const number = n();
	const name = $derived(on ? 'Show the whole page' : 'Read in peace: the article alone');
</script>

<button class={[on && 'on']} title="{name}{key ? ` (${key})` : ''}" aria-label={name} aria-pressed={on} onclick={() => shell.reader(view).catch(() => {})}>
	<BookOpenTextIcon class="size-3.5" color={on ? ink.accent : ink.muted} data-n="reader-{number}" />
</button>

<style>
	button {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.625rem;
		height: 1.625rem;
		padding: 0;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		cursor: pointer;
	}
	button:hover {
		background: var(--hb-surface-hover);
	}
	button.on {
		background: var(--hb-accent-soft);
	}
</style>
