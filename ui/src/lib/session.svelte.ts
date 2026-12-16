// Ce qui reste le même d'une page à l'autre : l'état de la barre système
// (heure, machine, agents au travail, accords attendus) et la conversation
// avec Hubio, l'agent natif.
//
// Le layout survit aux changements de page (routeur par fragment), les pages
// non. Tout ce qui doit être continu sur tout l'OS vit donc ici, lu par le
// layout (la barre du haut, montée une seule fois) et par les pages (la
// conversation : dans l'accueil, dépliée au-dessus de la barre d'intention
// ailleurs). Un seul sondage du cœur, tenu par le layout (`suivre`).

import { core, type Component, type PendingRequest, type Resolution, type Settings, type Task } from './core.js';
import { applyEvent, newThread, type Thread } from './agent-events.js';
import { shell, type SystemInfo } from './shell.js';
import { memo } from './memo.js';
import { hubs } from './hubs.js';
import type { Ici } from './ici.js';
import { fil as filAriane } from './fil.svelte.js';
import { activite, etapes } from './activite.js';
import { racine, replier } from './threads.js';
import type { Exchange } from './exchange.js';

/** Les échanges avec Hubio gardés sous la main (l'accueil n'en montre que les derniers). */
const ECHANGES = 20;

const vivante = (t: Task) => t.state === 'running' || t.state === 'suspended';

/**
 * Une demande en file d'attente : un agent mène ses tâches une à la fois,
 * dans l'ordre. Tant qu'une tâche plus ancienne du même agent est en cours,
 * celle-ci n'a pas commencé. Une tâche qui attend quelqu'un (accord, réponse
 * à une question, budget) ne retient pas la file : l'agent passe à la suivante.
 */
export function enFile(tasks: Task[], t: Task): boolean {
	return (
		t.state === 'running' &&
		tasks.some((o) => o.id < t.id && o.agent === t.agent && o.state === 'running')
	);
}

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

/** La boucle a résumé la conversation pendant cette demande. */
function resumee(fil?: Thread): boolean {
	return !!fil?.items.some(
		(i) =>
			i.item === 'event' &&
			i.event.type === 'custom' &&
			i.event.name === 'context_compacted' &&
			(i.event.value as { ok?: boolean })?.ok === true
	);
}

/** Les vues du modal de Hubio : chercher partout (Super+K), la conversation
 *  (Super+J), chercher sur le Web (Super+T). */
export type VueModal = 'search' | 'chat' | 'web';

class Session {
	now = $state(new Date());
	system: SystemInfo | null = $state(memo.system);
	components: Component[] = $state(memo.components);
	tasks: Task[] = $state(memo.tasks);
	pending: PendingRequest[] = $state(memo.pending);
	/** Le fil lu de chaque demande à Hubio (ses réponses, ce qu'il fait). */
	fils: Record<number, Thread> = $state({});
	/** La conversation dépliée au-dessus de la barre d'intention (hors de l'accueil). */
	ouverte = $state(false);
	erreur = $state('');
	/** Jusqu'à quelle tâche chaque conversation a été effacée (« /clear ») :
	 *  clé vide pour Hubio Omniscient (hors hub), sinon l'identifiant du hub.
	 *  Gardé par le cœur. */
	marques: Record<string, number> = $state({});
	/** Dans un hub, on a basculé sur Hubio Omniscient (la conversation hors
	 *  de tout hub) au lieu de celle du hub (décision 47). */
	omniscient = $state(false);
	/** Le texte en cours de saisie pour Hubio : le même dans tous ses champs. */
	brouillon = $state('');
	/** La boîte du contenu de la page (en pixels), où se centre la barre flottante. */
	centre: { x: number; width: number } | null = $state(null);
	/** Met le curseur dans le champ de la conversation (posé par elle quand elle est montée). */
	focus: () => void = () => {};

