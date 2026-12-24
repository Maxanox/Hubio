// Client de la session de l'accueil : hubio://shell/<action>. Les apps
// tournent dans le même moteur que l'accueil, une vue par app, que le shell
// affiche dans la zone que l'accueil lui déclare (viewport). Les fenêtres des
// apps Linux invitées (compositeur) s'ajoutent à la liste. Seul l'accueil y a
// accès, jamais une app.

import { core } from './core.js';

/** A part of the screen (CSS pixels). */
export interface Rect {
	x: number;
	y: number;
	width: number;
	height: number;
}

export interface WindowInfo {
	id: number;
	title: string;
	/** Identifiant de l'app (le composant), ex. org.hubio.hello. */
	app_id: string;
	/** L'accueil lui-même (id 0). */
	home: boolean;
	/** Une app Linux invitée, dans sa fenêtre Wayland. */
	guest?: boolean;
	focused: boolean;
	/** Ouverte comme vue de ce hub (droits réduits au hub). */
	hub?: string;
	/** La ressource ouverte seule (une note du hub). */
	open?: string;
	/** La colonne où l'on lit ou écrit, que l'app déclare (pixels CSS de sa vue). */
	content?: { x: number; width: number };
	/** L'app sait flotter (table [pip] de son manifeste) : ses tailles, en pixels CSS. */
	pip?: { width: number; height: number; min_width: number; min_height: number };
	/** Elle flotte, dans ce cadre (pixels CSS de l'accueil, barre de titre comprise). */
	floating?: FloatFrame;
	/** It is beside what the home page shows, there (docs/cote-a-cote.md). */
	beside?: Rect | null;
	/** A Web page of a hub's Web tab (app_id WEB_PAGE_APP), not an app. */
	web?: WebPageInfo;
	/** The first error the app did not catch, in its own words. */
	error?: string | null;
	/** The version of the app it runs. */
	version?: string;
	/** What the app has open, and what else it could show (the breadcrumb). */
	trail?: AppTrail | null;
}

/** Said by the app itself (`hubio.trail`, docs/ecrire-une-app.md). */
export interface AppTrail {
	open?: string | null;
	title?: string | null;
	items: { id: string; title: string }[];
	/** The words of its "new" entry. */
	add?: string | null;
}

/** The pseudo app id of a Web page open in a hub's Web tab. */
export const WEB_PAGE_APP = 'org.hubio.web';

/** A Web page of a hub's Web tab, as the shell follows it. The site is
 *  computed by the shell from the page's address, never from what the page
 *  displays. */
/** What a Web page shows, read for Hubio: text from the site. */
export interface PageText {
	pending?: boolean;
	ok?: boolean;
	/** The address the page itself gave. */
	url?: string;
	selection?: string;
	text?: string;
	truncated?: boolean;
}

/** What to write in an input of a page: the first of `values` it takes. */
export interface FormFill {
	i: number;
	key: string;
	values: string[];
}

/** An input of a page, and its place in the page's view (CSS pixels). The
 *  core reads the rest (`web_form_match`). */
export interface PageInput {
	i: number;
	key: string;
	form: number;
	tag: string;
	filled: boolean;
	x: number;
	y: number;
	w: number;
	h: number;
}

/** The page's answer to `pageForm` (its inputs) or `pageFill` (`done`: the
 *  ranks written). Data from the site. */
export interface FormAnswer {
	pending?: boolean;
	ok?: boolean;
	lang?: string;
	/** The rank of the input that has the keyboard, -1 for none. */
	focus?: number;
	inputs?: PageInput[];
	done?: number[];
}

export interface WebPageInfo {
	/** The address on screen; empty until the first page shows. */
	url: string;
	host: string | null;
	/** The registrable domain, e.g. lisboacard.org. */
	site: string | null;
	/** How big the site is shown, in percent. */
	zoom: number;
	/** The address asked for, until its page shows. */
	pending_url: string | null;
	pending_host: string | null;
	title: string | null;
	can_go_back: boolean;
	can_go_forward: boolean;
	loading: boolean;
	/** How many loads started here: a quick reload shows only in this. */
	loads: number;
	/** Its id in the core's list of pages (`core.webPages`), if it has one. */
	page?: string | null;
	/** The sites its main frame has shown (sign-in hops included). */
	sites?: string[];
	/** Whether its certificate is valid; null: the site never answered. */
	proven?: boolean | null;
}

