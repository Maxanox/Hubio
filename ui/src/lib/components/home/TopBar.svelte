<script lang="ts">
	import { touche } from '#lib/raccourcis.svelte.js';
	// La barre système de l'accueil : la marque, l'heure, puis l'état des agents
	// et de la machine (réseau, batterie). Les pastilles d'agents mènent à la
	// page des agents.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { shell, findView } from '#lib';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import PictureInPicture2Icon from '@lucide/svelte/icons/picture-in-picture-2';
	import { voirThreads } from '#lib/navigation.js';
	import type { SystemInfo } from '#lib';
	import { ink } from '#lib/palette.js';
	import { session } from '#lib/session.svelte.js';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import Pulse from '../pulse/Pulse.svelte';
	import Trail from '../bar/Trail.svelte';
	import Compteur from '../Compteur.svelte';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import WifiIcon from '@lucide/svelte/icons/wifi';
	import WifiOffIcon from '@lucide/svelte/icons/wifi-off';
	import EthernetPortIcon from '@lucide/svelte/icons/ethernet-port';
	import BatteryFullIcon from '@lucide/svelte/icons/battery-full';
	import BatteryMediumIcon from '@lucide/svelte/icons/battery-medium';
	import BatteryLowIcon from '@lucide/svelte/icons/battery-low';
	import BatteryChargingIcon from '@lucide/svelte/icons/battery-charging';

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
	const vue = $derived(app ? findView(fenetres.liste, app.id) : undefined);
	const flottable = $derived(!!vue?.pip && !vue.floating);
	async function flotter() {
		if (!vue) return;
		await fenetres.flotter(vue.id).catch(() => {});
		// L'app flotte par-dessus la page d'où l'on venait.
		if (history.length > 1) history.back();
		else goto(resolve('/'));
	}

	// Une demande de plus : la cloche s'agite une fois (pas à l'arrivée sur la page).
	let avant: number | undefined;
	let sonne = $state(false);
	$effect(() => {
		if (avant !== undefined && pending > avant) sonne = true;
		avant = pending;
	});

	const date = $derived(
		now.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })
	);
	const heure = $derived(now.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' }));

	const reseau = $derived(
		!system
			? ''
			: system.network.kind === 'wifi'
				? `Wi-Fi (${system.network.interface})`
				: system.network.kind === 'ethernet'
					? `Wired (${system.network.interface})`
					: 'Offline'
	);
</script>

<header class="topbar">
	<div class="flex min-w-0 items-center gap-2">
		<!-- Le logo (Go anywhere) et le fil d'Ariane : où l'on est, et
		     comment aller ailleurs (docs/barre.md). -->
		<Trail />
		{#if app && flottable}
			<button class="flotter" onclick={flotter} title="Keep {app.name} in a small window on top of everything (Super P)">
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
		<!-- Le centre (Pulse) dit déjà « Search or ask Hubio » : ici, l'icône seule. -->
		<button class="pastille" onclick={() => session.ouvrirModal('chat')} title="Chat with Hubio ({touche('chat', '+')})">
			<SparklesIcon class="size-3.5" color={ink.muted} />
		</button>
		<a href={resolve('/components')} class="pastille" title="Components: apps, agents and services">
			<BlocksIcon class="size-3.5" color={ink.muted} />
		</a>
		<button class="pastille" onclick={() => session.ouvrirThread()} title="Threads at work">
			<BotIcon class="size-3.5" color={ink.muted} />
			<Compteur valeur={running} />
		</button>
		<a
			href={resolve('/')}
			onclick={voirThreads}
			class={['pastille', pending > 0 && 'alerte']}
			title={pending > 0 ? `${pending} approval request(s)` : 'No pending requests'}
		>
			{#if pending > 0}
				<span class={['inline-flex', sonne && 'hb-nudge']} onanimationend={() => (sonne = false)}>
					<BellRingIcon class="size-3.5" color={ink.warn} />
				</span>
				<Compteur valeur={pending} />
			{:else}
				<BellIcon class="size-3.5" color={ink.muted} />
			{/if}
		</a>
		<span class="horloge">
			<span>{date}</span>
			<span class="heure">{heure}</span>
		</span>
		<a href={resolve('/settings')} class="pastille" title="Settings ({touche('settings', '+')})">
			<SettingsIcon class="size-3.5" color={ink.muted} />
		</a>
		{#if system}
			<span class="pastille" title={reseau}>
				{#if system.network.kind === 'wifi'}
					<WifiIcon class="size-3.5" color={ink.muted} />
				{:else if system.network.kind === 'ethernet'}
					<EthernetPortIcon class="size-3.5" color={ink.muted} />
				{:else}
					<WifiOffIcon class="size-3.5" color={ink.danger} />
				{/if}
			</span>
			{#if system.battery}
				{@const b = system.battery}
				<span class="pastille" title={b.charging ? 'Charging' : 'On battery'}>
					{#if b.charging}
						<BatteryChargingIcon class="size-3.5" color={ink.ok} />
					{:else if b.percent > 60}
						<BatteryFullIcon class="size-3.5" color={ink.muted} />
					{:else if b.percent > 20}
						<BatteryMediumIcon class="size-3.5" color={ink.muted} />
					{:else}
						<BatteryLowIcon class="size-3.5" color={ink.danger} />
					{/if}
					<span class="tabular-nums">{b.percent} %</span>
				</span>
			{/if}
		{/if}
	</div>
</header>

<style>
	.flotter {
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
	.flotter:hover {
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
	.horloge {
		display: flex;
		white-space: nowrap;
		gap: 0.5rem;
		margin: 0 0.375rem 0 0.25rem;
		font-variant-numeric: tabular-nums;
	}
	.heure {
		font-weight: 500;
		color: var(--hb-text);
	}
	.pastille {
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
	a.pastille:hover,
	button.pastille:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.pastille.alerte {
		background: var(--hb-warn-soft);
		color: var(--hb-warn);
		font-weight: 500;
	}
</style>
