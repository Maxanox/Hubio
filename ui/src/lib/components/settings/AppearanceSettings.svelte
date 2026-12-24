<script lang="ts">
	// Settings › Appearance (docs/appearance.md): how Hubio looks, and the
	// user's own words about the mood they want. Each choice applies right
	// away, everywhere; the core checks and keeps it.
	import { ink } from '#lib/palette.svelte.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import {
		ACCENTS,
		DEFAULT_LOOK,
		GROUNDS,
		accentOn,
		fontFamily,
		fromHex,
		groundOf,
		hueColor,
		isHex,
		paint,
		pickOf,
		toHex,
		type Appearance,
		type Backdrop,
		type Rgb
	} from '#lib/look.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ColorStrip from './ColorStrip.svelte';

	type Choice = Omit<Appearance, 'notes'>;
	const look = $derived(appearance.now);
	const light = $derived(appearance.light);
	let error = $state('');

	async function set(change: Partial<Appearance>) {
		error = '';
		try {
			await appearance.change(change);
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	/** Whole looks to start from. */
	const READY: { name: string; look: Partial<Choice> }[] = [
		{ name: 'Hubio', look: {} },
		{ name: 'Daylight', look: { theme: 'light' } },
		{ name: 'Midnight', look: { ground: 'black', accent: 'sky', backdrop: 'plain' } },
		{ name: 'Cabin', look: { ground: 'cocoa', accent: 'coral', backdrop: 'dusk', font: 'serif' } },
		{ name: 'Fjord', look: { ground: 'ocean', accent: 'teal', backdrop: 'aurora' } },
		{ name: 'Moss', look: { ground: 'forest', accent: 'green', backdrop: 'meadow', font: 'rounded', corners: 'round' } },
		{ name: 'Sorbet', look: { theme: 'light', ground: 'plum', accent: 'rose', backdrop: 'aurora', font: 'rounded', corners: 'round' } },
		{ name: 'Notebook', look: { theme: 'light', ground: 'stone', accent: 'coral', backdrop: 'paper', font: 'serif' } },
		{ name: 'Terminal', look: { ground: 'black', accent: 'green', backdrop: 'plain', font: 'mono', corners: 'square', blocks: 'quiet' } }
	];
	const whole = (part: Partial<Choice>): Choice => ({ ...DEFAULT_LOOK, ...part });
	const same = (a: Choice, b: Choice) => (Object.keys(DEFAULT_LOOK) as (keyof Choice)[]).every((k) => a[k] === b[k]);
	/** The tokens of a look, for its small picture. */
	const vars = (l: Choice) =>
		Object.entries(paint(l, l.theme === 'light').tokens)
			.map(([k, v]) => `${k}: ${v}`)
			.join('; ');

	const THEMES = [
		['dark', 'Dark'],
		['light', 'Light'],
		['auto', 'Automatic']
	] as const;
	const BACKDROPS: [Backdrop, string][] = [
		['glow', 'Glow'],
		['plain', 'Plain'],
		['aurora', 'Aurora'],
		['dusk', 'Dusk'],
		['meadow', 'Meadow'],
		['paper', 'Paper']
	];
	const FONTS = [
		['clean', 'Clean'],
		['rounded', 'Rounded'],
		['serif', 'Serif'],
		['mono', 'Mono']
	] as const;
	const CORNERS = [
		['square', 'Square', '0.125rem'],
		['soft', 'Soft', '0.5rem'],
		['round', 'Round', '1rem']
	] as const;

	const rgb = (c: Rgb) => `rgb(${c.join(', ')})`;

	// ---- A colour of one's own ----
	type Target = 'accent' | 'ground';
	let open = $state<Target | null>(null);
	let hue = $state(0);
	let strength = $state(0);
	let typed = $state('');
	/** The strongest colour of a strip. */
	const FULL = 0.2;
	const HUES = Array.from({ length: 13 }, (_, i) => rgb(hueColor(i * 30, FULL)));

	function start(target: Target) {
		appearance.stopTrying();
		if (open === target) {
			open = null;
			return;
		}
		open = target;
		const now = look[target];
		const from = isHex(now) ? fromHex(now) : target === 'accent' ? accentOn(now, light) : null;
		[hue, strength] = from ? pickOf(from, FULL) : [GROUNDS[now]?.hue ?? 0, 0.1];
		typed = isHex(now) ? now : toHex(from ?? hueColor(hue, strength));
	}
	function pick(target: Target, h: number, s: number, done: boolean) {
		[hue, strength] = [h, s];
		typed = toHex(hueColor(h, s));
		if (done) set({ [target]: typed });
		else appearance.try({ ...look, [target]: typed });
	}
	function type(target: Target) {
		const c = '#' + typed.trim().replace(/^#/, '').toLowerCase();
		if (!isHex(c) || c === look[target]) return;
		[hue, strength] = pickOf(fromHex(c), FULL);
		set({ [target]: c });
	}

	// ---- The notes ----
	const MAX = 2000;
	let draft = $state<string | null>(null);
	const notes = $derived(draft ?? look.notes);
	let later: ReturnType<typeof setTimeout> | undefined;
	let kept = $state(false);
	async function keep() {
		clearTimeout(later);
		const text = draft;
		if (text === null || text.trim() === look.notes) return;
		await set({ notes: text });
		if (error) return;
		// Not over what was typed since, nor over a space or a new line that
		// the core left out.
		if (draft === appearance.now.notes) draft = null;
		kept = true;
	}
	function write(e: Event) {
		draft = (e.target as HTMLTextAreaElement).value;
		kept = false;
		clearTimeout(later);
		later = setTimeout(keep, 1200);
	}
	// Leaving the page keeps what was typed.
	$effect(() => () => {
		void keep();
		appearance.stopTrying();
	});
</script>

{#snippet own(target: Target)}
	<div class="own">
		<ColorStrip
			label="Hue"
			text="{Math.round(hue)} degrees, {typed}"
			value={hue}
			max={360}
			step={5}
			colors={HUES}
			onpick={(v) => pick(target, v, strength, false)}
			ondone={(v) => pick(target, v, strength, true)}
			oncancel={() => appearance.stopTrying()}
		/>
		<ColorStrip
			label="Strength"
			text="{Math.round((strength / FULL) * 100)}%, {typed}"
			value={strength}
			max={FULL}
			step={0.01}
			colors={[rgb(hueColor(hue, 0)), rgb(hueColor(hue, FULL))]}
			onpick={(v) => pick(target, hue, v, false)}
			ondone={(v) => pick(target, hue, v, true)}
			oncancel={() => appearance.stopTrying()}
		/>
		<div class="flex items-center gap-3">
			<input
				class="hb-input hex"
				aria-label="Colour code"
				maxlength={7}
				spellcheck="false"
				bind:value={typed}
				onchange={() => type(target)}
				onkeydown={(e) => e.key === 'Enter' && type(target)}
			/>
			<p class="hb-hint">
				{target === 'accent'
					? 'Made lighter or darker when a text would be hard to read.'
					: 'Only its tint is used, so texts stay easy to read.'}
			</p>
		</div>
	</div>
{/snippet}

{#if appearance.view.by_hubio}
	<div class="hubio">
		<p class="min-w-0 flex-1 hb-text">{appearance.view.by_agent ?? 'Hubio'} changed the look: {appearance.view.by_hubio}</p>
		<button type="button" class="hb-btn quiet" onclick={() => appearance.undoHubio().catch((e) => (error = String(e).replace(/^Error: /, '')))}>
			Undo
		</button>
	</div>
{/if}
{#if error}<p class="hb-text error" role="alert">{error}</p>{/if}

<section>
	<h2 class="hb-label">Ready-made looks</h2>
	<div class="looks">
		{#each READY as r (r.name)}
			{@const l = whole(r.look)}
			<button type="button" class={['look', same(l, look) && 'checked']} aria-pressed={same(l, look)} onclick={() => ((open = null), set(l))}>
				<span class="picture" style={vars(l)}>
					<i class="page"></i>
					<span class="word">Aa</span>
					<span class="lines"><i></i><i></i></span>
					<span class="pill"></span>
				</span>
				<span class="caption">{r.name}</span>
			</button>
		{/each}
	</div>
</section>

<section>
	<h2 class="hb-label">Theme</h2>
	<div class="row" role="group" aria-label="Theme">
		{#each THEMES as [id, name] (id)}
			<button type="button" class={['choice', look.theme === id && 'checked']} aria-pressed={look.theme === id} onclick={() => set({ theme: id })}>
				{name}
			</button>
		{/each}
	</div>
	{#if look.theme === 'auto'}<p class="hb-hint">Light from 7:00 to 19:00, dark the rest of the time.</p>{/if}
</section>

<section>
	<h2 class="hb-label">Accent</h2>
	<div class="row" role="group" aria-label="Accent">
		{#each Object.entries(ACCENTS) as [id, a] (id)}
			<button
				type="button"
				class={['dot', look.accent === id && 'checked']}
				title={a.name}
				aria-label={a.name}
				aria-pressed={look.accent === id}
				style:--c={rgb(accentOn(id, light, look.ground))}
				onclick={() => {
					open = null;
					set({ accent: id });
				}}
			>
				<i></i>
			</button>
		{/each}
		<button type="button" class={['choice', isHex(look.accent) && 'checked']} aria-expanded={open === 'accent'} onclick={() => start('accent')}>
			Your colour
		</button>
	</div>
	{#if open === 'accent'}{@render own('accent')}{/if}
</section>

<section>
	<h2 class="hb-label">Background</h2>
	<div class="row" role="group" aria-label="Background">
		{#each Object.entries(GROUNDS) as [id, g] (id)}
			<button
				type="button"
				class={['dot', look.ground === id && 'checked']}
				title={g.name}
				aria-label={g.name}
				aria-pressed={look.ground === id}
				style:--c={rgb(groundOf(id, light)[light ? 0 : 2])}
				onclick={() => {
					open = null;
					set({ ground: id });
				}}
			>
				<i></i>
			</button>
		{/each}
		<button type="button" class={['choice', isHex(look.ground) && 'checked']} aria-expanded={open === 'ground'} onclick={() => start('ground')}>
			Your colour
		</button>
	</div>
	{#if open === 'ground'}{@render own('ground')}{/if}
	<div class="looks small" role="group" aria-label="Behind the pages">
		{#each BACKDROPS as [id, name] (id)}
			<button type="button" class={['look', look.backdrop === id && 'checked']} aria-pressed={look.backdrop === id} onclick={() => set({ backdrop: id })}>
				<span class="picture back"><i class="page" style={vars({ ...look, theme: light ? 'light' : 'dark', backdrop: id })}></i></span>
				<span class="caption">{name}</span>
			</button>
		{/each}
	</div>
</section>

<section>
	<h2 class="hb-label">Font</h2>
	<div class="row" role="group" aria-label="Font">
		{#each FONTS as [id, name] (id)}
			<button
				type="button"
				class={['choice', look.font === id && 'checked']}
				aria-pressed={look.font === id}
				style:font-family={fontFamily(id)}
				onclick={() => set({ font: id })}
			>
				{name}
			</button>
		{/each}
	</div>
</section>

<section>
	<h2 class="hb-label">Corners</h2>
	<div class="row" role="group" aria-label="Corners">
		{#each CORNERS as [id, name, radius] (id)}
			<button
				type="button"
				class={['choice', look.corners === id && 'checked']}
				aria-pressed={look.corners === id}
				style:border-radius={radius}
				onclick={() => set({ corners: id })}
			>
				{name}
			</button>
		{/each}
	</div>
</section>

<section>
	<h2 class="hb-label">Blocks on Home</h2>
	<button
		type="button"
		class={['tile', look.blocks === 'colourful' && 'checked']}
		aria-pressed={look.blocks === 'colourful'}
		onclick={() => set({ blocks: look.blocks === 'colourful' ? 'quiet' : 'colourful' })}
	>
		<span class="min-w-0 flex-1">
			<span class="tile-title">Colourful blocks</span>
			<span class="hb-hint block">Off: Hubio's own blocks take the colours of the page. A widget with its own theme keeps it.</span>
		</span>
		<span class="case">
			{#if look.blocks === 'colourful'}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="blocks" />{/if}
		</span>
	</button>
</section>

<section>
	<h2 class="hb-label"><label for="style-notes">Your style, in your words</label></h2>
	<p class="hb-hint">
		The mood you want. Hubio and its agents read this before they change the look, make an app or a widget, or arrange
		your Home. It goes with their work to the model you chose in Settings › Models.
	</p>
	<textarea
		id="style-notes"
		class="hb-input notes"
		rows={5}
		maxlength={MAX}
		placeholder="Warm and calm, like a wooden cabin. Few colours at a time, big numbers, no neon. Widgets can be playful."
		value={notes}
		oninput={write}
		onblur={keep}
	></textarea>
	<p class="hb-hint" aria-live="polite">{kept ? 'Saved.' : `${notes.length} of ${MAX} characters`}</p>
</section>

{#if !same(DEFAULT_LOOK, look)}
	<div>
		<button type="button" class="hb-btn quiet" onclick={() => set({ ...DEFAULT_LOOK })}>Back to Hubio's own look</button>
	</div>
{/if}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	.error {
		color: var(--hb-danger);
	}
	.hubio {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.625rem 0.875rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-accent-soft);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
	}
	.choice {
		padding: 0.375rem 0.75rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		cursor: pointer;
	}
	.choice:hover {
		background: var(--hb-surface);
	}
	.choice.checked {
		background: var(--hb-text);
		border-color: var(--hb-text);
		color: var(--hb-on-light);
	}
	.dot {
		width: 2rem;
		height: 2rem;
		padding: 0.1875rem;
		border: 2px solid transparent;
		border-radius: 50%;
		cursor: pointer;
	}
	.dot i {
		display: block;
		width: 100%;
		height: 100%;
		border: 1px solid var(--hb-line-strong);
		border-radius: 50%;
		background: var(--c);
	}
	.dot.checked {
		border-color: var(--hb-text);
	}
	.dot:focus-visible,
	.look:focus-visible,
	.choice:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
	}
	.own {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 1rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
	}
	.hex {
		width: 7rem;
		flex: none;
		font-family: var(--hb-font-mono);
	}
	.looks {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(7rem, 1fr));
		gap: 0.75rem;
	}
	.looks.small {
		grid-template-columns: repeat(auto-fill, minmax(6rem, 1fr));
	}
	.look {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 0.25rem;
		border: 2px solid transparent;
		border-radius: 0.875rem;
		text-align: left;
		cursor: pointer;
	}
	.look:hover {
		background: var(--hb-surface);
	}
	.look.checked {
		border-color: var(--hb-accent);
	}
	.caption {
		padding: 0 0.25rem 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.look.checked .caption {
		color: var(--hb-text);
	}
	.picture {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 4rem;
		padding: 0 0.75rem;
		overflow: hidden;
		border: 1px solid var(--hb-line);
		border-radius: 0.625rem;
		position: relative;
		font-family: var(--hb-font);
		color: var(--hb-text);
	}
	.picture.back {
		height: 3rem;
		padding: 0;
	}
	/* The gradients are as wide as a page: a page, seen from afar. */
	.page {
		position: absolute;
		top: 0;
		left: 0;
		width: 60rem;
		height: 27rem;
		transform: scale(0.16);
		transform-origin: 0 0;
		background-color: var(--hb-bg);
		background-image: var(--hb-backdrop);
	}
	.word,
	.lines,
	.pill {
		position: relative;
	}
	.word {
		font-size: 1.25rem;
		font-weight: 600;
	}
	.lines {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 0.3125rem;
	}
	.lines i {
		height: 0.3125rem;
		border-radius: 0.15625rem;
		background: var(--hb-text-3);
	}
	.lines i:last-child {
		width: 60%;
	}
	.pill {
		width: 1.25rem;
		height: 1.25rem;
		border-radius: var(--hb-radius-sm);
		background: rgb(var(--hb-accent-c));
	}
	.notes {
		min-height: 7rem;
		resize: vertical;
		line-height: 1.5;
	}
	.tile {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		padding: 0.75rem 0.875rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		text-align: left;
		cursor: pointer;
	}
	.tile:hover {
		background: var(--hb-surface);
	}
	.tile.checked {
		border-color: var(--hb-line-strong);
		background: var(--hb-surface);
	}
	.tile-title {
		display: block;
		font-size: var(--hb-text-md);
		font-weight: 500;
		color: var(--hb-text);
	}
	.case {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		margin-top: 0.125rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.3125rem;
	}
	.tile.checked .case {
		background: var(--hb-text);
		border-color: var(--hb-text);
	}
</style>
