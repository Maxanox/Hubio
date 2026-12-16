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
	import { parametres } from '#lib/navigation.js';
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
		type Task,
		type AppInfo,
		type LaunchIn,
		type WindowInfo,
		findView,
		WEB_PAGE_APP
	} from '#lib';
	import {
		blocksOf,
		hubs,
		hubViewer,
		isResource,
		memberApp,
		memberKey,
		tagged,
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
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import { racine } from '#lib/threads.js';
	import HubIcon, { iconeDuHub } from '#lib/components/hub/HubIcon.svelte';
	import HubWeb from '#lib/components/hub/HubWeb.svelte';
	import { breadcrumb, type BreadcrumbTab } from '#lib/breadcrumb.svelte.js';
	import { drag } from '#lib/drag.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import Block, { n } from '#lib/components/hub/Block.svelte';
	import AccordRow from '#lib/components/hub/AccordRow.svelte';
	import type { Pastille } from '#lib/components/modal/PastillesContexte.svelte';
	import type { ChoseIci } from '#lib/ici.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BellIcon from '@lucide/svelte/icons/bell';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import FileIcon from '@lucide/svelte/icons/file';
	import PlusIcon from '@lucide/svelte/icons/plus';

	/** Ce qu'affiche le corps de la page : la vue d'ensemble, une ressource,
	 *  les threads ou l'activité du hub. On en change par le fil d'Ariane de
	 *  la barre (menu de l'onglet, Ctrl 1–9). */
	type HubTab =
		| { kind: 'overview' }
		| { kind: 'member'; key: string }
		| { kind: 'threads' }
		| { kind: 'activity' }
		| { kind: 'web' };

	const id = $derived(parametres().get('id') ?? '');
	/** A Web page asked for (&page=, a page Hubio cited): the Web tab shows it. */
	const askedPage = $derived(parametres().get('page'));
	let askedSeen: string | null = null;
	$effect(() => {
		const asked = askedPage;
		if (!asked || !hub || asked === askedSeen) return;
		askedSeen = asked;
		untrack(() => tab.kind !== 'web' && choisir({ kind: 'web' }));
	});

	let now = $state(new Date());
	// Ce qui ne dépend pas du hub démarre sur les dernières données lues (memo).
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
			erreur = `Apps: ${(e as Error).message}`;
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
	/** Le membre demandé par l'adresse (&member=), ouvert une seule fois. */
	let membreDemande = '';
	let arranging = $state(false);
	/** The tab asked for by the address (&tab=, &name=), chosen only once:
	 *  switching hub through the breadcrumb keeps the tab if this hub has
	 *  the same one. */
	let tabRequested = false;
	let ouvert: number | null = $state(null);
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
		enAttente.filter((p) => {
			// Un accord demandé par un message écrit dans un thread : celui du thread.
			const t = parts.dans.find((x) => x.id === p.task);
			return !parts.threads.some((th) => th.id === (t ? racine(t) : p.task));
		})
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
		const montres = [...hub.members, ...tagged(hub)].filter(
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
			if (erreur.startsWith('Reading: ')) erreur = '';
			if (change('hub', h)) {
				const avant = hub?.members.length;
				hub = h;
				if (avant !== h.members.length) dernierApercu = 0;
			}
			// Ouvert depuis la recherche de Hubio sur une note ou un fichier (&member=).
			const voulu = parametres().get('member');
			if (!tabRequested) {
				tabRequested = true;
				const t = parametres().get('tab');
				const wantedName = parametres().get('name');
				if (t === 'threads' || t === 'activity' || t === 'web') choisir({ kind: t });
				else if (t === 'name' && wantedName) {
					const m = h.members.filter(isResource).find((x) => memberName(x, nom) === wantedName);
					if (m) choisir({ kind: 'member', key: memberKey(m) });
				}
			}
			if (voulu && voulu !== membreDemande) {
				membreDemande = voulu;
				// Une note étiquetée par le hub n'est pas un membre, mais s'ouvre pareil.
				if ([...h.members, ...tagged(h)].some((m) => memberKey(m) === voulu))
					choisir({ kind: 'member', key: voulu });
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
			else erreur = 'Reading: ' + msg;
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

	/** True if the hub already has `m` (a member, or a tagged note). */
	const has = (m: HubMember) =>
		!!hub && [...hub.members, ...tagged(hub)].some((x) => sameMember(x, m));

	/** Puts `m` in the hub (the tab menu, a drop): Pulse says so, with Undo;
	 *  `open` shows its tab, `drop` says a refusal in Pulse too. Returns an
	 *  error message, or nothing. */
	async function addMember(m: HubMember, how: 'open' | 'stay' | 'drop'): Promise<string | void> {
		const hubId = id;
		let changed: Hub;
		try {
			changed = await hubs.add(hubId, m);
		} catch (e) {
			const text = (e as Error).message.replace(/^Error: /, '');
			if (how === 'drop')
				pulse.dire({
					key: 'local:hub-add',
					class: 'failure',
					rank: pulse.rang('failure'),
					takes_bar: true,
					kind: 'result',
					source: { kind: 'hubio' },
					icon: 'alert',
					tone: 'danger',
					parts: [{ text: `Not added: ${text}` }],
					duration_ms: 6000
				});
			return text;
		}
		const name = memberName(m, nom);
		const hubName = changed.name;
		// Another hub came on screen meanwhile: this page is not its page.
		const here = mounted && id === hubId;
		if (here) {
			hub = changed;
			dernierApercu = 0;
			lireApercus(true);
		}
		pulse.dire({
			key: 'local:hub-add',
			class: 'message',
			rank: pulse.rang('message'),
			takes_bar: true,
			kind: 'result',
			source: { kind: 'hubio' },
			icon: 'check',
			tone: 'ok',
			parts: [{ text: `Added ${name} to ${hubName}` }],
			actions: [
				{
					do: 'local',
					label: 'Undo',
					id: pulse.local(async () => {
						// Throws if it fails: Pulse then says so.
						await hubs.take(hubId, m);
						if (!mounted || id !== hubId) return;
						if (tab.kind === 'member' && tab.key === memberKey(m)) {
							tab = { kind: 'overview' };
							await shell.home().catch(() => {});
						}
						await rafraichir();
					})
				}
			],
			duration_ms: 6000
		});
		if (!here) return;
		// Dropped from Hubio's search: the hub it went into shows.
		if (how === 'drop' && session.modal) session.fermerModal();
		if (how === 'open' && isResource(m)) ouvrirMembre(m);
	}

	/** A page the user asked for from the tab menu, in the hub's Web tab. */
	async function openWeb(url: string): Promise<string | void> {
		try {
			await shell.pageOpen(url, id);
			core.noteUse('hub', id).catch(() => {});
		} catch (e) {
			return (e as Error).message;
		}
		await choisir({ kind: 'web' });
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
						return { kind: 'member', member: { kind: mk as HubMember['kind'], target: t.join('|') }, size: mk === 'note' ? 'tall' : 'small' };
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
			goto(resolve('/hubs'));
		} catch (e) {
			erreur = (e as Error).message;
		}
	}

	// ---- Onglets et apps ------------------------------------------------------

	// Une note étiquetée s'ouvre aussi comme un onglet (depuis son bloc),
	// le temps qu'on la regarde.
	const membreOnglet = $derived(
		tab.kind === 'member' && hub
			? [...hub.members, ...tagged(hub)].find((m) => memberKey(m) === (tab as { key: string }).key)
			: undefined
	);
	const onglets = $derived(
		hub
			? membreOnglet?.kind === 'note' && !hub.members.some((m) => sameMember(m, membreOnglet))
				? [...hub.members, { ...membreOnglet, added_ms: 0, added_by: 'user' }]
				: hub.members
			: []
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
	/** This hub's Web pages (its Web tab). */
	const webPages = $derived(windows.filter((w) => w.app_id === WEB_PAGE_APP && w.hub === id));
	/** This hub's pages as the core remembers them (kept and open, some
	 *  asleep after a restart), read again when the tab changes. */
	let webCount = $state<number | null>(null);
	$effect(() => {
		const hubId = id;
		void tab.kind;
		const read = () =>
			core.webPages(hubId).then(
				(l) => (webCount = l.open.length),
				() => (webCount = null)
			);
		read();
		const t = setInterval(read, 5000);
		return () => clearInterval(t);
	});
	/** Where the Web tab draws its page (HubWeb's stage). */
	let webStage: HTMLElement | undefined = $state();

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
			// Une app s'ouvre dans la zone sous les onglets.
			lancement = Date.now();
			const deja = findView(windows, c.app, c.where);
			await (deja ? shell.focus(deja.id) : shell.launch(c.app, c.where)).catch(
				(e) => (erreur = `${nom(c.app)} : ${(e as Error).message}`)
			);
			// Hubio s'est ouvert pendant le lancement : l'app ne passe pas devant lui.
			if (session.modal) await session.recacher();
		} else if (next.kind === 'web') {
			// The Web tab brings its page back itself (HubWeb), or shows the
			// home page with its New tab field.
			lancement = Date.now();
			if (avant && !untrack(() => webPages).length) await shell.home().catch(() => {});
		} else if (avant) {
			await shell.home().catch(() => {});
		}
		if (next.kind === 'activity') lireActivite();
		if (next.kind === 'member') lireApercus(true);
	}

	/** Ctrl+Alt+H (ou le basculeur) a ramené l'accueil devant : l'onglet de
	 *  l'app n'est plus affiché, on revient à la vue d'ensemble. */
	function suivreApp() {
		if (tab.kind === 'member' && !membreOnglet) tab = { kind: 'overview' };
		if (tab.kind === 'web') {
			// Another app came in front (the switcher): the Web tab is left.
			if (Date.now() - lancement < 3000 || session.modalRecent()) return;
			const devant = windows.find((w) => w.focused && !w.home);
			if (devant && !(devant.app_id === WEB_PAGE_APP && devant.hub === id)) tab = { kind: 'overview' };
			return;
		}
		if (!cible || Date.now() - lancement < 3000) return;
		// Le modal de Hubio cache l'app le temps d'être ouvert : on ne l'a pas quittée.
		if (session.modalRecent()) return;
		const devant = windows.find((w) => w.focused);
		if (devant && devant.id !== findView(windows, cible.app, cible.where)?.id) {
			tab = { kind: 'overview' };
		}
	}

	function ouvrirMembre(m: HubMember) {
		choisir({ kind: 'member', key: memberKey(m) });
	}

	// ---- Le fil d'Ariane de la barre ----------------------------------------

	const tabKey = (t: HubTab) => (t.kind === 'member' ? t.key : t.kind);
	const toTab = (key: string): HubTab =>
		key === 'overview' || key === 'threads' || key === 'activity' || key === 'web'
			? { kind: key }
			: { kind: 'member', key };
	/** The hub, its tabs and the one on screen, given to the bar. */
	$effect(() => {
		const h = hub;
		if (!h) return;
		const nw = webCount ?? webPages.length;
		const tabs: BreadcrumbTab[] = [
			{ key: 'overview', label: 'Overview', icon: 'overview' },
			{ key: 'web', label: 'Web', icon: 'web', detail: nw ? `${nw} page${nw > 1 ? 's' : ''}` : undefined }
		];
		for (const m of onglets.filter(isResource)) {
			const key = memberKey(m);
			tabs.push({
				key,
				label: memberName(m, nom),
				icon: m.kind === 'note' ? 'note' : m.kind === 'file' ? 'file' : 'app',
				detail: m.kind === 'note' ? 'Note' : m.kind === 'file' ? 'File' : 'App',
				waiting: (attenteParMembre[key] ?? 0) > 0
			});
		}
		const nt = parts.threads.length;
		tabs.push({
			key: 'threads',
			label: 'Threads',
			icon: 'threads',
			detail: nt ? `${nt} thread${nt > 1 ? 's' : ''}` : undefined,
			waiting: enAttente.length > 0
		});
		tabs.push({ key: 'activity', label: 'Activity', icon: 'activity' });
		breadcrumb.hub = {
			owner,
			id: h.id,
			name: h.name,
			tabs,
			tab: tabKey(tab),
			actions: [{ key: 'arrange', label: arranging ? 'Stop arranging' : 'Arrange the overview', icon: 'arrange' }],
			choose: (key) => choisir(toTab(key)),
			has,
			add: addMember,
			openWeb,
			act: (key) => {
				if (key === 'arrange') {
					arranging = !arranging;
					if (arranging && tab.kind !== 'overview') choisir({ kind: 'overview' });
				}
			}
		};
	});
	/** This page, as the owner of `breadcrumb.hub`. */
	const owner = Math.random().toString(36).slice(2);
	/** The page is still on screen (an Undo may come later, from Pulse). */
	let mounted = true;
	onMount(() => {
		return () => {
			mounted = false;
			if (breadcrumb.hub?.owner === owner) breadcrumb.hub = null;
		};
	});

	// ---- Ce que Hubio voit d'ici (Super+K) -----------------------------------

	/** Le hub donné à Hubio : les demandes faites ici y vont, ses threads et
	 *  ses ressources passent devant, et les pastilles au-dessus du champ. */
	$effect(() => {
		const h = hub;
		if (!h) return;
		const aller = (t: HubTab) => () => {
			session.fermerSansRetour();
			choisir(t);
		};
		const icone = iconeDuHub(h.id, h.name);
		const pastilles: Pastille[] = [
			{ cle: 'hub', libelle: h.name, icone: icone.icone, encre: icone.couleur, titre: 'What you ask here, Hubio does in this hub', onclick: aller({ kind: 'overview' }) }
		];
		const m = membreOnglet;
		pastilles.push(
			m
				? {
						cle: 'ouvert',
						libelle: memberName(m, nom),
						icone: m.kind === 'note' ? StickyNoteIcon : m.kind === 'file' ? FileIcon : AppWindowIcon,
						titre: 'Open in this hub right now'
					}
				: { cle: 'ouvert', libelle: tab.kind === 'threads' ? 'Threads' : tab.kind === 'activity' ? 'Activity' : 'Overview', icone: LayersIcon }
		);
		const fichiers = h.members.filter((x) => x.kind === 'file' || x.kind === 'note').length;
		if (fichiers > 0) {
			pastilles.push({
				cle: 'fichiers',
				libelle: fichiers === 1 ? '1 file' : `${fichiers} files`,
				icone: FolderIcon,
				titre: "This hub's files and notes (type # to mention one)",
				onclick: aller({ kind: 'overview' })
			});
		}
		if (enAttente.length > 0) {
			pastilles.push({
				cle: 'accords',
				libelle: `${enAttente.length} to approve`,
				icone: BellIcon,
				attention: true,
				titre: 'What waits for your approval in this hub',
				onclick: aller({ kind: 'threads' })
			});
		}
		const choses: ChoseIci[] = h.members
			.filter((x) => x.kind !== 'agent')
			.map((x) => ({ cle: memberKey(x), nom: memberName(x, nom), genre: x.kind as ChoseIci['genre'] }));
		session.ici = {
			nom: h.name,
			hub: h.id,
			pastilles,
			choses,
			ouvrir: (cle) => choisir({ kind: 'member', key: cle })
		};
	});
	onMount(() => () => {
		session.ici = null;
	});

	/** Les vues de ce hub dont la ressource n'y est plus (retirée, mise à la
	 *  corbeille) se ferment. */
	function fermerVuesPerimees() {
		if (!hub) return;
		for (const w of windows) {
			// The Web tab's pages are not members: they stay until closed.
			if (w.hub !== id || w.app_id === WEB_PAGE_APP) continue;
			const reste = w.open
				? [...hub.members, ...tagged(hub)].some((m) => m.target === w.open)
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

	/** La zone des apps : le corps sous les onglets. */
	let zone: HTMLElement | undefined = $state();
	// The Overview: something dragged onto it goes into the hub.
	$effect(() => {
		if (tab.kind !== 'overview' || !hub) return;
		return drag.register('overview', {
			// The whole zone under the bar, not only the blocks.
			element: () => zone,
			label: () => hub?.name ?? '',
			accepts: (item) => !has(item.member),
			drop: (item) => {
				addMember(item.member, 'drop');
			}
		});
	});
	function declarerZone() {
		const el = tab.kind === 'web' && webStage ? webStage : zone;
		if (!el) return;
		const r = el.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		if (r.width > 0 && r.height > 0 && change('zone', rect)) {
			shell.viewport(rect).catch(() => delete vu['zone']);
		}
	}
	// The Web tab's stage changes width (focus mode): the shell follows at once.
	$effect(() => {
		const el = webStage;
		if (!el) return;
		const observer = new ResizeObserver(() => declarerZone());
		observer.observe(el);
		return () => observer.disconnect();
	});
	$effect(() => {
		void tab;
		void vueOnglet;
		void webStage;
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
			membreDemande = '';
			tabRequested = false;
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

	const tacheOuverte = $derived(tasks.find((t) => t.id === ouvert));

	/** Ce que « Ajouter un bloc » propose : les sortes, puis chaque membre. */
	const choixBlocs = $derived([
		['threads', 'Threads'],
		['resources', 'Files'],
		['apps', 'Apps'],
		['agents', 'Agents'],
		...(hub?.members ?? []).map((m) => [`member:${m.kind}|${m.target}`, memberName(m, nom)]),
		// Une note étiquetée, montrée en entier dans son bloc.
		...(hub ? tagged(hub) : []).map((m) => [`member:note|${m.target}`, `Note · ${memberName(m, nom)}`])
	]);

	function decrire(e: AuditEntry): string {
		const ev = e.event as Record<string, unknown>;
		const membre = (ev.member as HubMember | undefined)?.target ?? '';
		switch (ev.type) {
			case 'hub_created':
				return 'created the hub';
			case 'hub_updated':
				return ev.blocks !== null && ev.blocks !== undefined ? 'arranged the overview' : 'edited the hub';
			case 'hub_member_added':
				return `put ${membre} here`;
			case 'hub_member_removed':
				return `removed ${membre}`;
			case 'hub_granted':
				return `granted approval in this hub: ${ev.capability ?? ''}`;
			case 'hub_revoked':
				return `revoked an approval: ${ev.capability ?? ''}`;
			case 'task_created':
				return `started task #${ev.task}`;
			case 'task_completed':
				return `finished task #${ev.task}`;
			case 'task_hub_set':
				return `put task #${ev.task} in this hub`;
			case 'decision':
			case 'resolved':
				return `answered a request (${ev.decision ?? ev.resolution ?? ''})`;
			case 'capability_requested':
				return `requested ${ev.capability ?? 'an approval'}`;
			case 'tool_called':
				return `called ${ev.tool ?? 'a tool'}`;
			default:
				return String(ev.type).replaceAll('_', ' ');
		}
	}
</script>

<svelte:head><title>{hub?.name ?? 'Hub'} · Hubio</title></svelte:head>

<div class="hub">

	{#if !id || introuvable}
		<div class="perdu">
			<p class="hb-heading">This hub doesn't exist, or no longer does.</p>
			<a class="hb-btn" href={resolve('/hubs')}>Back to hubs</a>
		</div>
	{:else if hub}

		<div class="corps">
			<main class={['contenu', tab.kind === 'web' && 'web']} bind:this={zone}>
				{#if erreur}<p class="hb-error erreur">{erreur}</p>{/if}

				{#if tab.kind === 'overview'}
					{#if arranging}
						<div class="rangement">
							<p class="hb-text">
								Arrange the overview: move, enlarge or remove blocks. It's saved in the hub; an agent can
								arrange it too, with your approval.
							</p>
							<select class="hb-input" bind:value={nouveauBloc} aria-label="Block to add">
								{#each choixBlocs as [v, label] (v)}<option value={v}>{label}</option>{/each}
							</select>
							<button class="hb-btn" onclick={ajouterBloc}>Add the block</button>
							{#if hub.blocks}
								<button class="hb-btn quiet" onclick={() => ranger([])}>Back to the template</button>
							{/if}
							<button class="hb-btn primary" onclick={() => (arranging = false)}>Done</button>
							<span class="flex-1"></span>
							{#if confirmerSuppression}
								<span class="hb-hint">The hub goes away; its files, apps and agents stay.</span>
								<button class="hb-btn danger" onclick={supprimerHub}>Delete “{hub.name}”</button>
								<button class="hb-btn quiet" onclick={() => (confirmerSuppression = false)}>Cancel</button>
							{:else}
								<button class="hb-btn quiet" onclick={() => (confirmerSuppression = true)}>Delete this hub</button>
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
								onitem={(app, item) => goto(resolve('/app') + '?id=' + encodeURIComponent(app) + '&item=' + encodeURIComponent(item))}
								onthread={(t) => (ouvert = t)}
								onresolve={resoudre}
								onmove={(d) => deplacer(i, d)}
								onresize={() => retailler(i)}
								onremove={() => enlever(i)}
							/>
						{/each}
						{#if drag.over === 'overview'}
							<div class="drop-slot"><PlusIcon class="size-4" color={ink.accent} data-n={n()} />Drop to add it here</div>
						{/if}
					</div>
					{#if hub.members.length === 0 && !(hub.notes ?? []).length}
						<p class="hb-hint debut">
							This hub is empty. Press Ctrl Shift A (or click “Overview” at the top) to add a doc, a file, an
							app or a Web page, drag a search result onto the hub's name, or ask Hubio (“put my Lisbon
							tickets in this hub”).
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
							<button class="hb-btn quiet" onclick={() => membreOnglet && retirer(membreOnglet)}>Remove from the hub</button>
						</div>
						{#each siens as x (x.request)}
							<AccordRow request={x} agentName={nom} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resoudre} onopen={(t) => (ouvert = t)} />
						{/each}
						{#if !p}
							<p class="hb-hint">…</p>
						{:else if p.error}
							<p class="hb-text">No preview: {p.error}</p>
						{:else if !p.exists}
							<p class="hb-text">This file no longer exists. You can remove it from the hub.</p>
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
								<p class="hb-hint">The {p.entries?.length} most recent of {p.total}.</p>
							{/if}
						{:else if typeof p.text === 'string'}
							<div class="texte">
								{#each noteLines(p.text, 400) as l, i (i)}
									<p class={[l.titre && 'sous-titre']}>{l.texte}</p>
								{/each}
							</div>
							{#if p.truncated}<p class="hb-hint">Start of the file only.</p>{/if}
						{:else}
							<p class="hb-text">No preview for this file ({p.size} bytes).</p>
						{/if}
					</div>
				{:else if appOnglet}
					<div class="attente-app">
						<p class="hb-hint">Opening {nom(appOnglet)} here…</p>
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
								<h2 class="hb-label">Other requests in this hub</h2>
								{#each autresDemandes as x (x.request)}
									<AccordRow request={x} agentName={nom} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resoudre} onopen={(t) => (ouvert = t)} />
								{/each}
							</div>
						{/if}
					</div>
				{:else if tab.kind === 'web'}
					<HubWeb hubId={hub.id} hubName={hub.name} askedPage={askedPage} bind:stage={webStage} />
				{:else if tab.kind === 'activity'}
					<div class="hb-column hb-enter" data-boite>
						<div>
							<h1 class="hb-heading">Activity in “{hub.name}”</h1>
							<p class="hb-hint">What happened in this hub, newest first (audit log).</p>
						</div>
						<ul class="activite">
							{#each audit as e (e.seq)}
								<li>
									<span class="quand">{quand(e.ts_ms, now)}</span>
									<span class="qui">{e.actor === 'user' ? 'You' : (nom(e.actor) ?? e.actor)}</span>
									<span class="quoi">{decrire(e)}</span>
								</li>
							{:else}
								<li class="hb-hint">Nothing yet.</li>
							{/each}
						</ul>
					</div>
				{/if}
			</main>

		</div>

		{#if !session.modal}
			{#if enAttente.length > 0 && tab.kind === 'overview'}
				<div
					class="rappel"
					style={boite ? `left: ${Math.round(boite.x + boite.width / 2)}px` : undefined}
				>
					<BellIcon class="size-3.5" color={ink.warn} data-n={n()} />
					{enAttente.length === 1 ? '1 thing needs' : `${enAttente.length} things need`} your approval in this hub
					<button class="hb-btn" onclick={() => choisir({ kind: 'threads' })}>Review them all</button>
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
		onopen={(id) => (ouvert = id)}
		onchange={rafraichir}
	/>
{/if}

<style>
	.hub {
		display: flex;
		flex-direction: column;
		height: 100%;
		color: var(--hb-text);
		background-color: var(--hb-bg);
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
	.contenu {
		min-height: 0;
		overflow-y: auto;
		/* Le rappel des accords flotte en bas : de la place pour ne rien cacher. */
		padding: 1.25rem 1.25rem 4.5rem;
	}
	/* The Web tab fills the zone: its sidebar and the page. */
	.contenu.web {
		padding: 0;
		overflow: hidden;
	}
	.erreur {
		margin-bottom: 1rem;
	}
	/* Where a dragged thing will go: the last place of the grid. */
	.drop-slot {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.375rem;
		border: 2px dashed var(--hb-accent);
		border-radius: 1rem;
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
		font-size: var(--hb-text-sm);
		font-weight: 500;
		animation: slot-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	@keyframes slot-in {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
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
		bottom: 1.25rem;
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
</style>
