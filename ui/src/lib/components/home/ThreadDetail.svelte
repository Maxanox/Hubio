<script lang="ts">
	// Le chat d'un thread : un thread est un sous-agent lancé par Hubio
	// (décision 31), et son chat est le même que celui de Hubio. Chaque tour
	// (la demande que Hubio lui a confiée, puis chaque message écrit dedans)
	// s'affiche comme un échange avec Hubio : la demande en bulle, puis ce
	// que l'agent fait (étapes, accords, questions) et sa réponse. Un message
	// qui visait un autre sujet est renvoyé à Hubio, qui le confie au bon
	// thread : le chat dit où il est allé. Ce que l'agent a fait en détail
	// (l'audit de ses tours) se déplie sous l'en-tête.
	import { core, type AuditEntry, type Change, type PendingRequest, type Task } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { enCours, tours } from '#lib/threads.js';
	import { threadTitle } from '#lib/thread-list.js';
	import AppIcon from './AppIcon.svelte';
	import Echange from '#lib/components/Echange.svelte';
	import Demande from '#lib/components/Demande.svelte';
	import JournalAgent from '#lib/components/JournalAgent.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import { n } from '../hub/Block.svelte';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import CornerDownRightIcon from '@lucide/svelte/icons/corner-down-right';
	import { ink } from '#lib/palette.js';
	import { autogrow } from '#lib/autogrow.js';

	let {
		task,
		pending,
		agentName,
		onclose,
		onchange,
		onopen,
		incruste = false,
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
		incruste?: boolean;
		/** Revenir à la liste des threads (seulement incrusté). */
		onback?: () => void;
	} = $props();
	let saisie = $state(false);

	/** Le thread : sa tâche de départ, puis chaque message écrit dedans. */
	const racine = $derived(
		task.follows !== undefined ? (session.tasks.find((t) => t.id === task.follows) ?? task) : task
	);
	const fil = $derived(tours(session.tasks, racine.id).length ? tours(session.tasks, racine.id) : [racine]);
	/** Le tour qui travaille encore (sinon le dernier) : c'est lui qu'on met en pause ou qu'on arrête. */
	const dernier = $derived(enCours(fil) ?? racine);
	const vivant = $derived(dernier.state === 'running' || dernier.state === 'suspended');
	const titre = (id?: number) => {
		const t = session.tasks.find((x) => x.id === id);
		return t ? threadTitle(t) : id !== undefined ? `Thread #${id}` : '';
	};
	const nomAgent = $derived(agentName(racine.agent) ?? 'Agent');
	/** Le chat : chaque tour du thread, comme un échange avec Hubio. */
	const echanges = $derived(session.echangesDe(racine.id));
	// Tant que le chat est ouvert, la session lit les fils de ses tours.
	$effect(() => session.suivreThread(racine.id));
	// Open is read: lists drop the thread's "new" dot. Asked on open, then
	// when it stops working while open (an answer, an end, a request), not
	// at every step. Keyed by thread: this view can switch thread in place.
	let seenAsked = { root: 0, seq: 0 };
	$effect(() => {
		if (vivant && dernier.state === 'running' && seenAsked.root === racine.id) return;
		const newest = Math.max(...fil.map((t) => t.last));
		if (seenAsked.root === racine.id && newest <= seenAsked.seq) return;
		if ((racine.seen ?? 0) >= newest) return;
		seenAsked = { root: racine.id, seq: newest };
		core.markThreadSeen(racine.id).then(() => session.rafraichir(), () => {});
	});

	/** Ce que l'agent a fait (l'audit de ses tours), déplié à la demande. */
	let activite: AuditEntry[] | null = $state(null);
	async function voirActivite() {
		if (activite) return (activite = null);
		try {
			activite = await core.threadActivity(racine.id);
		} catch (e) {
			erreur = (e as Error).message;
		}
	}
	/** Qui a écrit la demande d'un tour, quand ce n'est pas l'utilisateur. */
	const auteur = (t: Task) =>
		t.follows === undefined ? 'Hubio asked' : t.written_by === 'orchestrator' ? 'Hubio passed this on' : undefined;

	let erreur = $state('');
	let message = $state('');
	let envoi = $state(false);

	async function agir(action: () => Promise<unknown>) {
		erreur = '';
		try {
			await action();
		} catch (e) {
			erreur = (e as Error).message;
		}
		onchange();
	}

	async function ecrire() {
		const texte = message.trim();
		if (!texte || envoi) return;
		envoi = true;
		erreur = '';
		try {
			await core.writeToThread(racine.id, texte);
			message = '';
			await session.rafraichir();
			enBas();
		} catch (e) {
			erreur = (e as Error).message;
		} finally {
			envoi = false;
		}
		onchange();
	}

	/**
	 * « Undo changes » ouvre la liste des changements du thread (les
	 * écritures de ses tours, la réponse la plus récente d'abord) : on en
	 * défait un, ceux d'une réponse, ou tous. Ce qui a été défait (ou
	 * l'erreur) s'affiche au-dessus de la liste.
	 */
	let changements: Change[] | null = $state(null);
	let defait: { lignes: string[]; erreur?: string } | null = $state(null);
	let defaire_en_cours = $state(false);
	// Un autre thread ouvert : la liste et le résultat ne le suivent pas.
	// (racine est recalculée à chaque rafraîchissement : on compare l'id.)
	const racineId = $derived(racine.id);
	$effect(() => {
		void racineId;
		changements = null;
		defait = null;
	});
	/** Les changements groupés par réponse, la plus récente d'abord. */
	const parReponse = $derived.by(() => {
		const groupes = new Map<number, Change[]>();
		for (const c of changements ?? []) groupes.set(c.task, [...(groupes.get(c.task) ?? []), c]);
		return [...groupes.entries()]
			.sort(([a], [b]) => b - a)
			.map(([task, liste]) => ({ task, liste: [...liste].reverse() }));
	});
	const aDefaire = (liste: Change[]) => liste.some((c) => !c.undone);

	async function voirChangements() {
		if (changements) {
			changements = null;
			defait = null;
			return;
		}
		try {
			changements = await core.listChanges(racine.id);
		} catch (e) {
			erreur = (e as Error).message;
		}
	}
	/** Défait des réponses entières (`op` absent) ou un seul changement. */
	async function defaire(cibles: { task: number; op?: string }[]) {
		if (defaire_en_cours) return;
		defaire_en_cours = true;
		defait = null;
		const lignes: string[] = [];
		try {
			for (const c of cibles) lignes.push(...(await core.undoTask(c.task, c.op)));
			defait = { lignes };
		} catch (e) {
			defait = { lignes, erreur: (e as Error).message };
		} finally {
			defaire_en_cours = false;
		}
		changements = await core.listChanges(racine.id).catch(() => changements);
		if (activite) activite = await core.threadActivity(racine.id).catch(() => activite);
		onchange();
	}
	const toutDefaire = () => defaire(parReponse.filter((g) => aDefaire(g.liste)).map((g) => ({ task: g.task })));

	/** Le changement en clair : ce que l'agent a fait au fichier. */
	function decrire(c: Change): { verbe: string; detail: string } {
		if (c.undo.op === 'move_back') return { verbe: 'Moved', detail: `${c.undo.to} → ${c.undo.from}` };
		if (c.undo.op === 'remove') return { verbe: 'Created', detail: c.undo.path };
		if (c.undo.op === 'revert') return { verbe: 'Edited', detail: c.undo.path };
		// Une app, un hub : la phrase du cœur (« created the hub “Maths” »).
		const [verbe, ...reste] = (c.what ?? c.undo.op).split(' ');
		return { verbe: verbe.charAt(0).toUpperCase() + verbe.slice(1), detail: reste.join(' ') };
	}
	/** La réponse d'un tour : la demande qui l'a lancée. */
	const demandeDe = (task: number) => session.tasks.find((t) => t.id === task)?.description ?? `Reply #${task}`;

	function touche(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			ecrire();
		}
	}

	let defile: HTMLElement | undefined = $state();
	/** Descend en bas du fil (après un message : son fil se charge à part). */
	function enBas() {
		for (const ms of [50, 400, 1200]) setTimeout(() => defile?.scrollTo({ top: defile.scrollHeight }), ms);
	}
