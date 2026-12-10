<script lang="ts">
	// La barre d'intention d'un hub et sa conversation continue avec Hubio.
	// Flottante en bas de l'écran ; elle déplie la conversation au-dessus
	// d'elle (Échap la replie), ou se garde ouverte en colonne à droite.
	// Chaque message est une tâche de Hubio dans ce hub : le cœur la garde,
	// et Hubio reçoit les échanges précédents du hub (voir docs/hubs.md).
	import type { PendingRequest, Resolution, Task } from '#lib';
	import AccordRow from './AccordRow.svelte';
	import type { Exchange } from '../home/HubioChat.svelte';
	import type { NameOf } from '#lib/hubs.js';
	import HubioMark from '../home/HubioMark.svelte';
	import AppIcon from '../home/AppIcon.svelte';
	import { ink } from '#lib/palette.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import LoaderIcon from '@lucide/svelte/icons/loader-circle';
	import PanelRightIcon from '@lucide/svelte/icons/panel-right';
	import { n } from './Block.svelte';

	let {
		hubName,
		exchanges,
		available,
		open,
		pinned,
		waiting,
		accords,
		agentName,
		onsend,
		onthread,
		onresolve,
		onopen,
		onclose,
		onpin,
		centre = null
	}: {
		hubName: string;
		exchanges: Exchange[];
		available: boolean;
		open: boolean;
		pinned: boolean;
		/** Les tâches qui attendent un accord. */
		waiting: Set<number>;
		/** Les accords en attente du hub : ceux d'une demande à Hubio s'affichent sous elle. */
		accords: PendingRequest[];
		agentName: NameOf;
		onsend: (text: string) => void;
		onthread: (task: number) => void;
		onresolve: (request: number, decision: Resolution) => void;
		onopen: () => void;
		onclose: () => void;
		onpin: (pinned: boolean) => void;
		/** La boîte du contenu (où l'on lit ou écrit), en pixels de la page :
		 *  la barre flottante s'y centre, au lieu de toute la largeur. */
		centre?: { x: number; width: number } | null;
	} = $props();

	const placement = $derived(
		pinned || !centre
			? undefined
			: `left: ${Math.round(centre.x + centre.width / 2)}px; width: min(50rem, ${Math.round(Math.max(centre.width, 416))}px, calc(100vw - 3rem));`
	);

	let texte = $state('');
	let saisieActive = $state(false);
	let champ: HTMLInputElement | undefined = $state();
	let fil: HTMLElement | undefined = $state();

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t || !available) return;
		onsend(t);
		texte = '';
		onopen();
	}

	const etat = (t: Task) =>
		t.state === 'suspended'
			? waiting.has(t.id)
				? 'attend ton accord'
				: t.suspended === 'paused'
					? 'en pause'
					: 'budget épuisé'
			: { running: 'en cours', done: 'terminé', cancelled: 'arrêté', failed: 'en échec' }[t.state];

	// Le fil défile jusqu'au dernier message quand il en arrive un.
	const dernier = $derived(
		exchanges.length === 0
			? ''
			: `${exchanges.length}:${exchanges[exchanges.length - 1].reply.length}:${exchanges[exchanges.length - 1].working}`
	);
	$effect(() => {
		void dernier;
		void open;
		if (fil) setTimeout(() => fil && (fil.scrollTop = fil.scrollHeight), 0);
	});

	function clavier(e: KeyboardEvent) {
		if (e.key === 'Escape' && open && !pinned) {
			onclose();
			champ?.blur();
		}
	}

	/** Donne le focus au champ (raccourci de la page). */
	export function focus() {
		champ?.focus();
	}
</script>

<svelte:window onkeydown={clavier} />

