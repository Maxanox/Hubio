<script lang="ts">
	// Hubio par-dessus tout, le même partout, monté une fois par le layout.
	// Trois portes : Super+K cherche partout (ouvrir vite un hub, une app, une
	// note), Super+J ouvre la conversation avec Hubio, Super+T cherche sur le
	// Web (la page s'ouvre en visite, docs/visite.md). Le même raccourci une
	// seconde fois ferme ; un autre passe à sa vue. À droite, la
	// carte des threads, qui devient le chat d'un thread quand on en ouvre un
	// (une poignée entre les deux partage la largeur). Ce qui touche la page à
	// l'écran (session.ici, #lib/ici) passe devant : « Here · … », et les
	// pastilles au-dessus du champ disent ce que Hubio a sous les yeux.
	// Maquettes validées : /mnt/project-files/modal-k (k1 à k5).
	import { actionDe, enregistrement, type ShortcutAction } from '#lib/raccourcis.svelte.js';
	import { onMount, tick, untrack } from 'svelte';
	import { drag } from '#lib/drag.svelte.js';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { core, shell, type AppInfo, type ModalLayout, type OsItem, type RecentUse, type SearchHit } from '#lib';
	import { hubs, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';
	import { session, enFile, type VueModal } from '#lib/session.svelte.js';
	import { lireCommande } from '#lib/commandes.js';
	import { mentions, encoder, type Mentionnable } from '#lib/mentions.js';
	import { autogrow } from '#lib/autogrow.js';
	import { ink } from '#lib/palette.js';
	import { n } from '../hub/Block.svelte';
	import Echange from '../Echange.svelte';
	import HubioMark from '../home/HubioMark.svelte';
	import AppIcon from '../home/AppIcon.svelte';
	import HubIcon from '../hub/HubIcon.svelte';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import ThreadDetail from '../home/ThreadDetail.svelte';
	import PastillesContexte, { type Pastille } from './PastillesContexte.svelte';
	import { lireContexte, baliseContexte, extrait, type ContexteApp } from '#lib/contexte-app.js';
	import { readPageContext, sharePage, type PageContext } from '#lib/page-context.js';
	import TextQuoteIcon from '@lucide/svelte/icons/text-quote';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import { grouper, grouperWeb, decouper, PAGES, MOTEURS, type Moteur, type Resultat } from './recherche.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import SquareIcon from '@lucide/svelte/icons/square';
	import SearchIcon from '@lucide/svelte/icons/search';
	import CornerDownLeftIcon from '@lucide/svelte/icons/corner-down-left';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import FileIcon from '@lucide/svelte/icons/file';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import MessagesSquareIcon from '@lucide/svelte/icons/messages-square';

	// ---- Ouvrir, fermer ------------------------------------------------------

	let mode = $state<VueModal>('search');
	let requete = $state('');
	let sel = $state(0);
	/** Le thread ouvert dans la carte de droite. */
	let thread = $state<number | null>(null);
	let champ: HTMLInputElement | HTMLTextAreaElement | undefined = $state();
	let inconnue = $state('');
	/** L'app qui était devant : cachée le temps du modal, ramenée à la fermeture. */
	let appCachee: number | null = null;
	/** Ce qu'on regardait dans cette app (document, sélection) : joint à la
	 *  prochaine demande, sauf si l'on retire la pastille. */
	let contexteApp = $state<ContexteApp | null>(null);
	/** The Web page in front (lot W4): goes with the request as a reference. */
	let pageContext = $state<PageContext | null>(null);
	/** Sa lecture en cours : une demande envoyée tout de suite l'attend. */
	let contexteLu: Promise<unknown> = Promise.resolve();

	/** La demande à laquelle Hubio travaille. */
	const enCours = $derived(session.exchanges.find((e) => e.working && !e.queued));

	/** Ouvert à l'image d'avant : on n'agit que sur un vrai changement (pas au montage). */
	let etaitOuvert = false;
	/** Une ouverture ou une fermeture plus récente rend caduque celle en cours. */
	let generation = 0;
	$effect(() => {
		const ouvre = session.modal;
		if (ouvre === etaitOuvert) return;
		etaitOuvert = ouvre;
		if (ouvre) untrack(ouvert);
		else untrack(ferme);
	});

	/** Ouvert pour écrire à Hubio (un bouton « crée-moi une app » a préparé le texte). */
	let pourEcrire = false;

	async function ouvert() {
		// Rien de l'ouverture d'avant (l'app, le document ont pu changer).
		contexteApp = null;
		pageContext = null;
		// Ouvert sur un thread (une pastille, la carte des threads du Home).
		if (session.threadDemande !== null) {
			thread = session.threadDemande;
			session.threadDemande = null;
		}
		// La vue du raccourci (Super+K, J ou T) ; sinon la conversation si
		// Hubio y travaille. Super+J ouvre la conversation de là où l'on est
		// (décision 47) : celle du hub de la page, sinon Hubio Omniscient.
		session.omniscient = false;
		const vue = session.vueDemandee;
		session.vueDemandee = null;
		mode = pourEcrire ? 'chat' : (vue ?? (enCours ? 'chat' : 'search'));
		pourEcrire = false;
		// Ce qu'on avait tapé ailleurs (le menu Go anywhere) : on continue ici.
		requete = session.pendingAskText ?? '';
		session.pendingAskText = null;
		sel = 0;
		inconnue = '';
		charger();
		// Une app est dessinée par-dessus l'accueil : on la cache le temps du
		// modal (le shell rend le clavier à l'accueil), on la ramène ensuite.
		const g = ++generation;
		const encore = () => g === generation && session.modal;
		try {
			const w = await shell.windows();
			// Venu des réglages : l'app qu'ils cachaient est à nous maintenant.
			const transmise = session.appTransmise;
			session.appTransmise = null;
			if (transmise !== null && encore()) appCachee = transmise;
			const devant = w.windows.find((x) => x.focused && !x.home);
			// Ce qu'on y regardait (l'app devant, pas celle que des réglages
			// cachaient) : lu avant qu'elle ne passe derrière.
			if (devant?.web?.page) {
				const pageId = devant.web.page;
				// Its name (Hubio's or the user's), for the chip.
				const name = core
					.webPages(devant.hub ?? '')
					.then((l) => l.open.find((r) => r.id === pageId)?.name)
					.catch(() => undefined);
				contexteLu = name.then((n) => readPageContext(devant, n)).then((c) => {
					if (encore()) pageContext = c;
				});
			} else if (devant && !devant.guest) {
				contexteLu = lireContexte(devant.app_id).then((c) => {
					if (encore()) contexteApp = c;
				});
			}
			// Fermé entre-temps : rien à cacher (sinon l'app resterait cachée).
			if (devant && encore()) {
				appCachee = devant.id;
				await shell.home();
			}
			// Les apps qui flottent (picture-in-picture) et la page en
			// visite passeraient devant le modal : cachées aussi, ramenées
			// à la fermeture.
			if (encore() && (w.visit || w.windows.some((x) => x.floating)))
				await shell.hideFloating(true);
		} catch {
			// Hors du shell (aperçu dans un navigateur) : rien à cacher.
		}
		if (!encore()) return;
		await tick();
		champ?.focus();
	}

	function ferme() {
		++generation;
		contexteApp = null;
		pageContext = null;
		session.modalFerme = Date.now();
		thread = null;
		arreterGlisser();
		const id = appCachee;
		appCachee = null;
		const retour = !session.sansRetour;
		session.sansRetour = false;
		// Les réglages prennent la place : l'app reste cachée, ils la ramèneront.
		if (session.relais) {
			session.relais = false;
			session.appTransmise = id;
			return;
		}
		shell.hideFloating(false).catch(() => {});
		if (id !== null && retour) shell.focus(id).catch(() => {});
	}

	/** Une navigation ferme le modal sans ramener l'app qu'il avait cachée. */
	/** Le membre d'une clé « in:<hub>:… » : une app porte « |<chemin> » après
	 *  son id ; une note ou un fichier est son chemin entier (même avec « | »). */
	const membreDe = (cle: string) => (cle.startsWith('app:') ? cle.split('|')[0] : cle);

	function partir(chemin: string) {
		session.fermerSansRetour();
		goto(chemin);
	}

	/** Une app est passée devant le modal ouvert (Alt+Tab, une app lancée) :
	 *  on la cache à son tour, elle reviendra à la fermeture. Vrai si c'était le cas. */
	async function recacher(): Promise<boolean> {
		try {
			const w = await shell.windows();
			const devant = w.windows.find((x) => x.focused && !x.home);
			if (!devant || !session.modal) return false;
			appCachee = devant.id;
			await shell.home();
			if (w.visit || w.windows.some((x) => x.floating)) await shell.hideFloating(true);
			await tick();
			champ?.focus();
			return true;
		} catch {
			return false; // Hors du shell.
		}
	}

	/** Passe à une autre vue sans fermer : ce qui est tapé dans la recherche
	 *  suit (tapé dans Super+K, cherché sur le Web par Super+T). */
	function changer(vue: VueModal) {
		mode = vue;
		sel = 0;
		tick().then(() => champ?.focus());
	}

	async function basculer(vue: VueModal = 'search') {
		if (!session.modal) return session.ouvrirModal(vue);
		// Le raccourci remet le modal devant au lieu de fermer un modal qu'on ne voit pas.
		if (await recacher()) return changer(vue);
		if (mode !== vue) return changer(vue);
		// Dans un hub, Super+J dans la conversation passe de celle du hub à
		// Hubio Omniscient et retour (décision 47) ; Échap ferme.
		if (vue === 'chat' && session.ici?.hub) return changerConversation(!session.omniscient);
		session.fermerModal();
	}

	/** Passe de la conversation du hub à Hubio Omniscient (ou l'inverse). */
	function changerConversation(omniscient: boolean) {
		session.omniscient = omniscient;
		void session.rafraichir();
		tick().then(() => champ?.focus());
	}

	/** La vue d'un raccourci tapé dans la page (hors du shell, ou si le
	 *  shell ne l'a pas pris) : voir Settings › Shortcuts. */
	const VUES: Partial<Record<ShortcutAction, VueModal>> = { search: 'search', chat: 'chat', web: 'web' };

	function clavierGlobal(e: KeyboardEvent) {
		const action = enregistrement.actif ? null : actionDe(e);
		const vue = action ? VUES[action] : undefined;
		if (vue) {
			e.preventDefault();
			basculer(vue);
			return;
		}
		if (e.key === 'Escape' && session.modal) {
			e.preventDefault();
			session.fermerModal();
		}
	}

	onMount(() => {
		// Le shell appelle ceci à Super+K, J ou T (avec la vue), même quand une
		// app a le clavier.
		const w = window as unknown as { __hubioAsk?: (vue?: VueModal) => void };
		w.__hubioAsk = (vue) => basculer(vue === 'chat' || vue === 'web' ? vue : 'search');
		session.recacher = recacher;
		// « Écrire à Hubio » depuis une page (le texte est déjà dans le brouillon).
		session.focus = () => {
			if (session.modal) {
				mode = 'chat';
				tick().then(() => champ?.focus());
			} else {
				pourEcrire = true;
				session.ouvrirModal();
			}
		};
		// Une page rechargée pendant que le modal était ouvert : les apps qui
		// flottent restaient cachées.
		shell.hideFloating(false).catch(() => {});
		return () => {
			delete w.__hubioAsk;
			session.focus = () => {};
		};
	});

	// ---- Recherche -----------------------------------------------------------

	let listeHubs: HubSummary[] = $state([]);
	let apps: AppInfo[] = $state(memo.apps);
	let recents: RecentUse[] = $state([]);
	// Le texte des conversations, cherché par le cœur un court instant après
	// la frappe.
	let trouves: SearchHit[] = $state([]);
	// Ce que le catalogue du cœur trouve dans tout l'OS (notes, fichiers,
	// agents), cherché en même temps.
	let choses: OsItem[] = $state([]);
	$effect(() => {
		const q = requete.trim();
		if (q.length < 2) {
			trouves = [];
			choses = [];
			return;
		}
		// Les résultats d'avant ne restent pas sous une autre recherche.
		trouves = [];
		choses = [];
		const minuterie = setTimeout(() => {
			// Ce que les apps ont donné est cherché à part, avec sa propre
			// limite : une app bavarde ne prend pas la place des notes.
			// Un hub créé pendant que le modal est ouvert (par Hubio, juste
			// avant) doit se trouver aussi : la liste est relue.
			hubs.list().then((h) => (listeHubs = h), () => {});
			const partout = core.osSearch(q, { kinds: ['hub', 'note', 'file', 'agent', 'conversation'], limit: 12 });
			const desApps = core.osSearch(q, { kinds: ['item'], limit: 5 }).catch(() => ({ items: [], conversations: [] }));
			Promise.all([partout, desApps]).then(
				([t, a]) => {
					if (requete.trim() !== q) return;
					trouves = t.conversations;
					choses = [...t.items, ...a.items];
				},
				() => {}
			);
		}, 180);
		return () => clearTimeout(minuterie);
	});

	function charger() {
		hubs.list().then(
			(h) => {
				listeHubs = h;
			},
			() => {}
		);
		core.listApps().then((a) => (apps = memo.apps = a), () => {});
		core.recentUses(12).then((r) => (recents = r), () => {});
		core.getSettings().then(
			(s) => {
				const m = s.interface?.web_search;
				if (m && m in MOTEURS) moteur = m;
			},
			() => {}
		);
	}

	/** Le moteur des recherches Web (Settings › Interface). */
	let moteur = $state<Moteur>('duckduckgo');

	const attentes = $derived.by(() => {
		const parHub: Record<string, number> = {};
		for (const p of session.pending) {
			const hub = session.tasks.find((t) => t.id === p.task)?.hub;
			if (hub) parHub[hub] = (parHub[hub] ?? 0) + 1;
		}
		return parHub;
	});

	const groupes = $derived(
		mode === 'web'
			? grouperWeb({ requete, apps, moteur })
			: grouper({
			requete,
			ici: session.ici,
			hubs: listeHubs,
			choses,
			apps,
			recents,
			threads: session.threads,
			trouves,
			// La dernière demande de l'utilisateur : un réveil par un thread n'en est pas une.
			derniere: session.exchanges.findLast((e) => !e.wake)?.task.description,
			attentes,
			agent: session.nom,
			moteur
		})
	);
	const demander: Resultat = $derived({
		cle: 'ask',
		sorte: 'ask',
		titre: 'Ask Hubio',
		sous: `“${requete.trim()}”`,
		quoi: 'Tab'
	});
	/** Tout ce qu'on peut choisir, dans l'ordre affiché. */
	const choix = $derived([...(requete.trim() ? [demander] : []), ...groupes.flatMap((g) => g.resultats)]);

	// La première vraie réponse est choisie d'office (« Ask Hubio » reste à Tab).
	// Les résultats du cœur arrivent après la frappe : tant que l'utilisateur
	// n'a pas bougé la sélection, elle suit (sinon Entrée partait à Hubio).
	let selBougee = false;
	$effect(() => {
		void requete;
		selBougee = false;
	});
	$effect(() => {
		// Dans Super+K, « Search the Web » (en dernier) ne prend pas Entrée à
		// Hubio : sans autre résultat, Entrée lui pose la question.
		const avecResultats =
			!!requete.trim() && choix.slice(1).some((r) => mode === 'web' || !r.cle.startsWith('search:'));
		if (!untrack(() => selBougee)) sel = avecResultats ? 1 : 0;
	});

	function agir(r: Resultat) {
		const hubIci = session.ici?.hub;
		switch (r.sorte) {
			case 'ask':
				return envoyer(requete);
			case 'conversation':
				mode = 'chat';
				requete = '';
				return void tick().then(() => champ?.focus());
			case 'hub':
				if (r.id === hubIci) return session.fermerModal();
				return partir(resolve('/hub') + '?id=' + encodeURIComponent(r.id ?? ''));
			case 'agent':
				return partir(resolve('/agents/manage'));
			case 'note':
			case 'file':
				// Un fichier hors de tout hub : la question à Hubio est amorcée.
				if (r.cle.startsWith('ask-file:')) {
					// Le champ montre le nom ; la balise (pour un nom non fiable,
					// qui ne doit pas entrer dans la demande) la remplace à l'envoi.
					const ref = r.cle.slice(9);
					const affiche = ref.startsWith('<') ? `“${r.titre.replace(/[<>“”]/g, '')}”` : ref;
					amorce = { affiche, ref };
					requete = `About the file ${affiche}: `;
					return void tick().then(() => champ?.focus());
				}
				// Une note sans hub : l'app Notes.
				if (r.cle.startsWith('note:')) return partir(resolve('/app') + '?id=' + encodeURIComponent(r.id ?? ''));
				if (r.cle.startsWith('here:')) {
					// La page ouvre ce membre elle-même : l'app cachée ne revient pas.
					session.fermerSansRetour();
					return void session.ici?.ouvrir?.(r.cle.slice(5));
				}
				// « in:<hub>:<membre> » : le hub s'ouvre sur l'onglet de ce membre.
				return partir(
					resolve('/hub') +
						'?id=' +
						encodeURIComponent(r.id ?? '') +
						'&member=' +
						encodeURIComponent(membreDe(r.cle.slice(`in:${r.id}:`.length)))
				);
			case 'app': {
				if (r.cle.startsWith('here:')) {
					// La page ouvre ce membre elle-même : l'app cachée ne revient pas.
					session.fermerSansRetour();
					return void session.ici?.ouvrir?.(r.cle.slice(5));
				}
				const a = apps.find((x) => x.id === r.id);
				// Une app aux droits pas encore accordés passe par la galerie.
				return partir(a && !a.approved ? resolve('/apps') : resolve('/app') + '?id=' + encodeURIComponent(r.id ?? ''));
			}
			case 'page': {
				// Les réglages s'ouvrent à la place de Hubio, par-dessus la même page.
				if (r.id === 'settings') return session.ouvrirReglages();
				const p = PAGES.find((x) => x.id === r.id);
				if (p) return partir(resolve(p.route));
				return;
			}
			case 'thread':
				thread = Number(r.cle.slice(7));
				return;
			case 'web':
				// « visit:<adresse> » ou « search:<page des résultats> ». La
				// visite passe par-dessus l'endroit d'où l'on venait : le
				// modal, qui la cacherait, se ferme.
				session.fermerModal();
				return void fenetres.visiter(r.cle.slice(r.cle.indexOf(':') + 1)).catch(() => {});
		}
	}

	function clavierRecherche(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			selBougee = true;
			sel = Math.min(choix.length - 1, sel + 1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			selBougee = true;
			sel = Math.max(0, sel - 1);
		} else if (e.key === 'Tab' && requete.trim()) {
			e.preventDefault();
			envoyer(requete);
		} else if (e.key === 'Enter') {
			e.preventDefault();
			const r = choix[sel];
			if (r) agir(r);
			else if (requete.trim()) envoyer(requete);
		}
	}

	// ---- Conversation --------------------------------------------------------

	/** Un fichier choisi dans la recherche : son nom dans le champ, sa référence à l'envoi. */
	let amorce: { affiche: string; ref: string } | null = null;

	async function envoyer(texte: string) {
		let t = texte.trim();
		if (amorce && amorce.affiche !== amorce.ref) t = t.split(amorce.affiche).join(amorce.ref);
		amorce = null;
		if (!t || !session.hubio) return;
		const c = lireCommande(t);
		// La pastille ne se voit que dans la conversation : depuis la
		// recherche, le contexte ne part pas (il reste, montré, pour la suite).
		const montre = mode === 'chat';
		mode = 'chat';
		requete = '';
		session.brouillon = '';
		if (c) {
			inconnue = c.connue ? '' : c.nom;
			if (c.connue) session.commande(c.nom);
		} else {
			inconnue = '';
			// Ce qu'on regardait dans l'app part avec la demande, une fois.
			let joint = '';
			if (montre) {
				await contexteLu;
				if (contexteApp) joint = baliseContexte(contexteApp);
				else if (pageContext) joint = await sharePage(pageContext);
				contexteApp = null;
				pageContext = null;
			}
			await session.demanderIci(joint + encoder(t));
		}
		await tick();
		champ?.focus();
	}

	/** Entrée envoie, Maj+Entrée va à la ligne (le menu des mentions passe avant). */
	function toucheChat(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.shiftKey || e.defaultPrevented || e.isComposing) return;
		e.preventDefault();
		envoyer(session.brouillon);
	}

	let saisie = $state(false);
	let fil: HTMLElement | undefined = $state();
	/** Au-delà de cette distance du bas (pixels), on relit plus haut : la
	 *  réponse qui s'écrit ne fait plus descendre, le bouton rond apparaît. */
	const SEUIL = 160;
	/** Ce que la page ouverte contient, proposé en tête après « # » : ses
	 *  notes et fichiers (par leur chemin), ses apps. */
	/** La pastille de ce qu'on regardait dans l'app : un clic la retire. */
	const pastillesApp = $derived.by((): Pastille[] => {
		const p = pageContext;
		if (p) {
			const retirer = () => (pageContext = null);
			return [
				{
					cle: 'web-page',
					libelle: p.selection ? `“${extrait(p.selection, 36)}” · ${p.site}` : `${extrait(p.label, 40)} · ${p.site}`,
					icone: p.selection ? TextQuoteIcon : GlobeIcon,
					titre: `Goes with your request (click to leave it out): Hubio can read this page${p.selection ? ' and your selection' : ''}, as text from ${p.site}, if Settings › Safety lets it read untrusted things`,
					onclick: retirer
				}
			];
		}
		const c = contexteApp?.context;
		if (!contexteApp || !c) return [];
		const retirer = () => (contexteApp = null);
		if (c.selection)
			return [
				{
					cle: 'app-selection',
					libelle: `“${extrait(c.selection, 36)}” · ${contexteApp.name}`,
					icone: TextQuoteIcon,
					titre: `Goes with your request (click to leave it out). Your selection${c.title ? ` in ${c.title}` : ''}${c.path ? ` (${c.path})` : ''}: “${extrait(c.selection, 300)}”${c.truncated ? ' (cut)' : ''}`,
					onclick: retirer
				}
			];
		return [
			{
				cle: 'app-doc',
				libelle: `${c.title ?? c.path ?? contexteApp.name} · ${contexteApp.name}`,
				icone: FileTextIcon,
				titre: `Goes with your request (click to leave it out): ${c.path ?? c.title ?? contexteApp.name}`,
				onclick: retirer
			}
		];
	});

	function chosesIci(): Mentionnable[] {
		const out: Mentionnable[] = [];
		for (const c of session.ici?.choses ?? []) {
			const deux = c.cle.indexOf(':');
			const cible = c.cle.slice(deux + 1);
			if (deux < 0 || !cible || !c.nom) continue;
			if (c.genre === 'note' || c.genre === 'file') out.push({ tag: 'File', id: cible, label: c.nom, genre: c.genre });
			else if (c.genre === 'app') out.push({ tag: 'App', id: cible, label: c.nom, genre: 'app' });
		}
		return out;
	}

	let loin = $state(false);
	function mesurer() {
		if (fil) loin = fil.scrollHeight - fil.scrollTop - fil.clientHeight > SEUIL;
	}
	function enBas() {
		if (!fil) return;
		fil.scrollTop = fil.scrollHeight;
		loin = false;
	}
	const dernier = $derived.by(() => {
		const e = session.exchanges.at(-1);
		return e ? `${e.reply.length}:${e.working}:${e.activity ?? ''}` : '';
	});
	let vus = -1;
	let modeAvant = '';
	let convAvant = '';
	$effect(() => {
		void dernier;
		const nb = session.exchanges.length;
		const conv = session.conversation ?? '';
		const nouveau = nb !== vus || mode !== modeAvant || conv !== convAvant || !session.modal;
		vus = nb;
		modeAvant = mode;
		convAvant = conv;
		const suivre = nouveau || !untrack(() => loin);
		setTimeout(() => (suivre ? enBas() : mesurer()), 0);
	});

	// ---- Threads -------------------------------------------------------------

	const rang = (s: string) => (s === 'waiting' ? 0 : s === 'running' ? 1 : s === 'queued' ? 2 : 3);
	function etat(t: (typeof session.threads)[number]): 'waiting' | 'running' | 'queued' | 'done' | 'other' {
		if (t.state === 'suspended') return 'waiting';
		if (t.state === 'running') return enFile(session.tasks, t) ? 'queued' : 'running';
		if (t.state === 'done') return 'done';
		return 'other';
	}
	const LIBELLE = { waiting: 'waiting for you', running: 'working', queued: 'queued', done: 'done', other: 'stopped' };
	const listeThreads = $derived(
		session.threads
			.filter((t) => t.follows === undefined)
			.map((t) => ({ t, e: etat(t) }))
			.sort((a, b) => rang(a.e) - rang(b.e) || b.t.id - a.t.id)
	);
	const hubIci = $derived(session.ici?.hub);
	const threadsIci = $derived(hubIci ? listeThreads.filter((x) => x.t.hub === hubIci) : []);
	const threadsAilleurs = $derived(
		listeThreads.filter((x) => !hubIci || x.t.hub !== hubIci).filter((x, i) => x.e !== 'done' || i < 12).slice(0, 14)
	);
	const tacheOuverte = $derived(session.tasks.find((t) => t.id === thread));
	const nomHub = (id?: string) => listeHubs.find((h) => h.id === id)?.name;

	// ---- La taille du modal en conversation ---------------------------------
	// En conversation, le modal prend presque toute la largeur. On le règle à la
	// souris : une poignée à chaque bord (il peut être décentré), une entre les
	// deux chats. Le cœur garde le choix (interface.modal) : les marges en
	// millièmes de l'écran, la carte du thread en pixels. Double-clic sur un
	// bord : la taille par défaut.

	const DEFAUT: ModalLayout = { left: 40, right: 40, thread: 450 };
	/** Largeur minimale du modal en conversation, et marge minimale à un bord. */
	const MIN = 760;
	const BORD = 8;
	let ecran = $state(typeof window === 'undefined' ? 1280 : window.innerWidth);
	let gauche = $state(DEFAUT.left);
	let droite = $state(DEFAUT.right);
	let largeur = $state(DEFAUT.thread);
	onMount(() => {
		core.getSettings().then(
			(s) => {
				const m = s.interface?.modal;
				if (!m) return;
				gauche = m.left;
				droite = m.right;
				largeur = Math.max(300, m.thread);
			},
			() => {}
		);
	});
	/** Les marges en pixels, tenues dans l'écran quelle que soit sa taille. */
	const marges = $derived.by(() => {
		let l = Math.max(BORD, (gauche * ecran) / 1000);
		let r = Math.max(BORD, (droite * ecran) / 1000);
		const trop = MIN - (ecran - l - r);
		if (trop > 0) {
			// Trop étroit : on rend la place aux deux bords à parts égales.
			const pris = Math.min(trop, l - BORD + (r - BORD));
			const part = l - BORD + (r - BORD) || 1;
			l -= (pris * (l - BORD)) / part;
			r -= (pris * (r - BORD)) / part;
		}
		return { l: Math.round(l), r: Math.round(r) };
	});
	function sauver() {
		core.setInterface({ modal: { left: gauche, right: droite, thread: largeur } }).catch(() => {
			// Le cœur ne répond pas : la taille vaut pour la session.
		});
	}

	let duo: HTMLElement | undefined = $state();
	let tire = $state(false);
	/** Arrête un glisser en cours (relâché, annulé ou modal fermé). */
	let arreterGlisser = () => {};
	/** Suit la souris depuis `e` : `bouge` reçoit le déplacement en x. */
	function glisser(e: PointerEvent, bouge: (dx: number) => void) {
		e.preventDefault();
		arreterGlisser();
		const x0 = e.clientX;
		tire = true;
		const suit = (m: PointerEvent) => bouge(m.clientX - x0);
		const lache = () => {
			arreterGlisser();
			sauver();
		};
		arreterGlisser = () => {
			tire = false;
			window.removeEventListener('pointermove', suit);
			window.removeEventListener('pointerup', lache);
			window.removeEventListener('pointercancel', lache);
			arreterGlisser = () => {};
		};
		window.addEventListener('pointermove', suit);
		window.addEventListener('pointerup', lache);
		window.addEventListener('pointercancel', lache);
	}
	/** La poignée entre les deux chats : la largeur de la carte du thread. */
	function tirer(e: PointerEvent) {
		const depart = largeur;
		const max = (duo?.clientWidth ?? 1200) - 420;
		glisser(e, (dx) => (largeur = Math.round(Math.min(max, Math.max(300, depart - dx)))));
	}
	/** Une poignée au bord : déplace ce bord, l'autre ne bouge pas. */
	function tirerBord(cote: 'gauche' | 'droite', e: PointerEvent) {
		const { l, r } = marges;
		const enMille = (px: number) => Math.round((px * 1000) / ecran);
		glisser(e, (dx) => {
			if (cote === 'gauche') gauche = enMille(Math.min(ecran - r - MIN, Math.max(BORD, l + dx)));
			else droite = enMille(Math.min(ecran - l - MIN, Math.max(BORD, r - dx)));
		});
	}
	function tailleParDefaut() {
		gauche = DEFAUT.left;
		droite = DEFAUT.right;
		sauver();
	}

	const grand = $derived(mode === 'chat' || (mode === 'search' && thread !== null));
	const iconePage = { settings: SettingsIcon } as Record<string, typeof SettingsIcon>;
