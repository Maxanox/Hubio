<script lang="ts">
	// L'accueil de Hubio : on y est accueilli par l'agent natif, Hubio (un
	// orchestrateur), à qui l'on parle. Il lance des threads, des tâches
	// confiées aux autres agents, que l'accueil range par état. Les apps
	// s'ouvrent chacune dans sa propre fenêtre (Ctrl+Alt+H ramène ici).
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

	const demandes = $derived(
		tasks
			.filter((t) => hubio && t.agent === hubio.id)
			.sort((a, b) => a.id - b.id)
			.slice(-ECHANGES)
	);
	const threads = $derived(tasks.filter((t) => !hubio || t.agent !== hubio.id));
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
			const [t, p, w, a] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				shell.windows(),
				core.listApps()
			]);
			if (change('tasks', t)) tasks = t;
			if (change('apps', a)) appInfos = a;
			if (change('pending', p)) pending = p;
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
	}

	async function fermer(w: WindowInfo) {
		await shell.close(w.id).catch((e) => (erreur = (e as Error).message));
		setTimeout(rafraichir, 500);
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
		return () => {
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

	<main class="flex-1 overflow-y-auto">
		<div class="colonnes">
			<div class="flex min-w-0 flex-col gap-10">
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
				<AppGrid {apps} onopen={ouvrirApp} />
				{#if erreur}<p class="text-sm text-red-300">{erreur}</p>{/if}
			</div>
			<ThreadBoard
				{threads}
				{pending}
				agentName={nom}
				onopen={(id) => (ouvert = id)}
				onresolve={resoudre}
			/>
		</div>
	</main>

	<WindowDock available={compositor} {windows} onfocus={afficher} onclose={fermer} />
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
	.bureau {
		display: flex;
		flex-direction: column;
		height: 100vh;
		color: rgb(255 255 255);
		background-color: rgb(12 12 24);
		background-image:
			radial-gradient(60rem 40rem at 15% 0%, rgb(79 70 229 / 0.45), transparent 60%),
			radial-gradient(50rem 35rem at 100% 100%, rgb(219 39 119 / 0.3), transparent 60%),
			radial-gradient(40rem 30rem at 85% 10%, rgb(14 165 233 / 0.2), transparent 60%);
	}
	.colonnes {
		display: grid;
		grid-template-columns: minmax(0, 1.4fr) minmax(19rem, 1fr);
		gap: 3rem;
		max-width: 76rem;
		margin: 0 auto;
		padding: 2.5rem 2rem;
	}
	@media (max-width: 900px) {
		.colonnes {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
