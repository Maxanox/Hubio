<script lang="ts" module>
	// Les échanges déjà montrés : un échange n'entre en scène qu'une fois, à
	// sa création. Revenir sur une page ne rejoue pas l'entrée de toute la
	// conversation (un fondu de cette taille coûte cher en rendu logiciel).
	const montres = new Set<number>();
</script>

<script lang="ts">
	import { untrack } from 'svelte';
	// Un échange d'une conversation avec Hubio : la demande (une bulle), puis
	// ce que Hubio en fait, dans l'ordre : la notation du thread qui l'a
	// réveillé, sa liste de tâches, sa réponse, ses questions, les accords
	// qu'il attend, ce qu'il fait en ce moment, les threads qu'il a lancés.
	// Le même rendu à l'accueil, dans un hub et dans la conversation dépliée.
	import type { PendingRequest, Resolution } from '#lib';
	import type { Exchange } from '#lib/exchange.js';
	import { session } from '#lib/session.svelte.js';
	import AccordRow from './hub/AccordRow.svelte';
	import TodoCard from './TodoCard.svelte';
	import WakeNote from './WakeNote.svelte';
	import ChoiceCard from './ChoiceCard.svelte';
	import Activite from './Activite.svelte';
	import Etapes from './Etapes.svelte';
	import Reponse from './Reponse.svelte';
	import Demande from './Demande.svelte';
	import ThreadNote from './ThreadNote.svelte';

	let {
		ex,
		waiting,
		accords,
		agentName,
		onthread,
		onresolve,
		onstop
	}: {
		ex: Exchange;
		/**
		 * Les tâches qui attendent un accord, les accords, et de quoi y répondre :
		 * ils s'affichent sur place, là où on regarde. Par défaut ceux de la
		 * session (toute conversation avec Hubio les montre).
		 */
		waiting?: Set<number>;
		accords?: PendingRequest[];
		agentName: (id?: string) => string | undefined;
		onthread: (task: number) => void;
		onresolve?: (request: number, decision: Resolution) => void;
		/** Retirer une demande de la file d'attente. */
		onstop?: (task: number) => void;
	} = $props();

	const entre = untrack(() => ex.working && !montres.has(ex.task.id));
	untrack(() => montres.add(ex.task.id));
	const repondre = $derived(onresolve ?? session.resoudre);
	const miens = $derived((accords ?? session.pending).filter((a) => a.task === ex.task.id));
	const attend = $derived((waiting ?? session.attendent).has(ex.task.id) && miens.length > 0);
</script>

<div class={['echange', entre && 'hb-enter']}>
	{#if !ex.wake}<p class="demande"><Demande texte={ex.task.description} {onthread} /></p>{/if}
	<div class="reponse">
		{#if ex.wake}<WakeNote threads={ex.wake} onopen={onthread} />{/if}
		{#if ex.task.todo?.length}<TodoCard items={ex.task.todo} frozen={!ex.working} />{/if}
		<Etapes steps={ex.steps} working={ex.working} n={ex.task.id} />
		{#if ex.reply}<Reponse texte={ex.reply} streaming={ex.working} {onthread} />{/if}
		{#if ex.compacted && !ex.working}
			<!-- Rien n'a disparu de l'écran : seul ce que le modèle relit a été résumé. -->
			<p class="note">Hubio summarized the earlier conversation to keep it in the model's memory.</p>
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
		{#if ex.queued}
			<p class="note">
				Queued: Hubio finishes the previous request first.
				{#if onstop}<button class="retirer" onclick={() => onstop(ex.task.id)}>Remove</button>{/if}
			</p>
		{:else if attend}
			{#each miens as a (a.request)}
				<AccordRow request={a} {agentName} inHub={!!ex.task.hub} onresolve={repondre} onopen={onthread} />
			{/each}
		{:else if ex.working && !ex.task.questions?.some((q) => q.choice === undefined)}
			<Activite label={ex.activity ?? 'Hubio is working'} since={ex.since} />
		{:else if ex.task.state === 'cancelled'}
			<p class="note">Stopped.</p>
		{:else if ex.task.state === 'failed'}
			<p class="note echec">Hubio couldn't reply.{#if ex.error}&nbsp;{ex.error}{/if}</p>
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
	.note {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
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
