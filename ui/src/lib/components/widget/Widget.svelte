<script lang="ts">
	// Le widget d'une app, dans un bloc du Home ou d'un hub. Deux formes :
	// une vue en briques (`view`, ou `views.S|M|L` pour une taille), que
	// Brick.svelte dessine ; sinon la carte simple (titre, valeur, légende,
	// barre, lignes), qui montre plus de lignes quand le bloc grandit. Un
	// clic ouvre l'app. Le widget ne reçoit que des données vérifiées par le
	// cœur : jamais de HTML ni de code.
	import type { PreviewCard } from '#lib/hubs.js';
	import { core } from '#lib/core.js';
	import Brick from './Brick.svelte';
	import { ICONES } from './icons.js';
	import { cartePour, heure, prochainChangement, seconde, vivant, vuePour, type WidgetNode, type WidgetSize } from './widget.js';

	let {
		card: brute,
		label,
		size,
		updated = null,
		app = null,
		ouvrable = true,
		onopen,
		onchange
	}: {
		/** L'app du widget : ses actions passent par le cœur en son nom. */
		app?: string | null;
		/** Faux pour un widget fait par Hubio : rien à ouvrir, donc ni bouton ni main. */
		ouvrable?: boolean;
		/** Une action a changé la carte : le parent la relit. */
		onchange?: () => void;
		card: PreviewCard | null;
		/** Quand l'app a donné la carte (ms), pour « Updated 3 h ago ». */
		updated?: number | null;
		/** Ce que montre le widget (table [widget] du manifeste). */
		label: string;
		size: WidgetSize;
		/** Ouvre l'app, sur un repère (`item`) si une ligne ou une brique en donne un. */
		onopen: (item?: string) => void;
	} = $props();

	// Les actions (W3). Un toucher joue l'action ; `confirm` en demande un
	// second dans les 4 s. Le résultat s'affiche sur place (principe 8 bis).
	let aConfirmer: string | null = $state(null);
	let enCours: string | null = $state(null);
	let faite: string | null = $state(null);
	let rate = $state('');
	let delaiConfirmer: ReturnType<typeof setTimeout> | undefined;
	// Une autre carte : une confirmation en attente ne vaut plus.
	$effect(() => {
		void brute;
		aConfirmer = null;
	});
	let delaiRate: ReturnType<typeof setTimeout> | undefined;
	async function agir(id: string, parBrique = false) {
		const a = (card?.actions ?? []).find((x) => x.id === id);
		if (!a || !app || enCours) return;
		// Une brique ne montre pas toujours son verbe : écrire demande alors
		// un second toucher, qui le dit (« Tap again: +1 glass »).
		const confirmer = a.confirm || (parBrique && a.do !== 'open');
		if (confirmer && aConfirmer !== id) {
			aConfirmer = id;
			clearTimeout(delaiConfirmer);
			delaiConfirmer = setTimeout(() => (aConfirmer = null), 4000);
			return;
		}
		aConfirmer = null;
		rate = '';
		enCours = id;
		try {
			const r = await core.widgetAction(app, id);
			if (r.open) return onopen(r.item ?? undefined);
			faite = id;
			setTimeout(() => (faite = faite === id ? null : faite), 1600);
			onchange?.();
		} catch (e) {
			rate = (e as Error).message;
			clearTimeout(delaiRate);
			delaiRate = setTimeout(() => (rate = ''), 6000);
		} finally {
			enCours = null;
		}
	}
	function clic(e: MouseEvent) {
		const cible = e.target as Element | null;
		// Un bouton d'action (même désactivé) ne rouvre jamais l'app.
		if (cible?.closest?.('.actions')) return;
		const t = cible?.closest?.('[data-touche]');
		const quoi = t?.getAttribute('data-touche') ?? '';
		if (quoi.startsWith('a:')) return void agir(quoi.slice(2), true);
		if (quoi.startsWith('i:')) return onopen(quoi.slice(2));
		onopen();
	}
	function clavier(e: KeyboardEvent) {
		// Entrée sur un bouton d'action : c'est le bouton qui agit.
		if (e.target !== e.currentTarget) return;
		if (e.key === 'Enter' || e.key === ' ') {
			e.preventDefault();
			onopen();
		}
	}

	// L'heure vivante (comptes à rebours, « il y a 5 min ») avance sans
	// l'app : à la seconde pour un compte à rebours de moins d'une heure, à
	// la minute sinon ; pas d'horloge sans heure dans l'arbre.
	let now = $state(Date.now());
	// La carte du moment : les entrées passées de la timeline appliquées.
	const card = $derived(cartePour(brute, now));
	const vue = $derived(vuePour(card, size));
	// La carte change d'elle-même (timeline, péremption) : un réveil juste
	// à ce moment-là, sans attendre l'app ni le relevé du Home.
	const prochain = $derived(prochainChangement(brute, now));
	$effect(() => {
		if (prochain === null) return;
		const cible = prochain;
		let t: ReturnType<typeof setTimeout>;
		// Réarmé tant que l'heure n'est pas là (un délai de plus de 24 jours
		// est coupé, une horloge peut reculer).
		const armer = () => {
			const dans = Math.min(Math.max(cible - Date.now(), 0) + 50, 2 ** 31 - 1);
			t = setTimeout(() => {
				now = Date.now();
				if (now < cible) armer();
			}, dans);
		};
		armer();
		return () => clearTimeout(t);
	});
	const perime = $derived(typeof brute?.expires_ms === 'number' && now >= brute.expires_ms);
	const etat = $derived(
		brute?.error
			? brute.error
			: perime
				? updated
					? `Out of date · updated ${heure(updated, 'relative', now).replace(/^now$/, 'just now')}`
					: 'Out of date'
				: null
	);
	// Relu à chaque tic : sous l'heure, le compte à rebours passe à la
	// seconde ; fini, il revient à la minute.
	const rapide = $derived(vivant(vue) && seconde(vue, now));
	// Périmée : « updated 3 h ago » avance aussi.
	const vieillit = $derived(typeof brute?.expires_ms === 'number' && now >= brute.expires_ms && !!updated);
	$effect(() => {
		if (!vivant(vue) && !vieillit) return;
		const pas = rapide ? 1000 : 30000;
		const t = setInterval(() => (now = Date.now()), pas);
		return () => clearInterval(t);
	});

	// Sans padding à la racine, le cadre en donne un.
	const racine = $derived(vue && typeof vue.padding !== 'number' ? { ...vue, padding: 16 } : vue);
	const lignes = $derived(size === 'L' ? 6 : size === 'M' ? 3 : 2);
	// Les actions qu'aucune brique ne nomme deviennent des boutons en bas.
	function nommees(n: WidgetNode | undefined, out = new Set<string>()): Set<string> {
		if (!n) return out;
		if (typeof n.action === 'string') out.add(n.action);
		for (const c of n.children ?? []) nommees(c, out);
		return out;
	}
	const boutons = $derived.by(() => {
		const deja = nommees(vue);
		return (card?.actions ?? []).filter((a) => !deja.has(a.id));
	});
	// Une action nommée par une brique, à confirmer : dit sur la ligne d'état.
	const confirmeBrique = $derived(
		aConfirmer && !boutons.some((b) => b.id === aConfirmer)
			? (card?.actions ?? []).find((a) => a.id === aConfirmer)?.label
			: undefined
	);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (tabindex seulement quand role=button) -->
