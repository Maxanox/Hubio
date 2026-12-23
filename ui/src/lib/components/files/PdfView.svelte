<script lang="ts">
	// A PDF. The shell draws its pages (crates/hubio-documents, safe Rust):
	// nothing of the file reaches this page but pictures. Small: the first
	// page. Whole: all of them, each drawn when it comes near the screen.
	import type { FileEntry } from '#lib';
	import { fileUrl } from '#lib/files.js';
	import FileIcon from './FileIcon.svelte';

	let { entry, whole = false }: { entry: FileEntry; whole?: boolean } = $props();

	const url = $derived(fileUrl(entry));
	/** The width and height of each page, in points. */
	let pages = $state.raw<[number, number][] | null>(null);
	let error = $state('');
	let broken = $state('');
	let column: HTMLElement | undefined = $state();
	let width = $state(0);
	/** The pages drawn: those on screen, and one more on each side. */
	let from = $state(0);
	let to = $state(1);

	$effect(() => {
		if (!whole) return;
		const asked = url;
		pages = null;
		error = '';
		from = 0;
		to = 1;
		fetch(asked + '&pages=1')
			.then(async (r) => {
				const v = await r.json();
				if (asked !== url) return;
				if (r.ok) pages = v.pages;
				else error = v.error ?? 'this PDF can\'t be read';
			})
			.catch(() => asked === url && (error = 'this PDF can\'t be read'));
	});

	const GAP = 16;
	const heights = $derived((pages ?? []).map(([w, h]) => (w > 0 ? (h / w) * width : 0)));
	/** Sharp on this screen, in steps: a resize doesn't draw everything again. */
	const pixels = $derived(Math.min(2400, Math.ceil((width * (globalThis.devicePixelRatio || 1)) / 200) * 200));

	function look() {
		const frame = column?.parentElement?.closest<HTMLElement>('[data-scrolls]');
		if (!column || !frame || !heights.length) return;
		const top = frame.getBoundingClientRect().top - column.getBoundingClientRect().top;
		const bottom = top + frame.clientHeight;
		let y = 0;
		let first = heights.length;
		let last = 0;
		heights.forEach((h, i) => {
			if (y + h >= top && y <= bottom) {
				first = Math.min(first, i);
				last = Math.max(last, i);
			}
			y += h + GAP;
		});
		if (first > last) return;
		from = Math.max(0, first - 1);
		to = Math.min(heights.length - 1, last + 1);
	}
	$effect(() => {
		void heights;
		const frame = column?.parentElement?.closest<HTMLElement>('[data-scrolls]');
		if (!frame) return;
		look();
		frame.addEventListener('scroll', look, { passive: true });
		return () => frame.removeEventListener('scroll', look);
	});
</script>

{#if !whole}
	{#if broken !== url}
		<img class="first" src={fileUrl(entry, 560)} alt="First page of {entry.name}" onerror={() => (broken = url)} />
	{:else}
		<div class="big"><FileIcon {entry} size="lg" /></div>
	{/if}
{:else if error}
	<div class="big"><FileIcon {entry} size="lg" /></div>
	<p class="hb-hint">{error[0].toUpperCase() + error.slice(1)}.</p>
{:else}
	<div class="column" bind:this={column} bind:clientWidth={width}>
		{#each heights as height, i (i)}
			<div class="page" style:height="{height}px">
				{#if i >= from && i <= to}<img src="{url}&page={i}&width={pixels}" alt="Page {i + 1}" />{/if}
			</div>
		{/each}
	</div>
	{#if pages && pages.length > 1}<p class="hb-hint count">{pages.length} pages</p>{/if}
{/if}

<style>
	.first {
		display: block;
		max-width: 100%;
		max-height: 18rem;
		margin: 0 auto;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
	}
	.big {
		height: 7rem;
	}
	.hb-hint {
		text-align: center;
	}
	.column {
		width: 100%;
		max-width: 52rem;
		margin: 0 auto;
	}
	/* Paper is white in the dark too. */
	.page {
		margin-bottom: 16px;
		overflow: hidden;
		border-radius: 0.25rem;
		background: white;
		box-shadow: 0 1px 6px var(--hb-shadow);
	}
	.page img {
		display: block;
		width: 100%;
	}
</style>
