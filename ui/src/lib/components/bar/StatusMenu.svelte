<script lang="ts">
	// Far right of the bar: the clock and the machine's state, one button.
	// At rest it only says what is worth a glance: the date, the time, the
	// battery, and the network when there is none. The rest (network name,
	// battery level, Calm, Settings) is in the menu that grows from it
	// (docs/barre.md).
	import { untrack } from 'svelte';
	import type { SystemInfo } from '#lib';
	import { breadcrumb, STATUS_MENU } from '#lib/breadcrumb.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import GrowingMenu from './GrowingMenu.svelte';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import WifiIcon from '@lucide/svelte/icons/wifi';
	import WifiOffIcon from '@lucide/svelte/icons/wifi-off';
	import EthernetPortIcon from '@lucide/svelte/icons/ethernet-port';
	import BatteryFullIcon from '@lucide/svelte/icons/battery-full';
	import BatteryMediumIcon from '@lucide/svelte/icons/battery-medium';
	import BatteryLowIcon from '@lucide/svelte/icons/battery-low';
	import BatteryChargingIcon from '@lucide/svelte/icons/battery-charging';

	let { now, system }: { now: Date; system: SystemInfo | null } = $props();

	const date = $derived(now.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' }));
	const longDate = $derived(now.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' }));
	const time = $derived(now.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' }));

	const offline = $derived(system?.network.kind === 'none');
	const battery = $derived(system?.battery ?? null);
	/** Low and not charging: the bar says how much is left. */
	const low = $derived(!!battery && !battery.charging && battery.percent <= 20);
	const BatteryIcon = $derived(
		!battery ? null
		: battery.charging ? BatteryChargingIcon
		: battery.percent > 60 ? BatteryFullIcon
		: battery.percent > 20 ? BatteryMediumIcon
		: BatteryLowIcon
	);
	const NetworkIcon = $derived(offline ? WifiOffIcon : system?.network.kind === 'wifi' ? WifiIcon : EthernetPortIcon);
	const networkName = $derived(offline ? 'Offline' : system?.network.kind === 'wifi' ? 'Wi-Fi' : 'Wired');

	let trigger: HTMLElement | undefined = $state();
	let from = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	let closing = $state(false);
	let closeTimer: ReturnType<typeof setTimeout> | undefined;
	const open = $derived(breadcrumb.menu === STATUS_MENU);
	// Same life as the breadcrumb's menus: it closes by shrinking (180 ms).
	$effect(() => {
		const isOpen = open;
		untrack(() => {
			clearTimeout(closeTimer);
			if (isOpen && trigger) {
				const r = trigger.getBoundingClientRect();
				closing = false;
				from = { x: r.x, y: r.y, width: r.width, height: r.height };
			} else if (from) {
				closing = true;
				closeTimer = setTimeout(() => {
					from = null;
					closing = false;
				}, 180);
			}
		});
		return () => clearTimeout(closeTimer);
	});

	function settings() {
		session.handedApp = breadcrumb.close(false);
		session.openSettings();
	}
	function keydown(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		e.preventDefault();
		breadcrumb.close();
	}
</script>

<svelte:window onkeydown={keydown} />

<button
	bind:this={trigger}
	class={['status', open && 'open']}
	aria-label="{longDate}, {time}. System status"
	aria-haspopup="menu"
	aria-expanded={open}
	onclick={() => breadcrumb.open(STATUS_MENU)}
>
	{#if offline}<WifiOffIcon class="size-3.5" color={ink.danger} data-n="st-net" />{/if}
	{#if battery && BatteryIcon}
		<!-- Recreated when it changes: Servo does not repaint an icon in place. -->
		{#key BatteryIcon}
			<BatteryIcon class="size-4" color={low ? ink.danger : battery.charging ? ink.ok : ink.muted} data-n="st-bat" />
		{/key}
		{#if low}<span class="low">{battery.percent} %</span>{/if}
	{/if}
	<span>{date}</span>
	<span class="time">{time}</span>
</button>

{#if from}
	<div class={['scrim', !closing && 'on']} role="presentation" onclick={() => breadcrumb.close()}></div>
	<GrowingMenu {from} {closing} align="right">
		<div class="panel">
			<div class="date">{longDate}</div>
			{#if system}
				<div class="line">
					{#key NetworkIcon}
						<NetworkIcon class="size-3.5" color={offline ? ink.danger : ink.muted} data-n="st-m-net" />
					{/key}
					<span>{networkName}</span>
					{#if system.network.interface}<span class="right">{system.network.interface}</span>{/if}
				</div>
				{#if battery && BatteryIcon}
					<div class="line">
						{#key BatteryIcon}
							<BatteryIcon class="size-3.5" color={low ? ink.danger : battery.charging ? ink.ok : ink.muted} data-n="st-m-bat" />
						{/key}
						<span>{battery.charging ? 'Charging' : 'Battery'}</span>
						<span class="right">{battery.percent} %</span>
					</div>
				{/if}
			{/if}
			<div class="sep"></div>
			<button class={['line', pulse.isCalm && 'on']} role="menuitemcheckbox" aria-checked={pulse.isCalm} onclick={() => pulse.calm(!pulse.isCalm)}>
				{#key pulse.isCalm}
					<MoonIcon class="size-3.5" color={pulse.isCalm ? ink.accent : ink.muted} data-n="st-m-calm" />
				{/key}
				<span>Calm</span>
				<span class="right">{pulse.isCalm ? 'On' : 'Off'}</span>
			</button>
			<button class="line" role="menuitem" onclick={settings}>
				<SettingsIcon class="size-3.5" color={ink.muted} data-n="st-m-set" />
				<span>Settings</span>
				{#if shortcutKey('settings')}<span class="right"><span class="hb-kbd">{shortcutKey('settings')}</span></span>{/if}
			</button>
		</div>
	</GrowingMenu>
{/if}

<style>
	.status {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.status:hover,
	.status.open {
		background: var(--hb-surface-hover);
	}
	.time {
		font-weight: 500;
		color: var(--hb-text);
	}
	.low {
		color: var(--hb-danger);
	}
	.scrim {
		position: fixed;
		inset: 2.5rem 0 0 0;
		z-index: 39;
		background: rgb(8 9 12 / 0.45);
		opacity: 0;
		transition: opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.scrim.on {
		opacity: 1;
		transition: opacity var(--hb-motion-2) var(--hb-ease-out);
	}
	.panel {
		width: 16rem;
	}
	.date {
		padding: 0.375rem 0.625rem 0.5rem;
		font-weight: 500;
		color: var(--hb-text);
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		min-height: 2.125rem;
		padding: 0 0.625rem;
		border: 0;
		border-radius: 0.5625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
	}
	button.line {
		cursor: pointer;
	}
	button.line:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.right {
		margin-left: auto;
		font-size: var(--hb-text-xs);
		font-variant-numeric: tabular-nums;
		color: var(--hb-text-3);
	}
	.on .right {
		color: var(--hb-accent);
	}
	.sep {
		height: 1px;
		margin: 0.375rem 0.25rem;
		background: var(--hb-line-strong);
	}
</style>
