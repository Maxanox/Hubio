<script lang="ts">
	// What the profile can fill in the form of a Web page: every value that
	// would go in the page, one click to write them, one to take them back.
	// Shown next to the page (hub/HubWeb), in a visit (home/VisitSheet) and
	// under a reply of Hubio (WebFormOffer).
	import { resolve } from '$app/paths';
	import type { WebFormMode } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import { MODES, count, type WebFormFiller } from '#lib/web-form.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import IdCardIcon from '@lucide/svelte/icons/id-card';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		form,
		onfilled,
		onclose
	}: {
		form: WebFormFiller;
		/** After Fill or Undo: the keyboard can go back to the page. */
		onfilled?: () => void;
		/** Absent: no close button. */
		onclose?: () => void;
	} = $props();

	const uid = $props.id();
	const m = $derived(form.match);
	const general = $derived(MODES.find(([id]) => id === m?.general)?.[1].toLowerCase() ?? '');

	async function fill() {
		await form.fill();
		onfilled?.();
	}
	async function undo() {
		await form.undo();
		onfilled?.();
	}
</script>

<section class="form" aria-label="Fill this form">
	<div class="head">
		<IdCardIcon class="size-3.5" color={ink.accent} data-n="wf-{uid}" />
		<span class="title">
			{#if form.done}
				Filled {form.done.count === form.done.of ? count(form.done.count, 'field') : `${form.done.count} of ${form.done.of} fields`}
			{:else}
				Fill this form
			{/if}
		</span>
		{#if onclose}
			<button class="x" title="Not now" aria-label="Close" onclick={onclose}>
				<XIcon class="size-3" color={ink.muted} data-n="wf-x-{uid}" />
			</button>
		{/if}
	</div>

	{#if form.done}
		<p class="hint">
			{#if form.done.count < form.done.of}The rest did not take: fill it by hand.{/if}
			Check it, then send it yourself.
		</p>
		{#if form.done.count}
			<button class="hb-btn quiet" disabled={form.busy} onclick={undo}>Undo</button>
		{/if}
	{:else if form.rows.length}
		<div class="rows">
			{#each form.rows as r (r.key)}
				{@const on = !form.off.includes(r.key)}
				<button class={['line', on && 'on']} role="checkbox" aria-checked={on} title={r.value} onclick={() => form.toggle(r.key)}>
					<span class="box">{#if on}<CheckIcon class="size-2.5" color={ink.onLight} strokeWidth={3} data-n="wf-c-{uid}-{r.key}" />{/if}</span>
					<span class="what"><span class="label">{r.label}</span><span class="val">{r.value}</span></span>
				</button>
			{/each}
		</div>
		<button class="hb-btn" disabled={form.busy || form.chosen.length === 0} onclick={fill}>
			{form.busy ? 'Filling…' : `Fill ${count(form.chosen.length, 'field')}`}
		</button>
	{:else if m?.mode === 'never'}
		<p class="hint">You turned this off for {m.site}.</p>
	{:else if m}
		<p class="hint">
			{m.missing.length ? 'Your profile has nothing yet for this form.' : 'No empty field here that your profile can fill.'}
		</p>
	{:else if !form.error}
		<p class="hint">Looking at the page…</p>
	{/if}

	{#if m && !form.done && m.missing.length}
		<p class="hint">
			Not in your profile: {m.missing.join(', ')} · <a class="link" href={resolve('/settings') + '?section=profile'}>Add</a>
		</p>
	{/if}
	{#if form.error}<p class="hint error">{form.error}</p>{/if}
	{#if m && !form.done}
		<label class="site">
			<span>On {m.site}</span>
			<select
				class="hb-input"
				value={m.site_mode ?? ''}
				onchange={(e) => form.setSite((e.currentTarget.value || null) as WebFormMode | null)}
			>
				<option value="">Default ({general})</option>
				{#each MODES as [id, name] (id)}<option value={id}>{name}</option>{/each}
			</select>
		</label>
		{#if m.site_mode === 'auto'}
			<p class="hint">From the next page on. {m.site} reads what is filled even if you never send it.</p>
		{/if}
	{/if}
</section>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		min-width: 0;
		padding: 0.625rem;
		border: 1px solid var(--hb-line);
		border-radius: 0.6875rem;
		background: var(--hb-surface);
		font-size: var(--hb-text-sm);
		line-height: 1.4;
		color: var(--hb-text-2);
	}
	.head {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.title {
		flex: 1;
		min-width: 0;
		font-weight: 500;
		color: var(--hb-text);
	}
	.x {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.25rem;
		height: 1.25rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
	.x:hover {
		background: var(--hb-surface-hover);
	}
	.rows {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
		column-gap: 0.75rem;
		max-height: var(--form-rows, 15rem);
		overflow: auto;
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
		padding: 0.1875rem 0;
		border: 0;
		background: none;
		font: inherit;
		text-align: left;
		color: inherit;
		opacity: 0.55;
		cursor: pointer;
	}
	.line.on {
		opacity: 1;
	}
	.box {
		display: grid;
		place-items: center;
		flex: none;
		width: 0.875rem;
		height: 0.875rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.25rem;
	}
	.on .box {
		border-color: transparent;
		background: var(--hb-text);
	}
	.what {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.label {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.val {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		color: var(--hb-text);
	}
	.hint {
		margin: 0;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.error {
		color: var(--hb-danger);
	}
	.link {
		color: inherit;
		text-decoration: underline;
	}
	.site {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.site select {
		width: 100%;
	}
</style>
