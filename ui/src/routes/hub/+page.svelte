<script lang="ts">
	// La page d'un hub (/hub?id=…), mise en page validée par Maxence (maquette
	// paradigmes/g2b) : la barre, les onglets des ressources, la vue
	// d'ensemble en blocs sur tout l'écran, les accords affichés sur place, et
	// la barre d'intention flottante qui déplie la conversation du hub (ou se
	// garde ouverte à droite).
	//
	// Trois couches (docs/hubs.md) : ce fichier et ses composants sont le
	// cadre de confiance ; la vue d'ensemble est une donnée du hub (des
	// blocs) ; les apps s'ouvrent dans la zone des onglets, dans le même
	// moteur, chacune dans sa vue isolée.
	import { resolve } from '$app/paths';
	import { parametres, voirThreads } from '#lib/navigation.js';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import { goto } from '$app/navigation';
	import { onMount, untrack } from 'svelte';
	import { page } from '$app/state';
	import {
		core,
		shell,
		type AuditEntry,
		type Component,
		type PendingRequest,
		type Resolution,
		type SystemInfo,
		type Task,
		type AppInfo,
		type LaunchIn,
		type WindowInfo,
		findView
	} from '#lib';
	import {
		blocksOf,
		hubs,
		hubViewer,
		memberApp,
		memberKey,
		memberName,
		noteLines,
		pendingOf,
		quand,
		sameMember,
		splitHubTasks,
		touches,
		type BlockKind,
		type BlockSize,
		type Hub,
		type HubBlock,
		type HubMember,
		type Preview
	} from '#lib/hubs.js';
	import { ink } from '#lib/palette.js';
	import HubioMark from '#lib/components/home/HubioMark.svelte';
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import type { Exchange } from '#lib/components/home/HubioChat.svelte';
	import HubIcon, { iconeDuHub } from '#lib/components/hub/HubIcon.svelte';
	import type { Pastille } from '#lib/components/hub/PastillesContexte.svelte';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';
	import HubTabs, { type HubTab } from '#lib/components/hub/HubTabs.svelte';
	import Block, { n } from '#lib/components/hub/Block.svelte';
	import AccordRow from '#lib/components/hub/AccordRow.svelte';
	import HubConversation from '#lib/components/hub/HubConversation.svelte';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';
	import BotIcon from '@lucide/svelte/icons/bot';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import FileIcon from '@lucide/svelte/icons/file';

	const id = $derived(parametres().get('id') ?? '');

	let now = $state(new Date());
	// Ce qui ne dépend pas du hub démarre sur les dernières données lues (memo).
	let system: SystemInfo | null = $state(memo.system);
	let hub = $state<Hub | null>(null);
	let introuvable = $state('');
	let components: Component[] = $state(memo.components);
	/** Les apps, et lesquelles savent servir de vue dans un hub (table [hub]). */
	let appInfos = $state<AppInfo[] | null>(memo.apps.length ? memo.apps : null);
	/** Les apps relues depuis le montage (le memo peut dater : une app
	 *  installée depuis, sa table [hub]…). */
	let appsLues = false;
	/** Lit les apps (une fois ; relu au sondage tant que ça échoue). */
	async function chargerApps() {
		if (appsLues) return;
		try {
			appInfos = memo.apps = await core.listApps();
			appsLues = true;
		} catch (e) {
			erreur = `Apps : ${(e as Error).message}`;
		}
	}
	let tasks: Task[] = $state(memo.tasks);
	let pending: PendingRequest[] = $state(memo.pending);
	// Pas les fenêtres du memo : une vue fermée depuis serait « ramenée ».
	let windows: WindowInfo[] = $state([]);
	let previews: Record<string, Preview> = $state({});
	let audit: AuditEntry[] = $state([]);
	let erreur = $state('');

	let tab = $state<HubTab>({ kind: 'overview' });
	let arranging = $state(false);
	let ouvert: number | null = $state(null);
	let conversationOuverte = $state(false);
	/** La conversation gardée ouverte à droite (choix retenu d'une visite à l'autre). */
	let epinglee = $state(lirePreference());

	function lirePreference(): boolean {
		try {
			return localStorage.getItem('hubio.hub.epinglee') === '1';
		} catch {
			return false;
		}
	}
	function epingler(on: boolean) {
		epingleeAuto = false;
		epinglee = on;
		conversationOuverte = on;
		try {
			localStorage.setItem('hubio.hub.epinglee', on ? '1' : '0');
		} catch {
			// Servo sans stockage pour hubio:// : le choix vaut pour la visite.
		}
	}

	const vu: Record<string, string> = {};
	function change(cle: string, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === vu[cle]) return false;
		vu[cle] = json;
		return true;
	}

	const nom = (cid?: string) => components.find((c) => c.id === cid)?.name ?? cid;
	const hubio = $derived(
		components.find((c) => c.kind === 'agent' && c.capabilities.includes('task:*:delegate'))
	);

	const parts = $derived(splitHubTasks(id, tasks, hubio?.id));
	const enAttente = $derived(pendingOf(id, tasks, pending));
	const blocks = $derived(hub ? blocksOf(hub) : []);

	// La conversation est celle de Hubio, la même partout (#lib/session) :
	// une demande faite ici porte seulement ce hub comme contexte.
	const exchanges: Exchange[] = $derived(session.exchanges);

	// ---- Accords sur place ------------------------------------------------
	// Chaque demande va au premier bloc qui montre ce qu'elle touche : le
	// bloc du fichier ou de la note, puis la liste des fichiers, sinon les
	// threads. Une demande que rien ne montre reste dans le rappel en bas.
	const placement = $derived.by(() => {
		const parBloc: PendingRequest[][] = blocks.map(() => []);
		const reste: PendingRequest[] = [];
		const fichiers = hub?.members.filter((m) => m.kind === 'file' || m.kind === 'note') ?? [];
		for (const p of enAttente) {
			let i = blocks.findIndex((b) => b.kind === 'member' && b.member && touches(p, b.member));
			if (i < 0 && fichiers.some((m) => touches(p, m))) i = blocks.findIndex((b) => b.kind === 'resources');
			if (i < 0) i = blocks.findIndex((b) => b.kind === 'threads');
			if (i < 0) i = blocks.findIndex((b) => b.kind === 'agents');
			if (i >= 0) parBloc[i].push(p);
			else reste.push(p);
		}
		return { parBloc, reste };
	});
	/** Les demandes que la liste des threads ne montre pas (celles de la
	 *  conversation avec Hubio, d'une tâche hors du hub qui veut y écrire). */
	const autresDemandes = $derived(
		enAttente.filter((p) => !parts.threads.some((t) => t.id === p.task))
	);
	const attenteParMembre = $derived(
		Object.fromEntries(
			(hub?.members ?? []).map((m) => [memberKey(m), enAttente.filter((p) => touches(p, m)).length])
		)
	);

	// ---- Données ------------------------------------------------------------

	let dernierApercu = 0;
	async function lireApercus(force = false) {
		if (!hub || (!force && Date.now() - dernierApercu < 5000)) return;
		dernierApercu = Date.now();
		const montres = hub.members.filter(
			(m) =>
				(m.kind === 'file' || m.kind === 'note') &&
				(blocks.some((b) => sameMember(b.member, m)) ||
					(tab.kind === 'member' && tab.key === memberKey(m)))
		);
		for (const m of montres) {
			try {
				const p = await hubs.preview(id, { kind: m.kind, target: m.target });
				if (change('apercu:' + memberKey(m), p)) previews[memberKey(m)] = p;
			} catch (e) {
				// Oublié, pour que l'aperçu revienne au prochain succès.
				delete vu['apercu:' + memberKey(m)];
				previews[memberKey(m)] = { target: m.target, exists: true, error: (e as Error).message };
			}
		}
	}

	// Un seul rafraîchissement à la fois : deux lectures du même fil en
	// parallèle doubleraient le texte (applyEvent n'est pas idempotent).
	let enVol = false;
	let aRefaire = false;
	async function rafraichir() {
		if (!id) return;
		if (enVol) {
			aRefaire = true;
			return;
		}
		enVol = true;
		try {
			do {
				aRefaire = false;
				await rafraichirUneFois();
			} while (aRefaire);
		} finally {
			enVol = false;
		}
	}

	async function rafraichirUneFois() {
		const pour = id;
		try {
			const [h, t, p, w] = await Promise.all([
				hubs.get(id),
				core.listTasks(),
				core.listPending(),
				shell.windows()
			]);
			// Le hub a changé pendant la lecture : ces données sont périmées.
			if (pour !== id) return;
			introuvable = '';
			if (erreur.startsWith('Lecture : ')) erreur = '';
			if (change('hub', h)) {
				const avant = hub?.members.length;
				hub = h;
				if (avant !== h.members.length) dernierApercu = 0;
			}
			if (change('tasks', t)) tasks = t;
			if (change('pending', p)) pending = p;
			if (change('windows', w.windows)) windows = w.windows;
			declarerZone();
			suivreApp();
			mesurerBoite();
			fermerVuesPerimees();
			if (!appInfos) chargerApps();
			await lireApercus();
			if (tab.kind === 'activity') await lireActivite();
		} catch (e) {
			const msg = (e as Error).message;
			if (pour !== id) return;
			if (/inconnu/.test(msg)) introuvable = msg;
			else erreur = 'Lecture : ' + msg;
		}
	}

	async function lireActivite() {
		const a = await core.auditTail(400).catch(() => [] as AuditEntry[]);
		const siennes = new Set(tasks.filter((t) => t.hub === id).map((t) => t.id));
		const filtre = a
			.filter((e) => e.event.hub === id || (typeof e.event.task === 'number' && siennes.has(e.event.task)))
			.reverse()
			.slice(0, 80);
		if (change('audit', filtre)) audit = filtre;
	}

	// ---- Actions ------------------------------------------------------------

	async function agir(action: () => Promise<unknown>) {
		erreur = '';
		try {
			await action();
		} catch (e) {
			erreur = (e as Error).message;
		}
		await rafraichir();
	}

	const resoudre = (request: number, decision: Resolution) =>
		agir(() => core.resolve(request, decision));

	/** Une commande tapée dans la conversation du hub (#lib/commandes). */
	async function demander(texte: string) {
		if (!hubio) return;
		conversationOuverte = true;
		await agir(() => hubs.ask(id, hubio!.id, texte));
		session.rafraichir();
	}

	async function ajouter(m: HubMember): Promise<string | void> {
		try {
			hub = await hubs.add(id, m);
			dernierApercu = 0;
			await lireApercus(true);
		} catch (e) {
			return (e as Error).message;
		}
	}

	async function retirer(m: HubMember) {
		const ouvertIci = tab.kind === 'member' && tab.key === memberKey(m);
		await agir(() => hubs.take(id, { kind: m.kind, target: m.target }));
		if (ouvertIci) {
			tab = { kind: 'overview' };
			await shell.home().catch(() => {});
		}
	}

	/** Range la vue d'ensemble : elle devient une donnée du hub. */
	async function ranger(next: HubBlock[]) {
		await agir(async () => (hub = await hubs.update(id, { blocks: next })));
	}
	const ordre: BlockSize[] = ['small', 'wide', 'tall', 'large'];
	function deplacer(i: number, delta: number) {
		const next = [...blocks];
		const [b] = next.splice(i, 1);
		next.splice(i + delta, 0, b);
		ranger(next);
	}
	function retailler(i: number) {
		const next = blocks.map((b, j) =>
			j === i ? { ...b, size: ordre[(ordre.indexOf(b.size) + 1) % ordre.length] } : b
		);
		ranger(next);
	}
	function enlever(i: number) {
		ranger(blocks.filter((_, j) => j !== i));
	}
	let nouveauBloc = $state('threads');
	function ajouterBloc() {
		const [kind, ...reste] = nouveauBloc.split(':');
		const block: HubBlock =
			kind === 'member'
				? (() => {
						const [mk, ...t] = reste.join(':').split('|');
						return { kind: 'member', member: { kind: mk as HubMember['kind'], target: t.join('|') }, size: 'small' };
					})()
				: { kind: kind as BlockKind, size: 'small' };
		ranger([...blocks, block]);
	}

	let confirmerSuppression = $state(false);
	async function supprimerHub() {
		try {
			await hubs.remove(id);
			// Ses vues partent avec lui.
			await Promise.all(windows.filter((w) => w.hub === id).map((w) => shell.close(w.id).catch(() => {})));
			await shell.home().catch(() => {});
			goto(resolve('/'));
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	// ---- Onglets et apps ------------------------------------------------------

	const membreOnglet = $derived(
		tab.kind === 'member' ? hub?.members.find((m) => memberKey(m) === (tab as { key: string }).key) : undefined
	);
	/** L'app affichée dans la zone, si l'onglet en ouvre une, et où : une app
	 *  qui sait servir de vue dans un hub s'ouvre dans ce hub (droits réduits
	 *  au hub) ; une note s'ouvre seule dans l'app qui ouvre les notes (Notes),
	 *  l'onglet portant le nom de la note. Les autres apps s'ouvrent seules. */
	const cible = $derived.by((): { app: string; where: LaunchIn } | null => {
		const m = membreOnglet;
		// Sans la liste des apps, on ne sait pas si l'app s'ouvre dans le hub :
		// rien plutôt qu'une app ouverte seule, avec toute sa portée.
		if (!m || !appInfos) return null;
		if (m.kind === 'app' || m.kind === 'view') {
			const app = memberApp(m);
			if (!app) return null;
			const vue = appInfos.find((a) => a.id === app)?.hub;
			return { app, where: vue ? { hub: id } : {} };
		}
		const viewer = hubViewer(m, appInfos);
		return viewer ? { app: viewer, where: { hub: id, open: m.target } } : null;
	});
	const appOnglet = $derived(cible?.app ?? null);
	/** La vue de l'onglet, si elle est ouverte. */
	const vueOnglet = $derived(cible ? findView(windows, cible.app, cible.where) : undefined);
	let lancement = 0;

	/** Une app est-elle devant l'accueil (dans la zone) ? */
	const appDevant = () => windows.some((w) => w.focused && !w.home);

	async function choisir(next: HubTab) {
		const avant = appOnglet || appDevant();
		const quittee = untrack(() => vueOnglet);
		if (next.kind === 'member') await chargerApps();
		tab = next;
		// Une note seule ne se garde pas cachée : sa vue se ferme en partant
		// (une par note, sinon autant de « Notes » que de notes visitées).
		if (quittee?.open && quittee.id !== untrack(() => vueOnglet)?.id) {
			shell.close(quittee.id).catch(() => {});
		}
		const c = untrack(() => cible);
		if (c) {
			// Une app s'ouvre dans la zone sous les onglets ; la barre
			// d'intention reste visible en dessous.
			if (conversationOuverte && !epinglee) conversationOuverte = false;
			lancement = Date.now();
			const deja = findView(windows, c.app, c.where);
			await (deja ? shell.focus(deja.id) : shell.launch(c.app, c.where)).catch(
				(e) => (erreur = `${nom(c.app)} : ${(e as Error).message}`)
			);
		} else if (avant) {
			// Rangée à droite seulement le temps de l'app : elle redevient flottante.
			if (epingleeAuto) {
				epinglee = false;
				epingleeAuto = false;
				conversationOuverte = false;
			}
			await shell.home().catch(() => {});
		}
		if (next.kind === 'activity') lireActivite();
		if (next.kind === 'member') lireApercus(true);
	}

	/** Ctrl+Alt+H (ou le basculeur) a ramené l'accueil devant : l'onglet de
	 *  l'app n'est plus affiché, on revient à la vue d'ensemble. */
	function suivreApp() {
		if (tab.kind === 'member' && !membreOnglet) tab = { kind: 'overview' };
		if (!cible || Date.now() - lancement < 3000) return;
		const devant = windows.find((w) => w.focused);
		if (devant && devant.id !== findView(windows, cible.app, cible.where)?.id) {
			tab = { kind: 'overview' };
			if (epingleeAuto) {
				epinglee = false;
				epingleeAuto = false;
			}
		}
	}

	function ouvrirMembre(m: HubMember) {
		choisir({ kind: 'member', key: memberKey(m) });
	}

	// Une app ouverte pendant que la conversation se déplie : elle se range à
	// droite, pour ne pas passer sous l'app.
	let epingleeAuto = false;
	function ouvrirConversation() {
		conversationOuverte = true;
		if ((appOnglet || appDevant()) && !epinglee) {
			epinglee = true;
			epingleeAuto = true;
		}
	}

	/** Les vues de ce hub dont la ressource n'y est plus (retirée, mise à la
	 *  corbeille) se ferment. */
	function fermerVuesPerimees() {
		if (!hub) return;
		for (const w of windows) {
			if (w.hub !== id) continue;
			const reste = w.open
				? hub.members.some((m) => m.target === w.open)
				: hub.members.some((m) => m.kind === 'app' && m.target === w.app_id);
			if (!reste) shell.close(w.id).catch(() => {});
		}
	}

	/** La boîte du contenu, où se centre la barre d'intention flottante : la
	 *  colonne que l'app de l'onglet déclare (Notes : sous l'éditeur, pas sous
	 *  liste + éditeur), sinon l'élément marqué data-boite de la page (la
	 *  grille des blocs, la colonne de lecture), sinon la zone. */
	let boite: { x: number; width: number } | null = $state(null);
	function mesurerBoite() {
		let b: { x: number; width: number } | null = null;
		const vp = vu['zone'] ? (JSON.parse(vu['zone']) as { x: number; width: number }) : null;
		if (cible && vueOnglet?.content && vp) {
			b = { x: vp.x + vueOnglet.content.x, width: Math.min(vueOnglet.content.width, vp.width) };
		} else if (zone && !cible) {
			const el = (zone.querySelector('[data-boite]') as HTMLElement | null) ?? zone;
			const r = el.getBoundingClientRect();
			if (r.width > 0) b = { x: r.x, width: r.width };
		}
		if (JSON.stringify(b) !== JSON.stringify(boite)) boite = b;
	}

	/** La zone des apps : le corps sous les onglets, moins la barre flottante. */
	let zone: HTMLElement | undefined = $state();
	function declarerZone() {
		if (!zone) return;
		const r = zone.getBoundingClientRect();
		const reserve = epinglee ? 0 : 88;
		const rect = { x: r.x, y: r.y, width: r.width, height: Math.max(0, r.height - reserve) };
		if (r.width > 0 && r.height > 0 && change('zone', rect)) {
			shell.viewport(rect).catch(() => delete vu['zone']);
		}
	}
	$effect(() => {
		void epinglee;
		void conversationOuverte;
		void tab;
		void vueOnglet;
		setTimeout(() => {
			declarerZone();
			mesurerBoite();
		}, 0);
	});

	// Changer de hub par un lien : on repart de la vue d'ensemble.
	$effect(() => {
		void id;
		untrack(() => {
			hub = null;
			previews = {};
			for (const k of Object.keys(vu)) delete vu[k];
			tab = { kind: 'overview' };
			arranging = false;
			dernierApercu = 0;
			rafraichir();
		});
	});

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
		const horloge = setInterval(() => {
			const d = new Date();
			if (d.getMinutes() !== now.getMinutes()) now = d;
		}, 1000);
		const sondage = setInterval(rafraichir, 1500);
		const surTaille = () => {
			declarerZone();
			mesurerBoite();
		};
		window.addEventListener('resize', surTaille);
		chargerApps();
		return () => {
			window.removeEventListener('resize', surTaille);
			clearInterval(horloge);
			clearInterval(sondage);
		};
	});

	const date = $derived(now.toLocaleDateString('fr-FR', { weekday: 'short', day: 'numeric', month: 'short' }));
	const heure = $derived(now.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' }));
	const tacheOuverte = $derived(tasks.find((t) => t.id === ouvert));
	const enCoursHub = $derived(parts.threads.filter((t) => t.state === 'running').length);
	const pendingTotal = $derived(pending.length);

	/** Le contexte de la conversation dans ce hub, en pastilles au-dessus du
	 *  champ : ce que Hubio reçoit avec une demande faite ici (le hub et ce
	 *  qui y est rangé), ce qui est ouvert, ses threads et ses accords. */
	const contexte = $derived.by((): Pastille[] => {
		if (!hub) return [];
		const h = iconeDuHub(hub.id, hub.name);
		const p: Pastille[] = [
			{
				cle: 'hub',
				libelle: hub.name,
				icone: h.icone,
				encre: h.couleur,
				titre: 'Ce que tu demandes ici, Hubio le fait dans ce hub (vue d\'ensemble)',
				onclick: () => choisir({ kind: 'overview' })
			}
		];
		const m = membreOnglet;
		if (m) {
			p.push({
				cle: 'ouvert',
				libelle: memberName(m, nom),
				icone: m.kind === 'file' ? FileIcon : m.kind === 'note' ? StickyNoteIcon : AppWindowIcon,
				titre: 'Ouvert en ce moment dans le hub'
			});
		}
		const fichiers = hub.members.filter((x) => x.kind === 'file' || x.kind === 'note').length;
		if (fichiers > 0 && !(m && (m.kind === 'file' || m.kind === 'note') && fichiers === 1)) {
			p.push({
				cle: 'fichiers',
				libelle: fichiers === 1 ? '1 fichier' : `${fichiers} fichiers`,
				icone: FolderIcon,
				titre: 'Les fichiers et notes du hub (tape @ pour en citer un)',
				onclick: () => choisir({ kind: 'overview' })
			});
		}
		if (parts.threads.length > 0) {
			p.push({
				cle: 'threads',
				libelle:
					enCoursHub > 0
						? `${enCoursHub} en cours`
						: parts.threads.length === 1
							? '1 thread'
							: `${parts.threads.length} threads`,
				icone: MessagesSquareIcon,
				titre: 'Les threads de ce hub',
				onclick: () => choisir({ kind: 'threads' })
			});
		}
		if (enAttente.length > 0) {
			p.push({
				cle: 'accords',
				libelle: enAttente.length === 1 ? '1 accord' : `${enAttente.length} accords`,
				icone: BellIcon,
				attention: true,
				titre: 'Ce qui attend ton accord dans ce hub',
				onclick: () => choisir({ kind: 'threads' })
			});
		}
		return p;
	});

	/** Ce que « Ajouter un bloc » propose : les sortes, puis chaque membre. */
	const choixBlocs = $derived([
		['threads', 'Threads'],
		['resources', 'Fichiers et notes'],
		['apps', 'Apps'],
		['agents', 'Agents'],
		...(hub?.members ?? []).map((m) => [`member:${m.kind}|${m.target}`, memberName(m, nom)])
	]);

	function decrire(e: AuditEntry): string {
		const ev = e.event as Record<string, unknown>;
		const membre = (ev.member as HubMember | undefined)?.target ?? '';
		switch (ev.type) {
			case 'hub_created':
				return 'a créé le hub';
			case 'hub_updated':
				return ev.blocks !== null && ev.blocks !== undefined ? "a rangé la vue d'ensemble" : 'a modifié le hub';
			case 'hub_member_added':
				return `a rangé ${membre} ici`;
			case 'hub_member_removed':
				return `a retiré ${membre}`;
			case 'hub_granted':
				return `a donné un accord dans ce hub : ${ev.capability ?? ''}`;
			case 'hub_revoked':
				return `a retiré un accord : ${ev.capability ?? ''}`;
			case 'task_created':
				return `a lancé la tâche #${ev.task}`;
			case 'task_completed':
				return `a terminé la tâche #${ev.task}`;
			case 'task_hub_set':
				return `a mis la tâche #${ev.task} dans ce hub`;
			case 'decision':
			case 'resolved':
				return `a répondu à une demande (${ev.decision ?? ev.resolution ?? ''})`;
			case 'capability_requested':
				return `demande ${ev.capability ?? 'un accord'}`;
			case 'tool_called':
				return `appelle ${ev.tool ?? 'un outil'}`;
			default:
				return String(ev.type).replaceAll('_', ' ');
		}
	}
</script>

<svelte:head><title>{hub?.name ?? 'Hub'} · Hubio</title></svelte:head>

<div class="hub">
	<header class="barre">
		<div class="flex min-w-0 items-center gap-2">
			<a class="miette" href={resolve('/')}><HubioMark size="sm" /> Hubs</a>
			<ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} />
			{#if hub}
				<HubIcon id={hub.id} name={hub.name} size="sm" />
				<span class="nom-hub">{hub.name}</span>
				{#if hub.description}<span class="description">{hub.description}</span>{/if}
			{/if}
		</div>
		<div class="horloge"><span>{date}</span><span class="heure">{heure}</span></div>
		<div class="flex items-center justify-end gap-0.5">
			<a class="pastille" href={resolve('/agents')} title="Threads en cours dans ce hub">
				<BotIcon class="size-3.5" color={ink.muted} data-n={n()} />
				<span class="tabular-nums">{enCoursHub} en cours</span>
			</a>
			<a
				class={['pastille', pendingTotal > 0 && 'alerte']}
				href={resolve('/')}
				onclick={voirThreads}
				title={pendingTotal > 0 ? `${pendingTotal} demande(s) d'accord, tous hubs confondus` : 'Aucune demande en attente'}
			>
				{#if pendingTotal > 0}
					<BellRingIcon class="size-3.5" color={ink.warn} data-n={n()} />
					<span class="tabular-nums">{pendingTotal}</span>
				{:else}
					<BellIcon class="size-3.5" color={ink.muted} data-n={n()} />
				{/if}
			</a>
		</div>
	</header>

	{#if !id || introuvable}
		<div class="perdu">
			<p class="hb-heading">Ce hub n'existe pas, ou plus.</p>
			<a class="hb-btn" href={resolve('/')}>Revenir aux hubs</a>
		</div>
	{:else if hub}
		<HubTabs
			{tab}
			members={hub.members}
			{components}
			threads={parts.threads.length}
			waiting={enAttente.length}
			waitingByMember={attenteParMembre}
			{arranging}
			agentName={nom}
			onselect={choisir}
			onadd={ajouter}
			onremove={retirer}
			onarrange={(on) => (arranging = on)}
		/>

		<div class={['corps', epinglee && 'epingle']}>
			<main class="contenu" bind:this={zone}>
				{#if erreur}<p class="hb-error erreur">{erreur}</p>{/if}

				{#if tab.kind === 'overview'}
					{#if arranging}
						<div class="rangement">
							<p class="hb-text">
								Range la vue d'ensemble : déplace, agrandis ou retire les blocs. Elle est gardée dans le hub ;
								un agent peut aussi la ranger, avec ton accord.
							</p>
							<select class="hb-input" bind:value={nouveauBloc} aria-label="Bloc à ajouter">
								{#each choixBlocs as [v, label] (v)}<option value={v}>{label}</option>{/each}
							</select>
							<button class="hb-btn" onclick={ajouterBloc}>Ajouter le bloc</button>
							{#if hub.blocks}
								<button class="hb-btn quiet" onclick={() => ranger([])}>Revenir au gabarit</button>
							{/if}
							<span class="flex-1"></span>
							{#if confirmerSuppression}
								<span class="hb-hint">Le hub disparaît ; ses fichiers, apps et agents restent.</span>
								<button class="hb-btn danger" onclick={supprimerHub}>Supprimer « {hub.name} »</button>
								<button class="hb-btn quiet" onclick={() => (confirmerSuppression = false)}>Annuler</button>
							{:else}
								<button class="hb-btn quiet" onclick={() => (confirmerSuppression = true)}>Supprimer ce hub</button>
							{/if}
						</div>
					{/if}
					<div class="grille hb-enter" data-boite>
						{#each blocks as b, i (i + ':' + b.kind + ':' + (b.member ? memberKey(b.member) : ''))}
							<Block
								block={b}
								{hub}
								preview={b.member ? previews[memberKey(b.member)] : undefined}
								pending={placement.parBloc[i] ?? []}
								threads={parts.threads}
								agentName={nom}
								{now}
								{arranging}
								first={i === 0}
								last={i === blocks.length - 1}
								onopen={ouvrirMembre}
								onthread={(t) => (ouvert = t)}
								onresolve={resoudre}
								onmove={(d) => deplacer(i, d)}
								onresize={() => retailler(i)}
								onremove={() => enlever(i)}
							/>
						{/each}
					</div>
					{#if hub.members.length === 0}
						<p class="hb-hint debut">
							Ce hub est vide. Range-y une note, un dossier ou une app avec +, en haut, ou demande à Hubio en bas
							(« range mes billets de Lisbonne dans ce hub »).
						</p>
					{/if}
				{:else if tab.kind === 'member' && membreOnglet && !appOnglet}
					{@const p = previews[memberKey(membreOnglet)]}
					{@const siens = enAttente.filter((x) => touches(x, membreOnglet))}
					<div class="hb-column ressource hb-enter" data-boite>
						<div class="flex items-start gap-3">
							<div class="min-w-0 flex-1">
								<h1 class="hb-title">{memberName(membreOnglet, nom)}</h1>
								<p class="hb-hint hb-mono">{membreOnglet.target}</p>
							</div>
							<button class="hb-btn quiet" onclick={() => membreOnglet && retirer(membreOnglet)}>Retirer du hub</button>
						</div>
						{#each siens as x (x.request)}
							<AccordRow request={x} agentName={nom} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resoudre} onopen={(t) => (ouvert = t)} />
						{/each}
						{#if !p}
							<p class="hb-hint">…</p>
						{:else if p.error}
							<p class="hb-text">Pas d'aperçu : {p.error}</p>
						{:else if !p.exists}
							<p class="hb-text">Ce fichier n'existe plus. Tu peux le retirer du hub.</p>
						{:else if p.dir}
							<ul class="entrees">
								{#each p.entries ?? [] as e (e.name)}
									<li>
										{#if e.dir}<FolderIcon class="size-3.5" color={ink.faint} data-n={n()} />{:else}<FileIcon class="size-3.5" color={ink.faint} data-n={n()} />{/if}
										<span class="flex-1 truncate">{e.name}</span>
										<span class="hb-hint">{quand(e.modified_ms, now)}</span>
									</li>
								{/each}
							</ul>
							{#if (p.total ?? 0) > (p.entries?.length ?? 0)}
								<p class="hb-hint">Les {p.entries?.length} plus récents sur {p.total}.</p>
							{/if}
						{:else if typeof p.text === 'string'}
							<div class="texte">
								{#each noteLines(p.text, 400) as l, i (i)}
									<p class={[l.titre && 'sous-titre']}>{l.texte}</p>
								{/each}
							</div>
							{#if p.truncated}<p class="hb-hint">Début du fichier seulement.</p>{/if}
						{:else}
							<p class="hb-text">Pas d'aperçu pour ce fichier ({p.size} octets).</p>
						{/if}
					</div>
				{:else if appOnglet}
					<div class="attente-app">
						<p class="hb-hint">{nom(appOnglet)} s'ouvre ici…</p>
					</div>
				{:else if tab.kind === 'threads'}
					<div class="hb-column hb-enter" data-boite>
						<ThreadBoard
							threads={parts.threads}
							pending={enAttente}
							agentName={nom}
							onopen={(t) => (ouvert = t)}
							onresolve={resoudre}
						/>
						{#if autresDemandes.length > 0}
							<div class="flex flex-col gap-2">
								<h2 class="hb-label">Autres demandes de ce hub</h2>
								{#each autresDemandes as x (x.request)}
									<AccordRow request={x} agentName={nom} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resoudre} onopen={(t) => (ouvert = t)} />
								{/each}
							</div>
						{/if}
					</div>
				{:else if tab.kind === 'activity'}
					<div class="hb-column hb-enter" data-boite>
						<div>
							<h1 class="hb-heading">Activité de « {hub.name} »</h1>
							<p class="hb-hint">Ce qui s'est passé dans ce hub, le plus récent d'abord (journal d'audit).</p>
						</div>
						<ul class="activite">
							{#each audit as e (e.seq)}
								<li>
									<span class="quand">{quand(e.ts_ms, now)}</span>
									<span class="qui">{e.actor === 'user' ? 'Toi' : (nom(e.actor) ?? e.actor)}</span>
									<span class="quoi">{decrire(e)}</span>
								</li>
							{:else}
								<li class="hb-hint">Rien pour l'instant.</li>
							{/each}
						</ul>
					</div>
				{/if}
			</main>

			<!-- Une seule conversation : flottante ou épinglée, seul son placement
			     change (le champ garde le focus et le texte tapé). -->
			<HubConversation
				bind:texte={session.brouillon}
				hubName={hub.name}
				{exchanges}
				available={!!hubio}
				open={conversationOuverte || epinglee}
				pinned={epinglee}
				waiting={session.attendent}
				accords={session.pending}
				mentionnables={() =>
					(hub?.members ?? [])
						.filter((m) => m.kind === 'file' || m.kind === 'note')
						.map((m) => ({
							tag: 'File' as const,
							id: m.target,
							label: m.target.split('/').filter(Boolean).pop() ?? m.target,
							genre: m.kind === 'note' ? 'note' : 'fichier'
						}))}
				agentName={nom}
				onsend={demander}
				onthread={(t) => (ouvert = t)}
				onresolve={resoudre}
				onopen={ouvrirConversation}
				onclose={() => (conversationOuverte = false)}
				onpin={epingler}
				oncommand={session.commande}
				modele={session.modele}
				onstop={session.arreter}
				centre={boite}
				{contexte}
			/>
		</div>

		{#if !epinglee}
			{#if enAttente.length > 0 && !conversationOuverte && tab.kind === 'overview'}
				<div
					class="rappel"
					style={boite ? `left: ${Math.round(boite.x + boite.width / 2)}px` : undefined}
				>
					<BellIcon class="size-3.5" color={ink.warn} data-n={n()} />
					{enAttente.length === 1 ? '1 chose attend' : `${enAttente.length} choses attendent`} ton accord dans ce hub
					<button class="hb-btn" onclick={() => choisir({ kind: 'threads' })}>Tout passer en revue</button>
				</div>
			{/if}
		{/if}
	{/if}
</div>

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
	.hub {
		display: flex;
		flex-direction: column;
		height: 100vh;
		color: var(--hb-text);
		background-color: var(--hb-bg);
	}
	.barre {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		flex: none;
		height: 2.5rem;
		padding: 0 0.75rem 0 0.75rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		border-bottom: 1px solid var(--hb-line);
	}
	.miette {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--hb-text-2);
		text-decoration: none;
	}
	.miette:hover {
		color: var(--hb-text);
	}
	.nom-hub {
		font-weight: 600;
		letter-spacing: -0.01em;
		color: var(--hb-text);
		white-space: nowrap;
	}
	.description {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text-3);
	}
	.horloge {
		display: flex;
		gap: 0.5rem;
		font-variant-numeric: tabular-nums;
	}
	.heure {
		font-weight: 500;
		color: var(--hb-text);
	}
	.pastille {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		height: 1.75rem;
		padding: 0 0.5rem;
		border-radius: var(--hb-radius-sm);
		color: var(--hb-text-2);
		text-decoration: none;
	}
	.pastille:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.pastille.alerte {
		background: var(--hb-warn-soft);
		color: var(--hb-warn);
		font-weight: 500;
	}
	.perdu {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 1rem;
		padding: 3rem;
	}
	.corps {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		flex: 1;
		min-height: 0;
	}
	.corps.epingle {
		grid-template-columns: minmax(0, 1fr) minmax(22rem, 28rem);
	}
	.contenu {
		min-height: 0;
		overflow-y: auto;
		/* La barre d'intention flotte en bas : de la place pour ne rien cacher. */
		padding: 1.25rem 1.25rem 7rem;
	}
	.epingle .contenu {
		padding-bottom: 1.5rem;
	}
	.erreur {
		margin-bottom: 1rem;
	}
	.grille {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(21rem, 1fr));
		grid-auto-rows: minmax(13rem, auto);
		grid-auto-flow: dense;
		gap: 1rem;
	}
	.rangement {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		margin-bottom: 1rem;
		padding: 0.75rem 1rem;
		border-radius: var(--hb-radius-md);
		border: 1px dashed var(--hb-line-strong);
	}
	.rangement .hb-text {
		flex-basis: 100%;
	}
	.rangement select {
		width: 16rem;
	}
	.debut {
		margin-top: 1rem;
	}
	.ressource {
		padding-top: 1.5rem;
	}
	.texte {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text-2);
	}
	.texte .sous-titre {
		margin-top: 0.75rem;
		font-weight: 600;
		color: var(--hb-text);
	}
	.entrees {
		display: flex;
		flex-direction: column;
	}
	.entrees li {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.attente-app {
		display: flex;
		align-items: center;
		justify-content: center;
		height: 100%;
	}
	.activite {
		display: flex;
		flex-direction: column;
	}
	.activite li {
		display: flex;
		gap: 0.75rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.activite .quand {
		flex: none;
		width: 3.5rem;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.activite .qui {
		flex: none;
		font-weight: 500;
	}
	.activite .quoi {
		min-width: 0;
		color: var(--hb-text-2);
		overflow-wrap: anywhere;
	}
	.rappel {
		position: fixed;
		left: 50%;
		bottom: 5.5rem;
		z-index: 19;
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.375rem 0.375rem 0.375rem 0.875rem;
		border-radius: var(--hb-radius-md);
		border: 1px solid rgb(238 184 92 / 0.45);
		background: var(--hb-panel);
		box-shadow: 0 0.75rem 2rem rgb(0 0 0 / 0.4);
		font-size: var(--hb-text-sm);
		color: var(--hb-warn);
		transform: translateX(-50%);
		white-space: nowrap;
	}
	.rappel :global(.hb-btn) {
		height: 1.625rem;
		border-color: rgb(238 184 92 / 0.45);
		color: var(--hb-warn);
	}
	@media (max-width: 900px) {
		.corps.epingle {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