/** Le cadre d'une app qui flotte : l'accueil y dessine la barre de titre
 *  (`bar` pixels en haut), le bord et la poignée ; le shell y met l'app et
 *  arrondit les coins. */
export interface FloatFrame {
	x: number;
	y: number;
	width: number;
	height: number;
	bar: number;
}

/** Une page Web en visite : ouverte par-dessus l'endroit où l'on est, sans
 *  navigateur. Le shell dit chez qui l'on est (`site`, `host`) d'après
 *  l'adresse de la page, jamais d'après ce qu'elle affiche. */
export interface VisitInfo {
	id: number;
	url: string;
	/** L'hôte de la page, ex. www.lisboacard.org. */
	host: string | null;
	/** Le site (domaine enregistrable), ex. lisboacard.org. */
	site: string | null;
	/** L'hôte demandé, tant que sa page n'est pas affichée : `host` reste
	 *  celui de la page qu'on voit (ou rien). */
	pending_host: string | null;
	/** Vrai sur un site gardé comme app Web : là, rien n'est oublié. */
	kept: boolean;
	/** La page a cessé de répondre : la feuille propose de la recharger. */
	crashed: boolean;
	/** Whether its certificate is valid; null: the site never answered. */
	proven?: boolean | null;
	title: string | null;
	can_go_back: boolean;
	can_go_forward: boolean;
	loading: boolean;
	/** How big the site is shown, in percent. */
	zoom: number;
	/** How many loads started here: a quick reload shows only in this. */
	loads: number;
	/** Le cadre que l'accueil lui a donné (bandeau compris). */
	frame: FloatFrame | null;
}

