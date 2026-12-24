// Ce qui reste le même d'une page à l'autre : l'état de la barre système
// (heure, machine, agents au travail, accords attendus) et la conversation
// avec Hubio, l'agent natif.
//
// Le layout survit aux changements de page (routeur par fragment), les pages
// non. Tout ce qui doit être continu sur tout l'OS vit donc ici, lu par le
// layout (la barre du haut, montée une seule fois) et par les pages (la
// conversation : dans l'accueil, dépliée au-dessus de la barre d'intention
// ailleurs). Un seul sondage du cœur, tenu par le layout (`watch`).

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import type { QuotedReply } from './quotes.js';
import { core, isConnected, type Component, type PendingRequest, type Resolution, type Settings, type Task } from './core.js';
import type { Question } from './agent-events.js';
import { applyEvent, newThread, type Thread } from './agent-events.js';
import { shell, type SystemInfo } from './shell.js';
import { memo } from './memo.js';
import { hubs } from './hubs.js';
import type { Here } from './here.js';
import { breadcrumb } from './breadcrumb.svelte.js';
import { activity, steps } from './activity.js';
import { root, fold, turns } from './threads.js';
import type { Exchange } from './exchange.js';
import { listsByTask } from './todo-lists.js';

/** Les échanges avec Hubio gardés sous la main (l'accueil n'en montre que les derniers). */
const MAX_EXCHANGES = 20;

const liveList = (t: Task) => t.state === 'running' || t.state === 'suspended';

/** What an agent does in order: the turns of one thread, the requests of
 *  one conversation. Two lanes move side by side (hubio-agent, serve_many). */
const lane = (t: Task) => (t.parent !== undefined ? `t${t.follows ?? t.id}` : `c${t.conversation ?? ''}`);

/**
 * Une demande en file d'attente : un agent mène les demandes d'une même
 * conversation (ou d'un même thread) une à la fois, dans l'ordre. Tant qu'une
 * plus ancienne est en cours, celle-ci n'a pas commencé. Une tâche qui attend
 * quelqu'un (accord, réponse à une question, budget) ne retient pas la file.
 */
export function enFile(tasks: Task[], t: Task): boolean {
	return (
		t.state === 'running' &&
		tasks.some((o) => o.id < t.id && o.agent === t.agent && o.state === 'running' && lane(o) === lane(t))
	);
}

/** The text of a reply still being written, without the tag it is in the
 *  middle of: a chip appears whole or not at all. */
export function settled(text: string): string {
	const cut = text.search(/<(Hub|App|Thread|Agent|File|Item)\b(?:[^>]*$|[^>]*[^/]>(?:(?!<\/\1>)[\s\S])*$)/);
	if (cut >= 0) return text.slice(0, cut);
	// Maybe a tag: "<", "<Th"…
	return text.replace(/<\/?[A-Za-z]{0,6}$/, '');
}

function lastReply(feed?: Thread): string {
	if (!feed) return '';
	for (let i = feed.items.length - 1; i >= 0; i--) {
		const item = feed.items[i];
		if (item.item === 'message' && feed.messages[item.id]?.role === 'assistant') {
			return feed.messages[item.id].text;
		}
	}
	return '';
}

/** La boucle a résumé la conversation pendant cette demande. */
function summarized(feed?: Thread): boolean {
	return !!feed?.items.some(
		(i) =>
			i.item === 'event' &&
			i.event.type === 'custom' &&
			i.event.name === 'context_compacted' &&
			(i.event.value as { ok?: boolean })?.ok === true
	);
}

/** Les vues du modal de Hubio : chercher partout (Super+K), la conversation
 *  (Super+J), chercher sur le Web (Super+T), what was copied (Super+V). */
export type ModalView = 'search' | 'chat' | 'web' | 'clipboard';

