<script lang="ts">
	// The right end of the bar: network and battery, and the menu of the
	// machine itself (docs/machine.md). What the machine lacks is not shown.
	import { untrack } from 'svelte';
	import { MACHINE_MENU, breadcrumb } from '#lib/breadcrumb.svelte.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { sizeText } from '#lib/files.js';
	import { machine, type MachineKey } from '#lib/machine.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { change } from '#lib/components/modal/run-command.js';
	import type { SystemInfo, WifiNetwork } from '#lib/shell.js';
	import Slider from '../ui/Slider.svelte';
	import Toggle from '../home/Toggle.svelte';
	import GrowingMenu from './GrowingMenu.svelte';
	import WifiIcon from '@lucide/svelte/icons/wifi';
	import WifiOffIcon from '@lucide/svelte/icons/wifi-off';
	import EthernetPortIcon from '@lucide/svelte/icons/ethernet-port';
	import BatteryFullIcon from '@lucide/svelte/icons/battery-full';
	import BatteryMediumIcon from '@lucide/svelte/icons/battery-medium';
	import BatteryLowIcon from '@lucide/svelte/icons/battery-low';
	import BatteryChargingIcon from '@lucide/svelte/icons/battery-charging';
	import Volume2Icon from '@lucide/svelte/icons/volume-2';
	import VolumeXIcon from '@lucide/svelte/icons/volume-x';
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import BellOffIcon from '@lucide/svelte/icons/bell-off';
	import LockIcon from '@lucide/svelte/icons/lock';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';

	let { system }: { system: SystemInfo } = $props();

	let chip: HTMLElement | undefined = $state();
	let from = $state<{ x: number; y: number; width: number; height: number } | null>(null);
	let closing = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	const open = $derived(breadcrumb.menu === MACHINE_MENU);
	$effect(() => {
		if (open) {
			clearTimeout(timer);
			closing = false;
			const r = chip!.getBoundingClientRect();
			from = { x: r.x, y: r.y, width: r.width, height: r.height };
			asking = null;
			stopping = null;
			busiest = false;
			const stop = machine.watch();
			return () => {
				stop();
				machine.showNetworks = false;
				closing = true;
				timer = setTimeout(() => {
					from = null;
					closing = false;
				}, 180);
			};
		}
	});
	$effect(() => {
		// Once per opening: what it reads is not followed here.
		if (open && networks) untrack(() => void machine.readNetworks());
	});

	$effect(() => {
		const w = window as unknown as { __hubioMachine?: (key: MachineKey) => void };
		w.__hubioMachine = (key) => void machine.key(key);
		return () => {
			delete w.__hubioMachine;
		};
	});

	const info = $derived(machine.info);
	const load = $derived(machine.load);
	const networks = $derived(machine.showNetworks && !!info?.wifi);
	const network = $derived(
		system.network.kind === 'wifi' ? 'Wi-Fi' : system.network.kind === 'ethernet' ? 'Wired' : 'Offline'
	);

	let busiest = $state(false);
	/** The network whose password is asked. */
	let asking = $state<string | null>(null);
	let password = $state('');
	/** Pressed once: the second press does it. */
	let stopping = $state<'restart' | 'shutdown' | null>(null);

	async function choose(n: WifiNetwork) {
		if (n.connected || machine.joining) return;
		if (n.secured && !n.known) {
			password = '';
			asking = asking === n.name ? null : n.name;
			return;
		}
		// Its password changed since: ask for the new one.
		if (!(await machine.join(n.name)) && n.secured) asking = n.name;
	}
	async function join(e: SubmitEvent) {
		e.preventDefault();
		if (asking && password && (await machine.join(asking, password))) asking = null;
		password = '';
	}
	function stop(what: 'restart' | 'shutdown') {
		if (stopping === what) return void machine.power(what);
		stopping = what;
	}
	function sleep() {
		breadcrumb.close();
		void machine.power('sleep');
	}
	/** Servo ignores `autofocus` on what comes later. */
	const focus = (el: HTMLElement) => el.focus({ preventScroll: true });
	const strength = (signal: number) => (signal > 66 ? 'Strong' : signal > 33 ? 'Good' : 'Weak');
	const share = (of: [number, number]) => Math.round((of[0] / of[1]) * 100);

	function keydown(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		e.preventDefault();
		if (asking) asking = null;
		else breadcrumb.close();
	}
