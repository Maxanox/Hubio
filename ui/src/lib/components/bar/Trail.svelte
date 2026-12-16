<script lang="ts">
	// En haut à gauche de la barre : le logo de Hubio (menu « Go anywhere »),
	// puis le fil d'Ariane, « Hubs › Lisbon trip › Web » (docs/barre.md).
	//
	// Le fil dit où l'on est et sert à changer de lieu, de hub ou d'onglet :
	// - un clic sur un segment fait grandir de lui le menu de ses voisins
	//   (filtre au-delà de 4) ;
	// - la molette sur un segment passe au voisin (un pas par 250 ms) ;
	// - Ctrl 1–9 : les onglets du hub ; Alt ↑ : un niveau plus haut.
	// Changer de hub garde l'onglet si l'autre hub en a un du même nom.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { tick, untrack } from 'svelte';
	import { memo } from '#lib/memo.js';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import { hubs } from '#lib/hubs.js';
	import { fil, ONGLETS_FIXES, type OngletFil } from '#lib/fil.svelte.js';
	import { parametres } from '#lib/navigation.js';
	import { session } from '#lib/session.svelte.js';
	import { pageDeBase } from '#lib/pages/base.js';
	import { iconeDuHub } from '../hub/HubIcon.svelte';
	import Segment, { type Etiquette } from './Segment.svelte';
	import MenuQuiGrandit from './MenuQuiGrandit.svelte';
	import ListeMenu, { type Ligne } from './ListeMenu.svelte';
	import GoAnywhere from './GoAnywhere.svelte';
	import { LIEUX, OUTILS } from './lieux.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SearchIcon from '@lucide/svelte/icons/search';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LayoutDashboardIcon from '@lucide/svelte/icons/layout-dashboard';
	import { ink } from '#lib/palette.js';

	const ICONES: Record<OngletFil['icone'], typeof LayersIcon> = {
		overview: LayersIcon,
		note: StickyNoteIcon,
		file: FolderIcon,
		app: AppWindowIcon,
		threads: MessagesSquareIcon,
		activity: HistoryIcon,
		web: GlobeIcon
	};
	const LIBELLES_FIXES: Record<string, string> = {
		overview: 'Overview',
		threads: 'Threads',
		activity: 'Activity',
		web: 'Web'
	};

	type Niveau = Etiquette & { sorte: 'lieu' | 'hub' | 'onglet' | 'app' };

	const route = $derived(page.route.id ?? '/');
	const id = $derived(route === '/hub' || route === '/app' ? (parametres().get('id') ?? '') : '');

	/** Le dernier onglet montré, le temps que la page du hub suivant le pose. */
	let dernierOnglet: Etiquette | null = null;

	const niveaux = $derived.by((): Niveau[] => {
		const base = pageDeBase(route);
		const lieu = (lid: string): Niveau => {
			const l = LIEUX.find((x) => x.id === lid) ?? LIEUX[0];
			return { sorte: 'lieu', cle: l.id, libelle: l.libelle };
		};
		if (base) return [lieu(base.section)];
		if (route === '/app') {
			const nom = memo.apps.find((a) => a.id === id)?.name ?? id;
			return [lieu('apps'), { sorte: 'app', cle: id, libelle: nom, icone: AppWindowIcon }];
		}
		if (route === '/hub') {
			const h = fil.hub?.id === id ? fil.hub : null;
			const nom = h?.nom ?? listeHubs.find((x) => x.id === id)?.name ?? '…';
			const i = iconeDuHub(id, nom);
			const niv: Niveau[] = [lieu('hubs'), { sorte: 'hub', cle: id, libelle: nom, icone: i.icone, couleur: i.couleur }];
			let o: Etiquette | null = null;
			if (h) {
				const ong = h.onglets.find((x) => x.cle === h.onglet) ?? h.onglets[0];
				if (ong) o = { cle: ong.cle, libelle: ong.libelle, icone: ICONES[ong.icone] };
			} else {
				// La page du hub suivant n'a pas encore dit ses onglets : on garde
				// celui qu'on a demandé (il roule seulement s'il change vraiment).
				const t = parametres().get('tab') ?? 'overview';
				o = LIBELLES_FIXES[t]
					? { cle: t, libelle: LIBELLES_FIXES[t], icone: ICONES[t as OngletFil['icone']] }
					: dernierOnglet;
			}
			if (o) niv.push({ ...o, sorte: 'onglet' });
			return niv;
		}
		const outil = OUTILS.find((x) => x.route === route);
		if (outil) return [{ sorte: 'lieu', cle: outil.id, libelle: outil.libelle, icone: outil.icone }];
		return [lieu('home')];
	});
	$effect(() => {
		const o = niveaux.find((n) => n.sorte === 'onglet');
		if (o) dernierOnglet = o;
	});

	// Un segment qui apparaît après le premier affichage glisse en place.
	let affiches = 0;
	let premiers = $state(true);
	$effect(() => {
		const n = niveaux.length;
		untrack(() => {
			if (affiches && n !== affiches) premiers = false;
			affiches = n;
		});
	});

	// ---------------------------------------------------------------- Menus
	/** Les hubs, relus à l'ouverture de leur menu. */
	let listeHubs = $state(memo.hubs);
	const segments: (HTMLElement | undefined)[] = $state([]);
	let logo: HTMLElement | undefined = $state();
	interface Affiche {
		i: number;
		depuis: { x: number; y: number; width: number; height: number };
		rayon: number;
	}
	let affiche = $state<Affiche | null>(null);
	let fermant = $state(false);
	let q = $state('');
	let surligne = $state(0);
	let champ: HTMLInputElement | undefined = $state();

	let minuteFermeture: ReturnType<typeof setTimeout> | undefined;
	// Le menu suit fil.menu ; il se referme en rétrécissant (180 ms).
	$effect(() => {
		const i = fil.menu;
		untrack(() => {
			if (i === null) {
				if (affiche && !fermant) {
					fermant = true;
					clearTimeout(minuteFermeture);
					minuteFermeture = setTimeout(() => {
						if (fil.menu === null) affiche = null;
						fermant = false;
					}, 180);
				}
				return;
			}
			const el = i === -1 ? logo : segments[i];
			if (!el) return;
			const r = el.getBoundingClientRect();
			clearTimeout(minuteFermeture);
			fermant = false;
			q = '';
			affiche = { i, depuis: { x: r.x, y: r.y, width: r.width, height: r.height }, rayon: i === -1 ? 6 : 8 };
			surligne = Math.max(0, lignes.findIndex((l) => l.actuel));
			if (i >= 0 && filtre) setTimeout(() => fil.menu === i && champ?.focus({ preventScroll: true }), 360);
			if (i >= 0 && niveaux[i]?.sorte === 'hub') hubs.list().then(
					(h) => {
						memo.hubs = listeHubs = h;
						// La liste a pu changer : le surlignage revient au hub où l'on est.
						if (fil.menu === i && !q) surligne = Math.max(0, lignes.findIndex((l) => l.actuel));
					},
					() => {}
				);
		});
	});

	/** Les voisins d'un segment : ce qu'on peut mettre à sa place. */
	function voisins(i: number): Ligne[] {
		const n = niveaux[i];
		if (!n) return [];
		if (n.sorte === 'lieu')
			return LIEUX.map((l) => ({ id: `p:${l.id}`, libelle: l.libelle, icone: l.icone, actuel: l.id === n.cle }));
		if (n.sorte === 'hub') {
			const liste: Ligne[] = listeHubs
				.filter((h) => !h.archived || h.id === n.cle)
				.map((h) => {
					const ic = iconeDuHub(h.id, h.name);
					return {
						id: `h:${h.id}`,
						libelle: h.name,
						icone: ic.icone,
						couleur: ic.couleur,
						actuel: h.id === n.cle,
						droite: h.live_tasks ? `${h.live_tasks} working` : undefined
					};
				});
			liste.push({ id: 'h+', libelle: 'New hub', icone: PlusIcon });
			return liste;
		}
		if (n.sorte === 'onglet') {
			const h = fil.hub;
			if (!h) return [];
			const liste: Ligne[] = h.onglets.map((o, k) => ({
				id: `t:${o.cle}`,
				libelle: o.libelle,
				icone: ICONES[o.icone],
				actuel: o.cle === h.onglet,
				attente: o.attente,
				droite: o.detail,
				touche: k < 9 ? `Ctrl ${k + 1}` : undefined
			}));
			h.actions.forEach((a, k) =>
				liste.push({
					id: `x:${a.cle}`,
					libelle: a.libelle,
					icone: a.icone === 'plus' ? PlusIcon : LayoutDashboardIcon,
					groupe: k === 0 ? 'This hub' : undefined
				})
			);
			return liste;
		}
		return memo.apps.map((a) => ({ id: `a:${a.id}`, libelle: a.name, icone: AppWindowIcon, actuel: a.id === n.cle }));
	}

	const toutes = $derived(affiche && affiche.i >= 0 ? voisins(affiche.i) : []);
	const filtre = $derived(toutes.length > 4 && affiche !== null && niveaux[affiche.i]?.sorte !== 'lieu');
	const lignes = $derived.by(() => {
		const t = q.trim().toLowerCase();
		return t ? toutes.filter((l) => l.libelle.toLowerCase().includes(t)).map((l) => ({ ...l, groupe: undefined })) : toutes;
	});
	$effect(() => {
		void q;
		untrack(() => {
			if (q) surligne = 0;
		});
	});

	/** L'adresse d'un hub, en gardant l'onglet ouvert si l'autre en a un pareil. */
	function versHub(hid: string): string {
		let url = `${resolve('/hub')}?id=${encodeURIComponent(hid)}`;
		const o = niveaux.find((x) => x.sorte === 'onglet');
		if (o) {
			url += `&tab=${encodeURIComponent(ONGLETS_FIXES.includes(o.cle) ? o.cle : 'name')}`;
			if (!ONGLETS_FIXES.includes(o.cle)) url += `&name=${encodeURIComponent(o.libelle)}`;
		}
		return url;
	}

	async function choisir(l: Ligne) {
		const [k, ...r] = l.id.split(':');
		const v = r.join(':');
		if (l.actuel) return fil.fermer();
		if (k === 't') {
			fil.fermer(false);
			fil.hub?.choisir(v);
			return;
		}
		if (k === 'x') {
			// Une action du hub se fait sur Overview : on y va (l'app reste ouverte, cachée).
			fil.fermer(false);
			if (fil.hub && fil.hub.onglet !== 'overview') fil.hub.choisir('overview');
			fil.hub?.agir(v);
			return;
		}
		fil.fermer(false);
		if (k === 'p') await goto(resolve(LIEUX.find((x) => x.id === v)?.route ?? '/'));
		else if (k === 'h') await goto(versHub(v));
		else if (k === 'h+') await goto(resolve('/hubs'));
		else if (k === 'a') await goto(`${resolve('/app')}?id=${encodeURIComponent(v)}`);
	}

	/** La molette sur un segment : le voisin suivant ou précédent. */
	function molette(i: number, sens: 1 | -1) {
		if (session.modal || session.modalReglages || fil.menu !== null) return;
		// Pas pour les apps : chaque cran en lancerait une.
		const liste = voisins(i).filter((l) => l.id.startsWith('p:') || l.id.startsWith('h:') || l.id.startsWith('t:'));
		const k = liste.findIndex((l) => l.actuel);
		const suivant = liste[(k + sens + liste.length) % liste.length];
		if (suivant && !suivant.actuel) choisir(suivant);
	}

	function clavier(e: KeyboardEvent) {
		if (session.modal || session.modalReglages) return;
		if (fil.menu !== null && fil.menu >= 0) {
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
				if (l) choisir(l);
			}
			return;
		}
		if (fil.menu !== null) return;
		const cible = e.target as HTMLElement | null;
		const saisie = !!cible && (cible.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(cible.tagName));
		// Ctrl 1–9 : l'onglet du hub (la place de la touche : AZERTY compris).
		const chiffre = /^Digit([1-9])$/.exec(e.code) ?? /^([1-9])$/.exec(e.key);
		if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && chiffre && fil.hub && route === '/hub' && fil.hub.id === parametres().get('id')) {
			const o = fil.hub.onglets[Number(chiffre[1]) - 1];
			if (o) {
				e.preventDefault();
				fil.hub.choisir(o.cle);
			}
			return;
		}
		// Alt ↑ : un niveau plus haut.
		if (e.altKey && !e.ctrlKey && !e.metaKey && e.key === 'ArrowUp' && !saisie) {
			if (route === '/hub' && fil.hub && fil.hub.onglet !== 'overview') {
				e.preventDefault();
				fil.hub.choisir('overview');
			} else if (route === '/hub') {
				e.preventDefault();
				goto(resolve('/hubs'));
			} else if (route === '/app') {
				e.preventDefault();
				goto(resolve('/apps'));
			}
		}
	}

	// Le raccourci « Go anywhere » (Ctrl+G, Super seul) passe par le shell.
	$effect(() => {
		const w = window as unknown as { __hubioAnywhere?: () => void };
		w.__hubioAnywhere = async () => {
			if (session.modal) session.fermerModal();
			if (session.modalReglages) session.fermerReglages();
			await tick();
			fil.ouvrir(-1);
		};
		return () => {
			delete w.__hubioAnywhere;
		};
	});

	// Les hubs, relus en entrant dans un hub : le nom du segment, la molette
	// (le suivant, le précédent) en ont besoin avant tout menu ouvert.
	$effect(() => {
		if (route !== '/hub') return;
		void id;
		hubs.list().then((h) => (memo.hubs = listeHubs = h), () => {});
	});

	// Ailleurs, un changement de page referme le menu ouvert.
	$effect(() => {
		void route;
		void id;
		untrack(() => fil.menu !== null && fil.fermer(false));
	});

	const lieuActuel = $derived(niveaux[0]?.sorte === 'lieu' ? niveaux[0].cle : '');
	/** Quelque chose tourne en arrière-plan : un point vert sur le logo. */
	const tourne = $derived(session.enCours.length > 0 || fenetres.liste.some((w) => !w.home && !w.guest));
