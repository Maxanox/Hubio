// Client de la session de l'accueil : hubio://shell/<action>. Le shell lance
// les apps dans leur propre fenêtre et relaie le compositeur (liste des
// fenêtres, basculer, fermer). Seul l'accueil y a accès, jamais une app.

export interface WindowInfo {
	id: number;
	title: string;
	/** Identifiant de l'app (le composant), ex. org.hubio.hello. */
	app_id: string;
	/** La fenêtre de l'accueil lui-même. */
	home: boolean;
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

async function call(action: string, id?: string | number): Promise<any> {
	const query = id === undefined ? '' : '?id=' + encodeURIComponent(String(id));
	const response = await fetch('hubio://shell/' + action + query);
	const body = await response.json();
	if (!body.ok) throw new ShellError(body.error ?? 'erreur inconnue');
	return body;
}

export const shell = {
	system: async (): Promise<SystemInfo> => (await call('system')).result,
	/** Ouvre l'app dans une nouvelle fenêtre. */
	launch: async (id: string): Promise<number> => (await call('launch', id)).result.pid,
	/** Les fenêtres ouvertes ; `available` est faux hors du compositeur Hubio. */
	windows: async (): Promise<{ available: boolean; windows: WindowInfo[] }> => {
		const body = await call('windows');
		return { available: !!body.available, windows: body.windows ?? [] };
	},
	focus: (id: number) => call('focus', id),
	close: (id: number) => call('close', id)
};
