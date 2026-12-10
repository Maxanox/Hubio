<script lang="ts" module>
	let numero = 0;
</script>

<script lang="ts">
	// La barre d'intention hors d'un hub (galerie des apps, app ouverte
	// seule) : on demande quelque chose à Hubio, qui répond à l'accueil.
	// Flottante en bas, centrée sur la boîte du contenu (la colonne où l'on lit
	// ou écrit), pas sur toute la largeur de l'écran.
	import HubioMark from './HubioMark.svelte';
	import { ink } from '#lib/palette.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';

	let {
		available,
		centre = null,
		placeholder = 'Demande quelque chose à Hubio…',
		texte = $bindable(''),
		note = '',
		onsend
	}: {
		available: boolean;
		/** La boîte du contenu, en pixels de la page. */
		centre?: { x: number; width: number } | null;
		placeholder?: string;
		texte?: string;
		/** Une ligne sous la barre (« Envoyé à Hubio… »). */
		note?: string;
		onsend: (text: string) => void;
	} = $props();

	let saisieActive = $state(false);
	let champ: HTMLInputElement | undefined = $state();

	/** Met le focus dans la barre, curseur à la fin (« Créer une app »). */
	export function focus() {
		champ?.focus();
		const n = champ?.value.length ?? 0;
		champ?.setSelectionRange(n, n);
	}

	function envoyer(event: SubmitEvent) {
		event.preventDefault();
		const t = texte.trim();
		if (!t || !available) return;
		onsend(t);
		texte = '';
	}

	const placement = $derived(
		centre
			? `left: ${Math.round(centre.x + centre.width / 2)}px; width: min(50rem, ${Math.round(Math.max(centre.width, 416))}px, calc(100vw - 3rem));`
			: undefined
	);
	// Un numéro par exemplaire (deux SVG identiques sous Servo : un seul s'affiche).
	const n = ++numero;
</script>

<div class="intention" style={placement}>
	{#if note}<p class="note">{note}</p>{/if}
	<form class="saisie" class:focus={saisieActive} onsubmit={envoyer}>
		<HubioMark />
		<input
			bind:this={champ}
			bind:value={texte}
			placeholder={available ? placeholder : "L'agent natif n'est pas installé"}
			aria-label="Message pour Hubio"
			autocomplete="off"
			disabled={!available}
			onfocus={() => (saisieActive = true)}
			onblur={() => (saisieActive = false)}
		/>
		<button type="submit" class="envoyer" disabled={!available} aria-label="Envoyer">
			<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} data-n={n} />
		</button>
	</form>
</div>

<style>
	.intention {
		position: fixed;
		left: 50%;
		bottom: 1.25rem;
		z-index: 20;
		width: min(50rem, calc(100vw - 3rem));
		transform: translateX(-50%);
	}
	.note {
		margin: 0 0 0.5rem;
		text-align: center;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.saisie {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		height: 3.5rem;
		padding: 0 0.625rem 0 0.875rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		border: 1px solid var(--hb-line-strong);
		box-shadow: 0 1rem 2.5rem rgb(0 0 0 / 0.4);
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