<div class={['widget', racine ? 'briques' : 'carte', etat && 'pale', ouvrable && 'ouvrable']} role={ouvrable ? 'button' : undefined} tabindex={ouvrable ? 0 : undefined} onclick={clic} onkeydown={clavier} title={ouvrable ? 'Open' : undefined}>
	{#if racine}
		<span class="racine"><Brick node={{ ...racine, width: 'fill', height: 'fill' }} {now} /></span>
	{:else}
		<span class="titre">{card?.title ?? label}</span>
		{#if !card}
			<span class="hb-hint">{ouvrable ? 'Nothing yet: the app shows it here once it has run.' : 'Nothing to show yet.'}</span>
		{:else}
			{#if card.value}
				<span class="valeur">{card.value}</span>
			{/if}
			{#if card.caption}
				<span class="hb-hint">{card.caption}</span>
			{/if}
			{#if typeof card.progress === 'number'}
				<span class="barre"><span style="width: {Math.round(card.progress * 100)}%"></span></span>
			{/if}
			{#if (card.items ?? []).length > 0}
				<span class="lignes">
					{#each (card.items ?? []).slice(0, lignes) as l, i (i)}
						<span class={['ligne', l.item && 'touchable']} data-touche={l.item ? 'i:' + l.item : undefined}>
							<span class="nom">{l.label}</span>
							{#if l.value}<span class="quand">{l.value}</span>{/if}
						</span>
					{/each}
					{#if (card.items ?? []).length > lignes}
						<span class="hb-hint">+{(card.items ?? []).length - lignes} more</span>
					{/if}
				</span>
			{/if}
		{/if}
	{/if}
	{#if boutons.length > 0}
		<span class="actions">
			{#each boutons as a (a.id)}
				{@const Icone = a.icon ? ICONES[a.icon] : undefined}
				<button
					class={['action', aConfirmer === a.id && 'confirmer', faite === a.id && 'faite']}
					disabled={enCours !== null}
					onclick={(e) => {
						e.stopPropagation();
						agir(a.id);
					}}
				>
					{#if faite === a.id}✓ Done
					{:else}
						{#if Icone}<Icone size={14} data-n={a.id} />{/if}
						{aConfirmer === a.id ? `Confirm: ${a.label}` : a.label}
					{/if}
				</button>
			{/each}
		</span>
	{/if}
	{#if rate || confirmeBrique}
		<span class={['etat', rate && 'erreur']}>{rate || `Tap again: ${confirmeBrique}`}</span>
	{:else if etat}
		<span class={['etat', brute?.error && 'erreur']}>{etat}</span>
	{/if}
</div>

<style>
	.widget {
		display: flex;
		flex-direction: column;
		flex: 1;
		width: 100%;
		min-width: 0;
		min-height: 0;
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
	}
	.ouvrable {
		cursor: pointer;
	}
	.carte {
		gap: 0.35rem;
	}
	.touchable {
		cursor: pointer;
		border-radius: var(--hb-radius-sm, 6px);
	}
	.touchable:hover .nom {
		text-decoration: underline;
	}
	.actions {
		display: flex;
		gap: 0.4rem;
		padding: 0.4rem 0.75rem 0.6rem;
		flex-wrap: wrap;
	}
	.carte .actions {
		padding: 0.35rem 0 0;
	}
	.action {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		padding: 0.3rem 0.65rem;
		border: 1px solid var(--hb-line);
		border-radius: 9999px;
		background: var(--hb-surface);
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		transition: background-color 160ms, border-color 160ms, color 160ms;
	}
	.action:hover {
		background: var(--hb-surface-strong);
	}
	.action.confirmer {
		border-color: rgb(240, 180, 90);
		color: rgb(240, 180, 90);
	}
	.action.faite {
		border-color: rgb(80, 200, 140);
		color: rgb(80, 200, 140);
	}
	/* Périmée ou en erreur : la carte d'avant reste, pâlie, avec une ligne
	   qui dit pourquoi (la ligne, elle, reste nette). */
	.pale > :not(.etat) {
		opacity: 0.5;
	}
	.etat {
		display: block;
		padding: 0.3rem 0.75rem 0.4rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.carte .etat {
		padding: 0.2rem 0 0;
	}
	.etat.erreur {
		color: rgb(240, 180, 90);
	}
	.briques {
		height: 100%;
		border-radius: inherit;
		overflow: hidden;
	}
	.racine {
		display: flex;
		flex: 1;
		min-height: 0;
		border-radius: inherit;
	}
	.titre {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}
	.valeur {
		font-size: 1.75rem;
		font-weight: 600;
		line-height: 1.1;
	}
	.barre {
		display: block;
		height: 0.35rem;
		border-radius: 9999px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.barre span {
		display: block;
		height: 100%;
		border-radius: 9999px;
		background: var(--hb-accent);
	}
	.lignes {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.15rem;
	}
	.ligne {
		display: flex;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.quand {
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
</style>
