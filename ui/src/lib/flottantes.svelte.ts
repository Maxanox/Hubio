// Les apps ouvertes vues par l'accueil, et celles qui flottent (picture-in-
// picture) : petites fenêtres par-dessus le reste, que l'accueil encadre
// (barre de titre, bord, poignée) et que le shell compose avec des coins
// arrondis. Un seul sondage, tenu par le layout (`suivre`), partagé par la
// barre du haut (bouton Float) et les cadres.

import { shell, type FloatFrame, type VisitInfo, type WindowInfo } from './shell.js';

class Fenetres {
	/** Les vues ouvertes (l'accueil compris), au dernier sondage. */
	liste = $state<WindowInfo[]>([]);
	/** Le cadre que l'accueil impose pendant un geste (déplacer, agrandir),
	 *  avant que le shell ne le confirme : id de la vue → cadre. */
	geste = $state<Record<number, FloatFrame>>({});

	/** La page Web ouverte en visite par-dessus le reste, s'il y en a une. */
	visite = $state<VisitInfo | null>(null);

	/** Les apps qui flottent, de la plus basse à la plus haute. */
	flottantes = $derived(this.liste.filter((w) => w.floating));

	async rafraichir() {
		try {
			const session = await shell.windows();
			const w = session.windows;
			if (JSON.stringify(w) !== JSON.stringify(this.liste)) this.liste = w;
			if (JSON.stringify(session.visit) !== JSON.stringify(this.visite)) this.visite = session.visit;
		} catch {
			// Une app seule (pas d'accès à la session) : rien à afficher.
		}
	}

	/** Sonde la session tant que le layout est monté. */
	suivre(): () => void {
		this.rafraichir();
		const t = setInterval(() => this.rafraichir(), 1000);
		// Pendant une visite, le bandeau doit suivre la page de près (chez
		// qui l'on est) : un sondage plus serré, seulement tant qu'elle dure.
		const pres = setInterval(() => this.visite && this.rafraichir(), 200);
		return () => {
			clearInterval(t);
			clearInterval(pres);
		};
	}

	/** Ouvre une page Web en visite, par-dessus l'endroit où l'on est. */
	async visiter(url: string) {
		await shell.visit(url);
		await this.rafraichir();
	}

	async fermerVisite() {
		this.visite = null;
		await shell.visitClose().catch(() => {});
		await this.rafraichir();
	}

	/** Fait flotter la vue `id` à sa place par défaut. */
	async flotter(id: number) {
		await shell.float(id);
		await this.rafraichir();
	}

	/** La vue revient au premier plan. */
	async ramener(id: number) {
		await shell.unfloat(id);
		await this.rafraichir();
	}

	async fermer(id: number) {
		await shell.close(id);
		await this.rafraichir();
	}

	/** Déplace ou redimensionne : le cadre s'affiche tout de suite, le shell
	 *  le reçoit à la prochaine image (un envoi à la fois). */
	private envoi: Record<number, { en_cours: boolean; suivant?: FloatFrame }> = {};
	placer(id: number, cadre: FloatFrame) {
		this.geste[id] = cadre;
		const e = (this.envoi[id] ??= { en_cours: false });
		e.suivant = cadre;
		if (e.en_cours) return;
		const envoyer = async () => {
			const c = e.suivant;
			if (!c) {
				e.en_cours = false;
				return;
			}
			e.suivant = undefined;
			e.en_cours = true;
			try {
				const retenu = await shell.float(id, c);
				// La taille minimale de l'app s'applique ici aussi.
				if (!e.suivant) this.geste[id] = { ...c, width: retenu.width, height: retenu.height };
			} catch {
				// La vue a été fermée entre-temps.
			}
			envoyer();
		};
		envoyer();
	}

	/** Fin du geste : on reprend le cadre du shell au prochain sondage. */
	async lacher(id: number) {
		const attendre = () =>
			new Promise<void>((ok) => {
				const t = setInterval(() => {
					if (!this.envoi[id]?.en_cours) {
						clearInterval(t);
						ok();
					}
				}, 16);
			});
		await attendre();
		await this.rafraichir();
		delete this.geste[id];
	}
}

export const fenetres = new Fenetres();