</script>

{#if !incruste}
	<div class="voile hb-scrim-in" role="presentation" data-garde-conversation onclick={onclose}></div>
{/if}
<aside class={['panneau', incruste ? 'incruste' : 'hb-panel-in']} data-garde-conversation aria-label="Thread {racine.id}">
	{#if incruste}
		<div class="retour">
			<button class="hb-btn quiet" onclick={onback}>
				<ArrowLeftIcon class="size-3.5" color={ink.text} data-n={n()} /> Threads
			</button>
		</div>
	{/if}
	<div class={['defile', incruste && 'hb-chat-fil']} bind:this={defile}>
		<header class="entete">
			<AppIcon id={racine.agent ?? ''} kind="agent" size="sm" />
			<div class="min-w-0 flex-1">
				<p class="origine">{agentName(racine.agent) ?? 'No agent'} · thread #{racine.id}</p>
				<h2 title={racine.description}>{threadTitle(racine)}</h2>
			</div>
			{#if !incruste}
				<button class="fermer" onclick={onclose} aria-label="Close">
					<XIcon class="size-4" color={ink.muted} />
				</button>
			{/if}
		</header>

		<div class="flex flex-wrap gap-2">
			{#if vivant && dernier.suspended === 'paused'}
				<button class="action" onclick={() => agir(() => core.resumeTask(dernier.id))}>Resume</button>
			{/if}
			{#if vivant}
				<button class="action danger" onclick={() => agir(() => core.cancelTask(dernier.id))}>Stop</button>
			{:else}
				<button
					class="action"
					title="See the changes this agent made (files, apps, hubs), and undo some or all of them"
					aria-expanded={changements !== null}
					onclick={voirChangements}>{changements ? 'Hide changes' : 'Undo changes'}</button
				>
			{/if}
			<button class="action" aria-expanded={activite !== null} onclick={voirActivite}>
				{activite ? 'Hide what it did' : 'What it did'}
			</button>
		</div>
		{#if changements && !vivant}
			<div class="changements">
				{#if defait}
					<div class="defait" role="status">
						{#if defait.lignes.length}
							<p>{defait.lignes.length === 1 ? '1 change undone' : `${defait.lignes.length} changes undone`}</p>
							<ul>
								{#each defait.lignes as ligne, i (i)}<li>{ligne}</li>{/each}
							</ul>
						{:else if !defait.erreur}
							<p>Nothing left to undo.</p>
						{/if}
						{#if defait.erreur}<p class="erreur">{defait.erreur}</p>{/if}
					</div>
				{/if}
				{#if !parReponse.length}
					<p class="vide">This thread made no changes that can be undone.</p>
				{:else}
					<div class="tete">
						<p>Changes</p>
						{#if parReponse.some((g) => aDefaire(g.liste))}
							<button class="action" disabled={defaire_en_cours} onclick={toutDefaire}>Undo all</button>
						{/if}
					</div>
					{#each parReponse as g (g.task)}
						<div class="groupe">
							<div class="tete">
								<p class="reponse" title={demandeDe(g.task)}>{demandeDe(g.task)}</p>
								{#if parReponse.length > 1 && aDefaire(g.liste)}
									<button class="lien" disabled={defaire_en_cours} onclick={() => defaire([{ task: g.task }])}
										>Undo this reply</button
									>
								{/if}
							</div>
							<ul>
								{#each g.liste as c (c.op)}
									{@const d = decrire(c)}
									<li class={c.undone ? 'fait' : ''}>
										<span class="verbe">{d.verbe}</span>
										<span class="chemin" title={d.detail}>{d.detail}</span>
										{#if c.undone}
											<span class="etat">Undone</span>
										{:else}
											<button
												class="lien"
												disabled={defaire_en_cours}
												onclick={() => defaire([{ task: c.task, op: c.op }])}>Undo</button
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
		{#if activite}
			<JournalAgent entries={activite} {agentName} />
		{/if}

		<div class="chat">
			{#each echanges as ex (ex.task.id)}
				{#if ex.task.redirected !== undefined}
					{@const tour = ex.task}
					<div class="flex flex-col gap-2">
						<p class="bulle"><Demande texte={tour.description} onthread={(id) => onopen?.(id)} /></p>
						<div class="renvoi">
							<CornerDownRightIcon class="size-3.5 flex-none" color={ink.muted} />
							<div class="min-w-0">
								<p>{tour.redirected}</p>
								<p class="ou">
									{#if tour.routed_to !== undefined}
										Hubio gave it to
										<button class="hb-object" onclick={() => onopen?.(tour.routed_to!)}
											>{titre(tour.routed_to)}</button
										>
									{:else if tour.state === 'running' || tour.state === 'suspended'}
										Passed to Hubio…
									{:else}
										Passed to Hubio: see its reply in your conversation.
									{/if}
								</p>
							</div>
						</div>
					</div>
				{:else}
					<Echange
						{ex}
						agent={nomAgent}
						auteur={auteur(ex.task)}
						{agentName}
						onthread={(id) => onopen?.(id)}
					/>
				{/if}
			{/each}
		</div>
	</div>

	<form
		class={incruste ? ['hb-float-input hb-chat-champ', saisie && 'focus'] : 'ecrire'}
		onsubmit={(e) => {
			e.preventDefault();
			ecrire();
		}}
	>
		<textarea
			class={incruste ? '' : 'hb-input'}
			rows="1"
			placeholder={incruste ? `Reply to ${agentName(racine.agent) ?? 'this thread'}…` : 'Write to this thread…'}
			bind:value={message}
			use:autogrow={{ value: message }}
			onkeydown={touche}
			onfocus={() => (saisie = true)}
			onblur={() => (saisie = false)}
			disabled={envoi}
		></textarea>
		<button class={incruste ? 'send' : 'hb-btn primary icon'} type="submit" disabled={!message.trim() || envoi} aria-label="Send">
			<ArrowUpIcon class="size-4" color={ink.onLight} />
		</button>
	</form>
	{#if erreur}<p class="erreur">{erreur}</p>{/if}
</aside>

<style>
	.voile {
		position: fixed;
		inset: 0;
		background: rgb(5 6 9 / 0.6);
		z-index: 25;
	}
	.panneau {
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
	.panneau.incruste {
		position: static;
		width: auto;
		flex: 1;
		min-height: 0;
		background: transparent;
		border: 0;
	}
	.retour {
		flex: none;
		padding: 0.625rem 0.75rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.retour .hb-btn {
		height: 1.75rem;
		padding: 0 0.625rem 0 0.5rem;
		gap: 0.375rem;
		font-size: var(--hb-text-sm);
		background: var(--hb-surface-hover);
	}
	.incruste .defile {
		/* Colonne de lecture centrée (.hb-chat-fil du thème). */
		padding: 1rem max(1.125rem, calc((100% - var(--hb-chat-col)) / 2));
	}
	.defile {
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
	/* Le champ reste en bas du panneau, sous le fil qui défile. */
	.ecrire {
		flex: none;
		display: flex;
		align-items: flex-end;
		gap: 0.5rem;
		padding: 0.875rem 1.5rem 1rem;
		border-top: 1px solid var(--hb-line);
	}
	.ecrire textarea {
		min-height: 2.25rem;
		resize: none;
	}
	.ecrire .hb-btn {
		height: 2.25rem;
		width: 2.25rem;
	}
	.panneau > .erreur {
		padding: 0 1.5rem 1rem;
	}
	.chat {
		display: flex;
		flex-direction: column;
		gap: 1.5rem;
	}
	/* La bulle d'un message renvoyé, comme celle d'une demande. */
	.bulle {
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
	.bulle :global(.hb-object) {
		white-space: normal;
	}
	/* Le message visait un autre sujet : renvoyé à Hubio, et où il est allé. */
	.renvoi {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		padding-left: 0.25rem;
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-2);
	}
	.renvoi :global(svg) {
		margin-top: 0.2rem;
	}
	.renvoi .ou {
		margin-top: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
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
	.origine {
		margin-bottom: 0.125rem;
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
	.changements {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 0.75rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-sm);
		font-size: var(--hb-text-sm);
	}
	.changements .tete {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem;
		color: var(--hb-text-2);
	}
	.changements .reponse {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.changements .vide {
		color: var(--hb-text-3);
	}
	.groupe ul {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.25rem;
	}
	.groupe li {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
	}
	.groupe li.fait .chemin,
	.groupe li.fait .verbe {
		color: var(--hb-text-3);
		text-decoration: line-through;
	}
	.groupe .verbe {
		flex: none;
		color: var(--hb-text-2);
	}
	.groupe .chemin {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text);
	}
	.groupe .etat {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.lien {
		flex: none;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-accent);
		cursor: pointer;
	}
	.lien:hover {
		text-decoration: underline;
	}
	.lien:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.defait {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		padding: 0.5rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.defait ul {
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
		background: rgb(240 128 128 / 0.22);
	}
</style>
