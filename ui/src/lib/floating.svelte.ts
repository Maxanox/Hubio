// Les apps ouvertes vues par l'accueil, et celles qui flottent (picture-in-
// picture) : petites fenêtres par-dessus le reste, que l'accueil encadre
// (barre de titre, bord, poignée) et que le shell compose avec des coins
// arrondis. Un seul sondage, tenu par le layout (`watch`), partagé par la
// barre du haut (bouton Float) et les cadres.

import { pulse } from './pulse.svelte.js';
import { shell, type Download, type FloatFrame, type VisitInfo, type WindowInfo } from './shell.js';

class Windows {
	/** Les vues ouvertes (l'accueil compris), au dernier sondage. */
	list = $state<WindowInfo[]>([]);
	/** Le cadre que l'accueil impose pendant un geste (déplacer, agrandir),
	 *  avant que le shell ne le confirme : id de la vue → cadre. */
	gesture = $state<Record<number, FloatFrame>>({});

	/** La page Web ouverte en visite par-dessus le reste, s'il y en a une. */
	visit = $state<VisitInfo | null>(null);

	/** The files the pages of the Web gave (#lib/downloads.svelte.ts). */
	downloads = $state.raw<Download[]>([]);
	/** The sites whose icon the shell has, and its version (SiteMark.svelte). */
	icons = $state.raw<Record<string, number>>({});

	/** The pages in reading mode: the view, and the address it shows. */
	#readers = $state<Record<number, string>>({});
	/** Another address in the same view is a whole page again. */
	reading(view: number, url: string | null | undefined): boolean {
		return !!url && this.#readers[view] === url.split('#')[0];
	}
	/** The shell's answer (engine/reader.js). */
	#reader = ({ view, on, none }: { view: number; on: boolean; none: boolean }) => {
		const url = this.visit?.id === view ? this.visit.url : this.list.find((w) => w.id === view)?.web?.url;
		if (on && url) this.#readers[view] = url.split('#')[0];
		else delete this.#readers[view];
		if (none)
			pulse.say({
				key: 'web:reader',
				class: 'message',
				rank: pulse.rank('message'),
				takes_bar: true,
				kind: 'result',
				source: { kind: 'system', id: 'web' },
				icon: 'doc',
				tone: 'accent',
				parts: [{ text: 'No article found on this page' }],
				actions: [],
				duration_ms: 3000
			});
	};

	/** Les apps qui flottent, de la plus basse à la plus haute. */
	floating = $derived(this.list.filter((w) => w.floating));

	async refresh() {
		try {
			const session = await shell.windows();
			const w = session.windows;
			if (JSON.stringify(w) !== JSON.stringify(this.list)) this.list = w;
			if (JSON.stringify(session.visit) !== JSON.stringify(this.visit)) this.visit = session.visit;
			this.downloads = session.downloads;
			if (JSON.stringify(this.icons) !== JSON.stringify(session.icons)) this.icons = session.icons;
		} catch {
			// Une app seule (pas d'accès à la session) : rien à afficher.
		}
	}

	/** Sonde la session tant que le layout est monté. */
	watch(): () => void {
		this.refresh();
		(window as unknown as { __hubioReader?: unknown }).__hubioReader = this.#reader;
		// An app opened something else: the breadcrumb says so at once.
		(window as unknown as { __hubioTrail?: unknown }).__hubioTrail = () => void this.refresh();
		// An app was closed from the keyboard: known at once.
		(window as unknown as { __hubioClosed?: unknown }).__hubioClosed = () =>
			this.refresh().then(() => window.dispatchEvent(new Event('hubio:closed')));
		const t = setInterval(() => this.refresh(), 1000);
		// Pendant une visite, le bandeau doit suivre la page de près (chez
		// qui l'on est) : un sondage plus serré, seulement tant qu'elle dure.
		const near = setInterval(() => this.visit && this.refresh(), 200);
		return () => {
			clearInterval(t);
			clearInterval(near);
		};
	}

	/** Ouvre une page Web en visite, par-dessus l'endroit où l'on est. */
	async visitUrl(url: string) {
		await shell.visit(url);
		await this.refresh();
	}

	async closeVisit() {
		this.visit = null;
		await shell.visitClose().catch(() => {});
		await this.refresh();
	}

	/** Fait flotter la vue `id` à sa place par défaut. */
	async float(id: number) {
		await shell.float(id);
		await this.refresh();
	}

	/** La vue revient au premier plan. */
	async bringBack(id: number) {
		await shell.unfloat(id);
		await this.refresh();
	}

	async close(id: number) {
		await shell.close(id);
		await this.refresh();
	}

	/** Déplace ou redimensionne : le cadre s'affiche tout de suite, le shell
	 *  le reçoit à la prochaine image (un envoi à la fois). */
	private sending: Record<number, { inProgress: boolean; next?: FloatFrame }> = {};
	reposition(id: number, frame: FloatFrame) {
		this.gesture[id] = frame;
		const e = (this.sending[id] ??= { inProgress: false });
		e.next = frame;
		if (e.inProgress) return;
		const send = async () => {
			const c = e.next;
			if (!c) {
				e.inProgress = false;
				return;
			}
			e.next = undefined;
			e.inProgress = true;
			try {
				const accepted = await shell.float(id, c);
				// La taille minimale de l'app s'applique ici aussi.
				if (!e.next) this.gesture[id] = { ...c, width: accepted.width, height: accepted.height };
			} catch {
				// La vue a été fermée entre-temps.
			}
			send();
		};
		send();
	}

	/** Fin du geste : on reprend le cadre du shell au prochain sondage. */
	async drop(id: number) {
		const wait = () =>
			new Promise<void>((ok) => {
				const t = setInterval(() => {
					if (!this.sending[id]?.inProgress) {
						clearInterval(t);
						ok();
					}
				}, 16);
			});
		await wait();
		await this.refresh();
		delete this.gesture[id];
	}
}

export const windows = new Windows();
