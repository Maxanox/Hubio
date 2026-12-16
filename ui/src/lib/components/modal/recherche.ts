// Ce que Hubio propose quand on l'ouvre (Super+K) : sans rien taper, ce qui
// touche la page à l'écran, puis de quoi reprendre, des hubs et des apps ;
// en tapant, ce qui correspond, la page à l'écran d'abord. Pur : le modal
// fournit les données et sait ouvrir chaque chose.

import type { AppInfo, OsItem, RecentUse, SearchHit, Task } from '#lib';
import type { HubMember, HubSummary } from '#lib/hubs.js';
import type { Ici } from '#lib/ici.js';
import { sansBalises } from '#lib/objets.js';

export type Sorte = 'ask' | 'conversation' | 'here' | 'hub' | 'app' | 'page' | 'note' | 'file' | 'thread' | 'agent' | 'web';

export interface Resultat {
	cle: string;
	sorte: Sorte;
	titre: string;
	sous?: string;
	/** Ce que fait Entrée, à droite (« Open hub », « App »). */
	quoi: string;
	/** Pour l'icône : l'identifiant de l'app, du hub ou de l'agent. */
	id?: string;
	/** Une étiquette en accent (« you are here »). */
	ici?: boolean;
	/** Un accord attend dans ce hub. */
	attente?: number;
	/** What it is as a hub member: the line can be dragged into a hub
	 *  (#lib/drag.svelte.ts). */
	member?: HubMember;
}

export interface Groupe {
	titre: string;
	/** Le groupe de la page à l'écran : surligné. */
	ici?: boolean;
	resultats: Resultat[];
}

export interface Donnees {
	requete: string;
	ici: Ici | null;
	hubs: HubSummary[];
	/** Ce que le catalogue du cœur trouve dans tout l'OS (notes, fichiers, agents). */
	choses?: OsItem[];
	apps: AppInfo[];
	recents: RecentUse[];
	threads: Task[];
	/** Ce que l'index du cœur trouve dans le texte des conversations. */
	trouves?: SearchHit[];
	/** Il y a une conversation avec Hubio à reprendre : sa dernière demande. */
	derniere?: string;
	/** Accords en attente par hub. */
	attentes: Record<string, number>;
	agent: (id?: string) => string | undefined;
	/** Le moteur de « Search the Web » (Settings › Interface). */
	moteur?: Moteur;
}

/** Les moteurs de recherche Web proposés (Settings › Interface) : la page
 *  de leurs résultats s'ouvre en visite. Les clés sont celles du cœur
 *  (`interface.web_search`). */
export const MOTEURS = {
	duckduckgo: { nom: 'DuckDuckGo', url: 'https://duckduckgo.com/?q=' },
	google: { nom: 'Google', url: 'https://www.google.com/search?q=' },
	bing: { nom: 'Bing', url: 'https://www.bing.com/search?q=' },
	brave: { nom: 'Brave Search', url: 'https://search.brave.com/search?q=' },
	ecosia: { nom: 'Ecosia', url: 'https://www.ecosia.org/search?q=' }
} as const;
export type Moteur = keyof typeof MOTEURS;

/** L'adresse de la page des résultats pour une recherche. */
export function urlRecherche(moteur: Moteur, requete: string): string {
	return (MOTEURS[moteur] ?? MOTEURS.duckduckgo).url + encodeURIComponent(requete.trim());
}

/** Chercher sur le Web : la page des résultats, ouverte en visite. */
function resRecherche(moteur: Moteur, requete: string): Resultat {
	const q = requete.trim();
	return {
		cle: 'search:' + urlRecherche(moteur, q),
		sorte: 'web',
		titre: q,
		sous: 'Search with ' + (MOTEURS[moteur] ?? MOTEURS.duckduckgo).nom,
		quoi: 'Search'
	};
}

/** Les pages du système, cherchables comme des apps. */
export const PAGES = [
	{ id: 'settings', titre: 'Settings', route: '/settings' },
	{ id: 'agents', titre: 'Agents', route: '/agents/manage' },
	{ id: 'components', titre: 'Components', route: '/components' }
] as const;

