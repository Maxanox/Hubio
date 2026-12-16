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
	import { ink } from '#lib/palette.js';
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
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import ActivityIcon from '@lucide/svelte/icons/activity';
	import { touche } from '#lib/raccourcis.svelte.js';
	import { reduireMouvement } from '#lib/mouvement.js';
	import SafetySettings from '#lib/components/SafetySettings.svelte';
	import { MOTEURS } from '#lib/components/modal/recherche.js';

	let {
		voulue = '',
		cell = '',
		onleave
	}: {
		/** La section ouverte d'abord (?section=securite, « Noted » → memoire). */
		voulue?: string;
		/** La case de Safety visée par une carte d'accord (?cell=untrusted.write). */
		cell?: string;
		/** On part vers une autre page (Components) : le modal se ferme. */
		onleave?: () => void;
	} = $props();

	const SECTIONS = [
		['modeles', 'Models', CpuIcon],
		['securite', 'Safety', ShieldCheckIcon],
		['limites', 'Limits', GaugeIcon],
		['memoire', 'Memory', BrainIcon],
		['web', 'Web search', GlobeIcon],
		['webpages', 'Web pages', AppWindowIcon],
		['audit', 'Audit log', ScrollTextIcon],
		['confidentialite', 'Privacy', LockIcon],
		['interface', 'Interface', SparklesIcon],
		['pulse', 'Pulse', ActivityIcon],
		['raccourcis', 'Shortcuts', KeyboardIcon],
		['apropos', 'About', InfoIcon]
	] as const;
	type Section = (typeof SECTIONS)[number][0];
	// Lues une fois, à l'ouverture (le modal recrée la page à chaque fois).
	const depart = untrack(() => SECTIONS.find(([id]) => id === voulue)?.[0]);
	let section: Section = $state(depart ?? 'modeles');
	const caseVisee = untrack(() => cell);
	let settings = $state<Settings | null>(null);
	let version = $state('');
	let erreur = $state('');
	let message = $state('');
	let occupe = $state(false);

	// Le formulaire, recopié des réglages à chaque chargement.
	let prefs: ModelPreferences = $state({ prefer: 'local', local: true, private_local: true });
	// Réglage d'affichage : appliqué et enregistré dès le clic.
	let mouvementReduit = $state(false);

	// Combien de temps on garde les conversations : appliqué dès le clic.
	const DUREES = [
		[30, '30 days', 'The default. Older requests, replies and tool results are erased.'],
		[365, 'One year', 'Enough to find a conversation from last season.'],
		[0, 'Always', 'Nothing is erased. Kept on this computer only.']
	] as const;
	async function garderConversations(jours: number) {
		erreur = '';
		message = '';
		try {
			settings = await core.setSettings({ history: { keep_days: jours } });
			message = jours ? `Conversations are kept ${jours} days.` : 'Conversations are kept.';
		} catch (e) {
			erreur = String(e);
		}
	}

	// Le moteur de recherche des agents : appliqué dès le choix. L'adresse
	// SearXNG s'enregistre avec son bouton.
	// Remise à l'adresse enregistrée seulement quand celle-ci change : un
	// autre réglage ne vide pas ce qui est en train d'être tapé.
	let searxng = $state('');
	let searxngEnregistre: string | undefined;
	$effect(() => {
		const enregistre = settings?.web?.searxng;
		if (enregistre !== undefined && enregistre !== searxngEnregistre) {
			searxngEnregistre = enregistre;
			searxng = enregistre;
		}
	});
	async function reglerWeb(change: Partial<WebSearchPreferences>, dit: string) {
		if (!settings) return;
		erreur = '';
		message = '';
		try {
			settings = await core.setSettings({ web: { ...settings.web, ...change } });
			message = dit;
		} catch (e) {
			erreur = String(e).replace(/^Error: /, '');
		}
	}

	async function basculerMouvement() {
		const voulu = !mouvementReduit;
		mouvementReduit = voulu;
		reduireMouvement(voulu);
		erreur = '';
		try {
			const s = await core.setInterface({ reduce_motion: voulu });
			settings = s;
		} catch (e) {
			erreur = String(e);
		}
	}

	// La taille de l'interface : appliquée dès le clic par le shell (null :
	// automatique, d'après l'écran).
	const TAILLES = [100, 125, 150, 175, 200, 250, 300];
	let taille = $state<number | null>(null);
	async function choisirTaille(t: number | null) {
		taille = t;
		erreur = '';
		try {
			settings = await core.setInterface({ scale: t });
		} catch (e) {
			erreur = String(e).replace(/^Error: /, '');
		}
	}

	// Le moteur des recherches Web (Super+T) : appliqué dès le clic.
	let moteur = $state<InterfacePreferences['web_search']>('duckduckgo');
	async function choisirMoteur(m: InterfacePreferences['web_search']) {
		moteur = m;
		erreur = '';
		try {
			settings = await core.setInterface({ web_search: m });
		} catch (e) {
			erreur = String(e);
		}
	}
	let fournisseur = $state('');
	let modele = $state('');
	// Un modèle hors du catalogue, saisi à la main (nom exact chez le fournisseur).
	let autre = $state(false);
	let cle = $state('');

	const fournisseurs: CloudProvider[] = $derived(settings?.cloud?.providers ?? []);
	const choisi = $derived(fournisseurs.find((p) => p.id === fournisseur));
	const noteModele = $derived(choisi?.models.find((m) => m.id === modele)?.note ?? '');
	const cloud = $derived(settings?.cloud ?? null);
	const pret = $derived(!!cloud && cloud.provider !== '' && cloud.key_set);

	// Settings › Limits : les garde-fous de chaque réponse d'agent.
	let limites: Limits = $state({ steps_per_reply: 30, minutes_per_reply: 15, cloud_cents_per_day: 200, threads_at_once: 8 });
	/** Le plafond du nuage, en euros dans le champ (centimes dans le cœur). */
	let euros = $state(2);
	const CHAMPS_LIMITES = [
		['steps_per_reply', 'Steps per reply', 'Model calls an agent makes for one reply. At the limit it pauses, and you can let it continue.', ''],
		['minutes_per_reply', 'Minutes per reply', 'How long one reply can keep an agent working.', 'min'],
		['threads_at_once', 'Threads at once', 'Threads working at the same time. Hubio waits or hands new work to an existing thread.', '']
	] as const;
	async function enregistrerLimites(l: Limits) {
		erreur = '';
		message = '';
		try {
			remplir(await core.setSettings({ limits: l }));
			message = 'Limits saved.';
		} catch (e) {
			erreur = String(e);
		}
	}
	const limitesModifiees = $derived(
		!!settings &&
			(JSON.stringify({ ...limites, cloud_cents_per_day: Math.round(euros * 100) }) !== JSON.stringify(settings.limits))
	);

	// Le journal d'audit : lu quand on ouvre sa section.
	let audit: AuditEntry[] = $state([]);
	// Chercher dans tout le journal, et dans ce qu'on a ouvert (la ligne de
	// temps du cœur) ; sans rien taper, les 100 dernières entrées.
	let chercheAudit = $state('');
	$effect(() => {
		if (section !== 'audit') return;
		const q = chercheAudit.trim();
		if (!q) {
			core.auditTail(100).then((a) => (audit = [...a].reverse()), (e) => (erreur = String(e)));
			return;
		}
		const minuterie = setTimeout(() => {
			core.osTimeline({ query: q, limit: 200 }).then(
				(t) => {
					if (chercheAudit.trim() !== q) return;
					// Une ouverture n'a pas de numéro d'audit : un numéro négatif, à elle.
					audit = t.moments
						.map((m) => ({ seq: m.seq ?? -m.id, ts_ms: m.ts_ms, actor: m.actor, event: m.event, prev: '', hash: '' }))
						.reverse();
				},
				(e) => (erreur = String(e))
			);
		}, 200);
		return () => clearTimeout(minuterie);
	});

	// Settings › Memory : ce que Hubio sait de vous (memory.rs du cœur).
	let memoires = $state<Memories | null>(null);
	let nouveau = $state('');
	let edition = $state<{ id: string; texte: string } | null>(null);
	let toutOublier = $state(false);
	$effect(() => {
		if (section !== 'memoire') return;
		core.listMemories().then((m) => (memoires = m), (e) => (erreur = String(e)));
	});
	async function memoire(action: () => Promise<Memories>, fait = '') {
		erreur = '';
		message = '';
		try {
			memoires = await action();
			message = fait;
		} catch (e) {
			erreur = String(e);
		}
	}
	const reglageMemoire = (s: Partial<MemorySettings>) => memoire(() => core.setMemorySettings(s));
	const ECRITURE = [
		['explicit', 'When it is clear', 'Hubio remembers what you tell it that will still matter. You see “Noted” under its reply and can undo it.'],
		['ask', 'Ask me each time', 'Each memory waits for your approval.']
	] as const;
	const RAPPEL = [
		['confirmed', 'Only what I confirmed', 'What you wrote or confirmed here.'],
		['user', 'What I told Hubio myself', 'Plus what you confirmed. Not what Hubio learned while reading your files or a thread’s work. The default.'],
		['all', 'Everything it remembers', 'Private memories included: they make the request private, so with “Keep private tasks on this machine” it stays local or asks before going to the cloud. Never what came from untrusted content.'],
		['off', 'Nothing', 'Hubio looks in its memory only when it needs to.']
	] as const;
	const ORIGINE: Record<Memory['origin'], string> = {
		user: 'Written by you',
		chat: 'Remembered while you talked',
		wake: 'Remembered after a thread'
	};

	function remplir(s: Settings) {
		settings = s;
		if (s.limits) {
			limites = { ...s.limits };
			euros = s.limits.cloud_cents_per_day / 100;
		}
		prefs = { ...s.models };
		mouvementReduit = s.interface?.reduce_motion ?? false;
		taille = s.interface?.scale ?? null;
		moteur = s.interface?.web_search ?? 'duckduckgo';
		fournisseur = s.cloud?.provider ?? '';
		modele = s.cloud?.model ?? '';
		const p = s.cloud?.providers.find((f) => f.id === s.cloud?.provider);
		autre = !!p && modele !== '' && !p.models.some((m) => m.id === modele);
		cle = '';
	}

	// Settings › Safety change aussi « Keep private tasks on this machine » :
	// relu en revenant sur Models, pour ne pas renvoyer une valeur périmée.
	$effect(() => {
		if (section !== 'modeles' || !settings) return;
		core.getSettings().then((s) => (prefs = { ...s.models }), () => {});
	});

	async function charger() {
		try {
			remplir(await core.getSettings());
			version = (await core.ping()).version;
		} catch (e) {
			erreur = String(e);
		}
	}

	function choisirFournisseur(id: string) {
		fournisseur = id;
		const p = fournisseurs.find((f) => f.id === id);
		modele = p ? p.default_model : '';
		autre = false;
		// Une clé collée pour un autre fournisseur ne le suit pas.
		cle = '';
	}

	// Le formulaire du nuage diffère-t-il de ce qui est enregistré ?
	const nuageModifie = $derived(
		cle.trim() !== '' || fournisseur !== (cloud?.provider ?? '') || modele !== (cloud?.model ?? '')
	);
	const nomFournisseur = (id: string) => fournisseurs.find((p) => p.id === id)?.name ?? id;

	async function enregistrer() {
		occupe = true;
		erreur = '';
		message = '';
		try {
			const change: Parameters<typeof core.setSettings>[0] = { models: prefs };
			if (nuageModifie && settings?.cloud) {
				change.cloud = { provider: fournisseur, model: modele };
				if (cle.trim() !== '') change.cloud.api_key = cle.trim();
			}
			remplir(await core.setSettings(change));
			message = 'Settings saved.';
		} catch (e) {
			erreur = String(e);
		} finally {
			// La clé ne reste pas dans la page, même après une erreur.
			cle = '';
			occupe = false;
		}
	}

	// Tester ce qui est à l'écran : enregistrer d'abord si le formulaire a
	// changé (sinon on testerait l'ancien fournisseur).
	async function tester() {
		if (nuageModifie) {
			await enregistrer();
			if (erreur) return;
		}
		occupe = true;
		erreur = '';
		message = '';
		try {
			const r = await core.testCloud();
			message = `${nomFournisseur(cloud?.provider ?? '')} (${r.model}) replied: the key works.`;
		} catch (e) {
			erreur = String(e);
		} finally {
			occupe = false;
		}
	}

	async function oublier() {
		occupe = true;
		erreur = '';
		message = '';
		try {
			remplir(
				await core.setSettings({
					cloud: { provider: cloud?.provider ?? '', model: cloud?.model ?? '', forget_key: true }
				})
			);
			message = 'Key forgotten.';
		} catch (e) {
			erreur = String(e);
		} finally {
			occupe = false;
		}
	}

	onMount(charger);
