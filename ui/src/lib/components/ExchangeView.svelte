<script lang="ts" module>
	// Les échanges déjà montrés : un échange n'entre en scène qu'une fois, à
	// sa création. Revenir sur une page ne rejoue pas l'entrée de toute la
	// conversation (un fondu de cette taille coûte cher en rendu logiciel).
	const shownOnce = new Set<number>();
</script>

<script lang="ts">
	import { keptOffCloud } from '#lib/threads.js';
	import ModelSetup from './ModelSetup.svelte';
	import { untrack } from 'svelte';
	import { resolve } from '$app/paths';
	// Un échange d'une conversation avec Hubio ou l'un de ses sous-agents (un
	// thread, décision 31 : le même chat) : la demande (une bulle), puis
	// ce que Hubio en fait, dans l'ordre : la notation du thread qui l'a
	// réveillé, sa liste de tâches, sa réponse, ses questions, les accords
	// qu'il attend, ce qu'il fait en ce moment, les threads qu'il a lancés.
	// Le même rendu à l'accueil, dans un hub et dans la conversation dépliée.
	import CheckIcon from '@lucide/svelte/icons/check';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import { copyText } from '#lib/clipboard.js';
	import { stripTags } from '#lib/objects.js';
	import { ink } from '#lib/palette.svelte.js';
	import { core, type PendingRequest, type Resolution } from '#lib';
	import type { Exchange } from '#lib/exchange.js';
	import { session } from '#lib/session.svelte.js';
	import { listTitle, showList } from '#lib/todo-lists.js';
	import ApprovalRow from './hub/ApprovalRow.svelte';
	import TodoCard from './TodoCard.svelte';
	import WakeNote from './WakeNote.svelte';
	import HubMessageNote from './HubMessageNote.svelte';
	import ChoiceCard from './ChoiceCard.svelte';
	import Activity from './Activity.svelte';
	import StepList from './StepList.svelte';
	import Reply from './Reply.svelte';
	import RequestText from './RequestText.svelte';
	import ThreadNote from './ThreadNote.svelte';
	import MadeApps from './MadeApps.svelte';
	import WebFormOffer from './WebFormOffer.svelte';

	let {
		ex,
		waiting,
		approvals,
		agentName,
		onthread,
		onresolve,
		onstop,
		onretry,
		agent = 'Hubio',
		author,
		last = false
	}: {
		ex: Exchange;
		/** The last exchange of the conversation. */
		last?: boolean;
		/** Qui répond : Hubio, ou le sous-agent du thread. */
		agent?: string;
		/** Qui a écrit la demande quand ce n'est pas l'utilisateur (Hubio confie
		 *  la première demande d'un thread). */
		author?: string;
		/**
		 * Les tâches qui attendent un accord, les accords, et de quoi y répondre :
		 * ils s'affichent sur place, là où on regarde. Par défaut ceux de la
		 * session (toute conversation avec Hubio les montre).
		 */
		waiting?: Set<number>;
		approvals?: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		onthread: (task: number) => void;
		onresolve?: (request: number, decision: Resolution) => void;
		/** Retirer une demande de la file d'attente. */
		onstop?: (task: number) => void;
		/** Asks the same again (the last reply, if it failed). */
		onretry?: (text: string) => void;
	} = $props();

	// Les souvenirs retenus pendant cette réponse (memory_save réussi).
	const notes = $derived(
		ex.steps.filter((s) => s.tool === 'memory_save' && s.status === 'done' && s.detail && s.memory !== 'known')
	);

	let copied = $state(false);
	async function copyReply() {
		if (!await copyText(stripTags(ex.reply))) return;
		copied = true;
		setTimeout(() => (copied = false), 1600);
	}
	/** The profile fields filled during this reply (from the tool's event). */
	const profileNotes = $derived(ex.steps.filter((s) => s.profile));

	/** The page whose form Hubio offered to fill, in the last reply only: an
	 *  older offer is no longer about what is on screen. */
	const form = $derived(last ? ex.steps.findLast((s) => s.form)?.form : undefined);

	/** A message Hubio sent from another hub: its words, not the user's. */
	const message = $derived(ex.task.message);
	/** Woken by the answer to a message sent to another hub, not by a thread. */
	const answered = $derived(ex.wake?.find((t) => t.message));

	const entering = untrack(() => ex.working && !shownOnce.has(ex.task.id));
	untrack(() => shownOnce.add(ex.task.id));
	const reply = $derived(onresolve ?? session.resolveRequest);
	const mine = $derived((approvals ?? session.pending).filter((a) => a.task === ex.task.id));
	const awaiting = $derived((waiting ?? session.waitingTasks).has(ex.task.id) && mine.length > 0);
	/** En pause à sa limite d'une réponse (Settings › Limits). */
	const atItsLimit = $derived(ex.task.exhausted !== undefined && ex.working);
	let resumeError = $state('');
	async function resumeWork() {
		resumeError = '';
		try {
			await core.continueTask(ex.task.id);
			await session.refresh();
		} catch (e) {
			resumeError = (e as Error).message;
		}
	}

	/** Asked again as it is, in the user's name: not with quoted passages,
	 *  whose labels went with the first request, nor a routine's request,
	 *  which may not be the user's own words. */
	const retryable = $derived(!ex.wake && !message && !ex.task.routine && !/^>/m.test(ex.task.description));

	/** Who sent the request, when it is not the user typing it. */
	const sender = $derived(author ?? (ex.task.routine ? `Routine · ${ex.task.routine}` : undefined));
