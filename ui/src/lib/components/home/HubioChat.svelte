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
	}
</script>

<script lang="ts">
	import { mentions, encoder } from '#lib/mentions.js';
	// L'agent natif : il accueille, on lui parle, il lance des threads. Les
	// derniers échanges s'affichent au-dessus du champ de saisie.
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import AppIcon from './AppIcon.svelte';
	import TodoCard from '../TodoCard.svelte';
	import WakeNote from '../WakeNote.svelte';
	import ChoiceCard from '../ChoiceCard.svelte';
	import Activite from '../Activite.svelte';
	import Reponse from '../Reponse.svelte';
	import Demande from '../Demande.svelte';
	import ThreadNote from '../ThreadNote.svelte';
	import HubioMark from './HubioMark.svelte';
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
		/** Le texte en cours de saisie (le même que dans la conversation des autres pages). */
		texte?: string;
	} = $props();

	let champ: HTMLInputElement | undefined = $state();

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t) return;
		onsend(encoder(t));
		texte = '';
	}

	// Le champ a le focus : son cadre le montre.
	let saisieActive = $state(false);
	onMount(() => champ?.focus());
</script>

<section class="chat">
	<header class="accueil">
		<HubioMark size="lg" />
		<div class="min-w-0">
			<h1>{salutation}, je suis Hubio.</h1>
			<p>{jour}</p>
		</div>
	</header>

	{#if exchanges.length > 0}
		<ol class="echanges">
			{#each exchanges as ex (ex.task.id)}
				<li class="echange hb-enter">
					{#if !ex.wake}<p class="demande"><Demande texte={ex.task.description} {onthread} /></p>{/if}
					<div class="reponse">
						<HubioMark />
						<div class="flex min-w-0 flex-1 flex-col gap-2.5">
							{#if ex.wake}<WakeNote threads={ex.wake} onopen={onthread} />{/if}
							{#if ex.task.todo?.length}<TodoCard items={ex.task.todo} frozen={!ex.working} />{/if}
							{#if ex.reply}
								<Reponse texte={ex.reply} streaming={ex.working} {onthread} />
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
							{#if ex.working && !ex.task.questions?.some((q) => q.choice === undefined)}
								<Activite label={ex.activity ?? 'Hubio travaille'} />
							{:else if !ex.reply && ex.task.state === 'failed'}
								<p class="echec">Hubio n'a pas pu répondre.</p>
							{/if}
							{#if ex.threads.length > 0}
								<!-- Les threads lancés, notés sous la réponse. -->
								<div class="flex flex-col items-start">
									{#each ex.threads as t (t.id)}
										<ThreadNote task={t} agent={agentName(t.agent)} onopen={onthread} />
									{/each}
								</div>
							{/if}
						</div>
					</div>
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
				placeholder={available ? 'Demande quelque chose à Hubio…' : "L'agent natif n'est pas installé"}
				aria-label="Message pour Hubio"
				autocomplete="off"
				disabled={!available}
				onfocus={() => (saisieActive = true)}
				onblur={() => (saisieActive = false)}
			/>
			<button type="submit" class="envoyer" disabled={!available} aria-label="Envoyer">
				<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} />
			</button>
		</form>

		<p class="aides">
			{#if helpers.length > 0}
				<span>Hubio peut confier une tâche à</span>
				{#each helpers as h (h.id)}
					<span class="aide"><AppIcon id={h.id} kind="agent" size="xs" /> {h.name}</span>
				{/each}
			{/if}
			<a class="gerer" href={resolve('/agents/manage')} title="Voir, créer et modifier les agents">
				<Settings2Icon class="size-3.5" color={ink.faint} /> Gérer les agents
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
		display: flex;
		flex-direction: column;
		gap: 1.75rem;
	}
	.echange {
		display: flex;
		flex-direction: column;
		gap: 0.875rem;
	}
	.demande {
		align-self: flex-end;
		max-width: 80%;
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
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	.echec {
		color: var(--hb-danger);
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
