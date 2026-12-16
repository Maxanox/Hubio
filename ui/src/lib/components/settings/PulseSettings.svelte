<script lang="ts">
	// Settings › Pulse : le centre vivant de la barre du haut (docs/pulse.md).
	// Le Calm et sa durée, l'ordre des priorités, combien de temps reste un
	// message, les messages de Hubio, et les apps qu'on fait taire. Le cœur
	// vérifie et garde le tout (set_pulse_settings) ; chaque clic s'applique.
	import { onMount } from 'svelte';
	import { core, type AppInfo, type PulseClass, type PulsePrefs } from '#lib';
	import { pulse } from '#lib/pulse.svelte.js';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';

	let prefs = $state<PulsePrefs | null>(null);
	let calme = $state<{ on: boolean; until_ms: number | null }>({ on: false, until_ms: null });
	let apps = $state<AppInfo[]>([]);
	let erreur = $state('');

	const CLASSES: Record<PulseClass, [string, string]> = {
		question: ['Questions for you', 'A thread or an app waits for your answer. It stays until you answer.'],
		failure: ['Something failed', 'A thread or an action could not finish.'],
		message: ['Messages', 'What Hubio and the threads just did, a done thread, a status.'],
		activity: ['In progress', 'Music, a timer, an install, an app at work.']
	};
	const CALMES = [
		[30, '30 minutes'],
		[60, 'One hour'],
		[120, 'Two hours'],
		[0, 'Until I turn it off']
	] as const;
	const MESSAGES = [4, 6, 8, 10, 15];
	const STATUTS = [3, 4, 6, 8];

	async function lire() {
		try {
			const v = await core.pulseView();
			prefs = v.prefs;
			calme = v.calm;
		} catch (e) {
			erreur = String(e).replace(/^Error: /, '');
		}
	}

	onMount(() => {
		lire();
		core
			.listApps()
			.then((a) => (apps = a.filter((x) => x.pulse)))
			.catch(() => {});
	});

	async function changer(p: Partial<PulsePrefs>) {
		if (!prefs) return;
		erreur = '';
		try {
			const r = await core.setPulseSettings({ prefs: { ...prefs, ...p } });
			prefs = r.prefs;
			pulse.lire();
		} catch (e) {
			erreur = String(e).replace(/^Error: /, '');
		}
	}

	async function basculerCalme() {
		erreur = '';
		try {
			await core.setPulseSettings({ calm: !calme.on });
		} catch (e) {
			erreur = String(e).replace(/^Error: /, '');
		}
		await lire();
		pulse.lire();
	}

	function deplacer(i: number, de: number) {
		if (!prefs) return;
		const o = [...prefs.order];
		const j = i + de;
		if (j < 0 || j >= o.length) return;
		[o[i], o[j]] = [o[j], o[i]];
		changer({ order: o });
	}

	function basculerApp(id: string) {
		if (!prefs) return;
		const muted = prefs.muted.includes(id)
			? prefs.muted.filter((m) => m !== id)
			: [...prefs.muted, id];
		changer({ muted });
	}

	function heure(ms: number | null): string {
		if (!ms || ms >= 2 ** 53 - 1) return 'until you turn it off';
		return 'until ' + new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
	}
</script>

