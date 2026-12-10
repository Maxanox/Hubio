<script lang="ts">
	// L'accueil de Hubio : la barre système, l'heure, le lanceur (apps, agents,
	// et « confier à un agent ») et le basculeur des apps ouvertes. Les apps
	// s'ouvrent chacune dans sa propre fenêtre, que le compositeur affiche en
	// plein écran ; Ctrl+Alt+H ramène ici.
	import { onMount } from 'svelte';
	import {
		core,
		shell,
		type Component,
		type PendingRequest,
		type SystemInfo,
		type Task,
		type WindowInfo
	} from '#lib';
	import TopBar from '#lib/components/home/TopBar.svelte';
	import Launcher, { type Entry } from '#lib/components/home/Launcher.svelte';
	import WindowDock from '#lib/components/home/WindowDock.svelte';
	import ShieldQuestionIcon from '@lucide/svelte/icons/shield-question';
	import LoaderIcon from '@lucide/svelte/icons/loader-circle';

	let now = $state(new Date());
	let system: SystemInfo | null = $state(null);
	let components: Component[] = $state([]);
	let tasks: Task[] = $state([]);
	let pending: PendingRequest[] = $state([]);
	let windows: WindowInfo[] = $state([]);
	let compositor = $state(false);
	let erreur = $state('');

	// Le sondage ne remplace une liste que si elle a changé (pas de travail
	// inutile pour Servo quand rien ne bouge).
	const vu: Record<string, string> = {};
	function change(cle: string, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === vu[cle]) return false;
		vu[cle] = json;
		return true;
	}

	const enCours = $derived(tasks.filter((t) => t.state === 'running' || t.state === 'suspended'));

	const entries: Entry[] = $derived([
		...components
			.filter((c) => c.kind === 'app')
			.map((c) => ({
				id: c.id,
				name: c.name,
				kind: 'app' as const,
				hint: `v${c.version}`,
				open: windows.some((w) => w.app_id === c.id)
			})),
		{ id: 'hubio:agents', name: 'Agents', kind: 'system', hint: 'tâches, accords, audit' },
		...components
			.filter((c) => c.kind === 'agent')
			.map((c) => ({ id: c.id, name: c.name, kind: 'agent' as const, hint: 'agent' }))
	]);

	const salutation = $derived(now.getHours() < 5 || now.getHours() >= 18 ? 'Bonsoir' : 'Bonjour');
	const heure = $derived(now.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' }));
	const jour = $derived.by(() => {
		const j = now.toLocaleDateString('fr-FR', { weekday: 'long', day: 'numeric', month: 'long' });
		return j.charAt(0).toUpperCase() + j.slice(1);
	});
	/** Le nom lisible d'un composant (son identifiant à défaut). */
	const nom = (id?: string) => components.find((c) => c.id === id)?.name ?? id;

	async function rafraichir() {
		try {
			const [t, p, w] = await Promise.all([core.listTasks(), core.listPending(), shell.windows()]);
			if (change('tasks', t)) tasks = t;
			if (change('pending', p)) pending = p;
			if (change('windows', w)) {
				windows = w.windows;
				compositor = w.available;
			}
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	// Sous Servo, `goto` de SvelteKit ne change pas de page (l'historique refuse
	// les URL hubio://) : on navigue en entier, comme un lien.
	const aller = (chemin: string) => location.assign(chemin);

	async function ouvrir(entry: Entry) {
		erreur = '';
		try {
			if (entry.kind !== 'app') return aller('/agents');
			const deja = windows.find((w) => w.app_id === entry.id);
			if (deja) await shell.focus(deja.id);
			else await shell.launch(entry.id);
			setTimeout(rafraichir, 800);
		} catch (e) {
			erreur = `${entry.name} : ${(e as Error).message}`;
		}
	}

	function confier(texte: string) {
		aller('/agents?tache=' + encodeURIComponent(texte));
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
		const sondage = setInterval(rafraichir, 2000);
		const systeme = setInterval(lireSysteme, 15000);
		return () => {
			clearInterval(horloge);
			clearInterval(sondage);
			clearInterval(systeme);
		};
	});
</script>

<div class="bureau">
	<TopBar {now} {system} running={enCours.length} pending={pending.length} />

	<main class="flex-1 overflow-y-auto">
		<div class="mx-auto flex max-w-4xl flex-col gap-8 px-6 pt-10 pb-10">
			<div class="flex flex-col gap-1">
				<p class="horloge tabular-nums">{heure}</p>
				<p class="text-lg text-white/70">{jour} · {salutation}.</p>
			</div>

			{#if pending.length > 0}
				<a href="/agents" class="accord">
					<ShieldQuestionIcon class="size-5" color="rgb(23, 23, 23)" />
					<span class="flex-1">
						{pending.length === 1
							? 'Un agent attend votre accord'
							: `${pending.length} demandes attendent votre accord`}
						<span class="font-normal opacity-75">· {nom(pending[0].component)} : {pending[0].reason}</span>
					</span>
					<span class="font-semibold">Voir</span>
				</a>
			{/if}

			{#if enCours.length > 0}
				<ul class="flex flex-col gap-2">
					{#each enCours.slice(0, 3) as t (t.id)}
						<li class="tache">
							<LoaderIcon class="size-4" color="rgb(165, 180, 252)" />
							<span class="min-w-0 flex-1 truncate">{t.description}</span>
							<span class="text-white/50">{t.agent ? nom(t.agent) : 'sans agent'} · {t.used}/{t.budget || '∞'}</span>
						</li>
					{/each}
				</ul>
			{/if}

			<Launcher {entries} onopen={ouvrir} ondelegate={confier} />

			{#if erreur}<p class="text-sm text-red-300">{erreur}</p>{/if}
		</div>
	</main>

	<WindowDock available={compositor} {windows} onfocus={afficher} onclose={fermer} />
</div>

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
	.horloge {
		font-size: 4rem;
		line-height: 1;
		font-weight: 200;
		letter-spacing: -0.03em;
	}
	.accord {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.8rem 1rem;
		border-radius: 0.9rem;
		background: rgb(251 191 36);
		color: rgb(23 23 23);
		font-weight: 600;
		font-size: 0.9375rem;
		text-decoration: none;
	}
	.tache {
		display: flex;
		align-items: center;
		gap: 0.65rem;
		padding: 0.55rem 0.9rem;
		border-radius: 0.75rem;
		font-size: 0.875rem;
		background: rgb(255 255 255 / 0.06);
		border: 1px solid rgb(255 255 255 / 0.08);
	}
</style>
