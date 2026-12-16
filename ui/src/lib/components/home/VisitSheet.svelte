<script lang="ts">
	// Une page Web en visite : elle s'ouvre par-dessus l'endroit où l'on est,
	// dans une feuille, sans navigateur (docs/visite.md). Le shell y dessine la
	// page et assombrit le reste de l'écran ; l'accueil dessine ici le cadre
	// et le bandeau du site, que la page ne peut ni dessiner ni recouvrir :
	// reculer, avancer, recharger, chez qui l'on est (la pastille du domaine,
	// calculée par le shell d'après l'adresse de la page), fermer.
	// Un clic sur la pastille déplie la fiche du site sous le bandeau.
	// Maquette : /mnt/project-files/web/a1-visit-over-the-hub.png.
	//
	// C'est aussi ici que les liens https de l'accueil (une réponse de Hubio,
	// un thread) deviennent des visites : l'accueil lui-même ne quitte jamais
	// hubio://.
	import { onMount } from 'svelte';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shell, visitable, type FloatFrame } from '#lib';
	import { ink } from '#lib/palette.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import LockIcon from '@lucide/svelte/icons/lock';
	import EyeIcon from '@lucide/svelte/icons/eye';
	import ShieldIcon from '@lucide/svelte/icons/shield';
	import XIcon from '@lucide/svelte/icons/x';
	import PanelLeftIcon from '@lucide/svelte/icons/panel-left';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import HouseIcon from '@lucide/svelte/icons/house';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { core } from '#lib';
	import { hubs, type HubSummary } from '#lib/hubs.js';
	import { parametres } from '#lib/navigation.js';

	/** La hauteur du bandeau, et celle de la fiche du site dépliée dessous
	 *  (fixes : le shell place la page juste sous cette hauteur). */
	const BANDEAU = 48;
	const FICHE = 172;
	/** The hubs to open the page in, under the band (lot W5). */
	const CHOIX_LIGNE = 36;

	let largeur = $state(typeof window === 'undefined' ? 1440 : window.innerWidth);
	let hauteur = $state(typeof window === 'undefined' ? 900 : window.innerHeight);
	let fiche = $state(false);
	/** "Open as a tab" outside a hub: the hubs to choose from. */
	let choix = $state<HubSummary[] | null>(null);
	let enOnglet = $state(false);
	let erreurOnglet = $state('');
	/** The hub the user is in (the hub page), if any. */
	const hubIci = $derived(page.route.id === '/hub' ? parametres().get('id') : null);

	// Hubio ouvert par-dessus tout (Super+K) : le shell cache la visite.
	const visite = $derived(session.modal ? null : fenetres.visite);
	const id = $derived(fenetres.visite?.id ?? null);
	// Dérivé à part : il ne change que quand on change de site, pas à chaque
	// rafraîchissement de la visite (son cadre change quand la fiche s'ouvre).
	const hote = $derived(fenetres.visite?.host ?? null);

	/** La feuille : centrée, sous la barre système, comme le modal de Hubio. */
	const cadre: FloatFrame = $derived.by(() => {
		const grand = hauteur >= 720;
		const y = grand ? 64 : 12;
		const bas = grand ? 56 : 12;
		const width = Math.max(Math.min(1120, largeur - 2 * (grand ? 40 : 12)), 240);
		const bar =
			BANDEAU + (fiche ? FICHE : 0) + (choix ? 12 + CHOIX_LIGNE * (choix.length + 1) + 28 + 1 : 0);
		return {
			x: Math.round((largeur - width) / 2),
			y,
			width,
			height: Math.max(hauteur - y - bas, bar + 80),
			bar
		};
	});

	// Le shell dessine la page sous le bandeau : il doit savoir où, dès que
	// la visite existe et chaque fois que la feuille change.
	$effect(() => {
		if (id === null) return;
		shell.visitFrame(cadre).catch(() => {});
	});
	// Une nouvelle visite, ou un autre site dans la même, s'ouvre fiche repliée.
	$effect(() => {
		void id;
		void hote;
		fiche = false;
		choix = null;
		erreurOnglet = '';
	});

	/** Lot W5: the visit becomes a page of a hub's Web tab. Its site's
	 *  sign-in stays: the core keeps the page (and its site) before the
	 *  visit closes, so closing forgets nothing of it. */
	async function ouvrirEnOnglet(hub: string) {
		const v = fenetres.visite;
		if (!v?.url || enOnglet) return;
		enOnglet = true;
		erreurOnglet = '';
		try {
			// Already a tab of that hub: that one, not a second.
			const there = (await core.webPages(hub)).open.find((r) => r.hub === hub && r.url === v.url);
			const rec = await core.webPageSave({
				id: there?.id,
				hub: there ? undefined : hub,
				url: v.url,
				title: v.title ?? undefined,
				sites: v.site ? [v.site] : []
			});
			choix = null;
			await fenetres.fermerVisite();
			// No hub: Home's Web tab (lot W6).
			await goto(
				hub
					? resolve('/hub') + '?id=' + encodeURIComponent(hub) + '&tab=web&page=' + encodeURIComponent(rec.id)
					: resolve('/web') + '?page=' + encodeURIComponent(rec.id)
			);
		} catch (e) {
			erreurOnglet = (e as Error).message;
		} finally {
			enOnglet = false;
		}
	}

	/** In a hub: that hub. Elsewhere: choose one. */
	async function enOngletClic() {
		if (hubIci) return ouvrirEnOnglet(hubIci);
		if (choix) {
			choix = null;
			return;
		}
		fiche = false;
		const pour = fenetres.visite?.id;
		try {
			const h = await hubs.list();
			if (fenetres.visite?.id !== pour) return;
			choix = [...h].sort((a, b) => b.updated_ms - a.updated_ms).slice(0, 6);
		} catch (e) {
			erreurOnglet = (e as Error).message;
		}
	}
	// Une visite apparue pendant que Hubio est ouvert par-dessus tout : le
	// shell la cache aussi (le modal ne cache que ce qui existait avant lui).
	$effect(() => {
		if (session.modal && id !== null) shell.hideFloating(true).catch(() => {});
	});

	/** L'hôte, le site mis en avant : « shop. » discret, « lisboacard.org » net. */
	const domaine = $derived.by(() => {
		const host = visite?.host ?? '';
		const site = visite?.site ?? '';
		if (site && host.endsWith(site)) return { avant: host.slice(0, host.length - site.length), site };
		return { avant: '', site: host };
	});
	/** Ce qui se charge, si ce n'est pas encore la page qu'on voit. */
	const attente = $derived(visite?.pending_host ?? null);

	function fermer() {
		fenetres.fermerVisite();
	}

	/** Un lien https cliqué dans l'accueil s'ouvre en visite. */
	function lien(event: MouseEvent) {
		if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
		const a = (event.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null;
		if (!a || a.hasAttribute('download') || a.closest('[contenteditable]')) return;
		// L'adresse résolue (hôte en ASCII), pas le texte de l'attribut.
		const href = a.href;
		if (!visitable(href)) return;
		event.preventDefault();
		// Le modal de Hubio cacherait la visite : il se ferme, et l'on
		// retrouve dessous l'endroit d'où l'on venait.
		if (session.modal) session.fermerModal();
		fenetres.visiter(href).catch(() => {});
	}

	onMount(() => {
		document.addEventListener('click', lien, true);
		return () => document.removeEventListener('click', lien, true);
	});
</script>

<svelte:window bind:innerWidth={largeur} bind:innerHeight={hauteur} />

{#if visite}
	<!-- Tout ce qui n'est pas la feuille : un clic dehors la referme. Le shell
	     assombrit lui-même l'écran derrière la feuille (apps comprises). -->
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['dehors', visite.crashed && 'voile']} onclick={fermer}></div>
	<div
		class="feuille"
		style:left="{cadre.x}px"
		style:top="{cadre.y}px"
		style:width="{cadre.width}px"
		style:height="{cadre.height}px"
	>
		<div class="bandeau" style:height="{BANDEAU}px">
			<button class="rond" title="Back" disabled={!visite.can_go_back} onclick={() => shell.visitNav('back')}>
				<ArrowLeftIcon class="size-4" color={visite.can_go_back ? ink.muted : ink.faint} />
			</button>
			<button
				class="rond"
				title="Forward"
				disabled={!visite.can_go_forward}
				onclick={() => shell.visitNav('forward')}
			>
				<ArrowRightIcon class="size-4" color={visite.can_go_forward ? ink.muted : ink.faint} />
			</button>
			<button class="rond" title="Reload" onclick={() => shell.visitNav('reload')}>
				<RotateCwIcon class="size-3.5" color={ink.muted} />
			</button>
			{#if visite.host}
				<!-- Chez qui l'on est : seulement une fois la page affichée. Le
				     site ne se tronque jamais ; c'est le début (les
				     sous-domaines) qui cède la place. -->
				<button
					class={['site', fiche && 'ouverte']}
					title="About this site"
					aria-expanded={fiche}
					onclick={() => {
						fiche = !fiche;
						choix = null;
					}}
				>
					<LockIcon class="size-3.5" color={ink.ok} />
					<span class="hote">
						{#if domaine.avant}<span class="avant"><span>{domaine.avant}</span></span>{/if}
						<span class="nom">{domaine.site}</span>
					</span>
				</button>
			{:else}
				<span class="site attente">Opening {attente ?? 'page'}…</span>
			{/if}
			<span class={['titre', erreurOnglet && 'erreur']}>
				{#if erreurOnglet}
					{erreurOnglet}
				{:else if visite.host && attente}
					Loading {attente}…
				{:else}
					{visite.title ?? (visite.loading ? 'Loading…' : '')}
				{/if}
			</span>
			{#if visite.url}
				<button
					class={['onglet', choix && 'ouverte']}
					title={hubIci ? 'Keep this page as a tab of this hub' : 'Keep this page as a tab of a hub'}
					disabled={enOnglet}
					aria-expanded={hubIci ? undefined : !!choix}
					onclick={enOngletClic}
				>
					<PanelLeftIcon class="size-3.5" color={ink.accent} />
					<span>Open as a tab</span>
				</button>
			{/if}
			<span class="etat">
				<EyeIcon class="size-3.5" color={ink.faint} />
				{visite.kept ? 'Visiting · a site you keep' : 'Visiting · nothing is kept'}
			</span>
			<button class="fermer" title="Close this visit" onclick={fermer}>
				<XIcon class="size-4" color={ink.muted} />
				<span class="hb-kbd">Esc</span>
			</button>
		</div>
		{#if choix}
			<div class="choix">
				<div class="choix-titre">Open as a tab in…</div>
				<button class="choix-ligne" style:height="{CHOIX_LIGNE}px" disabled={enOnglet} onclick={() => ouvrirEnOnglet('')}>
					<HouseIcon class="size-3.5" color={ink.muted} /><span>Home</span><span class="choix-detail">no hub</span>
				</button>
				{#each choix as h (h.id)}
					<button class="choix-ligne" style:height="{CHOIX_LIGNE}px" disabled={enOnglet} onclick={() => ouvrirEnOnglet(h.id)}>
						<LayersIcon class="size-3.5" color={ink.accent} /><span>{h.name}</span>
					</button>
				{/each}
			</div>
		{/if}
		{#if fiche}
			<div class="fiche" style:height="{FICHE}px">
				<div class="ligne">
					<LockIcon class="size-4" color={ink.ok} />
					<div>
						<b>Verified connection</b>
						This page comes from {visite.host ?? 'this site'}, over https.
					</div>
				</div>
				<div class="ligne">
					<EyeIcon class="size-4" color={ink.muted} />
					<div>
						{#if visite.kept}
							<b>A site you keep</b>
							You keep this site as an app: its cookies and sign-in stay.
						{:else}
							<b>Visiting · nothing is kept</b>
							Cookies and storage from this visit are forgotten when you close it.
						{/if}
					</div>
				</div>
				<div class="ligne">
					<ShieldIcon class="size-4" color={ink.muted} />
					<div>
						<b>Cannot see Hubio</b>
						No files, no notes, no apps.
					</div>
				</div>
				<div class="adresse" title={visite.url}>{visite.url}</div>
			</div>
		{/if}
		{#if visite.crashed}
			<!-- Le processus de la page est mort : le shell ne dessine plus
			     rien ici, la feuille le dit et propose de recommencer. -->
			<div class="morte">
				<b>This page stopped working</b>
				<span>It was too much for the engine. Nothing else is affected.</span>
				<button class="hb-btn" onclick={() => shell.visitNav('reload')}>Reload</button>
			</div>
		{/if}
	</div>
{/if}

<style>
	/* Au-dessus de tout le reste de l'accueil, apps flottantes comprises. */
	.dehors {
		position: fixed;
		inset: 0;
		z-index: 60;
	}
	/* Le shell garde ce cadre tel que l'accueil le dessine, y met la page sous
	   le bandeau et arrondit les coins (Visit::RADIUS, 20 px). */
	.feuille {
		position: fixed;
		z-index: 61;
		box-sizing: border-box;
		border: 1px solid var(--hb-line-strong);
		border-radius: 20px;
		background: var(--hb-panel);
		overflow: hidden;
	}
	.bandeau {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		box-sizing: border-box;
		padding: 0 0.6rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		user-select: none;
	}
	.rond {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		flex: none;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		cursor: pointer;
	}
	.rond:hover:not(:disabled) {
		background: var(--hb-surface-strong);
	}
	.rond:disabled {
		cursor: default;
	}
	/* La pastille du domaine : chez qui l'on est. */
	.site {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		height: 1.75rem;
		flex: none;
		max-width: 40%;
		margin-left: 0.25rem;
		padding: 0 0.65rem 0 0.55rem;
		border: 1px solid transparent;
		border-radius: 0.5rem;
		background: var(--hb-surface-hover);
		color: var(--hb-text);
		font: inherit;
		font-weight: 500;
		cursor: pointer;
	}
	.site:hover {
		background: var(--hb-surface-strong);
	}
	.site.ouverte {
		border-color: var(--hb-accent);
	}
	.site.attente {
		background: none;
		color: var(--hb-text-3);
		font-weight: 400;
		cursor: default;
		white-space: nowrap;
		overflow: hidden;
	}
	.hote {
		display: flex;
		min-width: 0;
		white-space: nowrap;
	}
	/* Les sous-domaines : coupés par le début, jamais le site. */
	.avant {
		display: flex;
		justify-content: flex-end;
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		color: var(--hb-text-3);
		font-weight: 400;
	}
	.avant span {
		flex: none;
	}
	.nom {
		flex: none;
	}
	/* Le titre vient de la page : discret, à part de la pastille. */
	.titre {
		color: var(--hb-text-3);
		flex: 1;
		min-width: 0;
		margin: 0 0.75rem 0 0.35rem;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.onglet {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		flex: none;
		height: 1.75rem;
		padding: 0 0.6rem;
		border: 1px solid var(--hb-line);
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
		transition: background-color 160ms ease, border-color 160ms ease;
	}
	.onglet:hover:not(:disabled),
	.onglet.ouverte {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.choix {
		box-sizing: border-box;
		padding: 6px 0.6rem 6px;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
	}
	.choix-titre {
		height: 28px;
		display: flex;
		align-items: center;
		padding: 0 0.5rem;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.choix-ligne {
		display: flex;
		align-items: center;
		gap: 0.55rem;
		width: 100%;
		box-sizing: border-box;
		padding: 0 0.5rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.choix-ligne:hover:not(:disabled) {
		background: var(--hb-surface-hover);
	}
	.choix-detail {
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.titre.erreur {
		color: var(--hb-danger);
	}
	.etat {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		flex: none;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
		white-space: nowrap;
	}
	.fermer {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		height: 1.75rem;
		flex: none;
		margin-left: 0.35rem;
		padding: 0 0.4rem;
		border: 0;
		border-radius: 0.5rem;
		background: none;
		cursor: pointer;
	}
	.fermer:hover {
		background: var(--hb-surface-strong);
	}
	/* Page morte : le shell ne dessine plus rien, donc plus son voile. */
	.dehors.voile {
		background: rgb(0 0 0 / 0.62);
	}
	.morte {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.6rem;
		padding-top: 6rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	.morte b {
		color: var(--hb-text);
		font-size: var(--hb-text-md, 1rem);
	}
	/* La fiche du site, dépliée sous le bandeau : la page descend d'autant. */
	.fiche {
		display: grid;
		grid-template-columns: 1fr 1fr 1fr;
		grid-template-rows: 1fr auto;
		gap: 0.25rem 1.5rem;
		box-sizing: border-box;
		padding: 1rem 1.25rem 0.85rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-panel);
		font-size: var(--hb-text-sm);
		line-height: 1.45;
		color: var(--hb-text-2);
	}
	.ligne {
		display: flex;
		gap: 0.65rem;
		min-width: 0;
	}
	.ligne :global(svg) {
		flex: none;
		margin-top: 0.15rem;
	}
	.ligne b {
		display: block;
		color: var(--hb-text);
		font-weight: 500;
	}
	.adresse {
		grid-column: 1 / -1;
		padding-top: 0.6rem;
		border-top: 1px solid var(--hb-line);
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		font-family: var(--hb-font-mono);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
</style>