	/** Hubio (chat, recherche, threads) ouvert par-dessus tout : Super+K
	 *  (chercher partout), Super+J (parler à Hubio), Super+T (le Web). */
	modal = $state(false);
	/** La vue sur laquelle ouvrir le modal (lue puis remise à null par lui) ;
	 *  null : la recherche, ou la conversation si Hubio y travaille. */
	vueDemandee: VueModal | null = null;
	/** Le texte à mettre dans le champ du modal à son ouverture (lu puis
	 *  remis à null par lui) : ce qu'on avait tapé dans Go anywhere. */
	texteDemande: string | null = null;
	/** Ce que la page à l'écran donne comme contexte à Hubio (#lib/ici) ;
	 *  null sur une page sans contexte (Home, galeries…). */
	ici: Ici | null = $state(null);
	/** Ouvre Hubio par-dessus tout : les raccourcis, les boutons de la barre. */
	ouvrirModal = (vue?: VueModal) => {
		if (this.modalReglages) {
			this.relais = true;
			this.modalReglages = null;
		}
		this.vueDemandee = vue ?? null;
		this.modal = true;
	};
	/** Le thread à ouvrir dans la carte de droite du modal (lu puis remis à null). */
	threadDemande: number | null = $state(null);
	/** Ouvre le modal sur le chat d'un thread, ou sur la liste des threads. */
	ouvrirThread = (id?: number) => {
		this.threadDemande = id ?? null;
		this.ouvrirModal();
	};
	fermerModal = () => {
		this.modal = false;
	};
	/** Ferme le modal sans ramener l'app qu'il avait cachée : on part ailleurs
	 *  (un lien, une pastille, un onglet du hub). */
	fermerSansRetour = () => {
		this.sansRetour = true;
		this.modal = false;
	};
	/** Les réglages ouverts (modal) par-dessus tout (Super+S, la roue crantée, un lien
	 *  #/settings?section=…) : la section et la case visées, ou null. Un
	 *  compteur recrée la page à chaque ouverture (elle lit sa section au montage). */
	modalReglages: { section: string; cell: string; n: number } | null = $state(null);
	/** L'app que l'un des deux modals avait cachée, passée à l'autre quand on
	 *  va de Hubio aux réglages (ou l'inverse) : elle revient à la fermeture. */
	appTransmise: number | null = null;
	/** Vrai pendant qu'un modal se ferme pour laisser place à l'autre. */
	relais = false;
	ouvrirReglages = (section = '', cell = '') => {
		if (this.modal) {
			this.relais = true;
			this.modal = false;
		}
		this.modalReglages = { section, cell, n: (this.modalReglages?.n ?? 0) + 1 };
	};
	fermerReglages = () => {
		this.modalReglages = null;
	};
	/** Une page a mis une app devant pendant que le modal est ouvert : le
	 *  modal la cache et la ramènera à sa fermeture (posé par le modal). */
	recacher: () => Promise<boolean> = async () => false;
	/** Lu (puis remis à faux) par le modal à sa fermeture. */
	sansRetour = false;
	/** Quand le modal s'est fermé pour la dernière fois (ms) : il cache l'app
	 *  devant le temps d'être ouvert, la page ne doit pas croire qu'on l'a quittée. */
	modalFerme = 0;
	/** Vrai si le modal est ouvert ou vient de se fermer (l'app revient). */
	modalRecent = () => this.modal || Date.now() - this.modalFerme < 2000 || filAriane.recent();
	/** Une demande à Hubio dans le contexte de la page (le hub ouvert), sinon hors de tout hub. */
	demanderIci = async (texte: string) => {
		const hub = this.conversation;
		if (!hub) return this.demander(texte);
		if (!this.hubio) return;
		try {
			await hubs.ask(hub, this.hubio.id, texte);
			await this.rafraichir();
		} catch (e) {
			this.erreur = (e as Error).message;
		}
	};

	/** L'agent natif : l'orchestrateur, celui qui peut déléguer. */
	hubio = $derived(
		this.components.find((c) => c.kind === 'agent' && c.capabilities.includes('task:*:delegate'))
	);
	/** Les threads : tout ce qui n'est pas une demande directe à Hubio. Les
	 *  messages écrits dans un thread (ses suites) en font partie. */
	threads = $derived(
		replier(this.tasks)
			// Hubio qui arrange le Home de lui-même : pas un thread.
			.filter((t) => !t.purpose)
			.filter((t) => !this.hubio || t.agent !== this.hubio.id || t.parent !== undefined)
	);
	enCours = $derived(this.threads.filter(vivante));
	/** Les tâches qui attendent un accord (et le thread d'une suite qui attend). */
	attendent = $derived(
		new Set(
			this.pending.flatMap((p) => {
				const t = this.tasks.find((x) => x.id === p.task);
				return t ? [p.task, racine(t)] : [p.task];
			})
		)
	);

