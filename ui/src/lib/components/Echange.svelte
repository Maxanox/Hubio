<script lang="ts">
	// Un échange d'une conversation avec Hubio : la demande (une bulle), puis
	// ce que Hubio en fait, dans l'ordre : la notation du thread qui l'a
	// réveillé, sa liste de tâches, sa réponse, ses questions, les accords
	// qu'il attend, ce qu'il fait en ce moment, les threads qu'il a lancés.
	// Le même rendu à l'accueil, dans un hub et dans la conversation dépliée.
	import type { PendingRequest, Resolution } from '#lib';
	import type { Exchange } from './home/HubioChat.svelte';
	import AccordRow from './hub/AccordRow.svelte';
	import TodoCard from './TodoCard.svelte';
	import WakeNote from './WakeNote.svelte';
	import ChoiceCard from './ChoiceCard.svelte';
	import Activite from './Activite.svelte';
	import Reponse from './Reponse.svelte';
	import Demande from './Demande.svelte';
	import ThreadNote from './ThreadNote.svelte';

	let {
		ex,
		waiting,
		accords = [],
		agentName,
		onthread,
		onresolve,
		onstop
	}: {
		ex: Exchange;
		/** Les tâches qui attendent un accord (les accords s'affichent alors sur place). */
		waiting?: Set<number>;
		accords?: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		onthread: (task: number) => void;
		onresolve?: (request: number, decision: Resolution) => void;
		/** Retirer une demande de la file d'attente. */
		onstop?: (task: number) => void;
	} = $props();

	const attend = $derived(!!waiting?.has(ex.task.id) && !!onresolve);
	const lieu = $derived(
		ex.model?.location === 'cloud' ? 'nuage' : ex.model?.location === 'local' ? 'sur cette machine' : ''
	);
</script>

<div class="echange hb-enter">
	{#if !ex.wake}<p class="demande"><Demande texte={ex.task.description} {onthread} /></p>{/if}
	<div class="reponse">
		{#if ex.wake}<WakeNote threads={ex.wake} onopen={onthread} />{/if}
		{#if ex.task.todo?.length}<TodoCard items={ex.task.todo} frozen={!ex.working} />{/if}
		{#if ex.reply}<Reponse texte={ex.reply} streaming={ex.working} {onthread} />{/if}
		{#each [ex.task, ...ex.threads] as t (t.id)}
			{#each t.questions ?? [] as q (q.request)}
				<ChoiceCard
					question={q}
					title={t.id === ex.task.id ? undefined : t.description}
					frozen={['done', 'cancelled', 'failed'].includes(t.state)}
				/>
			{/each}
		{/each}
		{#if ex.queued}
			<p class="note">
				En file d'attente : Hubio finit d'abord la demande précédente.
				{#if onstop}<button class="retirer" onclick={() => onstop(ex.task.id)}>Retirer</button>{/if}
			</p>
		{:else if attend}
			{#each accords.filter((a) => a.task === ex.task.id) as a (a.request)}
				<AccordRow request={a} {agentName} onresolve={onresolve!} onopen={onthread} />
			{/each}
		{:else if ex.working && !ex.task.questions?.some((q) => q.choice === undefined)}
			<Activite label={ex.activity ?? 'Hubio travaille'} since={ex.since} />
		{:else if ex.task.state === 'cancelled'}
			<p class="note">Arrêté.</p>
		{:else if ex.task.state === 'failed'}
			<p class="note echec">Hubio n'a pas pu répondre.{#if ex.error}&nbsp;{ex.error}{/if}</p>
		{/if}
		{#if ex.model && !ex.working && ex.reply}
			<p class="modele" title="Le modèle qui a écrit cette réponse">
				{ex.model.model}{#if lieu}&nbsp;· {lieu}{/if}
			</p>
		{/if}
		{#if ex.threads.length > 0}
			<!-- Les threads lancés, notés sous la réponse. -->
			<div class="flex flex-col items-start">
				{#each ex.threads as t (t.id)}
					<ThreadNote task={t} waiting={waiting?.has(t.id)} agent={agentName(t.agent)} onopen={onthread} />
				{/each}
			</div>
		{/if}
	</div>
</div>

<style>
	.echange {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	.demande {
		align-self: flex-end;
		max-width: 85%;
		margin: 0;
		padding: 0.5rem 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-md);
		line-height: 1.5;
		color: var(--hb-text);
	}
	.reponse {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		min-width: 0;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text);
	}
	.note,
	.modele {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.modele {
		font-size: var(--hb-text-xs);
	}
	.echec {
		color: var(--hb-danger);
	}
	.retirer {
		margin-left: 0.375rem;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: var(--hb-text-2);
		text-decoration: underline;
		cursor: pointer;
	}
	.retirer:hover {
		color: var(--hb-text);
	}
</style>
