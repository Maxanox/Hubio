<script lang="ts">
	// « Go anywhere » : le menu du logo de Hubio, tout à gauche de la barre
	// (Ctrl+G, ou Super seul). Les lieux en tuiles, ce qui tourne, où l'on
	// était, puis le système (Settings, Calm). Taper filtre tout : lieux,
	// hubs, apps, outils ; rien ne correspond → la recherche de Hubio, avec
	// ce qu'on a tapé.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { core, type RecentUse } from '#lib';
	import { memo } from '#lib/memo.js';
	import { hubs } from '#lib/hubs.js';
	import { fil } from '#lib/fil.svelte.js';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { touche } from '#lib/raccourcis.svelte.js';
	import { ink } from '#lib/palette.js';
	import { iconeDuHub } from '../hub/HubIcon.svelte';
	import ListeMenu, { type Ligne } from './ListeMenu.svelte';
	import { LIEUX, OUTILS } from './lieux.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import LayersIcon from '@lucide/svelte/icons/layers';

	let { actuel }: { /** Le lieu où l'on est (id de LIEUX). */ actuel: string } = $props();

	let q = $state('');
	let champ: HTMLInputElement | undefined = $state();
	let surligne = $state(0);
	let recents: RecentUse[] = $state([]);
	let listeHubs = $state(memo.hubs);

	onMount(() => {
		core.recentUses(8).then((r) => (recents = r), () => {});
		hubs.list().then((h) => (memo.hubs = listeHubs = h), () => {});
		// Le champ ne prend le clavier qu'une fois le menu ouvert (360 ms) :
		// sinon Servo fait défiler la barre pendant qu'il grandit.
		const t = setTimeout(() => champ?.focus({ preventScroll: true }), 360);
		return () => clearTimeout(t);
	});

	function depuis(ms: number): string {
		const m = Math.round((Date.now() - ms) / 60000);
		if (m < 2) return 'now';
		if (m < 60) return `${m} min`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h`;
		return h < 48 ? 'yesterday' : `${Math.round(h / 24)} days`;
	}
	function reste(fin: number): string {
		const s = Math.max(0, Math.round((fin - Date.now()) / 1000));
		const h = Math.floor(s / 3600);
		const mm = Math.floor((s % 3600) / 60);
		const ss = String(s % 60).padStart(2, '0');
		return h ? `${h}:${String(mm).padStart(2, '0')}:${ss} left` : `${mm}:${ss} left`;
	}

	const nomApp = (id: string) => memo.apps.find((a) => a.id === id)?.name ?? memo.natives.find((a) => a.id === id)?.name ?? id;
	const hub = (id: string) => listeHubs.find((h) => h.id === id);

	/** Ce qui tourne : les apps ouvertes (avec ce que Pulse en dit), et les threads au travail. */
	const enMarche = $derived.by((): Ligne[] => {
		const lignes: Ligne[] = [];
		const vues = fenetres.liste.filter((w) => !w.home && !w.guest);
		const vus = new Set<string>();
		for (const w of vues) {
			const cle = `${w.app_id}|${w.hub ?? ''}|${w.open ?? ''}`;
			if (vus.has(cle)) continue;
			vus.add(cle);
			const vivant = (pulse.vue?.live ?? []).find((e) => e.source.kind === 'app' && String(e.source.id) === w.app_id);
			const h = w.hub ? hub(w.hub) : undefined;
			lignes.push({
				id: `w:${w.id}`,
				libelle: h ? `${h.name} › ${nomApp(w.app_id)}` : nomApp(w.app_id),
				icone: AppWindowIcon,
				vivant: vivant?.ends_at ? reste(vivant.ends_at) : vivant?.playing ? 'playing' : undefined,
				droite: w.floating ? 'floating' : vivant ? undefined : 'open'
			});
		}
		const n = session.enCours.length;
		if (n) lignes.push({ id: 'threads', libelle: n === 1 ? '1 thread at work' : `${n} threads at work`, icone: BotIcon, vivant: 'working' });
		if (lignes.length) lignes[0].groupe = 'Running';
		return lignes;
	});

	/** Où l'on était (le cœur garde ce qu'on ouvre, page Home). */
	const recentes = $derived.by((): Ligne[] => {
		const lignes: Ligne[] = [];
		for (const r of recents) {
			if (r.kind === 'hub') {
				const h = hub(r.id);
				if (!h) continue;
				const i = iconeDuHub(h.id, h.name);
				lignes.push({ id: `h:${h.id}`, libelle: h.name, icone: i.icone, couleur: i.couleur, droite: depuis(r.at_ms) });
			} else if (r.kind === 'app') {
				if (!memo.apps.some((a) => a.id === r.id)) continue;
				lignes.push({ id: `a:${r.id}`, libelle: nomApp(r.id), icone: AppWindowIcon, droite: depuis(r.at_ms) });
			} else if (r.kind === 'tool') {
				const o = OUTILS.find((x) => x.id === r.id);
				if (o) lignes.push({ id: `o:${o.id}`, libelle: o.libelle, icone: o.icone, droite: depuis(r.at_ms) });
			}
			if (lignes.length >= 5) break;
		}
		if (lignes.length) lignes[0].groupe = 'Recent';
		return lignes;
	});

	/** Tout ce qu'on peut rejoindre, pour le filtre. */
	const tout = $derived.by((): Ligne[] => [
		...LIEUX.map((l) => ({ id: `p:${l.id}`, libelle: l.libelle, icone: l.icone, droite: 'place' })),
		...listeHubs
			.filter((h) => !h.archived)
			.map((h) => {
				const i = iconeDuHub(h.id, h.name);
				return { id: `h:${h.id}`, libelle: h.name, icone: i.icone, couleur: i.couleur, droite: 'hub' };
			}),
		...(fil.hub?.onglets ?? []).slice(1).map((o) => ({
			id: `t:${o.cle}`,
			libelle: `${fil.hub?.nom} › ${o.libelle}`,
			icone: LayersIcon,
			droite: 'tab'
		})),
		...memo.apps.map((a) => ({ id: `a:${a.id}`, libelle: a.name, icone: AppWindowIcon, droite: 'app' })),
		...OUTILS.map((o) => ({ id: `o:${o.id}`, libelle: o.libelle, icone: o.icone, droite: 'tool' }))
	]);

	const trouves = $derived.by((): Ligne[] => {
		const t = q.trim().toLowerCase();
		if (!t) return [];
		const r = tout.filter((l) => l.libelle.toLowerCase().includes(t)).slice(0, 7);
		// Rien ici : Hubio cherche partout (ou répond), avec ce qu'on a tapé.
		r.push({ id: 'ask', libelle: `Search everywhere or ask Hubio: “${q.trim()}”`, icone: SearchIcon, touche: 'Tab', groupe: r.length ? undefined : 'Nothing here' });
		return r;
	});

	const lignes = $derived(q.trim() ? trouves : [...enMarche, ...recentes]);
	$effect(() => {
		void q;
		surligne = 0;
	});

	function aller(id: string) {
		const [k, ...reste] = id.split(':');
		const v = reste.join(':');
		if (k === 'ask') {
			const texte = q.trim();
			session.appTransmise = fil.fermer(false);
			session.texteDemande = texte;
			session.ouvrirModal('search');
			return;
		}
		if (k === 'threads') {
			session.appTransmise = fil.fermer(false);
			session.ouvrirThread();
			return;
		}
		if (k === 't') {
			fil.fermer(v === fil.hub?.onglet);
			if (v !== fil.hub?.onglet) fil.hub?.choisir(v);
			return;
		}
		if (k === 'o' && v === 'settings') {
			session.appTransmise = fil.fermer(false);
			session.ouvrirReglages();
			return;
		}
		// Aller là où l'on est déjà : l'app cachée revient, rien d'autre.
		const cible =
			k === 'h' ? `${resolve('/hub')}?id=${encodeURIComponent(v)}`
			: k === 'a' ? `${resolve('/app')}?id=${encodeURIComponent(v)}`
			: k === 'w' ? (() => {
					const w = fenetres.liste.find((x) => String(x.id) === v);
					return w?.hub ? `${resolve('/hub')}?id=${encodeURIComponent(w.hub)}` : w ? `${resolve('/app')}?id=${encodeURIComponent(w.app_id)}` : null;
				})()
			: null;
		if (cible && (location.hash === cible || location.hash.startsWith(cible + '&'))) {
			fil.fermer();
			return;
		}
		fil.fermer(false);
		if (k === 'p') goto(resolve(LIEUX.find((l) => l.id === v)?.route ?? '/'));
		else if (k === 'h') goto(`${resolve('/hub')}?id=${encodeURIComponent(v)}`);
		else if (k === 'a') goto(`${resolve('/app')}?id=${encodeURIComponent(v)}`);
		else if (k === 'o') {
			const o = OUTILS.find((x) => x.id === v);
			if (o?.id === 'settings') session.ouvrirReglages();
			else if (o?.route) goto(resolve(o.route));
		} else if (k === 'w') {
			const w = fenetres.liste.find((x) => String(x.id) === v);
			if (!w) return;
			if (w.hub) goto(`${resolve('/hub')}?id=${encodeURIComponent(w.hub)}`);
			else goto(`${resolve('/app')}?id=${encodeURIComponent(w.app_id)}`);
		}
	}

	function systeme(quoi: 'settings' | 'calm') {
		const cachee = fil.fermer(quoi === 'calm');
		if (quoi === 'settings') {
			session.appTransmise = cachee;
			session.ouvrirReglages();
		}
		else pulse.calm(!pulse.calme);
	}

	function clavier(e: KeyboardEvent) {
		if (fil.menu !== -1) return;
		// Tapé avant que le champ ait le clavier (360 ms) : rien ne se perd.
		if (champ && document.activeElement !== champ && e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
			e.preventDefault();
			q += e.key;
			return;
		}
		if (e.key === 'Escape') {
			e.preventDefault();
			fil.fermer();
		} else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const n = lignes.length;
			if (n) surligne = (surligne + (e.key === 'ArrowDown' ? 1 : -1) + n) % n;
		} else if (e.key === 'Enter') {
			e.preventDefault();
			const l = lignes[surligne];
			if (l) aller(l.id);
		} else if (e.key === 'Tab' && q.trim()) {
			e.preventDefault();
			aller('ask');
		}
	}
</script>

<svelte:window onkeydown={clavier} />

<div class="go">
	<label class="cherche">
		<SearchIcon class="size-3.5" color={ink.faint} data-n="go-cherche" />
		<input bind:this={champ} bind:value={q} placeholder="Go anywhere…" aria-label="Go anywhere" autocomplete="off" spellcheck="false" />
		{#if touche('anywhere')}<span class="hb-kbd">{touche('anywhere')}</span>{/if}
	</label>
	{#if !q.trim()}
		<div class="tuiles">
			{#each LIEUX as l, i (l.id)}
				{@const Icone = l.icone}
				<button class={['tuile', l.id === actuel && 'actuel']} style:animation-delay="{110 + 28 * i}ms" onclick={() => aller(`p:${l.id}`)}>
					<span class="ic"><Icone class="size-4" color={l.id === actuel ? ink.text : ink.muted} data-n="go-t-{i}" /></span>
					{l.libelle}
				</button>
			{/each}
		</div>
	{/if}
	<div class="lignes">
		<ListeMenu {lignes} {surligne} retard={q.trim() ? 0 : 160} onchoose={(l) => aller(l.id)} onhover={(i) => (surligne = i)} />
	</div>
	<div class="pied">
		<button style:animation-delay="300ms" onclick={() => systeme('settings')}>
			<SettingsIcon class="size-3.5" color={ink.muted} data-n="go-p-1" /> Settings
			{#if touche('settings')}<span class="hb-kbd">{touche('settings')}</span>{/if}
		</button>
		<button style:animation-delay="328ms" class={[pulse.calme && 'on']} onclick={() => systeme('calm')}>
			<MoonIcon class="size-3.5" color={pulse.calme ? ink.accent : ink.muted} data-n="go-p-2" /> {pulse.calme ? 'Calm is on' : 'Calm'}
		</button>
	</div>
</div>

<style>
	.go {
		width: 27.5rem;
	}
	.cherche {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.25rem;
		padding: 0 0.625rem;
		margin-bottom: 0.25rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface);
	}
	.cherche input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.tuiles {
		display: grid;
		grid-template-columns: repeat(5, 1fr);
		gap: 0.375rem;
		padding: 0.25rem 0.25rem 0.375rem;
	}
	.tuile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		padding: 0.625rem 0.25rem 0.5rem;
		border: 0;
		border-radius: 0.625rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		animation: tuile-entre var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.tuile:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.tuile.actuel {
		background: var(--hb-surface);
		color: var(--hb-text);
	}
	.tuile .ic {
		display: grid;
		place-items: center;
		width: 1.875rem;
		height: 1.875rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface-hover);
	}
	.lignes {
		max-height: 22rem;
		overflow: hidden;
	}
	.pied {
		display: flex;
		gap: 0.25rem;
		margin-top: 0.375rem;
		padding: 0.375rem 0.125rem 0;
		border-top: 1px solid var(--hb-line-strong);
	}
	.pied button {
		flex: 1;
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 0.375rem;
		height: 2rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		animation: tuile-entre var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.pied button:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.pied button.on {
		color: var(--hb-accent);
	}
	@keyframes tuile-entre {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	:global(html.hb-reduce-motion) .tuile,
	:global(html.hb-reduce-motion) .pied button {
		animation-duration: 1ms;
		animation-delay: 0ms !important;
	}
</style>
