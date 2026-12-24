<script lang="ts">
	// Le chat d'un thread : un thread est un sous-agent lancé par Hubio
	// (décision 31), et son chat est le même que celui de Hubio. Chaque tour
	// (la demande que Hubio lui a confiée, puis chaque message écrit dedans)
	// s'affiche comme un échange avec Hubio : la demande en bulle, puis ce
	// que l'agent fait (étapes, accords, questions) et sa réponse. Un message
	// qui visait un autre sujet est renvoyé à Hubio, qui le confie au bon
	// thread : le chat dit où il est allé. Ce que l'agent a fait en détail
	// (l'audit de ses tours) se déplie sous l'en-tête.
	import { tick, untrack } from 'svelte';
	import { core, isConnected, type AuditEntry, type Change, type PendingRequest, type Task } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { running, turns } from '#lib/threads.js';
	import { threadTitle } from '#lib/thread-list.js';
	import AppIcon from './AppIcon.svelte';
	import ExchangeView from '#lib/components/ExchangeView.svelte';
	import FeedStatus from '#lib/components/FeedStatus.svelte';
	import { currentWork, showList } from '#lib/todo-lists.js';
	import RequestText from '#lib/components/RequestText.svelte';
	import SelectionReply from '#lib/components/SelectionReply.svelte';
	import ReplyChips from '#lib/components/ReplyChips.svelte';
	import { composeReplies, type Passage, type QuotedReply } from '#lib/quotes.js';
	import AgentLog from '#lib/components/AgentLog.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import { n } from '../hub/Block.svelte';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import CornerDownRightIcon from '@lucide/svelte/icons/corner-down-right';
	import { ink } from '#lib/palette.svelte.js';
	import { autogrow } from '#lib/autogrow.js';

	let {
		task,
		pending,
		agentName,
		onclose,
		onchange,
		onopen,
		embedded = false,
		onback
	}: {
		task: Task;
		pending: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		onclose: () => void;
		onchange: () => void;
		/** Ouvre un autre thread (celui où Hubio a confié un message renvoyé). */
		onopen?: (id: number) => void;
		/** Montré dans la carte des threads de Hubio (Super+K) plutôt que par-dessus
		 *  la page : pas de voile, un retour à la liste, le champ flottant. */
		embedded?: boolean;
		/** Revenir à la liste des threads (seulement incrusté). */
		onback?: () => void;
	} = $props();
	let input = $state(false);

	/** Le thread : sa tâche de départ, puis chaque message écrit dedans. */
	const root = $derived(
		task.follows !== undefined ? (session.tasks.find((t) => t.id === task.follows) ?? task) : task
	);
	const feed = $derived(turns(session.tasks, root.id).length ? turns(session.tasks, root.id) : [root]);
	/** Le tour qui travaille encore (sinon le dernier) : c'est lui qu'on met en pause ou qu'on arrête. */
	const last = $derived(running(feed) ?? root);
	const live = $derived(last.state === 'running' || last.state === 'suspended');
	const title = (id?: number) => {
		const t = session.tasks.find((x) => x.id === id);
		return t ? threadTitle(t) : id !== undefined ? `Thread #${id}` : '';
	};
	const agentLabel = $derived(agentName(root.agent) ?? 'Agent');
	/** The work of an agent that runs elsewhere: the user writes to it there. */
	const outside = $derived(isConnected(root.agent));
	/** Le chat : chaque tour du thread, comme un échange avec Hubio. */
	const exchanges = $derived(session.exchangesOf(root.id));
	// Tant que le chat est ouvert, la session lit les fils de ses tours.
	$effect(() => session.followThread(root.id));
	// Open is read: lists drop the thread's "new" dot. Asked on open, then
	// when it stops working while open (an answer, an end, a request), not
	// at every step. Keyed by thread: this view can switch thread in place.
	let seenAsked = { root: 0, seq: 0 };
	$effect(() => {
		if (live && last.state === 'running' && seenAsked.root === root.id) return;
		const newest = Math.max(...feed.map((t) => t.last));
		if (seenAsked.root === root.id && newest <= seenAsked.seq) return;
		if ((root.seen ?? 0) >= newest) return;
		seenAsked = { root: root.id, seq: newest };
		core.markThreadSeen(root.id).then(() => session.refresh(), () => {});
	});

	/** Ce que l'agent a fait (l'audit de ses tours), déplié à la demande. */
	let activity: AuditEntry[] | null = $state(null);
	async function showActivity() {
		if (activity) return (activity = null);
		try {
			activity = await core.threadActivity(root.id);
		} catch (e) {
			error = (e as Error).message;
		}
	}
	/** Qui a écrit la demande d'un tour, quand ce n'est pas l'utilisateur. */
	const author = (t: Task) => {
		// Who handed the work over: Hubio, or a connected agent.
		const parent = session.tasks.find((p) => p.id === t.parent)?.agent;
		const from = isConnected(parent) ? (agentName(parent) ?? 'A connected agent') : 'Hubio';
		return outside ? `Asked in ${agentLabel}` : t.follows === undefined ? `${from} asked` : t.written_by === 'orchestrator' ? `${from} passed this on` : undefined;
	};

	let error = $state('');
	let message = $state('');
	let sending = $state(false);

	async function act(action: () => Promise<unknown>) {
		error = '';
		try {
			await action();
		} catch (e) {
			error = (e as Error).message;
		}
		onchange();
	}

	/** The replies to passages of this thread, sent with the next message
	 *  (the core already gives it the thread's labels). */
	let allReplies: QuotedReply[] = $state([]);
	const replies = $derived(allReplies.filter((r) => r.conversation === String(root.id)));
	let selection: ReturnType<typeof SelectionReply> | undefined = $state();
	let messageField: HTMLTextAreaElement | undefined = $state();
	let replyKey = 0;
	function addReply(p: Passage, reply: string) {
		allReplies = [...allReplies, { ...p, reply, key: replyKey++, conversation: String(root.id) }];
		tick().then(() => messageField?.focus());
	}
	const dropReplies = (keys: number[]) => (allReplies = allReplies.filter((r) => !keys.includes(r.key)));

	async function write() {
		if (sending) return;
		selection?.commit();
		const quoted = replies;
		const text = composeReplies(quoted, message.trim());
		if (!text) return;
		sending = true;
		error = '';
		try {
			await core.writeToThread(root.id, text);
			message = '';
			dropReplies(quoted.map((r) => r.key));
			await session.refresh();
			atBottom();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			sending = false;
		}
		onchange();
	}

	/** Asks again what failed. */
	async function retry(text: string) {
		if (sending) return;
		sending = true;
		error = '';
		try {
			await core.writeToThread(root.id, text);
			await session.refresh();
			atBottom();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			sending = false;
		}
		onchange();
	}

	/**
	 * « Undo changes » ouvre la liste des changements du thread (les
	 * écritures de ses tours, la réponse la plus récente d'abord) : on en
	 * défait un, ceux d'une réponse, ou tous. Ce qui a été défait (ou
	 * l'erreur) s'affiche au-dessus de la liste.
	 */
	let changes: Change[] | null = $state(null);
	let undone: { rows: string[]; error?: string } | null = $state(null);
	let undoing = $state(false);
	// Un autre thread ouvert : la liste et le résultat ne le suivent pas.
	// (racine est recalculée à chaque rafraîchissement : on compare l'id.)
	const rootId = $derived(root.id);
	$effect(() => {
		void rootId;
		changes = null;
		undone = null;
	});
	/** Les changements groupés par réponse, la plus récente d'abord. */
	const byReply = $derived.by(() => {
		const groups = new Map<number, Change[]>();
		for (const c of changes ?? []) groups.set(c.task, [...(groups.get(c.task) ?? []), c]);
		return [...groups.entries()]
			.sort(([a], [b]) => b - a)
			.map(([task, list]) => ({ task, list: [...list].reverse() }));
	});
	const toUndo = (list: Change[]) => list.some((c) => !c.undone);

	async function showChanges() {
		if (changes) {
			changes = null;
			undone = null;
			return;
		}
		try {
			changes = await core.listChanges(root.id);
		} catch (e) {
			error = (e as Error).message;
		}
	}
	/** Défait des réponses entières (`op` absent) ou un seul changement. */
	async function undo(targets: { task: number; op?: string }[]) {
		if (undoing) return;
		undoing = true;
		undone = null;
		const rows: string[] = [];
		try {
			for (const c of targets) rows.push(...(await core.undoTask(c.task, c.op)));
			undone = { rows };
		} catch (e) {
			undone = { rows, error: (e as Error).message };
		} finally {
			undoing = false;
		}
		changes = await core.listChanges(root.id).catch(() => changes);
		if (activity) activity = await core.threadActivity(root.id).catch(() => activity);
		onchange();
	}
	const undoAll = () => undo(byReply.filter((g) => toUndo(g.list)).map((g) => ({ task: g.task })));

	/** Le changement en clair : ce que l'agent a fait au fichier. */
	function describe(c: Change): { verb: string; detail: string } {
		if (c.undo.op === 'move_back') return { verb: 'Moved', detail: `${c.undo.to} → ${c.undo.from}` };
		if (c.undo.op === 'remove') return { verb: 'Created', detail: c.undo.path };
		if (c.undo.op === 'revert') return { verb: 'Edited', detail: c.undo.path };
		// Une app, un hub : la phrase du cœur (« created the hub “Maths” »).
		const [verb, ...rest] = (c.what ?? c.undo.op).split(' ');
		return { verb: verb.charAt(0).toUpperCase() + verb.slice(1), detail: rest.join(' ') };
	}
	/** La réponse d'un tour : la demande qui l'a lancée. */
	const requestOf = (task: number) => session.tasks.find((t) => t.id === task)?.description ?? `Reply #${task}`;

	function shortcutKey(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			write();
		}
	}

	let defile: HTMLElement | undefined = $state();
	/** Scrolled up past this many pixels: where the agent is shows above the field. */
	const THRESHOLD = 160;
	let far = $state(false);
	function measure() {
		if (defile) far = defile.scrollHeight - defile.scrollTop - defile.clientHeight > THRESHOLD;
	}
	function toLatest() {
		defile?.scrollTo({ top: defile.scrollHeight });
		far = false;
	}
	/** What changes the height of the chat: follow it when already at the
	 *  bottom, stay where the user is reading otherwise. */
	const growth = $derived(
		exchanges
			.map((e) => `${e.reply.length}:${e.steps.length}:${e.task.state}:${Math.max(0, ...e.lists.map((l) => l.list.updated))}`)
			.join()
	);
	let grown = '';
	let settled = false;
	$effect(() => {
		// A thread starts where it opens, at the top: its replies arriving
		// just after (the first growth) are not something new to follow.
		const same = grown.startsWith(`${root.id}|`);
		grown = `${root.id}|${growth}`;
		const follow = same && settled && !untrack(() => far);
		settled = same;
		const t = setTimeout(() => (follow ? toLatest() : measure()), 0);
		return () => clearTimeout(t);
	});
	const work = $derived(live ? currentWork(exchanges.find((e) => e.task.id === last.id)?.lists ?? []) : undefined);
	/** Descend en bas du fil (après un message : son fil se charge à part). */
	function atBottom() {
		for (const ms of [50, 400, 1200]) setTimeout(() => defile?.scrollTo({ top: defile.scrollHeight }), ms);
	}
