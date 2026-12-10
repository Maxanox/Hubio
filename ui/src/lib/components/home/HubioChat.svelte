<script lang="ts" module>
	import type { Task } from '#lib';

	/** Un échange avec Hubio : la demande (une tâche de l'orchestrateur), sa réponse, les threads lancés. */
	export interface Exchange {
		task: Task;
		/** Le dernier message de Hubio ; vide tant qu'il n'a rien dit. */
		reply: string;
		/** Hubio travaille encore sur cette demande. */
		working: boolean;
		threads: Task[];
	}
</script>

<script lang="ts">
	// L'agent natif : il accueille, on lui parle, il lance des threads. Les
	// derniers échanges s'affichent au-dessus du champ de saisie.
	import { onMount } from 'svelte';
	import AppIcon from './AppIcon.svelte';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import LoaderIcon from '@lucide/svelte/icons/loader-circle';

	let {
		salutation,
		jour,
		exchanges,
		helpers,
		available,
		agentName,
		onsend,
		onthread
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
	} = $props();

	let texte = $state('');
	let champ: HTMLInputElement | undefined = $state();

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t) return;
		onsend(t);
		texte = '';
	}

	onMount(() => champ?.focus());
</script>

<section class="flex flex-col gap-5">
	<header class="flex items-center gap-4">
		<span class="avatar"><SparklesIcon class="size-6" color="rgb(255, 255, 255)" /></span>
		<div>
			<h1 class="text-3xl font-light tracking-tight">{salutation}, je suis Hubio.</h1>
			<p class="text-white/60">{jour}</p>
		</div>
	</header>

	{#if exchanges.length > 0}
		<ol class="flex flex-col gap-4">
			{#each exchanges as ex (ex.task.id)}
				<li class="flex flex-col gap-2">
					<p class="demande">{ex.task.description}</p>
					<div class="reponse">
						<span class="mini"><SparklesIcon class="size-3.5" color="rgb(255, 255, 255)" /></span>
						<div class="flex min-w-0 flex-1 flex-col gap-2">
							{#if ex.reply}
								<p>{ex.reply}</p>
							{/if}
							{#if ex.working}
								<p class="flex items-center gap-2 text-white/55">
									<LoaderIcon class="size-3.5" color="rgb(165, 180, 252)" /> Hubio travaille…
								</p>
							{:else if !ex.reply && ex.task.state === 'failed'}
								<p class="text-red-300">Hubio n'a pas pu répondre.</p>
							{/if}
							{#if ex.threads.length > 0}
								<div class="flex flex-wrap gap-2">
									{#each ex.threads as t (t.id)}
										<button class="puce" onclick={() => onthread(t.id)} title="Ouvrir le thread">
											<AppIcon id={t.agent ?? ''} kind="agent" size="sm" />
											<span class="truncate">{agentName(t.agent)}</span>
											<span class="text-white/45">#{t.id}</span>
										</button>
									{/each}
								</div>
							{/if}
						</div>
					</div>
				</li>
			{/each}
		</ol>
	{/if}

	<form class="saisie" onsubmit={envoyer}>
		<input
			bind:this={champ}
			bind:value={texte}
			placeholder={available ? 'Demande quelque chose à Hubio…' : "L'agent natif n'est pas installé"}
			aria-label="Message pour Hubio"
			autocomplete="off"
			disabled={!available}
		/>
		<button type="submit" class="envoyer" disabled={!available} aria-label="Envoyer">
			<ArrowUpIcon class="size-4" color="rgb(23, 23, 23)" />
		</button>
	</form>

	{#if helpers.length > 0}
		<p class="flex flex-wrap items-center gap-2 text-xs text-white/50">
			Hubio peut confier une tâche à
			{#each helpers as h (h.id)}
				<span class="agent"><AppIcon id={h.id} kind="agent" size="sm" /> {h.name}</span>
			{/each}
		</p>
	{/if}
</section>

<style>
	.avatar {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 3.25rem;
		height: 3.25rem;
		border-radius: 999px;
		background: linear-gradient(135deg, rgb(129 140 248), rgb(236 72 153));
		box-shadow: 0 10px 30px rgb(129 140 248 / 0.35);
		flex: none;
	}
	.mini {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.6rem;
		height: 1.6rem;
		border-radius: 999px;
		background: linear-gradient(135deg, rgb(129 140 248), rgb(236 72 153));
		flex: none;
	}
	.demande {
		align-self: flex-end;
		max-width: 80%;
		padding: 0.55rem 0.9rem;
		border-radius: 1rem 1rem 0.3rem 1rem;
		background: rgb(255 255 255 / 0.12);
		font-size: 0.9375rem;
	}
	.reponse {
		display: flex;
		align-items: flex-start;
		gap: 0.65rem;
		font-size: 0.9375rem;
		line-height: 1.5;
		color: rgb(255 255 255 / 0.9);
	}
	.puce,
	.agent {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		max-width: 16rem;
		padding: 0.25rem 0.6rem 0.25rem 0.3rem;
		border-radius: 999px;
		background: rgb(255 255 255 / 0.08);
		border: 1px solid rgb(255 255 255 / 0.12);
		color: rgb(255 255 255);
		font-size: 0.8125rem;
	}
	.puce {
		cursor: pointer;
	}
	.puce:hover {
		background: rgb(255 255 255 / 0.14);
	}
	.agent {
		font-size: 0.75rem;
		color: rgb(255 255 255 / 0.75);
	}
	.saisie {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 3.25rem;
		padding: 0 0.45rem 0 1.1rem;
		border-radius: 1rem;
		background: rgb(255 255 255 / 0.1);
		border: 1px solid rgb(255 255 255 / 0.14);
		box-shadow: 0 20px 40px rgb(0 0 0 / 0.25);
	}
	.saisie:focus-within {
		border-color: rgb(165 180 252 / 0.7);
		background: rgb(255 255 255 / 0.13);
	}
	.saisie input {
		flex: 1;
		min-width: 0;
		background: transparent;
		border: 0;
		outline: none;
		color: rgb(255 255 255);
		font-size: 1.0625rem;
	}
	.saisie input::placeholder {
		color: rgb(255 255 255 / 0.5);
	}
	/* Servo sélectionne le texte indicatif d'un champ vide qui a le focus. */
	.saisie input:placeholder-shown::selection {
		background: transparent;
	}
	.envoyer {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 0.75rem;
		background: rgb(255 255 255);
		cursor: pointer;
	}
	.envoyer:disabled {
		opacity: 0.4;
		cursor: default;
	}
</style>
