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
	import { params } from '#lib/navigation.js';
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
		docLines,
		pendingOf,
		when,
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
	import { ink } from '#lib/palette.svelte.js';
	import ThreadBoard from '#lib/components/home/ThreadBoard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import { root } from '#lib/threads.js';
	import HubIcon, { hubIcon } from '#lib/components/hub/HubIcon.svelte';
	import HubWeb from '#lib/components/hub/HubWeb.svelte';
	import { breadcrumb, type BreadcrumbTab } from '#lib/breadcrumb.svelte.js';
	import { drag } from '#lib/drag.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import Block, { n } from '#lib/components/hub/Block.svelte';
	import ApprovalRow from '#lib/components/hub/ApprovalRow.svelte';
	import AppRights from '#lib/components/home/AppRights.svelte';
	import type { Chip } from '#lib/components/modal/ContextChips.svelte';
	import type { ThingHere } from '#lib/here.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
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

	const id = $derived(params().get('id') ?? '');
	/** A Web page asked for (&page=, a page Hubio cited): the Web tab shows it. */
	const askedPage = $derived(params().get('page'));
	let askedSeen: string | null = null;
	$effect(() => {
		const asked = askedPage;
		if (!asked || !hub || asked === askedSeen) return;
		askedSeen = asked;
		untrack(() => tab.kind !== 'web' && choose({ kind: 'web' }));
	});

	let now = $state(new Date());
	// Ce qui ne dépend pas du hub démarre sur les dernières données lues (memo).
	let hub = $state<Hub | null>(null);
	let notFound = $state('');
	let components: Component[] = $state(memo.components);
	/** Les apps, et lesquelles savent servir de vue dans un hub (table [hub]). */
	let appInfo = $state<AppInfo[] | null>(memo.apps.length ? memo.apps : null);
	/** When the apps were last read. They change while the hub is open: one
	 *  made by an agent, approved, renamed… */
	let appsRead = 0;
	async function loadApps(force = false) {
		if (!force && Date.now() - appsRead < 5000) return true;
		appsRead = Date.now();
		try {
			const apps = await core.listApps();
			if (change('apps', apps)) appInfo = memo.apps = apps;
			if (error.startsWith('Apps: ')) error = '';
			return true;
		} catch (e) {
			appsRead = 0;
			error = `Apps: ${(e as Error).message}`;
			return false;
		}
	}
	/** The members whose name was looked for: a component that is gone keeps
	 *  its id, without asking again and again. */
	const looked = new Set<string>();
	/** Reads the components again when the hub holds one that came after. */
	async function loadNames(h: Hub) {
		const unknown = h.members
			.filter((m) => m.kind === 'app' || m.kind === 'view' || m.kind === 'agent')
			.map((m) => m.target.split('#')[0])
			.filter((x) => !looked.has(x) && !components.some((c) => c.id === x));
		if (unknown.length === 0) return;
		for (const x of unknown) looked.add(x);
		try {
			components = memo.components = await core.listComponents();
		} catch {
			for (const x of unknown) looked.delete(x);
		}
	}
	let tasks: Task[] = $state(memo.tasks);
	let pending: PendingRequest[] = $state(memo.pending);
	// Pas les fenêtres du memo : une vue fermée depuis serait « ramenée ».
	let windows: WindowInfo[] = $state([]);
	let previews: Record<string, Preview> = $state({});
	let audit: AuditEntry[] = $state([]);
	let error = $state('');

	let tab = $state<HubTab>({ kind: 'overview' });
	/** Le membre demandé par l'adresse (&member=), ouvert une seule fois. */
	let requestedMember = '';
	let arranging = $state(false);
	/** The tab asked for by the address (&tab=, &name=), chosen only once:
	 *  switching hub through the breadcrumb keeps the tab if this hub has
	 *  the same one. */
	let tabRequested = false;
	let open: number | null = $state(null);
	const seen: Record<string, string> = {};
	function change(key: string, value: unknown): boolean {
		const json = JSON.stringify(value);
		if (json === seen[key]) return false;
		seen[key] = json;
		return true;
	}

	const agentLabel = (cid?: string) =>
		appInfo?.find((a) => a.id === cid)?.name ?? components.find((c) => c.id === cid)?.name ?? cid;
	const hubio = $derived(session.hubio);

	const parts = $derived(splitHubTasks(id, tasks, hubio?.id));
	const isWaiting = $derived(pendingOf(id, tasks, pending));
	const blocks = $derived(hub ? blocksOf(hub) : []);

	// La conversation est celle de Hubio, la même partout (#lib/session) :
	// une demande faite ici porte seulement ce hub comme contexte.

	// ---- Accords sur place ------------------------------------------------
	// Chaque demande va au premier bloc qui montre ce qu'elle touche : le
	// bloc du fichier ou du doc, puis la liste des fichiers, sinon les
	// threads. Une demande que rien ne montre reste dans le rappel en bas.
	const placement = $derived.by(() => {
		const byBlock: PendingRequest[][] = blocks.map(() => []);
		const rest: PendingRequest[] = [];
		const files = hub?.members.filter((m) => m.kind === 'file' || m.kind === 'doc') ?? [];
		for (const p of isWaiting) {
			let i = blocks.findIndex((b) => b.kind === 'member' && b.member && touches(p, b.member));
			if (i < 0 && files.some((m) => touches(p, m))) i = blocks.findIndex((b) => b.kind === 'resources');
			if (i < 0) i = blocks.findIndex((b) => b.kind === 'threads');
			if (i < 0) i = blocks.findIndex((b) => b.kind === 'agents');
			if (i >= 0) byBlock[i].push(p);
			else rest.push(p);
		}
		return { byBlock, rest };
	});
	/** Les demandes que la liste des threads ne montre pas (celles de la
	 *  conversation avec Hubio, d'une tâche hors du hub qui veut y écrire). */
	const otherRequests = $derived(
		isWaiting.filter((p) => {
			// Un accord demandé par un message écrit dans un thread : celui du thread.
			const t = parts.inside.find((x) => x.id === p.task);
			return !parts.threads.some((th) => th.id === (t ? root(t) : p.task));
		})
	);
	const waitingByMember = $derived(
		Object.fromEntries(
			(hub?.members ?? []).map((m) => [memberKey(m), isWaiting.filter((p) => touches(p, m)).length])
		)
	);

	// ---- Données ------------------------------------------------------------

	let lastPreview = 0;
	async function readPreviews(force = false) {
		if (!hub || (!force && Date.now() - lastPreview < 5000)) return;
		lastPreview = Date.now();
		const shownOnce = [...hub.members, ...tagged(hub)].filter(
			(m) =>
				(m.kind === 'file' || m.kind === 'doc') &&
				(blocks.some((b) => sameMember(b.member, m)) ||
					(tab.kind === 'member' && tab.key === memberKey(m)))
		);
		for (const m of shownOnce) {
			try {
				const p = await hubs.preview(id, { kind: m.kind, target: m.target });
				if (change('preview:' + memberKey(m), p)) previews[memberKey(m)] = p;
			} catch (e) {
				// Oublié, pour que l'aperçu revienne au prochain succès.
				delete seen['preview:' + memberKey(m)];
				previews[memberKey(m)] = { target: m.target, exists: true, error: (e as Error).message };
			}
		}
	}

	// Un seul rafraîchissement à la fois : deux lectures du même fil en
	// parallèle doubleraient le texte (applyEvent n'est pas idempotent).
	let inFlight = false;
	let redoNeeded = false;
	async function refresh() {
		if (!id) return;
		if (inFlight) {
			redoNeeded = true;
			return;
		}
		inFlight = true;
		try {
			do {
				redoNeeded = false;
				await refreshOnce();
			} while (redoNeeded);
		} finally {
			inFlight = false;
		}
	}

	async function refreshOnce() {
		const requestedId = id;
		try {
			const [h, t, p, w] = await Promise.all([
				hubs.get(id),
				core.listTasks(),
				core.listPending(),
				shell.windows()
			]);
			// Le hub a changé pendant la lecture : ces données sont périmées.
			if (requestedId !== id) return;
			notFound = '';
			if (error.startsWith('Reading: ')) error = '';
			if (change('hub', h)) {
				const before = hub?.members.length;
				hub = h;
				if (before !== h.members.length) lastPreview = 0;
			}
			// Ouvert depuis la recherche de Hubio sur un doc ou un fichier (&member=).
			const wanted = params().get('member');
			if (!tabRequested) {
				tabRequested = true;
				const t = params().get('tab');
				const wantedName = params().get('name');
				if (t === 'threads' || t === 'activity' || t === 'web') choose({ kind: t });
				else if (t === 'name' && wantedName) {
					const m = h.members.filter(isResource).find((x) => memberName(x, agentLabel) === wantedName);
					if (m) choose({ kind: 'member', key: memberKey(m) });
				}
			}
			if (wanted && wanted !== requestedMember) {
				requestedMember = wanted;
				// Un doc étiqueté par le hub n'est pas un membre, mais s'ouvre pareil.
				if ([...h.members, ...tagged(h)].some((m) => memberKey(m) === wanted))
					choose({ kind: 'member', key: wanted });
			}
			if (change('tasks', t)) tasks = t;
			if (change('pending', p)) pending = p;
			if (change('windows', w.windows)) windows = w.windows;
			declareZone();
			followApp();
			measureBox();
			closeStaleViews();
			loadApps();
			loadNames(h);
			await readPreviews();
			if (tab.kind === 'activity') await readActivity();
		} catch (e) {
			const msg = (e as Error).message;
			if (requestedId !== id) return;
			if (/inconnu/.test(msg)) notFound = msg;
			else error = 'Reading: ' + msg;
		}
	}

	async function readActivity() {
		const a = await core.auditTail(400).catch(() => [] as AuditEntry[]);
		const own = new Set(tasks.filter((t) => t.hub === id).map((t) => t.id));
		const filter = a
			.filter((e) => e.event.hub === id || (typeof e.event.task === 'number' && own.has(e.event.task)))
			.reverse()
			.slice(0, 80);
		if (change('audit', filter)) audit = filter;
	}

	// ---- Actions ------------------------------------------------------------

	async function act(action: () => Promise<unknown>) {
		error = '';
		try {
			await action();
		} catch (e) {
			error = (e as Error).message;
		}
		await refresh();
	}

	const resolveRequest = (request: number, decision: Resolution) =>
		act(() => core.resolve(request, decision));

	/** True if the hub already has `m` (a member, or a tagged doc). */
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
				pulse.say({
					key: 'local:hub-add',
					class: 'failure',
					rank: pulse.rank('failure'),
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
		const name = memberName(m, agentLabel);
		const hubName = changed.name;
		// Another hub came on screen meanwhile: this page is not its page.
		const here = mounted && id === hubId;
		if (here) {
			hub = changed;
			lastPreview = 0;
			readPreviews(true);
		}
		pulse.say({
			key: 'local:hub-add',
			class: 'message',
			rank: pulse.rank('message'),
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
						await refresh();
					})
				}
			],
			duration_ms: 6000
		});
		if (!here) return;
		// Dropped from Hubio's search: the hub it went into shows.
		if (how === 'drop' && session.modal) session.closeModal();
		if (how === 'open' && isResource(m)) openMember(m);
	}

	/** A page the user asked for from the tab menu, in the hub's Web tab. */
	async function openWeb(url: string): Promise<string | void> {
		try {
			await shell.pageOpen(url, id);
			core.noteUse('hub', id).catch(() => {});
		} catch (e) {
			return (e as Error).message;
		}
		await choose({ kind: 'web' });
	}

	async function remove(m: HubMember) {
		const openHere = tab.kind === 'member' && tab.key === memberKey(m);
		await act(() => hubs.take(id, { kind: m.kind, target: m.target }));
		if (openHere) {
			tab = { kind: 'overview' };
			await shell.home().catch(() => {});
		}
	}

	/** Range la vue d'ensemble : elle devient une donnée du hub. */
	async function arrange(next: HubBlock[]) {
		await act(async () => (hub = await hubs.update(id, { blocks: next })));
	}
	const order: BlockSize[] = ['small', 'wide', 'tall', 'large'];
	function move(i: number, delta: number) {
		const next = [...blocks];
		const [b] = next.splice(i, 1);
		next.splice(i + delta, 0, b);
		arrange(next);
	}
	function resize(i: number) {
		const next = blocks.map((b, j) =>
			j === i ? { ...b, size: order[(order.indexOf(b.size) + 1) % order.length] } : b
		);
		arrange(next);
	}
	function removeItem(i: number) {
		arrange(blocks.filter((_, j) => j !== i));
	}
	let newBlock = $state('threads');
	function addBlock() {
		const [kind, ...rest] = newBlock.split(':');
		const block: HubBlock =
			kind === 'widget'
				? { kind: 'widget', widget: rest[0], size: 'wide' }
				: kind === 'member'
				? (() => {
						const [mk, ...t] = rest.join(':').split('|');
						return { kind: 'member', member: { kind: mk as HubMember['kind'], target: t.join('|') }, size: mk === 'doc' ? 'tall' : 'small' };
					})()
				: { kind: kind as BlockKind, size: 'small' };
		arrange([...blocks, block]);
	}

	let confirmDelete = $state(false);
	async function deleteHub() {
		try {
			await hubs.remove(id);
			// Ses vues partent avec lui.
			await Promise.all(windows.filter((w) => w.hub === id).map((w) => shell.close(w.id).catch(() => {})));
			await shell.home().catch(() => {});
			goto(resolve('/hubs'));
		} catch (e) {
			error = (e as Error).message;
		}
	}

	// ---- Onglets et apps ------------------------------------------------------

	// Un doc étiqueté s'ouvre aussi comme un onglet (depuis son bloc),
	// le temps qu'on la regarde.
	const tabMember = $derived(
		tab.kind === 'member' && hub
			? [...hub.members, ...tagged(hub)].find((m) => memberKey(m) === (tab as { key: string }).key)
			: undefined
	);
	const memberTabs = $derived(
		hub
			? tabMember?.kind === 'doc' && !hub.members.some((m) => sameMember(m, tabMember))
				? [...hub.members, { ...tabMember, added_ms: 0, added_by: 'user' }]
				: hub.members
			: []
	);
	/** L'app affichée dans la zone, si l'onglet en ouvre une, et où : une app
	 *  qui sait servir de vue dans un hub s'ouvre dans ce hub (droits réduits
	 *  au hub) ; un doc s'ouvre seule dans l'app qui ouvre les docs (Docs),
	 *  l'onglet portant le nom du doc. Les autres apps s'ouvrent seules. */
	const target = $derived(targetOf(tabMember));
	function targetOf(m: HubMember | undefined): { app: string; where: LaunchIn } | null {
		// Sans la liste des apps, on ne sait pas si l'app s'ouvre dans le hub :
		// rien plutôt qu'une app ouverte seule, avec toute sa portée.
		if (!m || !appInfo) return null;
		if (m.kind === 'app' || m.kind === 'view') {
			const app = memberApp(m);
			if (!app) return null;
			const view = appInfo.find((a) => a.id === app)?.hub;
			return { app, where: view ? { hub: id } : {} };
		}
		const viewer = hubViewer(m, appInfo);
		return viewer ? { app: viewer, where: { hub: id, open: m.target } } : null;
	}
	const appTab = $derived(target?.app ?? null);
	/** La vue de l'onglet, si elle est ouverte. */
	const tabView = $derived(target ? findView(windows, target.app, target.where) : undefined);
	let launch = 0;

	/** Une app est-elle devant l'accueil (dans la zone) ? */
	const frontApp = () => windows.some((w) => w.focused && !w.home);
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

	/** An app whose rights wait for approval, and the tab to open after. */
	let rights = $state<{ app: string; then: HubTab } | null>(null);
	const rightsApp = $derived(rights && appInfo?.find((a) => a.id === rights?.app));

	async function choose(next: HubTab) {
		const before = appTab || frontApp();
		const left = untrack(() => tabView);
		rights = null;
		if (next.kind === 'member') {
			const read = await loadApps(true);
			const key = next.key;
			const wanted = targetOf(hub ? [...hub.members, ...tagged(hub)].find((m) => memberKey(m) === key) : undefined);
			// Its rights are unknown: nothing opens, the error is on screen.
			if (wanted && !read) return;
			if (wanted && appInfo?.find((a) => a.id === wanted.app)?.approved === false) {
				// As in Apps: its rights first. An app in front would hide them.
				if (before) await choose({ kind: 'overview' });
				rights = { app: wanted.app, then: next };
				return;
			}
		}
		tab = next;
		// Un doc seule ne se garde pas cachée : sa vue se ferme en partant
		// (une par doc, sinon autant de « Docs » que de docs visitées).
		if (left?.open && left.id !== untrack(() => tabView)?.id) {
			shell.close(left.id).catch(() => {});
		}
		const c = untrack(() => target);
		if (c) {
			// Une app s'ouvre dans la zone sous les onglets.
			launch = Date.now();
			const already = findView(windows, c.app, c.where);
			await (already ? shell.focus(already.id) : shell.launch(c.app, c.where)).catch(
				(e) => (error = `${agentLabel(c.app)} : ${(e as Error).message}`)
			);
			// Hubio s'est ouvert pendant le lancement : l'app ne passe pas devant lui.
			if (session.modal) await session.hideAgain();
		} else if (next.kind === 'web') {
			// The Web tab brings its page back itself (HubWeb), or shows the
			// home page with its New tab field.
			launch = Date.now();
			if (before && !untrack(() => webPages).length) await shell.home().catch(() => {});
		} else if (before) {
			await shell.home().catch(() => {});
		}
		if (next.kind === 'activity') readActivity();
		if (next.kind === 'member') readPreviews(true);
	}

	/** Ctrl+Alt+H (ou le basculeur) a ramené l'accueil devant : l'onglet de
	 *  l'app n'est plus affiché, on revient à la vue d'ensemble. */
	function followApp() {
		if (tab.kind === 'member' && !tabMember) tab = { kind: 'overview' };
		if (tab.kind === 'web') {
			// Another app came in front (the switcher): the Web tab is left.
			if (Date.now() - launch < 3000 || session.modalRecent()) return;
			const front = windows.find((w) => w.focused && !w.home);
			if (front && !(front.app_id === WEB_PAGE_APP && front.hub === id)) tab = { kind: 'overview' };
			return;
		}
		if (!target || Date.now() - launch < 3000) return;
		// Le modal de Hubio cache l'app le temps d'être ouvert : on ne l'a pas quittée.
		if (session.modalRecent()) return;
		const front = windows.find((w) => w.focused);
		if (front && front.id !== findView(windows, target.app, target.where)?.id) {
			tab = { kind: 'overview' };
		}
	}

	function openMember(m: HubMember) {
		choose({ kind: 'member', key: memberKey(m) });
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
		for (const m of memberTabs.filter(isResource)) {
			const key = memberKey(m);
			tabs.push({
				key,
				label: memberName(m, agentLabel),
				icon: m.kind === 'doc' ? 'doc' : m.kind === 'file' ? 'file' : 'app',
				detail: m.kind === 'doc' ? 'Doc' : m.kind === 'file' ? 'File' : 'App',
				waiting: (waitingByMember[key] ?? 0) > 0
			});
		}
		const nt = parts.threads.length;
		tabs.push({
			key: 'threads',
			label: 'Threads',
			icon: 'threads',
			detail: nt ? `${nt} thread${nt > 1 ? 's' : ''}` : undefined,
			waiting: isWaiting.length > 0
		});
		tabs.push({ key: 'activity', label: 'Activity', icon: 'activity' });
		breadcrumb.hub = {
			owner,
			id: h.id,
			name: h.name,
			tabs,
			tab: tabKey(tab),
			actions: [{ key: 'arrange', label: arranging ? 'Stop arranging' : 'Arrange the overview', icon: 'arrange' }],
			choose: (key) => choose(toTab(key)),
			has,
			add: addMember,
			openWeb,
			act: (key) => {
				if (key === 'arrange') {
					arranging = !arranging;
					if (arranging && tab.kind !== 'overview') choose({ kind: 'overview' });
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
		const goTo = (t: HubTab) => () => {
			session.closeWithoutReturn();
			choose(t);
		};
		const icon = hubIcon(h.id, h.name);
		const chips: Chip[] = [
			{ key: 'hub', label: h.name, icon: icon.icon, tint: icon.color, title: 'What you ask here, Hubio does in this hub', onclick: goTo({ kind: 'overview' }) }
		];
		const m = tabMember;
		chips.push(
			m
				? {
						key: 'open',
						label: memberName(m, agentLabel),
						icon: m.kind === 'doc' ? FileTextIcon : m.kind === 'file' ? FileIcon : AppWindowIcon,
						title: 'Open in this hub right now'
					}
				: { key: 'open', label: tab.kind === 'threads' ? 'Threads' : tab.kind === 'activity' ? 'Activity' : 'Overview', icon: LayersIcon }
		);
		const files = h.members.filter((x) => x.kind === 'file' || x.kind === 'doc').length;
		if (files > 0) {
			chips.push({
				key: 'files',
				label: files === 1 ? '1 file' : `${files} files`,
				icon: FolderIcon,
				title: "This hub's files and docs (type # to mention one)",
				onclick: goTo({ kind: 'overview' })
			});
		}
		if (isWaiting.length > 0) {
			chips.push({
				key: 'approvals',
				label: `${isWaiting.length} to approve`,
				icon: BellIcon,
				attention: true,
				title: 'What waits for your approval in this hub',
				onclick: goTo({ kind: 'threads' })
			});
		}
		const things: ThingHere[] = h.members
			.filter((x) => x.kind !== 'agent')
			.map((x) => ({ key: memberKey(x), name: memberName(x, agentLabel), objectKind: x.kind as ThingHere['objectKind'] }));
		session.here = {
			name: h.name,
			hub: h.id,
			chips,
			things,
			open: (key) => choose({ kind: 'member', key: key })
		};
	});
	onMount(() => () => {
		session.here = null;
	});

	/** Les vues de ce hub dont la ressource n'y est plus (retirée, mise à la
	 *  corbeille) se ferment. */
	function closeStaleViews() {
		if (!hub) return;
		for (const w of windows) {
			// The Web tab's pages are not members: they stay until closed.
			if (w.hub !== id || w.app_id === WEB_PAGE_APP) continue;
			const rest = w.open
				? [...hub.members, ...tagged(hub)].some((m) => m.target === w.open)
				: hub.members.some((m) => m.kind === 'app' && m.target === w.app_id);
			if (!rest) shell.close(w.id).catch(() => {});
		}
	}

	/** La boîte du contenu, où se centre la barre d'intention flottante : la
	 *  colonne que l'app de l'onglet déclare (Docs : sous l'éditeur, pas sous
	 *  liste + éditeur), sinon l'élément marqué data-boite de la page (la
	 *  grille des blocs, la colonne de lecture), sinon la zone. */
	let box: { x: number; width: number } | null = $state(null);
	function measureBox() {
		let b: { x: number; width: number } | null = null;
		const vp = seen['zone'] ? (JSON.parse(seen['zone']) as { x: number; width: number }) : null;
		if (target && tabView?.content && vp) {
			b = { x: vp.x + tabView.content.x, width: Math.min(tabView.content.width, vp.width) };
		} else if (zone && !target) {
			const el = (zone.querySelector('[data-box]') as HTMLElement | null) ?? zone;
			const r = el.getBoundingClientRect();
			if (r.width > 0) b = { x: r.x, width: r.width };
		}
		if (JSON.stringify(b) !== JSON.stringify(box)) box = b;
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
	function declareZone() {
		const el = tab.kind === 'web' && webStage ? webStage : zone;
		if (!el) return;
		const r = el.getBoundingClientRect();
		const rect = { x: r.x, y: r.y, width: r.width, height: r.height };
		if (r.width > 0 && r.height > 0 && change('zone', rect)) {
			shell.viewport(rect).catch(() => delete seen['zone']);
		}
	}
	// The Web tab's stage changes width (focus mode): the shell follows at once.
	$effect(() => {
		const el = webStage;
		if (!el) return;
		const observer = new ResizeObserver(() => declareZone());
		observer.observe(el);
		return () => observer.disconnect();
	});
	$effect(() => {
		void tab;
		void tabView;
		void webStage;
		setTimeout(() => {
			declareZone();
			measureBox();
		}, 0);
	});

	// Changer de hub par un lien : on repart de la vue d'ensemble.
	$effect(() => {
		void id;
		untrack(() => {
			hub = null;
			previews = {};
			for (const k of Object.keys(seen)) delete seen[k];
			tab = { kind: 'overview' };
			requestedMember = '';
			tabRequested = false;
			arranging = false;
			lastPreview = 0;
			refresh();
		});
	});

	onMount(() => {
		core
			.listComponents()
			.then((c) => (components = c))
			.catch((e) => (error = (e as Error).message));
		const clock = setInterval(() => {
			const d = new Date();
			if (d.getMinutes() !== now.getMinutes()) now = d;
		}, 1000);
		const polling = setInterval(refresh, 1500);
		const onSize = () => {
			declareZone();
			measureBox();
		};
		window.addEventListener('resize', onSize);
		loadApps();
		return () => {
			window.removeEventListener('resize', onSize);
			clearInterval(clock);
			clearInterval(polling);
		};
	});

	const openTask = $derived(tasks.find((t) => t.id === open));

	/** The widgets Hubio made, wherever they show: read while arranging. */
	let myWidgets = $state<{ id: string; name: string }[]>([]);
	$effect(() => {
		if (!arranging) return;
		core.getHomeLayout().then(
			(h) =>
				(myWidgets = (h.widgets ?? [])
					.filter((w) => w.kind.startsWith('mywidget:'))
					.map((w) => ({ id: w.kind.slice('mywidget:'.length), name: w.name }))),
			() => {}
		);
	});

	/** Ce que « Ajouter un bloc » propose : les sortes, puis chaque membre. */
	const blockChoices = $derived([
		['threads', 'Threads'],
		['resources', 'Files'],
		['apps', 'Apps'],
		['agents', 'Agents'],
		...(hub?.members ?? []).map((m) => [`member:${m.kind}|${m.target}`, memberName(m, agentLabel)]),
		// A doc tagged by the hub, shown whole in its block.
		...(hub ? tagged(hub) : []).map((m) => [`member:doc|${m.target}`, `Doc · ${memberName(m, agentLabel)}`]),
		...myWidgets.map((w) => [`widget:${w.id}`, `Widget · ${w.name}`])
	]);

	function describe(e: AuditEntry): string {
		const ev = e.event as Record<string, unknown>;
		const member = (ev.member as HubMember | undefined)?.target ?? '';
		switch (ev.type) {
			case 'hub_created':
				return 'created the hub';
			case 'hub_updated':
				return ev.blocks !== null && ev.blocks !== undefined ? 'arranged the overview' : 'edited the hub';
			case 'hub_member_added':
				return `put ${member} here`;
			case 'hub_member_removed':
				return `removed ${member}`;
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

	{#if !id || notFound}
		<div class="lost">
			<p class="hb-heading">This hub doesn't exist, or no longer does.</p>
			<a class="hb-btn" href={resolve('/hubs')}>Back to hubs</a>
		</div>
	{:else if hub}

		<div class="body">
			<main class={['content', tab.kind === 'web' && 'web']} bind:this={zone}>
				{#if error}<p class="hb-error error">{error}</p>{/if}

				{#if tab.kind === 'overview'}
					{#if arranging}
						<div class="arranging">
							<p class="hb-text">
								Arrange the overview: move, enlarge or remove blocks. It's saved in the hub; an agent can
								arrange it too, with your approval.
							</p>
							<select class="hb-input" bind:value={newBlock} aria-label="Block to add">
								{#each blockChoices as [v, label] (v)}<option value={v}>{label}</option>{/each}
							</select>
							<button class="hb-btn" onclick={addBlock}>Add the block</button>
							{#if hub.blocks}
								<button class="hb-btn quiet" onclick={() => arrange([])}>Back to the template</button>
							{/if}
							<button class="hb-btn primary" onclick={() => (arranging = false)}>Done</button>
							<span class="flex-1"></span>
							{#if confirmDelete}
								<span class="hb-hint">The hub goes away; its files, apps and agents stay.</span>
								<button class="hb-btn danger" onclick={deleteHub}>Delete “{hub.name}”</button>
								<button class="hb-btn quiet" onclick={() => (confirmDelete = false)}>Cancel</button>
							{:else}
								<button class="hb-btn quiet" onclick={() => (confirmDelete = true)}>Delete this hub</button>
							{/if}
						</div>
					{/if}
					<div class="tile-grid hb-enter" data-box>
						{#each blocks as b, i (i + ':' + b.kind + ':' + (b.member ? memberKey(b.member) : (b.widget ?? '')))}
							<Block
								block={b}
								{hub}
								preview={b.member ? previews[memberKey(b.member)] : undefined}
								pending={placement.byBlock[i] ?? []}
								threads={parts.threads}
								agentName={agentLabel}
								{now}
								{arranging}
								first={i === 0}
								last={i === blocks.length - 1}
								onopen={openMember}
								onitem={(app, item) => goto(resolve('/app') + '?id=' + encodeURIComponent(app) + '&item=' + encodeURIComponent(item))}
								onthread={(t) => (open = t)}
								onresolve={resolveRequest}
								onmove={(d) => move(i, d)}
								onresize={() => resize(i)}
								onremove={() => removeItem(i)}
							/>
						{/each}
						{#if drag.over === 'overview'}
							<div class="drop-slot"><PlusIcon class="size-4" color={ink.accent} data-n={n()} />Drop to add it here</div>
						{/if}
					</div>
					{#if hub.members.length === 0 && !(hub.docs ?? []).length}
						<p class="hb-hint start">
							This hub is empty. Press Ctrl Shift A (or click “Overview” at the top) to add a doc, a file, an
							app or a Web page, drag a search result onto the hub's name, or ask Hubio (“put my Lisbon
							tickets in this hub”).
						</p>
					{/if}
				{:else if tab.kind === 'member' && tabMember && !appTab}
					{@const p = previews[memberKey(tabMember)]}
					{@const own = isWaiting.filter((x) => touches(x, tabMember))}
					<div class="hb-column resource hb-enter" data-box>
						<div class="flex items-start gap-3">
							<div class="min-w-0 flex-1">
								<h1 class="hb-title">{memberName(tabMember, agentLabel)}</h1>
								<p class="hb-hint hb-mono">{tabMember.target}</p>
							</div>
							<button class="hb-btn quiet" onclick={() => tabMember && remove(tabMember)}>Remove from the hub</button>
						</div>
						{#each own as x (x.request)}
							<ApprovalRow request={x} agentName={agentLabel} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resolveRequest} onopen={(t) => (open = t)} />
						{/each}
						{#if !p}
							<p class="hb-hint">…</p>
						{:else if p.error}
							<p class="hb-text">No preview: {p.error}</p>
						{:else if !p.exists}
							<p class="hb-text">This file no longer exists. You can remove it from the hub.</p>
						{:else if p.dir}
							<ul class="entries">
								{#each p.entries ?? [] as e (e.name)}
									<li>
										{#if e.dir}<FolderIcon class="size-3.5" color={ink.faint} data-n={n()} />{:else}<FileIcon class="size-3.5" color={ink.faint} data-n={n()} />{/if}
										<span class="flex-1 truncate">{e.name}</span>
										<span class="hb-hint">{when(e.modified_ms, now)}</span>
									</li>
								{/each}
							</ul>
							{#if (p.total ?? 0) > (p.entries?.length ?? 0)}
								<p class="hb-hint">The {p.entries?.length} most recent of {p.total}.</p>
							{/if}
						{:else if typeof p.text === 'string'}
							<div class="text">
								{#each docLines(p.text, 400) as l, i (i)}
									<p class={[l.title && 'subtitle']}>{l.text}</p>
								{/each}
							</div>
							{#if p.truncated}<p class="hb-hint">Start of the file only.</p>{/if}
						{:else}
							<p class="hb-text">No preview for this file ({p.size} bytes).</p>
						{/if}
					</div>
				{:else if appTab}
					<div class="pending-app">
						<p class="hb-hint">Opening {agentLabel(appTab)} here…</p>
					</div>
				{:else if tab.kind === 'threads'}
					<div class="hb-column hb-enter" data-box>
						<ThreadBoard
							threads={parts.threads}
							pending={isWaiting}
							agentName={agentLabel}
							onopen={(t) => (open = t)}
							onresolve={resolveRequest}
						/>
						{#if otherRequests.length > 0}
							<div class="flex flex-col gap-2">
								<h2 class="hb-label">Other requests in this hub</h2>
								{#each otherRequests as x (x.request)}
									<ApprovalRow request={x} agentName={agentLabel} inHub={hub.tasks.some((t) => t.id === x.task)} onresolve={resolveRequest} onopen={(t) => (open = t)} />
								{/each}
							</div>
						{/if}
					</div>
				{:else if tab.kind === 'web'}
					<HubWeb hubId={hub.id} hubName={hub.name} askedPage={askedPage} bind:stage={webStage} />
				{:else if tab.kind === 'activity'}
					<div class="hb-column hb-enter" data-box>
						<div>
							<h1 class="hb-heading">Activity in “{hub.name}”</h1>
							<p class="hb-hint">What happened in this hub, newest first (audit log).</p>
						</div>
						<ul class="activity">
							{#each audit as e (e.seq)}
								<li>
									<span class="when">{when(e.ts_ms, now)}</span>
									<span class="who">{e.actor === 'user' ? 'You' : (agentLabel(e.actor) ?? e.actor)}</span>
									<span class="what">{describe(e)}</span>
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
			{#if isWaiting.length > 0 && tab.kind === 'overview'}
				<div
					class="reminder"
					style={box ? `left: ${Math.round(box.x + box.width / 2)}px` : undefined}
				>
					<BellIcon class="size-3.5" color={ink.warn} data-n={n()} />
					{isWaiting.length === 1 ? '1 thing needs' : `${isWaiting.length} things need`} your approval in this hub
					<button class="hb-btn" onclick={() => choose({ kind: 'threads' })}>Review them all</button>
				</div>
			{/if}
		{/if}
	{/if}
</div>

{#if openTask}
	<ThreadDetail
		task={openTask}
		{pending}
		agentName={agentLabel}
		onclose={() => (open = null)}
		onopen={(id) => (open = id)}
		onchange={refresh}
	/>
{/if}

{#if rightsApp}
	<AppRights
		app={rightsApp}
		agentName={agentLabel}
		onclose={() => (rights = null)}
		onopen={() => rights && choose(rights.then)}
		onchange={() => {
			loadApps(true);
			refresh();
		}}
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
	.lost {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 1rem;
		padding: 3rem;
	}
	.body {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		flex: 1;
		min-height: 0;
	}
	.content {
		min-height: 0;
		overflow-y: auto;
		/* Le rappel des accords flotte en bas : de la place pour ne rien cacher. */
		padding: 1.25rem 1.25rem 4.5rem;
	}
	/* The Web tab fills the zone: its sidebar and the page. */
	.content.web {
		padding: 0;
		overflow: hidden;
	}
	.error {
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
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(21rem, 1fr));
		/* Fixed: a long doc must not stretch the blocks beside it. A widget has
		   the height it was drawn for (185 px at S and M). */
		grid-auto-rows: 16rem;
		grid-auto-flow: dense;
		gap: 1rem;
	}
	.arranging {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		margin-bottom: 1rem;
		padding: 0.75rem 1rem;
		border-radius: var(--hb-radius-md);
		border: 1px dashed var(--hb-line-strong);
	}
	.arranging .hb-text {
		flex-basis: 100%;
	}
	.arranging select {
		width: 16rem;
	}
	.start {
		margin-top: 1rem;
	}
	.resource {
		padding-top: 1.5rem;
	}
	.text {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
		font-size: var(--hb-text-md);
		line-height: 1.6;
		color: var(--hb-text-2);
	}
	.text .subtitle {
		margin-top: 0.75rem;
		font-weight: 600;
		color: var(--hb-text);
	}
	.entries {
		display: flex;
		flex-direction: column;
	}
	.entries li {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.pending-app {
		display: flex;
		align-items: center;
		justify-content: center;
		height: 100%;
	}
	.activity {
		display: flex;
		flex-direction: column;
	}
	.activity li {
		display: flex;
		gap: 0.75rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.activity .when {
		flex: none;
		width: 3.5rem;
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.activity .who {
		flex: none;
		font-weight: 500;
	}
	.activity .what {
		min-width: 0;
		color: var(--hb-text-2);
		overflow-wrap: anywhere;
	}
	.reminder {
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
		box-shadow: 0 0.75rem 2rem var(--hb-shadow);
		font-size: var(--hb-text-sm);
		color: var(--hb-warn);
		transform: translateX(-50%);
		white-space: nowrap;
	}
	.reminder :global(.hb-btn) {
		height: 1.625rem;
		border-color: rgb(238 184 92 / 0.45);
		color: var(--hb-warn);
	}
</style>