{#if prefs}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Calm</h2>
		<button
			type="button"
			class={['tuile', calme.on && 'coche']}
			aria-pressed={calme.on}
			onclick={basculerCalme}
		>
			<span class="min-w-0 flex-1">
				<span class="tuile-titre">Calm now</span>
				<span class="hb-hint block">
					{#if calme.on}
						On {heure(calme.until_ms)}. Only questions for you still show.
					{:else}
						Pulse stays still. Only questions for you still show.
					{/if}
				</span>
			</span>
			<span class="case">
				{#if calme.on}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="calm" />{/if}
			</span>
		</button>
		<div class="choix">
			<span class="hb-hint">Calm lasts</span>
			{#each CALMES as [m, titre] (m)}
				<button
					type="button"
					class={['hb-chip', prefs.calm_minutes === m && 'pris']}
					aria-pressed={prefs.calm_minutes === m}
					onclick={() => changer({ calm_minutes: m })}>{titre}</button
				>
			{/each}
		</div>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">What comes first</h2>
		<p class="hb-hint">When several things happen at once, the first one here takes the bar.</p>
		<ol class="ordre">
			{#each prefs.order as c, i (c)}
				<li class="hb-row">
					<span class="rang">{i + 1}</span>
					<span class="min-w-0 flex-1">
						<span class="tuile-titre">{CLASSES[c][0]}</span>
						<span class="hb-hint block">{CLASSES[c][1]}</span>
					</span>
					<button
						type="button"
						class="hb-btn quiet fleche"
						disabled={i === 0}
						title="Move up"
						aria-label="Move {CLASSES[c][0]} up"
						onclick={() => deplacer(i, -1)}
					>
						<ArrowUpIcon class="size-3.5" color={ink.muted} data-n="haut-{c}" />
					</button>
					<button
						type="button"
						class="hb-btn quiet fleche"
						disabled={i === prefs.order.length - 1}
						title="Move down"
						aria-label="Move {CLASSES[c][0]} down"
						onclick={() => deplacer(i, 1)}
					>
						<ArrowDownIcon class="size-3.5" color={ink.muted} data-n="bas-{c}" />
					</button>
				</li>
			{/each}
		</ol>
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">How long things stay</h2>
		<label class="duree">
			<span class="min-w-0 flex-1">
				<span class="tuile-titre">A message</span>
				<span class="hb-hint block">What Hubio or a thread just did.</span>
			</span>
			<select
				class="hb-input"
				value={prefs.message_secs}
				onchange={(e) => changer({ message_secs: Number(e.currentTarget.value) })}
			>
				{#each MESSAGES as s (s)}<option value={s}>{s} seconds</option>{/each}
			</select>
		</label>
		<label class="duree">
			<span class="min-w-0 flex-1">
				<span class="tuile-titre">A status</span>
				<span class="hb-hint block">Low battery, an install that finished.</span>
			</span>
			<select
				class="hb-input"
				value={prefs.status_secs}
				onchange={(e) => changer({ status_secs: Number(e.currentTarget.value) })}
			>
				{#each STATUTS as s (s)}<option value={s}>{s} seconds</option>{/each}
			</select>
		</label>
		<button
			type="button"
			class={['tuile', prefs.messages && 'coche']}
			aria-pressed={prefs.messages}
			onclick={() => changer({ messages: !prefs!.messages })}
		>
			<span class="min-w-0 flex-1">
				<span class="tuile-titre">Show what Hubio and the threads did</span>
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
				{@const coche = !prefs.muted.includes(a.id)}
				<button
					type="button"
					class={['tuile', coche && 'coche']}
					aria-pressed={coche}
					onclick={() => basculerApp(a.id)}
				>
					<span class="min-w-0 flex-1">
						<span class="tuile-titre">{a.name}</span>
						<span class="hb-hint block">{a.pulse}</span>
					</span>
					<span class="case">
						{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n="app-{a.id}" />{/if}
					</span>
				</button>
			{/each}
		{:else}
			<p class="hb-hint">No app shows its activity in Pulse yet.</p>
		{/if}
	</section>
{/if}
{#if erreur}<p class="hb-hint erreur">{erreur}</p>{/if}

<style>
	.tuile {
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
	.tuile:hover {
		background: var(--hb-surface);
	}
	.tuile.coche {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tuile-titre {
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
	.coche .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.choix {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.choix .hb-chip {
		cursor: pointer;
	}
	.choix .pris {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	/* Pas de numéros de liste : Servo affiche « 0. » partout. */
	.ordre {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
	}
	.ordre .hb-row {
		align-items: flex-start;
		gap: 0.625rem;
		border-top: 1px solid var(--hb-line);
		padding: 0.5rem 0;
	}
	.rang {
		flex: none;
		width: 1.25rem;
		margin-top: 0.0625rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.fleche {
		padding: 0.25rem;
	}
	.fleche:disabled {
		opacity: 0.35;
		cursor: default;
	}
	.duree {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.duree select {
		width: 9rem;
		flex: none;
	}
	.erreur {
		color: var(--hb-danger);
	}
</style>