</script>

<svelte:window onkeydown={clavier} />

<div class="fil">
	<button
		bind:this={logo}
		class={['logo', fil.menu === -1 && 'ouvert']}
		aria-label="Go anywhere"
		aria-haspopup="menu"
		aria-expanded={fil.menu === -1}
		title="Go anywhere"
		onclick={() => fil.ouvrir(-1)}
	>
		<SparklesIcon class="size-3" color="rgb(255, 255, 255)" strokeWidth={2} data-n="fil-logo" />
		{#if tourne}<span class="tourne"></span>{/if}
	</button>
	{#each niveaux as n, i (i)}
		{#if i > 0}<span class="sep"><ChevronRightIcon class="size-3.5" color={ink.faint} data-n="fil-sep-{i}" /></span>{/if}
		<span class="place" bind:this={segments[i]}>
			<Segment
				etiquette={n}
				dernier={i === niveaux.length - 1}
				ouvert={fil.menu === i}
				entre={!premiers}
				onclick={() => fil.ouvrir(i)}
				onwheel={(s) => molette(i, s)}
			/>
		</span>
	{/each}
</div>

{#if affiche}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['voile', !fermant && 'on']} onclick={() => fil.fermer()}></div>
	{#key affiche.i + ':' + affiche.depuis.x}
		<MenuQuiGrandit depuis={affiche.depuis} ferme={fermant} rayon={affiche.rayon}>
			{#if affiche.i === -1}
				<GoAnywhere actuel={lieuActuel} />
			{:else}
				<div class="voisins">
					{#if filtre}
						<label class="cherche">
							<SearchIcon class="size-3.5" color={ink.faint} data-n="fil-cherche" />
							<input bind:this={champ} bind:value={q} placeholder="Find…" aria-label="Filter" autocomplete="off" spellcheck="false" />
						</label>
					{/if}
					{#if niveaux[affiche.i]?.sorte === 'hub' && !q}<div class="titre">Hubs</div>{/if}
					<ListeMenu {lignes} {surligne} onchoose={choisir} onhover={(k) => (surligne = k)} />
					{#if !lignes.length}<p class="vide">Nothing matches.</p>{/if}
				</div>
			{/if}
		</MenuQuiGrandit>
	{/key}
{/if}

<style>
	.fil {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		min-width: 0;
		overflow: hidden;
	}
	.logo {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
		width: 1.25rem;
		height: 1.25rem;
		margin-right: 0.375rem;
		border: 0;
		border-radius: 0.375rem;
		background: linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240));
		cursor: pointer;
		transition:
			transform var(--hb-motion-1) cubic-bezier(0.3, 1.18, 0.5, 1),
			box-shadow var(--hb-motion-1) var(--hb-ease-out);
	}
	.logo:hover {
		box-shadow: 0 0 0 4px rgb(160 150 255 / 0.16);
	}
	.logo.ouvert {
		transform: rotate(45deg) scale(1.08);
	}
	.tourne {
		position: absolute;
		right: -2px;
		top: -2px;
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--hb-ok);
		box-shadow: 0 0 0 2px var(--hb-bg);
	}
	.sep {
		display: inline-flex;
		flex: none;
	}
	.place {
		display: inline-flex;
		flex: none;
	}
	.voile {
		position: fixed;
		inset: 2.5rem 0 0 0;
		z-index: 39;
		background: rgb(8 9 12 / 0.45);
		opacity: 0;
		transition: opacity var(--hb-motion-out) var(--hb-ease-out);
	}
	.voile.on {
		opacity: 1;
		transition: opacity var(--hb-motion-2) var(--hb-ease-out);
	}
	.voisins {
		width: 18.75rem;
	}
	.cherche {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.125rem;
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
	.titre {
		padding: 0.5rem 0.625rem 0.2rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.vide {
		margin: 0;
		padding: 0.5rem 0.625rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>
