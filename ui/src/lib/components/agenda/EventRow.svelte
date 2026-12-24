<script lang="ts">
	// An event of a calendar kept elsewhere: read here, changed there.
	import { accentOf, ink } from '#lib/palette.svelte.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { copyText } from '#lib/clipboard.js';
	import { n } from '#lib/svg-number.js';
	import type { AgendaItem } from '#lib';
	import MapPinIcon from '@lucide/svelte/icons/map-pin';
	import VideoIcon from '@lucide/svelte/icons/video';

	let {
		item,
		open = false,
		plain = false,
		when,
		live = false,
		ontoggle
	}: { item: AgendaItem; open?: boolean; plain?: boolean; when: string; live?: boolean; ontoggle?: () => void } = $props();

	const calendar = $derived(agenda.calendars.find((c) => c.id === item.calendar));
	const color = $derived(accentOf(calendar?.color ?? ''));
	const number = n();
	let copied = $state(false);
	let error = $state('');

	async function copy() {
		copied = await copyText(item.join!);
		setTimeout(() => (copied = false), 2000);
	}
	const visit = () => windows.visitUrl(item.join!).catch((e: unknown) => (error = (e as Error).message));
</script>

<li class={['event', open && 'open']}>
	<svelte:element this={plain ? 'div' : 'button'} class="line" role={plain ? undefined : 'button'} onclick={plain ? undefined : ontoggle}>
		<span class="mark"><i style:background={color}></i></span>
		<span class="name">{item.title}</span>
		{#if item.place && !plain && !open}<span class="place">{item.place}</span>{/if}
		<span class="space"></span>
		{#if live}<span class="when now">now</span>{:else if when}<span class="when">{when}</span>{/if}
	</svelte:element>
	{#if open}
		<div class="more">
			{#if item.place}<p class="hb-text at"><MapPinIcon class="size-3.5" color={ink.muted} data-n="place-{number}" /> {item.place}</p>{/if}
			{#if item.note}<p class="hb-text words">{item.note}</p>{/if}
			{#if item.join}
				<div class="call">
					<VideoIcon class="size-3.5" color={ink.muted} data-n="call-{number}" />
					<span class="address">{item.join.replace('https://', '')}</span>
					<button class="hb-btn quiet" onclick={visit}>Open</button>
					<button class="hb-btn quiet" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
				</div>
			{/if}
			{#if error}<p class="hb-error">{error}</p>{/if}
			<p class="hb-hint">In “{calendar?.name ?? 'another calendar'}”. To change it, go there: Hubio only reads it.</p>
		</div>
	{/if}
</li>

<style>
	.event {
		border-radius: var(--hb-radius-md);
	}
	.event.open {
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		box-sizing: border-box;
		width: 100%;
		min-height: 2.25rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-md);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	button.line {
		cursor: pointer;
	}
	.event:not(.open) > .line:hover {
		background: var(--hb-surface);
	}
	.mark {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
	}
	.mark i {
		width: 0.25rem;
		height: 1.125rem;
		border-radius: 999px;
	}
	.name {
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.place {
		flex: 0 100 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.space {
		flex: 1;
	}
	.when {
		flex: none;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		color: var(--hb-text-2);
	}
	.when.now {
		font-weight: 500;
		color: var(--hb-accent);
	}
	.more {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.25rem 0.75rem 0.75rem 2.25rem;
	}
	.at,
	.call {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	.words {
		max-height: 12rem;
		overflow-y: auto;
		white-space: pre-line;
		overflow-wrap: anywhere;
	}
	.address {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
</style>