/** Vrai pour une adresse qui s'ouvre en visite : une page https. */
export function visitable(url: string | null | undefined): url is string {
	if (!url || !/^https:\/\//i.test(url)) return false;
	try {
		const u = new URL(url);
		return u.protocol === 'https:' && !u.username && !u.password && u.hostname.includes('.');
	} catch {
		return false;
	}
}

/** Où ouvrir une app : seule (rien), ou comme vue d'un hub, sur une ressource. */
export interface LaunchIn {
	hub?: string;
	open?: string;
	/** Un repère de l'app (une ligne de son widget) : `?item=` dans son adresse. */
	item?: string;
}

/** La vue déjà ouverte pour cette app à cet endroit, s'il y en a une. */
export function findView(windows: WindowInfo[], app: string, where: LaunchIn = {}): WindowInfo | undefined {
	return windows.find(
		(w) => !w.home && w.app_id === app && (w.hub ?? '') === (where.hub ?? '') && (w.open ?? '') === (where.open ?? '')
	);
}

export interface SystemInfo {
	hostname: string;
	uptime_s: number;
	network: { kind: 'wifi' | 'ethernet' | 'none'; interface?: string | null };
	battery: { percent: number; charging: boolean } | null;
	/** Le shell tourne dans le compositeur Hubio (fenêtres gérées). */
	compositor: boolean;
}

/** The machine itself; what it doesn't have is null. */
export interface MachineInfo {
	sound: { percent: number; muted: boolean } | null;
	/** The screen's, in percent. */
	brightness: number | null;
	wifi: { on: boolean; name: string | null } | null;
	/** Hubio may put it to sleep, restart it, shut it down. */
	power: boolean;
}
export interface WifiNetwork {
	name: string;
	signal: number;
	secured: boolean;
	connected: boolean;
	/** Joined before: no password to give. */
	known: boolean;
}
export interface MachineLoad {
	/** Percent of the whole processor. */
	processor: number;
	/** Used, whole (bytes). */
	memory: [number, number];
	disk: [number, number] | null;
	busiest: { name: string; processor: number; memory: number }[];
}
/** A file a page of the Web gave (crates/hubio-shell/src/downloads.rs). */
export interface Download {
	id: number;
	name: string;
	/** The site, or the app. */
	from: string;
	total: number | null;
	received: number;
	/** A document the user followed a link to, to read more than to keep. */
	read: boolean;
	state: 'coming' | 'done' | 'failed' | 'stopped';
	/** Where it is, once there. */
	path?: string;
	why?: string;
}

export interface PageOption {
	id: number;
	label: string;
	disabled: boolean;
}
export type PageMenuItem =
	| 'back'
	| 'forward'
	| 'reload'
	| 'copy_link'
	| 'open_link'
	| 'copy_image_link'
	| 'open_image'
	| 'cut'
	| 'copy'
	| 'paste'
	| 'select_all';
/** What a page asks the person (crates/hubio-shell/src/engine/asks.rs). */
export type PageAsk = {
	ask: number;
	/** 0: the home page itself. */
	view: number;
	/** The site, or the app. Said by the shell, never by the page. */
	from: string | null;
	/** What it is about, in the pixels of the home page. */
	at?: { x: number; y: number; width: number; height: number };
} & (
	| { kind: 'select'; options: (PageOption | { group: string; options: PageOption[] })[]; selected: number[]; multiple: boolean }
	| { kind: 'menu'; items: PageMenuItem[]; link: string | null; image: string | null }
	| { kind: 'dialog'; what: 'alert' | 'confirm' | 'prompt'; message: string; value: string | null }
	| { kind: 'files'; multiple: boolean; endings: string[] }
	| { kind: 'color'; value: string }
	| { kind: 'sign_in'; host: string; wrong: boolean }
);

export type MachineSetting = 'volume' | 'brightness' | 'muted' | 'wifi' | 'network' | 'power';

/** Une app Linux livrée avec le système (ex. Steam dans gamescope), que le
 *  compositeur lance dans sa propre fenêtre. */
export interface NativeApp {
	id: string;
	name: string;
	description: string;
	/** `games` pour un lanceur de jeux. */
	category?: string;
	running: boolean;
}

/** Un jeu de la bibliothèque Steam, lu dans les fichiers de Steam. */
export interface Game {
	/** L'identifiant Steam (appid). */
	id: number;
	name: string;
	/** Taille sur le disque, en octets. */
	size: number;
	/** Prêt à être lancé. */
	installed: boolean;
	/** Steam doit le mettre à jour (ou le télécharge). */
	update: boolean;
	/** Téléchargement en cours : octets reçus, attendus. */
	download?: [number, number];
	/** Dernière partie (secondes depuis 1970), 0 si jamais lancé. */
	last_played: number;
	/** Temps de jeu, en minutes. */
	minutes: number;
	/** Images disponibles dans le cache de Steam. */
	art: ('cover' | 'hero' | 'logo' | 'header')[];
	/** Index de la bibliothèque (dossier) où il est installé. */
	library: number;
}

export interface SteamLibrary {
	/** Steam a été lancé au moins une fois. */
	found: boolean;
	/** Un compte est connecté (temps de jeu disponible). */
	signed_in: boolean;
	games: Game[];
	libraries: { path: string; free?: number; total?: number }[];
}

/** Something copied earlier; `text` is its start. */
export interface Clip {
	id: number;
	text: string;
	characters: number;
	lines: number;
	at_ms: number;
}

export class ShellError extends Error {}

async function call(action: string, id?: string | number, query = ''): Promise<any> {
	if (id !== undefined) query = '?id=' + encodeURIComponent(String(id));
	const response = await fetch('hubio://shell/' + action + query);
	const body = await response.json();
	if (!body.ok) throw new ShellError(body.error ?? 'unknown error');
	return body;
}

export const shell = {
	system: async (): Promise<SystemInfo> => (await call('system')).result,
	machine: async (): Promise<MachineInfo> => (await call('machine')).result,
	machineLoad: async (): Promise<MachineLoad> => (await call('machine_load')).result,
	/** The sound of a timer or a reminder. */
	chime: () => call('machine_chime'),
	/** The networks around; `scan` looks again (a few seconds). */
	wifiNetworks: async (scan = false): Promise<WifiNetwork[]> =>
		(await call('machine_wifi', undefined, scan ? '?scan=1' : '')).result,
	machineSet: (what: MachineSetting, to: string | number, password?: string) =>
		call(
			'machine_set',
			undefined,
			`?what=${what}&to=${encodeURIComponent(String(to))}` +
				(password !== undefined ? '&password=' + encodeURIComponent(password) : '')
		),
	/** Ouvre l'app au premier plan (ou la ramène devant) ; renvoie sa vue.
	 *  Avec `hub`, comme vue de ce hub (l'app doit le savoir : table [hub]). */
	launch: async (id: string, where: LaunchIn = {}): Promise<number> => {
		let query = '?id=' + encodeURIComponent(id);
		if (where.hub) query += '&hub=' + encodeURIComponent(where.hub);
		if (where.hub && where.open) query += '&open=' + encodeURIComponent(where.open);
		if (where.item) query += '&item=' + encodeURIComponent(where.item);
		return (await call('launch', undefined, query)).result.view;
	},
	/** Les apps ouvertes, l'accueil compris. */
	windows: async (): Promise<{ available: boolean; windows: WindowInfo[]; visit: VisitInfo | null; downloads: Download[]; icons: Record<string, number> }> => {
		const body = await call('windows');
		return { available: !!body.available, windows: body.windows ?? [], visit: body.visit ?? null, downloads: body.downloads ?? [], icons: body.icons ?? {} };
	},
	/** Ouvre une page Web en visite, par-dessus le reste (ou charge ce lien
	 *  dans la visite déjà ouverte). Seulement une page https. */
	visit: async (url: string): Promise<number> =>
		(await call('visit', undefined, '?url=' + encodeURIComponent(url))).result.view,
	/** Dit au shell où l'accueil dessine la feuille de la visite. */
	visitFrame: (f: FloatFrame) => {
		const r = (n: number) => Math.round(n);
		return call('visit_frame', undefined, `?x=${r(f.x)}&y=${r(f.y)}&w=${r(f.width)}&h=${r(f.height)}&bar=${r(f.bar)}`);
	},
	visitNav: (action: 'back' | 'forward' | 'reload') => call('visit_nav', undefined, '?do=' + action),
	/** Ferme la visite : le shell oublie ce que ses sites ont gardé. */
	visitClose: () => call('visit_close'),
	/** Opens a Web page (https only) in front, as a page of this hub's Web tab. */
	pageOpen: async (url: string, hub?: string, page?: string): Promise<number> =>
		(
			await call(
				'page_open',
				undefined,
				'?url=' +
					encodeURIComponent(url) +
					(hub ? '&hub=' + encodeURIComponent(hub) : '') +
					(page ? '&page=' + encodeURIComponent(page) : '')
			)
		).result.view,
	/** Forget the Web sites nothing keeps any more (after closing pages
	 *  that had no view). */
	webSweep: () => call('web_sweep'),
	/** Loads another address in the Web page `id`. */
	pageLoad: (id: number, url: string) => call('page_load', undefined, `?id=${id}&url=${encodeURIComponent(url)}`),
	pageNav: (id: number, action: 'back' | 'forward' | 'reload') => call('page_nav', undefined, `?id=${id}&do=${action}`),
	/** The Web page `id` moved to another hub (`""`: Home's Web tab). */
	pageHub: (id: number, hub: string) =>
		call('page_hub', undefined, `?id=${id}` + (hub ? '&hub=' + encodeURIComponent(hub) : '')),
	/** Draws a widget draft out of sight (`null`: no more). */
	draftLoad: (draft: string | null) => call('draft_load', undefined, draft ? '?draft=' + encodeURIComponent(draft) : ''),
	/** The page of the draft has drawn it: its picture can be taken. */
	draftReady: (draft: string) => call('draft_ready', undefined, '?draft=' + encodeURIComponent(draft)),
	/** Asks the engine to read what the Web page `id` shows (lot W4). */
	pageRead: (id: number) => call('page_read', id),
	/** What it showed, once read; `{pending: true}` until then. */
	pageText: async (id: number): Promise<PageText> => (await call('page_text', id)).result,
	/** Lists the inputs of the Web page or visit `id` (docs/web.md); the
	 *  number to ask its answer with. */
	pageForm: async (id: number): Promise<number> => (await call('page_form', id)).result.read,
	/** Writes in them, if the page is still on the site of `url`; `clear`
	 *  takes back what was written. */
	pageFill: async (id: number, url: string, items: FormFill[], clear = false): Promise<number> =>
		(
			await call(
				'page_fill',
				undefined,
				`?id=${id}&url=${encodeURIComponent(url)}&items=${encodeURIComponent(JSON.stringify(items))}${clear ? '&clear=1' : ''}`
			)
		).result.read,
	pageFormAnswer: async (read: number): Promise<FormAnswer> => (await call('page_form_answer', read)).result,
	/** The home page draws itself over this part of the app zone (CSS
	 *  pixels) and gets its clicks; `null`: nowhere. */
	overlay: (r: { x: number; y: number; width: number; height: number } | null) =>
		call(
			'overlay',
			undefined,
			r ? `?x=${Math.round(r.x)}&y=${Math.round(r.y)}&w=${Math.round(r.width)}&h=${Math.round(r.height)}` : ''
		),
	/** The home page draws itself there (CSS pixels) over everything, for what
	 *  a page asks, and has every click and key; `null`: no more. `dim`: how
	 *  much the rest darkens. */
	/** Looks for words in a page of the Web (FindBar.svelte). */
	find: (view: number, words: string, go: '' | 'next' | 'prev' | 'close') =>
		call('find', undefined, `?view=${view}&go=${go}&words=${encodeURIComponent(words)}`),
	/** Where the bar that finds words is, over the page; null: nowhere. */
	findBar: (r: Rect | null) =>
		call('find_bar', undefined, r ? `?x=${r.x}&y=${r.y}&w=${r.width}&h=${r.height}` : ''),
	/** The site of this page bigger, smaller, or at its own size. */
	/** Only the article of this page, or the page again (`__hubioReader`
	 *  says which). */
	reader: (view: number) => call('reader', undefined, `?view=${view}`),
	/** Shows this in the app, as chosen in the breadcrumb (null: its list). */
	trail: (view: number, id: string | null, add = false) =>
		call('trail', undefined, `?view=${view}${id === null ? '' : `&id=${encodeURIComponent(id)}`}${add ? '&add=1' : ''}`),
	zoom: (view: number, to: 'in' | 'out' | 'reset') => call('zoom', undefined, `?view=${view}&do=${to}`),
	/** Where the home page is drawn over everything, with every click and key;
	 *  `beside`: a second card next to it. null: nowhere any more. */
	popup: (
		r: Rect | null,
		{ beside, dim = 0, radius = 12, back = false }: { beside?: Rect; dim?: number; radius?: number; back?: boolean } = {}
	) =>
		call(
			'popup',
			undefined,
			r ? `?x=${r.x}&y=${r.y}&w=${r.width}&h=${r.height}&dim=${dim}&radius=${radius}` + (beside ? `&x2=${beside.x}&y2=${beside.y}&w2=${beside.width}&h2=${beside.height}` : '') : back ? '?back=1' : ''
		),
	/** The answer to what a page asked; nothing: closed without choosing. */
	pageAnswer: (ask: number, value?: unknown) =>
		call('page_answer', undefined, `?ask=${ask}` + (value === undefined ? '' : '&value=' + encodeURIComponent(JSON.stringify(value)))),
	/** The files chosen for a page (`~/` paths): it gets copies of them. */
	pageFiles: (ask: number, paths: string[]) =>
		call('page_files', undefined, `?ask=${ask}&paths=${encodeURIComponent(JSON.stringify(paths))}`),
	downloadStop: (id: number) => call('download_stop', id),
	/** Takes it from the list (all that ended, without `id`); the file stays. */
	downloadForget: (id?: number) => call('download_forget', id),
	/** The home page draws itself over this part of the Web page or visit
	 *  `id`, as a popup with rounded corners, and gets its clicks; `arrows`,
	 *  `enter`: those keys too. The page keeps the keyboard. `null`: closed. */
	fieldPopup: (p: { id: number; x: number; y: number; width: number; height: number; arrows: boolean; enter: boolean } | null) =>
		call(
			'field-popup',
			undefined,
			p
				? `?id=${p.id}&x=${Math.round(p.x)}&y=${Math.round(p.y)}&w=${Math.round(p.width)}&h=${Math.round(p.height)}&arrows=${p.arrows ? 1 : 0}&enter=${p.enter ? 1 : 0}`
				: ''
		),
	/** Les apps Linux du système (vide hors du compositeur Hubio). */
	nativeApps: async (): Promise<NativeApp[]> => (await call('native_apps')).result ?? [],
	/** Lance une app Linux du système par son identifiant. */
	launchNative: async (id: string) => {
		const r = await call('launch_native', id);
		core.noteUse('native', id).catch(() => {});
		return r;
	},
	/** La bibliothèque Steam (vide si Steam n'a jamais été lancé). */
	games: async (): Promise<SteamLibrary> => (await call('games')).result,
	/** Lance un jeu dans Steam (qui démarre dans gamescope s'il le faut). */
	launchGame: (id: number) => call('launch_game', id),
	/** L'adresse d'une image d'un jeu (cache d'images de Steam). */
	gameArt: (id: number, kind: Game['art'][number]) => `hubio://shell/game_art?id=${id}&kind=${kind}`,
	/** Keeps something for the next start (#lib/kept.ts). */
	keep: (name: string, value: string) => call('keep', undefined, '?' + new URLSearchParams({ name, value })),
	/** Takes a picture of the screen; `__hubioCapture` gives its id. */
	capture: () => call('capture'),
	/** The whole picture, frozen. */
	captureShown: (id: number) => `hubio://shell/capture_shown?id=${id}`,
	/** Copies this part of it (each side from 0 to 1); `save`: also saved
	 *  under this name, and its path is returned. */
	captureKeep: async (id: number, r: Rect, save?: string): Promise<string | null> =>
		(
			await call(
				'capture_keep',
				undefined,
				`?id=${id}&x=${r.x}&y=${r.y}&w=${r.width}&h=${r.height}` + (save ? '&save=' + encodeURIComponent(save) : '')
			)
		).result.path,
	captureDrop: (id: number) => call('capture_drop', id),
	/** Puts this text in the clipboard. */
	copy: (text: string) => call('copy', undefined, '?text=' + encodeURIComponent(text)),
	/** What was copied lately, latest first (in memory only). */
	clips: async (): Promise<{ on: boolean; clips: Clip[] }> => (await call('clips')).result,
	/** Copies something of that list again. */
	copyClip: (id: number) => call('copy', id),
	/** Forgets one copy, or all of them. */
	forgetClip: (id?: number) => call('clip_forget', id),
	/** Pastes in the page in front, where its cursor is. */
	paste: () => call('paste'),
	focus: (id: number) => call('focus', id),
	close: (id: number) => call('close', id),
	/** Ramène l'accueil devant. */
	home: () => call('home'),
	/** Fait flotter l'app (sans cadre : en bas à droite, à sa taille de
	 *  départ), ou déplace son cadre. Renvoie le cadre retenu (taille
	 *  minimale appliquée). */
	float: async (id: number, frame?: FloatFrame): Promise<FloatFrame> => {
		let query = '?id=' + id;
		if (frame) {
			const r = (n: number) => Math.round(n);
			query += `&x=${r(frame.x)}&y=${r(frame.y)}&w=${r(frame.width)}&h=${r(frame.height)}&bar=${r(frame.bar)}`;
		}
		return (await call('float', undefined, query)).result;
	},
	/** Puts an app beside what the home page shows, there, or moves it. */
	beside: (id: number, r: Rect) =>
		call('beside', undefined, `?id=${id}&x=${Math.round(r.x)}&y=${Math.round(r.y)}&w=${Math.round(r.width)}&h=${Math.round(r.height)}`),
	/** Settings › Shortcuts enregistre une touche : le shell laisse passer
	 *  ses raccourcis jusqu'à la page (`on`), puis les reprend. */
	pauseShortcuts: (paused: boolean) => call('shortcuts_paused', undefined, paused ? '?on=1' : ''),
	/** L'app ne flotte plus et revient au premier plan. */
	unfloat: (id: number) => call('float', undefined, `?id=${id}&off=1`),
	/** How Hubio looks, for every app (Settings › Appearance). */
	appearance: (light: boolean, tokens: Record<string, string>) =>
		call(
			'appearance',
			undefined,
			`?theme=${light ? 'light' : 'dark'}&tokens=${encodeURIComponent(JSON.stringify(tokens))}`
		),
	/** Déclare la zone (pixels CSS de la page) où le shell affiche les apps. */
	viewport: (r: { x: number; y: number; width: number; height: number }) =>
		call(
			'viewport',
			undefined,
			`?x=${Math.round(r.x)}&y=${Math.round(r.y)}&w=${Math.round(r.width)}&h=${Math.round(r.height)}`
		)
};
