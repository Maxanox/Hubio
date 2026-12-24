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
	import { windows } from '#lib/floating.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shell, visitable, type FloatFrame } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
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
	import { params } from '#lib/navigation.js';
	import WebForm from '#lib/components/WebForm.svelte';
	import { WebFormFiller } from '#lib/web-form.svelte.js';
	import { untrack } from 'svelte';
	import IdCardIcon from '@lucide/svelte/icons/id-card';

	/** La hauteur du bandeau, et celle de la fiche du site dépliée dessous
	 *  (fixes : le shell place la page juste sous cette hauteur). */
	const BANNER = 48;
	const CARD = 172;
	/** The hubs to open the page in, under the band (lot W5). */
	const CHOICE_ROW = 36;

	let windowWidth = $state(typeof window === 'undefined' ? 1440 : window.innerWidth);
	let windowHeight = $state(typeof window === 'undefined' ? 900 : window.innerHeight);
	let card = $state(false);
	/** "Open as a tab" outside a hub: the hubs to choose from. */
	let choice = $state<HubSummary[] | null>(null);
	let asTab = $state(false);
	let tabError = $state('');
	/** The hub the user is in (the hub page), if any. */
	const hubHere = $derived(page.route.id === '/hub' ? params().get('id') : null);

	// Hubio ouvert par-dessus tout (Super+K) : le shell cache la visite.
	const visit = $derived(session.modal ? null : windows.visit);
	const id = $derived(windows.visit?.id ?? null);
	// Dérivé à part : il ne change que quand on change de site, pas à chaque
	// rafraîchissement de la visite (son cadre change quand la fiche s'ouvre).
	const host = $derived(windows.visit?.host ?? null);

	// The page's form, filled with the profile (docs/web.md): a button in the
	// band when there is something to fill, the list under the band.
	const form = new WebFormFiller();
	const formUrl = $derived(windows.visit?.url ?? '');
	const formLoading = $derived(!!windows.visit?.loading);
	const formLoad = $derived(windows.visit?.loads ?? 0);
	let formOpen = $state(false);
	let formHeight = $state(0);
	$effect(() => {
		const [view, url, loading, load] = [id, formUrl, formLoading, formLoad];
		return untrack(() => {
			form.reset(view, url, load);
			formOpen = false;
			return view === null || loading ? undefined : form.watch();
		});
	});

	/** La feuille : centrée, sous la barre système, comme le modal de Hubio. */
	const frame: FloatFrame = $derived.by(() => {
		const large = windowHeight >= 720;
		const y = large ? 64 : 12;
		const bottom = large ? 56 : 12;
		const width = Math.max(Math.min(1120, windowWidth - 2 * (large ? 40 : 12)), 240);
		const bar =
			BANNER + (formOpen ? formHeight : 0) + (card ? CARD : 0) + (choice ? 12 + CHOICE_ROW * (choice.length + 1) + 28 + 1 : 0);
		return {
			x: Math.round((windowWidth - width) / 2),
			y,
			width,
			height: Math.max(windowHeight - y - bottom, bar + 80),
			bar
		};
	});

	// Le shell dessine la page sous le bandeau : il doit savoir où, dès que
	// la visite existe et chaque fois que la feuille change.
	$effect(() => {
		if (id === null) return;
		shell.visitFrame(frame).catch(() => {});
	});
	// Une nouvelle visite, ou un autre site dans la même, s'ouvre fiche repliée.
	$effect(() => {
		void id;
		void host;
		card = false;
		choice = null;
		tabError = '';
	});

	/** Lot W5: the visit becomes a page of a hub's Web tab. Its site's
	 *  sign-in stays: the core keeps the page (and its site) before the
	 *  visit closes, so closing forgets nothing of it. */
	async function openAsTab(hub: string) {
		const v = windows.visit;
		if (!v?.url || asTab) return;
		asTab = true;
		tabError = '';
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
			choice = null;
			await windows.closeVisit();
			// No hub: Home's Web tab (lot W6).
			await goto(
				hub
					? resolve('/hub') + '?id=' + encodeURIComponent(hub) + '&tab=web&page=' + encodeURIComponent(rec.id)
					: resolve('/web') + '?page=' + encodeURIComponent(rec.id)
			);
		} catch (e) {
			tabError = (e as Error).message;
		} finally {
			asTab = false;
		}
	}

	/** In a hub: that hub. Elsewhere: choose one. */
	async function onTabClick() {
		if (hubHere) return openAsTab(hubHere);
		if (choice) {
			choice = null;
			return;
		}
		card = false;
		formOpen = false;
		const requestedId = windows.visit?.id;
		try {
			const h = await hubs.list();
			if (windows.visit?.id !== requestedId) return;
			choice = [...h].sort((a, b) => b.updated_ms - a.updated_ms).slice(0, 6);
		} catch (e) {
			tabError = (e as Error).message;
		}
	}
	// Une visite apparue pendant que Hubio est ouvert par-dessus tout : le
	// shell la cache aussi (le modal ne cache que ce qui existait avant lui).
	$effect(() => {
		if (session.modal && id !== null) shell.hideFloating(true).catch(() => {});
	});

	/** L'hôte, le site mis en avant : « shop. » discret, « lisboacard.org » net. */
	const domain = $derived.by(() => {
		const host = visit?.host ?? '';
		const site = visit?.site ?? '';
		if (site && host.endsWith(site)) return { before: host.slice(0, host.length - site.length), site };
		return { before: '', site: host };
	});
	/** Ce qui se charge, si ce n'est pas encore la page qu'on voit. */
	const pending = $derived(visit?.pending_host ?? null);

	function close() {
		windows.closeVisit();
	}

	/** Un lien https cliqué dans l'accueil s'ouvre en visite. */
	function link(event: MouseEvent) {
		if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
		const a = (event.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null;
		if (!a || a.hasAttribute('download') || a.closest('[contenteditable]')) return;
		// L'adresse résolue (hôte en ASCII), pas le texte de l'attribut.
		const href = a.href;
		if (!visitable(href)) return;
		event.preventDefault();
		// Le modal de Hubio cacherait la visite : il se ferme, et l'on
		// retrouve dessous l'endroit d'où l'on venait.
		if (session.modal) session.closeModal();
		windows.visitUrl(href).catch(() => {});
	}

	onMount(() => {
		document.addEventListener('click', link, true);
		return () => document.removeEventListener('click', link, true);
	});
</script>

<svelte:window bind:innerWidth={windowWidth} bind:innerHeight={windowHeight} />

{#if visit}
	<!-- Tout ce qui n'est pas la feuille : un clic dehors la referme. Le shell
	     assombrit lui-même l'écran derrière la feuille (apps comprises). -->
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class={['outside', visit.crashed && 'scrim']} onclick={close}></div>
	<div
		class="sheet"
		style:left="{frame.x}px"
		style:top="{frame.y}px"
		style:width="{frame.width}px"
		style:height="{frame.height}px"
	>
		<div class="banner" style:height="{BANNER}px">
			<button class="round" title="Back" disabled={!visit.can_go_back} onclick={() => shell.visitNav('back')}>
				<ArrowLeftIcon class="size-4" color={visit.can_go_back ? ink.muted : ink.faint} />
			</button>
			<button
				class="round"
				title="Forward"
				disabled={!visit.can_go_forward}
				onclick={() => shell.visitNav('forward')}
			>
				<ArrowRightIcon class="size-4" color={visit.can_go_forward ? ink.muted : ink.faint} />
			</button>
			<button class="round" title="Reload" onclick={() => shell.visitNav('reload')}>
				<RotateCwIcon class="size-3.5" color={ink.muted} />
			</button>
			{#if visit.host}
				<!-- Chez qui l'on est : seulement une fois la page affichée. Le
				     site ne se tronque jamais ; c'est le début (les
				     sous-domaines) qui cède la place. -->
				<button
					class={['site', card && 'open']}
					title="About this site"
					aria-expanded={card}
					onclick={() => {
						card = !card;
						choice = null;
						formOpen = false;
					}}
				>
					<LockIcon class="size-3.5" color={ink.ok} />
					<span class="host">
						{#if domain.before}<span class="before"><span>{domain.before}</span></span>{/if}
						<span class="name">{domain.site}</span>
					</span>
				</button>
			{:else}
				<span class="site pending">Opening {pending ?? 'page'}…</span>
			{/if}
			<span class={['title', tabError && 'error']}>
				{#if tabError}
					{tabError}
				{:else if visit.host && pending}
					Loading {pending}…
				{:else}
					{visit.title ?? (visit.loading ? 'Loading…' : '')}
				{/if}
			</span>
			{#if form.shown || form.askable || formOpen}
				<button
					class={['tab', formOpen && 'open']}
					title="Fill the form of this page with your profile"
					aria-expanded={formOpen}
					onclick={() => {
						formOpen = !formOpen;
						if (formOpen && !form.shown) {
							form.asked = true;
							form.scan();
						}
						card = false;
						choice = null;
					}}
				>
					<IdCardIcon class="size-3.5" color={ink.accent} />
					<span>{form.done ? 'Filled' : 'Fill the form'}</span>
				</button>
			{/if}
			{#if visit.url}
				<button
					class={['tab', choice && 'open']}
					title={hubHere ? 'Keep this page as a tab of this hub' : 'Keep this page as a tab of a hub'}
					disabled={asTab}
					aria-expanded={hubHere ? undefined : !!choice}
					onclick={onTabClick}
				>
					<PanelLeftIcon class="size-3.5" color={ink.accent} />
					<span>Open as a tab</span>
				</button>
			{/if}
			<span class="status">
				<EyeIcon class="size-3.5" color={ink.faint} />
				{visit.kept ? 'Visiting · a site you keep' : 'Visiting · nothing is kept'}
			</span>
			<button class="close" title="Close this visit" onclick={close}>
				<XIcon class="size-4" color={ink.muted} />
				<span class="hb-kbd">Esc</span>
			</button>
		</div>
		{#if formOpen}
			<div class="fill" bind:offsetHeight={formHeight}><WebForm {form} /></div>
		{/if}
		{#if choice}
			<div class="choice">
				<div class="choice-title">Open as a tab in…</div>
				<button class="choice-row" style:height="{CHOICE_ROW}px" disabled={asTab} onclick={() => openAsTab('')}>
					<HouseIcon class="size-3.5" color={ink.muted} /><span>Home</span><span class="choice-detail">no hub</span>
				</button>
				{#each choice as h (h.id)}
					<button class="choice-row" style:height="{CHOICE_ROW}px" disabled={asTab} onclick={() => openAsTab(h.id)}>
						<LayersIcon class="size-3.5" color={ink.accent} /><span>{h.name}</span>
					</button>
				{/each}
			</div>
		{/if}
		{#if card}
			<div class="card" style:height="{CARD}px">
				<div class="row">
					<LockIcon class="size-4" color={ink.ok} />
					<div>
						<b>Verified connection</b>
						This page comes from {visit.host ?? 'this site'}, over https.
					</div>
				</div>
				<div class="row">
					<EyeIcon class="size-4" color={ink.muted} />
					<div>
						{#if visit.kept}
							<b>A site you keep</b>
							You keep this site as an app: its cookies and sign-in stay.
						{:else}
							<b>Visiting · nothing is kept</b>
							Cookies and storage from this visit are forgotten when you close it.
						{/if}
					</div>
				</div>
				<div class="row">
					<ShieldIcon class="size-4" color={ink.muted} />
					<div>
						<b>Cannot see Hubio</b>
						No files, no notes, no apps.
					</div>
				</div>
				<div class="address" title={visit.url}>{visit.url}</div>
			</div>
		{/if}
		{#if visit.crashed}
			<!-- Le processus de la page est mort : le shell ne dessine plus
			     rien ici, la feuille le dit et propose de recommencer. -->
			<div class="dead">
				<b>This page stopped working</b>
				<span>It was too much for the engine. Nothing else is affected.</span>
				<button class="hb-btn" onclick={() => shell.visitNav('reload')}>Reload</button>
			</div>
		{/if}
	</div>
{/if}

<style>
	/* Au-dessus de tout le reste de l'accueil, apps flottantes comprises. */
	.outside {
		position: fixed;
		inset: 0;
		z-index: 60;
	}
	/* Le shell garde ce cadre tel que l'accueil le dessine, y met la page sous
	   le bandeau et arrondit les coins (Visit::RADIUS, 20 px). */
	.sheet {
		position: fixed;
		z-index: 61;
		box-sizing: border-box;
		border: 1px solid var(--hb-line-strong);
		border-radius: 20px;
		background: var(--hb-panel);
		overflow: hidden;
	}
	.banner {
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
	.round {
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
	.round:hover:not(:disabled) {
		background: var(--hb-surface-strong);
	}
	.round:disabled {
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
	.site.open {
		border-color: var(--hb-accent);
	}
	.site.pending {
		background: none;
		color: var(--hb-text-3);
		font-weight: 400;
		cursor: default;
		white-space: nowrap;
		overflow: hidden;
	}
	.host {
		display: flex;
		min-width: 0;
		white-space: nowrap;
	}
	/* Les sous-domaines : coupés par le début, jamais le site. */
	.before {
		display: flex;
		justify-content: flex-end;
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		color: var(--hb-text-3);
		font-weight: 400;
	}
	.before span {
		flex: none;
	}
	.name {
		flex: none;
	}
	/* Le titre vient de la page : discret, à part de la pastille. */
	.title {
		color: var(--hb-text-3);
		flex: 1;
		min-width: 0;
		margin: 0 0.75rem 0 0.35rem;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.tab {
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
	.tab:hover:not(:disabled),
	.tab.open {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
	}
	.fill {
		box-sizing: border-box;
		max-height: 360px;
		overflow: auto;
		padding: 0.6rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
	}
	.choice {
		box-sizing: border-box;
		padding: 6px 0.6rem 6px;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
	}
	.choice-title {
		height: 28px;
		display: flex;
		align-items: center;
		padding: 0 0.5rem;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.choice-row {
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
	.choice-row:hover:not(:disabled) {
		background: var(--hb-surface-hover);
	}
	.choice-detail {
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.title.error {
		color: var(--hb-danger);
	}
	.status {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		flex: none;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
		white-space: nowrap;
	}
	.close {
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
	.close:hover {
		background: var(--hb-surface-strong);
	}
	/* Page morte : le shell ne dessine plus rien, donc plus son voile. */
	.outside.scrim {
		background: rgb(0 0 0 / 0.62);
	}
	.dead {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.6rem;
		padding-top: 6rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	.dead b {
		color: var(--hb-text);
		font-size: var(--hb-text-md, 1rem);
	}
	/* La fiche du site, dépliée sous le bandeau : la page descend d'autant. */
	.card {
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
	.row {
		display: flex;
		gap: 0.65rem;
		min-width: 0;
	}
	.row :global(svg) {
		flex: none;
		margin-top: 0.15rem;
	}
	.row b {
		display: block;
		color: var(--hb-text);
		font-weight: 500;
	}
	.address {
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