	/** La conversation avec Hubio qu'on regarde : celle du hub de la page,
	 *  sinon (ou si l'on a basculé) celle de Hubio Omniscient, hors de tout
	 *  hub. Une par hub (décision 47). */
	conversation: string | undefined = $derived(this.omniscient ? undefined : (this.ici?.hub ?? undefined));
	demandes = $derived(
		this.tasks
			.filter((t) => this.hubio && t.agent === this.hubio.id && t.parent === undefined)
			.filter((t) => (t.conversation ?? undefined) === this.conversation)
			.filter((t) => t.id > (this.marques[this.conversation ?? ''] ?? 0))
			.sort((a, b) => a.id - b.id)
			.slice(-ECHANGES)
	);
	exchanges: Exchange[] = $derived(
		this.demandes
			// Un réveil où Hubio a choisi de se taire n'est plus montré une fois fini.
			.filter((t) => !(t.silent && !vivante(t)))
			.map((t) => ({
				task: t,
				reply: derniereReponse(this.fils[t.id]),
				working: vivante(t),
				activity: vivante(t) ? activite(this.fils[t.id]) : undefined,
				steps: etapes(this.fils[t.id], this.nom, vivante(t)),
				since: this.fils[t.id]?.since,
				model: this.fils[t.id]?.model,
				error: this.fils[t.id]?.error,
				compacted: resumee(this.fils[t.id]),
				queued: enFile(this.tasks, t),
				threads: replier(this.tasks).filter((c) => c.parent === t.id),
				wake: t.wake ? this.tasks.filter((c) => t.wake!.threads.includes(c.id)) : undefined
			}))
	);

	/** Les réglages des modèles (où Hubio réfléchit), relus avec l'état de la machine. */
	reglages: Settings | null = $state(null);
	/**
	 * Le modèle utilisé en ce moment, pour l'indicateur du champ de saisie :
	 * celui qui a écrit la dernière réponse de la conversation, sinon celui
	 * que les réglages désignent.
	 */
	modele = $derived.by(() => {
		for (let i = this.demandes.length - 1; i >= 0; i--) {
			const m = this.fils[this.demandes[i].id]?.model;
			if (m) return m.location === 'cloud' ? `${m.model} · cloud` : m.model;
		}
		const r = this.reglages;
		if (!r) return '';
		if (r.models.prefer === 'cloud' && r.cloud?.key_set && r.cloud.model) return `${r.cloud.model} · cloud`;
		return r.models.local ? 'Local model' : '';
	});

	nom = (id?: string) => this.components.find((c) => c.id === id)?.name ?? id;

	// Une liste n'est remplacée que si elle a changé (pas de travail inutile
	// pour Servo quand rien ne bouge).
	#vu: Record<string, string> = {};
	#change(cle: string, valeur: unknown): boolean {
		const json = JSON.stringify(valeur);
		if (json === this.#vu[cle]) return false;
		this.#vu[cle] = json;
		return true;
	}

	/** Les threads dont un chat est ouvert : leurs tours sont lus comme ceux de Hubio. */
	#suivis = new Set<number>();
	/** Lire les tours d'un thread (son chat est ouvert), jusqu'à `oublier`. */
	suivreThread = (root: number) => {
		const neuf = !this.#suivis.has(root);
		this.#suivis.add(root);
		if (neuf) this.rafraichir();
		return () => this.#suivis.delete(root);
	};

	/**
	 * Le chat d'un thread : chaque tour (le message de départ confié par
	 * Hubio, puis chaque message écrit dedans) comme un échange, de la même
	 * forme que ceux de Hubio (décision 31 : un thread est un sous-agent).
	 */
	echangesDe = (root: number): Exchange[] =>
		this.tasks
			.filter((t) => t.id === root || t.follows === root)
			.sort((a, b) => a.id - b.id)
			.map((t) => ({
				task: t,
				reply: derniereReponse(this.fils[t.id]),
				working: vivante(t),
				activity: vivante(t) ? activite(this.fils[t.id]) : undefined,
				steps: etapes(this.fils[t.id], this.nom, vivante(t)),
				since: this.fils[t.id]?.since,
				model: this.fils[t.id]?.model,
				error: this.fils[t.id]?.error,
				compacted: resumee(this.fils[t.id]),
				queued: false,
				threads: []
			}));

