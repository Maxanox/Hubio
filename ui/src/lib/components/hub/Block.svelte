<script lang="ts" module>
	// Un bloc de la vue d'ensemble d'un hub. Le bloc est une donnée (sorte,
	// membre, taille, voir docs/hubs.md) ; ce composant, du cadre de
	// confiance, sait dessiner chaque sorte. Les accords qui touchent ce que
	// le bloc montre y apparaissent sur place.
	/** Sous Servo, de deux SVG identiques un seul s'affiche : un numéro par icône. */
	import { n } from '#lib/svg-number.js';
	export { n };
</script>

<script lang="ts">
	import type { PendingRequest, Resolution, Task, WebPageRecord } from '#lib';
	import { placed } from '#lib/file-links.js';
	import { fileUrl, kindOf, parentOf } from '#lib/files.js';
	import {
		memberName,
		docLines,
		when,
		type Hub,
		type HubBlock,
		type HubMember,
		type NameOf,
		type Preview
	} from '#lib/hubs.js';
	import { ink } from '#lib/palette.svelte.js';
	import AppIcon from '../home/AppIcon.svelte';
	import ApprovalRow from './ApprovalRow.svelte';
	import Widget from '../widget/Widget.svelte';
	import Reply from '../Reply.svelte';
	import { tick } from '#lib/tick.js';
	import { boxes } from '#lib/boxes.js';
	import AgendaBlock from '../agenda/AgendaBlock.svelte';
	import SiteMark from './SiteMark.svelte';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import FileIcon from '../files/FileIcon.svelte';
	import TablePeek from '../files/TablePeek.svelte';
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
		pages = [],
		agentName,
		now,
		arranging = false,
		first = false,
		last = false,
		only,
		onopen,
		onitem,
		onthread,
		onpage,
		onask,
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
		/** The pages of its Web tab, the last used first. */
		pages?: WebPageRecord[];
		agentName: NameOf;
		now: Date;
		arranging?: boolean;
		first?: boolean;
		last?: boolean;
		/** Of a list of files, only these: the others have their own tile. */
		only?: string[];
		onopen: (m: HubMember) => void;
		/** Une ligne ou une brique du widget d'une app donne un repère : l'app s'ouvre dessus. */
		onitem?: (app: string, item: string) => void;
		onthread: (task: number) => void;
		/** One of its Web pages, or the Web tab. */
		onpage: (id?: string) => void;
		/** Hubio, in this hub. */
		onask: () => void;
		onresolve: (request: number, decision: Resolution) => void;
		onmove?: (delta: number) => void;
		onresize?: () => void;
		onremove?: () => void;
	} = $props();

	const hostOf = (url: string) => (URL.canParse(url) ? new URL(url).hostname : url);
	const nameOf = (id: string) => agentName(id);
	const m = $derived(block.member);
	const large = $derived(block.size === 'tall' || block.size === 'large');
	const rows = $derived(large ? 14 : 6);

	const title = $derived.by(() => {
		if (m) return memberName(m, nameOf);
		return { resources: 'Files', threads: 'Threads', agents: 'Agents', apps: 'Apps', agenda: 'Agenda', web: 'Web' }[
			block.kind as 'resources' | 'threads' | 'agents' | 'apps' | 'agenda' | 'web'
		];
	});
	const kind = $derived.by(() => {
		if (!m) return `${{ threads: threads.length, web: pages.length }[block.kind as string] || ''}`;
		if (m.kind === 'doc') return 'doc';
		if (m.kind === 'file') return preview?.dir ? 'folder' : 'file';
		if (m.kind === 'view') return 'view';
		return m.kind === 'app' ? 'app' : 'agent';
	});

	/** L'aperçu d'une app qui en publie un (table [preview]). */
	const appPreview = $derived(m?.kind === 'app' ? hub.previews?.[m.target] : undefined);
	/** La taille du widget selon celle du bloc : un bloc haut mais étroit
	 *  garde la vue S (la place en plus reste au widget). */
	const widgetSize = $derived(block.size === 'large' ? 'L' : block.size === 'wide' ? 'M' : 'S');
	/** The last added first. */
	const resources = $derived(
		[...hub.members, ...(hub.docs ?? []).map((d) => ({ kind: 'doc' as const, target: d.path, added_ms: d.added_ms, added_by: d.added_by }))]
			.filter((x) => (x.kind === 'file' || x.kind === 'doc') && (!only || only.includes(x.target)))
			.sort((a, b) => b.added_ms - a.added_ms)
	);
	const iconFor = (r: HubMember) =>
		r.kind === 'doc' ? { name: 'doc.md', dir: false } : { name: r.target, dir: !!hub.folders?.includes(r.target) };
	const apps = $derived(hub.members.filter((x) => x.kind === 'app' || x.kind === 'view'));
	/** Les agents du hub, et ceux qui y travaillent sans en être membres. */
	const agents = $derived.by(() => {
		const ids = new Set(hub.members.filter((x) => x.kind === 'agent').map((x) => x.target));
		for (const t of threads) if (t.agent) ids.add(t.agent);
		return [...ids];
	});
	const live = (t: Task) => t.state === 'running' || t.state === 'suspended';
	const status = (t: Task): string => {
		if (t.state === 'suspended')
			return t.suspended === 'budget'
				? 'paused at its limit'
				: t.suspended === 'paused'
					? 'paused'
					: 'needs your approval';
		return { running: 'running', done: 'done', cancelled: 'stopped', failed: 'failed' }[t.state];
	};
	const sortedThreads = $derived(
		[...threads].sort((a, b) => Number(live(b)) - Number(live(a)) || b.id - a.id)
	);
	const size = (o: number) =>
		o < 1024 ? `${o} B` : o < 1024 * 1024 ? `${Math.round(o / 1024)} KB` : `${(o / 1048576).toFixed(1)} MB`;
	const isWaiting = (t: Task) => pending.some((p) => p.task === (t.turn ?? t.id));

	const fileKind = $derived(m?.kind === 'file' ? kindOf({ name: m.target, dir: !!preview?.dir }) : null);
	/** The picture of a file: itself, or its first page. */
	const picture = $derived(
		m && preview?.exists && (fileKind === 'image' || fileKind === 'pdf')
			? fileUrl({ path: m.target, modified_ms: preview.modified_ms ?? 0 }, large ? 1000 : 560)
			: null
	);
	/** How far a to-do list is, when the whole doc is there to count. */
	const todo = $derived.by(() => {
		if (m?.kind !== 'doc' || !preview?.text || preview.truncated) return null;
		const all = boxes(preview.text);
		return all.length > 1 ? { done: all.filter((b) => b.done).length, all: all.length } : null;
	});

	/** The picture that can't be drawn. */
	let broken = $state<string | null>(null);

	/** The doc goes on below what the block shows: its end fades. */
	let doc = $state<HTMLElement | null>(null);
	let shown = $state(0);
	const cut = $derived(!!doc && shown > 180 && doc.scrollHeight > shown + 4);
	/** Without its title, when the block has it already. */
	const untitled = (text: string) => {
		const [first, ...rest] = text.trimStart().split('\n');
		return /^#\s/.test(first) && first.slice(2).trim() === title ? rest.join('\n').trimStart() : text;
	};

	/** Opens the doc of the block, unless the click was on a link (or a
	 *  pill) inside it: that one opens on its own, alone. */
	function openDoc(e: Event) {
		const target = e.target as Element | null;
		if (target?.closest?.('a[href], button, input')) return;
		// Selecting text in the doc doesn't open it.
		if (e.type === 'click' && !(window.getSelection()?.isCollapsed ?? true)) return;
		if (m) onopen(m);
	}
