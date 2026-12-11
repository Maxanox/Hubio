<script lang="ts">
	// Les réglages de Hubio. Pour l'instant une section : les modèles (où ils
	// tournent, le fournisseur dans le nuage et sa clé). Tout passe par le
	// cœur (crates/hubio-core/src/settings.rs) : il garde la préférence et
	// relaie la clé à hubio-modeld, seul à la conserver. La page ne relit
	// jamais la clé : seulement ses 4 derniers caractères.
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { core, type CloudProvider, type ModelPreferences, type Settings } from '#lib';
	import PageBar from '#lib/components/PageBar.svelte';
	import { ink } from '#lib/palette.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import CpuIcon from '@lucide/svelte/icons/cpu';
	import CloudIcon from '@lucide/svelte/icons/cloud';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import InfoIcon from '@lucide/svelte/icons/info';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import { reduireMouvement } from '#lib/mouvement.js';

	const SECTIONS = [
		['modeles', 'Models', CpuIcon],
		['interface', 'Interface', SparklesIcon],
		['apropos', 'About', InfoIcon]
	] as const;

	let section: (typeof SECTIONS)[number][0] = $state('modeles');
	let settings = $state<Settings | null>(null);
	let version = $state('');
	let erreur = $state('');
	let message = $state('');
	let occupe = $state(false);

	// Le formulaire, recopié des réglages à chaque chargement.
	let prefs: ModelPreferences = $state({ prefer: 'local', local: true, private_local: true });
	// Réglage d'affichage : appliqué et enregistré dès le clic.
	let mouvementReduit = $state(false);

	async function basculerMouvement() {
		const voulu = !mouvementReduit;
		mouvementReduit = voulu;
		reduireMouvement(voulu);
		erreur = '';
		try {
			const s = await core.setSettings({ interface: { reduce_motion: voulu } });
			settings = s;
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

	function remplir(s: Settings) {
		settings = s;
		prefs = { ...s.models };
		mouvementReduit = s.interface?.reduce_motion ?? false;
		fournisseur = s.cloud?.provider ?? '';
		modele = s.cloud?.model ?? '';
		const p = s.cloud?.providers.find((f) => f.id === s.cloud?.provider);
		autre = !!p && modele !== '' && !p.models.some((m) => m.id === modele);
		cle = '';
	}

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

<div class="hb-page">
	<PageBar title="Settings" note="How Hubio works for you." />

	<div class="hb-body side-left">
		<nav class="hb-side">
			{#each SECTIONS as [id, titre, Icone] (id)}
				<button class={['hb-row', section === id && 'active']} onclick={() => (section = id)}>
					<Icone class="size-4" color={section === id ? ink.text : ink.muted} />
					<span class="hb-row-title">{titre}</span>
				</button>
			{/each}
			<!-- Les apps, agents et services se gèrent sur leur propre page. -->
			<a class="hb-row" href={resolve('/components')}>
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
				{:else if section === 'interface'}
					<header>
						<h1 class="hb-title">Interface</h1>
						<p class="hb-text">How Hubio moves on screen.</p>
					</header>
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