class Session {
	now = $state(new Date());
	system: SystemInfo | null = $state(memo.system);
	components: Component[] = $state(memo.components);
	tasks: Task[] = $state(memo.tasks);
	pending: PendingRequest[] = $state(memo.pending);
	/** Le fil lu de chaque demande à Hubio (ses réponses, ce qu'il fait). */
	feeds: Record<number, Thread> = $state({});
	/** La conversation dépliée au-dessus de la barre d'intention (hors de l'accueil). */
	isOpen = $state(false);
	/** The replies being written right now, by task (`wait_changes`). */
	texts: Record<number, string> = $state({});
	error = $state('');
	/** Jusqu'à quelle tâche chaque conversation a été effacée (« /clear ») :
	 *  clé vide pour Hubio Omniscient (hors hub), sinon l'identifiant du hub.
	 *  Gardé par le cœur. */
	marks: Record<string, number> = $state({});
	/** Dans un hub, on a basculé sur Hubio Omniscient (la conversation hors
	 *  de tout hub) au lieu de celle du hub (décision 47). */
	omniscient = $state(false);
	/** The modal opens on Hubio Omniscient, even from a hub. */
	requestedOmniscient = false;
	/** The request to show when the conversation opens, not its end. */
	requestedExchange: number | null = $state(null);
	/** Le texte en cours de saisie pour Hubio : le même dans tous ses champs. */
	draft = $state('');
	/** The replies to selected passages, waiting to go out with the next
	 *  message of their conversation (#lib/quotes.ts). */
	replies: QuotedReply[] = $state([]);
	/** La boîte du contenu de la page (en pixels), où se centre la barre flottante. */
	center: { x: number; width: number } | null = $state(null);
	/** Met le curseur dans le champ de la conversation (posé par elle quand elle est montée). */
	focus: () => void = () => {};

	/** Hubio (chat, recherche, threads) ouvert par-dessus tout : Super+K
	 *  (chercher partout), Super+J (parler à Hubio), Super+T (le Web). */
	modal = $state(false);
	/** La vue sur laquelle ouvrir le modal (lue puis remise à null par lui) ;
	 *  null : la recherche, ou la conversation si Hubio y travaille. */
	requestedView: ModalView | null = null;
	/** The text to put in the modal's field when it opens (read then reset
	 *  to null by it): what was typed in Go anywhere. */
	pendingAskText: string | null = null;
	/** What a name in it stands for: sent instead (a file whose name is not
	 *  the user's never enters their request). */
	pendingAskRef: { shown: string; ref: string } | null = null;
	/** Ce que la page à l'écran donne comme contexte à Hubio (#lib/ici) ;
	 *  null sur une page sans contexte (Home, galeries…). */
	here: Here | null = $state(null);
	/** Ouvre Hubio par-dessus tout : les raccourcis, les boutons de la barre. */
	/** The page of Settings the modal took the place of: Super+V goes back to it. */
	cameFromSettings: { section: string; cell: string } | null = null;
	openModal = (view?: ModalView) => {
		// Not under a menu of the bar.
		breadcrumb.pass();
		if (this.settingsModal) {
			this.relay = true;
			this.cameFromSettings = { section: this.settingsModal.section, cell: this.settingsModal.cell };
			this.settingsModal = null;
		} else this.cameFromSettings = null;
		this.requestedView = view ?? null;
		this.modal = true;
	};
	/** Le thread à ouvrir dans la carte de droite du modal (lu puis remis à null). */
	requestedThread: number | null = $state(null);
	/** Ouvre le modal sur le chat d'un thread, ou sur la liste des threads. */
	openThread = (id?: number) => {
		this.requestedThread = id ?? null;
		this.openModal();
	};
	closeModal = () => {
		this.modal = false;
	};
	/** Ferme le modal sans revenir à l'app derrière : on part ailleurs
	 *  (un lien, une pastille, un onglet du hub). */
	closeWithoutReturn = () => {
		this.noReturn = true;
		this.modal = false;
	};
	/** Les réglages ouverts (modal) par-dessus tout (Super+S, la roue crantée, un lien
	 *  #/settings?section=…) : la section et la case visées, ou null. Un
	 *  compteur recrée la page à chaque ouverture (elle lit sa section au montage). */
	settingsModal: { section: string; cell: string; n: number } | null = $state(null);
	/** Vrai pendant qu'un modal se ferme pour laisser place à l'autre. */
	relay = false;
	openSettings = (section = '', cell = '') => {
		if (this.modal) {
			this.relay = true;
			this.modal = false;
		}
		this.settingsModal = { section, cell, n: (this.settingsModal?.n ?? 0) + 1 };
	};
	closeSettings = () => {
		this.settingsModal = null;
	};
	/** A page put an app in front while the modal is open: the modal shows
	 *  over it (set by the modal). True if it was behind. */
	overAgain: () => Promise<boolean> = async () => false;
	/** Lu (puis remis à faux) par le modal à sa fermeture. */
	noReturn = false;
	/** Quand le modal s'est fermé pour la dernière fois (ms) : la page
	 *  ne doit pas croire qu'on a quitté l'app derrière. */
	modalClosed = 0;
	/** Vrai si le modal est ouvert ou vient de se fermer (l'app revient). */
	modalRecent = () => this.modal || Date.now() - this.modalClosed < 2000 || breadcrumb.recent();
	/** Une demande à Hubio dans le contexte de la page (le hub ouvert), sinon hors de tout hub. */
	askHere = async (text: string, quotes: number[] = []) => {
		const hub = this.conversation;
		if (!hub) return this.ask(text, quotes);
		if (!this.hubio) return;
		try {
			await hubs.ask(hub, this.hubio.id, text, quotes);
			await this.refresh();
		} catch (e) {
			this.error = (e as Error).message;
		}
	};

