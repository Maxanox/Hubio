<script lang="ts">
	// Settings › Profile › Web forms (docs/web.md): when the forms of Web
	// pages are filled with the profile, the sites that differ, and the
	// fields kept out. The core keeps and applies them (profile/forms.rs).
	import { onMount } from 'svelte';
	import { core, type ProfileField, type WebFormMode, type WebFormSettings } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import { MODES } from '#lib/web-form.svelte.js';
	import XIcon from '@lucide/svelte/icons/x';

	let { fields }: { fields: ProfileField[] } = $props();
	let prefs = $state<WebFormSettings | null>(null);
	let error = $state('');
	let site = $state('');

	const said = (e: unknown) => String(e).replace(/^Error: /, '');
	onMount(() => {
		core.webFormSettings().then(
			(p) => (prefs = p),
			(e) => (error = said(e))
		);
	});
	async function change(p: Parameters<typeof core.setWebFormSettings>[0]): Promise<boolean> {
		error = '';
		try {
			prefs = await core.setWebFormSettings(p);
			return true;
		} catch (e) {
			error = said(e);
			return false;
		}
	}
	async function add(e: SubmitEvent) {
		e.preventDefault();
		const name = site.trim().replace(/^https?:\/\//i, '').replace(/[/?#].*$/, '');
		if (name && (await change({ site: name, site_mode: 'auto' }))) site = '';
	}
</script>

{#if prefs}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Web forms</h2>
		<p class="hb-hint">
			When a Web page has a form, Hubio can fill it with this profile. Never a password or a card, never over what you
			typed, and you send the form yourself.
		</p>
		<div class="chips">
			{#each MODES as [id, name] (id)}
				<button
					type="button"
					class={['hb-chip', prefs.mode === id && 'taken']}
					aria-pressed={prefs.mode === id}
					onclick={() => change({ mode: id })}>{name}</button
				>
			{/each}
		</div>
		<p class="hb-hint">{MODES.find(([id]) => id === prefs!.mode)?.[2]}</p>

		<p class="sub">Sites with their own choice</p>
		{#each Object.entries(prefs.sites) as [name, mode] (name)}
			<div class="site">
				<span class="name">{name}</span>
				<select
					class="hb-input"
					aria-label="On {name}"
					value={mode}
					onchange={(e) => change({ site: name, site_mode: e.currentTarget.value as WebFormMode })}
				>
					{#each MODES as [id, label] (id)}<option value={id}>{label}</option>{/each}
				</select>
				<button type="button" class="x" title="Back to the general choice" aria-label="Remove {name}" onclick={() => change({ site: name })}>
					<XIcon class="size-3.5" color={ink.muted} data-n="wfs-{name}" />
				</button>
			</div>
		{/each}
		<form class="site" onsubmit={add}>
			<input class="hb-input name" bind:value={site} placeholder="example.com" aria-label="A site" autocomplete="off" />
			<button type="submit" class="hb-btn quiet" disabled={!site.trim()}>Fill by itself on this site</button>
		</form>

		<p class="sub">Fields a form may get</p>
		<div class="chips">
			{#each fields as f (f.id)}
				{@const used = !prefs.kept_out.includes(f.id)}
				<button
					type="button"
					class={['hb-chip', used && 'taken']}
					aria-pressed={used}
					onclick={() => change({ field: f.id, field_used: !used })}>{f.label}</button
				>
			{/each}
		</div>
	</section>
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
	}
	.hb-chip {
		cursor: pointer;
		color: var(--hb-text-3);
	}
	.taken {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.sub {
		margin: 0.25rem 0 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.site {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.site select {
		flex: none;
		width: 12rem;
	}
	.name {
		flex: 1;
		min-width: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.x {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border: 0;
		border-radius: 0.4375rem;
		background: none;
		cursor: pointer;
	}
	.x:hover {
		background: var(--hb-surface-hover);
	}
	.error {
		color: var(--hb-danger);
	}
</style>
