<script lang="ts">
	// Les droits d'une app, par-dessus l'accueil. Une app générée par un agent
	// n'a aucun droit tant que l'utilisateur ne les a pas approuvés ici : on
	// montre ce qu'elle fait, qui l'a écrite, et chaque droit en clair.
	import { core, type AppInfo } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.js';

	let {
		app,
		agentName,
		onclose,
		onopen,
		onchange
	}: {
		app: AppInfo;
		agentName: (id?: string) => string | undefined;
		onclose: () => void;
		/** Ouvrir l'app (après approbation, ou telle quelle). */
		onopen: (app: AppInfo) => void;
		onchange: () => void;
	} = $props();

	let erreur = $state('');
	let occupe = $state(false);

	async function agir(action: () => Promise<unknown>, ensuite?: () => void) {
		erreur = '';
		occupe = true;
		try {
			await action();
			ensuite?.();
		} catch (e) {
			erreur = (e as Error).message;
		}
		occupe = false;
		onchange();
	}

	const approuverEtOuvrir = () =>
		agir(
			() => core.approveApp(app.id),
			() => onopen({ ...app, approved: true })
		);
	const retirer = () => agir(() => core.revokeApp(app.id));
	const supprimer = () => agir(() => core.deleteApp(app.id), onclose);

	// Les droits qui changent quelque chose (écrire, déplacer, mettre à la
	// corbeille, appeler l'outil d'un composant) sont signalés à part.
	const modifie = (capability: string) =>
		/:(write|move|delete|invoke)$/.test(capability);
	const agit = $derived(app.rights.some((r) => modifie(r.capability)));
</script>

<div class="voile hb-scrim-in" role="presentation" onclick={onclose}></div>
<aside class="panneau hb-panel-in" aria-label="Droits de {app.name}">
	<header class="entete">
		{#if app.icon}
			<img class="icone" src={app.icon} alt="" />
		{:else}
			<AppIcon id={app.id} kind="app" size="sm" />
		{/if}
		<div class="min-w-0 flex-1">
			<p class="origine">
				{#if app.origin === 'external'}
					App installée{app.web ? ' · site Web' : ''}
				{:else if app.generated}
					App générée{app.author ? ` par ${agentName(app.author) ?? app.author}` : ''}{app.task
						? ` · thread #${app.task}`
						: ''}
				{:else}
					App du système
				{/if}
			</p>
			<h2>{app.name}</h2>
		</div>
		<button class="fermer" onclick={onclose} aria-label="Fermer">
			<XIcon class="size-4" color={ink.muted} />
		</button>
	</header>

	{#if app.description}<p class="texte">{app.description}</p>{/if}

	<section class="flex flex-col gap-3">
		<h3 class="titre">{app.approved ? 'Droits accordés' : 'Cette app demande à'}</h3>
		{#if app.rights.length === 0}
			<p class="note">Aucun droit : elle n'affiche que son propre contenu.</p>
		{:else}
			<ul class="droits">
				{#each app.rights as r (r.capability)}
					<li>
						<span class="point" class:accorde={r.granted}></span>
						<span class="flex-1">{r.label}</span>
						{#if modifie(r.capability)}<span class="modifie">modifie</span>{/if}
						<code>{r.capability}</code>
					</li>
				{/each}
			</ul>
			{#if app.web}
				<p class="note">
					Cette app ouvre le site {app.web.replace(/^https:\/\//, '').replace(/\/$/, '')} dans Hubio. Elle
					ne charge que ces domaines, n'a accès ni à tes fichiers ni à Hubio, et tu peux retirer ces droits
					à tout moment. Vidéo et musique ne jouent pas encore dans le moteur de Hubio.
				</p>
			{:else}
			<p class="note">
				{agit
					? 'Cette app peut modifier tes fichiers dans ces limites. Rien n\'est écrasé ni effacé : un fichier remplacé garde sa version précédente, un fichier supprimé va à la corbeille.'
					: 'Lecture seulement : cette app ne modifie rien.'}
				Le cœur vérifie et note chaque accès, tes règles « refuser » s'appliquent, et tu peux retirer
				ces droits à tout moment.
			</p>
			{/if}
		{/if}
	</section>

	<div class="flex flex-wrap gap-2">
		{#if !app.approved}
			<button class="action oui" disabled={occupe} onclick={approuverEtOuvrir}>Approuver et ouvrir</button>
		{:else}
			<button class="action oui" disabled={occupe} onclick={() => onopen(app)}>Ouvrir</button>
			{#if app.generated && app.rights.length > 0}
				<button class="action" disabled={occupe} onclick={retirer}>Retirer ses droits</button>
			{/if}
		{/if}
		{#if app.generated}
			<button class="action danger" disabled={occupe} onclick={supprimer}>Supprimer l'app</button>
		{/if}
	</div>
	{#if erreur}<p class="erreur">{erreur}</p>{/if}
</aside>

<style>
	.voile {
		position: fixed;
		inset: 0;
		background: rgb(5 6 9 / 0.6);
		z-index: 30;
	}
	.panneau {
		position: fixed;
		top: 0;
		right: 0;
		bottom: 0;
		width: min(30rem, 100vw);
		z-index: 31;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		padding: 1.5rem;
		overflow-y: auto;
		color: var(--hb-text);
		background: var(--hb-panel);
		border-left: 1px solid var(--hb-line-strong);
	}
	.panneau > :global(*) {
		flex: none;
	}
	.entete {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.entete h2 {
		font-size: 1.0625rem;
		font-weight: 600;
		line-height: 1.35;
		letter-spacing: -0.01em;
	}
	.icone {
		width: 2rem;
		height: 2rem;
		border-radius: 0.5rem;
		flex: none;
	}
	.origine {
		margin-bottom: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.texte {
		font-size: var(--hb-text-md);
		color: var(--hb-text-2);
	}
	.titre {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.note {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.erreur {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	.fermer {
		display: inline-flex;
		padding: 0.4rem;
		margin: -0.25rem -0.4rem 0 0;
		border-radius: var(--hb-radius-sm);
		cursor: pointer;
	}
	.fermer:hover {
		background: var(--hb-surface-hover);
	}
	.droits {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
	}
	.droits li {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-md);
		font-size: var(--hb-text-sm);
		background: var(--hb-surface);
	}
	.droits code {
		font-size: 0.6875rem;
		color: var(--hb-text-3);
	}
	.point {
		flex: none;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.modifie {
		flex: none;
		padding: 0.0625rem 0.375rem;
		border-radius: 999px;
		font-size: 0.6875rem;
		color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.point.accorde {
		background: var(--hb-ok);
	}
	.action {
		height: 1.875rem;
		padding: 0 0.75rem;
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
		font-weight: 500;
		border: 1px solid var(--hb-line-strong);
		color: var(--hb-text);
		cursor: pointer;
	}
	.action:hover {
		background: var(--hb-surface-hover);
	}
	.action.oui {
		border-color: transparent;
		background: var(--hb-text);
		color: var(--hb-on-light);
	}
	.action.oui:hover {
		background: rgb(255 255 255);
	}
	.action.danger {
		border-color: transparent;
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
</style>
