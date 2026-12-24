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

export function isServo(): boolean {
	return typeof navigator !== 'undefined' && /Servo/i.test(navigator.userAgent);
}

let look = 0;
const cache = new Map<string, string>();

/** Valeur rgb() d'une variable de couleur du thème (`foreground`, `primary-foreground`…). */
export function themeColor(name: string): string {
	const known = cache.get(name);
	if (known) return known;
	// La couleur calculée d'un élément témoin, puis un passage par un canvas 1×1
	// pour obtenir du rgb() quel que soit le format rendu (oklch, color-mix…).
	const probe = document.createElement('span');
	probe.style.color = `var(--${name})`;
	probe.style.display = 'none';
	document.body.append(probe);
	const computed = getComputedStyle(probe).color;
	probe.remove();
	let rgb = computed;
	const ctx = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d');
	if (ctx) {
		ctx.fillStyle = computed;
		ctx.fillRect(0, 0, 1, 1);
		const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
		rgb = `rgb(${r}, ${g}, ${b})`;
	}
	cache.set(name, rgb);
	return rgb;
}

/**
 * The theme changed: the icons already drawn with a colour of the old one
 * take the same colour of the new one. Every SVG is drawn again once, which
 * only shows when the whole page changes anyway.
 */
export async function repaintIcons(): Promise<void> {
	const before = [...cache];
	cache.clear();
	if (!isServo()) return;
	const now = new Map(before.map(([name, old]) => [old, themeColor(name)]));
	for (const svg of document.querySelectorAll('svg.lucide-icon')) {
		const color = now.get(svg.getAttribute('stroke') ?? '');
		if (color) svg.setAttribute('stroke', color);
	}
	for (const svg of document.querySelectorAll('svg[data-phosphor]')) {
		const color = now.get(svg.getAttribute('fill') ?? '');
		if (color) svg.setAttribute('fill', color);
	}
	// A colour changed inside an SVG is not drawn by itself: touching the
	// SVG draws it again.
	await tick();
	look++;
	for (const svg of document.querySelectorAll('svg')) svg.setAttribute('data-look', String(look));
}

/**
 * Sous Servo, fixe la couleur des icônes Lucide et Phosphor créées sous le composant
 * appelant (à appeler pendant l'initialisation d'un composant).
 */
export function iconColors(name: string): void {
	if (!isServo()) return;
	// Read when an icon is drawn: the theme may have changed since.
	setLucideProps({
		get color() {
			return themeColor(name);
		}
	});
	// Phosphor's own context, by its key: its helper is only exported with the
	// 1,500 icons.
	setContext(Symbol.for('phosphor-svelte:ctx'), {
		get color() {
			return themeColor(name);
		},
		'data-phosphor': ''
	});
}

/** Sous Servo, la couleur à passer à une icône précise ; sinon undefined (currentColor). */
export function iconColor(name: string): string | undefined {
	return isServo() ? themeColor(name) : undefined;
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
