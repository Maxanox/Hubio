<script lang="ts">
	// Whether the site on screen proved who it is: the shell knows (the engine
	// checks its certificate), the page has no say. With `told`, in words too.
	import { ink } from '#lib/palette.svelte.js';
	import { n } from '#lib/svg-number.js';
	import LockIcon from '@lucide/svelte/icons/lock';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import ShieldAlertIcon from '@lucide/svelte/icons/shield-alert';

	let {
		proven,
		site,
		told = false,
		size = 'size-3.5'
	}: { proven: boolean | null | undefined; site: string; told?: boolean; size?: string } = $props();
</script>

{#if proven}
	<LockIcon class={size} color={ink.ok} data-n={n()} />
{:else if proven === false}
	<ShieldAlertIcon class={size} color={ink.danger} data-n={n()} />
{:else}
	<GlobeIcon class={size} color={ink.faint} data-n={n()} />
{/if}
{#if told}
	<span class="told">
		{#if proven}
			<b>Verified connection</b>
			This page comes from {site}, over https.
		{:else if proven === false}
			<b class="danger">Not secure</b>
			{site} did not prove who it is: its certificate is not valid. Don’t type a password or a card number here.
		{:else}
			<b>Not connected</b>
			{site} has not answered yet.
		{/if}
	</span>
{/if}

<style>
	.told {
		min-width: 0;
		color: var(--hb-text-2);
	}
	b {
		display: block;
		font-weight: 600;
		color: var(--hb-text);
	}
	b.danger {
		color: var(--hb-danger);
	}
</style>
