<script lang="ts">
	// Les réglages de Hubio, dans un modal par-dessus tout (SettingsModal,
	// Super+S) : les modèles (où ils tournent, le fournisseur
	// dans le nuage et sa clé), les limites des agents (décision 31), le
	// journal d'audit, l'interface. Tout passe par le
	// cœur (crates/hubio-core/src/settings.rs) : il garde la préférence et
	// relaie la clé à hubio-modeld, seul à la conserver. La page ne relit
	// jamais la clé : seulement ses 4 derniers caractères.
	import { resolve } from '$app/paths';
	import { onMount, untrack } from 'svelte';
	import { core, type AuditEntry, type CloudProvider, type Limits, type Memories, type Memory, type MemorySettings, type ModelPreferences, type Settings, type InterfacePreferences, type WebSearchPreferences } from '#lib';
	import BrainIcon from '@lucide/svelte/icons/brain';
	import Audit from '#lib/components/Audit.svelte';
	import GaugeIcon from '@lucide/svelte/icons/gauge';
	import ScrollTextIcon from '@lucide/svelte/icons/scroll-text';
	import { accents, ink, type AccentName } from '#lib/palette.svelte.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import CpuIcon from '@lucide/svelte/icons/cpu';
	import CloudIcon from '@lucide/svelte/icons/cloud';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import InfoIcon from '@lucide/svelte/icons/info';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import LockIcon from '@lucide/svelte/icons/lock';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import KeyboardIcon from '@lucide/svelte/icons/keyboard';
	import ShortcutSettings from './ShortcutSettings.svelte';
	import PulseSettings from './PulseSettings.svelte';
	import WebPageSettings from './WebPageSettings.svelte';
	import UpdateSettings from './UpdateSettings.svelte';
	import ConnectedAgentSettings from './ConnectedAgentSettings.svelte';
	import PlugIcon from '@lucide/svelte/icons/plug';
	import RefreshIcon from '@lucide/svelte/icons/refresh-cw';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import ActivityIcon from '@lucide/svelte/icons/activity';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import { reduceMotion } from '#lib/motion.js';
	import PaletteIcon from '@lucide/svelte/icons/palette';
	import { appearance, applyAppearance, BACKDROPS, type Backdrop } from '#lib/appearance.svelte.js';
	import SafetySettings from '#lib/components/SafetySettings.svelte';
	import { ENGINES } from '#lib/components/modal/search.js';

	let {
		wanted = '',
		cell = '',
		onleave
	}: {
		/** La section ouverte d'abord (?section=securite, « Noted » → memoire). */
		wanted?: string;
		/** La case de Safety visée par une carte d'accord (?cell=untrusted.write). */
		cell?: string;
		/** On part vers une autre page (Components) : le modal se ferme. */
		onleave?: () => void;
	} = $props();

	const SECTIONS = [
		['models', 'Models', CpuIcon],
		['safety', 'Safety', ShieldCheckIcon],
		['connected', 'Connected agents', PlugIcon],
		['limits', 'Limits', GaugeIcon],
		['memory', 'Memory', BrainIcon],
		['web', 'Web search', GlobeIcon],
		['webpages', 'Web pages', AppWindowIcon],
		['audit', 'Audit log', ScrollTextIcon],
		['privacy', 'Privacy', LockIcon],
		['interface', 'Appearance', PaletteIcon],
		['pulse', 'Pulse', ActivityIcon],
		['shortcuts', 'Shortcuts', KeyboardIcon],
		['updates', 'Updates', RefreshIcon],
		['about', 'About', InfoIcon]
	] as const;
	type Section = (typeof SECTIONS)[number][0];
	// Lues une fois, à l'ouverture (le modal recrée la page à chaque fois).
	const depart = untrack(() => SECTIONS.find(([id]) => id === wanted)?.[0]);
	let section: Section = $state(depart ?? 'models');
	const targetCell = untrack(() => cell);
	let settings = $state<Settings | null>(null);
	let version = $state('');
	let error = $state('');
	let message = $state('');
	let busy = $state(false);

	// Le formulaire, recopié des réglages à chaque chargement.
	let prefs: ModelPreferences = $state({ prefer: 'local', local: true, private_local: true });
	// Réglage d'affichage : appliqué et enregistré dès le clic.
	let reducedMotion = $state(false);

	// Combien de temps on garde les conversations : appliqué dès le clic.
	const DURATIONS = [
		[30, '30 days', 'The default. Older requests, replies and tool results are erased.'],
		[365, 'One year', 'Enough to find a conversation from last season.'],
		[0, 'Always', 'Nothing is erased. Kept on this computer only.']
	] as const;
	async function keepConversations(days: number) {
		error = '';
		message = '';
		try {
			settings = await core.setSettings({ history: { keep_days: days } });
			message = days ? `Conversations are kept ${days} days.` : 'Conversations are kept.';
		} catch (e) {
			error = String(e);
		}
	}

	// Le moteur de recherche des agents : appliqué dès le choix. L'adresse
	// SearXNG s'enregistre avec son bouton.
	// Remise à l'adresse enregistrée seulement quand celle-ci change : un
	// autre réglage ne vide pas ce qui est en train d'être tapé.
	let searxng = $state('');
	let savedSearxng: string | undefined;
	$effect(() => {
		const saved = settings?.web?.searxng;
		if (saved !== undefined && saved !== savedSearxng) {
			savedSearxng = saved;
			searxng = saved;
		}
	});
	async function setWeb(change: Partial<WebSearchPreferences>, said: string) {
		if (!settings) return;
		error = '';
		message = '';
		try {
			settings = await core.setSettings({ web: { ...settings.web, ...change } });
			message = said;
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	async function toggleMotion() {
		const wanted = !reducedMotion;
		reducedMotion = wanted;
		reduceMotion(wanted);
		error = '';
		try {
			const s = await core.setInterface({ reduce_motion: wanted });
			settings = s;
		} catch (e) {
			error = String(e);
		}
	}

	const THEMES = [
		['dark', 'Dark', 'Easy on the eyes'],
		['light', 'Light', 'For bright rooms'],
		['auto', 'By the hour', 'Light from 7:00 to 19:00']
	] as const;
	/** Seen at once; the core keeps it. */
	async function look(change: Partial<InterfacePreferences>) {
		error = '';
		applyAppearance({ ...(settings?.interface as InterfacePreferences), ...$state.snapshot(lookNow()), ...change });
		try {
			settings = await core.setInterface(change);
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
			applyAppearance(settings?.interface);
		}
	}
	const lookNow = () => ({ theme: appearance.theme, accent: appearance.accent, backdrop: appearance.backdrop });

	/** Super+V: what is copied is kept, in memory only. */
	const clipboardOn = $derived(!settings?.interface?.clipboard_off);
	async function toggleClipboard() {
		error = '';
		try {
			settings = await core.setInterface({ clipboard_off: clipboardOn });
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	// La taille de l'interface : appliquée dès le clic par le shell (null :
	// automatique, d'après l'écran).
	const SIZES = [100, 125, 150, 175, 200, 250, 300];
	let size = $state<number | null>(null);
	async function chooseSize(t: number | null) {
		size = t;
		error = '';
		try {
			settings = await core.setInterface({ scale: t });
		} catch (e) {
			error = String(e).replace(/^Error: /, '');
		}
	}

	// Le moteur des recherches Web (Super+T) : appliqué dès le clic.
	let engine = $state<InterfacePreferences['web_search']>('duckduckgo');
	async function chooseEngine(m: InterfacePreferences['web_search']) {
		engine = m;
		error = '';
		try {
			settings = await core.setInterface({ web_search: m });
		} catch (e) {
			error = String(e);
		}
	}
	let provider = $state('');
	let model = $state('');
	// Un modèle hors du catalogue, saisi à la main (nom exact chez le fournisseur).
	let other = $state(false);
	let apiKey = $state('');

	const providers: CloudProvider[] = $derived(settings?.cloud?.providers ?? []);
	const chosen = $derived(providers.find((p) => p.id === provider));
	const modelNote = $derived(chosen?.models.find((m) => m.id === model)?.note ?? '');
	const cloud = $derived(settings?.cloud ?? null);
	const ready = $derived(!!cloud?.ready);
	// The custom provider: where it is, what it costs (per million tokens)
	// and how much its model can read.
	let address = $state('');
	let priceIn = $state(0);
	let priceOut = $state(0);
	let contextWindow = $state(0);
	const endpoint = $derived({
		url: address.trim(),
		price_in: Math.max(0, Math.round((priceIn || 0) * 1_000_000)),
		price_out: Math.max(0, Math.round((priceOut || 0) * 1_000_000)),
		context_window: Math.max(0, Math.round(contextWindow || 0))
	});
	/** What a key is given for: the scheme and host of an address. */
	const origin = (url: string) => /^[a-z]+:\/\/[^/]*/i.exec(url.trim())?.[0].toLowerCase() ?? '';
	const savedHint = (id: string) => cloud?.keys.find((k) => k.provider === id)?.hint;
	// A key doesn't follow the custom provider to another address.
	const usableHint = $derived(
		chosen?.custom && origin(address) !== origin(cloud?.endpoint?.url ?? '') ? undefined : savedHint(provider)
	);
	const complete = $derived(!chosen || (model.trim() !== '' && (!chosen.custom || address.trim() !== '')));

	// Settings › Limits : les garde-fous de chaque réponse d'agent.
	let limits: Limits = $state({ steps_per_reply: 30, minutes_per_reply: 15, cloud_cents_per_day: 200, threads_at_once: 8 });
	/** Le plafond du nuage, en euros dans le champ (centimes dans le cœur). */
	let euros = $state(2);
	const LIMIT_FIELDS = [
		['steps_per_reply', 'Steps per reply', 'Model calls an agent makes for one reply. At the limit it pauses, and you can let it continue.', ''],
		['minutes_per_reply', 'Minutes per reply', 'How long one reply can keep an agent working.', 'min'],
		['threads_at_once', 'Threads at once', 'Threads working at the same time. Hubio waits or hands new work to an existing thread.', '']
	] as const;
	async function saveLimits(l: Limits) {
		error = '';
		message = '';
		try {
			fillIn(await core.setSettings({ limits: l }));
			message = 'Limits saved.';
		} catch (e) {
			error = String(e);
		}
	}
	const limitsChanged = $derived(
		!!settings &&
			(JSON.stringify({ ...limits, cloud_cents_per_day: Math.round(euros * 100) }) !== JSON.stringify(settings.limits))
	);

	// Le journal d'audit : lu quand on ouvre sa section.
	let audit: AuditEntry[] = $state([]);
	// Chercher dans tout le journal, et dans ce qu'on a ouvert (la ligne de
	// temps du cœur) ; sans rien taper, les 100 dernières entrées.
	let auditSearch = $state('');
	$effect(() => {
		if (section !== 'audit') return;
		const q = auditSearch.trim();
		if (!q) {
			core.auditTail(100).then((a) => (audit = [...a].reverse()), (e) => (error = String(e)));
			return;
		}
		const timer = setTimeout(() => {
			core.osTimeline({ query: q, limit: 200 }).then(
				(t) => {
					if (auditSearch.trim() !== q) return;
					// Une ouverture n'a pas de numéro d'audit : un numéro négatif, à elle.
					audit = t.moments
						.map((m) => ({ seq: m.seq ?? -m.id, ts_ms: m.ts_ms, actor: m.actor, event: m.event, prev: '', hash: '' }))
						.reverse();
				},
				(e) => (error = String(e))
			);
		}, 200);
		return () => clearTimeout(timer);
	});

	// Settings › Memory : ce que Hubio sait de vous (memory.rs du cœur).
	let memories = $state<Memories | null>(null);
	let newItem = $state('');
	let edition = $state<{ id: string; text: string } | null>(null);
	let forgetAll = $state(false);
	$effect(() => {
		if (section !== 'memory') return;
		core.listMemories().then((m) => (memories = m), (e) => (error = String(e)));
	});
	async function memory(action: () => Promise<Memories>, done = '') {
		error = '';
		message = '';
		try {
			memories = await action();
			message = done;
		} catch (e) {
			error = String(e);
		}
	}
	const memorySetting = (s: Partial<MemorySettings>) => memory(() => core.setMemorySettings(s));
	const WRITING = [
		['explicit', 'When it is clear', 'Hubio remembers what you tell it that will still matter. You see “Noted” under its reply and can undo it.'],
		['ask', 'Ask me each time', 'Each memory waits for your approval.']
	] as const;
	const RECALL = [
		['confirmed', 'Only what I confirmed', 'What you wrote or confirmed here.'],
		['user', 'What I told Hubio myself', 'Plus what you confirmed. Not what Hubio learned while reading your files or a thread’s work. The default.'],
		['all', 'Everything it remembers', 'Private memories included: they make the request private, so with “Keep private tasks on this machine” it stays local or asks before going to the cloud. Never what came from untrusted content.'],
		['off', 'Nothing', 'Hubio looks in its memory only when it needs to.']
	] as const;
	const ORIGIN: Record<Memory['origin'], string> = {
		user: 'Written by you',
		chat: 'Remembered while you talked',
		wake: 'Remembered after a thread'
	};

	function fillIn(s: Settings) {
		settings = s;
		if (s.limits) {
			limits = { ...s.limits };
			euros = s.limits.cloud_cents_per_day / 100;
		}
		prefs = { ...s.models };
		reducedMotion = s.interface?.reduce_motion ?? false;
		size = s.interface?.scale ?? null;
		engine = s.interface?.web_search ?? 'duckduckgo';
		provider = s.cloud?.provider ?? '';
		model = s.cloud?.model ?? '';
		const p = s.cloud?.providers.find((f) => f.id === s.cloud?.provider);
		other = !!p && model !== '' && !p.models.some((m) => m.id === model);
		apiKey = '';
		fillEndpoint(s.cloud);
	}

	function fillEndpoint(c: Settings['cloud']) {
		address = c?.endpoint?.url ?? '';
		priceIn = (c?.endpoint?.price_in ?? 0) / 1_000_000;
		priceOut = (c?.endpoint?.price_out ?? 0) / 1_000_000;
		contextWindow = c?.endpoint?.context_window ?? 0;
	}

	// Settings › Safety change aussi « Keep private tasks on this machine » :
	// relu en revenant sur Models, pour ne pas renvoyer une valeur périmée.
	$effect(() => {
		if (section !== 'models' || !settings) return;
		core.getSettings().then((s) => (prefs = { ...s.models }), () => {});
	});

	async function load() {
		try {
			fillIn(await core.getSettings());
			version = (await core.ping()).version;
		} catch (e) {
			error = String(e);
		}
	}

	function chooseProvider(id: string) {
		provider = id;
		const p = providers.find((f) => f.id === id);
		// Back to the provider in use: its model, not the default one.
		model = id !== '' && id === cloud?.provider ? cloud.model : (p?.default_model ?? '');
		other = !!p && !p.custom && !p.models.some((m) => m.id === model);
		fillEndpoint(cloud);
		// Une clé collée pour un autre fournisseur ne le suit pas.
		apiKey = '';
	}

	// Le formulaire du nuage diffère-t-il de ce qui est enregistré ?
	const cloudChanged = $derived(
		apiKey.trim() !== '' ||
			provider !== (cloud?.provider ?? '') ||
			model.trim() !== (cloud?.model ?? '') ||
			(!!chosen?.custom &&
				(endpoint.url !== (cloud?.endpoint?.url ?? '') ||
					endpoint.price_in !== (cloud?.endpoint?.price_in ?? 0) ||
					endpoint.price_out !== (cloud?.endpoint?.price_out ?? 0) ||
					endpoint.context_window !== (cloud?.endpoint?.context_window ?? 0)))
	);
	const providerName = (id: string) => providers.find((p) => p.id === id)?.name ?? id;

	async function save() {
		busy = true;
		error = '';
		message = '';
		try {
			const change: Parameters<typeof core.setSettings>[0] = { models: prefs };
			if (cloudChanged && settings?.cloud) {
				change.cloud = { provider: provider, model: model.trim() };
				if (chosen?.custom) change.cloud.endpoint = endpoint;
				if (apiKey.trim() !== '') change.cloud.api_key = apiKey.trim();
			}
			fillIn(await core.setSettings(change));
			message = 'Settings saved.';
		} catch (e) {
			error = String(e);
		} finally {
			// La clé ne reste pas dans la page, même après une erreur.
			apiKey = '';
			busy = false;
		}
	}

	// Tester ce qui est à l'écran : enregistrer d'abord si le formulaire a
	// changé (sinon on testerait l'ancien fournisseur).
	async function test() {
		if (cloudChanged) {
			await save();
			if (error) return;
		}
		busy = true;
		error = '';
		message = '';
		try {
			const r = await core.testCloud();
			message = `${providerName(cloud?.provider ?? '')} (${r.model}) replied: it works.`;
		} catch (e) {
			error = String(e);
		} finally {
			busy = false;
		}
	}

	async function forget(id: string) {
		busy = true;
		error = '';
		message = '';
		try {
			fillIn(
				await core.setSettings({
					cloud: { provider: id, model: id === cloud?.provider ? cloud.model : '', forget_key: true }
				})
			);
			message = `${providerName(id)}: key forgotten.`;
		} catch (e) {
			error = String(e);
		} finally {
			busy = false;
		}
	}

	onMount(load);
</script>

<div class="settings">
	<div class="hb-body side-left">
		<nav class="hb-side">
			{#each SECTIONS as [id, title, Icon] (id)}
				<button class={['hb-row', section === id && 'active']} onclick={() => (section = id)}>
					<Icon class="size-4" color={section === id ? ink.text : ink.muted} />
					<span class="hb-row-title">{title}</span>
				</button>
			{/each}
			<!-- Les apps, agents et services se gèrent sur leur propre page. -->
			<a class="hb-row" href={resolve('/components')} onclick={() => onleave?.()}>
				<BlocksIcon class="size-4" color={ink.muted} />
				<span class="hb-row-title">Components</span>
			</a>
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if error}<p class="hb-error">{error}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if section === 'models'}
					<header>
						<h1 class="hb-title">Models</h1>
						<p class="hb-text">
							Where your agents think: on your machine, or with a cloud provider.
						</p>
					</header>

					{#if settings}
						<!-- Où tournent les modèles -->
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">Preference</h2>
							<div class="grid gap-2 sm:grid-cols-2">
								<button
									type="button"
									class={['tile', prefs.prefer === 'local' && 'checked']}
									aria-pressed={prefs.prefer === 'local'}
									disabled={!prefs.local}
									onclick={() => (prefs.prefer = 'local')}
								>
									<CpuIcon class="size-4 flex-none" color={ink.accent} />
									<span class="min-w-0 flex-1">
										<span class="tile-title">On this machine</span>
										<span class="hb-hint block">Nothing leaves. Slower on a plain CPU.</span>
									</span>
									<span class="case">
										{#if prefs.prefer === 'local'}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
								<button
									type="button"
									class={['tile', prefs.prefer === 'cloud' && 'checked']}
									aria-pressed={prefs.prefer === 'cloud'}
									onclick={() => (prefs.prefer = 'cloud')}
								>
									<CloudIcon class="size-4 flex-none" color={ink.accent} />
									<span class="min-w-0 flex-1">
										<span class="tile-title">In the cloud</span>
										<span class="hb-hint block">Faster and more capable, when allowed.</span>
									</span>
									<span class="case">
										{#if prefs.prefer === 'cloud'}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							</div>
							<button
								type="button"
								class={['tile', prefs.local && 'checked']}
								aria-pressed={prefs.local}
								onclick={() => {
									prefs.local = !prefs.local;
									// Sans modèle local, seul le nuage peut répondre.
									if (!prefs.local) prefs.prefer = 'cloud';
								}}
							>
								<span class="min-w-0 flex-1">
									<span class="tile-title">A local model is installed</span>
									<span class="hb-hint block">
										Without one, a private task waits for you to lift the label before calling a model.
									</span>
								</span>
								<span class="case">
									{#if prefs.local}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
							{#if prefs.prefer === 'cloud' && !ready}
								<p class="hb-hint">
									No provider is ready yet: pick one and enter its key below, otherwise everything
									stays on your machine.
								</p>
							{/if}
							<button
								type="button"
								class={['tile', prefs.private_local && 'checked']}
								aria-pressed={prefs.private_local}
								onclick={() => (prefs.private_local = !prefs.private_local)}
							>
								<ShieldCheckIcon class="size-4 flex-none" color={ink.ok} />
								<span class="min-w-0 flex-1">
									<span class="tile-title">Keep private tasks on this machine</span>
									<span class="hb-hint block">
										{#if prefs.private_local}
											Anything that touches your personal files (a “private” task) stays on your
											machine, whatever you choose above.
										{:else}
											Private tasks follow your preference: your files' content can be sent to the
											cloud provider.
										{/if}
									</span>
								</span>
								<span class="case">
									{#if prefs.private_local}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						</section>

						<hr class="hb-separator" />

						<!-- Le fournisseur dans le nuage -->
						<section class="flex flex-col gap-4">
							<div class="flex items-center gap-2">
								<h2 class="hb-label flex-1">Cloud provider</h2>
								{#if ready}
									<span class="hb-chip">Ready</span>
								{:else if cloud}
									<span class="hb-chip">Not set up</span>
								{/if}
							</div>

							{#if !cloud}
								<p class="hb-hint">
									The model service isn't responding{settings.cloud_error ? ` (${settings.cloud_error})` : ''}.
								</p>
							{:else}
								<div class="grid gap-4 sm:grid-cols-2">
									<div class="hb-field">
										<label class="hb-label" for="provider">Provider</label>
										<select
											id="provider"
											class="hb-input"
											value={provider}
											onchange={(e) => chooseProvider(e.currentTarget.value)}
										>
											<option value="">None</option>
											{#each providers as p (p.id)}
												<option value={p.id}>{p.name}{savedHint(p.id) ? ' · key saved' : ''}</option>
											{/each}
										</select>
									</div>
									{#if chosen?.custom}
										<div class="hb-field">
											<label class="hb-label" for="custom-model">Exact model name</label>
											<input
												id="custom-model"
												class="hb-input hb-mono"
												autocomplete="off"
												spellcheck="false"
												bind:value={model}
												placeholder="deepseek-chat"
											/>
										</div>
									{:else if chosen}
										<div class="hb-field">
											<label class="hb-label" for="model">Model</label>
											<select
												id="model"
												class="hb-input"
												value={other ? '__other__' : model}
												onchange={(e) => {
													const v = e.currentTarget.value;
													other = v === '__other__';
													model = other ? '' : v;
												}}
											>
												{#each chosen.models as m (m.id)}
													<option value={m.id}>{m.name}</option>
												{/each}
												<option value="__other__">Other…</option>
											</select>
										</div>
									{/if}
								</div>
								{#if chosen}
									{#if chosen.custom}
										<div class="hb-field">
											<label class="hb-label" for="address">Address</label>
											<input
												id="address"
												class="hb-input hb-mono"
												autocomplete="off"
												spellcheck="false"
												bind:value={address}
												placeholder="https://api.example.com/v1"
											/>
											<p class="hb-hint">
												The base address the service gives for OpenAI clients. HTTPS, or http:// on this
												machine only.
											</p>
										</div>
										<div class="grid gap-4 sm:grid-cols-3">
											<div class="hb-field">
												<label class="hb-label" for="price-in">Price in ($ per million)</label>
												<input id="price-in" class="hb-input" type="number" min="0" step="any" bind:value={priceIn} />
											</div>
											<div class="hb-field">
												<label class="hb-label" for="price-out">Price out ($ per million)</label>
												<input id="price-out" class="hb-input" type="number" min="0" step="any" bind:value={priceOut} />
											</div>
											<div class="hb-field">
												<label class="hb-label" for="window">Context (tokens)</label>
												<input id="window" class="hb-input" type="number" min="0" step="1000" bind:value={contextWindow} />
											</div>
										</div>
										<p class="hb-hint -mt-2">
											{#if endpoint.price_in === 0 && endpoint.price_out === 0}
												With no price, what this service costs doesn't count toward your daily limit
												(Settings › Limits).
											{:else}
												The price counts toward your daily limit (Settings › Limits).
											{/if}
											{#if endpoint.context_window === 0}Context 0 means 32,000 tokens.{/if}
										</p>
									{:else if other}
										<div class="hb-field">
											<label class="hb-label" for="other-model">Exact model name</label>
											<input
												id="other-model"
												class="hb-input hb-mono"
												autocomplete="off"
												spellcheck="false"
												bind:value={model}
												placeholder={chosen.default_model}
											/>
										</div>
									{:else if modelNote}<p class="hb-hint -mt-2">{modelNote}</p>{/if}
									<div class="hb-field">
										<label class="hb-label" for="key">API key{chosen.custom ? ' (if the service needs one)' : ''}</label>
										<input
											id="key"
											class="hb-input hb-mono"
											type="password"
											autocomplete="off"
											spellcheck="false"
											bind:value={apiKey}
											placeholder={usableHint
												? `Key saved ${usableHint} (paste a key to replace it)`
												: 'Paste your key here'}
										/>
										<p class="hb-hint flex items-start gap-1.5">
											<KeyRoundIcon class="mt-0.5 size-3.5 flex-none" color={ink.muted} />
											<span>
												{#if chosen.key_url}Create it at <span class="hb-mono">{chosen.key_url}</span>.{/if} Only the model service
												keeps it, on this disk, readable by it alone; neither agents nor this page can
												read it back.
											</span>
										</p>
									</div>
									<p class="hb-hint">{chosen.note}</p>
								{/if}
								{#if cloud.keys.length > 0}
									<div class="flex flex-col gap-2">
										<h3 class="hb-label">Your keys</h3>
										{#each cloud.keys as k (k.provider)}
											<div class="flex items-center gap-2">
												<KeyRoundIcon class="size-3.5 flex-none" color={ink.muted} />
												<span class="min-w-0 flex-1 text-sm">{providerName(k.provider)} <span class="hb-hint hb-mono">{k.hint}</span></span>
												{#if k.provider === cloud.provider}<span class="hb-chip">In use</span>{/if}
												<button
													class="hb-btn quiet"
													aria-label={`Forget the ${providerName(k.provider)} key`}
													onclick={() => forget(k.provider)}
													disabled={busy}>Forget</button
												>
											</div>
										{/each}
									</div>
								{/if}
								{#if cloud.configured.length > 0}
									<p class="hb-hint">
										Also set up by the administrator: {cloud.configured.join(', ')}.
									</p>
								{/if}
							{/if}
						</section>

						<div class="flex flex-wrap gap-2">
							<button class="hb-btn primary" onclick={save} disabled={busy || !complete}>Save</button>
							{#if chosen && (usableHint || apiKey.trim() !== '' || (chosen.custom && complete))}
								<button class="hb-btn" onclick={test} disabled={busy || !complete}>
									{cloudChanged ? 'Save and test' : 'Test'}
								</button>
							{/if}
						</div>
						{#if !settings.saved}
							<p class="hb-hint">
								The core has no state folder: the preference will be lost when it restarts.
							</p>
						{/if}
					{:else if !error}
						<p class="hb-hint">Loading…</p>
					{/if}
				{:else if section === 'safety'}
					<SafetySettings focus={targetCell} />
				{:else if section === 'limits'}
					<header>
						<h1 class="hb-title">Limits</h1>
						<p class="hb-text">
							Safeguards for every reply of Hubio and its threads. 0 means no limit.
						</p>
					</header>
					<section class="flex flex-col gap-4">
						{#each LIMIT_FIELDS as [apiKey, title, help, unite] (apiKey)}
							<div class="hb-field">
								<label class="hb-label" for={apiKey}>{title}</label>
								<div class="flex items-center gap-2">
									<input id={apiKey} class="hb-input limit" type="number" min="0" step="1" bind:value={limits[apiKey]} />
									{#if unite}<span class="hb-hint">{unite}</span>{/if}
								</div>
								<p class="hb-hint">{help}</p>
							</div>
						{/each}
						<div class="hb-field">
							<label class="hb-label" for="cloud-day">Cloud spend per day</label>
							<div class="flex items-center gap-2">
								<input id="cloud-day" class="hb-input limit" type="number" min="0" step="0.5" bind:value={euros} />
								<span class="hb-hint">€</span>
							</div>
							<p class="hb-hint">
								Only counts with a paid provider. Past it, your local model answers if it can; otherwise
								agents wait until tomorrow.
							</p>
						</div>
						<div class="flex gap-2">
							<button
								class="hb-btn primary"
								disabled={!limitsChanged}
								onclick={() => saveLimits({ ...limits, cloud_cents_per_day: Math.max(0, Math.round(euros * 100)) })}
								>Save</button
							>
							{#if settings?.limits_default}
								<button class="hb-btn" onclick={() => saveLimits({ ...settings!.limits_default })}>
									Reset to defaults
								</button>
							{/if}
						</div>
					</section>
				{:else if section === 'audit'}
					<header>
						<h1 class="hb-title">Audit log</h1>
						<p class="hb-text">
							What every agent did, for your security: each request, decision and action, in order. Each
							line carries the hash of the one before, so a changed or removed line shows.
						</p>
					</header>
					<input
						class="hb-input"
						type="search"
						placeholder="Search the whole log: an agent, a tool, a file, a hub…"
						aria-label="Search the audit log"
						bind:value={auditSearch}
					/>
					{#if auditSearch.trim()}
						<Audit entries={audit} title="Matching entries" hint="Up to 200, oldest first. Also what you opened (apps, hubs)." />
					{:else}
						<Audit entries={audit} title="Latest entries" hint="The 100 most recent, newest first. Each thread also shows what its agent did." />
					{/if}
				{:else if section === 'memory'}
					<header>
						<h1 class="hb-title">Memory</h1>
						<p class="hb-text">
							What Hubio remembers about you from one conversation to the next. Kept on this computer,
							for as long as you don't forget it.
						</p>
					</header>
					{#if memories?.unavailable}
						<p class="hb-text">
							Memory is unavailable: its database could not be opened ({memories.unavailable}). Hubio neither
							remembers nor recalls anything until it can.
						</p>
					{:else if memories}
						{@const s = memories.settings}
						<section class="flex flex-col gap-3">
							<button
								type="button"
								class={['tile', s.enabled && 'checked']}
								aria-pressed={s.enabled}
								onclick={() => memorySetting({ enabled: !s.enabled })}
							>
								<span class="min-w-0 flex-1">
									<span class="tile-title">Let Hubio remember</span>
									<span class="hb-hint block">Off: Hubio neither remembers nor recalls anything. Nothing is erased.</span>
								</span>
								<span class="case">
									{#if s.enabled}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When Hubio remembers</h2>
							{#each WRITING as [id, title, help] (id)}
								{@const checked = s.write === id}
								<button
									type="button"
									class={['tile', checked && 'checked']}
									aria-pressed={checked}
									disabled={!s.enabled}
									onclick={() => memorySetting({ write: id })}
								>
									<span class="min-w-0 flex-1">
										<span class="tile-title">{title}</span>
										<span class="hb-hint block">{help}</span>
									</span>
									<span class="case">
										{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">What Hubio recalls at the start of each request</h2>
							{#each RECALL as [id, title, help] (id)}
								{@const checked = s.recall === id}
								<button
									type="button"
									class={['tile', checked && 'checked']}
									aria-pressed={checked}
									disabled={!s.enabled}
									onclick={() => memorySetting({ recall: id })}
								>
									<span class="min-w-0 flex-1">
										<span class="tile-title">{title}</span>
										<span class="hb-hint block">{help}</span>
									</span>
									<span class="case">
										{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">What Hubio remembers ({memories.memories.length})</h2>
							<form
								class="flex gap-2"
								onsubmit={(e) => {
									e.preventDefault();
									const t = newItem.trim();
									if (!t) return;
									memory(() => core.saveMemory(t), 'Remembered.').then(() => (newItem = ''));
								}}
							>
								<input class="hb-input flex-1" placeholder="Something Hubio should know about you" bind:value={newItem} maxlength="400" />
								<button type="submit" class="hb-btn primary" disabled={!newItem.trim()}>Add</button>
							</form>
							{#each memories.memories as m (m.id)}
								<div class="memory">
									{#if edition?.id === m.id}
										<form
											class="flex gap-2"
											onsubmit={(e) => {
												e.preventDefault();
												const t = edition?.text.trim();
												if (t && t !== m.text) memory(() => core.saveMemory(t, m.id, m.kind), 'Saved.').then(() => (edition = null));
											}}
										>
											<input class="hb-input flex-1" bind:value={edition.text} maxlength="400" />
											<button type="submit" class="hb-btn primary" disabled={!edition.text.trim() || edition.text.trim() === m.text}>Save</button>
											<button type="button" class="hb-btn quiet" onclick={() => (edition = null)}>Cancel</button>
										</form>
									{:else}
										<p class="memory-text">{m.text}</p>
										<p class="hb-hint">
											{m.kind === 'preference' ? 'Preference' : 'Fact'}{m.hub ? ` · hub ${m.hub}` : ''} · {ORIGIN[m.origin]}
											{#if m.labels.private} · Private{/if}
											{#if m.labels.untrusted} · From untrusted content{/if}
											{#if m.confirmed} · Confirmed{/if}
											· {m.recalled ? 'Recalled' : 'Not recalled'}
										</p>
										<div class="flex gap-2">
											<button type="button" class="hb-btn quiet" onclick={() => (edition = { id: m.id, text: m.text })}>Edit</button>
											{#if !m.confirmed && !m.labels.untrusted}
												<button
													type="button"
													class="hb-btn quiet"
													title={m.labels.private ? 'Recalled from now on: it makes each request private' : undefined}
													onclick={() => memory(() => core.confirmMemory(m.id), 'Confirmed.')}>Confirm</button
												>
											{/if}
											<button type="button" class="hb-btn quiet" onclick={() => memory(() => core.deleteMemory(m.id), 'Forgotten.')}>Forget</button>
										</div>
									{/if}
								</div>
							{:else}
								<p class="hb-hint">Nothing yet. Tell Hubio something about you, or add it here.</p>
							{/each}
							<p class="hb-hint">
								Forget erases the memory for good; the conversation it came from stays as it is. Editing a memory
								makes it yours: it no longer carries the labels of what Hubio had read. Confirming a private memory
								has it recalled, which makes each request private.
							</p>
							{#if memories.set_aside.length}
								<h2 class="hb-label">Set aside by Hubio ({memories.set_aside.length})</h2>
								{#each memories.set_aside as m (m.id)}
									<div class="memory">
										<p class="memory-text">{m.text}</p>
										<p class="hb-hint">
											Hubio forgot it; it can still be undone{m.labels.untrusted ? ' · From untrusted content' : ''}
										</p>
										<div class="flex gap-2">
											{#if !m.labels.untrusted}
												<button type="button" class="hb-btn quiet" onclick={() => memory(() => core.confirmMemory(m.id), 'Restored.')}>Restore</button>
											{/if}
											<button type="button" class="hb-btn quiet" onclick={() => memory(() => core.deleteMemory(m.id), 'Forgotten.')}>Forget for good</button>
										</div>
									</div>
								{/each}
							{/if}
							{#if memories.memories.length || memories.set_aside.length}
								<div class="flex gap-2">
									{#if forgetAll}
										<button type="button" class="hb-btn primary" onclick={() => memory(() => core.clearMemories(), 'Everything was forgotten.').then(() => (forgetAll = false))}>Forget everything</button>
										<button type="button" class="hb-btn quiet" onclick={() => (forgetAll = false)}>Keep</button>
									{:else}
										<button type="button" class="hb-btn quiet" onclick={() => (forgetAll = true)}>Forget everything…</button>
									{/if}
								</div>
							{/if}
						</section>
					{/if}
				{:else if section === 'web'}
					<header>
						<h1 class="hb-title">Web search</h1>
						<p class="hb-text">
							Which engine you search with, and which one Hubio and its threads use. They search without
							an account or an API key, and read the pages they find. What they read is treated as
							untrusted, and a private task asks you before anything leaves this computer.
						</p>
					</header>
					{#if settings && !settings.web_available}
						<p class="hb-hint">The web service (hubio-webd) isn't running: agents can't search the Web on this computer.</p>
					{/if}
					{#if settings}
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When you search ({shortcutKey('web', '+')})</h2>
							{#each Object.entries(ENGINES) as [id, m] (id)}
								{@const checked = engine === id}
								<button
									type="button"
									class={['tile', checked && 'checked']}
									aria-pressed={checked}
									onclick={() => chooseEngine(id as InterfacePreferences['web_search'])}
								>
									<span class="min-w-0 flex-1">
										<span class="tile-title">{m.name}</span>
									</span>
									<span class="case">
										{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
							<p class="hb-hint">
								{shortcutKey('web', '+')} searches the Web with it, and so does “Search the Web” in {shortcutKey('search', '+')}. The results open over what
								you were doing.
							</p>
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When Hubio and its threads search</h2>
							{#each settings.web_engines as e (e.id)}
								{@const checked = settings.web.engine === e.id}
								{@const withoutAddress = e.id === 'searxng' && !settings.web.searxng}
								<button
									type="button"
									class={['tile', checked && 'checked']}
									aria-pressed={checked}
									disabled={withoutAddress}
									title={withoutAddress ? 'Set its address below first' : undefined}
									onclick={() => setWeb({ engine: e.id }, `Agents now search with ${e.name}.`)}
								>
									<span class="min-w-0 flex-1">
										<span class="tile-title">{e.name}</span>
										{#if e.note}<span class="hb-hint block">{e.note}</span>{/if}
									</span>
									<span class="case">
										{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When it fails</h2>
							<button
								type="button"
								class={['tile', settings.web.fallback && 'checked']}
								aria-pressed={settings.web.fallback}
								onclick={() =>
									setWeb(
										{ fallback: !settings!.web.fallback },
										settings!.web.fallback ? 'Only the chosen engine is used.' : 'Other engines are tried when it fails.'
									)}
							>
								<span class="min-w-0 flex-1">
									<span class="tile-title">Try the other engines</span>
									<span class="hb-hint block">
										Search engines sometimes block automated searches with a captcha. Then the next
										engine of the list is tried, and the thread says which ones failed.
									</span>
								</span>
								<span class="case">
									{#if settings.web.fallback}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">SearXNG</h2>
							<div class="hb-field">
								<label class="hb-label" for="searxng">Instance address (optional)</label>
								<input
									id="searxng"
									class="hb-input hb-mono"
									autocomplete="off"
									spellcheck="false"
									placeholder="https://searx.example.org/"
									bind:value={searxng}
								/>
							</div>
							<p class="hb-hint">
								Your own instance, or a public one that allows the JSON format. It can be on this
								computer or your local network.
							</p>
							<div class="flex gap-2">
								<button
									type="button"
									class="hb-btn"
									disabled={searxng.trim() === settings.web.searxng}
									onclick={() =>
										setWeb(
											searxng.trim()
												? { searxng: searxng.trim() }
												: { searxng: '', engine: settings!.web.engine === 'searxng' ? 'duckduckgo' : settings!.web.engine },
											searxng.trim() ? 'SearXNG address saved.' : 'SearXNG address removed.'
										)}>Save the address</button
								>
							</div>
						</section>
					{/if}
				{:else if section === 'privacy'}
					<header>
						<h1 class="hb-title">Privacy</h1>
						<p class="hb-text">
							What you say to Hubio and its threads, and what they answer, stays on this computer,
							readable only by Hubio, and searchable from {shortcutKey('search', '+')}.
						</p>
					</header>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Keep conversations</h2>
						{#each DURATIONS as [days, title, help] (days)}
							{@const checked = (settings?.history?.keep_days ?? 30) === days}
							<button
								type="button"
								class={['tile', checked && 'checked']}
								aria-pressed={checked}
								onclick={() => keepConversations(days)}
							>
								<span class="min-w-0 flex-1">
									<span class="tile-title">{title}</span>
									<span class="hb-hint block">{help}</span>
								</span>
								<span class="case">
									{#if checked}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						{/each}
						<p class="hb-hint">
							A shorter time erases older conversations right away. The audit log is kept apart.
						</p>
					</section>
				{:else if section === 'interface'}
					<header>
						<h1 class="hb-title">Appearance</h1>
						<p class="hb-text">How Hubio looks, how big it is and how it moves. Applied right away, in every app too.</p>
					</header>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Theme</h2>
						<div class="themes" role="group" aria-label="Theme">
							{#each THEMES as [id, name, hint] (id)}
								<button type="button" class={['theme', appearance.theme === id && 'checked']} aria-pressed={appearance.theme === id} onclick={() => look({ theme: id })}>
									<span class={['sample', id]} aria-hidden="true"><i></i><b></b><b></b></span>
									<span class="tile-title">{name}</span>
									<span class="hb-hint">{hint}</span>
								</button>
							{/each}
						</div>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Accent</h2>
						<div class="accents" role="group" aria-label="Accent colour">
							{#each Object.entries(accents) as [id, a] (id)}
								<button
									type="button"
									class={['accent', appearance.accent === id && 'checked']}
									aria-pressed={appearance.accent === id}
									aria-label={a.name}
									title={a.name}
									style:--c="rgb({a.dark.join(' ')})"
									onclick={() => look({ accent: id as AccentName })}
								>
									<span></span>
								</button>
							{/each}
							<span class="hb-hint">{accents[appearance.accent].name}</span>
						</div>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Backdrop</h2>
						<div class="backdrops" role="group" aria-label="Backdrop">
							{#each Object.entries(BACKDROPS) as [id, name] (id)}
								<button type="button" class={['backdrop', appearance.backdrop === id && 'checked']} aria-pressed={appearance.backdrop === id} onclick={() => look({ backdrop: id as Backdrop })}>
									<span class={['view', id]} aria-hidden="true"></span>
									{name}
								</button>
							{/each}
						</div>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Size</h2>
						<button
							type="button"
							class={['tile', size === null && 'checked']}
							aria-pressed={size === null}
							onclick={() => chooseSize(null)}
						>
							<span class="min-w-0 flex-1">
								<span class="tile-title">Automatic</span>
								<span class="hb-hint block">
									{#if settings?.interface?.auto_scale}
										Fits the screen: {settings.interface.auto_scale}% on this one.
									{:else}
										Fits the screen.
									{/if}
								</span>
							</span>
							<span class="case">
								{#if size === null}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
							</span>
						</button>
						<div class="sizes" role="group" aria-label="Interface size">
							{#each SIZES as t (t)}
								<button
									type="button"
									class={['size', size === t && 'checked']}
									aria-pressed={size === t}
									onclick={() => chooseSize(t)}
								>
									{t}%
								</button>
							{/each}
						</div>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Motion</h2>
						<button
							type="button"
							class={['tile', reducedMotion && 'checked']}
							aria-pressed={reducedMotion}
							onclick={toggleMotion}
						>
							<span class="min-w-0 flex-1">
								<span class="tile-title">Reduce animations</span>
								<span class="hb-hint block">
									Nothing slides or moves any more: only very short fades remain.
								</span>
							</span>
							<span class="case">
								{#if reducedMotion}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
							</span>
						</button>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Clipboard</h2>
						<button type="button" class={['tile', clipboardOn && 'checked']} aria-pressed={clipboardOn} onclick={toggleClipboard}>
							<span class="min-w-0 flex-1">
								<span class="tile-title">Keep what I copy</span>
								<span class="hb-hint block">
									{shortcutKey('clipboard', '+')} shows it, to paste again. In memory only: never written, never shown to an agent, gone when Hubio stops.
								</span>
							</span>
							<span class="case">
								{#if clipboardOn}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
							</span>
						</button>
					</section>
				{:else if section === 'webpages'}
					<header>
						<h1 class="hb-title">Web pages</h1>
						<p class="hb-text">
							The pages of your hubs' Web tabs. Keep a page (the pin at the top of the sidebar) and it
							stays in its hub, signed in, until you close it. The others are archived after a while,
							and wait in Closed pages.
						</p>
					</header>
					<WebPageSettings />
				{:else if section === 'connected'}
					<header>
						<h1 class="hb-title">Connected agents</h1>
						<p class="hb-text">
							Let an agent that runs elsewhere, like Claude, drive Hubio for you. It uses the same
							tools as Hubio's own agents, follows Settings › Safety, and its work shows up as a
							thread. What it reads goes to its provider.
						</p>
					</header>
					<ConnectedAgentSettings />
				{:else if section === 'updates'}
					<header>
						<h1 class="hb-title">Updates</h1>
						<p class="hb-text">
							Hubio downloads a new version next to the one that runs, and switches to it when you
							restart. The version before stays, in case you want it back.
						</p>
					</header>
					<UpdateSettings />
				{:else if section === 'pulse'}
					<header>
						<h1 class="hb-title">Pulse</h1>
						<p class="hb-text">
							The live centre of the top bar: what Hubio and the threads just did, what needs you,
							and what is playing or running. Point at it to open it.
						</p>
					</header>
					<PulseSettings />
				{:else if section === 'shortcuts'}
					<header>
						<h1 class="hb-title">Shortcuts</h1>
						<p class="hb-text">
							Hubio takes these before the app in front. The Ctrl ones also work in a VM or a window on
							Windows, which keeps the Windows key (Super) for itself.
						</p>
					</header>
					{#if settings}
						<ShortcutSettings {settings} onchange={(s) => (settings = s)} />
					{/if}
				{:else}
					<header>
						<h1 class="hb-title">About</h1>
						<p class="hb-text">Hubio, a system where the Web and agents are at home.</p>
					</header>
					<dl class="card">
						<dt>Core version</dt>
						<dd class="hb-mono">{version || '…'}</dd>
						<dt>License</dt>
						<dd>Apache-2.0</dd>
					</dl>
				{/if}
			</div>
		</main>
	</div>
</div>

<style>
	.settings {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.settings > .hb-body {
		height: 100%;
	}
	.hb-side {
		gap: 0.125rem;
		padding: 1rem 0.75rem;
	}
	/* The apps have a page of their own. */
	.hb-side a.hb-row {
		margin-top: 0.75rem;
	}
	.limit {
		width: 7rem;
	}
	.themes,
	.backdrops {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 0.625rem;
	}
	.theme,
	.backdrop {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		padding: 0.625rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
		transition: border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.theme:hover,
	.backdrop:hover {
		border-color: var(--hb-line-strong);
	}
	.theme.checked,
	.backdrop.checked {
		border-color: var(--hb-accent);
		box-shadow: var(--hb-focus-ring);
	}
	/* A page in small: its bar, two cards. The colours are the themes'
	   own, whichever is on. */
	.sample {
		position: relative;
		width: 100%;
		height: 4.5rem;
		margin-bottom: 0.5rem;
		border-radius: 0.5rem;
		border: 1px solid var(--hb-line);
		--paper: rgb(13 14 18);
		--card: rgb(38 40 49);
		background: var(--paper);
		background-origin: border-box;
		overflow: hidden;
	}
	.sample.light {
		--paper: rgb(245 245 248);
		--card: rgb(255 255 255);
	}
	.sample.auto {
		background: border-box linear-gradient(105deg, rgb(245 245 248) 50%, rgb(13 14 18) 50.5%);
		--card: rgb(130 134 160 / 0.4);
	}
	.sample i,
	.sample b {
		position: absolute;
		border-radius: 0.25rem;
	}
	.sample i {
		left: 0.5rem;
		top: 0.5rem;
		width: 34%;
		height: 0.375rem;
		background: var(--hb-accent);
	}
	.sample b {
		top: 1.375rem;
		bottom: 0.5rem;
		left: 0.5rem;
		width: calc(60% - 0.75rem);
		background: var(--card);
		border: 1px solid rgb(130 134 160 / 0.2);
	}
	.sample b + b {
		left: 60%;
		width: calc(40% - 0.5rem);
	}
	.accents {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.accent {
		width: 2rem;
		height: 2rem;
		padding: 0.25rem;
		border: 2px solid transparent;
		border-radius: 50%;
		background: none;
		cursor: pointer;
	}
	.accent span {
		display: block;
		width: 100%;
		height: 100%;
		border-radius: 50%;
		background: var(--c);
	}
	.accent.checked {
		border-color: var(--c);
	}
	.accents .hb-hint {
		margin-left: 0.25rem;
	}
	.backdrop .view {
		width: 100%;
		height: 3.75rem;
		margin-bottom: 0.5rem;
		border-radius: 0.5rem;
		border: 1px solid var(--hb-line);
		background-color: var(--hb-bg);
		background-origin: border-box;
	}
	.view.glow {
		background-image: radial-gradient(70% 90% at 30% -10%, rgb(var(--hb-accent-c) / 0.4), transparent);
	}
	.view.aurora {
		background-image:
			radial-gradient(50% 80% at 10% -10%, rgb(70 210 180 / 0.45), transparent),
			radial-gradient(60% 80% at 58% -20%, rgb(110 130 255 / 0.45), transparent),
			radial-gradient(50% 90% at 104% 10%, rgb(190 110 240 / 0.4), transparent);
	}
	.view.dusk {
		background-image:
			radial-gradient(70% 90% at 85% 115%, rgb(250 130 90 / 0.5), transparent),
			radial-gradient(70% 90% at 15% 118%, rgb(220 80 150 / 0.4), transparent);
	}
	.view.meadow {
		background-image:
			radial-gradient(70% 90% at 8% 112%, rgb(120 200 90 / 0.4), transparent),
			radial-gradient(60% 80% at 92% -10%, rgb(80 190 230 / 0.4), transparent);
	}
	.view.paper {
		background-image: linear-gradient(170deg, rgb(230 190 130 / 0.28), rgb(230 190 130 / 0.08));
	}
	.sizes {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
	}
	.size {
		padding: 0.375rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		cursor: pointer;
	}
	.size:hover {
		background: var(--hb-surface);
	}
	.size.checked {
		background: var(--hb-text);
		border-color: var(--hb-text);
		color: var(--hb-on-light);
	}
	header {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	/* Une tuile-bouton : sous Servo, une case non cochée ne se voit pas. */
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
	.tile:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.tile.checked {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tile-title {
		display: block;
		font-weight: 500;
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
	.memory {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.memory-text {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.card {
		display: grid;
		grid-template-columns: 10rem minmax(0, 1fr);
		font-size: var(--hb-text-sm);
	}
	.card dt,
	.card dd {
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.card dt {
		color: var(--hb-text-2);
	}
</style>
