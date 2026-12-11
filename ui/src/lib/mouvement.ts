// Le réglage « Réduire les animations » (Réglages, Interface).
//
// Servo 0.8 ne connaît pas `prefers-reduced-motion` : le choix est un réglage
// de Hubio, gardé par le cœur (`interface.reduce_motion`). L'interface
// l'applique en posant `hb-reduce-motion` sur <html>, ce qui met à zéro les
// durées de déplacement du thème (ui/theme/hubio.css, docs/mouvement.md).

import { core } from './core.js';

/** Applique le réglage à la page. */
export function reduireMouvement(reduit: boolean): void {
	document.documentElement.classList.toggle('hb-reduce-motion', reduit);
}

/** Lit le réglage gardé par le cœur (au démarrage de l'interface). */
export function chargerMouvement(): void {
	core.getSettings().then(
		(s) => reduireMouvement(s.interface?.reduce_motion ?? false),
		() => {}
	);
}
