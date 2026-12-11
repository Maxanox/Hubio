<script lang="ts">
	import { mentions, encoder, type Mentionnable } from '#lib/mentions.js';
	// La barre d'intention d'un hub et sa conversation continue avec Hubio.
	// Flottante en bas de l'écran ; elle déplie la conversation au-dessus
	// d'elle (Échap la replie), ou se garde ouverte en colonne à droite.
	// Chaque message est une tâche de Hubio dans ce hub : le cœur la garde,
	// et Hubio reçoit les échanges précédents du hub (voir docs/hubs.md).
	import type { PendingRequest, Resolution, Task } from '#lib';
	import { resolve } from '$app/paths';
	import { untrack } from 'svelte';
	import Echange from '../Echange.svelte';
	import { lireCommande } from '#lib/commandes.js';
	import SquareIcon from '@lucide/svelte/icons/square';
	import type { Exchange } from '../home/HubioChat.svelte';
	import type { NameOf } from '#lib/hubs.js';
	import HubioMark from '../home/HubioMark.svelte';
	import { ink } from '#lib/palette.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import PanelRightIcon from '@lucide/svelte/icons/panel-right';
	import { n } from './Block.svelte';
	import PastillesContexte, { type Pastille } from './PastillesContexte.svelte';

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
		mentionnables = () => [],
		onresolve,
		onopen,
		onclose,
		onpin,
		oncommand,
		onstop,
		modele = '',
		general = false,
		texte = $bindable(''),
		centre = null,
		contexte = []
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
		/** Ce que le hub ajoute au menu des mentions (@) : ses fichiers et notes. */
		mentionnables?: () => Mentionnable[];
		onresolve: (request: number, decision: Resolution) => void;
		onopen: () => void;
		onclose: () => void;
		onpin: (pinned: boolean) => void;
		/** Une commande tapée dans le champ (« /clear »). */
		oncommand: (nom: string) => void;
		/** Le modèle utilisé en ce moment (indicateur à côté du bouton d'envoi). */
		modele?: string;
		/** Arrêter la demande en cours. */
		onstop: (task: number) => void;
		/** La conversation générale avec Hubio (hors de tout hub : galerie des
		 *  apps, app ouverte seule). La page décide seule de la ranger à droite. */
		general?: boolean;
		texte?: string;
		/** La boîte du contenu (où l'on lit ou écrit), en pixels de la page :
		 *  la barre flottante s'y centre, au lieu de toute la largeur. */
		centre?: { x: number; width: number } | null;
		/** Le contexte de la conversation (le hub, ce qui y est ouvert…) : des
		 *  pastilles flottantes en bas du fil, juste au-dessus du champ. */
		contexte?: Pastille[];
	} = $props();

	const placement = $derived(
		pinned || !centre
			? undefined
			: `left: ${Math.round(centre.x + centre.width / 2)}px; width: min(50rem, ${Math.round(Math.max(centre.width, 416))}px, calc(100vw - 3rem));`
	);

	let saisieActive = $state(false);
	let champ: HTMLInputElement | undefined = $state();
	let fil: HTMLElement | undefined = $state();

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t || !available) return;
		const c = lireCommande(t);
		if (c) {
			inconnue = c.connue ? '' : c.nom;
			if (c.connue) oncommand(c.nom);
		} else {
			inconnue = '';
			onsend(encoder(t));
		}
		texte = '';
		onopen();
	}

	let inconnue = $state('');
	/** La demande à laquelle Hubio travaille : le bouton d'envoi devient « arrêter » tant que le champ est vide. */
	const enCours = $derived(exchanges.find((e) => e.working && !e.queued));

	/** Au-delà de cette distance du bas (en pixels), on a remonté le fil :
	 *  la réponse qui s'écrit ne le fait plus redescendre, et le bouton
	 *  pour redescendre apparaît. */
	const SEUIL = 160;
	let loin = $state(false);
	function mesurer() {
		if (!fil) return;
		loin = fil.scrollHeight - fil.scrollTop - fil.clientHeight > SEUIL;
	}
	function enBas() {
		if (!fil) return;
		fil.scrollTop = fil.scrollHeight;
		loin = false;
	}

	// Le fil défile jusqu'au dernier message quand il en arrive un : toujours
	// pour une nouvelle demande ou à l'ouverture, et pendant que la réponse
	// s'écrit seulement si l'on n'a pas remonté le fil pour relire.
	const dernier = $derived(
		exchanges.length === 0
			? ''
			: `${exchanges[exchanges.length - 1].reply.length}:${exchanges[exchanges.length - 1].working}`
	);
	let vus = -1;
	let ouvertAvant = false;
	$effect(() => {
		void dernier;
		const nouveau = exchanges.length !== vus || open !== ouvertAvant;
		vus = exchanges.length;
		ouvertAvant = open;
		const suivre = nouveau || !untrack(() => loin);
		setTimeout(() => (suivre ? enBas() : mesurer()), 0);
	});

	function clavier(e: KeyboardEvent) {
		if (e.key === 'Escape' && open && (!pinned || general)) {
			onclose();
			champ?.blur();
		}
	}

	// Un clic ailleurs dans la page replie la conversation, comme Échap (sauf
	// celle qu'on a choisi de garder ouverte à droite d'un hub).
	let racine: HTMLElement | undefined = $state();
	function clicAilleurs(e: PointerEvent) {
		if (!open || (pinned && !general)) return;
		const cible = e.target as Element | null;
		// Le fil d'un thread ouvert depuis la conversation passe par-dessus : on la garde.
		if (!cible || racine?.contains(cible) || cible.closest?.('[data-garde-conversation]')) return;
		onclose();
	}

	/** Donne le focus au champ, curseur à la fin (raccourci de la page). */
	export function focus() {
		champ?.focus();
		const n = champ?.value.length ?? 0;
		champ?.setSelectionRange(n, n);
	}

	const titre = 'Conversation avec Hubio';