	/** Relit le fil des demandes à Hubio et des threads ouverts encore en cours (ou jamais lus). */
	async #lireFils() {
		const tours = this.tasks.filter(
			(t) => this.#suivis.has(t.id) || (t.follows !== undefined && this.#suivis.has(t.follows))
		);
		for (const t of [...this.demandes, ...tours]) {
			const connu = this.fils[t.id];
			if (connu && !vivante(t) && connu.state?.status === t.state) continue;
			const fil = connu ?? newThread();
			try {
				for (;;) {
					const page = await core.taskStream(t.id, fil.last);
					for (const e of page.events) applyEvent(fil, e);
					fil.last = page.last;
					if (page.events.length === 0) break;
				}
				this.fils[t.id] = fil;
			} catch {
				this.fils[t.id] = newThread();
			}
		}
	}

	#lecture: Promise<void> | null = null;
	async #lire() {
		try {
			const [t, p, m] = await Promise.all([
				core.listTasks(),
				core.listPending(),
				core.conversationMarks().catch(() => this.marques)
			]);
			if (this.#change('marques', m)) this.marques = m;
			if (this.#change('tasks', t)) this.tasks = memo.tasks = t;
			if (this.#change('pending', p)) this.pending = memo.pending = p;
			await this.#lireFils();
			this.erreur = '';
		} catch (e) {
			this.erreur = (e as Error).message;
		}
	}
	/** Relit le cœur (tâches, accords, fils de Hubio). Une lecture à la fois. */
	async rafraichir(): Promise<void> {
		// Une lecture déjà partie peut dater d'avant l'action qui nous appelle :
		// on l'attend, puis on relit.
		while (this.#lecture) await this.#lecture;
		this.#lecture = this.#lire();
		try {
			await this.#lecture;
		} finally {
			this.#lecture = null;
		}
	}

	async #lireSysteme() {
		shell.system().then(
			(s) => {
				if (this.#change('system', s)) this.system = memo.system = s;
			},
			() => {}
		);
		core.getSettings().then(
			(s) => {
				if (this.#change('reglages', s)) this.reglages = s;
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
	demander = async (texte: string) => {
		if (!this.hubio) return;
		try {
			await core.createTask(texte, undefined, this.hubio.id);
			await this.rafraichir();
		} catch (e) {
			this.erreur = (e as Error).message;
		}
	};

	/** Arrête une demande en cours (le bouton stop, « /stop »). */
	arreter = async (task: number) => {
		await core.cancelTask(task).catch((e) => (this.erreur = (e as Error).message));
		await this.rafraichir();
	};

	/** Donne ou refuse un accord demandé par un agent. */
	resoudre = async (request: number, decision: Resolution) => {
		await core.resolve(request, decision).catch((e) => (this.erreur = (e as Error).message));
		await this.rafraichir();
	};

	/** Efface une conversation avec Hubio (« /clear ») : celle qu'on regarde
	 *  (un hub, ou Hubio Omniscient), les autres ne bougent pas. */
	effacer = async (hub: string | undefined = this.conversation) => {
		try {
			await core.clearConversation(hub);
			await this.rafraichir();
		} catch (e) {
			this.erreur = (e as Error).message;
		}
	};

	/** Une commande tapée dans la conversation de l'accueil (#lib/commandes). */
	commande = (nom: string) => {
		if (nom === 'clear') this.effacer();
		else if (nom === 'stop') {
			const enCours = this.exchanges.find((e) => e.working && !e.queued);
			if (enCours) this.arreter(enCours.task.id);
		}
	};

	/** Démarre le sondage (appelé une fois, par le layout). Rend de quoi l'arrêter. */
	suivre(): () => void {
		this.#lireSysteme();
		this.rafraichir();
		const horloge = setInterval(() => {
			const n = new Date();
			if (n.getMinutes() !== this.now.getMinutes()) this.now = n;
		}, 1000);
		const sondage = setInterval(() => {
			if (!this.#lecture) this.rafraichir();
		}, 1500);
		const systeme = setInterval(() => this.#lireSysteme(), 15000);
		return () => {
			clearInterval(horloge);
			clearInterval(sondage);
			clearInterval(systeme);
		};
	}
}

export const session = new Session();
