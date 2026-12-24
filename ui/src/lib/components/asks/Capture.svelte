<script lang="ts">
	// A picture of the screen (Print, or "Capture the screen" in Super+K). The
	// shell keeps the frame it just drew; it is shown here frozen, over
	// everything, and the user drags over the part they want: copied, or also
	// saved with their pictures. Nothing is kept of it otherwise.
	import { onMount, tick } from 'svelte';
	import { shell } from '#lib';
	import { files } from '#lib/files.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { OverApp } from '#lib/over-app.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { tag } from '#lib/objects.js';
	import { session } from '#lib/session.svelte.js';
	import { shotName, type Box, between } from '#lib/capture.js';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import XIcon from '@lucide/svelte/icons/x';

	let id: number | null = $state(null);
	/** The part chosen, in pixels of the page. */
	let part = $state<Box | null>(null);
	let from = $state<{ x: number; y: number } | null>(null);
	let busy = $state(false);
	let failure = $state('');
	let width = $state(0);
	let height = $state(0);
	let box: HTMLElement | undefined = $state();

	const scale = window.devicePixelRatio || 1;
	/** Too small: a click, not a choice. */
	const chosen = $derived(part && part.width >= 8 && part.height >= 8 ? part : null);
	/** The buttons, under the part, or in it where there is no room. */
	const tools = $derived.by(() => {
		if (!chosen) return null;
		const below = chosen.y + chosen.height + 10;
		return {
			right: Math.max(8, Math.min(width - chosen.x - chosen.width, width - 348)),
			y: below + 52 < height ? below : Math.max(8, chosen.y + chosen.height - 52)
		};
	});

	async function receive({ id: taken }: { id: number }) {
		// Asked twice: the shell says again which one it holds.
		if (id === taken) return;
		part = from = null;
		failure = '';
		busy = false;
		id = taken;
		await tick();
		OverApp.frozen(true);
		box?.focus();
	}

	function close() {
		if (id === null) return;
		shell.captureDrop(id).catch(() => {});
		id = null;
		OverApp.frozen(false);
	}

	async function keep(then: 'copy' | 'save' | 'ask') {
		if (id === null || busy) return;
		busy = true;
		const taken = id;
		const r = chosen ?? { x: 0, y: 0, width, height };
		try {
			const path = await shell.captureKeep(
				id,
				{ x: r.x / width, y: r.y / height, width: r.width / width, height: r.height / height },
				then === 'copy' ? undefined : shotName(new Date())
			);
			// Closed meanwhile: what was saved is still said.
			const still = id === taken;
			if (still) close();
			if (then === 'ask' && path && still) ask(path);
			else say(path);
		} catch (e) {
			if (id !== taken) return;
			failure = (e as Error).message;
			busy = false;
		}
	}

	/** Hubio opens, ready for the question: it looks at the picture itself. */
	function ask(path: string) {
		const shown = 'this part of my screen';
		session.draft = `About ${shown}: ${session.draft.replace(/^About this part of my screen: /, '')}`;
		session.pendingAskRef = { shown, ref: tag({ tag: 'File', id: path, label: path.slice(path.lastIndexOf('/') + 1).replace(/\.png$/, '') }) };
		session.openModal('chat');
	}

	function say(path: string | null) {
		pulse.arrive({
			key: 'capture',
			class: 'message',
			rank: pulse.rank('message'),
			takes_bar: true,
			kind: 'result',
			source: { kind: 'system', id: 'files' },
			icon: 'image',
			tone: 'accent',
			parts: [{ text: path ? 'Screenshot copied and saved' : 'Screenshot copied' }],
			actions: path ? [{ do: 'local', id: pulse.local(() => show(path)), label: 'Show' }] : [],
			duration_ms: path ? 7000 : 3500
		});
	}

	async function show(path: string) {
		if (session.modal) session.closeWithoutReturn();
		if (windows.visit) await windows.closeVisit();
		await files.show(path, true);
	}

	// ---- The mouse and the keys --------------------------------------------

	const onTools = (e: Event) => !!(e.target as Element).closest?.('.tools');
	function down(e: MouseEvent) {
		if (e.button !== 0 || onTools(e)) return;
		e.preventDefault();
		from = { x: e.clientX, y: e.clientY };
		part = null;
		failure = '';
	}
	function move(e: MouseEvent) {
		if (from) part = between(from, { x: e.clientX, y: e.clientY }, width, height);
	}
	function up(e: MouseEvent) {
		if (!from) return;
		move(e);
		from = null;
		if (!chosen) part = null;
	}
	function key(e: KeyboardEvent) {
		if (id === null) return;
		// Nothing under it hears the keys.
		e.stopPropagation();
		e.preventDefault();
		if (e.repeat) return;
		if (e.key === 'Escape') close();
		else if (e.key === 'Enter') void keep('save');
		else if (e.key.toLowerCase() === 'c' && (e.ctrlKey || e.metaKey)) void keep('copy');
		else if (e.key.toLowerCase() === 'a' && !e.ctrlKey && !e.metaKey) void keep('ask');
	}

	onMount(() => {
		const w = window as unknown as { __hubioCapture?: typeof receive };
		w.__hubioCapture = receive;
		OverApp.closeCapture = close;
		window.addEventListener('keydown', key, true);
		return () => {
			delete w.__hubioCapture;
			OverApp.closeCapture = null;
			window.removeEventListener('keydown', key, true);
			close();
		};
	});