	/** L'agent natif : l'orchestrateur, celui qui peut déléguer. Un agent
	 *  connecté peut aussi en avoir le droit, sans être Hubio. */
	hubio = $derived(
		this.components.find(
			(c) => c.kind === 'agent' && !isConnected(c.id) && c.capabilities.includes('task:*:delegate')
		)
	);
	/** Les threads : tout ce qui n'est pas une demande directe à Hubio. Les
	 *  messages écrits dans un thread (ses suites) en font partie. */
	threads = $derived(
		fold(this.tasks)
			// Hubio qui arrange le Home de lui-même : pas un thread.
			.filter((t) => !t.purpose)
			.filter((t) => !this.hubio || t.agent !== this.hubio.id || t.parent !== undefined)
	);
	running = $derived(this.threads.filter(liveList));
	/** Les tâches qui attendent un accord (et le thread d'une suite qui attend). */
	waitingQuestions: { q: Question; t: Task }[] = $derived(
		this.tasks
			.filter((t) => t.state === 'suspended')
			.flatMap((t) => (t.questions ?? []).filter((q) => q.choice === undefined).map((q) => ({ q, t })))
	);
	waitingTasks = $derived(
		new Set(
			this.pending.flatMap((p) => {
				const t = this.tasks.find((x) => x.id === p.task);
				return t ? [p.task, root(t)] : [p.task];
			})
		)
	);

