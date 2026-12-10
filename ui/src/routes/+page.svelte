<script lang="ts">
	// L'accueil de Hubio : on y est accueilli par l'agent natif, Hubio (un
	// orchestrateur), à qui l'on parle. Il lance des threads, des tâches
	// confiées aux autres agents, que l'accueil range par état. Sous Hubio,
	// les hubs : les lieux de travail, chacun avec sa page (/hub). Les apps
	// tournent dans le même moteur : le shell les affiche par-dessus la zone
	// centrale (entre la barre système et le basculeur, qui restent visibles).
	// Ctrl+Alt+H ou un clic sur la barre ramène ici.
	import { onMount } from 'svelte';
	import {
		applyEvent,
		core,
		type AppInfo,
		newThread,
		shell,
		type Component,
		type PendingRequest,
		type Resolution,
		type SystemInfo,
		type Task,
		type Thread,
		type WindowInfo
	} from '#lib';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import HubioChat, { type Exchange } from '#lib/components/home/HubioChat.svelte';
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import AppGrid, { type AppEntry } from '#lib/components/home/AppGrid.svelte';
	import WindowDock from '#lib/components/home/WindowDock.svelte';
	import AppRights from '#lib/components/home/AppRights.svelte';
	import HubGrid from '#lib/components/home/HubGrid.svelte';
	import { hubs as hubsApi, pendingOf, type HubSummary } from '#lib/hubs.js';

	/** Les échanges avec Hubio affichés au-dessus du champ de saisie. */
	const ECHANGES = 3;

	let now = $state(new Date());
	let system: SystemInfo | null = $state(null);
	let components: Component[] = $state([]);
	/** Les apps et l'état de leurs droits (les apps générées apparaissent en cours de route). */
	let appInfos: AppInfo[] = $state([]);
	/** L'app dont on montre les droits (à approuver avant la première ouverture). */
	let droitsDe: string | null = $state(null);
	let tasks: Task[] = $state([]);
	let pending: PendingRequest[] = $state([]);
	let windows: WindowInfo[] = $state([]);
	let compositor = $state(false);
	let erreur = $state('');
	let hubs: HubSummary[] = $state([]);
	/** Le fil des demandes faites à Hubio, pour lire ses réponses. */
	let fils: Record<number, Thread> = $state({});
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

	/** L'agent natif : l'orchestrateur, celui qui peut déléguer. */
	const hubio = $derived(
		components.find((c) => c.kind === 'agent' && c.capabilities.includes('task:*:delegate'))
	);
	const helpers = $derived(components.filter((c) => c.kind === 'agent' && c.id !== hubio?.id));
	const nom = (id?: string) => components.find((c) => c.id === id)?.name ?? id;
	const vivante = (t: Task) => t.state === 'running' || t.state === 'suspended';

	// La conversation de l'accueil : les demandes à Hubio faites hors de tout
	// hub (celles d'un hub sont sur sa page).
	const demandes = $derived(
		tasks
			.filter((t) => hubio && t.agent === hubio.id && !t.hub && t.parent === undefined)
			.sort((a, b) => a.id - b.id)
			.slice(-ECHANGES)
	);
	const threads = $derived(
		tasks.filter((t) => !hubio || t.agent !== hubio.id || t.parent !== undefined)
	);
	const nomHub = (id?: string) => (id ? (hubs.find((h) => h.id === id)?.name ?? id) : undefined);
	/** Les accords en attente, par hub, pour les cartes. */
	const attenteParHub = $derived(
		Object.fromEntries(hubs.map((h) => [h.id, pendingOf(h.id, tasks, pending).length]))
	);
	const enCours = $derived(threads.filter(vivante));

	function derniereReponse(fil?: Thread): string {
		if (!fil) return '';
		for (let i = fil.items.length - 1; i >= 0; i--) {
			const item = fil.items[i];
			if (item.item === 'message' && fil.messages[item.id]?.role === 'assistant') {
				return fil.messages[item.id].text;
			}
		}
		return '';
	}

	const exchanges: Exchange[] = $derived(
		demandes.map((t) => ({
			task: t,
			reply: derniereReponse(fils[t.id]),
			working: vivante(t),
			threads: tasks.filter((c) => c.parent === t.id)
		}))
	);

	const apps: AppEntry[] = $derived(
		appInfos.map((a) => ({
			id: a.id,
			name: a.name,
			version: a.version,
			open: windows.some((w) => w.app_id === a.id),
			pending: !a.approved
		}))
	);

	const salutation = $derived(now.getHours() < 5 || now.getHours() >= 18 ? 'Bonsoir' : 'Bonjour');
	const jour = $derived.by(() => {
		const j = now.toLocaleDateString('fr-FR', { weekday: 'long', day: 'numeric', month: 'long' });
		const h = now.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
		return `${j.charAt(0).toUpperCase() + j.slice(1)} · ${h}`;
	});

	/** Relit le fil des demandes à Hubio encore en cours (ou jamais lues). */
	async function lireFils() {
		for (const t of demandes) {
			const connu = fils[t.id];
			if (connu && !vivante(t) && connu.state?.status === t.state) continue;
			const fil = connu ?? newThread();
			try {
				for (;;) {
					const page = await core.taskStream(t.id, fil.last);
					for (const e of page.events) applyEvent(fil, e);
					fil.last = page.last;
					if (page.events.length === 0) break;
				}
				fils[t.id] = fil;
			} catch {
				fils[t.id] = newThread();
			}
		}
	}

	async function rafraichir() {
		try {
			const [t, p, w, a, h] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				shell.windows(),
				core.listApps(),
				hubsApi.list().catch(() => [] as HubSummary[])
			]);
			if (change('tasks', t)) tasks = t;
			if (change('hubs', h)) hubs = h;
			if (change('apps', a)) appInfos = a;
			if (change('pending', p)) pending = p;
			declarerZone();
			if (change('windows', w)) {
				windows = w.windows;
				compositor = w.available;
			}
			await lireFils();
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	async function demander(texte: string) {
		if (!hubio) return;
		erreur = '';
		try {
			await core.createTask(texte, 10, hubio.id);
			await rafraichir();
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	async function creerHub(name: string, description: string): Promise<string | void> {
		try {
			const h = await hubsApi.create(name, description);
			location.assign('/hub?id=' + encodeURIComponent(h.id));
		} catch (e) {
			return (e as Error).message;
		}
	}

	async function resoudre(request: number, decision: Resolution) {
		await core.resolve(request, decision).catch((e) => (erreur = (e as Error).message));
		rafraichir();
	}

	async function ouvrirApp(app: AppEntry | AppInfo) {
		erreur = '';
		// Une app générée dont les droits ne sont pas approuvés : on les montre d'abord.
		if ('pending' in app && app.pending) {
			droitsDe = app.id;
			return;
		}
		droitsDe = null;
		try {
			const deja = windows.find((w) => w.app_id === app.id);
			if (deja) await shell.focus(deja.id);
			else await shell.launch(app.id);
			setTimeout(rafraichir, 800);
		} catch (e) {
			erreur = `${app.name} : ${(e as Error).message}`;
		}
	}

	async function afficher(w: WindowInfo) {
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
		if (!zone) return;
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

	onMount(() => {
		core
			.listComponents()
			.then((c) => (components = c))
			.catch((e) => (erreur = (e as Error).message));
		const lireSysteme = () =>
			shell
				.system()
				.then((s) => {
					if (change('system', s)) system = s;
				})
				.catch(() => {});
		lireSysteme();
		rafraichir();
		const horloge = setInterval(() => {
			const n = new Date();
			if (n.getMinutes() !== now.getMinutes()) now = n;
		}, 1000);
		const sondage = setInterval(rafraichir, 1500);
		const systeme = setInterval(lireSysteme, 15000);
		declarerZone();
		window.addEventListener('resize', declarerZone);
		document.addEventListener('pointerdown', clicAccueil, true);
		return () => {
			window.removeEventListener('resize', declarerZone);
			document.removeEventListener('pointerdown', clicAccueil, true);
			clearInterval(horloge);
			clearInterval(sondage);
			clearInterval(systeme);
		};
	});

	const tacheOuverte = $derived(tasks.find((t) => t.id === ouvert));
	const appDroits = $derived(appInfos.find((a) => a.id === droitsDe));
</script>

<div class="bureau">
	<TopBar {now} {system} running={enCours.length} pending={pending.length} />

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
					onsend={demander}
					onthread={(id) => (ouvert = id)}
				/>
				<HubGrid {hubs} attente={attenteParHub} oncreate={creerHub} />
				<AppGrid {apps} onopen={ouvrirApp} />
				{#if erreur}<p class="erreur">{erreur}</p>{/if}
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

{#if appDroits}
	<AppRights
		app={appDroits}
		agentName={nom}
		onclose={() => (droitsDe = null)}
		onopen={ouvrirApp}
		onchange={rafraichir}
	/>
{/if}

{#if tacheOuverte}
	<ThreadDetail
		task={tacheOuverte}
		{pending}
		agentName={nom}
		onclose={() => (ouvert = null)}
		onchange={rafraichir}
	/>
{/if}

<style>
	/* L'accueil : la barre système, puis Hubio au centre et les threads dans un
	   panneau à droite, puis le basculeur. Chaque colonne défile à part. */
	.bureau {
		display: flex;
		flex-direction: column;
		height: 100vh;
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