</script>

<svelte:window bind:innerWidth={width} bind:innerHeight={height} />

{#if id !== null}
	<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
	<div
		class="capture"
		role="dialog"
		aria-label="Capture the screen"
		tabindex="-1"
		bind:this={box}
		onmousedown={down}
		onmousemove={move}
		onmouseup={up}
		oncontextmenu={(e) => (e.preventDefault(), close())}
	>
		<img src={shell.captureShown(id)} alt="" draggable="false" />
		{#if part}
			<div class="shade" style="left:0;top:0;width:100%;height:{part.y}px"></div>
			<div class="shade" style="left:0;top:{part.y}px;width:{part.x}px;height:{part.height}px"></div>
			<div class="shade" style="left:{part.x + part.width}px;top:{part.y}px;right:0;height:{part.height}px"></div>
			<div class="shade" style="left:0;top:{part.y + part.height}px;width:100%;bottom:0"></div>
			<div class="part" style="left:{part.x}px;top:{part.y}px;width:{part.width}px;height:{part.height}px"></div>
			<div class="size" style="left:{part.x}px;top:{part.y > 30 ? part.y - 26 : part.y + 6}px">
				{Math.round(part.width * scale)} × {Math.round(part.height * scale)}
			</div>
		{:else}
			<div class="shade all"></div>
			<div class="tools hint">
				<span>Drag over what you want</span>
				<button class="hb-btn" disabled={busy} onclick={() => keep('save')}>Whole screen <kbd class="hb-kbd">Enter</kbd></button>
				<button class="hb-btn quiet icon" aria-label="Close" title="Close (Esc)" onclick={close}><XIcon class="size-4" color={ink.muted} data-n="cap-x1" /></button>
			</div>
		{/if}
		{#if tools && !from}
			<div class="tools" style="right:{tools.right}px;top:{tools.y}px">
				<button class="hb-btn quiet" disabled={busy} title="Hubio looks at it (A)" onclick={() => keep('ask')}><SparklesIcon class="size-3.5" color={ink.accent} data-n="cap-a" /> Ask Hubio</button>
				<button class="hb-btn quiet" disabled={busy} title="Ctrl+C" onclick={() => keep('copy')}><CopyIcon class="size-3.5" color={ink.muted} data-n="cap-c" /> Copy</button>
				<button class="hb-btn primary" disabled={busy} title="Also copied (Enter)" onclick={() => keep('save')}><DownloadIcon class="size-3.5" color={ink.onLight} data-n="cap-s" /> Save</button>
				<button class="hb-btn quiet icon" aria-label="Close" title="Close (Esc)" onclick={close}><XIcon class="size-4" color={ink.muted} data-n="cap-x2" /></button>
			</div>
		{/if}
		{#if failure}<p class="tools failure">{failure}</p>{/if}
	</div>
{/if}

<style>
	.capture {
		position: fixed;
		inset: 0;
		z-index: 100;
		overflow: hidden;
		cursor: crosshair;
		background: var(--hb-bg);
		outline: none;
		-webkit-user-select: none;
		user-select: none;
	}
	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	.shade {
		position: absolute;
		background: rgb(6 7 10 / 0.5);
		pointer-events: none;
	}
	.shade.all {
		inset: 0;
		background: rgb(6 7 10 / 0.3);
	}
	.part {
		position: absolute;
		box-shadow: 0 0 0 1.5px var(--hb-accent);
		pointer-events: none;
	}
	.size {
		position: absolute;
		padding: 0.125rem 0.375rem;
		border-radius: 0.375rem;
		background: var(--hb-menu);
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		pointer-events: none;
	}
	.tools {
		position: absolute;
		display: flex;
		align-items: center;
		gap: 0.375rem;
		margin: 0;
		padding: 0.375rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		box-shadow: 0 10px 30px var(--hb-shadow);
		cursor: default;
	}
	.hint {
		left: 50%;
		bottom: 2.5rem;
		transform: translateX(-50%);
		padding-left: 0.875rem;
	}
	.hint span {
		margin-right: 0.5rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		white-space: nowrap;
	}
	.failure {
		left: 1rem;
		bottom: 1rem;
		padding: 0.5rem 0.75rem;
		color: var(--hb-danger);
	}
</style>