	/** La conversation avec Hubio qu'on regarde : celle du hub de la page,
	 *  sinon (ou si l'on a basculé) celle de Hubio Omniscient, hors de tout
	 *  hub. Une par hub (décision 47). */
	conversation: string | undefined = $derived(this.omniscient ? undefined : (this.here?.hub ?? undefined));
	requests = $derived(
		this.tasks
			.filter((t) => this.hubio && t.agent === this.hubio.id && t.parent === undefined)
			.filter((t) => (t.conversation ?? undefined) === this.conversation)
			.filter((t) => t.id > (this.marks[this.conversation ?? ''] ?? 0))
			.sort((a, b) => a.id - b.id)
			.slice(-MAX_EXCHANGES)
	);
	/** Un réveil où Hubio a choisi de se taire n'est plus montré une fois fini. */
	#shown = $derived(this.requests.filter((t) => !(t.silent && !liveList(t))));
	#lists = $derived(listsByTask(this.#shown));
	exchanges: Exchange[] = $derived(
		this.#shown
			.map((t) => ({
				task: t,
				reply: this.#text(t),
				writing: !!this.texts[t.id],
				working: liveList(t),
				activity: liveList(t) ? activity(this.feeds[t.id]) : undefined,
				steps: steps(this.feeds[t.id], this.name, liveList(t), this.hubName),
				lists: this.#lists.get(t.id) ?? [],
				since: this.feeds[t.id]?.since,
				model: this.feeds[t.id]?.model,
				error: this.feeds[t.id]?.error,
				compacted: summarized(this.feeds[t.id]),
				queued: enFile(this.tasks, t),
				threads: fold(this.tasks).filter((c) => c.parent === t.id),
				wake: t.wake ? this.tasks.filter((c) => t.wake!.threads.includes(c.id)) : undefined,
				sent: this.tasks.filter((c) => c.message?.from_task === t.id)
			}))
	);

