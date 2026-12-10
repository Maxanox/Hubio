// Client de la session de l'accueil : hubio://shell/<action>. Les apps
// tournent dans le même moteur que l'accueil, une vue par app, que le shell
// affiche dans la zone que l'accueil lui déclare (viewport). Les fenêtres des
// apps Linux invitées (compositeur) s'ajoutent à la liste. Seul l'accueil y a
// accès, jamais une app.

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
}

export interface SystemInfo {
	hostname: string;
	uptime_s: number;
	network: { kind: 'wifi' | 'ethernet' | 'none'; interface?: string | null };
	battery: { percent: number; charging: boolean } | null;
	/** Le shell tourne dans le compositeur Hubio (fenêtres gérées). */
	compositor: boolean;
}

export class ShellError extends Error {}

async function call(action: string, id?: string | number, query = ''): Promise<any> {
	if (id !== undefined) query = '?id=' + encodeURIComponent(String(id));
	const response = await fetch('hubio://shell/' + action + query);
	const body = await response.json();
	if (!body.ok) throw new ShellError(body.error ?? 'erreur inconnue');
	return body;
}

export const shell = {
	system: async (): Promise<SystemInfo> => (await call('system')).result,
	/** Ouvre l'app au premier plan (ou la ramène devant) ; renvoie sa vue. */
	launch: async (id: string): Promise<number> => (await call('launch', id)).result.view,
	/** Les apps ouvertes, l'accueil compris. */
	windows: async (): Promise<{ available: boolean; windows: WindowInfo[] }> => {
		const body = await call('windows');
		return { available: !!body.available, windows: body.windows ?? [] };
	},
	focus: (id: number) => call('focus', id),
	close: (id: number) => call('close', id),
	/** Ramène l'accueil devant. */
	home: () => call('home'),
	/** Déclare la zone (pixels CSS de la page) où le shell affiche les apps. */
	viewport: (r: { x: number; y: number; width: number; height: number }) =>
		call(
			'viewport',
			undefined,
			`?x=${Math.round(r.x)}&y=${Math.round(r.y)}&w=${Math.round(r.width)}&h=${Math.round(r.height)}`
		)
};
