<script lang="ts">
	// Les droits d'une app, par-dessus l'accueil. Une app générée par un agent
	// n'a aucun droit tant que l'utilisateur ne les a pas approuvés ici : on
	// montre ce qu'elle fait, qui l'a écrite, et chaque droit en clair.
	import { core, type AppInfo } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import XIcon from '@lucide/svelte/icons/x';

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
</script>

<div class="voile" role="presentation" onclick={onclose}></div>
<aside class="panneau" aria-label="Droits de {app.name}">
	<header class="flex items-start gap-3">
		<AppIcon id={app.id} kind="app" size="sm" />
		<div class="min-w-0 flex-1">
			<p class="text-xs text-white/50">
				{#if app.generated}
					App générée{app.author ? ` par ${agentName(app.author) ?? app.author}` : ''}{app.task
						? ` · thread #${app.task}`
						: ''}
				{:else}
					App du système
				{/if}
				· {app.id}
			</p>
			<h2 class="font-medium">{app.name}</h2>
		</div>
		<button class="fermer" onclick={onclose} aria-label="Fermer">
			<XIcon class="size-4" color="rgb(230, 230, 240)" />
		</button>
	</header>

	{#if app.description}<p class="text-sm text-white/75">{app.description}</p>{/if}

	<section class="flex flex-col gap-2">
		<h3 class="text-xs font-semibold tracking-wider text-white/55 uppercase">
			{app.approved ? 'Droits accordés' : 'Cette app demande à'}
		</h3>
		{#if app.rights.length === 0}
			<p class="text-sm text-white/60">Aucun droit : elle n'affiche que son propre contenu.</p>
		{:else}
			<ul class="droits">
				{#each app.rights as r (r.capability)}
					<li>
						<span class="point" class:accorde={r.granted}></span>
						<span class="flex-1">{r.label}</span>
						<code>{r.capability}</code>
					</li>
				{/each}
			</ul>
			<p class="text-xs text-white/50">
				Lecture seulement : une app générée ne modifie rien. Le cœur vérifie chaque accès et
				peut retirer ces droits à tout moment.
			</p>
		{/if}
	</section>

	<div class="flex flex-wrap gap-2">
		{#if !app.approved}
			<button class="action principale" disabled={occupe} onclick={approuverEtOuvrir}
				>Approuver et ouvrir</button
			>
		{:else}
			<button class="action principale" disabled={occupe} onclick={() => onopen(app)}>Ouvrir</button>
			{#if app.generated && app.rights.length > 0}
				<button class="action" disabled={occupe} onclick={retirer}>Retirer ses droits</button>
			{/if}
		{/if}
		{#if app.generated}
			<button class="action danger" disabled={occupe} onclick={supprimer}>Supprimer l'app</button>
		{/if}
	</div>
	{#if erreur}<p class="text-sm text-red-300">{erreur}</p>{/if}
</aside>

<style>
	.voile {
		position: fixed;
		inset: 0;
		background: rgb(0 0 0 / 0.45);
		z-index: 10;
	}
	.panneau {
		position: fixed;
		top: 0;
		right: 0;
		bottom: 0;
		width: min(30rem, 100vw);
		z-index: 11;
		display: flex;
		flex-direction: column;
		gap: 1rem;
		padding: 1.25rem;
		overflow-y: auto;
		color: rgb(255 255 255);
		background: rgb(18 18 30);
		border-left: 1px solid rgb(255 255 255 / 0.1);
		box-shadow: -20px 0 50px rgb(0 0 0 / 0.4);
	}
	.fermer {
		display: inline-flex;
		padding: 0.4rem;
		border-radius: 0.5rem;
		cursor: pointer;
	}
	.fermer:hover {
		background: rgb(255 255 255 / 0.1);
	}
	.droits {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
	}
	.droits li {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.55rem 0.7rem;
		border-radius: 0.6rem;
		font-size: 0.875rem;
		background: rgb(255 255 255 / 0.05);
		border: 1px solid rgb(255 255 255 / 0.08);
	}
	.droits code {
		font-size: 0.7rem;
		color: rgb(255 255 255 / 0.45);
	}
	.point {
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 999px;
		background: rgb(253 224 71);
		flex: none;
	}
	.point.accorde {
		background: rgb(134 239 172);
	}
	.action {
		height: 2rem;
		padding: 0 0.8rem;
		border-radius: 0.6rem;
		font-size: 0.8125rem;
		background: rgb(255 255 255 / 0.1);
		border: 1px solid rgb(255 255 255 / 0.12);
		color: rgb(255 255 255);
		cursor: pointer;
	}
	.action:hover {
		background: rgb(255 255 255 / 0.16);
	}
	.action.principale {
		background: rgb(59 130 246);
		border-color: rgb(96 165 250);
	}
	.action.danger {
		background: rgb(239 68 68 / 0.25);
		border-color: rgb(239 68 68 / 0.4);
	}
</style>