</script>

<svelte:window onkeydown={clavierGlobal} bind:innerWidth={ecran} />

{#if session.modal}
	<div class={['voile hb-scrim-in', drag.item && 'dragging']} role="presentation" onclick={() => session.fermerModal()}></div>
	<div class={['duo hb-rise-in', drag.item && 'dragging', grand && 'grand', tire && 'tire', tacheOuverte && mode !== 'web' && 'paire', mode === 'web' && 'web']} bind:this={duo} role="dialog" aria-label="Hubio"
		style:left={grand ? `${marges.l}px` : null}
		style:right={grand ? `${marges.r}px` : null}
	>
		{#if grand}
			<div class="bord gauche" role="separator" aria-orientation="vertical" aria-label="Resize from the left" title="Drag to resize · double-click to reset" onpointerdown={(e) => tirerBord('gauche', e)} ondblclick={tailleParDefaut}><span></span></div>
			<div class="bord droite" role="separator" aria-orientation="vertical" aria-label="Resize from the right" title="Drag to resize · double-click to reset" onpointerdown={(e) => tirerBord('droite', e)} ondblclick={tailleParDefaut}><span></span></div>
		{/if}
		<section class="modal">
			{#if mode === 'chat'}
				<header class="entete">
					<HubioMark size="sm" />
					<span class="nom">Hubio</span>
					{#if session.ici?.hub}
						<!-- Une conversation par hub (décision 47) : celle du hub, ou Hubio Omniscient. -->
						<span class="bascule" role="tablist" aria-label="Conversation">
							<button role="tab" aria-selected={!session.omniscient} class={[!session.omniscient && 'on']} onclick={() => changerConversation(false)}>{session.ici.nom}</button>
							<button role="tab" aria-selected={session.omniscient} class={[session.omniscient && 'on']} onclick={() => changerConversation(true)}>Omniscient</button>
						</span>
						<span class="hb-kbd" title="Switch conversation">Super J</span>
					{/if}
					<span class="flex-1"></span>
					<button class="hb-btn quiet petit" onclick={() => ((mode = 'search'), tick().then(() => champ?.focus()))} title="Search hubs, apps and notes">
						<SearchIcon class="size-3.5" color={ink.muted} data-n={n()} /> Search
					</button>
					{#if session.modele}<button type="button" class="modele" title="Settings › Models" onclick={() => session.ouvrirReglages('modeles')}>{session.modele}</button>{/if}
					<span class="hb-kbd">Esc</span>
				</header>
				<div class="corps">
					<div class={['fil hb-chat-fil', (pastillesApp.length > 0 || (!session.omniscient && (session.ici?.pastilles.length ?? 0) > 0)) && 'avec-pastilles']} bind:this={fil} onscroll={mesurer}>
						{#if inconnue}<p class="vide">Unknown command: /{inconnue}. Type “/” to see the ones that exist.</p>{/if}
						{#if session.exchanges.length === 0}
							<p class="vide">
								{#if session.conversation}
									This is your conversation with Hubio in “{session.ici?.nom}”: it only remembers what was said here.
								{:else}
									This is Hubio Omniscient, your conversation outside any hub. Ask it anything.
								{/if}
							</p>
						{/if}
						{#each session.exchanges as ex (ex.task.id)}
							<Echange
								{ex}
								waiting={session.attendent}
								accords={session.pending}
								agentName={session.nom}
								onthread={(id) => (thread = id)}
								onresolve={session.resoudre}
								onstop={session.arreter}
							/>
						{/each}
					</div>
					<PastillesContexte pastilles={[...pastillesApp, ...(session.omniscient ? [] : (session.ici?.pastilles ?? []))]} {loin} onbas={enBas} />
				</div>
				<form
					class={['hb-float-input hb-chat-champ', saisie && 'focus']}
					onsubmit={(e) => {
						e.preventDefault();
						envoyer(session.brouillon);
					}}
				>
					<textarea
						bind:this={champ}
						use:mentions={{ extra: chosesIci }}
						use:autogrow={{ value: session.brouillon }}
						rows="1"
						bind:value={session.brouillon}
						placeholder={!session.hubio
							? 'The native agent is not installed'
							: session.conversation
								? `Ask Hubio about ${session.ici?.nom ?? 'this hub'}…`
								: 'Ask Hubio Omniscient…'}
						aria-label="Message for Hubio"
						autocomplete="off"
						disabled={!session.hubio}
						onkeydown={toucheChat}
						onfocus={() => (saisie = true)}
						onblur={() => (saisie = false)}
					></textarea>
					{#if enCours && !session.brouillon.trim()}
						<button type="button" class="send" aria-label="Stop the reply" title="Stop the reply" onclick={() => session.arreter(enCours.task.id)}>
							<SquareIcon class="size-3.5" color={ink.onLight} fill={ink.onLight} data-n={n()} />
						</button>
					{:else}
						<button type="submit" class="send" disabled={!session.hubio || !session.brouillon.trim()} aria-label="Send">
							<ArrowUpIcon class="size-4" color={ink.onLight} strokeWidth={2.25} data-n={n()} />
						</button>
					{/if}
				</form>
			{:else}
				<div class="liste">
					{#each choix as r, i (r.cle)}
						{@const groupe = groupes.find((g) => g.resultats[0] === r)}
						{@const [avant, trouve, apres] = decouper(r.titre, requete)}
						{#if groupe}
							<p class={['groupe', groupe.ici && 'ici']}>{groupe.titre}</p>
						{/if}
						<button
							class={['resultat', i === sel && 'choisi']}
							onclick={() => !drag.justEnded() && agir(r)}
							onmousedown={(e) => r.member && drag.press(e, { member: r.member, label: r.titre })}
							onpointermove={() => ((sel = i), (selBougee = true))}
						>
							<span class="icone">
								{#if r.sorte === 'ask' || r.sorte === 'conversation'}
									<HubioMark />
								{:else if r.sorte === 'hub'}
									<HubIcon id={r.id ?? ''} name={r.titre} size="sm" />
								{:else if r.sorte === 'app'}
									<AppIcon id={r.id ?? ''} kind="app" size="sm" />
								{:else if r.sorte === 'thread' || r.sorte === 'agent'}
									<AppIcon id={r.id ?? ''} kind="agent" size="sm" />
								{:else if r.sorte === 'note'}
									<StickyNoteIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else if r.sorte === 'file'}
									<FileIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else if r.sorte === 'web'}
									<GlobeIcon class="size-4" color={ink.muted} data-n={n()} />
								{:else}
									{@const Icone = iconePage[r.id ?? ''] ?? SettingsIcon}
									<Icone class="size-4" color={ink.muted} data-n={n()} />
								{/if}
							</span>
							<span class="titre">{avant}<mark>{trouve}</mark>{apres}</span>
							{#if r.ici}<span class="ici-tag">you are here</span>{/if}
							{#if r.sous}<span class="sous">{r.sous}</span>{/if}
							{#if r.attente}<span class="hb-chip warn">{r.attente} to approve</span>{/if}
							<span class="quoi">
								{#if r.sorte === 'ask'}<span class="hb-kbd">Tab</span>{:else}{r.quoi}{/if}
								{#if i === sel && r.sorte !== 'ask'}<CornerDownLeftIcon class="size-3.5" color={ink.muted} data-n={n()} />{/if}
							</span>
						</button>
					{:else}
						{#if mode === 'web'}
							<p class="vide">Search the Web with {MOTEURS[moteur].nom}, or type an address. The page opens over what you were doing.</p>
						{:else}
							<p class="vide">Type to search your hubs, apps and notes, or to ask Hubio.</p>
						{/if}
					{/each}
				</div>
				<form class={['hb-float-input', saisie && 'focus']} onsubmit={(e) => e.preventDefault()}>
					{#if mode === 'web'}
						<span class="globe"><GlobeIcon class="size-4" color={ink.muted} data-n={n()} /></span>
					{:else}
						<HubioMark />
					{/if}
					<input
						bind:this={champ}
						bind:value={requete}
						placeholder={mode === 'web' ? 'Search the Web or type an address…' : 'Ask Hubio, or search hubs, apps, notes…'}
						aria-label={mode === 'web' ? 'Search the Web' : 'Ask Hubio or search'}
						autocomplete="off"
						onkeydown={clavierRecherche}
						onfocus={() => (saisie = true)}
						onblur={() => (saisie = false)}
					/>
					<span class="hb-kbd">Esc</span>
				</form>
			{/if}
		</section>

		{#if mode === 'web'}
			<!-- Chercher sur le Web : une barre seule, sans la carte des threads. -->
		{:else if tacheOuverte}
			<div class="poignee" role="separator" aria-orientation="vertical" aria-label="Resize" onpointerdown={tirer}><span></span></div>
			<section class="carte chat" style:width="{largeur}px">
				<ThreadDetail
					incruste
					task={tacheOuverte}
					pending={session.pending}
					agentName={session.nom}
					onclose={() => (thread = null)}
					onback={() => (thread = null)}
					onchange={() => session.rafraichir()}
					onopen={(id) => (thread = id)}
				/>
			</section>
		{:else}
			<section class="carte" aria-label="Threads">
				<header class="carte-entete">
					<MessagesSquareIcon class="size-3.5" color={ink.muted} data-n={n()} />
					<span class="nom">Threads</span>
					<span class="compte">{listeThreads.length}</span>
				</header>
				<div class="threads">
					{#if threadsIci.length > 0}
						<p class="groupe ici">Here · {session.ici?.nom}</p>
						<div class="ici-boite">
							{#each threadsIci as { t, e } (t.id)}
								<button class="thread" onclick={() => (thread = t.id)}>
									<span class={['point', e]}></span>
									<span class="min-w-0">
										<span class="t">{t.description}</span>
										<span class="s">{session.nom(t.agent) ?? 'Agent'} · {LIBELLE[e]}</span>
									</span>
								</button>
							{/each}
						</div>
					{/if}
					{#if threadsAilleurs.length > 0}
						{#if threadsIci.length > 0}<p class="groupe">Elsewhere</p>{/if}
						{#each threadsAilleurs as { t, e } (t.id)}
							<button class="thread" onclick={() => (thread = t.id)}>
								<span class={['point', e]}></span>
								<span class="min-w-0">
									<span class="t">{t.description}</span>
									<span class="s">{[session.nom(t.agent) ?? 'Agent', LIBELLE[e], nomHub(t.hub)].filter(Boolean).join(' · ')}</span>
								</span>
							</button>
						{/each}
					{/if}
					{#if listeThreads.length === 0}
						<p class="vide">No threads yet. Ask Hubio for something and its threads show up here.</p>
					{/if}
				</div>
			</section>
		{/if}
	</div>
{/if}

<style>
	.voile {
		position: fixed;
		inset: 0;
		z-index: 40;
		background: rgb(6 7 10 / 0.62);
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	/* A result dragged into a hub: Hubio steps aside, the hub shows. */
	.voile.dragging {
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
		z-index: 41;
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
	.duo.grand {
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
	.globe {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
	}
	.duo.tire {
		cursor: col-resize;
		user-select: none;
	}
	.modal,
	.carte {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: 1.25rem;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-panel);
		box-shadow: 0 2.5rem 5.5rem rgb(0 0 0 / 0.6);
		overflow: hidden;
	}
	.modal {
		flex: 1;
		min-width: 0;
	}
	.carte {
		flex: none;
		width: 20.5rem;
	}
	.carte.chat {
		min-width: 18.75rem;
		max-width: calc(100% - 27rem);
	}
	/* Les poignées des bords, à cheval sur le bord du modal. */
	.bord {
		position: absolute;
		top: 0;
		bottom: 0;
		z-index: 1;
		width: 1rem;
		display: grid;
		place-items: center;
		cursor: col-resize;
	}
	.bord.gauche {
		left: -1rem;
	}
	.bord.droite {
		right: -1rem;
	}
	.bord span {
		width: 0.25rem;
		height: 2.75rem;
		border-radius: 0.125rem;
		background: var(--hb-line-strong);
		opacity: 0.55;
	}
	.bord:hover span,
	.tire .bord span {
		opacity: 1;
		background: var(--hb-accent);
		box-shadow: 0 0 0 0.25rem var(--hb-accent-soft);
	}
	/* La poignée : on la tient et on glisse pour partager la largeur. */
	.duo.paire {
		gap: 0;
	}
	.poignee {
		flex: none;
		width: 1rem;
		display: grid;
		place-items: center;
		cursor: col-resize;
	}
	.poignee span {
		width: 0.25rem;
		height: 2.75rem;
		border-radius: 0.125rem;
		background: var(--hb-line-strong);
	}
	.poignee:hover span,
	.tire .poignee span {
		background: var(--hb-accent);
		box-shadow: 0 0 0 0.25rem var(--hb-accent-soft);
	}

	/* ---- Conversation ---- */
	.entete,
	.carte-entete {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.carte-entete {
		border-bottom: 0;
		padding-bottom: 0.25rem;
	}
	.nom {
		font-weight: 600;
		color: var(--hb-text);
	}
	.bascule {
		display: inline-flex;
		padding: 2px;
		margin-left: 4px;
		border-radius: 9px;
		background: var(--hb-surface);
	}
	.bascule button {
		max-width: 180px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		padding: 2px 10px;
		border-radius: 7px;
		font-size: 12.5px;
		color: var(--hb-text-2);
	}
	.bascule button.on {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
		font-weight: 500;
	}
	.compte {
		color: var(--hb-text-3);
	}
	.petit {
		height: 1.625rem;
		padding: 0 0.5rem;
		gap: 0.375rem;
		font-size: var(--hb-text-xs);
	}
	.modele {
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
	.corps {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: 1 1 auto;
		min-height: 0;
	}
	.fil {
		flex: 1 1 auto;
		display: flex;
		flex-direction: column;
		gap: 1.25rem;
		min-height: 0;
		overflow-y: auto;
		/* Colonne de lecture centrée (.hb-chat-fil du thème). */
		padding: 1.125rem max(1.375rem, calc((100% - var(--hb-chat-col)) / 2)) 1rem;
	}
	.fil > :global(*) {
		flex: none;
	}
	.fil.avec-pastilles {
		padding-bottom: 3.75rem;
	}
	.vide {
		font-size: var(--hb-text-sm);
		line-height: 1.55;
		color: var(--hb-text-3);
	}

	/* ---- Recherche ---- */
	.liste {
		flex: 1 1 auto;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		padding: 0.5rem;
	}
	.liste .vide {
		padding: 1rem 0.75rem;
	}
	.groupe {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		padding: 0.625rem 0.625rem 0.3125rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		letter-spacing: 0.02em;
		color: var(--hb-text-3);
	}
	.groupe.ici {
		color: var(--hb-accent);
	}
	.resultat {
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
	.resultat.choisi {
		background: var(--hb-surface-hover);
	}
	.icone {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
	}
	.titre {
		flex: none;
		max-width: 50%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-md);
		font-weight: 500;
		color: var(--hb-text);
	}
	.titre mark {
		background: none;
		color: var(--hb-accent);
		font-weight: 600;
	}
	.ici-tag {
		flex: none;
		padding: 0.0625rem 0.4375rem;
		border-radius: 0.375rem;
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
		font-size: 0.6875rem;
	}
	.sous {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.quoi {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		flex: none;
		margin-left: auto;
		padding-left: 0.5rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.choisi .quoi {
		color: var(--hb-text-2);
	}

	/* ---- Threads ---- */
	.threads {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 0 0 0.75rem;
	}
	.threads .groupe {
		padding: 0.75rem 1rem 0.375rem;
	}
	.threads .vide {
		padding: 0.75rem 1rem;
	}
	.ici-boite {
		margin: 0 0.5rem;
		padding: 0.125rem 0 0.375rem;
		border-radius: 0.875rem;
		border: 1px solid rgb(142 150 255 / 0.18);
		background: rgb(142 150 255 / 0.07);
	}
	.thread {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		width: 100%;
		padding: 0.5rem 1rem;
		text-align: left;
		cursor: pointer;
	}
	.ici-boite .thread {
		padding: 0.5rem 0.625rem;
	}
	.thread:hover {
		background: var(--hb-surface);
	}
	.thread .t {
		display: block;
		font-size: var(--hb-text-sm);
		line-height: 1.35;
		color: var(--hb-text);
	}
	.thread .s {
		display: block;
		margin-top: 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.point {
		flex: none;
		width: 0.5rem;
		height: 0.5rem;
		margin-top: 0.375rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.point.running {
		background: var(--hb-accent);
		box-shadow: 0 0 0 3px var(--hb-accent-soft);
	}
	.point.waiting {
		background: var(--hb-warn);
		box-shadow: 0 0 0 3px var(--hb-warn-soft);
	}
	.point.queued {
		background: transparent;
		border: 1px solid var(--hb-text-3);
	}
</style>