</script>

<article class={['block-item', block.size, arranging && 'range']}>
	<header class="header">
		<span class="pictogram">
			{#if m?.kind === 'doc'}
				<FileIcon entry={{ name: 'doc.md', dir: false }} />
			{:else if m?.kind === 'file'}
				<FileIcon entry={{ name: m.target, dir: !!preview?.dir }} />
			{:else if m?.kind === 'agent' || block.kind === 'agents'}
				<BotIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'threads'}
				<MessagesSquareIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'agenda'}
				<CalendarIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'web'}
				<GlobeIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else if block.kind === 'resources'}
				<FileTextIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{:else}
				<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} />
			{/if}
		</span>
		{#if m && m.kind !== 'agent'}
			<button class="title link" onclick={() => m && onopen(m)} title="Open">{title}</button>
		{:else if block.kind === 'web'}
			<button class="title link" onclick={() => onpage()} title="Open">{title}</button>
		{:else}
			<span class="title">{title}</span>
		{/if}
		{#if arranging}
			<span class="tools">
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
		{:else if todo}
			<span class="kind" title="{todo.done} of {todo.all} done">{todo.done}/{todo.all}</span>
		{:else if kind}
			<span class="kind">{kind}</span>
		{/if}
	</header>

	<div class="body">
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
				<ul class="list">
					{#each (preview.entries ?? []).slice(0, rows) as e (e.name)}
						<li class="row">
							<FileIcon entry={{ name: e.name, dir: !!e.dir }} />
							<span class="name">{e.name}</span>
							<span class="when">{when(e.modified_ms, now)}</span>
						</li>
					{/each}
				</ul>
				{#if (preview.total ?? 0) > rows}
					<p class="hb-hint">and {(preview.total ?? 0) - rows} more</p>
				{/if}
			{:else if picture && broken !== picture}
				<button class={['picture', fileKind]} onclick={() => m && onopen(m)} title="Open">
					<img src={picture} alt={title} onerror={() => (broken = picture)} />
				</button>
			{:else if preview.cells}
				<button class="table" onclick={() => m && onopen(m)} title="Open">
					<TablePeek cells={preview.cells} rows={large ? 16 : 6} columns={block.size === 'wide' || block.size === 'large' ? 6 : 3} />
				</button>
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
						class={['doc-md', cut && 'cut']}
						bind:clientHeight={shown}
						bind:this={doc}
						role="button"
						tabindex="0"
						title="Open in Docs"
						onclick={(e) => openDoc(e)}
						onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget && (e.preventDefault(), openDoc(e))}
					>
						<Reply preview ontick={(nth, done) => tick(m.target, preview.text ?? '', nth, done)} text={placed(untitled(preview.text), parentOf(m.target) ?? '~')} />
					</div>
				{:else if fileKind === 'code' || fileKind === 'sheet'}
					<pre>{preview.text.split('\n').slice(0, rows + 4).join('\n')}</pre>
				{:else}
					<div class="doc-lines">
						{#each docLines(preview.text, rows) as l, i (i)}
							<p class={[l.title && 'subtitle']}>{l.text}</p>
						{/each}
					</div>
				{/if}
			{:else}
				<p class="hb-hint">{size(preview.size ?? 0)} · modified {when(preview.modified_ms, now)}</p>
			{/if}
		{:else if m && m.kind === 'app' && appPreview}
			<!-- Le widget de l'app (table [widget]) : la carte ou les briques
			     qu'elle donne (widget.set), dessinées par Widget.svelte, et/ou les ressources du hub
			     qu'elle ouvre (listées par le cœur, chacune s'ouvre dans l'app). -->
			{@const card = appPreview.card}
			{@const linked = appPreview.resources}
			{#if card || !linked}
				<div class="widget">
					<Widget card={card} label={appPreview.label} size={widgetSize} updated={appPreview.updated_ms}
						app={m?.target ?? null}
						onopen={(item) => (item && m ? onitem?.(m.target, item) : m && onopen(m))}
					/>
				</div>
			{/if}
			{#if linked}
				{#if linked.length === 0}
					<p class="hb-hint">Nothing in this hub yet. <button class="link" onclick={() => m && onopen(m)}>Open {title}</button></p>
				{/if}
				<ul class="list">
					{#each linked.slice(0, rows) as r (r.kind + r.target)}
						<li>
							<button class="row link-row" onclick={() => onopen(r)}>
								<FileIcon entry={iconFor(r)} />
								<span class="name">{memberName(r, nameOf)}</span>
							</button>
						</li>
					{/each}
				</ul>
				{#if linked.length > rows}
					<p class="hb-hint">and {linked.length - rows} more</p>
				{/if}
			{/if}
		{:else if m && (m.kind === 'app' || m.kind === 'view')}
			<button class="open" onclick={() => m && onopen(m)}>
				<AppIcon id={m.target.split('#')[0]} kind="app" />
				<span class="flex min-w-0 flex-col text-left">
					<span class="name strong">{title}</span>
					<span class="hb-hint">Open in this hub</span>
				</span>
			</button>
		{:else if m && m.kind === 'agent'}
			{@const own = threads.filter((t) => t.agent === m?.target)}
			<p class="hb-text">
				{#if own.filter(live).length > 0}
					{own.filter(live).length} thread(s) running in this hub.
				{:else if own.length > 0}
					{own.length} thread(s) in this hub, nothing running.
				{:else}
					No thread in this hub yet.
				{/if}
			</p>
		{:else if block.kind === 'resources'}
			{#if resources.length === 0}
				<p class="hb-hint">No files yet. “Add” puts some here.</p>
			{/if}
			<ul class="list">
				{#each resources as r (r.kind + r.target)}
					<li>
						<button class="row clickable" onclick={() => onopen(r)}>
							<FileIcon entry={iconFor(r)} />
							<span class="name">{memberName(r, nameOf)}</span>
							<span class="when">{when(r.added_ms, now)}</span>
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
					<button class="open small" onclick={() => onopen(a)}>
						<AppIcon id={a.target.split('#')[0]} kind="app" size="sm" />
						<span class="name">{memberName(a, nameOf)}</span>
					</button>
				{/each}
			</div>
		{:else if block.kind === 'agents'}
			{#if agents.length === 0}
				<p class="hb-hint">No agent has worked here yet.</p>
			{/if}
			<ul class="list">
				{#each agents as a (a)}
					{@const own = threads.filter((t) => t.agent === a && live(t)).length}
					<li class="row">
						<AppIcon id={a} kind="agent" size="xs" />
						<span class="name">{agentName(a) ?? a}</span>
						<span class="when">{own > 0 ? `${own} running` : ''}</span>
					</li>
				{/each}
			</ul>
		{:else if block.kind === 'agenda'}
			<AgendaBlock rows={large ? 9 : 3} wide={block.size === 'wide' || block.size === 'large'} hub={hub.id} />
		{:else if block.kind === 'web'}
			{#if pages.length === 0}
				<p class="hb-hint">The pages you open in this hub stay here.</p>
				<button class="hb-btn start" onclick={() => onpage()}>Open a page</button>
			{/if}
			<ul class="list">
				{#each pages.slice(0, large ? 12 : 5) as p (p.id)}
					<li>
						<button class="row clickable" onclick={() => onpage(p.id)}>
							<SiteMark host={hostOf(p.url)} />
							<span class="name">{p.name || p.title || hostOf(p.url)}</span>
							<span class="when">{when(p.used_ms, now)}</span>
						</button>
					</li>
				{/each}
			</ul>
		{:else if block.kind === 'threads'}
			{#if threads.length === 0}
				<p class="hb-hint">Work you hand to Hubio here shows up in this block.</p>
				<button class="hb-btn start" onclick={onask}>Ask for something</button>
			{/if}
			<ul class="list">
				{#each sortedThreads.slice(0, large ? 10 : 5) as t (t.id)}
					<li>
						<button class="row clickable" onclick={() => onthread(t.id)}>
							<AppIcon id={t.agent ?? ''} kind="agent" size="xs" />
							<span class="name">{threadTitle(t)}</span>
							<span class={['when', isWaiting(t) && 'hot']}>{status(t)}</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}

		{#if pending.length > 0}
			<div class="approvals">
				{#each pending as p (p.request)}
					<ApprovalRow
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
	.block-item {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		min-width: 0;
		min-height: 12rem;
		padding: 0.875rem 1rem 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		border: 1px solid var(--hb-line);
		overflow: hidden;
	}
	.block-item.wide {
		grid-column: span 2;
	}
	.block-item.tall {
		grid-row: span 2;
	}
	.block-item.large {
		grid-column: span 2;
		grid-row: span 2;
	}
	.block-item.range {
		border-style: dashed;
		border-color: var(--hb-line-strong);
	}
	.header {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-height: 1.875rem;
	}
	.pictogram {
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
	.title {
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
	.link {
		cursor: pointer;
	}
	.link:hover {
		text-decoration: underline;
		text-decoration-color: var(--hb-line-strong);
	}
	.kind {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.tools {
		display: flex;
		gap: 0.125rem;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		min-height: 0;
		flex: 1;
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	.row {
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
	.clickable {
		cursor: pointer;
	}
	.clickable:hover,
	.clickable:focus-visible {
		background: var(--hb-surface-hover);
		outline: none;
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.strong {
		font-weight: 600;
	}
	.when {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.hot {
		color: var(--hb-warn);
	}
	.start {
		align-self: flex-start;
	}
	/* The page or the picture fills the bottom of its block. */
	.picture {
		position: relative;
		flex: 1;
		min-height: 9rem;
		margin: 0 -1rem -1rem;
		padding: 0;
		border: 0;
		background: none;
		overflow: hidden;
		cursor: pointer;
	}
	.picture img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	/* A sheet of paper: its top, a little apart from the edges. */
	.picture.pdf img {
		left: 1rem;
		width: calc(100% - 2rem);
		object-position: top;
		border-radius: var(--hb-radius-sm) var(--hb-radius-sm) 0 0;
	}
	.table {
		display: block;
		width: 100%;
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		text-align: left;
		cursor: pointer;
	}
	.table:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
		border-radius: var(--hb-radius-sm);
	}
	pre {
		margin: 0;
		overflow: hidden;
		font-family: var(--hb-font-mono);
		font-size: var(--hb-text-xs);
		line-height: 1.6;
		color: var(--hb-text-2);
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
	.doc-lines .subtitle {
		margin-top: 0.25rem;
		font-weight: 600;
		color: var(--hb-text);
	}
	.doc-md {
		position: relative;
		display: block;
		width: 100%;
		/* The start of the doc, not all of it: a long one pushed the rest of
		   the overview, and what waits for an answer, out of sight. */
		max-height: 12rem;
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
	.tall .doc-md,
	.large .doc-md {
		max-height: 30rem;
	}
	.doc-md.cut::after {
		content: '';
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 4rem;
		background: linear-gradient(to bottom, transparent, var(--hb-panel));
		pointer-events: none;
	}
	.doc-md :global(th),
	.doc-md :global(td) {
		padding: 0.375rem 0.75rem !important;
		font-size: var(--hb-text-sm) !important;
	}
	.doc-md :global(.reply-md) {
		/* Its last margin is part of the box, or the last line is cut. */
		margin-bottom: 0;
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
	/* No margin above: it pushed the last line out of the box. */
	.doc-md :global(.reply-md > *:first-child) {
		margin-top: 0 !important;
	}
	.link-row {
		width: 100%;
		border: 0;
		background: none;
		font-family: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}
	.link-row:hover .name {
		color: var(--hb-text);
	}
	.open {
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
	.open:hover {
		background: var(--hb-surface-hover);
	}
	.open.small {
		gap: 0.5rem;
		margin: 0;
		padding: 0.375rem 0.5rem;
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
	}
	.widget {
		display: flex;
		flex: 1;
		min-height: 9rem;
		border-radius: var(--hb-radius-md);
		overflow: hidden;
	}
	.apps {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.approvals {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
	}
</style>
