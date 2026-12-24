<script lang="ts">
	// Hubio par-dessus tout, le même partout, monté une fois par le layout.
	// Trois portes : Super+K cherche partout (ouvrir vite un hub, une app, une
	// doc), Super+J ouvre la conversation avec Hubio, Super+T cherche sur le
	// Web (la page s'ouvre en visite, docs/visite.md). Le même raccourci une
	// seconde fois ferme ; un autre passe à sa vue. À droite, la
	// carte des threads, qui devient le chat d'un thread quand on en ouvre un
	// (une poignée entre les deux partage la largeur). Ce qui touche la page à
	// l'écran (session.ici, #lib/ici) passe devant : « Here · … », et les
	// pastilles au-dessus du champ disent ce que Hubio a sous les yeux.
	// Maquettes validées : /mnt/project-files/modal-k (k1 à k5).
	import ModelSetup from '../ModelSetup.svelte';
	import { actionOf, saving, type ShortcutAction } from '#lib/shortcuts.svelte.js';
	import { onMount, tick, untrack } from 'svelte';
	import { drag } from '#lib/drag.svelte.js';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { core, shell, type AppInfo, type ModalLayout, type OsItem, type RecentUse, type SearchHit } from '#lib';
	import { hubs, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';
	import { session, type ModalView } from '#lib/session.svelte.js';
	import { parseCommand } from '#lib/commands.js';
	import { mentions, encoder, type Mentionable } from '#lib/mentions.js';
	import { autogrow } from '#lib/autogrow.js';
	import { OverApp } from '#lib/over-app.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import { n } from '../hub/Block.svelte';
	import ExchangeView from '../ExchangeView.svelte';
	import FeedStatus from '../FeedStatus.svelte';
	import { currentWork, showList } from '#lib/todo-lists.js';
	import HubioMark from '../home/HubioMark.svelte';
	import AppIcon from '../home/AppIcon.svelte';
	import HubIcon from '../hub/HubIcon.svelte';
	import { windows } from '#lib/floating.svelte.js';
	import ThreadDetail from '../home/ThreadDetail.svelte';
	import ThreadList from '../threads/ThreadList.svelte';
	import SelectionReply from '../SelectionReply.svelte';
	import ReplyChips from '../ReplyChips.svelte';
	import { composeReplies, quotedTasks, type Passage } from '#lib/quotes.js';
	import ContextChips, { type Chip } from './ContextChips.svelte';
	import { readContext, contextTag, excerpt, type AppContext } from '#lib/app-context.js';
	import { readPageContext, readVisitContext, sharePage, type PageContext } from '#lib/page-context.js';
	import TextQuoteIcon from '@lucide/svelte/icons/text-quote';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import { appearance } from '#lib/appearance.svelte.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { runCommand } from './run-command.js';
	import { commandIcon } from './command-icons.js';
	import { groupResults, groupClips, groupWebResults, splitObjects, ENGINES, type SearchEngine, type Result } from './search.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import SquareIcon from '@lucide/svelte/icons/square';
	import SearchIcon from '@lucide/svelte/icons/search';
	import CornerDownLeftIcon from '@lucide/svelte/icons/corner-down-left';
	import FileIcon from '../files/FileIcon.svelte';
	import { entryOf } from '#lib/files.js';
	import ClipboardIcon from '@lucide/svelte/icons/clipboard';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import TimerIcon from '@lucide/svelte/icons/timer';
	import BellIcon from '@lucide/svelte/icons/bell';
	import { agenda } from '#lib/agenda.svelte.js';
	import { keepNote } from '#lib/quick-note.js';
	import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
	import { files } from '#lib/files.svelte.js';
	import EqualIcon from '@lucide/svelte/icons/equal';
	import { copyText } from '#lib/clipboard.js';
	import { lastEmoji, usedEmoji } from '#lib/emoji/last.js';
	import { allEmoji, searchEmoji, type Emoji } from '#lib/emoji/search.js';
	import type { Clip } from '#lib/shell.js';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';

	// ---- Ouvrir, fermer ------------------------------------------------------

	let mode = $state<ModalView>('search');
	let query = $state('');
	let sel = $state(0);
	/** Le thread ouvert dans la carte de droite. */
	let thread = $state<number | null>(null);
	let field: HTMLInputElement | HTMLTextAreaElement | undefined = $state();
	let unknown = $state('');
	/** Shown over the app in front, which stays on screen. */
	const over = new OverApp({ dims: true });
	/** That app, sent behind while something is dragged into a hub. */
	let aside: number | null = null;
	/** Ce qu'on regardait dans cette app (document, sélection) : joint à la
	 *  prochaine demande, sauf si l'on retire la pastille. */
	let appContext = $state<AppContext | null>(null);
	/** The Web page in front (lot W4): goes with the request as a reference. */
	let pageContext = $state<PageContext | null>(null);
	/** Sa lecture en cours : une demande envoyée tout de suite l'attend. */
	let contextRead: Promise<unknown> = Promise.resolve();

	/** La demande à laquelle Hubio travaille. */
	// One that waits for an approval is stopped by its Deny.
	const running = $derived(session.exchanges.find((e) => e.working && !e.queued && !session.waitingTasks.has(e.task.id)));

	/** Ouvert à l'image d'avant : on n'agit que sur un vrai changement (pas au montage). */
	let wasOpen = false;
	/** Une ouverture ou une fermeture plus récente rend caduque celle en cours. */
	let generation = 0;
	$effect(() => {
		const opens = session.modal;
		if (opens === wasOpen) return;
		wasOpen = opens;
		if (opens) untrack(onOpened);
		else untrack(closed);
	});

	/** Ouvert pour écrire à Hubio (un bouton « crée-moi une app » a préparé le texte). */
	let toWrite = false;

	/** Where the cursor was in the page, to paste there (Super+V). */
	let cameFrom: HTMLElement | null = null;
	/** The same, when it was in Hubio itself: the view, and what was typed. */
	let inside: { mode: ModalView; query: string; field: HTMLInputElement | HTMLTextAreaElement | null; start: number; end: number } | null = null;
	let clips = $state<Clip[]>([]);
	/** Settings › Interface keeps what is copied, or not. */
	let clipsOn = $state(true);
	function readClips() {
		shell.clips().then(
			(c) => ((clips = c.clips), (clipsOn = c.on)),
			() => {}
		);
	}

	/** Copies it again, goes back to where the cursor was, and pastes. */
	async function pasteClip(id: number) {
		await shell.copyClip(id).catch(() => {});
		await pasteBack();
	}

	/** The same for an emoji, which doesn't take the place of what was copied. */
	async function pasteEmoji(e: Emoji) {
		usedEmoji(e);
		const before = clips[0];
		await shell.copy(e.emoji).catch(() => {});
		await pasteBack();
		setTimeout(async () => {
			const mine = (await shell.clips().catch(() => null))?.clips.find((c) => c.text === e.emoji);
			if (before && before.text !== e.emoji) await shell.copyClip(before.id).catch(() => {});
			if (mine) shell.forgetClip(mine.id).catch(() => {});
		}, 600);
	}

	async function pasteBack() {
		const inApp = over.app !== null;
		if (inside) {
			// It was being written here: back to it, nothing closes.
			const back = inside;
			mode = back.mode;
			await tick();
			query = back.query;
			await tick();
			const into = back.field?.isConnected ? back.field : field;
			into?.focus();
			into?.setSelectionRange(back.start, back.end);
			setTimeout(() => shell.paste().catch(() => {}), 30);
			return;
		}
		if (session.cameFromSettings) {
			// Its field is drawn again, empty: the clip is ready for Ctrl+V.
			const { section, cell } = session.cameFromSettings;
			return session.openSettings(section, cell);
		}
		const from = cameFrom;
		session.closeModal();
		await tick();
		if (!inApp) {
			if (!from?.isConnected) return;
			from.focus();
		}
		// The app comes back in front, then it has the keyboard.
		setTimeout(() => shell.paste().catch(() => {}), inApp ? 120 : 30);
	}

	async function onOpened() {
		// Rien de l'ouverture d'avant (l'app, le document ont pu changer).
		appContext = null;
		pageContext = null;
		// Ouvert sur un thread (une pastille, la carte des threads du Home).
		if (session.requestedThread !== null) {
			thread = session.requestedThread;
			session.requestedThread = null;
		}
		// La vue du raccourci (Super+K, J ou T) ; sinon la conversation si
		// Hubio y travaille. Super+J ouvre la conversation de là où l'on est
		// (décision 47) : celle du hub de la page, sinon Hubio Omniscient.
		session.omniscient = session.requestedOmniscient;
		session.requestedOmniscient = false;
		const view = session.requestedView;
		session.requestedView = null;
		inside = null;
		cameFrom = document.activeElement as HTMLElement | null;
		readClips();
		mode = toWrite ? 'chat' : (view ?? (running ? 'chat' : 'search'));
		toWrite = false;
		// Ce qu'on avait tapé ailleurs (le menu Go anywhere) : on continue ici.
		query = session.pendingAskText ?? '';
		session.pendingAskText = null;
		// Kept until it is sent: closing and opening again changes nothing.
		if (session.pendingAskRef) primed = session.pendingAskRef;
		session.pendingAskRef = null;
		sel = 0;
		unknown = '';
		load();
		const g = ++generation;
		const again = () => g === generation && session.modal;
		const w = await over.begin();
		const front = w?.windows.find((x) => x.focused && !x.home);
		// Ce qu'on y regardait (l'app devant).
		if (w?.visit && !w.visit.pending_host) {
			// A visit is over everything else: it is what they look at.
			contextRead = readVisitContext(w.visit).then((c) => {
				if (again()) pageContext = c;
			});
		} else if (front?.web?.page) {
			const pageId = front.web.page;
			// Its name (Hubio's or the user's), for the chip.
			const name = core
				.webPages(front.hub ?? '')
				.then((l) => l.open.find((r) => r.id === pageId)?.name)
				.catch(() => undefined);
			contextRead = name.then((n) => readPageContext(front, n)).then((c) => {
				if (again()) pageContext = c;
			});
		} else if (front && !front.guest) {
			contextRead = readContext(front.app_id).then((c) => {
				if (again()) appContext = c;
			});
		}
		if (!again()) return;
		await tick();
		field?.focus();
	}

	function closed() {
		++generation;
		appContext = null;
		pageContext = null;
		session.modalClosed = Date.now();
		thread = null;
		session.requestedExchange = null;
		stopDragging();
		const app = aside;
		aside = null;
		const back = !session.noReturn;
		session.noReturn = false;
		// Les réglages prennent la place, par-dessus la même app.
		if (session.relay) {
			session.relay = false;
			over.pass();
			return;
		}
		over.end(back);
		if (app !== null && back) shell.focus(app).catch(() => {});
	}

	/** Something is dragged out of here into a hub, whose places are drawn by
	 *  the home page: the app in front leaves until this closes. */
	$effect(() => {
		if (drag.item && session.modal) untrack(() => (aside = over.end(false) ?? aside));
	});

	/** Une navigation ferme le modal sans ramener l'app qu'il avait cachée. */
	/** Le membre d'une clé « in:<hub>:… » : une app porte « |<chemin> » après
	 *  son id ; un doc ou un fichier est son chemin entier (même avec « | »). */
	const memberOf = (key: string) => (key.startsWith('app:') ? key.split('|')[0] : key);

	function leave(path: string) {
		session.closeWithoutReturn();
		goto(path);
	}

	/** Une app est passée devant le modal ouvert (Alt+Tab, une app lancée) :
	 *  il revient par-dessus elle. Vrai si c'était le cas. */
	async function overAgain(): Promise<boolean> {
		if (over.active) return false;
		await over.begin();
		if (!over.active || !session.modal) return false;
		await tick();
		field?.focus();
		return true;
	}

	/** Passe à une autre vue sans fermer : ce qui est tapé dans la recherche
	 *  suit (tapé dans Super+K, cherché sur le Web par Super+T). */
	function change(view: ModalView) {
		if (view === 'clipboard' && mode !== 'clipboard') {
			const el = document.activeElement;
			const typing = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement ? el : null;
			const end = typing?.value.length ?? query.length;
			inside = { mode, query, field: typing, start: typing?.selectionStart ?? end, end: typing?.selectionEnd ?? end };
			readClips();
		} else if (view !== 'clipboard') inside = null;
		mode = view;
		if (view === 'clipboard') query = '';
		sel = 0;
		tick().then(() => field?.focus());
	}

	async function toggle(view: ModalView = 'search') {
		if (!session.modal) return session.openModal(view);
		// Le raccourci remet le modal devant au lieu de fermer un modal qu'on ne voit pas.
		if (await overAgain()) return change(view);
		if (mode !== view) return change(view);
		// Dans un hub, Super+J dans la conversation passe de celle du hub à
		// Hubio Omniscient et retour (décision 47) ; Échap ferme.
		if (view === 'chat' && session.here?.hub) return switchConversation(!session.omniscient);
		session.closeModal();
	}

	/** Passe de la conversation du hub à Hubio Omniscient (ou l'inverse). */
	function switchConversation(omniscient: boolean) {
		session.omniscient = omniscient;
		void session.refresh();
		tick().then(() => field?.focus());
	}

	/** La vue d'un raccourci tapé dans la page (hors du shell, ou si le
	 *  shell ne l'a pas pris) : voir Settings › Shortcuts. */
	const VIEWS: Partial<Record<ShortcutAction, ModalView>> = { search: 'search', chat: 'chat', web: 'web', clipboard: 'clipboard' };

	function onGlobalKey(e: KeyboardEvent) {
		const action = saving.active ? null : actionOf(e);
		const view = action ? VIEWS[action] : undefined;
		if (view) {
			e.preventDefault();
			toggle(view);
			return;
		}
		if (e.key === 'Escape' && session.modal) {
			e.preventDefault();
			session.closeModal();
			return;
		}
		// After a click elsewhere (Allow, a passage…), what is typed still goes
		// in the field.
		const at = document.activeElement;
		const elsewhere = !at || at === document.body || (at instanceof HTMLButtonElement && e.key !== ' ');
		if (session.modal && field && elsewhere && e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && !e.defaultPrevented) {
			e.preventDefault();
			field.focus();
			field.setRangeText(e.key, field.value.length, field.value.length, 'end');
			field.dispatchEvent(new Event('input', { bubbles: true }));
		}
	}

	onMount(() => {
		// Le shell appelle ceci à Super+K, J ou T (avec la vue), même quand une
		// app a le clavier.
		const w = window as unknown as { __hubioAsk?: (view?: ModalView) => void };
		w.__hubioAsk = (view) => toggle(view === 'chat' || view === 'web' || view === 'clipboard' ? view : 'search');
		session.overAgain = overAgain;
		// « Écrire à Hubio » depuis une page (le texte est déjà dans le brouillon).
		session.focus = () => {
			if (session.modal) {
				mode = 'chat';
				tick().then(() => field?.focus());
			} else {
				toWrite = true;
				session.openModal();
			}
		};
		return () => {
			delete w.__hubioAsk;
			session.focus = () => {};
		};
	});

	// ---- Recherche -----------------------------------------------------------

	let hubList: HubSummary[] = $state([]);
	let apps: AppInfo[] = $state(memo.apps);
	let recent: RecentUse[] = $state([]);
	// Le texte des conversations, cherché par le cœur un court instant après
	// la frappe.
	let hits: SearchHit[] = $state([]);
	// Ce que le catalogue du cœur trouve dans tout l'OS (docs, fichiers,
	// agents), cherché en même temps.
	let things: OsItem[] = $state([]);
	$effect(() => {
		const q = query.trim();
		if (q.length < 2) {
			hits = [];
			things = [];
			return;
		}
		// Les résultats d'avant ne restent pas sous une autre recherche.
		hits = [];
		things = [];
		const timer = setTimeout(() => {
			// Ce que les apps ont donné est cherché à part, avec sa propre
			// limite : une app bavarde ne prend pas la place des docs.
			// Un hub créé pendant que le modal est ouvert (par Hubio, juste
			// avant) doit se trouver aussi : la liste est relue.
			hubs.list().then((h) => (hubList = h), () => {});
			const everywhere = core.osSearch(q, { kinds: ['hub', 'doc', 'file', 'agent', 'conversation'], limit: 12 });
			const someApps = core.osSearch(q, { kinds: ['item'], limit: 5 }).catch(() => ({ items: [], conversations: [] }));
			Promise.all([everywhere, someApps]).then(
				([t, a]) => {
					if (query.trim() !== q) return;
					hits = t.conversations;
					things = [...t.items, ...a.items];
				},
				() => {}
			);
		}, 180);
		return () => clearTimeout(timer);
	});

	function load() {
		hubs.list().then(
			(h) => {
				hubList = h;
			},
			() => {}
		);
		core.listApps().then((a) => (apps = memo.apps = a), () => {});
		core.recentUses(12).then((r) => (recent = r), () => {});
		core.getSettings().then(
			(s) => {
				const m = s.interface?.web_search;
				if (m && m in ENGINES) engine = m;
			},
			() => {}
		);
	}

	/** Le moteur des recherches Web (Settings › Interface). */
	let engine = $state<SearchEngine>('duckduckgo');

	$effect(() => {
		if (session.modal) return agenda.follow();
	});

	const waits = $derived.by(() => {
		const byHub: Record<string, number> = {};
		for (const p of session.pending) {
			const hub = session.tasks.find((t) => t.id === p.task)?.hub;
			if (hub) byHub[hub] = (byHub[hub] ?? 0) + 1;
		}
		return byHub;
	});

	/** The emoji that have what is typed over the clipboard. */
	let emoji = $state<Emoji[]>([]);
	$effect(() => {
		if (mode !== 'clipboard') return;
		const asked = query;
		if (!asked.trim()) return void (emoji = lastEmoji());
		allEmoji().then((all) => asked === query && (emoji = searchEmoji(all, asked)));
	});

	const groups = $derived(
		mode === 'web'
			? groupWebResults({ query, apps, engine })
			: mode === 'clipboard'
			? groupClips(clips, query, emoji)
			: groupResults({
			query,
			here: session.here,
			hubs: hubList,
			things,
			apps,
			recent,
			threads: session.threads,
			found: hits,
			// La dernière demande de l'utilisateur : un réveil par un thread n'en est pas une.
			last: session.exchanges.findLast((e) => !e.wake && !e.task.message)?.task.description,
			waits,
			planned: agenda.all,
			agent: session.name,
			engine,
			state: { theme: appearance.now.theme, calm: pulse.isCalm, reducedMotion: document.documentElement.classList.contains('hb-reduce-motion') }
		})
	);
	const ask: Result = $derived({
		key: 'ask',
		kind: 'ask',
		title: 'Ask Hubio',
		sub: `“${query.trim()}”`,
		what: 'Tab'
	});
	/** Tout ce qu'on peut choisir, dans l'ordre affiché. */
	const choice = $derived([...(query.trim() && mode !== 'clipboard' ? [ask] : []), ...groups.flatMap((g) => g.results)]);

	// La première vraie réponse est choisie d'office (« Ask Hubio » reste à Tab).
	// Les résultats du cœur arrivent après la frappe : tant que l'utilisateur
	// n'a pas bougé la sélection, elle suit (sinon Entrée partait à Hubio).
	let selMoved = false;
	$effect(() => {
		void query;
		selMoved = false;
	});
	$effect(() => {
		// Dans Super+K, « Search the Web » (en dernier) ne prend pas Entrée à
		// Hubio : sans autre résultat, Entrée lui pose la question.
		// Neither does what is only a guess (a note to keep, an event to add).
		const first = choice.findIndex((r, i) => i > 0 && !r.weak && (mode === 'web' || !r.key.startsWith('search:')));
		if (!untrack(() => selMoved)) sel = query.trim() && mode !== 'clipboard' ? Math.max(0, first) : 0;
	});

	/** The answer just copied (its line says so). */
	let copied = $state('');

	function act(r: Result) {
		const hubHere = session.here?.hub;
		switch (r.kind) {
			case 'ask':
				return send(query);
			case 'answer':
				return void copyText(r.copy ?? r.title).then((ok) => ok && ((copied = r.key), setTimeout(() => (copied = ''), 1600)));
			case 'timer':
				return void agenda.add({ kind: 'todo', title: r.title, at_ms: Date.now() + r.timer!.ms, timer: true }).then(() => session.closeModal(), (e) => (session.error = (e as Error).message));
			case 'agenda':
				return void agenda.add(r.agenda!).then(() => session.closeModal(), (e) => (session.error = (e as Error).message));
			case 'planned':
				agenda.shown = r.id!;
				return leave(resolve('/agenda'));
			case 'note':
				return void keepNote(r.note!).then(() => session.closeModal(), (e) => (session.error = (e as Error).message));
			case 'clip':
				return void pasteClip(Number(r.key.slice(5)));
			case 'emoji': {
				const e = emoji.find((x) => x.emoji === r.id);
				return void (e && pasteEmoji(e));
			}
			case 'conversation':
				mode = 'chat';
				query = '';
				return void tick().then(() => field?.focus());
			case 'hub':
				if (r.id === hubHere) return session.closeModal();
				return leave(resolve('/hub') + '?id=' + encodeURIComponent(r.id ?? ''));
			case 'agent':
				return leave(resolve('/agents/manage'));
			case 'doc':
			case 'file':
				// A file outside any hub: shown whole in Files.
				if (r.key.startsWith('file:')) {
					session.closeWithoutReturn();
					return void files.show(r.key.slice(5), true);
				}
				// Un doc sans hub : l'app Docs.
				if (r.key.startsWith('doc:')) return leave(resolve('/app') + '?id=' + encodeURIComponent(r.id ?? '') + '&item=' + encodeURIComponent(r.key.slice(4)));
				if (r.key.startsWith('here:')) {
					// La page ouvre ce membre elle-même : l'app cachée ne revient pas.
					session.closeWithoutReturn();
					return void session.here?.open?.(r.key.slice(5));
				}
				// « in:<hub>:<membre> » : le hub s'ouvre sur l'onglet de ce membre.
				return leave(
					resolve('/hub') +
						'?id=' +
						encodeURIComponent(r.id ?? '') +
						'&member=' +
						encodeURIComponent(memberOf(r.key.slice(`in:${r.id}:`.length)))
				);
			case 'app': {
				if (r.key.startsWith('here:')) {
					// La page ouvre ce membre elle-même : l'app cachée ne revient pas.
					session.closeWithoutReturn();
					return void session.here?.open?.(r.key.slice(5));
				}
				// Des droits pas encore accordés : la page de l'app les demande.
				return leave(resolve('/app') + '?id=' + encodeURIComponent(r.id ?? ''));
			}
			case 'command':
				if (r.id === 'do:clipboard') return toggle('clipboard');
				return void runCommand(r.id ?? '');
			case 'thread':
				thread = Number(r.key.slice(7));
				return;
			case 'web':
				// « visit:<adresse> » ou « search:<page des résultats> ». La
				// visite passe par-dessus l'endroit d'où l'on venait : le
				// modal, qui la cacherait, se ferme.
				session.closeModal();
				return void windows.visitUrl(r.key.slice(r.key.indexOf(':') + 1)).catch(() => {});
		}
	}

	function onSearchKey(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			selMoved = true;
			sel = Math.min(choice.length - 1, sel + 1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			selMoved = true;
			sel = Math.max(0, sel - 1);
		} else if (mode === 'clipboard' && e.key === 'Delete' && !query) {
			const r = choice[sel];
			if (!r) return;
			e.preventDefault();
			shell.forgetClip(Number(r.key.slice(5))).then(readClips, () => {});
		} else if (e.key === 'Tab' && query.trim() && mode !== 'clipboard') {
			e.preventDefault();
			send(query);
		} else if (e.key === 'Enter') {
			e.preventDefault();
			const r = choice[sel];
			if (r) act(r);
			else if (query.trim() && mode !== 'clipboard') send(query);
		}
	}

	// ---- Conversation --------------------------------------------------------

	/** Un fichier choisi dans la recherche : son nom dans le champ, sa référence à l'envoi. */
	let primed: { shown: string; ref: string } | null = null;

	/** The replies to passages of this conversation, sent with the next message. */
	const conversationKey = $derived(session.conversation ?? '');
	const replies = $derived(session.replies.filter((r) => r.conversation === conversationKey));
	let selection: ReturnType<typeof SelectionReply> | undefined = $state();
	let replyKey = 0;
	function addReply(p: Passage, reply: string) {
		session.replies = [...session.replies, { ...p, reply, key: Date.now() + replyKey++, conversation: conversationKey }];
		tick().then(() => field?.focus());
	}
	const dropReplies = (keys: number[]) => (session.replies = session.replies.filter((r) => !keys.includes(r.key)));

	async function send(text: string) {
		// A reply still being written next to its passage goes too.
		selection?.commit();
		const quoted = mode === 'chat' ? replies : [];
		let t = text.trim();
		if (primed && primed.shown !== primed.ref) t = t.split(primed.shown).join(primed.ref);
		primed = null;
		if ((!t && quoted.length === 0) || !session.hubio) return;
		const c = parseCommand(t);
		// The chip shows in the conversation and in the search: it goes with
		// the request from both.
		const displayed = mode === 'chat' || mode === 'search';
		mode = 'chat';
		query = '';
		session.draft = '';
		if (c) {
			unknown = c.known ? '' : c.name;
			if (c.known) session.command(c.name);
			// The passages they answered are gone from the conversation.
			if (c.name === 'clear') dropReplies(quoted.map((r) => r.key));
		} else {
			unknown = '';
			// Ce qu'on regardait dans l'app part avec la demande, une fois.
			let joint = '';
			if (displayed) {
				await contextRead;
				if (appContext) joint = contextTag(appContext);
				else if (pageContext) joint = await sharePage(pageContext);
				appContext = null;
				pageContext = null;
			}
			dropReplies(quoted.map((r) => r.key));
			await session.askHere(joint + composeReplies(quoted, encoder(t)), quotedTasks(quoted));
		}
		await tick();
		field?.focus();
	}

	/** Entrée envoie, Maj+Entrée va à la ligne (le menu des mentions passe avant). */
	function chatKey(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.shiftKey || e.defaultPrevented || e.isComposing) return;
		e.preventDefault();
		send(session.draft);
	}

	let input = $state(false);
	let feed: HTMLElement | undefined = $state();
	/** Au-delà de cette distance du bas (pixels), on relit plus haut : la
	 *  réponse qui s'écrit ne fait plus descendre, le bouton rond apparaît. */
	const THRESHOLD = 160;
	/** Ce que la page ouverte contient, proposé en tête après « # » : ses
	 *  docs et fichiers (par leur chemin), ses apps. */
	/** La pastille de ce qu'on regardait dans l'app : un clic la retire. */
	const appChips = $derived.by((): Chip[] => {
		const p = pageContext;
		if (p) {
			const remove = () => (pageContext = null);
			return [
				{
					key: 'web-page',
					label: p.selection ? `“${excerpt(p.selection, 36)}” · ${p.site}` : `${excerpt(p.label, 40)} · ${p.site}`,
					icon: p.selection ? TextQuoteIcon : GlobeIcon,
					title: `Goes with your request (click to leave it out): Hubio can read this page${p.selection ? ' and your selection' : ''}, as text from ${p.site}, if Settings › Safety lets it read untrusted things`,
					onclick: remove,
					removes: true
				}
			];
		}
		const c = appContext?.context;
		if (!appContext || !c) return [];
		const remove = () => (appContext = null);
		if (c.selection)
			return [
				{
					key: 'app-selection',
					label: `“${excerpt(c.selection, 36)}” · ${appContext.name}`,
					icon: TextQuoteIcon,
					title: `Goes with your request (click to leave it out). Your selection${c.title ? ` in ${c.title}` : ''}${c.path ? ` (${c.path})` : ''}: “${excerpt(c.selection, 300)}”${c.truncated ? ' (cut)' : ''}`,
					onclick: remove,
					removes: true
				}
			];
		return [
			{
				key: 'app-doc',
				label: `${c.title ?? c.path ?? appContext.name} · ${appContext.name}`,
				icon: FileTextIcon,
				title: `Goes with your request (click to leave it out): ${c.path ?? c.title ?? appContext.name}`,
				onclick: remove,
				removes: true
			}
		];
	});

	function thingsHere(): Mentionable[] {
		const out: Mentionable[] = [];
		for (const c of session.here?.things ?? []) {
			const both = c.key.indexOf(':');
			const target = c.key.slice(both + 1);
			if (both < 0 || !target || !c.name) continue;
			if (c.objectKind === 'doc' || c.objectKind === 'file') out.push({ tag: 'File', id: target, label: c.name, objectKind: c.objectKind });
			else if (c.objectKind === 'app') out.push({ tag: 'App', id: target, label: c.name, objectKind: 'app' });
		}
		return out;
	}

	let far = $state(false);
	function measure() {
		if (feed) far = feed.scrollHeight - feed.scrollTop - feed.clientHeight > THRESHOLD;
	}
	function atBottom() {
		if (!feed) return;
		feed.scrollTop = feed.scrollHeight;
		far = false;
	}
	const last = $derived.by(() => {
		const e = session.exchanges.at(-1);
		const lists = Math.max(0, ...(e?.lists.map((l) => l.list.updated) ?? []));
		return e ? `${e.reply.length}:${e.working}:${e.activity ?? ''}:${lists}` : '';
	});
	/** The reply Hubio is on, and where it is in its task list. */
	const current = $derived(session.exchanges.findLast((e) => e.task.state === 'running' && !e.queued) ?? running);
	const working = $derived(current?.task.state === 'running');
	const work = $derived(current && currentWork(current.lists));
	let seen = -1;
	let previousMode = '';
	let previousConv = '';
	let feedShown = false;
	$effect(() => {
		void last;
		// Opened again: the feed is new, it starts at the last message.
		const open = !!session.modal;
		const toNumber = session.exchanges.length;
		const conv = session.conversation ?? '';
		const newItem = toNumber !== seen || mode !== previousMode || conv !== previousConv || !feedShown;
		seen = toNumber;
		previousMode = mode;
		previousConv = conv;
		feedShown = open;
		const requested = session.requestedExchange;
		const watch = newItem || !untrack(() => far);
		const settle = () => {
			// Opened for one request (the bell, Pulse): its end, where its buttons are.
			const asked = requested === null ? null : feed?.querySelector(`[data-exchange="${requested}"]`);
			if (feed && asked) {
				feed.scrollTop += asked.getBoundingClientRect().bottom - feed.getBoundingClientRect().top - feed.clientHeight * 0.7;
				measure();
			} else if (watch) atBottom();
			else measure();
			return !!asked;
		};
		setTimeout(settle, 0);
		// Formulas and chips take their real height a little later; not if the
		// user has scrolled up meanwhile.
		setTimeout(() => {
			// Not there yet (its hub is opening): kept for when it is.
			if ((newItem || requested !== null || !untrack(() => far)) && settle()) session.requestedExchange = null;
		}, 150);
	});

	// ---- Threads -------------------------------------------------------------

	// The list itself (groups, short titles, status lines): ../threads/ThreadList.
	const threadList = $derived(session.threads.filter((t) => t.follows === undefined));
	const hubHere = $derived(session.here?.hub);
	const openTask = $derived(session.tasks.find((t) => t.id === thread));
	const hubLabel = (id?: string) => hubList.find((h) => h.id === id)?.name;

	// ---- La taille du modal en conversation ---------------------------------
	// En conversation, le modal prend presque toute la largeur. On le règle à la
	// souris : une poignée à chaque bord (il peut être décentré), une entre les
	// deux chats. Le cœur garde le choix (interface.modal) : les marges en
	// millièmes de l'écran, la carte du thread en pixels. Double-clic sur un
	// bord : la taille par défaut.

	const DEFAULT: ModalLayout = { left: 40, right: 40, thread: 450 };
	/** Largeur minimale du modal en conversation, et marge minimale à un bord. */
	const MIN = 760;
	const EDGE = 8;
	let screenWidth = $state(typeof window === 'undefined' ? 1280 : window.innerWidth);
	let left = $state(DEFAULT.left);
	let right = $state(DEFAULT.right);
	let width = $state(DEFAULT.thread);
	onMount(() => {
		core.getSettings().then(
			(s) => {
				const m = s.interface?.modal;
				if (!m) return;
				left = m.left;
				right = m.right;
				width = Math.max(300, m.thread);
			},
			() => {}
		);
	});
	/** Les marges en pixels, tenues dans l'écran quelle que soit sa taille. */
	const margins = $derived.by(() => {
		let l = Math.max(EDGE, (left * screenWidth) / 1000);
		let r = Math.max(EDGE, (right * screenWidth) / 1000);
		const excess = MIN - (screenWidth - l - r);
		if (excess > 0) {
			// Trop étroit : on rend la place aux deux bords à parts égales.
			const taken = Math.min(excess, l - EDGE + (r - EDGE));
			const part = l - EDGE + (r - EDGE) || 1;
			l -= (taken * (l - EDGE)) / part;
			r -= (taken * (r - EDGE)) / part;
		}
		return { l: Math.round(l), r: Math.round(r) };
	});
	function saveDraft() {
		core.setInterface({ modal: { left: left, right: right, thread: width } }).catch(() => {
			// Le cœur ne répond pas : la taille vaut pour la session.
		});
	}

	let duo: HTMLElement | undefined = $state();
	let dragged = $state(false);
	/** Arrête un glisser en cours (relâché, annulé ou modal fermé). */
	let stopDragging = () => {};
	/** Suit la souris depuis `e` : `moves` reçoit le déplacement en x. */
	function dragPanel(e: PointerEvent, moves: (dx: number) => void) {
		e.preventDefault();
		stopDragging();
		const x0 = e.clientX;
		dragged = true;
		const follow = (m: PointerEvent) => moves(m.clientX - x0);
		const release = () => {
			stopDragging();
			saveDraft();
		};
		stopDragging = () => {
			dragged = false;
			window.removeEventListener('pointermove', follow);
			window.removeEventListener('pointerup', release);
			window.removeEventListener('pointercancel', release);
			stopDragging = () => {};
		};
		window.addEventListener('pointermove', follow);
		window.addEventListener('pointerup', release);
		window.addEventListener('pointercancel', release);
	}
	/** La poignée entre les deux chats : la largeur de la carte du thread. */
	function dragHandle(e: PointerEvent) {
		const depart = width;
		const max = (duo?.clientWidth ?? 1200) - 420;
		dragPanel(e, (dx) => (width = Math.round(Math.min(max, Math.max(300, depart - dx)))));
	}
	/** Une poignée au bord : déplace ce bord, l'autre ne bouge pas. */
	function dragEdge(side: 'left' | 'right', e: PointerEvent) {
		const { l, r } = margins;
		const inThousands = (px: number) => Math.round((px * 1000) / screenWidth);
		dragPanel(e, (dx) => {
			if (side === 'left') left = inThousands(Math.min(screenWidth - r - MIN, Math.max(EDGE, l + dx)));
			else right = inThousands(Math.min(screenWidth - l - MIN, Math.max(EDGE, r - dx)));
		});
	}
	function defaultSize() {
		left = DEFAULT.left;
		right = DEFAULT.right;
		saveDraft();
	}

	/** One bar of its own, without the threads. */
	const narrow = $derived(mode === 'web' || mode === 'clipboard');
	const large = $derived(mode === 'chat' || (mode === 'search' && thread !== null));