</script>

{#if !embedded}
	<div class="scrim hb-scrim-in" role="presentation" data-keep-conversation onclick={onclose}></div>
{/if}
<aside class={['panel', embedded ? 'embedded' : 'hb-panel-in']} data-keep-conversation aria-label="Thread {root.id}">
	{#if embedded}
		<div class="back">
			<button class="hb-btn quiet" onclick={onback}>
				<ArrowLeftIcon class="size-3.5" color={ink.text} data-n={n()} /> Threads
			</button>
		</div>
	{/if}
	<div class={['defile', embedded && 'hb-chat-feed']} data-feed bind:this={defile} onscroll={measure}>
		<header class="header">
			<AppIcon id={root.agent ?? ''} kind="agent" size="sm" />
			<div class="min-w-0 flex-1">
				<p class="origin">{agentName(root.agent) ?? 'No agent'} · thread #{root.id}</p>
				<h2 title={root.description}>{threadTitle(root)}</h2>
			</div>
			{#if !embedded}
				<button class="close" onclick={onclose} aria-label="Close">
					<XIcon class="size-4" color={ink.muted} />
				</button>
			{/if}
		</header>

		<div class="flex flex-wrap gap-2">
			{#if live && last.suspended === 'paused'}
				<button class="action" onclick={() => act(() => core.resumeTask(last.id))}>Resume</button>
			{/if}
			{#if live}
				<button class="action danger" onclick={() => act(() => core.cancelTask(last.id))}>Stop</button>
			{:else}
				<button
					class="action"
					title="See the changes this agent made (files, apps, hubs), and undo some or all of them"
					aria-expanded={changes !== null}
					onclick={showChanges}>{changes ? 'Hide changes' : 'Undo changes'}</button
				>
			{/if}
			<button class="action" aria-expanded={activity !== null} onclick={showActivity}>
				{activity ? 'Hide what it did' : 'What it did'}
			</button>
		</div>
		{#if changes && !live}
			<div class="changes">
				{#if undone}
					<div class="undone" role="status">
						{#if undone.rows.length}
							<p>{undone.rows.length === 1 ? '1 change undone' : `${undone.rows.length} changes undone`}</p>
							<ul>
								{#each undone.rows as row, i (i)}<li>{row}</li>{/each}
							</ul>
						{:else if !undone.error}
							<p>Nothing left to undo.</p>
						{/if}
						{#if undone.error}<p class="error">{undone.error}</p>{/if}
					</div>
				{/if}
				{#if !byReply.length}
					<p class="empty">This thread made no changes that can be undone.</p>
				{:else}
					<div class="head">
						<p>Changes</p>
						{#if byReply.some((g) => toUndo(g.list))}
							<button class="action" disabled={undoing} onclick={undoAll}>Undo all</button>
						{/if}
					</div>
					{#each byReply as g (g.task)}
						<div class="group">
							<div class="head">
								<p class="reply" title={requestOf(g.task)}>{requestOf(g.task)}</p>
								{#if byReply.length > 1 && toUndo(g.list)}
									<button class="link" disabled={undoing} onclick={() => undo([{ task: g.task }])}
										>Undo this reply</button
									>
								{/if}
							</div>
							<ul>
								{#each g.list as c (c.op)}
									{@const d = describe(c)}
									<li class={c.undone ? 'done' : ''}>
										<span class="verb">{d.verb}</span>
										<span class="path" title={d.detail}>{d.detail}</span>
										{#if c.undone}
											<span class="status">Undone</span>
										{:else}
											<button
												class="link"
												disabled={undoing}
												onclick={() => undo([{ task: c.task, op: c.op }])}>Undo</button
											>
										{/if}
									</li>
								{/each}
							</ul>
						</div>
					{/each}
				{/if}
			</div>
		{/if}
		{#if activity}
			<AgentLog entries={activity} {agentName} />
		{/if}

		<div class="chat">
			{#each exchanges as ex, i (ex.task.id)}
				{#if ex.task.redirected !== undefined}
					{@const turn = ex.task}
					<div class="flex flex-col gap-2">
						<p class="bubble" data-quotable={turn.id}><RequestText text={turn.description} onthread={(id) => onopen?.(id)} /></p>
						<div class="referral">
							<CornerDownRightIcon class="size-3.5 flex-none" color={ink.muted} />
							<div class="min-w-0">
								<p>{turn.redirected}</p>
								<p class="where">
									{#if turn.routed_to !== undefined}
										Hubio gave it to
										<button class="hb-object" onclick={() => onopen?.(turn.routed_to!)}
											>{title(turn.routed_to)}</button
										>
									{:else if turn.state === 'running' || turn.state === 'suspended'}
										Passed to Hubio…
									{:else}
										Passed to Hubio: see its reply in your conversation.
									{/if}
								</p>
							</div>
						</div>
					</div>
				{:else}
					<ExchangeView
						{ex}
						agent={agentLabel}
						author={author(ex.task)}
						last={outside && ex.task.id === last.id}
						{agentName}
						onthread={(id) => onopen?.(id)}
						onretry={!outside && i === exchanges.length - 1 ? retry : undefined}
					/>
				{/if}
			{/each}
		</div>
		{#key root.id}
			<SelectionReply bind:this={selection} feed={defile} onreply={addReply} />
		{/key}
	</div>
	{#if far}
		<div class="floating">
			<div>
				<FeedStatus {work} working={last.state === 'running'} agent={agentLabel} ondown={toLatest} onlist={(id) => showList(defile, id)} />
			</div>
		</div>
	{/if}

	{#if outside}
		<p class="outside">{agentLabel} works from its own app: write to it there. You approve, stop and undo here.</p>
	{:else}
	<form
		class={[embedded ? 'hb-float-input hb-chat-field' : 'write', embedded && input && 'focus', replies.length > 0 && 'has-replies']}
		onsubmit={(e) => {
			e.preventDefault();
			write();
		}}
	>
		<ReplyChips {replies} onremove={(key) => dropReplies([key])} />
		<textarea
			bind:this={messageField}
			class={embedded ? '' : 'hb-input'}
			rows="1"
			placeholder={embedded ? `Reply to ${agentName(root.agent) ?? 'this thread'}…` : 'Write to this thread…'}
			bind:value={message}
			use:autogrow={{ value: message }}
			onkeydown={shortcutKey}
			onfocus={() => (input = true)}
			onblur={() => (input = false)}
			disabled={sending}
		></textarea>
		<button class={embedded ? 'send' : 'hb-btn primary icon'} type="submit" disabled={(!message.trim() && replies.length === 0) || sending} aria-label="Send">
			<ArrowUpIcon class="size-4" color={ink.onLight} />
		</button>
	</form>
	{/if}
	{#if error}<p class="error">{error}</p>{/if}
</aside>

<style>
	.outside {
		padding: 0.75rem 1rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.scrim {
		position: fixed;
		inset: 0;
		background: var(--hb-scrim);
		z-index: 25;
	}
	.panel {
		position: fixed;
		top: 0;
		right: 0;
		bottom: 0;
		width: min(34rem, 100vw);
		z-index: 26;
		display: flex;
		flex-direction: column;
		color: var(--hb-text);
		background: var(--hb-panel);
		border-left: 1px solid var(--hb-line-strong);
	}
	/* Dans la carte des threads de Hubio : elle prend toute la carte. */
	.panel.embedded {
		position: static;
		width: auto;
		flex: 1;
		min-height: 0;
		background: transparent;
		border: 0;
	}
	.back {
		flex: none;
		padding: 0.625rem 0.75rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.back .hb-btn {
		height: 1.75rem;
		padding: 0 0.625rem 0 0.5rem;
		gap: 0.375rem;
		font-size: var(--hb-text-sm);
		background: var(--hb-surface-hover);
	}
	.embedded .defile {
		/* Colonne de lecture centrée (.hb-chat-fil du thème). */
		padding: 1rem max(1.125rem, calc((100% - var(--hb-chat-col)) / 2));
	}
	.defile {
		/* The reply field of a selected passage is placed in it. */
		position: relative;
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		padding: 1.5rem;
		overflow-y: auto;
	}
	/* Le fil défile : aucun bloc ne doit se tasser pour tenir dans la hauteur. */
	.defile > :global(*) {
		flex: none;
	}
	/* Over the bottom of the chat, just above the field, taking no height. */
	.floating {
		position: relative;
		flex: none;
		height: 0;
		z-index: 1;
	}
	.floating > div {
		position: absolute;
		left: 0.75rem;
		right: 0.75rem;
		bottom: 0.625rem;
		display: flex;
		justify-content: center;
		pointer-events: none;
	}
	/* Le champ reste en bas du panneau, sous le fil qui défile. */
	.write {
		flex: none;
		display: flex;
		align-items: flex-end;
		gap: 0.5rem;
		padding: 0.875rem 1.5rem 1rem;
		border-top: 1px solid var(--hb-line);
	}
	.write.has-replies {
		flex-wrap: wrap;
	}
	.write textarea {
		min-height: 2.25rem;
		resize: none;
	}
	.write .hb-btn {
		height: 2.25rem;
		width: 2.25rem;
	}
	.panel > .error {
		padding: 0 1.5rem 1rem;
	}
	.chat {
		display: flex;
		flex-direction: column;
		gap: 1.5rem;
	}
	/* La bulle d'un message renvoyé, comme celle d'une demande. */
	.bubble {
		align-self: flex-end;
		max-width: 85%;
		margin: 0;
		padding: 0.5rem 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-md);
		line-height: 1.5;
		white-space: pre-wrap;
		overflow-wrap: break-word;
	}
	.bubble :global(.hb-object) {
		white-space: normal;
	}
	/* Le message visait un autre sujet : renvoyé à Hubio, et où il est allé. */
	.referral {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		padding-left: 0.25rem;
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-2);
	}
	.referral :global(svg) {
		margin-top: 0.2rem;
	}
	.referral .where {
		margin-top: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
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
	.origin {
		margin-bottom: 0.125rem;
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
	.action:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.changes {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 0.75rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
	}
	.changes .head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
		color: var(--hb-text-2);
	}
	.changes .reply {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.changes .empty {
		color: var(--hb-text-3);
	}
	.group ul {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.25rem;
	}
	.group li {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
	}
	.group li.done .path,
	.group li.done .verb {
		color: var(--hb-text-3);
		text-decoration: line-through;
	}
	.group .verb {
		flex: none;
		color: var(--hb-text-2);
	}
	.group .path {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text);
	}
	.group .status {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.link {
		flex: none;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-accent);
		cursor: pointer;
	}
	.link:hover {
		text-decoration: underline;
	}
	.link:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.undone {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		padding: 0.5rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.undone ul {
		margin: 0;
		padding-left: 1rem;
		list-style: disc;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.action:hover {
		background: var(--hb-surface-hover);
	}
	.action.danger {
		border-color: transparent;
		background: var(--hb-danger-soft);
		color: var(--hb-danger);
	}
	.action.danger:hover {
		background: var(--hb-danger-soft);
	}
</style>