</script>

<svelte:window onkeydown={keydown} />

<button bind:this={chip} class={['chip', open && 'open']} aria-haspopup="menu" aria-expanded={open} title="This computer" onclick={() => breadcrumb.open(MACHINE_MENU)}>
	{#if system.network.kind === 'wifi'}
		<WifiIcon class="size-3.5" color={ink.muted} data-n="mc-net" />
	{:else if system.network.kind === 'ethernet'}
		<EthernetPortIcon class="size-3.5" color={ink.muted} data-n="mc-net" />
	{:else}
		<WifiOffIcon class="size-3.5" color={ink.danger} data-n="mc-net" />
	{/if}
	{#if system.battery}
		{@const b = system.battery}
		{#if b.charging}
			<BatteryChargingIcon class="size-3.5" color={ink.ok} data-n="mc-bat" />
		{:else if b.percent > 60}
			<BatteryFullIcon class="size-3.5" color={ink.muted} data-n="mc-bat" />
		{:else if b.percent > 20}
			<BatteryMediumIcon class="size-3.5" color={ink.muted} data-n="mc-bat" />
		{:else}
			<BatteryLowIcon class="size-3.5" color={ink.danger} data-n="mc-bat" />
		{/if}
		<span class="figures">{b.percent} %</span>
	{/if}
</button>

{#snippet meter(name: string, percent: number, what: string)}
	<div class="meter">
		<span class="name">{name}</span>
		<span class="rail"><span class={['fill', percent > 90 && 'full']} style:width="{percent}%"></span></span>
		<span class="hb-row-meta figures">{what}</span>
	</div>
{/snippet}

{#if from}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['scrim', !closing && 'on']} onclick={() => breadcrumb.close()}></div>
	<GrowingMenu {from} {closing}>
		<div class="machine">
			{#if networks && info?.wifi}
				<div class="head">
					<button class="hb-btn quiet icon" aria-label="Back" onclick={() => (machine.showNetworks = false)}><ChevronLeftIcon class="size-4" color={ink.muted} data-n="mm-back" /></button>
					<span class="hb-row-title grow">Wi-Fi</span>
					<Toggle label="Wi-Fi" on={info.wifi.on} onchange={(on) => machine.setWifi(on)} />
				</div>
				{#if info.wifi.on}
					<ul class="networks">
						{#each machine.networks ?? [] as n (n.name)}
							<li>
								<button class="network" onclick={() => choose(n)}>
									<WifiIcon class="size-3.5" color={n.connected ? ink.accent : ink.muted} data-n="mm-w-{n.name}" />
									<span class="hb-row-title grow">{n.name}</span>
									<span class="hb-row-meta">{machine.joining === n.name ? 'Joining…' : n.connected ? 'Connected' : n.known ? 'Known' : strength(n.signal)}</span>
									{#if n.connected}<CheckIcon class="size-3.5" color={ink.accent} data-n="mm-c-{n.name}" />
									{:else if n.secured}<LockIcon class="size-3" color={ink.faint} data-n="mm-l-{n.name}" />{/if}
								</button>
								{#if asking === n.name}
									<form class="ask" onsubmit={join}>
										<input class="hb-input" type="password" bind:value={password} aria-label="Password of {n.name}" autocomplete="off" {@attach focus} />
										<button class="hb-btn primary" type="submit" disabled={!password || !!machine.joining}>Join</button>
									</form>
								{/if}
							</li>
						{:else}
							<li class="hb-hint pad">{machine.networks ? 'No network around.' : 'Looking around…'}</li>
						{/each}
					</ul>
				{:else}
					<p class="hb-hint pad">Wi-Fi is off.</p>
				{/if}
			{:else}
				<div class="tiles">
					{#if info?.wifi}
						<button class={['tile', info.wifi.on && 'on']} onclick={() => (machine.showNetworks = true)}>
							<WifiIcon class="size-4" color={info.wifi.on ? ink.accent : ink.muted} data-n="mm-wifi" />
							<span class="hb-row-title" title={info.wifi.name}>{info.wifi.on ? (info.wifi.name ?? 'Wi-Fi') : 'Wi-Fi off'}</span>
							<ChevronRightIcon class="size-3.5" color={ink.faint} data-n="mm-wifi-more" />
						</button>
					{:else}
						<div class={['tile', system.network.kind !== 'none' && 'on']}>
							{#if system.network.kind === 'none'}<WifiOffIcon class="size-4" color={ink.danger} data-n="mm-net" />
							{:else}<EthernetPortIcon class="size-4" color={ink.accent} data-n="mm-net" />{/if}
							<span class="hb-row-title">{network}</span>
						</div>
					{/if}
					<button class={['tile', pulse.isCalm && 'on']} aria-pressed={pulse.isCalm} title="Only what needs you gets through" onclick={() => pulse.calm(!pulse.isCalm)}>
						<BellOffIcon class="size-4" color={pulse.isCalm ? ink.accent : ink.muted} data-n="mm-calm" />
						<span class="hb-row-title">Calm</span>
					</button>
					<button class="tile" onclick={() => appearance.change({ theme: appearance.light ? 'dark' : 'light' }).catch((e: Error) => (session.error = e.message))}>
						{#if appearance.light}<MoonIcon class="size-4" color={ink.muted} data-n="mm-dark" />
						{:else}<SunIcon class="size-4" color={ink.muted} data-n="mm-light" />{/if}
						<span class="hb-row-title">{appearance.light ? 'Dark' : 'Light'}</span>
					</button>
				</div>

				{#if info?.sound || info?.brightness != null}
					<div class="group">
						{#if info.sound}
							{@const s = info.sound}
							<div class="line">
								<button class="hb-btn quiet icon" aria-label={s.muted ? 'Turn the sound on' : 'Turn the sound off'} onclick={() => machine.set('muted', !s.muted)}>
									{#if s.muted}<VolumeXIcon class="size-4" color={ink.faint} data-n="mm-mute" />
									{:else}<Volume2Icon class="size-4" color={ink.muted} data-n="mm-sound" />{/if}
								</button>
								<Slider label="Sound" value={s.muted ? 0 : s.percent} onchange={(v) => machine.set('volume', v)} />
								<span class="hb-row-meta figures end">{s.muted ? 'Off' : `${s.percent} %`}</span>
							</div>
						{/if}
						{#if info.brightness != null}
							<div class="line">
								<span class="still"><SunIcon class="size-4" color={ink.muted} data-n="mm-bright" /></span>
								<Slider label="Brightness" min={5} value={info.brightness} onchange={(v) => machine.set('brightness', v)} />
								<span class="hb-row-meta figures end">{info.brightness} %</span>
							</div>
						{/if}
					</div>
				{/if}

				{#if load}
					<div class="group">
						<div class="curve" aria-hidden="true">
							{#each { length: 60 }, i}
								{@const v = machine.curve[machine.curve.length - 60 + i]}
								<i class:none={v === undefined} style:height="{Math.max(3, v ?? 0)}%"></i>
							{/each}
						</div>
						{@render meter('Processor', load.processor, `${Math.round(load.processor)} %`)}
						{@render meter('Memory', share(load.memory), `${sizeText(load.memory[0])} of ${sizeText(load.memory[1])}`)}
						{#if load.disk}{@render meter('Disk', share(load.disk), `${sizeText(load.disk[1] - load.disk[0])} free`)}{/if}
						<button class="more" aria-expanded={busiest} onclick={() => (busiest = !busiest)}>What uses the most</button>
						{#if busiest}
							{#each load.busiest as b (b.name)}
								<div class="busy">
									<span class="grow">{b.name}</span>
									<span class="hb-row-meta figures">{Math.round(b.processor)} %</span>
									<span class="hb-row-meta figures memory">{sizeText(b.memory)}</span>
								</div>
							{/each}
						{/if}
					</div>
				{/if}

				{#if system.battery}
					<p class="hb-hint pad">Battery {system.battery.percent} %{system.battery.charging ? ', charging' : ''}</p>
				{/if}

				{#if info?.power}
					<div class="foot">
						<button class="hb-btn quiet" onclick={sleep}>Sleep</button>
						<button class={['hb-btn', stopping === 'restart' ? 'danger' : 'quiet']} onclick={() => stop('restart')}>{stopping === 'restart' ? 'Restart now' : 'Restart'}</button>
						<button class={['hb-btn', stopping === 'shutdown' ? 'danger' : 'quiet']} onclick={() => stop('shutdown')}>{stopping === 'shutdown' ? 'Shut down now' : 'Shut down'}</button>
					</div>
				{/if}
			{/if}
			{#if machine.error}<p class="hb-error pad">{machine.error}</p>{/if}
		</div>
	</GrowingMenu>
{/if}

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.chip:hover,
	.chip.open {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.figures {
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.scrim {
		position: fixed;
		inset: 2.5rem 0 0;
		z-index: 39;
	}
	.machine {
		width: 21rem;
		padding: 0.625rem;
		display: grid;
		gap: 0.625rem;
	}
	.tiles {
		display: grid;
		grid-template-columns: 1fr 1fr 1fr;
		gap: 0.5rem;
	}
	.tile {
		position: relative;
		display: grid;
		justify-items: start;
		align-content: space-between;
		gap: 0.625rem;
		min-width: 0;
		height: 4.25rem;
		box-sizing: border-box;
		padding: 0.625rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		color: var(--hb-text);
		font: inherit;
		text-align: left;
	}
	button.tile {
		cursor: pointer;
	}
	button.tile:hover {
		background: var(--hb-surface-hover);
	}
	.tile.on {
		border-color: var(--hb-accent-line);
		background: var(--hb-accent-soft);
	}
	.tile .hb-row-title {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tile > :global(svg:last-child:not(:first-child)) {
		position: absolute;
		top: 0.7rem;
		right: 0.5rem;
	}
	.group {
		display: grid;
		gap: 0.375rem;
		padding: 0.625rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
	}
	.line,
	.head,
	.meter,
	.busy,
	.foot {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.still {
		display: grid;
		place-items: center;
		width: 1.75rem;
	}
	.end {
		width: 2.75rem;
		text-align: right;
	}
	.grow {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.curve {
		display: flex;
		align-items: flex-end;
		gap: 1px;
		height: 2.25rem;
		margin-bottom: 0.25rem;
	}
	.curve i {
		flex: 1;
		border-radius: 1px;
		background: var(--hb-accent);
		opacity: 0.75;
	}
	.curve i.none {
		background: var(--hb-surface-strong);
	}
	.meter .name {
		width: 4.5rem;
		color: var(--hb-text-2);
	}
	.rail {
		flex: 1;
		height: 0.25rem;
		overflow: hidden;
		border-radius: 0.125rem;
		background: var(--hb-surface-strong);
	}
	.fill {
		display: block;
		height: 100%;
		background: var(--hb-accent);
		transition: width var(--hb-motion-2) var(--hb-ease-out);
	}
	.fill.full {
		background: var(--hb-warn);
	}
	.meter .figures {
		min-width: 6.5rem;
		text-align: right;
	}
	.more {
		justify-self: start;
		padding: 0.25rem 0 0;
		border: 0;
		background: none;
		color: var(--hb-text-3);
		font: inherit;
		cursor: pointer;
	}
	.more:hover {
		color: var(--hb-text);
	}
	.busy .memory {
		width: 4rem;
		text-align: right;
	}
	.networks {
		display: grid;
		max-height: 20rem;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	.network {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		padding: 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.network:hover {
		background: var(--hb-surface-hover);
	}
	.ask {
		display: flex;
		gap: 0.5rem;
		padding: 0.25rem 0.5rem 0.5rem;
	}
	.ask input {
		flex: 1;
		min-width: 0;
	}
	.foot {
		justify-content: space-between;
	}
	.pad {
		margin: 0;
		padding: 0 0.5rem;
	}
</style>
