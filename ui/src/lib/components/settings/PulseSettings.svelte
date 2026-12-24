<script lang="ts">
	// Settings › Pulse : le centre vivant de la barre du haut (docs/pulse.md).
	// Le Calm et sa durée, l'ordre des priorités, combien de temps reste un
	// message, les messages de Hubio, et les apps qu'on fait taire. Le cœur
	// vérifie et garde le tout (set_pulse_settings) ; chaque clic s'applique.
	import { onMount } from 'svelte';
	import { core, type AppInfo, type PulseClass, type PulsePrefs } from '#lib';
	import { pulse } from '#lib/pulse.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';

	let prefs = $state<PulsePrefs | null>(null);
	let isCalm = $state<{ on: boolean; until_ms: number | null }>({ on: false, until_ms: null });
	let apps = $state<AppInfo[]>([]);
	let error = $state('');

	const CLASSES: Record<PulseClass, [string, string]> = {
		question: ['Questions for you', 'A thread or an app waits for your answer. It stays until you answer.'],
		failure: ['Something failed', 'A thread or an action could not finish.'],
		message: ['Messages', 'What Hubio and the threads just did, a done thread, a status.'],
		activity: ['In progress', 'Music, a timer, an install, an app at work.']
	};
	const CALM_SOURCES = [
		[30, '30 minutes'],
		[60, 'One hour'],
		[120, 'Two hours'],
		[0, 'Until I turn it off']
	] as const;
	const MESSAGES = [4, 6, 8, 10, 15];
	const STATUSES = [3, 4, 6, 8];

	async function read() {
		try {
			const v = await core.pulseView();
			prefs = v.prefs;
			isCalm = v.calm;
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	onMount(() => {
		read();
		core
			.listApps()
			.then((a) => (apps = a.filter((x) => x.pulse)))
			.catch(() => {});
	});

	async function change(p: Partial<PulsePrefs>) {
		if (!prefs) return;
		error = '';
		try {
			const r = await core.setPulseSettings({ prefs: { ...prefs, ...p } });
			prefs = r.prefs;
			pulse.read();
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	async function toggleCalm() {
		error = '';
		try {
			await core.setPulseSettings({ calm: !isCalm.on });
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
		await read();
		pulse.read();
	}

	function move(i: number, from: number) {
		if (!prefs) return;
		const o = [...prefs.order];
		const j = i + from;
		if (j < 0 || j >= o.length) return;
		[o[i], o[j]] = [o[j], o[i]];
		change({ order: o });
	}

	function toggleApp(id: string) {
		if (!prefs) return;
		const muted = prefs.muted.includes(id)
			? prefs.muted.filter((m) => m !== id)
			: [...prefs.muted, id];
		change({ muted });
	}

	function time(ms: number | null): string {
		if (!ms || ms >= 2 ** 53 - 1) return 'until you turn it off';
		return 'until ' + new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	}
</script>

{#if prefs}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Calm</h2>
		<button
			type="button"
			class={['tile', isCalm.on && 'checked']}
			aria-pressed={isCalm.on}
			onclick={toggleCalm}
		>
			<span class="min-w-0 flex-1">
				<span class="tile-title">Calm now</span>
				<span class="hb-hint block">
					{#if isCalm.on}
						On {time(isCalm.until_ms)}. Only questions for you still show.
					{:else}
						Pulse stays still. Only questions for you still show.
					{/if}
				</span>
			</span>
			<span class="case">
				{#if isCalm.on}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="calm" />{/if}
			</span>
		</button>
		<div class="choice">
			<span class="hb-hint">Calm lasts</span>
			{#each CALM_SOURCES as [m, title] (m)}
				<button
					type="button"
					class={['hb-chip', prefs.calm_minutes === m && 'taken']}
					aria-pressed={prefs.calm_minutes === m}
					onclick={() => change({ calm_minutes: m })}>{title}</button
				>
			{/each}
		</div>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">What comes first</h2>
		<p class="hb-hint">When several things happen at once, the first one here takes the bar.</p>
		<ol class="order">
			{#each prefs.order as c, i (c)}
				<li class="hb-row">
					<span class="rank">{i + 1}</span>
					<span class="min-w-0 flex-1">
						<span class="tile-title">{CLASSES[c][0]}</span>
						<span class="hb-hint block">{CLASSES[c][1]}</span>
					</span>
					<button
						type="button"
						class="hb-btn quiet arrow"
						disabled={i === 0}
						title="Move up"
						aria-label="Move {CLASSES[c][0]} up"
						onclick={() => move(i, -1)}
					>
						<ArrowUpIcon class="size-3.5" color={ink.muted} data-n="top-{c}" />
					</button>
					<button
						type="button"
						class="hb-btn quiet arrow"
						disabled={i === prefs.order.length - 1}
						title="Move down"
						aria-label="Move {CLASSES[c][0]} down"
						onclick={() => move(i, 1)}
					>
						<ArrowDownIcon class="size-3.5" color={ink.muted} data-n="bottom-{c}" />
					</button>
				</li>
			{/each}
		</ol>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">What you see and hear</h2>
		<label class="duration">
			<span class="min-w-0 flex-1">
				<span class="tile-title">A message</span>
				<span class="hb-hint block">What Hubio or a thread just did.</span>
			</span>
			<select
				class="hb-input"
				value={prefs.message_secs}
				onchange={(e) => change({ message_secs: Number(e.currentTarget.value) })}
			>
				{#each MESSAGES as s (s)}<option value={s}>{s} seconds</option>{/each}
			</select>
		</label>
		<label class="duration">
			<span class="min-w-0 flex-1">
				<span class="tile-title">A status</span>
				<span class="hb-hint block">Low battery, an install that finished.</span>
			</span>
			<select
				class="hb-input"
				value={prefs.status_secs}
				onchange={(e) => change({ status_secs: Number(e.currentTarget.value) })}
			>
				{#each STATUSES as s (s)}<option value={s}>{s} seconds</option>{/each}
			</select>
		</label>
		<label class="duration">
			<span class="min-w-0 flex-1">
				<span class="tile-title">Sound</span>
				<span class="hb-hint block">When a timer or a reminder is due. In Calm, only your timers are heard.</span>
			</span>
			<select
				class="hb-input"
				value={prefs.sound}
				onchange={(e) => change({ sound: e.currentTarget.value as PulsePrefs['sound'] })}
			>
				<option value="all">Always</option>
				<option value="timers">Timers only</option>
				<option value="off">Never</option>
			</select>
		</label>
		<button
			type="button"
			class={['tile', prefs.messages && 'checked']}
			aria-pressed={prefs.messages}
			onclick={() => change({ messages: !prefs!.messages })}
		>
			<span class="min-w-0 flex-1">
				<span class="tile-title">Show what Hubio and the threads did</span>
				<span class="hb-hint block">
					Off: Pulse only shows questions, failures and what is in progress.
				</span>
			</span>
			<span class="case">
				{#if prefs.messages}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="messages" />{/if}
			</span>
		</button>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Apps</h2>
		{#if apps.length}
			<p class="hb-hint">Apps allowed to show their activity in Pulse. Untick one to silence it.</p>
			{#each apps as a (a.id)}
				{@const checked = !prefs.muted.includes(a.id)}
				<button
					type="button"
					class={['tile', checked && 'checked']}
					aria-pressed={checked}
					onclick={() => toggleApp(a.id)}
				>
					<span class="min-w-0 flex-1">
						<span class="tile-title">{a.name}</span>
						<span class="hb-hint block">{a.pulse}</span>
					</span>
					<span class="case">
						{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="app-{a.id}" />{/if}
					</span>
				</button>
			{/each}
		{:else}
			<p class="hb-hint">No app shows its activity in Pulse yet.</p>
		{/if}
	</section>
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	.tile {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.tile:hover {
		background: var(--hb-surface);
	}
	.tile.checked {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tile-title {
		display: block;
		font-weight: 500;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.case {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1rem;
		height: 1rem;
		margin-top: 0.125rem;
		border-radius: 0.3rem;
		border: 1px solid var(--hb-line-strong);
	}
	.checked .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.choice {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.choice .hb-chip {
		cursor: pointer;
	}
	.choice .taken {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	/* Pas de numéros de liste : Servo affiche « 0. » partout. */
	.order {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
	}
	.order .hb-row {
		align-items: flex-start;
		gap: 0.625rem;
		border-top: 1px solid var(--hb-line);
		padding: 0.5rem 0;
	}
	.rank {
		flex: none;
		width: 1.25rem;
		margin-top: 0.0625rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.arrow {
		padding: 0.25rem;
	}
	.arrow:disabled {
		opacity: 0.35;
		cursor: default;
	}
	.duration {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.duration select {
		width: 9rem;
		flex: none;
	}
	.error {
		color: var(--hb-danger);
	}
</style>
