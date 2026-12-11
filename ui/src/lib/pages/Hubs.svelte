<script lang="ts">
	// L'accueil de Hubio : on y est accueilli par l'agent natif, Hubio (un
	// orchestrateur), à qui l'on parle. Il lance des threads, des tâches
	// confiées aux autres agents, que l'accueil range par état. Sous Hubio,
	// les hubs : les lieux de travail, chacun avec sa page (/hub). Les apps
	// tournent dans le même moteur : le shell les affiche par-dessus la zone
	// centrale (entre la barre système et le basculeur, qui restent visibles).
	// Ctrl+Alt+H ou un clic sur la barre ramène ici.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
		import { core, shell, type Resolution, type WindowInfo } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import HubioChat from '#lib/components/home/HubioChat.svelte';
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import WindowDock from '#lib/components/home/WindowDock.svelte';
	import HubGrid from '#lib/components/home/HubGrid.svelte';
	import { hubs as hubsApi, pendingOf, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). `active` dit si elle est à l'écran : cachée, elle
	// ne sonde rien et n'écoute rien.
	let { active = true }: { active?: boolean } = $props();

	/** Les échanges avec Hubio affichés au-dessus du champ de saisie (la
	 *  conversation entière, continue sur tout l'OS, est dans #lib/session). */
	const ECHANGES = 3;

	// La barre système, les tâches, les accords et la conversation avec Hubio
	// sont tenus par la session (le layout les sonde) ; la page ne lit en plus
	// que les fenêtres et les hubs.
	const now = $derived(session.now);
	const tasks = $derived(session.tasks);
	const pending = $derived(session.pending);
	const hubio = $derived(session.hubio);
	const threads = $derived(session.threads);
	const nom = session.nom;
	let windows: WindowInfo[] = $state(memo.windows);
	let compositor = $state(memo.compositor);
	let erreur = $state('');
	let hubs: HubSummary[] = $state(memo.hubs);
	/** Le thread ouvert par-dessus l'accueil. */
	let ouvert: number | null = $state(null);

	// Le sondage ne remplace une liste que si elle a changé (pas de travail
	// inutile pour Servo quand rien ne bouge).
	const vu: Record<string, string> = {};
	function change(cle: string, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === vu[cle]) return false;
		vu[cle] = json;
		return true;
	}

	const helpers = $derived(session.components.filter((c) => c.kind === 'agent' && c.id !== hubio?.id));
	const nomHub = (id?: string) => (id ? (hubs.find((h) => h.id === id)?.name ?? id) : undefined);
	/** Les accords en attente, par hub, pour les cartes. */
	const attenteParHub = $derived(
		Object.fromEntries(hubs.map((h) => [h.id, pendingOf(h.id, tasks, pending).length]))
	);
	const exchanges = $derived(session.exchanges.slice(-ECHANGES));

	const salutation = $derived(now.getHours() < 5 || now.getHours() >= 18 ? 'Good evening' : 'Hello');
	const jour = $derived.by(() => {
		const j = now.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
		const h = now.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
		return `${j.charAt(0).toUpperCase() + j.slice(1)} · ${h}`;
	});

	/** Après une action : tout relire tout de suite. */
	async function rafraichir() {
		await Promise.all([session.rafraichir(), sonder()]);
	}

	/** Le sondage de la page : les fenêtres et les hubs (le reste, c'est la session). */
	async function sonder() {
		try {
			const [w, h] = await Promise.all([shell.windows(), hubsApi.list().catch(() => [] as HubSummary[])]);
			if (change('hubs', h)) hubs = memo.hubs = h;
			declarerZone();
			if (change('windows', w)) {
				windows = memo.windows = w.windows;
				compositor = memo.compositor = w.available;
			}
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	async function creerHub(name: string, description: string): Promise<string | void> {
		try {
			const h = await hubsApi.create(name, description);
			goto(resolve('/hub') + '?id=' + encodeURIComponent(h.id));
		} catch (e) {
			return (e as Error).message;
		}
	}

	async function resoudre(request: number, decision: Resolution) {
		await core.resolve(request, decision).catch((e) => (erreur = (e as Error).message));
		rafraichir();
	}

	/** Une app ouverte se rouvre comme partout : dans sa vue d'app seule
	 *  (« Apps › Notes », /app), ou dans son hub si c'est une vue de hub. Pas
	 *  par-dessus l'accueil, qui gardait sa barre Hubs | Apps et son basculeur. */
	async function afficher(w: WindowInfo) {
		if (w.hub) return void goto(resolve('/hub') + '?id=' + encodeURIComponent(w.hub));
		if (!w.guest && w.app_id) return void goto(resolve('/app') + '?id=' + encodeURIComponent(w.app_id));
		// Une app Linux invitée a sa propre fenêtre : le compositeur la passe devant.
		await shell.focus(w.id).catch((e) => (erreur = (e as Error).message));
		rafraichir();
	}

	async function fermer(w: WindowInfo) {
		await shell.close(w.id).catch((e) => (erreur = (e as Error).message));
		rafraichir();
	}

	async function accueil() {
		await shell.home().catch((e) => (erreur = (e as Error).message));
		rafraichir();
	}

	/** La zone centrale, où le shell affiche l'app du premier plan. */
	let zone: HTMLElement | undefined = $state();
	function declarerZone() {
		if (!zone || !active) return;
		const r = zone.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		// Redéclarée à chaque sondage, envoyée seulement si elle a bougé.
		if (r.width > 0 && r.height > 0 && change('zone', rect)) {
			shell.viewport(rect).catch(() => delete vu['zone']);
		}
	}

	/** Quand une app est devant, la barre système de l'accueil reste
	 *  visible : un clic dessus ramène l'accueil. (Sans regarder la liste des
	 *  fenêtres, qui peut avoir 1,5 s de retard après un raccourci ; ramener
	 *  l'accueil quand il est déjà devant ne fait rien.) */
	function clicAccueil(e: PointerEvent) {
		if (!(e.target as Element | null)?.closest?.('.topbar')) return;
		shell.home().catch(() => {});
	}

	$effect(() => {
		if (!active) return;
		sonder();
		const sondage = setInterval(sonder, 1500);
		declarerZone();
		window.addEventListener('resize', declarerZone);
		document.addEventListener('pointerdown', clicAccueil, true);
		return () => {
			window.removeEventListener('resize', declarerZone);
			document.removeEventListener('pointerdown', clicAccueil, true);
			clearInterval(sondage);
			// Au retour, la zone est redéclarée même si elle n'a pas bougé
			// (une autre page a pu en déclarer une autre entre-temps).
			delete vu['zone'];
		};
	});

	const tacheOuverte = $derived(tasks.find((t) => t.id === ouvert));
</script>

<div class="bureau">
	<div class="colonnes" bind:this={zone}>
		<main class="principal">
			<div class="contenu">
				<HubioChat
					{salutation}
					{jour}
					{exchanges}
					helpers={helpers.map((h) => ({ id: h.id, name: h.name }))}
					available={!!hubio}
					agentName={nom}
					onsend={session.demander}
					oncommand={session.commande}
					onstop={session.arreter}
					modele={session.modele}
					bind:texte={session.brouillon}
					onthread={(id) => (ouvert = id)}
				/>
				<HubGrid {hubs} attente={attenteParHub} oncreate={creerHub} />
				{#if erreur || session.erreur}<p class="erreur">{erreur || session.erreur}</p>{/if}
			</div>
		</main>
		<aside class="lateral">
			<ThreadBoard
				{threads}
				{pending}
				agentName={nom}
				hubName={nomHub}
				onopen={(id) => (ouvert = id)}
				onresolve={resoudre}
			/>
		</aside>
	</div>

	<WindowDock
		available={compositor}
		{windows}
		onfocus={afficher}
		onclose={fermer}
		onhome={accueil}
	/>
</div>

{#if tacheOuverte}
	<ThreadDetail
		task={tacheOuverte}
		{pending}
		agentName={nom}
		onclose={() => (ouvert = null)}
		onopen={(id) => (ouvert = id)}
		onchange={rafraichir}
	/>
{/if}

<style>
	/* L'accueil : la barre système, puis Hubio au centre et les threads dans un
	   panneau à droite, puis le basculeur. Chaque colonne défile à part. */
	.bureau {
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		height: 100%;
		/* La barre système (layout) est posée par-dessus le haut de la page. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: radial-gradient(56rem 28rem at 30% -8rem, rgb(142 150 255 / 0.13), transparent 70%);
	}
	.colonnes {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(19rem, 24rem);
		flex: 1;
		min-height: 0;
	}
	.principal,
	.lateral {
		min-height: 0;
		overflow-y: auto;
	}
	.contenu {
		display: flex;
		flex-direction: column;
		gap: 2.5rem;
		max-width: 44rem;
		margin: 0 auto;
		padding: 3rem 2rem;
	}
	.lateral {
		padding: 1.5rem 1rem;
		background: rgb(255 255 255 / 0.02);
		border-left: 1px solid var(--hb-line);
	}
	.erreur {
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}
	@media (max-width: 900px) {
		.colonnes {
			display: block;
			overflow-y: auto;
		}
		.principal,
		.lateral {
			overflow: visible;
		}
		.lateral {
			border-left: 0;
			border-top: 1px solid var(--hb-line);
		}
	}
</style>