export const sansAccents = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();

/** Le texte coupé autour de ce qui correspond, pour le surligner. */
export function decouper(texte: string, requete: string): [string, string, string] {
	const q = sansAccents(requete.trim());
	if (!q) return [texte, '', ''];
	const i = sansAccents(texte).indexOf(q);
	if (i < 0) return [texte, '', ''];
	return [texte.slice(0, i), texte.slice(i, i + q.length), texte.slice(i + q.length)];
}

/** L'adresse https que l'utilisateur a tapée, s'il en a tapé une : une
 *  adresse entière (`https://…`, ou `http://…` qu'on ouvre en https) ou un
 *  nom de site (`google.com`, `www.lisboacard.org/prices`). Un mot seul,
 *  une phrase, une adresse IP ou un nom de fichier courant n'en sont pas. */
export function adresseWeb(requete: string): string | null {
	const t = requete.trim();
	if (!t || /\s/.test(t)) return null;
	const sans = t.replace(/^https?:\/\//i, '');
	const explicite = sans.length !== t.length;
	const hote = sans.split(/[/?#]/)[0].toLowerCase();
	if (!/^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(hote)) return null;
	const fin = hote.slice(hote.lastIndexOf('.') + 1);
	if (!/^[a-z][a-z0-9-]+$/.test(fin)) return null;
	// « notes.md », « photo.jpg » : un fichier, sauf adresse écrite en entier.
	if (!explicite && /^(md|txt|pdf|jpg|jpeg|png|gif|zip|mp3|mp4|doc|docx|csv|json|toml|html|js|ts|rs|py)$/.test(fin))
		return null;
	try {
		const u = new URL('https://' + sans);
		return u.username || u.password || u.port ? null : u.href;
	} catch {
		return null;
	}
}

const nomDe = (target: string) => target.split('/').filter(Boolean).pop() ?? target;
const MAX = 4;

function etatThread(t: Task): string {
	if (t.state === 'suspended') return t.suspended === 'paused' ? 'paused' : 'waiting for you';
	if (t.state === 'running') return 'working';
	if (t.state === 'done') return 'done';
	return t.state;
}

/**
 * L'extrait d'une conversation tel qu'on le lit : les pastilles (`<Hub …>`)
 * remplacées par leur nom, une balise coupée par l'extrait retirée.
 */
export function extraitLisible(snippet: string): string {
	return sansBalises(snippet)
		.replace(/<\/?[A-Za-z][^>]*$/, '')
		.replace(/^[^<]*?\/?>/, (m) => (/[="]/.test(m) ? '' : m))
		.replace(/<\/?[A-Z][A-Za-z]*(\s[^>]*)?\/?>/g, '')
		.trim();
}

export function grouper(d: Donnees): Groupe[] {
	const q = sansAccents(d.requete.trim());
	const va = (s: string) => !q || sansAccents(s).includes(q);
	const groupes: Groupe[] = [];
	const ajouter = (titre: string, resultats: Resultat[], ici = false) => {
		if (resultats.length) groupes.push({ titre, resultats: resultats.slice(0, MAX), ici });
	};
	const hubIci = d.ici?.hub;
	const hubNom = (id?: string) => d.hubs.find((h) => h.id === id)?.name;

	const resHub = (h: HubSummary): Resultat => ({
		cle: 'hub:' + h.id,
		sorte: 'hub',
		titre: h.name,
		sous: h.live_tasks > 0 ? `${h.live_tasks} working` : h.description || undefined,
		quoi: h.id === hubIci ? 'You are here' : 'Open hub',
		id: h.id,
		ici: h.id === hubIci,
		attente: d.attentes[h.id]
	});
	const resApp = (a: AppInfo): Resultat => ({
		cle: 'app:' + a.id,
		sorte: 'app',
		titre: a.name,
		sous: a.approved ? undefined : 'rights to approve',
		quoi: a.web ? 'Web app' : 'App',
		id: a.id,
		member: { kind: 'app', target: a.id }
	});

	// Ce que la page contient (les notes et fichiers du hub ouvert).
	const ici = (d.ici?.choses ?? [])
		.filter((c) => va(c.nom))
		.map(
			(c): Resultat => ({
				cle: 'here:' + c.cle,
				sorte: c.genre === 'note' ? 'note' : c.genre === 'file' ? 'file' : 'app',
				titre: c.nom,
				sous: c.genre,
				quoi: 'Open here',
				id: c.cle
			})
		);

	if (!q) {
		if (d.ici) ajouter(`Here · ${d.ici.nom}`, ici, true);
		const reprendre: Resultat[] = [];
		if (d.derniere) {
			reprendre.push({
				cle: 'conversation',
				sorte: 'conversation',
				titre: 'Conversation with Hubio',
				sous: `“${extraitLisible(d.derniere)}”`,
				quoi: 'Continue'
			});
		}
		for (const u of d.recents) {
			if (u.kind === 'hub' && u.id !== hubIci) {
				const h = d.hubs.find((x) => x.id === u.id);
				if (h) reprendre.push(resHub(h));
			} else if (u.kind === 'app') {
				const a = d.apps.find((x) => x.id === u.id);
				if (a) reprendre.push(resApp(a));
			}
			if (reprendre.length >= 3) break;
		}
		ajouter('Continue', reprendre);
		const vus = new Set(reprendre.map((r) => r.cle));
		ajouter(
			'Hubs',
			[...d.hubs]
				.sort((a, b) => b.updated_ms - a.updated_ms)
				.map(resHub)
				.filter((r) => !vus.has(r.cle))
				.slice(0, 3)
		);
		ajouter(
			'Apps',
			d.apps
				.filter((a) => a.approved)
				.map(resApp)
				.filter((r) => !vus.has(r.cle))
				.slice(0, 3)
		);
		return groupes;
	}

	// Une adresse tapée : la page s'ouvre en visite, par-dessus (docs/visite.md).
	const versLeSite = siteTape(d.requete, d.apps, resApp);
	if (versLeSite) ajouter('On the Web', versLeSite);
	// Le nom exact d'une app (« Notes ») : les apps passent devant, Entrée
	// l'ouvre (et non un fichier qui porte le même mot).
	const appsTrouvees = d.apps.filter((a) => va(a.name)).map(resApp);
	const appsDevant = d.apps.some((a) => sansAccents(a.name) === q);
	const vuesSurLeWeb = new Set(groupes.flatMap((g) => g.resultats.map((r) => r.cle)));
	if (appsDevant) ajouter('Apps', appsTrouvees.filter((r) => !vuesSurLeWeb.has(r.cle)));
	if (d.ici) ajouter(`Here · ${d.ici.nom}`, ici, true);
	// Les hubs : ceux dont le nom contient la recherche, et ceux que le
	// catalogue du cœur trouve par un nom approchant (« math course » →
	// « Maths courses »), dans son ordre.
	const parCatalogue = (d.choses ?? []).filter((c) => c.kind === 'hub').map((c) => c.ref.slice('hub:'.length));
	const rang = (id: string) => {
		const i = parCatalogue.indexOf(id);
		return i < 0 ? parCatalogue.length : i;
	};
	ajouter(
		'Hubs',
		d.hubs
			.filter((h) => va(h.name) || va(h.description) || parCatalogue.includes(h.id))
			// Le hub où l'on est passe devant.
			.sort((a, b) => Number(b.id === hubIci) - Number(a.id === hubIci) || rang(a.id) - rang(b.id))
			.map(resHub)
	);
	// Les notes et fichiers de tout l'OS, trouvés par le catalogue du cœur :
	// dans leur hub s'ils en ont un, sinon dans Notes.
	const dedans: Resultat[] = [];
	for (const c of d.choses ?? []) {
		if (c.kind !== 'note' && c.kind !== 'file') continue;
		const chemin = c.ref.slice(c.kind.length + 1);
		// Ce que le hub à l'écran contient est déjà sous « Here ».
		if (hubIci && c.hubs?.some((h) => h.id === hubIci)) continue;
		const h = c.hubs?.[0];
		// Trouvé par son contenu : l'extrait dit pourquoi.
		const extrait = c.snippet ? ` · “${c.snippet}”` : '';
		if (h) {
			dedans.push({
				// Une note du hub s'ouvre seule, dans son onglet (Notes, sur elle).
				cle: `in:${h.id}:${c.kind}:${chemin}`,
				sorte: c.kind,
				titre: c.title,
				sous: `${c.kind} · ${h.name}${extrait}`,
				quoi: 'Open in hub',
				id: h.id,
				member: { kind: c.kind, target: chemin }
			});
		} else if (c.kind === 'note') {
			dedans.push({
				cle: 'note:' + chemin,
				sorte: 'note',
				titre: c.title,
				sous: 'note' + extrait,
				quoi: 'Open Notes',
				id: 'org.hubio.notes',
				member: { kind: 'note', target: chemin }
			});
		} else {
			// Un fichier hors de tout hub : Hubio sait le lire.
			dedans.push({
				// Un nom qui n'est pas de l'utilisateur n'entre pas dans sa
				// demande : Hubio reçoit la référence.
				cle: 'ask-file:' + (c.labels.untrusted ? `<Item id="${c.id}"/>` : chemin),
				sorte: 'file',
				titre: c.title,
				sous: chemin.slice(0, chemin.lastIndexOf('/')) + extrait,
				quoi: 'Ask Hubio',
				member: { kind: 'file', target: chemin }
			});
		}
	}
	ajouter('Notes and files', dedans);
	if (!appsDevant) ajouter('Apps', appsTrouvees.filter((r) => !vuesSurLeWeb.has(r.cle)));
	// Ce que les apps ont donné à chercher : l'app s'ouvre.
	ajouter(
		'In apps',
		(d.choses ?? [])
			.filter((c) => c.kind === 'item')
			.map((c) => ({
				cle: 'app-item:' + c.ref.slice(5),
				sorte: 'app' as const,
				titre: c.title,
				sous: d.apps.find((a) => a.id === c.scope)?.name ?? c.scope,
				quoi: 'Open app',
				id: c.scope
			}))
	);
	ajouter(
		'Agents',
		(d.choses ?? [])
			.filter((c) => c.kind === 'agent')
			.map((c) => ({
				cle: 'agent:' + c.ref.slice(6),
				sorte: 'agent' as const,
				titre: c.title,
				sous: c.origin === 'system' ? undefined : c.origin === 'user' ? 'yours' : 'installed',
				quoi: 'Agent',
				id: c.ref.slice(6),
				member: { kind: 'agent' as const, target: c.ref.slice(6) }
			}))
	);
	ajouter(
		'Pages',
		PAGES.filter((p) => va(p.titre)).map((p) => ({
			cle: 'page:' + p.id,
			sorte: 'page' as const,
			titre: p.titre,
			quoi: 'Page',
			id: p.id
		}))
	);
	ajouter(
		'Threads',
		d.threads
			.filter((t) => t.follows === undefined && va(t.description))
			.sort((a, b) => Number(b.hub === hubIci && !!hubIci) - Number(a.hub === hubIci && !!hubIci) || b.id - a.id)
			.map((t) => ({
				cle: 'thread:' + t.id,
				sorte: 'thread' as const,
				titre: t.description,
				sous: [d.agent(t.agent), etatThread(t), hubNom(t.hub)].filter(Boolean).join(' · '),
				quoi: 'Thread',
				id: t.agent
			}))
	);
	// Dans le texte des conversations (demandes et réponses) : ce qui n'est
	// pas déjà sorti par son titre.
	const dejaLa = new Set(groupes.flatMap((g) => g.resultats.map((r) => r.cle)));
	ajouter(
		'In conversations',
		(d.trouves ?? [])
			.map(
				(t): Resultat =>
					t.thread === null
						? {
								cle: 'found:hubio',
								sorte: 'conversation',
								titre: 'Conversation with Hubio',
								sous: `${t.from === 'user' ? 'You' : 'Hubio'}: “${extraitLisible(t.snippet)}”`,
								quoi: 'Continue'
							}
						: {
								cle: 'thread:' + t.thread,
								sorte: 'thread',
								titre: t.about ?? 'Thread',
								sous: `${t.from === 'user' ? 'You' : t.from === 'hubio' ? 'Hubio' : (t.agent_name ?? 'Agent')}: “${extraitLisible(t.snippet)}”`,
								quoi: 'Thread',
								id: t.agent ?? undefined
							}
			)
			.filter((r) => !dejaLa.has(r.cle))
	);
	// En dernier, chercher sur le Web ce qu'on a tapé (sans prendre la place
	// d'une adresse, déjà proposée en tête).
	if (!versLeSite && d.moteur) ajouter('On the Web', [resRecherche(d.moteur, d.requete)]);
	return groupes;
}

/** Une adresse tapée : la visite du site, et les apps Web installées de ce
 *  site (« youtube.com » ouvre l'app YouTube d'abord). Null sans adresse. */
function siteTape(requete: string, apps: AppInfo[], resApp: (a: AppInfo) => Resultat): Resultat[] | null {
	const adresse = adresseWeb(requete);
	if (!adresse) return null;
	const hote = (u: string) => {
		try {
			return new URL(u.includes('://') ? u : 'https://' + u).hostname.replace(/^www\./, '');
		} catch {
			return '';
		}
	};
	const site = hote(adresse);
	const duSite = (h: string) => !!site && (h === site || h.endsWith('.' + site));
	const sesApps = apps.filter((a) => a.web && duSite(hote(a.web))).map(resApp);
	const visite: Resultat = {
		cle: 'visit:' + adresse,
		sorte: 'web',
		titre: 'Visit ' + new URL(adresse).hostname,
		sous: adresse.length > 60 ? adresse.slice(0, 60) + '…' : adresse,
		quoi: 'Visit'
	};
	// Une page précise du site (une vidéo) : la visite d'abord.
	const racine = new URL(adresse).pathname === '/' && !new URL(adresse).search;
	return racine ? [...sesApps, visite] : [visite, ...sesApps];
}

/**
 * Super+T, chercher sur le Web : une adresse tapée s'ouvre en visite (ou dans
 * l'app Web du site) ; le reste se cherche avec le moteur choisi, la page des
 * résultats en visite par-dessus. Les apps Web dont le nom correspond suivent
 * (« youtube » : l'app YouTube). « Ask Hubio » (Tab) est ajouté par le modal.
 */
export function grouperWeb(d: { requete: string; apps: AppInfo[]; moteur: Moteur }): Groupe[] {
	const q = sansAccents(d.requete.trim());
	if (!q) return [];
	const groupes: Groupe[] = [];
	const resApp = (a: AppInfo): Resultat => ({
		cle: 'app:' + a.id,
		sorte: 'app',
		titre: a.name,
		sous: a.approved ? a.web?.replace(/^https?:\/\//, '').replace(/\/$/, '') : 'rights to approve',
		quoi: 'Web app',
		id: a.id
	});
	const site = siteTape(d.requete, d.apps, resApp);
	if (site) groupes.push({ titre: 'Go to', resultats: site.slice(0, MAX) });
	else groupes.push({ titre: 'Search the Web', resultats: [resRecherche(d.moteur, d.requete)] });
	const vues = new Set(groupes.flatMap((g) => g.resultats.map((r) => r.cle)));
	const webApps = d.apps
		.filter((a) => a.web && sansAccents(a.name).includes(q))
		.map(resApp)
		.filter((r) => !vues.has(r.cle))
		.slice(0, MAX);
	if (webApps.length) groupes.push({ titre: 'Web apps', resultats: webApps });
	return groupes;
}
