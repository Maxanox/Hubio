// Client de la session de l'accueil : hubio://shell/<action>. Les apps
// tournent dans le même moteur que l'accueil, une vue par app, que le shell
// affiche dans la zone que l'accueil lui déclare (viewport). Les fenêtres des
// apps Linux invitées (compositeur) s'ajoutent à la liste. Seul l'accueil y a
// accès, jamais une app.

import { core } from './core.js';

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

/** Où ouvrir une app : seule (rien), ou comme vue d'un hub, sur une ressource. */
export interface LaunchIn {
	hub?: string;
	open?: string;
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
	/** Ouvre l'app au premier plan (ou la ramène devant) ; renvoie sa vue.
	 *  Avec `hub`, comme vue de ce hub (l'app doit le savoir : table [hub]). */
	launch: async (id: string, where: LaunchIn = {}): Promise<number> => {
		let query = '?id=' + encodeURIComponent(id);
		if (where.hub) query += '&hub=' + encodeURIComponent(where.hub);
		if (where.hub && where.open) query += '&open=' + encodeURIComponent(where.open);
		return (await call('launch', undefined, query)).result.view;
	},
	/** Les apps ouvertes, l'accueil compris. */
	windows: async (): Promise<{ available: boolean; windows: WindowInfo[] }> => {
		const body = await call('windows');
		return { available: !!body.available, windows: body.windows ?? [] };
	},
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
	/** Cache les apps qui flottent (Hubio ouvert par-dessus tout), ou les ramène. */
	hideFloating: (hidden: boolean) => call('float_hidden', undefined, hidden ? '?on=1' : ''),
	/** L'app ne flotte plus et revient au premier plan. */
	unfloat: (id: number) => call('float', undefined, `?id=${id}&off=1`),
	/** Déclare la zone (pixels CSS de la page) où le shell affiche les apps. */
	viewport: (r: { x: number; y: number; width: number; height: number }) =>
		call(
			'viewport',
			undefined,
			`?x=${Math.round(r.x)}&y=${Math.round(r.y)}&w=${Math.round(r.width)}&h=${Math.round(r.height)}`
		)
};
