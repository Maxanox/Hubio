<script lang="ts" module>
	// Un bloc de la vue d'ensemble d'un hub. Le bloc est une donnée (sorte,
	// membre, taille, voir docs/hubs.md) ; ce composant, du cadre de
	// confiance, sait dessiner chaque sorte. Les accords qui touchent ce que
	// le bloc montre y apparaissent sur place.
	/** Sous Servo, de deux SVG identiques un seul s'affiche : un numéro par icône. */
	import { n } from '#lib/svg-numero.js';
	export { n };
</script>

<script lang="ts">
	import type { PendingRequest, Resolution, Task } from '#lib';
	import {
		memberName,
		docLines,
		quand,
		type Hub,
		type HubBlock,
		type HubMember,
		type NameOf,
		type Preview
	} from '#lib/hubs.js';
	import { ink } from '#lib/palette.js';
	import AppIcon from '../home/AppIcon.svelte';
	import AccordRow from './AccordRow.svelte';
	import Widget from '../widget/Widget.svelte';
	import { enBriques } from '../widget/widget.js';
	import Reponse from '../Reponse.svelte';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import FileIcon from '@lucide/svelte/icons/file';
	import FolderIcon from '@lucide/svelte/icons/folder';
		import BotIcon from '@lucide/svelte/icons/bot';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import MoveLeftIcon from '@lucide/svelte/icons/move-left';
	import MoveRightIcon from '@lucide/svelte/icons/move-right';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import XIcon from '@lucide/svelte/icons/x';
	import { threadTitle } from '#lib/thread-list.js';

	let {
		block,
		hub,
		preview,
		pending,
		threads,
		agentName,
		now,
		arranging = false,
		first = false,
		last = false,
		onopen,
		onitem,
		onthread,
		onresolve,
		onmove,
		onresize,
		onremove
	}: {
		block: HubBlock;
		hub: Hub;
		/** L'aperçu du fichier ou du doc d'un bloc `member`. */
		preview?: Preview;
		/** Les accords à montrer dans ce bloc. */
		pending: PendingRequest[];
		/** Les threads du hub (hors conversation avec Hubio). */
		threads: Task[];
		agentName: NameOf;
		now: Date;
		arranging?: boolean;
		first?: boolean;
		last?: boolean;
		onopen: (m: HubMember) => void;
		/** Une ligne ou une brique du widget d'une app donne un repère : l'app s'ouvre dessus. */
		onitem?: (app: string, item: string) => void;
		onthread: (task: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
		onmove?: (delta: number) => void;
		onresize?: () => void;
		onremove?: () => void;
	} = $props();

	const nameOf = (id: string) => agentName(id);
	const m = $derived(block.member);
	const grand = $derived(block.size === 'tall' || block.size === 'large');
	const lignes = $derived(grand ? 14 : 6);

	const titre = $derived.by(() => {
		if (m) return memberName(m, nameOf);
		return { resources: 'Files', threads: 'Threads', agents: 'Agents', apps: 'Apps' }[
			block.kind as 'resources' | 'threads' | 'agents' | 'apps'
		];
	});
	const sorte = $derived.by(() => {
		if (!m) return block.kind === 'threads' ? `${threads.length || ''}` : '';
		if (m.kind === 'doc') return 'doc';
		if (m.kind === 'file') return preview?.dir ? 'folder' : 'file';
		if (m.kind === 'view') return 'view';
		return m.kind === 'app' ? 'app' : 'agent';
	});

	/** L'aperçu d'une app qui en publie un (table [preview]). */
	const apercu = $derived(m?.kind === 'app' ? hub.previews?.[m.target] : undefined);
	/** La taille du widget selon celle du bloc : un bloc haut mais étroit
	 *  garde la vue S (la place en plus reste au widget). */
	const tailleWidget = $derived(block.size === 'large' ? 'L' : block.size === 'wide' ? 'M' : 'S');
	const ressources = $derived(hub.members.filter((x) => x.kind === 'file' || x.kind === 'doc'));
	const apps = $derived(hub.members.filter((x) => x.kind === 'app' || x.kind === 'view'));
	/** Les agents du hub, et ceux qui y travaillent sans en être membres. */
	const agents = $derived.by(() => {
		const ids = new Set(hub.members.filter((x) => x.kind === 'agent').map((x) => x.target));
		for (const t of threads) if (t.agent) ids.add(t.agent);
		return [...ids];
	});
	const vivant = (t: Task) => t.state === 'running' || t.state === 'suspended';
	const etat = (t: Task): string => {
		if (t.state === 'suspended')
			return t.suspended === 'budget'
				? 'paused at its limit'
				: t.suspended === 'paused'
					? 'paused'
					: 'needs your approval';
		return { running: 'running', done: 'done', cancelled: 'stopped', failed: 'failed' }[t.state];
	};
	const threadsTries = $derived(
		[...threads].sort((a, b) => Number(vivant(b)) - Number(vivant(a)) || b.id - a.id)
	);
	const taille = (o: number) =>
		o < 1024 ? `${o} B` : o < 1024 * 1024 ? `${Math.round(o / 1024)} KB` : `${(o / 1048576).toFixed(1)} MB`;
	const enAttente = (t: Task) => pending.some((p) => p.task === (t.tour ?? t.id));

	/** Opens the doc of the block, unless the click was on a link (or a
	 *  pill) inside it: that one opens on its own, alone. */
	function openDoc(e: Event) {
		const target = e.target as Element | null;
		if (target?.closest?.('a[href], button')) return;
		// Selecting text in the doc doesn't open it.
		if (e.type === 'click' && !(window.getSelection()?.isCollapsed ?? true)) return;
		if (m) onopen(m);
	}
</script>

<article class={['bloc', block.size, arranging && 'range']}>
	<header class="entete">
		<span class="pictogramme">
			{#if m?.kind === 'doc'}
				<FileTextIcon class="size-3.5" color={ink.ok} data-n={n()} />
			{:else if m?.kind === 'file' && !preview?.dir}
				<FileIcon class="size-3.5" color={ink.accent} data-n={n()} />
			{:else if m?.kind === 'file'}
				<FolderIcon class="size-3.5" color={ink.accent} data-n={n()} />
			{:else if m?.kind === 'agent' || block.kind === 'agents'}
				<BotIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'threads'}
				<MessagesSquareIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'resources'}
				<FileTextIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else}
				<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{/if}
		</span>
		{#if m && m.kind !== 'agent'}
			<button class="titre lien" onclick={() => m && onopen(m)} title="Open">{titre}</button>
		{:else}
			<span class="titre">{titre}</span>
		{/if}
		{#if arranging}
			<span class="outils">
				<button class="hb-btn icon quiet" disabled={first} onclick={() => onmove?.(-1)} aria-label="Earlier">
					<MoveLeftIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
				<button class="hb-btn icon quiet" disabled={last} onclick={() => onmove?.(1)} aria-label="Later">
					<MoveRightIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
				<button class="hb-btn icon quiet" onclick={() => onresize?.()} aria-label="Change the size" title="Size: {block.size}">
					<Maximize2Icon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
				<button class="hb-btn icon quiet" onclick={() => onremove?.()} aria-label="Remove the block">
					<XIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
			</span>
		{:else if sorte}
			<span class="sorte">{sorte}</span>
		{/if}
	</header>

	<div class="corps">
		{#if m && (m.kind === 'doc' || m.kind === 'file')}
			{#if !preview}
				<p class="hb-hint">…</p>
			{:else if preview.error}
				<p class="hb-hint">No preview: {preview.error}</p>
			{:else if !preview.exists}
				<p class="hb-hint">{m.target} no longer exists.</p>
			{:else if preview.dir}
				{#if (preview.entries ?? []).length === 0}
					<p class="hb-hint">Empty folder.</p>
				{/if}
				<ul class="liste">
					{#each (preview.entries ?? []).slice(0, lignes) as e (e.name)}
						<li class="ligne">
							{#if e.dir}
								<FolderIcon class="size-3.5" color={ink.faint} data-n={n()} />
							{:else}
								<FileIcon class="size-3.5" color={ink.faint} data-n={n()} />
							{/if}
							<span class="nom">{e.name}</span>
							<span class="quand">{quand(e.modified_ms, now)}</span>
						</li>
					{/each}
				</ul>
				{#if (preview.total ?? 0) > lignes}
					<p class="hb-hint">and {(preview.total ?? 0) - lignes} more</p>
				{/if}
			{:else if typeof preview.text === 'string'}
				{#if preview.text.trim() === ''}
					<p class="hb-hint">Empty for now.</p>
				{/if}
				{#if m.kind === 'doc'}
					<!-- The doc rendered as in Docs (Markdown, formulas); a click
					     opens it in the hub's Docs tab. A click on a link inside
					     only opens the link (VisitSheet), never the doc behind it.
					     Not a <button>: a link can't live inside one. -->
					<div
						class="doc-md"
						role="button"
						tabindex="0"
						title="Open in Docs"
						onclick={(e) => openDoc(e)}
						onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget && (e.preventDefault(), openDoc(e))}
					>
						<Reponse texte={preview.text} />
					</div>
				{:else}
					<div class="doc-lines">
						{#each docLines(preview.text, lignes) as l, i (i)}
							<p class={[l.titre && 'sous-titre']}>{l.texte}</p>
						{/each}
					</div>
				{/if}
			{:else}
				<p class="hb-hint">{taille(preview.size ?? 0)} · modified {quand(preview.modified_ms, now)}</p>
			{/if}
		{:else if m && m.kind === 'app' && apercu}
			<!-- Le widget de l'app (table [widget]) : la carte ou les briques
			     qu'elle donne (widget.set), dessinées par Widget.svelte, et/ou les ressources du hub
			     qu'elle ouvre (listées par le cœur, chacune s'ouvre dans l'app). -->
			{@const carte = apercu.card}
			{@const liees = apercu.resources}
			{#if carte || !liees}
				<div class={['widget', enBriques(carte) ? 'en-briques' : '']}>
					<Widget card={carte} label={apercu.label} size={tailleWidget} updated={apercu.updated_ms}
						app={m?.target ?? null}
						onopen={(item) => (item && m ? onitem?.(m.target, item) : m && onopen(m))}
					/>
				</div>
			{/if}
			{#if liees}
				{#if liees.length === 0}
					<p class="hb-hint">Nothing in this hub yet. <button class="lien" onclick={() => m && onopen(m)}>Open {titre}</button></p>
				{/if}
				<ul class="liste">
					{#each liees.slice(0, lignes) as r (r.kind + r.target)}
						<li>
							<button class="ligne lien-ligne" onclick={() => onopen(r)}>
								{#if r.kind === 'doc'}
									<FileTextIcon class="size-3.5" color={ink.faint} data-n={n()} />
								{:else}
									<FileIcon class="size-3.5" color={ink.faint} data-n={n()} />
								{/if}
								<span class="nom">{memberName(r, nameOf)}</span>
							</button>
						</li>
					{/each}
				</ul>
				{#if liees.length > lignes}
					<p class="hb-hint">and {liees.length - lignes} more</p>
				{/if}
			{/if}
		{:else if m && (m.kind === 'app' || m.kind === 'view')}
			<button class="ouvrir" onclick={() => m && onopen(m)}>
				<AppIcon id={m.target.split('#')[0]} kind="app" />
				<span class="flex min-w-0 flex-col text-left">
					<span class="nom fort">{titre}</span>
					<span class="hb-hint">Open in this hub</span>
				</span>
			</button>
		{:else if m && m.kind === 'agent'}
			{@const siens = threads.filter((t) => t.agent === m?.target)}
			<p class="hb-text">
				{#if siens.filter(vivant).length > 0}
					{siens.filter(vivant).length} thread(s) running in this hub.
				{:else if siens.length > 0}
					{siens.length} thread(s) in this hub, nothing running.
				{:else}
					No thread in this hub yet.
				{/if}
			</p>
		{:else if block.kind === 'resources'}
			{#if ressources.length === 0}
				<p class="hb-hint">No files. Add them with + at the top.</p>
			{/if}
			<ul class="liste">
				{#each ressources as r (r.kind + r.target)}
					<li>
						<button class="ligne cliquable" onclick={() => onopen(r)}>
							{#if r.kind === 'doc'}
								<FileTextIcon class="size-3.5" color={ink.ok} data-n={n()} />
							{:else}
								<FileIcon class="size-3.5" color={ink.faint} data-n={n()} />
							{/if}
							<span class="nom">{memberName(r, nameOf)}</span>
							<span class="quand">{quand(r.added_ms, now)}</span>
						</button>
					</li>
				{/each}
			</ul>
		{:else if block.kind === 'apps'}
			{#if apps.length === 0}
				<p class="hb-hint">No apps in this hub.</p>
			{/if}
			<div class="apps">
				{#each apps as a (a.target)}
					<button class="ouvrir petit" onclick={() => onopen(a)}>
						<AppIcon id={a.target.split('#')[0]} kind="app" size="sm" />
						<span class="nom">{memberName(a, nameOf)}</span>
					</button>
				{/each}
			</div>
		{:else if block.kind === 'agents'}
			{#if agents.length === 0}
				<p class="hb-hint">No agent has worked here yet.</p>
			{/if}
			<ul class="liste">
				{#each agents as a (a)}
					{@const siens = threads.filter((t) => t.agent === a && vivant(t)).length}
					<li class="ligne">
						<AppIcon id={a} kind="agent" size="xs" />
						<span class="nom">{agentName(a) ?? a}</span>
						<span class="quand">{siens > 0 ? `${siens} running` : ''}</span>
					</li>
				{/each}
			</ul>
		{:else if block.kind === 'threads'}
			{#if threads.length === 0}
				<p class="hb-hint">
					No threads yet. Ask for something below: Hubio will hand the work to the right agent, in
					this hub.
				</p>
			{/if}
			<ul class="liste">
				{#each threadsTries.slice(0, grand ? 10 : 5) as t (t.id)}
					<li>
						<button class="ligne cliquable" onclick={() => onthread(t.id)}>
							<AppIcon id={t.agent ?? ''} kind="agent" size="xs" />
							<span class="nom">{threadTitle(t)}</span>
							<span class={['quand', enAttente(t) && 'chaud']}>{etat(t)}</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}

		{#if pending.length > 0}
			<div class="accords">
				{#each pending as p (p.request)}
					<AccordRow
						request={p}
						{agentName}
						label={m?.kind === 'file' && preview?.dir && (p.tool === 'fs_write' || p.tool === 'fs_move') ? 'addition' : 'approval'}
						inHub={hub.tasks.some((t) => t.id === p.task)}
						{onresolve}
						onopen={onthread}
					/>
				{/each}
			</div>
		{/if}
	</div>
</article>

<style>
	.bloc {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		min-width: 0;
		min-height: 12rem;
		padding: 0.875rem 1rem 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
		overflow: hidden;
	}
	.bloc.wide {
		grid-column: span 2;
	}
	.bloc.tall {
		grid-row: span 2;
	}
	.bloc.large {
		grid-column: span 2;
		grid-row: span 2;
	}
	.bloc.range {
		border-style: dashed;
		border-color: var(--hb-line-strong);
	}
	.entete {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-height: 1.875rem;
	}
	.pictogramme {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.4rem;
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.titre {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		text-align: left;
		font-family: inherit;
		font-size: var(--hb-text-md);
		font-weight: 600;
		letter-spacing: -0.01em;
		color: var(--hb-text);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.lien {
		cursor: pointer;
	}
	.lien:hover {
		text-decoration: underline;
		text-decoration-color: var(--hb-line-strong);
	}
	.sorte {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.outils {
		display: flex;
		gap: 0.125rem;
	}
	.corps {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		min-height: 0;
		flex: 1;
	}
	.liste {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	.ligne {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		min-height: 1.875rem;
		padding: 0.25rem 0.375rem;
		margin: 0 -0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
	}
	.cliquable {
		cursor: pointer;
	}
	.cliquable:hover,
	.cliquable:focus-visible {
		background: var(--hb-surface-hover);
		outline: none;
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fort {
		font-weight: 600;
	}
	.quand {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.chaud {
		color: var(--hb-warn);
	}
	.doc-lines {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.doc-lines p {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.doc-lines .sous-titre {
		margin-top: 0.25rem;
		font-weight: 600;
		color: var(--hb-text);
	}
	.doc-md {
		display: block;
		width: 100%;
		max-height: 100%;
		overflow: hidden;
		padding: 0;
		border: 0;
		background: none;
		text-align: left;
		font-family: inherit;
		color: inherit;
		cursor: pointer;
	}
	.doc-md:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
		border-radius: var(--hb-radius-sm);
	}
	.doc-md :global(.reponse-md) {
		font-size: var(--hb-text-sm);
		line-height: 1.5;
	}

	/* Des titres à l'échelle d'un bloc, pas d'une page. */
	.doc-md :global(h1) {
		margin: 0 0 0.5rem !important;
		font-size: var(--hb-text-md) !important;
		font-weight: 600 !important;
		line-height: 1.35 !important;
	}
	.doc-md :global(h2),
	.doc-md :global(h3),
	.doc-md :global(h4) {
		margin: 0.75rem 0 0.25rem !important;
		font-size: var(--hb-text-sm) !important;
		font-weight: 600 !important;
		line-height: 1.4 !important;
	}
	.doc-md :global(p),
	.doc-md :global(ul),
	.doc-md :global(ol) {
		margin-top: 0.25rem !important;
		margin-bottom: 0.25rem !important;
	}
	.lien-ligne {
		width: 100%;
		border: 0;
		background: none;
		font-family: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}
	.lien-ligne:hover .nom {
		color: var(--hb-text);
	}
	.ouvrir {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.5rem;
		margin: 0 -0.5rem;
		border: 0;
		border-radius: var(--hb-radius-md);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		cursor: pointer;
	}
	.ouvrir:hover {
		background: var(--hb-surface-hover);
	}
	.ouvrir.petit {
		gap: 0.5rem;
		margin: 0;
		padding: 0.375rem 0.5rem;
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
	}
	.widget {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.widget.en-briques {
		min-height: 9rem;
		border-radius: var(--hb-radius-md);
		overflow: hidden;
	}
	.apps {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.accords {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		margin-top: auto;
	}
</style>
