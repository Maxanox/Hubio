<script lang="ts">
	// Une question d'agent (outil ask_user) : deux à quatre choix, A, B, C…
	// Une fois le choix fait, lui seul reste visible, coché.
	import { core, type Question } from '#lib';

	let {
		question,
		/** Le thread qui pose la question, quand la carte est montrée ailleurs que dans son fil. */
		title,
		/** La tâche est finie sans réponse : la carte reste, sans boutons. */
		frozen = false,
		onanswered
	}: { question: Question; title?: string; frozen?: boolean; onanswered?: () => void } = $props();

	const letters = 'ABCD';
	let sending = $state<number | undefined>();
	let error = $state('');
	// Le choix montré : celui du cœur, ou celui qu'on vient d'envoyer.
	const chosen = $derived(question.choice ?? sending);

	async function choose(i: number) {
		if (chosen !== undefined || frozen) return;
		sending = i;
		error = '';
		try {
			await core.answerQuestion(question.request, i);
			onanswered?.();
		} catch (e) {
			sending = undefined;
			error = e instanceof Error ? e.message : String(e);
		}
	}
</script>

<section class={['choice', chosen === undefined && !frozen && 'open']}>
	{#if title}<p class="feed">{title}</p>{/if}
	<p class="question">{question.question}</p>
	<div class="options">
		{#each question.options as option, i (i)}
			{#if chosen === undefined}
				<button class="option" disabled={frozen} onclick={() => choose(i)}>
					<span class="letter">{letters[i]}</span>
					<span class="text">
						<span class="label">
							{option.label}
							{#if question.recommended === i}<span class="advice">recommended</span>{/if}
						</span>
						{#if option.detail}<span class="detail">{option.detail}</span>{/if}
					</span>
				</button>
			{:else if chosen === i}
				<div class="option picked hb-enter">
					<span class="letter checked" aria-hidden="true">
						<svg viewBox="0 0 12 12" data-n="choice-{question.request}"><path d="M3 6.2 5.2 8.4 9 4.2" /></svg>
					</span>
					<span class="text">
						<span class="label">{option.label}</span>
						{#if option.detail}<span class="detail">{option.detail}</span>{/if}
					</span>
				</div>
			{/if}
		{/each}
	</div>
	{#if frozen && chosen === undefined}<p class="note">Left unanswered.</p>{/if}
	{#if error}<p class="note error">{error}</p>{/if}
</section>

<style>
	.choice {
		align-self: stretch;
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem 0.875rem;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
	}
	/* Une question ouverte t'attend : même signe que les accords. */
	.choice.open {
		border: 1px dashed var(--hb-warn);
	}
	.feed {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.question {
		font-size: var(--hb-text-md);
		font-weight: 500;
		line-height: 1.45;
		color: var(--hb-text);
	}
	.options {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.option {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		width: 100%;
		margin: 0;
		padding: 0.5rem 0.625rem;
		border: 1px solid transparent;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		text-align: left;
		color: var(--hb-text);
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	button.option {
		cursor: pointer;
		border-color: var(--hb-line);
	}
	button.option:hover:not(:disabled),
	button.option:focus-visible {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		outline: none;
	}
	button.option:disabled {
		cursor: default;
		color: var(--hb-text-2);
	}
	.option.picked {
		padding-left: 0;
		padding-right: 0;
	}
	.letter {
		flex: none;
		display: grid;
		place-items: center;
		width: 1.25rem;
		height: 1.25rem;
		margin-top: 0.0625rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface-strong);
		font-size: var(--hb-text-xs);
		font-weight: 600;
		color: var(--hb-text-2);
	}
	.letter.checked {
		border-radius: 50%;
		background: var(--hb-accent);
	}
	.letter svg {
		width: 0.75rem;
		height: 0.75rem;
		fill: none;
		stroke: var(--hb-bg);
		stroke-width: 1.75;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.text {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.label {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		line-height: 1.45;
	}
	.advice {
		margin-left: 0.375rem;
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-accent);
	}
	.detail {
		font-size: var(--hb-text-xs);
		line-height: 1.5;
		color: var(--hb-text-2);
	}
	.note {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.note.error {
		color: var(--hb-danger);
	}
</style>