<div class={['conversation', pinned ? 'epinglee' : 'flottante', open && 'ouverte']} style={placement}>
	{#if open || pinned}
		<section class="panneau" aria-label="Conversation de ce hub">
			<header class="entete">
				<HubioMark />
				<span class="titre">Conversation de ce hub</span>
				<span class="flex-1"></span>
				{#if pinned}
					<button class="hb-btn quiet" onclick={() => onpin(false)} title="Revenir à la barre flottante">
						Détacher
					</button>
				{:else}
					<button class="hb-btn quiet" onclick={() => onpin(true)}>
						<PanelRightIcon class="size-3.5" color={ink.muted} data-n={n()} /> Garder ouverte à droite
					</button>
					<button class="hb-btn quiet" onclick={onclose}>Replier <span class="hb-kbd">Échap</span></button>
				{/if}
			</header>
			<div class="fil" bind:this={fil}>
				{#if exchanges.length === 0}
					<p class="vide">
						Ce que tu demandes ici reste dans « {hubName} » : Hubio se souvient de la conversation du hub, et
						les threads qu'il lance y travaillent.
					</p>
				{/if}
				{#each exchanges as ex (ex.task.id)}
					<div class="echange">
						<p class="demande">{ex.task.description}</p>
						<div class="reponse">
							<HubioMark />
							<div class="flex min-w-0 flex-1 flex-col gap-2">
								{#if ex.reply}<p class="texte">{ex.reply}</p>{/if}
								{#if waiting.has(ex.task.id)}
									{#each accords.filter((a) => a.task === ex.task.id) as a (a.request)}
										<AccordRow request={a} {agentName} {onresolve} onopen={onthread} />
									{/each}
								{:else if ex.working}
									<p class="etat"><LoaderIcon class="size-3.5" color={ink.accent} data-n={n()} /> Hubio travaille…</p>
								{:else if !ex.reply && ex.task.state === 'failed'}
									<p class="echec">Hubio n'a pas pu répondre.</p>
								{/if}
								{#each ex.threads as t (t.id)}
									<button class={['thread', waiting.has(t.id) && 'attend']} onclick={() => onthread(t.id)}>
										{#if waiting.has(t.id)}<span class="point"></span>{:else}<AppIcon id={t.agent ?? ''} kind="agent" size="xs" />{/if}
										<span class="nom">{t.description}</span>
										<span class={['etiquette', waiting.has(t.id) && 'chaud']} title={agentName(t.agent) ?? ''}>{etat(t)}</span>
										<ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} />
									</button>
								{/each}
							</div>
						</div>
					</div>
				{/each}
			</div>
		</section>
	{/if}

	<form class="saisie" class:focus={saisieActive} onsubmit={envoyer}>
		<HubioMark />
		<input
			bind:this={champ}
			bind:value={texte}
			placeholder={available ? 'Demande quelque chose dans ce hub…' : "L'agent natif n'est pas installé"}
			aria-label="Message pour Hubio, dans ce hub"
			autocomplete="off"
			disabled={!available}
			onfocus={() => {
				saisieActive = true;
				if (exchanges.length > 0) onopen();
			}}
			onblur={() => (saisieActive = false)}
		/>
		<button type="submit" class="envoyer" disabled={!available} aria-label="Envoyer">
			<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} data-n={n()} />
		</button>
	</form>
</div>

<style>
	.conversation {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
	}
	/* Flottante : en bas, centrée (sur la boîte du contenu, que la page
	   donne en style ; sinon sur l'écran), au-dessus des blocs. */
	.flottante {
		position: fixed;
		left: 50%;
		bottom: 1.25rem;
		z-index: 20;
		width: min(50rem, calc(100vw - 3rem));
		transform: translateX(-50%);
	}
	/* Épinglée : la colonne de droite de la page, sur toute sa hauteur. */
	.epinglee {
		height: 100%;
		min-height: 0;
		padding: 0.75rem;
		border-left: 1px solid var(--hb-line);
		background: var(--hb-panel);
	}
	.panneau {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: var(--hb-radius-lg);
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-panel);
		box-shadow: 0 1.5rem 3rem rgb(0 0 0 / 0.45);
	}
	.flottante .panneau {
		max-height: min(34rem, calc(100vh - 12rem));
	}
	.epinglee .panneau {
		flex: 1;
		border: 0;
		box-shadow: none;
		background: transparent;
	}
	.entete {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		padding: 0.625rem 0.75rem 0.625rem 1rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.titre {
		font-size: var(--hb-text-sm);
		font-weight: 600;
		color: var(--hb-text);
	}
	.entete :global(.hb-btn) {
		height: 1.625rem;
		padding: 0 0.5rem;
		font-size: var(--hb-text-xs);
	}
	.fil {
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		min-height: 0;
		overflow-y: auto;
		padding: 1rem;
	}
	.vide {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.echange {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	.demande {
		align-self: flex-end;
		max-width: 85%;
		padding: 0.5rem 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-md);
		line-height: 1.5;
		color: var(--hb-text);
	}
	.reponse {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
	}
	.texte {
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
		white-space: pre-line;
	}
	.etat {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.echec {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	.thread {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		width: 100%;
		height: 2.5rem;
		padding: 0 0.625rem 0 0.75rem;
		border-radius: var(--hb-radius-md);
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
		font-family: inherit;
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
	}
	.thread:hover {
		background: var(--hb-surface-hover);
	}
	.thread.attend {
		border-color: rgb(238 184 92 / 0.4);
	}
	.point {
		flex: none;
		width: 0.4rem;
		height: 0.4rem;
		margin: 0 0.4rem;
		border-radius: 999px;
		background: var(--hb-warn);
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.etiquette {
		flex: none;
		max-width: 50%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.chaud {
		color: var(--hb-warn);
	}
	.saisie {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		flex: none;
		height: 3.5rem;
		padding: 0 0.625rem 0 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		border: 1px solid var(--hb-line-strong);
		box-shadow: 0 1rem 2.5rem rgb(0 0 0 / 0.4);
	}
	.epinglee .saisie {
		box-shadow: none;
	}
	/* Une classe et non :focus-within, que Servo 0.8 ne connaît pas. */
	.saisie.focus {
		border-color: var(--hb-accent);
		box-shadow: var(--hb-focus-ring);
	}
	.saisie input {
		flex: 1;
		min-width: 0;
		background: transparent;
		border: 0;
		outline: none;
		color: var(--hb-text);
		font-family: inherit;
		font-size: 1rem;
	}
	.saisie input::placeholder {
		color: var(--hb-text-3);
	}
	.saisie input:placeholder-shown::selection {
		background: transparent;
	}
	.envoyer {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 2.25rem;
		height: 2.25rem;
		border: 0;
		border-radius: 0.625rem;
		background: var(--hb-text);
		cursor: pointer;
	}
	.envoyer:disabled {
		opacity: 0.4;
		cursor: default;
	}
</style>
