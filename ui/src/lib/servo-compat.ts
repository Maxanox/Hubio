// Contournements pour Servo 0.8, le moteur du shell Hubio.
//
// Servo dessine un SVG en ligne à part, sans la cascade CSS de la page :
// `currentColor` y devient du noir, et son moteur SVG ne lit pas `oklch`. Les
// icônes Lucide sur fond sombre (bouton principal) étaient donc invisibles.
//
// Premier essai : repeindre les icônes après coup (MutationObserver). Mauvaise
// idée : sous Servo, changer un attribut d'un SVG fait redessiner tous les SVG
// de la page, et les icônes clignotaient à chaque mise à jour. On donne donc la
// bonne couleur aux icônes dès leur création, par le contexte de Lucide
// (`setLucideProps`), en couleurs rgb() lues dans le thème. Ailleurs que sous
// Servo, rien n'est fait et les icônes gardent `currentColor`.

import { setLucideProps } from '@lucide/svelte';

export function estServo(): boolean {
	return typeof navigator !== 'undefined' && /Servo/i.test(navigator.userAgent);
}

const cache = new Map<string, string>();

/** Valeur rgb() d'une variable de couleur du thème (`foreground`, `primary-foreground`…). */
export function couleurTheme(nom: string): string {
	const connue = cache.get(nom);
	if (connue) return connue;
	// La couleur calculée d'un élément témoin, puis un passage par un canvas 1×1
	// pour obtenir du rgb() quel que soit le format rendu (oklch, color-mix…).
	const temoin = document.createElement('span');
	temoin.style.color = `var(--${nom})`;
	temoin.style.display = 'none';
	document.body.append(temoin);
	const calculee = getComputedStyle(temoin).color;
	temoin.remove();
	let rgb = calculee;
	const ctx = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d');
	if (ctx) {
		ctx.fillStyle = calculee;
		ctx.fillRect(0, 0, 1, 1);
		const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
		rgb = `rgb(${r}, ${g}, ${b})`;
	}
	cache.set(nom, rgb);
	return rgb;
}

/**
 * Sous Servo, fixe la couleur des icônes Lucide créées sous le composant
 * appelant (à appeler pendant l'initialisation d'un composant).
 */
export function couleurIcones(nom: string): void {
	if (estServo()) setLucideProps({ color: couleurTheme(nom) });
}

/** Sous Servo, la couleur à passer à une icône précise ; sinon undefined (currentColor). */
export function couleurIcone(nom: string): string | undefined {
	return estServo() ? couleurTheme(nom) : undefined;
}

/**
 * Sous Servo, l'événement `input` d'un champ peut arriver après la touche
 * suivante : en tapant vite puis Entrée, l'état lié (`bind:value`) n'a pas
 * encore les dernières lettres et le message part tronqué (« Open G » au lieu
 * de « Open Google », « epsilo » au lieu de « epsilon »). Le champ, lui, a déjà
 * tout. Avant qu'une page ne traite Entrée ou Tab (écoute en capture, donc
 * avant les gestionnaires des composants et l'envoi du formulaire), on
 * redonne au champ actif un `input` : l'état suit le champ. Les `input` en
 * retard qui arrivent ensuite ne changent plus rien.
 */
export function champsAJour(): void {
	if (!estServo()) return;
	// La dernière valeur que la page a vue passer dans un `input`, par champ :
	// on ne redonne un `input` que si le champ a changé depuis (sinon un
	// menu de mentions, remis à zéro à chaque saisie, perdrait sa sélection).
	const vues = new WeakMap<EventTarget, string>();
	window.addEventListener(
		'input',
		(e) => {
			const el = e.target;
			if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) vues.set(el, el.value);
		},
		{ capture: true }
	);
	window.addEventListener(
		'keydown',
		(e) => {
			if (e.key !== 'Enter' && e.key !== 'Tab') return;
			if (e.isComposing || e.keyCode === 229) return;
			const el = e.target;
			if (!(el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) return;
			if (vues.get(el) === el.value) return;
			el.dispatchEvent(new Event('input', { bubbles: true }));
		},
		{ capture: true }
	);
}
