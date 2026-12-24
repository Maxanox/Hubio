<script lang="ts">
	// Settings › Web pages (docs/web.md, lot W2): how long an open page of a
	// hub's Web tab stays before it is archived into Closed pages, and
	// whether it stays signed in until then. Kept pages are never archived.
	// The core checks and keeps the settings (set_web_page_settings).
	import { onMount } from 'svelte';
	import { core, type WebPagePrefs } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';

	let prefs = $state<WebPagePrefs | null>(null);
	let error = $state('');

	const DELAYS = [
		[1, 'One hour'],
		[12, '12 hours'],
		[24, 'A day'],
		[168, 'A week'],
		[0, 'Never']
	] as const;

	onMount(() => {
		core.webPages('').then(
			(l) => (prefs = l.prefs),
			(e) => (error = String(e).replace(/^Error: /, ''))
		);
	});

	async function change(p: Partial<WebPagePrefs>) {
		error = '';
		try {
			prefs = await core.setWebPageSettings(p);
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}
</script>

{#if prefs}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Archive open pages</h2>
		<p class="hb-hint">
			A page you have not kept goes to Closed pages once you have not used it for this long. Kept
			pages stay until you close them.
		</p>
		<div class="choices">
			<span class="hb-hint">After</span>
			{#each DELAYS as [hours, label] (hours)}
				<button
					type="button"
					class={['hb-chip', prefs.archive_after_hours === hours && 'taken']}
					aria-pressed={prefs.archive_after_hours === hours}
					onclick={() => change({ archive_after_hours: hours })}>{label}</button
				>
			{/each}
		</div>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Names and groups</h2>
		<button
			type="button"
			class={['tile', prefs.tidy && 'checked']}
			aria-pressed={prefs.tidy}
			onclick={() => change({ tidy: !prefs!.tidy })}
		>
			<span class="min-w-0 flex-1">
				<span class="tile-title">Let Hubio name and group my pages</span>
				<span class="hb-hint block">
					When a hub's pages change, Hubio gives them short names and groups those that belong
					together. It sees only their titles and addresses (never what you typed in them). A name
					or a group you change is never touched again, and the top bar offers Undo.
				</span>
			</span>
			<span class="box">
				{#if prefs.tidy}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="tidy" />{/if}
			</span>
		</button>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Sign-ins</h2>
		<button
			type="button"
			class={['tile', prefs.keep_signed_in && 'checked']}
			aria-pressed={prefs.keep_signed_in}
			onclick={() => change({ keep_signed_in: !prefs!.keep_signed_in })}
		>
			<span class="min-w-0 flex-1">
				<span class="tile-title">Stay signed in until a page is archived</span>
				<span class="hb-hint block">
					An open page keeps its cookies until it is archived or closed, even after a restart. Off:
					it signs out when Hubio restarts. Kept pages always stay signed in.
				</span>
			</span>
			<span class="box">
				{#if prefs.keep_signed_in}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="keep-signed-in" />{/if}
			</span>
		</button>
	</section>
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	.tile {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.tile:hover {
		background: var(--hb-surface);
	}
	.tile.checked {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tile-title {
		display: block;
		font-weight: 500;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.box {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1rem;
		height: 1rem;
		margin-top: 0.125rem;
		border-radius: 0.3rem;
		border: 1px solid var(--hb-line-strong);
	}
	.checked .box {
		border-color: transparent;
		background: var(--hb-text);
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.choices .hb-chip {
		cursor: pointer;
	}
	.choices .taken {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.error {
		color: var(--hb-danger);
	}
</style>
