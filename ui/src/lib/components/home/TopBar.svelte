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
	import AppIcon from './AppIcon.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import { voirThreads } from '#lib/navigation.js';
	import type { SystemInfo } from '#lib';
	import { ink } from '#lib/palette.js';
	import { glisse } from '#lib/glisse.js';
	import HubioMark from './HubioMark.svelte';
	import { session } from '#lib/session.svelte.js';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import SearchIcon from '@lucide/svelte/icons/search';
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
		section,
		app
	}: {
		now: Date;
		system: SystemInfo | null;
		running: number;
		pending: number;
		/** La page de base affichée : hubs (l'accueil), apps, jeux… */
		/** L'onglet allumé (voir #lib/pages/base.ts). */
		section?: string;
		/** À la place du nom : un fil d'Ariane « Apps › Notes » (une app ouverte seule). */
		app?: { id: string; name: string };
	} = $props();

	async function versGalerie(event: MouseEvent) {
		event.preventDefault();
		await shell.home().catch(() => {});
		goto(resolve('/apps'));
	}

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
		<HubioMark size="sm" />
		{#if app}
			<a class="miette" href={resolve('/apps')} onclick={versGalerie}>Apps</a>
			<ChevronRightIcon class="size-3.5" color={ink.faint} />
			<AppIcon id={app.id} kind="app" size="xs" />
			<span class="nom app">{app.name}</span>
			{#if flottable}
				<button class="flotter" onclick={flotter} title="Keep {app.name} in a small window on top of everything (Super P)">
					<PictureInPicture2Icon class="size-3.5" color={ink.accent} />
					Float
					<span class="hb-kbd">Super P</span>
				</button>
			{/if}
		{:else if section}
			<nav class="sections" aria-label="Main pages" use:glisse={{ actif: 'a.actif', cle: 'sections' }}>
				<a href={resolve('/')} class={[section === 'home' && 'actif']}>Home</a>
				<a href={resolve('/hubs')} class={[section === 'hubs' && 'actif']}>Hubs</a>
				<a href={resolve('/apps')} class={[section === 'apps' && 'actif']}>Apps</a>
				<a href={resolve('/games')} class={[section === 'games' && 'actif']}>Games</a>
				<a href={resolve('/store')} class={[section === 'store' && 'actif']}>Store</a>
			</nav>
		{:else}
			<span class="nom">Hubio</span>
			{#if system}<span class="machine">{system.hostname}</span>{/if}
		{/if}
	</div>

	<div class="horloge">
		<span>{date}</span>
		<span class="heure">{heure}</span>
	</div>

	<div class="flex items-center justify-end gap-0.5">
		<button class="pastille" onclick={() => session.ouvrirModal('search')} title="Search hubs, apps and notes ({touche('search', '+')})">
			<SearchIcon class="size-3.5" color={ink.muted} />
		</button>
		<button class="pastille demander" onclick={() => session.ouvrirModal('chat')} title="Chat with Hubio">
			<SparklesIcon class="size-3.5" color={ink.muted} />
			Ask Hubio {#if touche('chat')}<span class="hb-kbd">{touche('chat')}</span>{/if}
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
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		flex: none;
		height: 2.5rem;
		padding: 0 0.75rem 0 1rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		border-bottom: 1px solid var(--hb-line);
	}
	.nom {
		font-weight: 600;
		letter-spacing: -0.01em;
		color: var(--hb-text);
	}
	.nom.app {
		font-weight: 500;
		letter-spacing: 0;
	}
	.miette {
		color: var(--hb-text-2);
		text-decoration: none;
	}
	.miette:hover {
		color: var(--hb-text);
	}
	.machine {
		color: var(--hb-text-3);
	}
	.sections {
		display: flex;
		gap: 0.125rem;
		padding: 0.125rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
	}
	.sections a {
		position: relative;
		z-index: 1;
		padding: 0.125rem 0.625rem;
		border-radius: calc(var(--hb-radius-sm) - 0.125rem);
		color: var(--hb-text-2);
		text-decoration: none;
		transition: color var(--hb-motion-1) var(--hb-ease-out);
	}
	/* Le fond de la page active est le surlignage qui glisse (action glisse). */
	.sections :global(.hb-glide) {
		border-radius: calc(var(--hb-radius-sm) - 0.125rem);
	}
	.sections:global(.hb-glide-host) a.actif {
		background: none;
	}
	.sections a:hover {
		color: var(--hb-text);
	}
	.sections a.actif {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}
	.horloge {
		display: flex;
		gap: 0.5rem;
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
	.pastille.demander {
		margin-right: 0.375rem;
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-xs);
		cursor: pointer;
	}
	a.pastille:hover,
	.pastille.demander:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.pastille.alerte {
		background: var(--hb-warn-soft);
		color: var(--hb-warn);
		font-weight: 500;
	}
</style>
