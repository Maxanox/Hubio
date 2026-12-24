<script lang="ts">
	// Hubio has no model to think with: choose one and give its key, right
	// where it is missed (an empty conversation, a reply that failed, a Home
	// that has just started). The rest is in Settings › Models.
	import { core, type Settings } from '#lib/core.js';
	import { windows } from '#lib/floating.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import Toggle from './home/Toggle.svelte';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import ArrowUpRightIcon from '@lucide/svelte/icons/arrow-up-right';

	let { onready }: { onready?: () => void } = $props();

	const cloud = $derived((session.settings as Settings | null)?.cloud);
	const providers = $derived(cloud?.providers ?? []);
	let picked = $state('');
	const provider = $derived(
		providers.find((p) => p.id === (picked || cloud?.provider)) ?? providers.find((p) => p.note.startsWith('Free')) ?? providers[0]
	);
	/** It asks before sending what it read in the user's files. */
	let asks = $state(true);
	let key = $state('');
	let busy = $state(false);
	let error = $state('');

	async function connect(e: SubmitEvent) {
		e.preventDefault();
		const settings = session.settings;
		if (!provider || !settings || busy || !key.trim()) return;
		busy = true;
		error = '';
		try {
			const change = { provider: provider.id, model: provider.default_model, api_key: key.trim() };
			const kept = await core.setSettings({ models: { ...settings.models, prefer: 'cloud', private_local: asks }, cloud: change });
			try {
				await core.testCloud();
			} catch (e) {
				// Not kept: Hubio would seem ready and fail at the first question.
				await core.setSettings({ models: settings.models, cloud: { provider: provider.id, model: provider.default_model, forget_key: true } });
				throw e;
			}
			session.settings = kept;
			onready?.();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			// The key does not stay in the page.
			key = '';
			busy = false;
		}
	}
</script>

{#if cloud && provider}
	<form class="setup" onsubmit={connect}>
		<h3>Give Hubio a model to think with</h3>
		<p class="hb-hint">One key and it is ready. It takes a minute, and you can change it any time.</p>
		<div class="choices" role="radiogroup" aria-label="Provider">
			{#each providers as p (p.id)}
				<button type="button" role="radio" aria-checked={p.id === provider.id} class={['choice', p.id === provider.id && 'on']} onclick={() => ((picked = p.id), (error = ''))}>
					<span class="hb-row-title">{p.name.replace('Other (OpenAI-compatible)', 'Another service')}</span>
					<span class="hb-row-meta">{p.note.startsWith('Free') ? 'Free' : 'Paid'}</span>
				</button>
			{/each}
		</div>
		<p class="hb-hint">{provider.note}</p>
		<div class="line">
			<button type="button" class="hb-btn" title={provider.key_url} onclick={() => windows.visitUrl(provider.key_url)}>
				Get a key <ArrowUpRightIcon class="size-3.5" color={ink.muted} data-n="setup-get" />
			</button>
			<input class="hb-input hb-mono" type="password" autocomplete="off" spellcheck="false" bind:value={key} placeholder="Paste your key here" aria-label="API key" />
			<button class="hb-btn primary" type="submit" disabled={busy || !key.trim()}>{busy ? 'Trying it…' : 'Connect'}</button>
		</div>
		<div class="asks">
			<span>
				<span class="hb-row-title">Ask before using what it reads in my files</span>
				<span class="hb-hint">{asks ? 'Each time, for that task only.' : `What it reads may go to ${provider.name}. Safest left on.`}</span>
			</span>
			<Toggle label="Ask before using what it reads in my files" on={asks} onchange={(on) => (asks = on)} />
		</div>
		{#if error}<p class="hb-error">{error}</p>{/if}
		<p class="hb-hint keep"><KeyRoundIcon class="size-3.5" color={ink.faint} data-n="setup-key" /> Kept on this disk by the model service alone: no agent, no page can read it back.</p>
	</form>
{/if}

<style>
	.setup {
		display: grid;
		gap: 0.75rem;
		padding: 1.125rem 1.25rem;
		border: 1px solid var(--hb-accent-line);
		border-radius: var(--hb-radius-lg);
		background: linear-gradient(160deg, rgb(var(--hb-accent-c) / 0.1), transparent 60%), var(--hb-panel);
	}
	h3 {
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.setup p {
		margin: 0;
	}
	h3 + p {
		margin-top: -0.5rem !important;
	}
	.choices {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
		gap: 0.5rem;
	}
	.choice {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
		padding: 0.625rem 0.75rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		color: var(--hb-text);
		font: inherit;
		cursor: pointer;
	}
	.choice:hover {
		background: var(--hb-surface-hover);
	}
	.choice.on {
		border-color: var(--hb-accent-line);
		background: var(--hb-accent-soft);
	}
	.line {
		display: flex;
		gap: 0.5rem;
	}
	.line :global(.hb-btn) {
		height: auto;
	}
	.line input {
		flex: 1;
		min-width: 0;
	}
	.asks {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
	}
	.asks > span:first-child {
		display: grid;
	}
	.keep {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
</style>
