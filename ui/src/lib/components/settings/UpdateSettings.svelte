<script lang="ts">
	// Settings › Updates (docs/mises-a-jour.md): the version of the system,
	// the next one, and what Hubio does on its own about it. The core relays
	// to hubio-updaterd, which runs bootc; nothing here restarts the computer
	// without a second click.
	import { onMount } from 'svelte';
	import { core, type AutomaticUpdates, type SystemVersion, type UpdateAction, type Updates } from '#lib';

	let view = $state<Updates | null>(null);
	let error = $state('');
	/** Restart was clicked once: asks before doing it. */
	let confirming = $state(false);
	let restarting = $state(false);
	let now = $state(Date.now());

	const AUTOMATIC: [AutomaticUpdates, string, string][] = [
		['off', 'Off', 'Hubio looks for a new version only when you ask.'],
		['check', 'Tell me', 'Hubio looks once a day and shows the new version here.'],
		[
			'download',
			'Download',
			'Hubio looks once a day and downloads. The new version runs the next time you restart.'
		]
	];
	const BUSY = {
		checking: 'Looking for a new version…',
		downloading: 'Downloading the new version. You can keep working.',
		going_back: 'Preparing the previous version…'
	};

	onMount(() => {
		void ask({ action: 'get' });
		const timer = setInterval(() => {
			now = Date.now();
			if (system?.busy) void refresh();
		}, 2000);
		return () => clearInterval(timer);
	});

	const plain = (e: unknown) => String(e).replace(/^Error: /, '');

	async function refresh() {
		try {
			view = await core.updates({ action: 'get' });
		} catch (e) {
			error = plain(e);
		}
	}

	async function ask(action: UpdateAction) {
		error = '';
		try {
			view = await core.updates(action);
			return true;
		} catch (e) {
			error = plain(e);
			return false;
		}
	}

	async function restart() {
		restarting = true;
		if (!(await ask({ action: 'restart' }))) restarting = confirming = false;
	}

	function name(v: SystemVersion): string {
		return v.version ?? v.digest.replace('sha256:', '').slice(0, 12);
	}
	function made(v: SystemVersion): string {
		if (!v.timestamp) return '';
		const date = new Date(v.timestamp);
		return `made on ${date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })}`;
	}
	function ago(ms: number): string {
		const minutes = Math.floor((now - ms) / 60_000);
		if (minutes < 1) return 'just now';
		if (minutes < 60) return `${minutes} min ago`;
		if (minutes < 48 * 60) return `${Math.floor(minutes / 60)} h ago`;
		return `${Math.floor(minutes / 1440)} days ago`;
	}

	const system = $derived(view?.configured ? view : null);
	/** /etc/containers/policy.json requires the signature for this image only. */
	const signed = $derived(/^ghcr\.io\/maxanox\/hubio[:@]/.test(system?.follows ?? ''));
	const headline = $derived.by(() => {
		if (!system?.booted) return '';
		if (system.going_back) return 'The previous version runs at the next restart';
		if (system.ready) return `Version ${name(system.ready)} is ready`;
		if (system.available) return `Version ${name(system.available)} is available`;
		if (system.checked_ms) return 'Hubio is up to date';
		return 'Not checked yet';
	});
</script>

{#if system && system.supported}
	<section class="flex flex-col gap-3">
		<h2 class="hb-label">This version</h2>
		{#if system.booted}
			<p class="hb-text">
				<strong>{name(system.booted)}</strong>
				{#if made(system.booted)}<span class="hb-hint">{made(system.booted)}</span>{/if}
			</p>
		{/if}
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">Next version</h2>
		<div class="next">
			<p class="headline">{headline}</p>
			<p class="hb-hint">
				{#if system.busy}
					{BUSY[system.busy]}
				{:else if system.going_back}
					Your files and Hubio's data stay as they are now. System settings go back too.
				{:else if system.ready}
					It runs once you restart. Your files and Hubio's data stay.
				{:else if system.available}
					{made(system.available)}
				{:else if system.checked_ms}
					Checked {ago(system.checked_ms)}
				{/if}
			</p>
		</div>
		<div class="choices">
			{#if system.ready || system.going_back}
				{#if confirming}
					<button class="hb-btn primary" onclick={restart} disabled={restarting}>
						{restarting ? 'Restarting…' : 'Restart now'}
					</button>
					<button class="hb-btn quiet" onclick={() => (confirming = false)} disabled={restarting}>Not now</button>
					<span class="hb-hint">Open apps close, and threads that are working are interrupted.</span>
				{:else}
					<button class="hb-btn primary" onclick={() => (confirming = true)} disabled={!!system.busy}>Restart…</button>
				{/if}
			{:else if system.available}
				<button class="hb-btn primary" onclick={() => ask({ action: 'download' })} disabled={!!system.busy}>Download</button>
			{/if}
			{#if !confirming}
				<button class="hb-btn" onclick={() => ask({ action: 'check' })} disabled={!!system.busy}>Check now</button>
			{/if}
		</div>
		{#if system.error}<p class="hb-hint error">The last try failed: {system.error}</p>{/if}
	</section>

	<section class="flex flex-col gap-3">
		<h2 class="hb-label">On its own</h2>
		<div class="choices">
			{#each AUTOMATIC as [id, label] (id)}
				<button
					type="button"
					class={['hb-chip', system.automatic === id && 'taken']}
					aria-pressed={system.automatic === id}
					onclick={() => ask({ action: 'set_automatic', automatic: id })}>{label}</button
				>
			{/each}
		</div>
		<p class="hb-hint">
			{AUTOMATIC.find(([id]) => id === system?.automatic)?.[2]} Hubio never restarts by itself.
		</p>
	</section>

	{#if system.previous && !system.going_back}
		<section class="flex flex-col gap-3">
			<h2 class="hb-label">Previous version</h2>
			<p class="hb-text">
				<strong>{name(system.previous)}</strong>
				{#if made(system.previous)}<span class="hb-hint">{made(system.previous)}</span>{/if}
			</p>
			<p class="hb-hint">
				Go back if something broke. Your files and Hubio's data stay as they are, but system
				settings changed since the update (Wi-Fi networks, passwords) go back too. Automatic downloads stop, so the version you left doesn't come back on its own.
			</p>
			<div class="choices">
				<button class="hb-btn" onclick={() => ask({ action: 'rollback' })} disabled={!!system.busy}>Go back</button>
			</div>
		</section>
	{/if}

	{#if system.follows}
		<p class="hb-hint">
			Updates come from <code>{system.follows}</code>.
			{#if signed}Hubio installs only versions signed with its own key.{/if}
		</p>
	{/if}
{:else if system}
	<p class="hb-text">This system can't be read as a Hubio image, so it can't be updated from here.</p>
	{#if system.error}<p class="hb-hint error">{system.error}</p>{/if}
{:else if view}
	<p class="hb-text">
		This Hubio doesn't update itself: it isn't the installed system. If you run the demo from its
		source code, use <code>cargo dev update</code> there.
	</p>
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	.next {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	.headline {
		font-weight: 500;
		font-size: var(--hb-text-md, 1rem);
		color: var(--hb-text);
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.choices .hb-chip {
		cursor: pointer;
	}
	.choices .taken {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.error {
		color: var(--hb-danger);
	}
</style>
