<script lang="ts">
	// What the profile can fill in the form of a Web page: every value that
	// would go in the page, one click to write them, one to take them back.
	// Shown in the popup over the page (FieldPopup) and under a reply of Hubio
	// (WebFormOffer).
	import { resolve } from '$app/paths';
	import { ink } from '#lib/palette.svelte.js';
	import { MODES, count, type WebFormFiller } from '#lib/web-form.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import IdCardIcon from '@lucide/svelte/icons/id-card';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		form,
		plain = false,
		onfilled,
		onclose
	}: {
		form: WebFormFiller;
		/** Inside a popup that has its own frame. */
		plain?: boolean;
		/** After Fill or Undo: the keyboard can go back to the page. */
		onfilled?: () => void;
		/** Absent: no close button. */
		onclose?: () => void;
	} = $props();

	const uid = $props.id();
	const m = $derived(form.match);

	async function fill() {
		await form.fill();
		onfilled?.();
	}
	async function undo() {
		await form.undo();
		onfilled?.();
	}
</script>

<section class={['form', plain && 'plain']} aria-label="Fill this form">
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
		<div class="site" role="group" aria-label="On {m.site}">
			<span>On {m.site}{m.site_mode ? '' : ' (as everywhere)'}</span>
			<div class="modes">
				{#each MODES as [id, name, hint] (id)}
					{@const on = m.mode === id}
					<button class={['hb-chip', on && 'taken']} aria-pressed={on} title={hint} onclick={() => form.setSite(id === m.general ? null : id)}
						>{name}</button
					>
				{/each}
			</div>
		</div>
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
	.modes {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem;
	}
	.modes .hb-chip {
		cursor: pointer;
		color: var(--hb-text-3);
	}
	.modes .taken {
		background: var(--hb-surface-strong);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.form.plain {
		padding: 0.25rem;
		border: 0;
		background: none;
	}
</style>