</script>

<svelte:window onkeydown={clavier} />
<svelte:document onpointerdown={clicAilleurs} />

<div bind:this={racine} class={['conversation', pinned ? 'epinglee' : 'flottante', pinned && general && 'fixe', open && 'ouverte']} style={placement}>
	{#if open || pinned}
		<section class={['panneau', !pinned && 'hb-rise-in']} aria-label={titre}>
			<header class="entete">
				<HubioMark />
				<span class="titre">{titre}</span>
				<span class="flex-1"></span>
				{#if general}
					<button class="hb-btn quiet" onclick={onclose}>
						Replier{#if !pinned}&nbsp;<span class="hb-kbd">Échap</span>{/if}
					</button>
				{:else if pinned}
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
			<div class="corps">
			<div class={['fil', contexte.length > 0 && 'avec-pastilles']} bind:this={fil} onscroll={mesurer}>
				{#if inconnue}<p class="vide">Commande inconnue : /{inconnue}. Tape « / » pour voir celles qui existent.</p>{/if}
				{#if exchanges.length === 0}
					<p class="vide">
						{#if general}
							Demande quelque chose à Hubio : il répond ici, et la conversation te suit de l'accueil aux apps.
						{:else}
						Demande quelque chose à Hubio : c'est la même conversation partout. Ce que tu demandes ici,
						il le fait dans « {hubName} », et les threads qu'il lance y travaillent.
						{/if}
					</p>
				{/if}
				{#each exchanges as ex (ex.task.id)}
					<Echange {ex} {waiting} {accords} {agentName} {onthread} {onresolve} {onstop} />
				{/each}
			</div>
			<PastillesContexte pastilles={contexte} {loin} onbas={enBas} />
			</div>
		</section>
	{/if}

	<form class="saisie" class:focus={saisieActive} onsubmit={envoyer}>
		<HubioMark />
		<input
			bind:this={champ}
			use:mentions={{ extra: mentionnables }}
			bind:value={texte}
			placeholder={available
				? 'Demande quelque chose à Hubio…'
				: "L'agent natif n'est pas installé"}
			aria-label="Message pour Hubio"
			autocomplete="off"
			disabled={!available}
			onfocus={() => {
				saisieActive = true;
				if (exchanges.length > 0) onopen();
			}}
			onblur={() => (saisieActive = false)}
		/>
		{#if modele}<a class="modele" href={resolve('/settings')} title="Le modèle utilisé en ce moment (Réglages)">{modele}</a>{/if}
		{#if enCours && !texte.trim()}
			<button type="button" class="envoyer" aria-label="Arrêter la réponse" title="Arrêter la réponse" onclick={() => onstop(enCours.task.id)}>
				<SquareIcon class="size-3.5" color={ink.onLight} fill={ink.onLight} data-n={n()} />
			</button>
		{:else}
			<button type="submit" class="envoyer" disabled={!available} aria-label="Envoyer">
				<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} data-n={n()} />
			</button>
		{/if}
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
	/* La conversation générale est montée par le layout, hors de la grille de
	   la page : rangée à droite, elle se pose sur la place que la page lui
	   laisse (--hb-chat-side), sous la barre système. */
	.epinglee.fixe {
		position: fixed;
		top: var(--hb-topbar, 0);
		right: 0;
		bottom: 0;
		box-sizing: border-box;
		width: var(--hb-chat-side, 26rem);
		height: auto;
		z-index: 20;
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
	/* Le fil et ce qui flotte par-dessus son bas (pastilles, bouton pour redescendre). */
	.corps {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: 1 1 auto;
		min-height: 0;
	}
	.fil {
		flex: 1 1 auto;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		min-height: 0;
		overflow-y: auto;
		padding: 1rem;
	}
	/* Le dernier message reste lisible au-dessus des pastilles. */
	.fil.avec-pastilles {
		padding-bottom: 3.75rem;
	}
	.vide {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}
	.saisie {
		/* Le menu des mentions (@) se pose au-dessus. */
		position: relative;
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
		/* Toute la hauteur de la barre : un clic n'importe où dedans y met le curseur. */
		align-self: stretch;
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
	/* Le modèle utilisé en ce moment : discret, à côté du bouton d'envoi. */
	.modele {
		flex: none;
		max-width: 12rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		text-decoration: none;
	}
	.modele:hover {
		color: var(--hb-text-2);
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
