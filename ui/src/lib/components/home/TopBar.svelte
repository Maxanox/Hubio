<script lang="ts">
	// La barre système de l'accueil : la marque, l'heure, puis l'état des agents
	// et de la machine (réseau, batterie). Les pastilles d'agents mènent à la
	// page des agents.
	import type { SystemInfo } from '#lib';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';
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
		pending
	}: { now: Date; system: SystemInfo | null; running: number; pending: number } = $props();

	const date = $derived(
		now.toLocaleDateString('fr-FR', { weekday: 'short', day: 'numeric', month: 'short' })
	);
	const heure = $derived(now.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' }));

	const reseau = $derived(
		!system
			? ''
			: system.network.kind === 'wifi'
				? `Wi-Fi (${system.network.interface})`
				: system.network.kind === 'ethernet'
					? `Câble (${system.network.interface})`
					: 'Hors ligne'
	);
</script>

<header class="topbar">
	<div class="flex items-center gap-2">
		<span class="marque" aria-hidden="true"></span>
		<span class="font-semibold tracking-tight">Hubio</span>
		{#if system}<span class="text-white/45">· {system.hostname}</span>{/if}
	</div>

	<div class="text-center tabular-nums">
		<span class="text-white/60">{date}</span>
		<span class="ml-2 font-medium">{heure}</span>
	</div>

	<div class="flex items-center justify-end gap-1">
		<a href="/agents" class="pastille" title="Threads en cours (activité et journal d'audit)">
			<BotIcon class="size-3.5" color="rgb(255, 255, 255)" />
			<span class="tabular-nums">{running}</span>
		</a>
		<a
			href="#threads"
			class={['pastille', pending > 0 && 'alerte']}
			title={pending > 0 ? `${pending} demande(s) d'approbation` : 'Aucune demande en attente'}
		>
			{#if pending > 0}
				<BellRingIcon class="size-3.5" color="rgb(23, 23, 23)" />
				<span class="tabular-nums">{pending}</span>
			{:else}
				<BellIcon class="size-3.5" color="rgb(255, 255, 255)" />
			{/if}
		</a>
		{#if system}
			<span class="pastille" title={reseau}>
				{#if system.network.kind === 'wifi'}
					<WifiIcon class="size-3.5" color="rgb(255, 255, 255)" />
				{:else if system.network.kind === 'ethernet'}
					<EthernetPortIcon class="size-3.5" color="rgb(255, 255, 255)" />
				{:else}
					<WifiOffIcon class="size-3.5" color="rgb(255, 160, 160)" />
				{/if}
			</span>
			{#if system.battery}
				{@const b = system.battery}
				<span class="pastille" title={b.charging ? 'En charge' : 'Sur batterie'}>
					{#if b.charging}
						<BatteryChargingIcon class="size-3.5" color="rgb(134, 239, 172)" />
					{:else if b.percent > 60}
						<BatteryFullIcon class="size-3.5" color="rgb(255, 255, 255)" />
					{:else if b.percent > 20}
						<BatteryMediumIcon class="size-3.5" color="rgb(255, 255, 255)" />
					{:else}
						<BatteryLowIcon class="size-3.5" color="rgb(252, 165, 165)" />
					{/if}
					<span class="tabular-nums">{b.percent} %</span>
				</span>
			{/if}
		{/if}
	</div>
</header>

<style>
	.topbar {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		height: 2.25rem;
		padding: 0 0.75rem;
		font-size: 0.8125rem;
		color: rgb(255 255 255);
		background: rgb(10 10 18 / 0.55);
		border-bottom: 1px solid rgb(255 255 255 / 0.08);
	}
	.marque {
		width: 0.875rem;
		height: 0.875rem;
		border-radius: 0.3rem;
		background: linear-gradient(135deg, rgb(129 140 248), rgb(236 72 153));
	}
	.pastille {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		height: 1.6rem;
		padding: 0 0.5rem;
		border-radius: 999px;
		color: rgb(255 255 255);
		text-decoration: none;
	}
	a.pastille:hover {
		background: rgb(255 255 255 / 0.1);
	}
	.pastille.alerte {
		background: rgb(251 191 36);
		color: rgb(23 23 23);
		font-weight: 600;
	}
</style>
