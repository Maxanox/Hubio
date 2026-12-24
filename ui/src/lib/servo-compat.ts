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

import { setContext, tick } from 'svelte';
import { setLucideProps } from '@lucide/svelte';
import { ink } from './palette.svelte.js';

export function isServo(): boolean {
	return typeof navigator !== 'undefined' && /Servo/i.test(navigator.userAgent);
}

let look = 0;
/** The theme changed: a colour changed inside an SVG is not drawn by itself
 *  under Servo, touching the SVG draws it again. */
export async function repaintIcons(): Promise<void> {
	if (!isServo()) return;
	await tick();
	look++;
	for (const svg of document.querySelectorAll('svg')) svg.setAttribute('data-look', String(look));
}

/**
 * Under Servo, gives the Lucide and Phosphor icons made below the calling
 * component the text's colour (call it while the component starts). It
 * follows the theme.
 */
export function iconColors(name = 'foreground'): void {
	if (!isServo()) return;
	const color = () => (name === 'primary-foreground' ? ink.onLight : name === 'destructive' ? ink.danger : ink.text);
	setLucideProps({
		get color() {
			return color();
		}
	});
	// Phosphor's own context, by its key: its helper is only exported with the
	// 1,500 icons.
	setContext(Symbol.for('phosphor-svelte:ctx'), {
		get color() {
			return color();
		},
		'data-phosphor': ''
	});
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
export function syncFields(): void {
	if (!isServo()) return;
	// La dernière valeur que la page a vue passer dans un `input`, par champ :
	// on ne redonne un `input` que si le champ a changé depuis (sinon un
	// menu de mentions, remis à zéro à chaque saisie, perdrait sa sélection).
	const views = new WeakMap<EventTarget, string>();
	window.addEventListener(
		'input',
		(e) => {
			const el = e.target;
			if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) views.set(el, el.value);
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
			if (views.get(el) === el.value) return;
			el.dispatchEvent(new Event('input', { bubbles: true }));
		},
		{ capture: true }
	);
}
