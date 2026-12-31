<script lang="ts">
	// The system bar: where you are (left), Pulse (centre), and on the right
	// the clock with the machine's state (StatusMenu). Two chips come before
	// it, only while they have something to say: threads at work, approvals
	// waiting (docs/barre.md).
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { shell, findView } from '#lib';
	import { windows } from '#lib/floating.svelte.js';
	import PictureInPicture2Icon from '@lucide/svelte/icons/picture-in-picture-2';
	import { showThreads } from '#lib/navigation.js';
	import type { SystemInfo } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import Pulse from '../pulse/Pulse.svelte';
	import Trail from '../bar/Trail.svelte';
	import StatusMenu from '../bar/StatusMenu.svelte';
	import Counter from '../Counter.svelte';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';

	let {
		now,
		system,
		running,
		pending,
		app
	}: {
		now: Date;
		system: SystemInfo | null;
		running: number;
		pending: number;
		/** L'app ouverte seule (son bouton Float). */
		app?: { id: string; name: string };
	} = $props();

	// L'app ouverte seule sait flotter (table [pip]) : bouton Float.
	const view = $derived(app ? findView(windows.list, app.id) : undefined);
	const floatable = $derived(!!view?.pip && !view.floating);
	async function float() {
		if (!view) return;
		await windows.float(view.id).catch(() => {});
		// L'app flotte par-dessus la page d'où l'on venait.
		if (history.length > 1) history.back();
		else goto(resolve('/'));
	}

	// Une demande de plus : la cloche s'agite une fois (pas à l'arrivée sur la page).
	let before: number | undefined;
	let ringing = $state(false);
	$effect(() => {
		if (before !== undefined && pending > before) ringing = true;
		before = pending;
	});
</script>

<header class="topbar">
	<div class="flex min-w-0 items-center gap-2">
		<!-- Le logo (Go anywhere) et le fil d'Ariane : où l'on est, et
		     comment aller ailleurs (docs/barre.md). -->
		<Trail />
		{#if app && floatable}
			<button class="float" onclick={float} title="Keep {app.name} in a small window on top of everything (Super P)">
				<PictureInPicture2Icon class="size-3.5" color={ink.accent} />
				Float
				<span class="hb-kbd">Super P</span>
			</button>
		{/if}
	</div>

	<!-- Pulse : la recherche au repos, ce qui se passe quand il se passe
	     quelque chose (docs/pulse.md). -->
	<Pulse />

	<div class="flex items-center justify-end gap-0.5">
		{#if running > 0}
			<button class="chip" onclick={() => session.openThread()} title={running === 1 ? '1 thread at work' : `${running} threads at work`}>
				<BotIcon class="size-3.5" color={ink.muted} />
				<Counter value={running} />
			</button>
		{/if}
		{#if pending > 0}
			<a
				href={resolve('/')}
				onclick={showThreads}
				class="chip alert"
				title={pending === 1 ? '1 approval waiting' : `${pending} approvals waiting`}
			>
				<span class={['inline-flex', ringing && 'hb-nudge']} onanimationend={() => (ringing = false)}>
					<BellRingIcon class="size-3.5" color={ink.warn} />
				</span>
				<Counter value={pending} />
			</a>
		{/if}
		<StatusMenu {now} {system} />
	</div>
</header>

<style>
	.float {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		height: 1.6rem;
		margin-left: 0.5rem;
		padding: 0 0.3rem 0 0.55rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		cursor: pointer;
	}
	.float:hover {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.topbar {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
		align-items: center;
		flex: none;
		height: 2.5rem;
		padding: 0 0.75rem 0 0.625rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		border-bottom: 1px solid var(--hb-line);
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border-radius: var(--hb-radius-sm);
		color: var(--hb-text-2);
		text-decoration: none;
		overflow: hidden;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out);
	}
	a.chip:hover,
	button.chip:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.chip.alert {
		background: var(--hb-warn-soft);
		color: var(--hb-warn);
		font-weight: 500;
	}
</style>