	/** What a task says: the text it is writing, else its last message. */
	#text(t: Task): string {
		// Even once the task is done: the list says so before its messages are
		// read, and `#follow` drops the text only after both.
		const writing = settled(this.texts[t.id] ?? '');
		const said = writing || lastReply(this.feeds[t.id]);
		return t.taken_back ? `${said}\n\n${t.taken_back}` : said;
	}

	/** Les réglages des modèles (où Hubio réfléchit), relus avec l'état de la machine. */
	settings: Settings | null = $state(null);
	/**
	 * Le modèle utilisé en ce moment, pour l'indicateur du champ de saisie :
	 * celui qui a écrit la dernière réponse de la conversation, sinon celui
	 * que les réglages désignent.
	 */
	model = $derived.by(() => {
		for (let i = this.requests.length - 1; i >= 0; i--) {
			const m = this.feeds[this.requests[i].id]?.model;
			if (m) return m.location === 'cloud' ? `${m.model} · cloud` : m.model;
		}
		const r = this.settings;
		if (!r) return '';
		if (r.models.prefer === 'cloud' && r.cloud?.ready && r.cloud.model) return `${r.cloud.model} · cloud`;
		return r.models.local ? 'Local model' : '';
	});

	/** Nothing to think with: no key given, no local model. */
	needsModel = $derived(!!this.settings?.cloud && !this.settings.cloud.key_set && !this.settings.models.local);

	/** The hubs' names, by identifier (reread with the state of the machine). */
	hubNames: Record<string, string> = $state({});
	/** The name of a conversation with Hubio: its hub's, or Hubio Omniscient. */
	hubName = (id?: string) => (id === undefined ? 'Hubio Omniscient' : (this.hubNames[id] ?? id));
	/** Shows a conversation with Hubio: goes to its hub, the modal stays open. */
	openConversation = (hub?: string) => {
		if (hub === undefined || hub === this.here?.hub || !(hub in this.hubNames)) {
			this.omniscient = hub === undefined;
			// Opening it goes back to the page's hub, unless told.
			this.requestedOmniscient = this.omniscient && !this.modal;
			this.openModal('chat');
			void this.refresh();
			return;
		}
		this.omniscient = false;
		// We leave for that hub: the app the modal had hidden doesn't come back.
		this.noReturn = true;
		void goto(resolve('/hub') + '?id=' + encodeURIComponent(hub));
		if (!this.modal) this.openModal('chat');
	};

	/** Shows the conversation where a request to Hubio is. */
	openConversationOf = async (task: number) => {
		const find = () => this.tasks.find((t) => t.id === task);
		if (!find()) await this.refresh();
		const t = find();
		this.requestedExchange = t ? task : null;
		if (t) this.openConversation(t.conversation);
		else this.openModal('chat');
	};

	name = (id?: string) => this.components.find((c) => c.id === id)?.name ?? id;

	// Une liste n'est remplacée que si elle a changé (pas de travail inutile
	// pour Servo quand rien ne bouge).
	#seen: Record<string, string> = {};
	#change(key: string, value: unknown): boolean {
		const json = JSON.stringify(value);
		if (json === this.#seen[key]) return false;
		this.#seen[key] = json;
		return true;
	}

	/** Les threads dont un chat est ouvert : leurs tours sont lus comme ceux de Hubio. */
	#followed = new Set<number>();
	/** Lire les tours d'un thread (son chat est ouvert), jusqu'à `forget`. */
	followThread = (root: number) => {
		const fresh = !this.#followed.has(root);
		this.#followed.add(root);
		if (fresh) this.refresh();
		return () => this.#followed.delete(root);
	};

	/**
	 * Le chat d'un thread : chaque tour (le message de départ confié par
	 * Hubio, puis chaque message écrit dedans) comme un échange, de la même
	 * forme que ceux de Hubio (décision 31 : un thread est un sous-agent).
	 */
	exchangesOf = (root: number): Exchange[] => {
		const all = turns(this.tasks, root);
		const lists = listsByTask(all);
		return all.map((t) => ({
			task: t,
			// An agent that runs elsewhere streams nothing here: its summary is the reply.
			reply: this.#text(t) || (isConnected(t.agent) && t.state === 'done' ? (t.outcome ?? '') : ''),
			writing: !!this.texts[t.id],
			working: liveList(t),
			activity: liveList(t) ? activity(this.feeds[t.id]) : undefined,
			steps: steps(this.feeds[t.id], this.name, liveList(t), this.hubName),
			lists: lists.get(t.id) ?? [],
			since: this.feeds[t.id]?.since,
			model: this.feeds[t.id]?.model,
			error: this.feeds[t.id]?.error,
			compacted: summarized(this.feeds[t.id]),
			queued: false,
			threads: []
		}));
	};

	/** Relit le fil des demandes à Hubio et des threads ouverts encore en cours (ou jamais lus). */
	async #readFeeds() {
		const threadTurns = this.tasks.filter(
			(t) => this.#followed.has(t.id) || (t.follows !== undefined && this.#followed.has(t.follows))
		);
		for (const t of [...this.requests, ...threadTurns]) {
			const known = this.feeds[t.id];
			if (known && !liveList(t) && known.state?.status === t.state) continue;
			const feed = known ?? newThread();
			try {
				for (;;) {
					const page = await core.taskStream(t.id, feed.last);
					for (const e of page.events) applyEvent(feed, e);
					feed.last = page.last;
					if (page.events.length === 0) break;
				}
				this.feeds[t.id] = feed;
			} catch {
				this.feeds[t.id] = newThread();
			}
		}
	}

	#reading: Promise<void> | null = null;
	async #read() {
		try {
			const [t, p, m] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				core.conversationMarks().catch(() => this.marks)
			]);
			if (this.#change('marks', m)) this.marks = m;
			if (this.#change('tasks', t)) this.tasks = memo.tasks = t;
			if (this.#change('pending', p)) this.pending = memo.pending = p;
			await this.#readFeeds();
			this.error = '';
		} catch (e) {
			this.error = (e as Error).message;
		}
	}
	/** Relit le cœur (tâches, accords, fils de Hubio). Une lecture à la fois. */
	async refresh(): Promise<void> {
		// Une lecture déjà partie peut dater d'avant l'action qui nous appelle :
		// on l'attend, puis on relit.
		while (this.#reading) await this.#reading;
		this.#reading = this.#read();
		try {
			await this.#reading;
		} finally {
			this.#reading = null;
		}
	}

	async #readSystem() {
		shell.system().then(
			(s) => {
				if (this.#change('system', s)) this.system = memo.system = s;
			},
			() => {}
		);
		core.getSettings().then(
			(s) => {
				if (this.#change('settings', s)) this.settings = s;
			},
			() => {}
		);
		hubs.list(true).then(
			(l) => {
				const names = Object.fromEntries(
					// Two hubs can have the same name: the identifier tells them apart.
					l.map((h) => [h.id, l.some((o) => o.id !== h.id && o.name === h.name) ? `${h.name} (${h.id})` : h.name])
				);
				if (this.#change('hubs', names)) this.hubNames = names;
			},
			() => {}
		);
		core.listComponents().then(
			(c) => {
				if (this.#change('components', c)) this.components = memo.components = c;
			},
			() => {}
		);
	}

	/** Une demande à Hubio, hors de tout hub. */
	ask = async (text: string, quotes: number[] = []) => {
		if (!this.hubio) return;
		try {
			await core.createTask(text, undefined, this.hubio.id, quotes);
			await this.refresh();
		} catch (e) {
			this.error = (e as Error).message;
		}
	};

	/** Arrête une demande en cours (le bouton stop, « /stop »). */
	stop = async (task: number) => {
		await core.cancelTask(task).catch((e) => (this.error = (e as Error).message));
		await this.refresh();
	};

	/** Donne ou refuse un accord demandé par un agent. */
	resolveRequest = async (request: number, decision: Resolution) => {
		await core.resolve(request, decision).catch((e) => (this.error = (e as Error).message));
		await this.refresh();
	};

	/** Efface une conversation avec Hubio (« /clear ») : celle qu'on regarde
	 *  (un hub, ou Hubio Omniscient), les autres ne bougent pas. */
	clear = async (hub: string | undefined = this.conversation) => {
		try {
			await core.clearConversation(hub);
			await this.refresh();
		} catch (e) {
			this.error = (e as Error).message;
		}
	};

	/** Une commande tapée dans la conversation de l'accueil (#lib/commandes). */
	command = (name: string) => {
		if (name === 'clear') this.clear();
		else if (name === 'stop') {
			const running = this.exchanges.find((e) => e.working && !e.queued);
			if (running) this.stop(running.task.id);
		}
	};

	#watching = false;
	/**
	 * Follows the core: it answers as soon as something changes, so a reply
	 * shows while it is written, and an approval the moment it is asked.
	 * Without it (another core, a preview), the slow polling remains.
	 */
	async #follow() {
		const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
		let seq = -1;
		let live = 0;
		while (this.#watching) {
			const asked = Date.now();
			try {
				const now = await core.waitChanges(Math.max(seq, 0), live, 20_000);
				if (now.seq !== seq) {
					seq = now.seq;
					await this.refresh();
				}
				live = now.live;
				// After the refresh: the text being written gives way to the
				// whole message, never to nothing.
				if (this.#change('texts', now.texts)) this.texts = now.texts;
				this.#followed_at = Date.now();
			} catch {
				await wait(1500);
			}
			// Text that pours in, or a core that never waits: 20 times a second.
			await wait(Math.max(0, 50 - (Date.now() - asked)));
		}
	}
	/** The last answer of `wait_changes`. */
	#followed_at = 0;

	/** Démarre le sondage (appelé une fois, par le layout). Rend de quoi l'arrêter. */
	watch(): () => void {
		this.#readSystem();
		this.refresh();
		this.#watching = true;
		this.#follow();
		const clock = setInterval(() => {
			const n = new Date();
			if (n.getMinutes() !== this.now.getMinutes()) this.now = n;
		}, 1000);
		const polling = setInterval(() => {
			// `#follow` does it; this is for when it can't.
			if (!this.#reading && Date.now() - this.#followed_at > 25_000) this.refresh();
		}, 1500);
		const system = setInterval(() => this.#readSystem(), 15000);
		return () => {
			this.#watching = false;
			clearInterval(clock);
			clearInterval(polling);
			clearInterval(system);
		};
	}
}

export const session = new Session();
