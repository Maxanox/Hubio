<script lang="ts">
	// Les droits d'une app, par-dessus l'accueil. Une app générée par un agent
	// n'a aucun droit tant que l'utilisateur ne les a pas approuvés ici : on
	// montre ce qu'elle fait, qui l'a écrite, et chaque droit en clair.
	import { core, type AppInfo } from '#lib';
	import AppIcon from './AppIcon.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import { ink } from '#lib/palette.svelte.js';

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

	let error = $state('');
	let busy = $state(false);

	async function act(action: () => Promise<unknown>, then?: () => void) {
		error = '';
		busy = true;
		try {
			await action();
			then?.();
		} catch (e) {
			error = (e as Error).message;
		}
		busy = false;
		onchange();
	}

	const approveAndOpen = () =>
		act(
			() => core.approveApp(app.id),
			() => onopen({ ...app, approved: true })
		);
	const revoke = () => act(() => core.revokeApp(app.id));
	const deleteApp = () => act(() => core.deleteApp(app.id), onclose);

	// Les droits qui changent quelque chose (écrire, déplacer, mettre à la
	// corbeille, appeler l'outil d'un composant) sont signalés à part.
	const changed = (capability: string) =>
		/:(write|move|delete|invoke)$/.test(capability);
	const acting = $derived(app.rights.some((r) => changed(r.capability)));
</script>

<div class="scrim hb-scrim-in" role="presentation" onclick={onclose}></div>
<aside class="panel hb-panel-in" aria-label="Rights of {app.name}">
	<header class="header">
		{#if app.icon}
			<img class="icon" src={app.icon} alt="" />
		{:else}
			<AppIcon id={app.id} kind="app" size="sm" />
		{/if}
		<div class="min-w-0 flex-1">
			<p class="origin">
				{#if app.origin === 'external'}
					Installed app{app.web ? ' · website' : ''}
				{:else if app.generated}
					Generated app{app.author ? ` by ${agentName(app.author) ?? app.author}` : ''}{app.task
						? ` · thread #${app.task}`
						: ''}
				{:else}
					System app
				{/if}
			</p>
			<h2>{app.name}</h2>
		</div>
		<button class="close" onclick={onclose} aria-label="Close">
			<XIcon class="size-4" color={ink.muted} />
		</button>
	</header>

	{#if app.description}<p class="text">{app.description}</p>{/if}

	<section class="flex flex-col gap-3">
		<h3 class="title">{app.approved ? 'Rights granted' : 'This app asks to'}</h3>
		{#if app.rights.length === 0}
			<p class="note">No rights: it only shows its own content.</p>
		{:else}
			<ul class="rights">
				{#each app.rights as r (r.capability)}
					<li>
						<span class="point" class:granted={r.granted}></span>
						<span class="flex-1">{r.label}</span>
						{#if changed(r.capability)}<span class="changed">changes</span>{/if}
						<code>{r.capability}</code>
					</li>
				{/each}
			</ul>
			{#if app.web}
				<p class="note">
					This app opens the site {app.web.replace(/^https:\/\//, '').replace(/\/$/, '')} in Hubio. It
					only loads these domains, can't reach your files or Hubio, and you can take these rights
					back at any time. Video and music don't play in Hubio's engine yet.
				</p>
			{:else}
			<p class="note">
				{acting
					? 'This app can change your files within these limits. Nothing is overwritten or erased: a replaced file keeps its previous version, a deleted file goes to the trash.'
					: 'Read only: this app changes nothing.'}
				The core checks and logs every access, your “deny” rules apply, and you can take these
				rights back at any time.
			</p>
			{/if}
		{/if}
	</section>

	{#if app.images?.length}
		<section class="flex flex-col gap-3">
			<h3 class="title">Pictures</h3>
			<ul class="rights">
				{#each app.images as i (i.path)}
					<li>
						<img class="picture" src="hubio://app/{app.id}/{i.path}" alt="" />
						<span class="min-w-0 flex-1 break-words">
							{i.author ?? i.path.split('/').pop()}
							<span class="credit">From {i.source}</span>
							{#if i.license || i.page}
								<span class="credit">According to the agent: {[i.license, i.page].filter(Boolean).join(' · ')}</span>
							{/if}
						</span>
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	<div class="flex flex-wrap gap-2">
		{#if !app.approved}
			<button class="action yes" disabled={busy} onclick={approveAndOpen}>Approve and open</button>
		{:else}
			<button class="action yes" disabled={busy} onclick={() => onopen(app)}>Open</button>
			{#if app.generated && app.rights.length > 0}
				<button class="action" disabled={busy} onclick={revoke}>Revoke its rights</button>
			{/if}
		{/if}
		{#if app.generated}
			<button class="action danger" disabled={busy} onclick={deleteApp}>Delete the app</button>
		{/if}
	</div>
	{#if error}<p class="error">{error}</p>{/if}
</aside>

<style>
	.scrim {
		position: fixed;
		inset: 0;
		background: rgb(5 6 9 / 0.6);
		z-index: 30;
	}
	.panel {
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
	.panel > :global(*) {
		flex: none;
	}
	.header {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.header h2 {
		font-size: 1.0625rem;
		font-weight: 600;
		line-height: 1.35;
		letter-spacing: -0.01em;
	}
	.icon {
		width: 2rem;
		height: 2rem;
		border-radius: 0.5rem;
		flex: none;
	}
	.origin {
		margin-bottom: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.text {
		font-size: var(--hb-text-md);
		color: var(--hb-text-2);
	}
	.title {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.note {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.error {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	.close {
		display: inline-flex;
		padding: 0.4rem;
		margin: -0.25rem -0.4rem 0 0;
		border-radius: var(--hb-radius-sm);
		cursor: pointer;
	}
	.close:hover {
		background: var(--hb-surface-hover);
	}
	.rights {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
	}
	.rights li {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-md);
		font-size: var(--hb-text-sm);
		background: var(--hb-surface);
	}
	.picture {
		flex: none;
		width: 3.5rem;
		height: 2.5rem;
		object-fit: cover;
		border-radius: var(--hb-radius-sm);
	}
	.credit {
		display: block;
		font-size: 0.6875rem;
		color: var(--hb-text-3);
	}
	.rights code {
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
	.changed {
		flex: none;
		padding: 0.0625rem 0.375rem;
		border-radius: 999px;
		font-size: 0.6875rem;
		color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.point.granted {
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
	.action.yes {
		border-color: transparent;
		background: var(--hb-text);
		color: var(--hb-on-light);
	}
	.action.yes:hover {
		background: var(--hb-text-strong);
	}
	.action.danger {
		border-color: transparent;
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
</style>