</script>

<div class={['exchange', entering && 'hb-enter']} data-exchange={ex.task.id}>
	{#if !ex.wake}
		{#if message?.from_agent}
			<button class="author from" title="Open its thread" onclick={() => onthread(message.from_task)}>
				From <b>{message.from_agent}</b>, a connected agent
			</button>
		{:else if message}
			<button class="author from" title="Open that conversation" onclick={() => session.openConversation(message.from_hub)}>
				From Hubio in <b>{session.hubName(message.from_hub)}</b>
			</button>
		{:else if sender}<p class="author">{sender}</p>{/if}
		<p class={['request', (sender || message) && 'delegated']} data-quotable={/^>/m.test(ex.task.description) || sender || message ? ex.task.id : ''}><RequestText text={ex.task.description} {onthread} /></p>
	{/if}
	<div class="reply">
		{#if answered}<HubMessageNote message={answered} back />
		{:else if ex.wake}<WakeNote threads={ex.wake} onopen={onthread} />{/if}
		{#each ex.lists as l (l.list.id)}
			{#if l.moved}
				<button class="moved" title="Go to this list" onclick={(e) => showList(e.currentTarget.closest<HTMLElement>('[data-feed]') ?? undefined, l.list.id)}>
					<span class="moved-title">{listTitle(l.list)}</span> · picked up again below
				</button>
			{:else}
				<TodoCard list={l.list} resumed={l.resumed} frozen={!ex.working} />
			{/if}
		{/each}
		<StepList steps={ex.steps} working={ex.working} n={ex.task.id} />
		{#if ex.reply}<div data-quotable={ex.task.id}><Reply text={ex.reply} streaming={ex.working} {onthread} /></div>{/if}
		<!-- Ce que Hubio a retenu : tiré de l'événement de l'outil (memory_save
		     réussi), jamais de son texte. Se corrige ou s'oublie dans Settings › Memory. -->
		{#each notes as s (s.key)}
			<p class="note">
				Noted: {s.detail}
				{#if s.memory === 'not_recalled'}(not recalled automatically){/if}
				· <a class="link" href={resolve('/settings') + '?section=memory'}>Memory</a>
			</p>
		{/each}
		{#if profileNotes.length}
			<p class="note">
				Saved in your profile: {profileNotes.map((s) => s.profile).join(', ')}
				· <a class="link" href={resolve('/settings') + '?section=profile'}>Profile</a>
			</p>
		{/if}
		{#if form}
			{#key form}<WebFormOffer page={form} />{/key}
		{/if}
		{#if ex.compacted && !ex.working}
			<!-- Rien n'a disparu de l'écran : seul ce que le modèle relit a été résumé. -->
			<p class="note">{agent} summarized the earlier conversation to keep it in the model's memory.</p>
		{/if}
		{#each [ex.task, ...ex.threads] as t (t.id)}
			{#each t.questions ?? [] as q (q.request)}
				<ChoiceCard
					question={q}
					title={t.id === ex.task.id ? undefined : t.description}
					frozen={['done', 'cancelled', 'failed'].includes(t.state)}
				/>
			{/each}
		{/each}
		{#if atItsLimit}
			<p class="note">
				{agent} paused: it reached its limit for one reply.
				<button class="remove" onclick={resumeWork}>Continue</button>
				{#if resumeError}<span class="failure">{resumeError}</span>{/if}
			</p>
		{:else if ex.queued}
			<p class="note">
				Queued: {agent} finishes the previous request first.
				{#if onstop}<button class="remove" onclick={() => onstop(ex.task.id)}>Remove</button>{/if}
			</p>
		{:else if awaiting}
			{#each mine as a (a.request)}
				<ApprovalRow request={a} {agentName} inHub={!!ex.task.hub} onresolve={reply} onopen={onthread} />
			{/each}
		{:else if ex.working && !ex.writing && !ex.task.questions?.some((q) => q.choice === undefined)}
			<Activity label={ex.activity ?? `${agent} is working`} since={ex.since} />
		{:else if ex.task.state === 'cancelled'}
			<p class="note">Stopped.</p>
		{:else if ex.task.state === 'failed' && keptOffCloud(ex.error)}
			<!-- What the user asked for: nothing went wrong. -->
			<p class="note">Kept off the cloud, as you asked. There is no local model to answer instead.
				{#if onretry && retryable}
					<button class="remove" onclick={() => onretry(ex.task.description)}>Ask again</button>
				{/if}
			</p>
		{:else if ex.task.state === 'failed'}
			<p class="note failure">{agent} couldn't reply.{#if ex.error && !session.needsModel}&nbsp;{ex.error}{/if}
				{#if onretry && retryable && !session.needsModel}
					<button class="remove" onclick={() => onretry(ex.task.description)}>Try again</button>
				{/if}
			</p>
			{#if onretry && session.needsModel}<ModelSetup onready={() => retryable && onretry(ex.task.description)} />{/if}
		{/if}
		{#each ex.sent ?? [] as m (m.id)}<HubMessageNote message={m} />{/each}
		{#if ex.threads.length > 0}
			<!-- Les threads lancés, notés sous la réponse. -->
			<div class="flex flex-col items-start">
				{#each ex.threads as t (t.id)}
					<ThreadNote task={t} waiting={waiting?.has(t.id)} agent={agentName(t.agent)} onopen={onthread} />
					{#if t.agent === 'org.hubio.app-builder'}<MadeApps task={t} />{/if}
					<!-- What it waits for, answered right here. -->
					{#each (approvals ?? session.pending).filter((a) => a.task === t.id) as a (a.request)}
						<div class="for-thread"><ApprovalRow request={a} {agentName} inHub={!!t.hub} onresolve={reply} onopen={onthread} /></div>
					{/each}
				{/each}
			</div>
		{/if}
	</div>
	{#if ex.reply && !ex.working}
		<button class="copy" onclick={copyReply} title="Copy the reply">
			{#if copied}<CheckIcon class="size-3.5" color={ink.muted} data-n="{ex.task.id}-check" /> Copied{:else}<CopyIcon class="size-3.5" color={ink.muted} data-n="{ex.task.id}-copy" /> Copy{/if}
		</button>
	{/if}
</div>

<style>
	.exchange {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	.request {
		align-self: flex-end;
		max-width: 85%;
		margin: 0;
		padding: 0.5rem 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-md);
		line-height: 1.5;
		color: var(--hb-text);
		/* Les retours à la ligne écrits avec Maj+Entrée restent visibles. */
		white-space: pre-wrap;
		overflow-wrap: break-word;
	}
	/* A new request starts a new exchange: more room above it. */
	.exchange:not(:first-child) > .request {
		margin-top: 1rem;
	}
	.request :global(.hb-object) {
		white-space: normal;
	}
	.author {
		align-self: flex-end;
		margin: 0 0 -0.5rem;
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-3);
	}
	.author.from {
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		cursor: pointer;
	}
	.author.from b {
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.author.from:hover b,
	.author.from:focus-visible b {
		color: var(--hb-text);
		text-decoration: underline;
	}
	/* Une demande confiée par Hubio, pas écrite par l'utilisateur. */
	.request.delegated {
		background: transparent;
		border: 1px solid var(--hb-line-strong);
	}
	.reply {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		min-width: 0;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	/* A list a later reply went on with. */
	.moved {
		align-self: flex-start;
		max-width: 100%;
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		color: var(--hb-text-3);
		cursor: pointer;
		transition: color var(--hb-motion-1) var(--hb-ease-out);
	}
	.moved:hover,
	.moved:focus-visible {
		color: var(--hb-text);
	}
	.moved-title {
		color: var(--hb-text-2);
	}
	.note .link {
		color: inherit;
		text-decoration: underline;
	}
	.note {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.failure {
		color: var(--hb-danger);
	}
	/* In the space between two exchanges: it takes none of its own. */
	.copy {
		position: absolute;
		left: 0;
		bottom: -1.625rem;
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		margin-left: -0.5rem;
		padding: 0.125rem 0.5rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		cursor: pointer;
		opacity: 0;
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	.exchange:hover .copy,
	.exchange:last-child .copy {
		opacity: 1;
	}
	.copy:hover {
		background: var(--hb-surface);
		color: var(--hb-text-2);
	}
	.for-thread {
		align-self: stretch;
		margin: 0.375rem 0 0.5rem;
	}
	.remove {
		margin-left: 0.375rem;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: var(--hb-text-2);
		text-decoration: underline;
		cursor: pointer;
	}
	.remove:hover {
		color: var(--hb-text);
	}
</style>
