<script lang="ts" module>
	import type { Task } from '#lib';

	/** Un échange avec Hubio : la demande (une tâche de l'orchestrateur), sa réponse, les threads lancés. */
	export interface Exchange {
		task: Task;
		/** Le dernier message de Hubio ; vide tant qu'il n'a rien dit. */
		reply: string;
		/** Hubio travaille encore sur cette demande. */
		working: boolean;
		/** Ce qu'il fait en ce moment (#lib/activite.js), tant qu'il travaille. */
		activity?: string;
		threads: Task[];
		/** Un réveil : les threads dont l'activité a fait parler Hubio (pas de demande de l'utilisateur). */
		wake?: Task[];
		/** Quand l'activité en cours a commencé (heure du cœur, ms). */
		since?: number;
		/** Le modèle qui a répondu, et où il tourne. */
		model?: { model: string; location?: string };
		/** Pourquoi la demande a échoué. */
		error?: string;
		/** La conversation a été résumée pendant cette demande (fenêtre du modèle presque pleine). */
		compacted?: boolean;
		/** La demande attend que Hubio ait fini la précédente (il les prend une à la fois). */
		queued?: boolean;
	}
</script>

<script lang="ts">
	import { mentions, encoder } from '#lib/mentions.js';
	// L'agent natif : il accueille, on lui parle, il lance des threads. Les
	// derniers échanges s'affichent au-dessus du champ de saisie.
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import AppIcon from './AppIcon.svelte';
	import Echange from '../Echange.svelte';
	import HubioMark from './HubioMark.svelte';
	import { lireCommande } from '#lib/commandes.js';
	import SquareIcon from '@lucide/svelte/icons/square';
	import { ink } from '#lib/palette.js';
	import Settings2Icon from '@lucide/svelte/icons/settings-2';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';

	let {
		salutation,
		jour,
		exchanges,
		helpers,
		available,
		agentName,
		onsend,
		onthread,
		oncommand,
		onstop,
		modele = '',
		texte = $bindable('')
	}: {
		salutation: string;
		jour: string;
		exchanges: Exchange[];
		/** Les agents à qui Hubio peut confier une tâche. */
		helpers: { id: string; name: string }[];
		/** L'agent natif est installé. */
		available: boolean;
		agentName: (id?: string) => string | undefined;
		onsend: (text: string) => void;
		onthread: (id: number) => void;
		/** Une commande tapée dans le champ (« /clear »). */
		oncommand: (nom: string) => void;
		/** Le modèle utilisé en ce moment (indicateur à côté du bouton d'envoi). */
		modele?: string;
		/** Arrêter la demande en cours. */
		onstop: (task: number) => void;
		/** Le texte en cours de saisie (le même que dans la conversation des autres pages). */
		texte?: string;
	} = $props();

	let champ: HTMLInputElement | undefined = $state();

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t) return;
		const c = lireCommande(t);
		if (c) {
			inconnue = c.connue ? '' : c.nom;
			if (c.connue) oncommand(c.nom);
		} else {
			inconnue = '';
			onsend(encoder(t));
		}
		texte = '';
	}

	let inconnue = $state('');
	/** La demande à laquelle Hubio travaille : le bouton d'envoi devient « arrêter » tant que le champ est vide. */
	const enCours = $derived(exchanges.find((e) => e.working && !e.queued));

	// Le champ a le focus : son cadre le montre.
	let saisieActive = $state(false);
	onMount(() => champ?.focus());
</script>

<section class="chat">
	<header class="accueil">
		<HubioMark size="lg" />
		<div class="min-w-0">
			<h1>{salutation}, I'm Hubio.</h1>
			<p>{jour}</p>
		</div>
	</header>

	{#if exchanges.length > 0}
		<ol class="echanges">
			{#each exchanges as ex (ex.task.id)}
				<li>
					<Echange {ex} {agentName} {onthread} {onstop} />
				</li>
			{/each}
		</ol>
	{/if}

	<div class="flex flex-col gap-3">
		<form class="saisie" class:focus={saisieActive} onsubmit={envoyer}>
			<input
				bind:this={champ}
				use:mentions
				bind:value={texte}
				placeholder={available ? 'Ask Hubio anything…' : 'The native agent is not installed'}
				aria-label="Message to Hubio"
				autocomplete="off"
				disabled={!available}
				onfocus={() => (saisieActive = true)}
				onblur={() => (saisieActive = false)}
			/>
			{#if modele}<a class="modele" href={resolve('/settings')} title="The model in use right now (Settings)">{modele}</a>{/if}
			{#if enCours && !texte.trim()}
				<button type="button" class="envoyer" aria-label="Stop the reply" title="Stop the reply" onclick={() => onstop(enCours.task.id)}>
					<SquareIcon class="size-3.5" color={ink.onLight} fill={ink.onLight} />
				</button>
			{:else}
				<button type="submit" class="envoyer" disabled={!available} aria-label="Send">
					<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} />
				</button>
			{/if}
		</form>
		{#if inconnue}<p class="inconnue">Unknown command: /{inconnue}. Type “/” to see the ones that exist.</p>{/if}

		<p class="aides">
			{#if helpers.length > 0}
				<span>Hubio can hand a task to</span>
				{#each helpers as h (h.id)}
					<span class="aide"><AppIcon id={h.id} kind="agent" size="xs" /> {h.name}</span>
				{/each}
			{/if}
			<a class="gerer" href={resolve('/agents/manage')} title="View, create and edit agents">
				<Settings2Icon class="size-3.5" color={ink.faint} /> Manage agents
			</a>
		</p>
	</div>
</section>

<style>
	.chat {
		display: flex;
		flex-direction: column;
		gap: 2rem;
	}
	.accueil {
		display: flex;
		align-items: center;
		gap: 0.875rem;
	}
	.accueil h1 {
		font-size: 1.5rem;
		font-weight: 600;
		line-height: 1.25;
		letter-spacing: -0.02em;
		color: var(--hb-text);
	}
	.accueil p {
		margin-top: 0.125rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.echanges {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 1.75rem;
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
	.inconnue {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.saisie {
		/* Le menu des mentions (@) se pose au-dessus. */
		position: relative;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 3.25rem;
		padding: 0 0.5rem 0 1.125rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line-strong);
	}
	/* Une classe et non :focus-within, que Servo 0.8 ne connaît pas. */
	.saisie.focus {
		border-color: var(--hb-accent);
		background: var(--hb-surface-hover);
		box-shadow: var(--hb-focus-ring);
	}
	.saisie input {
		flex: 1;
		min-width: 0;
		background: transparent;
		border: 0;
		outline: none;
		color: var(--hb-text);
		font-size: 1rem;
	}
	.saisie input::placeholder {
		color: var(--hb-text-3);
	}
	/* Servo sélectionne le texte indicatif d'un champ vide qui a le focus. */
	.saisie input:placeholder-shown::selection {
		background: transparent;
	}
	.envoyer {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2.25rem;
		height: 2.25rem;
		border-radius: 0.625rem;
		background: var(--hb-text);
		cursor: pointer;
		flex: none;
	}
	.envoyer:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.aides {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem 1rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.gerer {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		margin-left: auto;
		color: var(--hb-text-2);
		text-decoration: none;
	}
	.gerer:hover {
		color: var(--hb-text);
	}
	.aide {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		color: var(--hb-text-2);
	}
</style>