</script>

<div class="reglages">
	<div class="hb-body side-left">
		<nav class="hb-side">
			{#each SECTIONS as [id, titre, Icone] (id)}
				<button class={['hb-row', section === id && 'active']} onclick={() => (section = id)}>
					<Icone class="size-4" color={section === id ? ink.text : ink.muted} />
					<span class="hb-row-title">{titre}</span>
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
				{#if erreur}<p class="hb-error">{erreur}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if section === 'modeles'}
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
									class={['tuile', prefs.prefer === 'local' && 'coche']}
									aria-pressed={prefs.prefer === 'local'}
									disabled={!prefs.local}
									onclick={() => (prefs.prefer = 'local')}
								>
									<CpuIcon class="size-4 flex-none" color={ink.accent} />
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">On this machine</span>
										<span class="hb-hint block">Nothing leaves. Slower on a plain CPU.</span>
									</span>
									<span class="case">
										{#if prefs.prefer === 'local'}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
								<button
									type="button"
									class={['tuile', prefs.prefer === 'cloud' && 'coche']}
									aria-pressed={prefs.prefer === 'cloud'}
									onclick={() => (prefs.prefer = 'cloud')}
								>
									<CloudIcon class="size-4 flex-none" color={ink.accent} />
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">In the cloud</span>
										<span class="hb-hint block">Faster and more capable, when allowed.</span>
									</span>
									<span class="case">
										{#if prefs.prefer === 'cloud'}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							</div>
							<button
								type="button"
								class={['tuile', prefs.local && 'coche']}
								aria-pressed={prefs.local}
								onclick={() => {
									prefs.local = !prefs.local;
									// Sans modèle local, seul le nuage peut répondre.
									if (!prefs.local) prefs.prefer = 'cloud';
								}}
							>
								<span class="min-w-0 flex-1">
									<span class="tuile-titre">A local model is installed</span>
									<span class="hb-hint block">
										Without one, a private task waits for you to lift the label before calling a model.
									</span>
								</span>
								<span class="case">
									{#if prefs.local}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
							{#if prefs.prefer === 'cloud' && !pret}
								<p class="hb-hint">
									No provider is ready yet: pick one and enter its key below, otherwise everything
									stays on your machine.
								</p>
							{/if}
							<button
								type="button"
								class={['tuile', prefs.private_local && 'coche']}
								aria-pressed={prefs.private_local}
								onclick={() => (prefs.private_local = !prefs.private_local)}
							>
								<ShieldCheckIcon class="size-4 flex-none" color={ink.ok} />
								<span class="min-w-0 flex-1">
									<span class="tuile-titre">Keep private tasks on this machine</span>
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
								{#if pret}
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
										<label class="hb-label" for="fournisseur">Provider</label>
										<select
											id="fournisseur"
											class="hb-input"
											value={fournisseur}
											onchange={(e) => choisirFournisseur(e.currentTarget.value)}
										>
											<option value="">None</option>
											{#each fournisseurs as p (p.id)}
												<option value={p.id}>{p.name}</option>
											{/each}
										</select>
									</div>
									{#if choisi}
										<div class="hb-field">
											<label class="hb-label" for="modele">Model</label>
											<select
												id="modele"
												class="hb-input"
												value={autre ? '__autre__' : modele}
												onchange={(e) => {
													const v = e.currentTarget.value;
													autre = v === '__autre__';
													modele = autre ? '' : v;
												}}
											>
												{#each choisi.models as m (m.id)}
													<option value={m.id}>{m.name}</option>
												{/each}
												<option value="__autre__">Other…</option>
											</select>
										</div>
									{/if}
								</div>
								{#if choisi}
									{#if autre}
										<div class="hb-field">
											<label class="hb-label" for="modele-autre">Exact model name</label>
											<input
												id="modele-autre"
												class="hb-input hb-mono"
												autocomplete="off"
												spellcheck="false"
												bind:value={modele}
												placeholder={choisi.default_model}
											/>
										</div>
									{:else if noteModele}<p class="hb-hint -mt-2">{noteModele}</p>{/if}
									<div class="hb-field">
										<label class="hb-label" for="cle">API key</label>
										<input
											id="cle"
											class="hb-input hb-mono"
											type="password"
											autocomplete="off"
											spellcheck="false"
											bind:value={cle}
											placeholder={cloud.key_set && cloud.provider === fournisseur
												? `Key saved ${cloud.key_hint ?? ''} (paste a key to replace it)`
												: 'Paste your key here'}
										/>
										<p class="hb-hint flex items-start gap-1.5">
											<KeyRoundIcon class="mt-0.5 size-3.5 flex-none" color={ink.muted} />
											<span>
												Create it at <span class="hb-mono">{choisi.key_url}</span>. Only the model service
												keeps it, on this disk, readable by it alone; neither agents nor this page can
												read it back.
											</span>
										</p>
									</div>
									<p class="hb-hint">{choisi.note}</p>
								{/if}
								{#if cloud.configured.length > 0}
									<p class="hb-hint">
										Also set up by the administrator: {cloud.configured.join(', ')}.
									</p>
								{/if}
							{/if}
						</section>

						<div class="flex flex-wrap gap-2">
							<button class="hb-btn primary" onclick={enregistrer} disabled={occupe}>Save</button>
							{#if pret || (choisi && cle.trim() !== '')}
								<button class="hb-btn" onclick={tester} disabled={occupe}>
									{nuageModifie ? 'Save and test' : 'Test the key'}
								</button>
							{/if}
							{#if pret}
								<button class="hb-btn quiet" onclick={oublier} disabled={occupe}>Forget the key</button>
							{/if}
						</div>
						{#if !settings.saved}
							<p class="hb-hint">
								The core has no state folder: the preference will be lost when it restarts.
							</p>
						{/if}
					{:else if !erreur}
						<p class="hb-hint">Loading…</p>
					{/if}
				{:else if section === 'securite'}
					<SafetySettings focus={caseVisee} />
				{:else if section === 'limites'}
					<header>
						<h1 class="hb-title">Limits</h1>
						<p class="hb-text">
							Safeguards for every reply of Hubio and its threads. 0 means no limit.
						</p>
					</header>
					<section class="flex flex-col gap-4">
						{#each CHAMPS_LIMITES as [cle, titre, aide, unite] (cle)}
							<div class="hb-field">
								<label class="hb-label" for={cle}>{titre}</label>
								<div class="flex items-center gap-2">
									<input id={cle} class="hb-input limite" type="number" min="0" step="1" bind:value={limites[cle]} />
									{#if unite}<span class="hb-hint">{unite}</span>{/if}
								</div>
								<p class="hb-hint">{aide}</p>
							</div>
						{/each}
						<div class="hb-field">
							<label class="hb-label" for="nuage-jour">Cloud spend per day</label>
							<div class="flex items-center gap-2">
								<input id="nuage-jour" class="hb-input limite" type="number" min="0" step="0.5" bind:value={euros} />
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
								disabled={!limitesModifiees}
								onclick={() => enregistrerLimites({ ...limites, cloud_cents_per_day: Math.max(0, Math.round(euros * 100)) })}
								>Save</button
							>
							{#if settings?.limits_default}
								<button class="hb-btn" onclick={() => enregistrerLimites({ ...settings!.limits_default })}>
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
						bind:value={chercheAudit}
					/>
					{#if chercheAudit.trim()}
						<Audit entries={audit} title="Matching entries" hint="Up to 200, oldest first. Also what you opened (apps, hubs)." />
					{:else}
						<Audit entries={audit} title="Latest entries" hint="The 100 most recent, newest first. Each thread also shows what its agent did." />
					{/if}
				{:else if section === 'memoire'}
					<header>
						<h1 class="hb-title">Memory</h1>
						<p class="hb-text">
							What Hubio remembers about you from one conversation to the next. Kept on this computer,
							for as long as you don't forget it.
						</p>
					</header>
					{#if memoires?.unavailable}
						<p class="hb-text">
							Memory is unavailable: its database could not be opened ({memoires.unavailable}). Hubio neither
							remembers nor recalls anything until it can.
						</p>
					{:else if memoires}
						{@const s = memoires.settings}
						<section class="flex flex-col gap-3">
							<button
								type="button"
								class={['tuile', s.enabled && 'coche']}
								aria-pressed={s.enabled}
								onclick={() => reglageMemoire({ enabled: !s.enabled })}
							>
								<span class="min-w-0 flex-1">
									<span class="tuile-titre">Let Hubio remember</span>
									<span class="hb-hint block">Off: Hubio neither remembers nor recalls anything. Nothing is erased.</span>
								</span>
								<span class="case">
									{#if s.enabled}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When Hubio remembers</h2>
							{#each ECRITURE as [id, titre, aide] (id)}
								{@const coche = s.write === id}
								<button
									type="button"
									class={['tuile', coche && 'coche']}
									aria-pressed={coche}
									disabled={!s.enabled}
									onclick={() => reglageMemoire({ write: id })}
								>
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">{titre}</span>
										<span class="hb-hint block">{aide}</span>
									</span>
									<span class="case">
										{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">What Hubio recalls at the start of each request</h2>
							{#each RAPPEL as [id, titre, aide] (id)}
								{@const coche = s.recall === id}
								<button
									type="button"
									class={['tuile', coche && 'coche']}
									aria-pressed={coche}
									disabled={!s.enabled}
									onclick={() => reglageMemoire({ recall: id })}
								>
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">{titre}</span>
										<span class="hb-hint block">{aide}</span>
									</span>
									<span class="case">
										{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">What Hubio remembers ({memoires.memories.length})</h2>
							<form
								class="flex gap-2"
								onsubmit={(e) => {
									e.preventDefault();
									const t = nouveau.trim();
									if (!t) return;
									memoire(() => core.saveMemory(t), 'Remembered.').then(() => (nouveau = ''));
								}}
							>
								<input class="hb-input flex-1" placeholder="Something Hubio should know about you" bind:value={nouveau} maxlength="400" />
								<button type="submit" class="hb-btn primary" disabled={!nouveau.trim()}>Add</button>
							</form>
							{#each memoires.memories as m (m.id)}
								<div class="souvenir">
									{#if edition?.id === m.id}
										<form
											class="flex gap-2"
											onsubmit={(e) => {
												e.preventDefault();
												const t = edition?.texte.trim();
												if (t && t !== m.text) memoire(() => core.saveMemory(t, m.id, m.kind), 'Saved.').then(() => (edition = null));
											}}
										>
											<input class="hb-input flex-1" bind:value={edition.texte} maxlength="400" />
											<button type="submit" class="hb-btn primary" disabled={!edition.texte.trim() || edition.texte.trim() === m.text}>Save</button>
											<button type="button" class="hb-btn quiet" onclick={() => (edition = null)}>Cancel</button>
										</form>
									{:else}
										<p class="souvenir-texte">{m.text}</p>
										<p class="hb-hint">
											{m.kind === 'preference' ? 'Preference' : 'Fact'}{m.hub ? ` · hub ${m.hub}` : ''} · {ORIGINE[m.origin]}
											{#if m.labels.private} · Private{/if}
											{#if m.labels.untrusted} · From untrusted content{/if}
											{#if m.confirmed} · Confirmed{/if}
											· {m.recalled ? 'Recalled' : 'Not recalled'}
										</p>
										<div class="flex gap-2">
											<button type="button" class="hb-btn quiet" onclick={() => (edition = { id: m.id, texte: m.text })}>Edit</button>
											{#if !m.confirmed && !m.labels.untrusted}
												<button
													type="button"
													class="hb-btn quiet"
													title={m.labels.private ? 'Recalled from now on: it makes each request private' : undefined}
													onclick={() => memoire(() => core.confirmMemory(m.id), 'Confirmed.')}>Confirm</button
												>
											{/if}
											<button type="button" class="hb-btn quiet" onclick={() => memoire(() => core.deleteMemory(m.id), 'Forgotten.')}>Forget</button>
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
							{#if memoires.set_aside.length}
								<h2 class="hb-label">Set aside by Hubio ({memoires.set_aside.length})</h2>
								{#each memoires.set_aside as m (m.id)}
									<div class="souvenir">
										<p class="souvenir-texte">{m.text}</p>
										<p class="hb-hint">
											Hubio forgot it; it can still be undone{m.labels.untrusted ? ' · From untrusted content' : ''}
										</p>
										<div class="flex gap-2">
											{#if !m.labels.untrusted}
												<button type="button" class="hb-btn quiet" onclick={() => memoire(() => core.confirmMemory(m.id), 'Restored.')}>Restore</button>
											{/if}
											<button type="button" class="hb-btn quiet" onclick={() => memoire(() => core.deleteMemory(m.id), 'Forgotten.')}>Forget for good</button>
										</div>
									</div>
								{/each}
							{/if}
							{#if memoires.memories.length || memoires.set_aside.length}
								<div class="flex gap-2">
									{#if toutOublier}
										<button type="button" class="hb-btn primary" onclick={() => memoire(() => core.clearMemories(), 'Everything was forgotten.').then(() => (toutOublier = false))}>Forget everything</button>
										<button type="button" class="hb-btn quiet" onclick={() => (toutOublier = false)}>Keep</button>
									{:else}
										<button type="button" class="hb-btn quiet" onclick={() => (toutOublier = true)}>Forget everything…</button>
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
							<h2 class="hb-label">When you search ({touche('web', '+')})</h2>
							{#each Object.entries(MOTEURS) as [id, m] (id)}
								{@const coche = moteur === id}
								<button
									type="button"
									class={['tuile', coche && 'coche']}
									aria-pressed={coche}
									onclick={() => choisirMoteur(id as InterfacePreferences['web_search'])}
								>
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">{m.nom}</span>
									</span>
									<span class="case">
										{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
							<p class="hb-hint">
								{touche('web', '+')} searches the Web with it, and so does “Search the Web” in {touche('search', '+')}. The results open over what
								you were doing.
							</p>
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When Hubio and its threads search</h2>
							{#each settings.web_engines as e (e.id)}
								{@const coche = settings.web.engine === e.id}
								{@const sansAdresse = e.id === 'searxng' && !settings.web.searxng}
								<button
									type="button"
									class={['tuile', coche && 'coche']}
									aria-pressed={coche}
									disabled={sansAdresse}
									title={sansAdresse ? 'Set its address below first' : undefined}
									onclick={() => reglerWeb({ engine: e.id }, `Agents now search with ${e.name}.`)}
								>
									<span class="min-w-0 flex-1">
										<span class="tuile-titre">{e.name}</span>
										{#if e.note}<span class="hb-hint block">{e.note}</span>{/if}
									</span>
									<span class="case">
										{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
									</span>
								</button>
							{/each}
						</section>
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">When it fails</h2>
							<button
								type="button"
								class={['tuile', settings.web.fallback && 'coche']}
								aria-pressed={settings.web.fallback}
								onclick={() =>
									reglerWeb(
										{ fallback: !settings!.web.fallback },
										settings!.web.fallback ? 'Only the chosen engine is used.' : 'Other engines are tried when it fails.'
									)}
							>
								<span class="min-w-0 flex-1">
									<span class="tuile-titre">Try the other engines</span>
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
										reglerWeb(
											searxng.trim()
												? { searxng: searxng.trim() }
												: { searxng: '', engine: settings!.web.engine === 'searxng' ? 'duckduckgo' : settings!.web.engine },
											searxng.trim() ? 'SearXNG address saved.' : 'SearXNG address removed.'
										)}>Save the address</button
								>
							</div>
						</section>
					{/if}
				{:else if section === 'confidentialite'}
					<header>
						<h1 class="hb-title">Privacy</h1>
						<p class="hb-text">
							What you say to Hubio and its threads, and what they answer, stays on this computer,
							readable only by Hubio, and searchable from {touche('search', '+')}.
						</p>
					</header>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Keep conversations</h2>
						{#each DUREES as [jours, titre, aide] (jours)}
							{@const coche = (settings?.history?.keep_days ?? 30) === jours}
							<button
								type="button"
								class={['tuile', coche && 'coche']}
								aria-pressed={coche}
								onclick={() => garderConversations(jours)}
							>
								<span class="min-w-0 flex-1">
									<span class="tuile-titre">{titre}</span>
									<span class="hb-hint block">{aide}</span>
								</span>
								<span class="case">
									{#if coche}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
						{/each}
						<p class="hb-hint">
							A shorter time erases older conversations right away. The audit log is kept apart.
						</p>
					</section>
				{:else if section === 'interface'}
					<header>
						<h1 class="hb-title">Interface</h1>
						<p class="hb-text">How big Hubio is on screen, how it moves, and how it searches the Web.</p>
					</header>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Size</h2>
						<button
							type="button"
							class={['tuile', taille === null && 'coche']}
							aria-pressed={taille === null}
							onclick={() => choisirTaille(null)}
						>
							<span class="min-w-0 flex-1">
								<span class="tuile-titre">Automatic</span>
								<span class="hb-hint block">
									{#if settings?.interface?.auto_scale}
										Fits the screen: {settings.interface.auto_scale}% on this one.
									{:else}
										Fits the screen.
									{/if}
								</span>
							</span>
							<span class="case">
								{#if taille === null}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
							</span>
						</button>
						<div class="tailles" role="group" aria-label="Interface size">
							{#each TAILLES as t (t)}
								<button
									type="button"
									class={['taille', taille === t && 'coche']}
									aria-pressed={taille === t}
									onclick={() => choisirTaille(t)}
								>
									{t}%
								</button>
							{/each}
						</div>
						<p class="hb-hint">Applied right away, to Hubio and every app.</p>
					</section>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Motion</h2>
						<button
							type="button"
							class={['tuile', mouvementReduit && 'coche']}
							aria-pressed={mouvementReduit}
							onclick={basculerMouvement}
						>
							<span class="min-w-0 flex-1">
								<span class="tuile-titre">Reduce animations</span>
								<span class="hb-hint block">
									Nothing slides or moves any more: only very short fades remain.
								</span>
							</span>
							<span class="case">
								{#if mouvementReduit}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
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
				{:else if section === 'pulse'}
					<header>
						<h1 class="hb-title">Pulse</h1>
						<p class="hb-text">
							The live centre of the top bar: what Hubio and the threads just did, what needs you,
							and what is playing or running. Point at it to open it.
						</p>
					</header>
					<PulseSettings />
				{:else if section === 'raccourcis'}
					<header>
						<h1 class="hb-title">Shortcuts</h1>
						<p class="hb-text">
							They work everywhere, over any app. The Ctrl ones also work in a VM or a window on
							Windows, which keeps the Windows key (Super) for itself. Hubio takes a shortcut before the
							app in front: the defaults avoid the usual ones (Ctrl+S, Ctrl+K…), and Settings open with
							Ctrl and the comma key, as in most apps.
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
					<dl class="fiche">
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
	.reglages {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.reglages > .hb-body {
		height: 100%;
	}
	.limite {
		width: 7rem;
	}
	.tailles {
		display: flex;
		flex-wrap: wrap;
		gap: 0.375rem;
	}
	.taille {
		padding: 0.375rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		cursor: pointer;
	}
	.taille:hover {
		background: var(--hb-surface);
	}
	.taille.coche {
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
	.tuile:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.tuile.coche {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.tuile-titre {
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
	.coche .case {
		border-color: transparent;
		background: var(--hb-text);
	}
	.souvenir {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.souvenir-texte {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
	}
	.fiche {
		display: grid;
		grid-template-columns: 10rem minmax(0, 1fr);
		font-size: var(--hb-text-sm);
	}
	.fiche dt,
	.fiche dd {
		padding: 0.625rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.fiche dt {
		color: var(--hb-text-2);
	}
</style>