</script>

<svelte:window onkeydown={onGlobalKey} bind:innerWidth={screenWidth} />

{#if session.modal}
	<div class={['scrim hb-scrim-in', over.active && 'clear', drag.item && 'dragging']} role="presentation" onclick={() => session.closeModal()}></div>
	<div class={['duo hb-rise-in', drag.item && 'dragging', large && 'large', dragged && 'dragged', openTask && !narrow && 'pair', narrow && 'web']} bind:this={duo} {@attach over.place} role="dialog" aria-label="Hubio"
		style:left={large ? `${margins.l}px` : null}
		style:right={large ? `${margins.r}px` : null}
	>
		{#if large}
			<div class="edge left" role="separator" aria-orientation="vertical" aria-label="Resize from the left" title="Drag to resize · double-click to reset" onpointerdown={(e) => dragEdge('left', e)} ondblclick={defaultSize}><span></span></div>
			<div class="edge right" role="separator" aria-orientation="vertical" aria-label="Resize from the right" title="Drag to resize · double-click to reset" onpointerdown={(e) => dragEdge('right', e)} ondblclick={defaultSize}><span></span></div>
		{/if}
		<section class="modal" data-over>
			{#if mode === 'chat'}
				<header class="header">
					<HubioMark size="sm" />
					<span class="name">Hubio</span>
					{#if session.here?.hub}
						<!-- Une conversation par hub (décision 47) : celle du hub, ou Hubio Omniscient. -->
						<span class="switch" role="tablist" aria-label="Conversation">
							<button role="tab" aria-selected={!session.omniscient} class={[!session.omniscient && 'on']} onclick={() => switchConversation(false)}>{session.here.name}</button>
							<button role="tab" aria-selected={session.omniscient} class={[session.omniscient && 'on']} onclick={() => switchConversation(true)}>Omniscient</button>
						</span>
						<span class="hb-kbd" title="Switch conversation">Super J</span>
					{/if}
					<span class="flex-1"></span>
					<button class="hb-btn quiet small" onclick={() => ((mode = 'search'), tick().then(() => field?.focus()))} title="Search hubs, apps and docs">
						<SearchIcon class="size-3.5" color={ink.muted} data-n={n()} /> Search
					</button>
					{#if session.model}<button type="button" class="model" title="Settings › Models" onclick={() => session.openSettings('models')}>{session.model}</button>{/if}
					<span class="hb-kbd">Esc</span>
				</header>
				<div class="body">
					<div class={['feed hb-chat-feed', (appChips.length > 0 || (!session.omniscient && (session.here?.chips.length ?? 0) > 0)) && 'with-chips']} data-feed bind:this={feed} onscroll={measure} onloadcapture={() => !far && atBottom()}>
						{#if unknown}<p class="empty">Unknown command: /{unknown}. Type “/” to see the ones that exist.</p>{/if}
						{#if session.exchanges.length === 0 && session.needsModel}
							<ModelSetup />
						{:else if session.exchanges.length === 0}
							<p class="empty">
								{#if session.conversation}
									This is your conversation with Hubio in “{session.here?.name}”: it only remembers what was said here.
								{:else}
									This is Hubio Omniscient, your conversation outside any hub. Ask it anything.
								{/if}
							</p>
						{/if}
						{#each session.exchanges as ex, i (ex.task.id)}
							<ExchangeView
								{ex}
								last={i === session.exchanges.length - 1}
								waiting={session.waitingTasks}
								approvals={session.pending}
								agentName={session.name}
								onthread={(id) => (thread = id)}
								onresolve={session.resolveRequest}
								onstop={session.stop}
								onretry={i === session.exchanges.length - 1 ? (t) => session.askHere(t) : undefined}
							/>
						{/each}
						{#key conversationKey}
							<SelectionReply bind:this={selection} {feed} onreply={addReply} />
						{/key}
					</div>
					<ContextChips chips={[...appChips, ...(session.omniscient ? [] : (session.here?.chips ?? []))]} status={far ? feedStatus : undefined} />
					{#snippet feedStatus()}
						<FeedStatus {work} {working} ondown={atBottom} onlist={(id) => showList(feed, id)} />
					{/snippet}
				</div>
				<form
					class={['hb-float-input hb-chat-field', input && 'focus', replies.length > 0 && 'has-replies']}
					onsubmit={(e) => {
						e.preventDefault();
						send(session.draft);
					}}
				>
					<ReplyChips {replies} onremove={(key) => dropReplies([key])} />
					<textarea
						bind:this={field}
						use:mentions={{ extra: thingsHere }}
						use:autogrow={{ value: session.draft }}
						rows="1"
						bind:value={session.draft}
						placeholder={!session.hubio
							? 'The native agent is not installed'
							: session.conversation
								? `Ask Hubio about ${session.here?.name ?? 'this hub'}…`
								: 'Ask Hubio Omniscient…'}
						aria-label="Message for Hubio"
						autocomplete="off"
						disabled={!session.hubio}
						onkeydown={chatKey}
						onfocus={() => (input = true)}
						onblur={() => (input = false)}
					></textarea>
					{#if running && !session.draft.trim() && replies.length === 0}
						<button type="button" class="send" aria-label="Stop the reply" title="Stop the reply" onclick={() => session.stop(running.task.id)}>
							<SquareIcon class="size-3.5" color={ink.onLight} fill={ink.onLight} data-n={n()} />
						</button>
					{:else}
						<button type="submit" class="send" disabled={!session.hubio || (!session.draft.trim() && replies.length === 0)} aria-label="Send">
							<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} data-n={n()} />
						</button>
					{/if}
				</form>
			{:else}
				<div class="list">
					{#each choice as r, i (r.key)}
						{@const group = groups.find((g) => g.results[0] === r)}
						{@const [before, found, after] = splitObjects(r.title, query)}
						{#if group}
							<p class={['group', group.here && 'here']}>{group.title}</p>
						{/if}
						<button
							class={['result', i === sel && 'chosen', r.kind === 'answer' && 'answer']}
							onclick={() => !drag.justEnded() && act(r)}
							onmousedown={(e) => r.member && drag.press(e, { member: r.member, label: r.title })}
							onpointermove={() => ((sel = i), (selMoved = true))}
						>
							<span class="icon">
								{#if r.kind === 'ask' || r.kind === 'conversation'}
									<HubioMark />
								{:else if r.swatch}
									<span class="swatch" style:background={r.swatch}></span>
								{:else if r.kind === 'answer'}
									<EqualIcon class="size-4" color={ink.accent} data-n={n()} />
								{:else if r.kind === 'agenda'}
									<BellIcon class="size-4" color={ink.accent} data-n={n()} />
								{:else if r.kind === 'timer'}
									<TimerIcon class="size-4" color={ink.accent} data-n={n()} />
								{:else if r.kind === 'planned'}
									<CalendarIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else if r.kind === 'note'}
									<NotebookPenIcon class="size-4" color={ink.accent} data-n={n()} />
								{:else if r.kind === 'emoji'}
									<span class="emoji">{r.id}</span>
								{:else if r.kind === 'clip'}
									<ClipboardIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else if r.kind === 'hub'}
									<HubIcon id={r.id ?? ''} name={r.title} size="sm" />
								{:else if r.kind === 'app'}
									<AppIcon id={r.id ?? ''} kind="app" size="sm" />
								{:else if r.kind === 'thread' || r.kind === 'agent'}
									<AppIcon id={r.id ?? ''} kind="agent" size="sm" />
								{:else if r.kind === 'doc' || r.kind === 'file'}
									<FileIcon entry={entryOf(r.member?.target ?? (r.id ?? r.title).replace(/^(doc|file):/, ''))} thumb={48} />
								{:else if r.kind === 'web'}
									<GlobeIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else}
									{@const Icon = commandIcon(r.id ?? '')}
									<Icon class="size-4" color={ink.muted} data-n={n()} />
								{/if}
							</span>
							<span class="title">{before}<mark>{found}</mark>{after}</span>
							{#if r.here}<span class="here-tag">you are here</span>{/if}
							{#if r.sub}<span class="sub">{r.sub}</span>{/if}
							{#if r.pending}<span class="hb-chip warn">{r.pending} to approve</span>{/if}
							<span class="what">
								{#if r.kind === 'ask'}{#if i !== sel}<span class="hb-kbd">Tab</span>{/if}{:else if copied === r.key}Copied{:else}{r.what}{/if}
								{#if i === sel}<CornerDownLeftIcon class="size-3.5" color={ink.muted} data-n={n()} />{/if}
							</span>
						</button>
					{:else}
						{#if mode === 'web'}
							<p class="empty">Search the Web with {ENGINES[engine].name}, or type an address. The page opens over what you were doing.</p>
						{:else if mode === 'clipboard'}
							<p class="empty">
								{#if !clipsOn}Hubio doesn't keep what you copy: turn it on in Settings › Interface.
								{:else if query.trim()}Nothing you copied says that, and no emoji either.
								{:else}What you copy shows here, to paste again; type to find an emoji. What you copied stays in memory, and goes when Hubio stops.{/if}
							</p>
						{:else}
							<p class="empty">Type to search your hubs, apps and docs, or to ask Hubio.</p>
						{/if}
					{/each}
				</div>
				{#if mode === 'search' && appChips.length > 0}
					<div class="looking">
						<ContextChips chips={appChips} />
					</div>
				{/if}
				<form class={['hb-float-input', input && 'focus']} onsubmit={(e) => e.preventDefault()}>
					{#if mode === 'web'}
						<span class="globe"><GlobeIcon class="size-4" color={ink.muted} data-n={n()} /></span>
					{:else if mode === 'clipboard'}
						<span class="globe"><ClipboardIcon class="size-4" color={ink.muted} data-n={n()} /></span>
					{:else}
						<HubioMark />
					{/if}
					<input
						bind:this={field}
						bind:value={query}
						placeholder={mode === 'clipboard' ? 'Search what you copied, or an emoji…' : mode === 'web' ? 'Search the Web or type an address…' : 'Ask Hubio, or search hubs, apps, docs…'}
						aria-label={mode === 'clipboard' ? 'Search what you copied, or an emoji' : mode === 'web' ? 'Search the Web' : 'Ask Hubio or search'}
						autocomplete="off"
						onkeydown={onSearchKey}
						onfocus={() => (input = true)}
						onblur={() => (input = false)}
					/>
					<span class="hb-kbd">Esc</span>
				</form>
			{/if}
		</section>

		{#if narrow}
			<!-- Chercher sur le Web : une barre seule, sans la carte des threads. -->
		{:else if openTask}
			<div class="handle" role="separator" aria-orientation="vertical" aria-label="Resize" onpointerdown={dragHandle}><span></span></div>
			<section data-over class="card chat" style:width="{width}px">
				<ThreadDetail
					embedded
					task={openTask}
					pending={session.pending}
					agentName={session.name}
					onclose={() => (thread = null)}
					onback={() => (thread = null)}
					onchange={() => session.refresh()}
					onopen={(id) => (thread = id)}
				/>
			</section>
		{:else}
			<section data-over class="card" aria-label="Threads">
				<header class="card-header">
					<MessagesSquareIcon class="size-3.5" color={ink.muted} data-n={n()} />
					<span class="name">Threads</span>
					<span class="count">{threadList.length}</span>
				</header>
				<div class="threads">
					<ThreadList
						threads={threadList}
						tasks={session.tasks}
						pending={session.pending}
						hubName={hubLabel}
						here={hubHere}
						hereName={session.here?.name}
						doneShown={8}
						onopen={(id) => (thread = id)}
					/>
					{#if threadList.length === 0}
						<p class="empty">No threads yet. Ask Hubio for something and its threads show up here.</p>
					{/if}
				</div>
			</section>
		{/if}
	</div>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 84;
		background: var(--hb-scrim);
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	/* The shell darkens everything around instead. */
	.scrim.clear {
		background: transparent;
	}
	/* A result dragged into a hub: Hubio steps aside, the hub shows. */
	.scrim.dragging {
		opacity: 0;
	}
	.duo.dragging {
		opacity: 0.1;
		pointer-events: none;
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	/* Le modal et la carte des threads : un groupe centré, posé sur son bas
	   (la recherche grandit vers le haut) ; en conversation, presque toute la
	   hauteur. Centré par les marges, pas par un transform (l'entrée en anime un). */
	.duo {
		position: fixed;
		z-index: 85;
		left: 0;
		right: 0;
		bottom: 9rem;
		box-sizing: border-box;
		width: min(70rem, calc(100vw - 3rem));
		max-height: calc(100vh - 12rem);
		margin: 0 auto;
		display: flex;
		align-items: stretch;
		gap: 0.875rem;
		color: var(--hb-text);
	}
	/* En conversation : les bords viennent des marges choisies (style en ligne). */
	.duo.large {
		top: 4rem;
		bottom: 3.5rem;
		max-height: none;
		width: auto;
		margin: 0;
	}
	/* Chercher sur le Web : une barre étroite, comme une barre d'adresse. */
	.duo.web {
		width: min(44rem, calc(100vw - 3rem));
	}
	.result.answer .title {
		font-size: 1.25rem;
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	.emoji {
		font-size: 1.125rem;
		line-height: 1;
	}
	.swatch {
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.375rem;
		border: 1px solid var(--hb-line-strong);
	}
	.globe {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
	}
	.duo.dragged {
		cursor: col-resize;
		user-select: none;
	}
	.modal,
	.card {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: 1.25rem;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-panel);
		box-shadow: 0 2.5rem 5.5rem var(--hb-shadow);
		overflow: hidden;
	}
	.modal {
		flex: 1;
		min-width: 0;
	}
	.card {
		flex: none;
		width: 20.5rem;
	}
	.card.chat {
		min-width: 18.75rem;
		max-width: calc(100% - 27rem);
	}
	/* Les poignées des bords, à cheval sur le bord du modal. */
	.edge {
		position: absolute;
		top: 0;
		bottom: 0;
		z-index: 1;
		width: 1rem;
		display: grid;
		place-items: center;
		cursor: col-resize;
	}
	.edge.left {
		left: -1rem;
	}
	.edge.right {
		right: -1rem;
	}
	.edge span {
		width: 0.25rem;
		height: 2.75rem;
		border-radius: 0.125rem;
		background: var(--hb-line-strong);
		opacity: 0.55;
	}
	.edge:hover span,
	.dragged .edge span {
		opacity: 1;
		background: var(--hb-accent);
		box-shadow: 0 0 0 0.25rem var(--hb-accent-soft);
	}
	/* La poignée : on la tient et on glisse pour partager la largeur. */
	.duo.pair {
		gap: 0;
	}
	.handle {
		flex: none;
		width: 1rem;
		display: grid;
		place-items: center;
		cursor: col-resize;
	}
	.handle span {
		width: 0.25rem;
		height: 2.75rem;
		border-radius: 0.125rem;
		background: var(--hb-line-strong);
	}
	.handle:hover span,
	.dragged .handle span {
		background: var(--hb-accent);
		box-shadow: 0 0 0 0.25rem var(--hb-accent-soft);
	}

	/* ---- Conversation ---- */
	.header,
	.card-header {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.card-header {
		border-bottom: 0;
		padding-bottom: 0.25rem;
	}
	.name {
		font-weight: 600;
		color: var(--hb-text);
	}
	.switch {
		display: inline-flex;
		padding: 2px;
		margin-left: 4px;
		border-radius: 9px;
		background: var(--hb-surface);
	}
	.switch button {
		max-width: 180px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		padding: 2px 10px;
		border-radius: 7px;
		font-size: 12.5px;
		color: var(--hb-text-2);
	}
	.switch button.on {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}
	.count {
		color: var(--hb-text-3);
	}
	.small {
		height: 1.625rem;
		padding: 0 0.5rem;
		gap: 0.375rem;
		font-size: var(--hb-text-xs);
	}
	.model {
		max-width: 12rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		padding: 0.1875rem 0.5rem;
		border-radius: var(--hb-radius-sm);
		background: var(--hb-surface);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		text-decoration: none;
		border: 0;
		cursor: pointer;
	}
	.body {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: 1 1 auto;
		min-height: 0;
	}
	.feed {
		/* The reply field of a selected passage is placed in it. */
		position: relative;
		flex: 1 1 auto;
		display: flex;
		flex-direction: column;
		gap: 1.75rem;
		min-height: 0;
		overflow-y: auto;
		/* Colonne de lecture centrée (.hb-chat-fil du thème). */
		padding: 1.125rem max(1.375rem, calc((100% - var(--hb-chat-col)) / 2)) 2.125rem;
	}
	.feed > :global(*) {
		flex: none;
	}
	/* What goes with a question asked from the search. */
	.looking {
		position: relative;
		flex: none;
		height: 2.75rem;
	}
	.feed.with-chips {
		padding-bottom: 3.75rem;
	}
	.empty {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}

	/* ---- Recherche ---- */
	.list {
		flex: 1 1 auto;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		padding: 0.5rem;
	}
	.list .empty {
		padding: 1rem 0.75rem;
	}
	.group {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		padding: 0.625rem 0.625rem 0.3125rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		letter-spacing: 0.02em;
		color: var(--hb-text-3);
	}
	.group.here {
		color: var(--hb-accent);
	}
	.result {
		display: flex;
		align-items: center;
		gap: 0.6875rem;
		flex: none;
		height: 2.75rem;
		padding: 0 0.625rem;
		border-radius: 0.6875rem;
		text-align: left;
		color: var(--hb-text-2);
		cursor: pointer;
	}
	.result.chosen {
		background: var(--hb-surface-hover);
	}
	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
	}
	.title {
		flex: none;
		max-width: 50%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-md);
		font-weight: 500;
		color: var(--hb-text);
	}
	.title mark {
		background: none;
		color: var(--hb-accent);
		font-weight: 600;
	}
	.here-tag {
		flex: none;
		padding: 0.0625rem 0.4375rem;
		border-radius: 0.375rem;
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
		font-size: 0.6875rem;
	}
	.sub {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.what {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		flex: none;
		margin-left: auto;
		padding-left: 0.5rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.chosen .what {
		color: var(--hb-text-2);
	}

	/* ---- Threads ---- */
	.threads {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 0 0.5rem 0.75rem;
	}
	.threads .empty {
		padding: 0.75rem 0.5rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>
