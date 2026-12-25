<script lang="ts">
	// Le widget d'une app, dans un bloc du Home ou d'un hub. Deux formes :
	// une vue en briques (`view`, ou `views.S|M|L` pour une taille), que
	// Brick.svelte dessine ; sinon la carte simple (titre, valeur, légende,
	// barre, lignes), qui montre plus de lignes quand le bloc grandit. Un
	// clic ouvre l'app. Le widget ne reçoit que des données vérifiées par le
	// cœur : jamais de HTML ni de code.
	import type { PreviewCard } from '#lib/hubs.js';
	import { core } from '#lib/core.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import { appTheme, isLight } from '#lib/palette.svelte.js';
	import { scene } from './art.js';
	import './fonts.css';
	import Brick from './Brick.svelte';
	import NamedIcon from '../NamedIcon.svelte';
	import { n as number } from '#lib/svg-number.js';
	import { cardFor, color, fontStyle, lookOf, pageLook, time, nextChange, second, live, viewFor, type WidgetNode, type WidgetSize } from './widget.js';

	let {
		card: rawCard,
		label,
		size,
		updated = null,
		app = null,
		openable = true,
		approved = true,
		plain = false,
		onopen,
		onchange
	}: {
		/** L'app du widget : ses actions passent par le cœur en son nom. */
		app?: string | null;
		/** Faux pour un widget fait par Hubio : rien à ouvrir, donc ni bouton ni main. */
		openable?: boolean;
		/** False while the user has not approved the app's rights: opening it
		 *  shows them first. */
		approved?: boolean;
		/** The colours of the page, whatever the card's theme. */
		plain?: boolean;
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
	let toConfirm: string | null = $state(null);
	let running: string | null = $state(null);
	let done: string | null = $state(null);
	let rate = $state('');
	let confirmTimer: ReturnType<typeof setTimeout> | undefined;
	// Une autre carte : une confirmation en attente ne vaut plus.
	$effect(() => {
		void rawCard;
		toConfirm = null;
	});
	let failTimer: ReturnType<typeof setTimeout> | undefined;
	async function act(id: string, byBrick = false) {
		const a = (card?.actions ?? []).find((x) => x.id === id);
		if (!a || !app || running) return;
		// Une brique ne montre pas toujours son verbe : écrire demande alors
		// un second toucher, qui le dit (« Tap again: +1 glass »).
		const confirm = a.confirm || (byBrick && a.do !== 'open');
		if (confirm && toConfirm !== id) {
			toConfirm = id;
			clearTimeout(confirmTimer);
			confirmTimer = setTimeout(() => (toConfirm = null), 4000);
			return;
		}
		toConfirm = null;
		rate = '';
		running = id;
		try {
			const r = await core.widgetAction(app, id);
			if (r.open) return onopen(r.item ?? undefined);
			done = id;
			setTimeout(() => (done = done === id ? null : done), 1600);
			onchange?.();
		} catch (e) {
			rate = (e as Error).message;
			clearTimeout(failTimer);
			failTimer = setTimeout(() => (rate = ''), 6000);
		} finally {
			running = null;
		}
	}
	function onClick(e: MouseEvent) {
		const target = e.target as Element | null;
		// Un bouton d'action (même désactivé) ne rouvre jamais l'app.
		if (target?.closest?.('.actions')) return;
		const t = target?.closest?.('[data-hit]');
		const what = t?.getAttribute('data-hit') ?? '';
		if (what.startsWith('a:')) return void act(what.slice(2), true);
		if (what.startsWith('i:')) return onopen(what.slice(2));
		onopen();
	}
	function onKeyboard(e: KeyboardEvent) {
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
	const card = $derived(cardFor(rawCard, now));
	const view = $derived(viewFor(card, size));
	// La carte change d'elle-même (timeline, péremption) : un réveil juste
	// à ce moment-là, sans attendre l'app ni le relevé du Home.
	const next = $derived(nextChange(rawCard, now));
	$effect(() => {
		if (next === null) return;
		const target = next;
		let t: ReturnType<typeof setTimeout>;
		// Réarmé tant que l'heure n'est pas là (un délai de plus de 24 jours
		// est coupé, une horloge peut reculer).
		const arm = () => {
			const inside = Math.min(Math.max(target - Date.now(), 0) + 50, 2 ** 31 - 1);
			t = setTimeout(() => {
				now = Date.now();
				if (now < target) arm();
			}, inside);
		};
		arm();
		return () => clearTimeout(t);
	});
	const expired = $derived(typeof rawCard?.expires_ms === 'number' && now >= rawCard.expires_ms);
	const status = $derived(
		rawCard?.error
			? rawCard.error
			: expired
				? updated
					? `Out of date · updated ${time(updated, 'relative', now).replace(/^now$/, 'just now')}`
					: 'Out of date'
				: null
	);
	// Relu à chaque tic : sous l'heure, le compte à rebours passe à la
	// seconde ; fini, il revient à la minute.
	const quick = $derived(live(view) && second(view, now));
	// Périmée : « updated 3 h ago » avance aussi.
	const aging = $derived(typeof rawCard?.expires_ms === 'number' && now >= rawCard.expires_ms && !!updated);
	$effect(() => {
		if (!live(view) && !aging) return;
		const step = quick ? 1000 : 30000;
		const t = setInterval(() => (now = Date.now()), step);
		return () => clearInterval(t);
	});

	// Sans padding à la racine, le cadre en donne un.
	const root = $derived(view && view.padding === undefined ? { ...view, padding: 16 } : view);
	const rows = $derived(size === 'L' ? 6 : size === 'M' ? 3 : 2);
	// Les couleurs : le thème de la carte ; sans thème, une carte simple
	// prend la teinte de son app, une vue en briques garde le fond du bloc.
	const look = $derived(
		plain
			? pageLook(card?.font)
			: card?.theme || root
				? lookOf(card?.theme, card?.font)
				: !card || appearance.now.blocks === 'quiet'
					? pageLook(card?.font)
					: lookOf(appTheme(app ?? label), card.font ?? 'rounded')
	);
	const back = $derived(card?.scene ? scene(card.scene, look) : '');
	const vars = $derived(
		['text', 'muted', 'accent', 'track', 'surface', 'line', 'warn', 'ok'].map((t) => `--w-${t}: ${color(look, t)}`).join('; ')
	);
	const id = number();
	// Sous Servo, un SVG garde sa première couleur : un changement de thème
	// redessine le widget.
	const dress = $derived([card?.theme, card?.scene, card?.font, look.background, isLight(), look.tokens.accent].join('/'));
	// Les actions qu'aucune brique ne nomme deviennent des boutons en bas.
	function named(n: WidgetNode | undefined, out = new Set<string>()): Set<string> {
		if (!n) return out;
		if (typeof n.action === 'string') out.add(n.action);
		for (const c of n.children ?? []) named(c, out);
		return out;
	}
	const buttons = $derived.by(() => {
		const already = named(view);
		return (card?.actions ?? []).filter((a) => !already.has(a.id));
	});
	// Une action nommée par une brique, à confirmer : dit sur la ligne d'état.
	const confirmBrick = $derived(
		toConfirm && !buttons.some((b) => b.id === toConfirm)
			? (card?.actions ?? []).find((a) => a.id === toConfirm)?.label
			: undefined
	);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (tabindex seulement quand role=button) -->
<div style="{vars}; {look.background ? `background: ${look.background}` : ''}" class={['widget', status && 'pale', openable && 'openable']} role={openable ? 'button' : undefined} tabindex={openable ? 0 : undefined} onclick={onClick} onkeydown={onKeyboard} title={openable ? 'Open' : undefined}>
	{#key dress}
	{#if back}
		<svg class="scene" width="100%" height="100%" viewBox="0 0 760 385" preserveAspectRatio="xMidYMax slice" data-n={id}>{@html back}</svg>
	{/if}
	{#if root}
		<span class="root"><Brick node={{ ...root, width: 'fill', height: 'fill' }} {now} {look} /></span>
	{:else}
		<span class="simple">
			<span class="title">{card?.title ?? label}</span>
			{#if !card}
				{#if !openable}
					<span class="caption">Nothing to show yet.</span>
				{:else}
					<span class="caption">
						{approved ? 'Open the app once: it then shows here.' : 'This app waits for your approval.'}
					</span>
					<!-- The click goes up to the widget, which opens the app. -->
					<button class="action first">{approved ? 'Open' : 'Approve and open'}</button>
				{/if}
			{:else}
				{#if card.value}
					<span class="value" style={fontStyle(look.font, 700).join('; ')}>{card.value}</span>
				{/if}
				{#if card.caption}
					<span class="caption">{card.caption}</span>
				{/if}
				{#if typeof card.progress === 'number'}
					<span class="bar"><span style="width: {Math.round(card.progress * 100)}%"></span></span>
				{/if}
				{#if (card.items ?? []).length > 0}
					<span class="rows">
						{#each (card.items ?? []).slice(0, rows) as l, i (i)}
							<span class={['row', l.item && 'touchable']} data-hit={l.item ? 'i:' + l.item : undefined}>
								<span class="name">{l.label}</span>
								{#if l.value}<span class="when">{l.value}</span>{/if}
							</span>
						{/each}
						{#if (card.items ?? []).length > rows}
							<span class="caption">+{(card.items ?? []).length - rows} more</span>
						{/if}
					</span>
				{/if}
			{/if}
		</span>
	{/if}
	{/key}
	{#if buttons.length > 0}
		<span class="actions">
			{#each buttons as a (a.id)}
				<button
					class={['action', toConfirm === a.id && 'confirm', done === a.id && 'done']}
					disabled={running !== null}
					onclick={(e) => {
						e.stopPropagation();
						act(a.id);
					}}
				>
					{#if done === a.id}✓ Done
					{:else}
						{#if a.icon}<NamedIcon name={a.icon} size={14} color={color(look, toConfirm === a.id ? 'warn' : 'text')} />{/if}
						{toConfirm === a.id ? `Confirm: ${a.label}` : a.label}
					{/if}
				</button>
			{/each}
		</span>
	{/if}
	{#if rate || confirmBrick}
		<span class={['status', rate && 'error']}>{rate || `Tap again: ${confirmBrick}`}</span>
	{:else if status}
		<span class={['status', rawCard?.error && 'error']}>{status}</span>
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
		position: relative;
		height: 100%;
		border-radius: inherit;
		overflow: hidden;
		color: var(--w-text);
		font: inherit;
		text-align: left;
	}
	.openable {
		cursor: pointer;
	}
	/* Le décor : derrière tout, sans toucher à la mise en page. */
	.scene {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	.widget > :not(.scene) {
		position: relative;
	}
	/* La carte simple : titre, valeur, légende, lignes. */
	.simple {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 0.35rem;
		min-height: 0;
		padding: 1.1rem 1.2rem;
	}
	.touchable {
		cursor: pointer;
		border-radius: var(--hb-radius-sm, 6px);
	}
	.touchable:hover .name {
		text-decoration: underline;
	}
	.actions {
		display: flex;
		gap: 0.4rem;
		padding: 0.2rem 1.1rem 0.9rem;
		flex-wrap: wrap;
	}
	.action {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		padding: 0.3rem 0.65rem;
		border: 1px solid var(--w-line);
		border-radius: 9999px;
		background: var(--w-surface);
		color: var(--w-text);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		transition: background-color 160ms, border-color 160ms, color 160ms;
	}
	.action.first {
		align-self: flex-start;
		margin-top: 0.4rem;
	}
	.action:hover {
		background: var(--w-track);
	}
	.action.confirm {
		border-color: var(--w-warn);
		color: var(--w-warn);
	}
	.action.done {
		border-color: var(--w-ok);
		color: var(--w-ok);
	}
	/* Périmée ou en erreur : la carte d'avant reste, pâlie, avec une ligne
	   qui dit pourquoi (la ligne, elle, reste nette). */
	.pale > :not(.status) {
		opacity: 0.5;
	}
	.status {
		display: block;
		padding: 0.3rem 0.75rem 0.4rem;
		font-size: var(--hb-text-xs);
		color: var(--w-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.status.error {
		color: var(--w-warn);
	}
	.root {
		display: flex;
		flex: 1;
		min-height: 0;
		border-radius: inherit;
	}
	.title {
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--w-muted);
	}
	.caption {
		font-size: var(--hb-text-sm);
		color: var(--w-muted);
	}
	.value {
		font-size: 2.5rem;
		line-height: 1.05;
		letter-spacing: -0.02em;
	}
	.bar {
		flex: none;
		display: block;
		height: 0.6rem;
		margin: 0.2rem 0;
		border-radius: 9999px;
		background: var(--w-track);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		border-radius: 9999px;
		background: var(--w-accent);
	}
	.rows {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		margin-top: 0.15rem;
	}
	.row {
		display: flex;
		gap: 0.5rem;
		font-size: var(--hb-text-sm);
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.when {
		color: var(--w-muted);
		font-variant-numeric: tabular-nums;
	}
</style>
