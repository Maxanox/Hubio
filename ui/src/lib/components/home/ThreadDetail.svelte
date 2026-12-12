<script lang="ts">
	// Le fil d'un thread, ouvert par-dessus l'accueil : ce que l'agent a fait,
	// les accords qu'il attend, de quoi le mettre en pause ou l'arrêter, et un
	// champ pour y écrire. Chaque message écrit dans le thread est une suite
	// (une tâche du même agent) : le fil les montre à la suite. Un message qui
	// visait un autre sujet est renvoyé à Hubio, qui le confie au bon thread :
	// le fil dit où il est allé.
	import { core, type PendingRequest, type Task } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { enCours, tours } from '#lib/threads.js';
	import AppIcon from './AppIcon.svelte';
	import HubioMark from './HubioMark.svelte';
	import TaskThread from '#lib/components/TaskThread.svelte';
	import Pending from '#lib/components/Pending.svelte';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import { n } from '../hub/Block.svelte';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import CornerDownRightIcon from '@lucide/svelte/icons/corner-down-right';
	import { ink } from '#lib/palette.js';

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
	const ids = $derived(new Set(fil.map((t) => t.id)));
	const demandes = $derived(pending.filter((p) => ids.has(p.task)));
	const titre = (id?: number) =>
		session.tasks.find((t) => t.id === id)?.description ?? (id !== undefined ? `Thread #${id}` : '');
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

	function touche(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey) {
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
	<div class="defile" bind:this={defile}>
		<header class="entete">
			<AppIcon id={racine.agent ?? ''} kind="agent" size="sm" />
			<div class="min-w-0 flex-1">
				<p class="origine">{agentName(racine.agent) ?? 'No agent'} · thread #{racine.id}</p>
				<h2>{racine.description}</h2>
			</div>
			{#if !incruste}
				<button class="fermer" onclick={onclose} aria-label="Close">
					<XIcon class="size-4" color={ink.muted} />
				</button>
			{/if}
		</header>

		<div class="flex flex-wrap gap-2">
			{#if vivant}
				{#if dernier.suspended === 'paused'}
					<button class="action" onclick={() => agir(() => core.resumeTask(dernier.id))}>Resume</button>
				{:else}
					<button class="action" onclick={() => agir(() => core.pauseTask(dernier.id))}>Pause</button>
				{/if}
				<button class="action danger" onclick={() => agir(() => core.cancelTask(dernier.id))}>Stop</button>
			{/if}
			{#if !vivant || dernier.suspended === 'paused'}
				<button
					class="action"
					title="Undo the writes of this thread's last run, newest first"
					onclick={() => agir(() => core.undoTask(dernier.id))}>Undo its writes</button
				>
			{/if}
		</div>

		{#if demandes.length > 0}
			<Pending pending={demandes} {agentName} {onchange} />
		{/if}

		<div class="flex flex-col gap-3">
			<h3 class="titre">Log</h3>
			{#each fil as tour (tour.id)}
				{#if tour.follows !== undefined}
					<div class="message">
						<p class="auteur">
							{#if tour.written_by === 'orchestrator'}
								<HubioMark size="sm" />
								<span>Hubio passed this on</span>
								{#if tour.forwarded_from !== undefined}
									{@const depuis = session.tasks.find((t) => t.id === tour.forwarded_from)}
									{#if depuis?.follows !== undefined}
										<span class="de">from</span>
										<button class="hb-object" onclick={() => onopen?.(depuis.follows!)}
											>{titre(depuis.follows)}</button
										>
									{/if}
								{/if}
							{:else}
								<span>You</span>
							{/if}
						</p>
						<p class="texte">{tour.description}</p>
					</div>
				{/if}
				{#if tour.redirected !== undefined}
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
				{:else}
					<TaskThread task={tour.id} suite={tour.follows !== undefined} />
				{/if}
			{/each}
		</div>
	</div>

	<form
		class={incruste ? ['hb-float-input', saisie && 'focus'] : 'ecrire'}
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
		padding: 1rem 1.125rem;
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
		max-height: 8rem;
		resize: none;
	}
	.ecrire .hb-btn {
		height: 2.25rem;
		width: 2.25rem;
	}
	.panneau > .erreur {
		padding: 0 1.5rem 1rem;
	}
	/* Un message écrit dans le thread : une ligne d'auteur, puis le texte. */
	.message {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.25rem;
		padding: 0.625rem 0.75rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	.auteur {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.auteur .de {
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.auteur .hb-object {
		font-size: var(--hb-text-xs);
	}
	.texte {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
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
	.titre {
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-2);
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
