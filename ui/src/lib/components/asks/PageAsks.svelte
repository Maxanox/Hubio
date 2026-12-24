<script lang="ts">
	// What a page asks the person: a list to choose from, the menu of the
	// right button, a message, a file, a colour, a sign-in. Servo leaves all
	// of it to its embedder. Hubio draws it here, never the page, and says
	// who asks (`from`, given by the shell). The shell shows this part of the
	// home page over everything, and gives it every click and key until it
	// closes: see `shell.popup`.
	import { onMount, tick } from 'svelte';
	import { shell, type PageAsk, type PageMenuItem, type PageOption } from '#lib';
	import { OverApp } from '#lib/over-app.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import FileMenu, { type MenuEntry } from '#lib/components/files/FileMenu.svelte';
	import FileChooser from './FileChooser.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import LinkIcon from '@lucide/svelte/icons/link';
	import ExternalLinkIcon from '@lucide/svelte/icons/square-arrow-out-up-right';
	import ImageIcon from '@lucide/svelte/icons/image';
	import ScissorsIcon from '@lucide/svelte/icons/scissors';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import ClipboardPasteIcon from '@lucide/svelte/icons/clipboard-paste';
	import TextSelectIcon from '@lucide/svelte/icons/text-select';

	let asks: PageAsk[] = $state([]);
	const ask = $derived(asks[0]);
	const anchored = $derived(ask?.kind === 'select' || ask?.kind === 'menu' || ask?.kind === 'color');

	let box: HTMLElement | undefined = $state();
	/** Pages that may not show messages any more (from the second one on). */
	const quiet = new Set<string>();
	const messages = new Map<string, number>();
	let again = $state(false);
	let silence = $state(false);

	const who = (a: PageAsk) => a.view + ' ' + a.from;

	function receive(a: PageAsk | { gone: number }) {
		if ('gone' in a) {
			asks = asks.filter((x) => x.ask !== a.gone);
			return;
		}
		if (a.kind === 'dialog') {
			if (quiet.has(who(a))) {
				shell.pageAnswer(a.ask).catch(() => {});
				return;
			}
			messages.set(who(a), (messages.get(who(a)) ?? 0) + 1);
		}
		// A menu or a list replaces the one open; the rest waits its turn.
		const passing: PageAsk[] = asks.filter((x) => x.kind === 'menu' || x.kind === 'select' || x.kind === 'color');
		for (const p of passing) shell.pageAnswer(p.ask).catch(() => {});
		asks = [...asks.filter((x) => !passing.includes(x)), a];
	}

	function answer(a: PageAsk, value?: unknown) {
		if (!asks.some((x) => x.ask === a.ask)) return;
		if (a.kind === 'dialog' && silence) quiet.add(who(a));
		asks = asks.filter((x) => x.ask !== a.ask);
		shell.pageAnswer(a.ask, value).catch(() => {});
	}

	onMount(() => {
		const w = window as unknown as { __hubioPageAsk?: typeof receive };
		w.__hubioPageAsk = receive;
		// Hubio, Settings or a menu opens over everything: what was asked closes.
		OverApp.closeAsks = () => {
			for (const a of [...asks]) answer(a);
		};
		return () => {
			delete w.__hubioPageAsk;
			OverApp.closeAsks = null;
			OverApp.ask(null);
		};
	});

	// ---- Each question starts afresh -------------------------------------

	let at = $state(-1);
	let chosen: number[] = $state([]);
	let text = $state('');
	let name = $state('');
	let password = $state('');
	$effect(() => {
		const a = ask;
		if (!a) return;
		silence = false;
		again = a.kind === 'dialog' && (messages.get(who(a)) ?? 0) > 1;
		text = a.kind === 'dialog' ? (a.value ?? '') : a.kind === 'color' ? a.value : '';
		name = password = '';
		chosen = a.kind === 'select' ? [...a.selected] : [];
		at = a.kind === 'select' ? flat(a.options).findIndex((o) => a.selected.includes(o.id)) : -1;
	});

	// ---- Where -------------------------------------------------------------

	let place = $state({ x: 0, y: 0 });
	/** The size of the box, and the shell told of it. */
	function follow(el: HTMLElement) {
		let last = '';
		const measure = () => {
			const a = ask;
			if (!a) return;
			const w = el.offsetWidth;
			const h = el.offsetHeight;
			if (a.kind === 'select' || a.kind === 'color') {
				const r = a.at ?? { x: 0, y: 0, width: 0, height: 0 };
				const below = r.y + r.height + 4;
				const y = below + h + 8 <= window.innerHeight ? below : r.y - h - 4;
				place = {
					x: Math.max(8, Math.min(r.x, window.innerWidth - w - 8)),
					y: Math.max(8, Math.min(y, window.innerHeight - h - 8))
				};
			}
			requestAnimationFrame(() => {
				const b = (el.matches('.around') ? (el.firstElementChild as HTMLElement | null) : el)?.getBoundingClientRect();
				if (!b?.width || ask !== a) return;
				const r = { x: b.left, y: b.top, width: b.width, height: b.height };
				if (JSON.stringify(r) === last) return;
				last = JSON.stringify(r);
				OverApp.ask(r, anchored ? 0 : 0.35);
			});
		};
		const sizes = new ResizeObserver(measure);
		sizes.observe(el);
		if (el.firstElementChild) sizes.observe(el.firstElementChild);
		window.addEventListener('resize', measure);
		tick().then(measure);
		return () => {
			sizes.disconnect();
			window.removeEventListener('resize', measure);
		};
	}
	$effect(() => {
		if (!ask) OverApp.ask(null);
	});

	// ---- A list ------------------------------------------------------------

	const flat = (options: (PageOption | { group: string; options: PageOption[] })[]) =>
		options.flatMap((o) => ('group' in o ? o.options : [o]));
	/** What is drawn: titles of groups and options, each with its rank. */
	const lines = $derived.by(() => {
		if (ask?.kind !== 'select') return [];
		let n = 0;
		return ask.options.flatMap((o): ({ title: string } | { option: PageOption; n: number; inside: boolean })[] =>
			'group' in o
				? [{ title: o.group }, ...o.options.map((option) => ({ option, n: n++, inside: true }))]
				: [{ option: o, n: n++, inside: false }]
		);
	});

	function pick(o: PageOption) {
		if (ask?.kind !== 'select' || o.disabled) return;
		if (!ask.multiple) return answer(ask, [o.id]);
		chosen = chosen.includes(o.id) ? chosen.filter((c) => c !== o.id) : [...chosen, o.id];
	}
	function step(by: number) {
		if (ask?.kind !== 'select') return;
		const all = flat(ask.options);
		for (let i = 1, n = at; i <= all.length; i++) {
			n = (n + by + all.length) % all.length;
			if (!all[n].disabled) {
				at = n;
				return;
			}
		}
	}
	/** Letters typed go to the option that starts with them. */
	let typed = '';
	let typedAt = 0;
	function find(letter: string) {
		if (ask?.kind !== 'select') return;
		const now = Date.now();
		typed = now - typedAt > 800 ? letter : typed + letter;
		typedAt = now;
		const all = flat(ask.options);
		const from = typed.length === 1 ? at + 1 : Math.max(at, 0);
		for (let i = 0; i < all.length; i++) {
			const n = (from + i) % all.length;
			if (!all[n].disabled && all[n].label.toLowerCase().startsWith(typed.toLowerCase())) {
				at = n;
				return;
			}
		}
	}
	// The option in question stays on screen.
	$effect(() => {
		void at;
		if (ask?.kind !== 'select' || !box) return;
		const line = box.querySelector<HTMLElement>('.at');
		const list = box.querySelector<HTMLElement>('.options');
		if (!line || !list) return;
		if (line.offsetTop < list.scrollTop) list.scrollTop = line.offsetTop - 6;
		else if (line.offsetTop + line.offsetHeight > list.scrollTop + list.clientHeight)
			list.scrollTop = line.offsetTop + line.offsetHeight - list.clientHeight + 6;
	});

	function key(e: KeyboardEvent) {
		if (!ask || ask.kind === 'menu') return;
		const select = ask.kind === 'select';
		if (e.key === 'Escape') answer(ask);
		else if (select && e.key === 'ArrowDown') step(1);
		else if (select && e.key === 'ArrowUp') step(-1);
		else if (select && (e.key === 'Enter' || e.key === 'Tab')) {
			if (ask.kind === 'select' && ask.multiple) answer(ask, chosen);
			else if (ask.kind === 'select' && at >= 0) pick(flat(ask.options)[at]);
			else answer(ask);
		} else if (select && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) find(e.key);
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
	$effect(() => {
		window.addEventListener('keydown', key, true);
		return () => window.removeEventListener('keydown', key, true);
	});

	// ---- The menu of the right button --------------------------------------

	const MENU: Record<PageMenuItem, Omit<MenuEntry, 'run'>> = {
		open_link: { label: 'Open in a new page', icon: ExternalLinkIcon },
		copy_link: { label: 'Copy the link', icon: LinkIcon },
		open_image: { label: 'Open the picture', icon: ImageIcon },
		copy_image_link: { label: 'Copy the link of the picture', icon: LinkIcon },
		cut: { label: 'Cut', icon: ScissorsIcon, key: 'Ctrl+X' },
		copy: { label: 'Copy', icon: CopyIcon, key: 'Ctrl+C' },
		paste: { label: 'Paste', icon: ClipboardPasteIcon, key: 'Ctrl+V' },
		select_all: { label: 'Select all', icon: TextSelectIcon, key: 'Ctrl+A' },
		back: { label: 'Back', icon: ArrowLeftIcon },
		forward: { label: 'Forward', icon: ArrowRightIcon },
		reload: { label: 'Reload', icon: RotateCwIcon }
	};
	const PARTS: PageMenuItem[][] = [
		['open_link', 'copy_link'],
		['open_image', 'copy_image_link'],
		['cut', 'copy', 'paste', 'select_all'],
		['back', 'forward', 'reload']
	];
	const entries = $derived.by((): MenuEntry[] => {
		if (ask?.kind !== 'menu') return [];
		const a = ask;
		let some = false;
		return PARTS.flatMap((part) => {
			const here = part.filter((i) => a.items.includes(i));
			const list = here.map((i, n) => ({ ...MENU[i], apart: n === 0 && some, run: () => answer(a, i) }));
			some ||= here.length > 0;
			return list;
		});
	});

	// ---- Messages, colours, sign-ins ---------------------------------------

	const COLOURS = [
		'#000000', '#434343', '#666666', '#999999', '#cccccc', '#efefef', '#ffffff', '#7a4b2a',
		'#980000', '#e03131', '#f08c00', '#ffd43b', '#2f9e44', '#1098ad', '#1c7ed6', '#7048e8',
		'#ffa8a8', '#ffd8a8', '#fff3bf', '#b2f2bb', '#99e9f2', '#a5d8ff', '#d0bfff', '#fcc2d7'
	]; // colours to choose from, not of the interface
	const colour = $derived(/^#?([0-9a-f]{6})$/i.exec(text.trim())?.[1]?.toLowerCase());

	const focus = (el: HTMLElement) => {
		el.focus({ preventScroll: true });
		if (el instanceof HTMLInputElement) el.select();
	};
	const says = $derived(ask?.from ?? 'This page');
</script>

{#if ask}
	<!-- Everything else is behind: a click there closes a list or a menu, and
	     does nothing to a question. -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class="behind"
		onmousedown={(e) => {
			if (e.target !== e.currentTarget) return;
			e.preventDefault();
			if (anchored && ask.kind !== 'menu') answer(ask);
		}}
		oncontextmenu={(e) => e.preventDefault()}
	></div>
	{#key ask.ask}
		{#if ask.kind === 'menu'}
			{@const a = ask}
			<div class="around" {@attach follow}>
				<FileMenu
					x={(a.at?.x ?? 0) + (a.at?.width ?? 0)}
					y={(a.at?.y ?? 0) + (a.at?.height ?? 0)}
					items={entries}
					onclose={() => queueMicrotask(() => answer(a))}
				/>
			</div>
		{:else if ask.kind === 'select'}
			{@const a = ask}
			<div
				class="box list"
				bind:this={box}
				style:left="{place.x}px"
				style:top="{place.y}px"
				style:min-width="{Math.max(a.at?.width ?? 0, 160)}px"
				{@attach follow}
			>
				<div class="options" role="listbox" aria-multiselectable={a.multiple}>
					{#each lines as l, i (i)}
						{#if 'title' in l}
							<div class="group">{l.title}</div>
						{:else}
							{@const on = a.multiple ? chosen.includes(l.option.id) : a.selected.includes(l.option.id)}
							<button
								role="option"
								aria-selected={on}
								class={['option', at === l.n && 'at', l.inside && 'inside', l.option.disabled && 'off']}
								onmouseenter={() => (at = l.n)}
								onclick={() => pick(l.option)}
							>
								<span class="check">
									{#if on}<CheckIcon class="size-4" color={ink.accent} data-n="ask-option-{l.n}" />{/if}
								</span>
								<span class="label">{l.option.label || ' '}</span>
							</button>
						{/if}
					{/each}
				</div>
				{#if a.multiple}
					<div class="end"><button class="hb-btn primary" onclick={() => answer(a, chosen)}>Done</button></div>
				{/if}
			</div>
		{:else if ask.kind === 'color'}
			{@const a = ask}
			<form
				class="box color"
				bind:this={box}
				style:left="{place.x}px"
				style:top="{place.y}px"
				{@attach follow}
				onsubmit={(e) => {
					e.preventDefault();
					if (colour) answer(a, '#' + colour);
				}}
			>
				<div class="swatches">
					{#each COLOURS as c (c)}
						<button
							type="button"
							class={['swatch', c === '#' + colour && 'on']}
							style:background={c}
							aria-label={c}
							onclick={() => answer(a, c)}
						></button>
					{/each}
				</div>
				<div class="hex">
					<span class="swatch now" style:background={colour ? '#' + colour : 'transparent'}></span>
					<input class="hb-input hb-mono" bind:value={text} aria-label="Colour" maxlength="7" {@attach focus} />
					<button class="hb-btn primary" disabled={!colour}>Choose</button>
				</div>
			</form>
		{:else if ask.kind === 'files'}
			{@const a = ask}
			<div class="box question wide" bind:this={box} {@attach follow}>
				<FileChooser
					from={says}
					multiple={a.multiple}
					endings={a.endings}
					choose={async (paths) => {
						await shell.pageFiles(a.ask, paths);
						asks = asks.filter((x) => x.ask !== a.ask);
					}}
					cancel={() => answer(a)}
				/>
			</div>
		{:else if ask.kind === 'sign_in'}
			{@const a = ask}
			<form
				class="box question"
				bind:this={box}
				{@attach follow}
				onsubmit={(e) => {
					e.preventDefault();
					answer(a, { name, password });
				}}
			>
				<p class="from">Sign in to {a.host}</p>
				<p class="message">
					{a.wrong ? 'The site didn’t accept that name and password. Try again.' : `This site asks for a name and a password. They go to ${a.host} only.`}
				</p>
				<input class="hb-input" bind:value={name} placeholder="Name" aria-label="Name" autocomplete="off" {@attach focus} />
				<input class="hb-input" type="password" bind:value={password} placeholder="Password" aria-label="Password" />
				<div class="end">
					<button type="button" class="hb-btn quiet" onclick={() => answer(a)}>Cancel</button>
					<button class="hb-btn primary" disabled={!name}>Sign in</button>
				</div>
			</form>
		{:else}
			{@const a = ask}
			<form
				class="box question"
				bind:this={box}
				{@attach follow}
				onsubmit={(e) => {
					e.preventDefault();
					answer(a, a.what === 'prompt' ? text : true);
				}}
			>
				<p class="from">{says} says</p>
				<p class="message">{a.message}</p>
				{#if a.what === 'prompt'}
					<input class="hb-input" bind:value={text} aria-label={a.message} {@attach focus} />
				{/if}
				{#if again}
					<button type="button" class="silence" role="checkbox" aria-checked={silence} onclick={() => (silence = !silence)}>
						<span class={['tick', silence && 'on']}>
							{#if silence}<CheckIcon class="size-3" color={ink.onLight} data-n="ask-silence" />{/if}
						</span>
						No more messages from this page
					</button>
				{/if}
				<div class="end">
					{#if a.what !== 'alert'}
						<button type="button" class="hb-btn quiet" onclick={() => answer(a)}>Cancel</button>
					{/if}
					{#if a.what === 'prompt'}
						<button class="hb-btn primary">OK</button>
					{:else}
						<button class="hb-btn primary" {@attach focus}>OK</button>
					{/if}
				</div>
			</form>
		{/if}
	{/key}
{/if}

<style>
	.behind {
		position: fixed;
		inset: 0;
		z-index: 90;
	}
	/* The menu places itself; this only lends it its layer. */
	.around {
		position: relative;
		z-index: 95;
	}
	/* The shell cuts the corners at this radius (POPUP_RADIUS, engine/servo.rs). */
	.box {
		position: fixed;
		z-index: 95;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-menu);
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
	}
	.question {
		left: 50%;
		top: 22vh;
		width: 26rem;
		max-width: calc(100vw - 2rem);
		transform: translateX(-50%);
		padding: 1.125rem 1.25rem 1rem;
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	.question.wide {
		top: 12vh;
		width: 42rem;
		padding: 0;
	}
	.from {
		margin: 0;
		font-weight: 600;
		font-size: var(--hb-text-md, 0.9375rem);
	}
	.message {
		margin: 0;
		max-height: 40vh;
		overflow-y: auto;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: 0.5rem;
		margin-top: 0.25rem;
	}
	.list {
		max-width: 28rem;
	}
	.options {
		position: relative;
		max-height: 20rem;
		overflow-y: auto;
		padding: 0.3125rem;
	}
	.list .end {
		margin: 0;
		padding: 0.5rem;
		border-top: 1px solid var(--hb-line);
	}
	.group {
		padding: 0.5rem 0.625rem 0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.option {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		width: 100%;
		min-height: 1.875rem;
		padding: 0.25rem 0.75rem 0.25rem 0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
	}
	.option.inside {
		padding-left: 0.875rem;
	}
	.option.at {
		background: var(--hb-surface-hover);
	}
	.option.off {
		color: var(--hb-text-3);
		background: none;
	}
	.check {
		flex: none;
		width: 1rem;
		height: 1rem;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.color {
		padding: 0.75rem;
	}
	.swatches {
		display: grid;
		grid-template-columns: repeat(8, 1.625rem);
		gap: 0.375rem;
	}
	.swatch {
		display: block;
		width: 1.625rem;
		height: 1.625rem;
		padding: 0;
		border: 1px solid var(--hb-line);
		border-radius: 0.375rem;
	}
	.swatch.on {
		outline: 2px solid var(--hb-accent);
		outline-offset: 1px;
	}
	.hex {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-top: 0.75rem;
	}
	.hex .hb-input {
		width: 6.5rem;
	}
	.hex .hb-btn {
		margin-left: auto;
	}
	.silence {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0;
		border: 0;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
	}
	.tick {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 1rem;
		height: 1rem;
		border: 1px solid var(--hb-line-strong, var(--hb-line));
		border-radius: 0.25rem;
	}
	.tick.on {
		border-color: var(--hb-accent);
		background: var(--hb-accent);
	}
</style>
