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
		['modeles', 'Modèles', CpuIcon],
		['interface', 'Interface', SparklesIcon],
		['apropos', 'À propos', InfoIcon]
	] as const;

	let section: (typeof SECTIONS)[number][0] = $state('modeles');
	let settings = $state<Settings | null>(null);
	let version = $state('');
	let erreur = $state('');
	let message = $state('');
	let occupe = $state(false);

	// Le formulaire, recopié des réglages à chaque chargement.
	let prefs: ModelPreferences = $state({ prefer: 'local', local: true });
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
			message = 'Réglages enregistrés.';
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
			message = `${nomFournisseur(cloud?.provider ?? '')} (${r.model}) a répondu : la clé marche.`;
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
			message = 'Clé oubliée.';
		} catch (e) {
			erreur = String(e);
		} finally {
			occupe = false;
		}
	}

	onMount(charger);
</script>

<div class="hb-page">
	<PageBar title="Réglages" note="Comment Hubio travaille pour toi." />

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
				<span class="hb-row-title">Composants</span>
			</a>
		</nav>

		<main class="hb-main">
			<div class="hb-column hb-enter">
				{#if erreur}<p class="hb-error">{erreur}</p>{/if}
				{#if message}<p class="hb-text">{message}</p>{/if}

				{#if section === 'modeles'}
					<header>
						<h1 class="hb-title">Modèles</h1>
						<p class="hb-text">
							Où réfléchissent tes agents : sur ta machine, ou chez un fournisseur dans le nuage.
						</p>
					</header>

					{#if settings}
						<!-- Où tournent les modèles -->
						<section class="flex flex-col gap-3">
							<h2 class="hb-label">Préférence</h2>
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
										<span class="tuile-titre">Sur cette machine</span>
										<span class="hb-hint block">Rien ne sort. Plus lent sur un simple processeur.</span>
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
										<span class="tuile-titre">Dans le nuage</span>
										<span class="hb-hint block">Plus rapide et plus capable, quand c’est permis.</span>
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
									<span class="tuile-titre">Un modèle local est installé</span>
									<span class="hb-hint block">
										Sans lui, une tâche privée attend que tu lèves l’étiquette avant d’appeler un modèle.
									</span>
								</span>
								<span class="case">
									{#if prefs.local}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
								</span>
							</button>
							{#if prefs.prefer === 'cloud' && !pret}
								<p class="hb-hint">
									Aucun fournisseur prêt pour l’instant : choisis-en un et donne sa clé plus bas, sinon
									tout reste sur ta machine.
								</p>
							{/if}
							<p class="hb-hint flex items-start gap-1.5">
								<ShieldCheckIcon class="mt-0.5 size-3.5 flex-none" color={ink.ok} />
								<span>
									Ce qui touche à tes fichiers personnels (une tâche « privée ») reste sur ta machine,
									quel que soit ce choix.
								</span>
							</p>
						</section>

						<hr class="hb-separator" />

						<!-- Le fournisseur dans le nuage -->
						<section class="flex flex-col gap-4">
							<div class="flex items-center gap-2">
								<h2 class="hb-label flex-1">Fournisseur dans le nuage</h2>
								{#if pret}
									<span class="hb-chip">Prêt</span>
								{:else if cloud}
									<span class="hb-chip">Pas configuré</span>
								{/if}
							</div>

							{#if !cloud}
								<p class="hb-hint">
									Le service des modèles ne répond pas{settings.cloud_error ? ` (${settings.cloud_error})` : ''}.
								</p>
							{:else}
								<div class="grid gap-4 sm:grid-cols-2">
									<div class="hb-field">
										<label class="hb-label" for="fournisseur">Fournisseur</label>
										<select
											id="fournisseur"
											class="hb-input"
											value={fournisseur}
											onchange={(e) => choisirFournisseur(e.currentTarget.value)}
										>
											<option value="">Aucun</option>
											{#each fournisseurs as p (p.id)}
												<option value={p.id}>{p.name}</option>
											{/each}
										</select>
									</div>
									{#if choisi}
										<div class="hb-field">
											<label class="hb-label" for="modele">Modèle</label>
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
												<option value="__autre__">Autre…</option>
											</select>
										</div>
									{/if}
								</div>
								{#if choisi}
									{#if autre}
										<div class="hb-field">
											<label class="hb-label" for="modele-autre">Nom exact du modèle</label>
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
										<label class="hb-label" for="cle">Clé d’API</label>
										<input
											id="cle"
											class="hb-input hb-mono"
											type="password"
											autocomplete="off"
											spellcheck="false"
											bind:value={cle}
											placeholder={cloud.key_set && cloud.provider === fournisseur
												? `Clé enregistrée ${cloud.key_hint ?? ''} (colle une clé pour la remplacer)`
												: 'Colle ta clé ici'}
										/>
										<p class="hb-hint flex items-start gap-1.5">
											<KeyRoundIcon class="mt-0.5 size-3.5 flex-none" color={ink.muted} />
											<span>
												Crée-la sur <span class="hb-mono">{choisi.key_url}</span>. Seul le service
												des modèles la garde, sur ce disque, lisible par lui seul ; ni les agents ni
												cette page ne peuvent la relire.
											</span>
										</p>
									</div>
									<p class="hb-hint">{choisi.note}</p>
								{/if}
								{#if cloud.configured.length > 0}
									<p class="hb-hint">
										Aussi configurés par l’administrateur : {cloud.configured.join(', ')}.
									</p>
								{/if}
							{/if}
						</section>

						<div class="flex flex-wrap gap-2">
							<button class="hb-btn primary" onclick={enregistrer} disabled={occupe}>Enregistrer</button>
							{#if pret || (choisi && cle.trim() !== '')}
								<button class="hb-btn" onclick={tester} disabled={occupe}>
									{nuageModifie ? 'Enregistrer et tester' : 'Tester la clé'}
								</button>
							{/if}
							{#if pret}
								<button class="hb-btn quiet" onclick={oublier} disabled={occupe}>Oublier la clé</button>
							{/if}
						</div>
						{#if !settings.saved}
							<p class="hb-hint">
								Le cœur n’a pas de dossier d’état : la préférence sera perdue à son redémarrage.
							</p>
						{/if}
					{:else if !erreur}
						<p class="hb-hint">Chargement…</p>
					{/if}
				{:else if section === 'interface'}
					<header>
						<h1 class="hb-title">Interface</h1>
						<p class="hb-text">Comment Hubio bouge à l'écran.</p>
					</header>
					<section class="flex flex-col gap-3">
						<h2 class="hb-label">Mouvement</h2>
						<button
							type="button"
							class={['tuile', mouvementReduit && 'coche']}
							aria-pressed={mouvementReduit}
							onclick={basculerMouvement}
						>
							<span class="min-w-0 flex-1">
								<span class="tuile-titre">Réduire les animations</span>
								<span class="hb-hint block">
									Plus rien ne glisse ni ne se déplace : il ne reste que des fondus très courts.
								</span>
							</span>
							<span class="case">
								{#if mouvementReduit}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} />{/if}
							</span>
						</button>
					</section>
				{:else}
					<header>
						<h1 class="hb-title">À propos</h1>
						<p class="hb-text">Hubio, un système où le Web et les agents sont chez eux.</p>
					</header>
					<dl class="fiche">
						<dt>Version du cœur</dt>
						<dd class="hb-mono">{version || '…'}</dd>
						<dt>Licence</dt>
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
