// Un champ de saisie qui grandit avec son texte : une ligne au départ, puis
// jusqu'à `rows` lignes, et au-delà il défile verticalement. Sert aux
// champs de conversation (Hubio, threads) : un long message reste lisible au
// lieu de filer à l'horizontale.
//
//   <textarea rows="1" use:autogrow={{ value: texte }}></textarea>
//
// La hauteur se mesure avec un double caché du champ (même largeur, même
// police, même retour à la ligne), pas avec `scrollHeight` du textarea ni
// `field-sizing`, que Servo ne donne pas de façon fiable. Passer la valeur
// en paramètre fait remesurer quand la page la change (champ vidé à l'envoi,
// brouillon posé par une autre page).

import type { Action } from 'svelte/action';

export interface AutogrowOptions {
	/** La valeur liée au champ : la changer fait remesurer. */
	value?: string;
	/** Lignes au plus avant de défiler (4 par défaut). */
	rows?: number;
}

const COPIES = [
	'fontFamily',
	'fontSize',
	'fontWeight',
	'fontStyle',
	'letterSpacing',
	'wordSpacing',
	'lineHeight',
	'textTransform',
	'textIndent',
	'paddingLeft',
	'paddingRight',
	'paddingTop',
	'paddingBottom',
	'tabSize'
] as const;

export const autogrow: Action<HTMLTextAreaElement, AutogrowOptions | undefined> = (field, options) => {
	let rows = options?.rows ?? 4;
	let double: HTMLDivElement | undefined;

	function measure() {
		if (!field.isConnected) return;
		const style = getComputedStyle(field);
		if (!double) {
			double = document.createElement('div');
			double.setAttribute('aria-hidden', 'true');
			Object.assign(double.style, {
				position: 'absolute',
				visibility: 'hidden',
				left: '-9999px',
				top: '0',
				height: 'auto',
				whiteSpace: 'pre-wrap',
				overflowWrap: 'break-word',
				wordBreak: 'break-word',
				boxSizing: 'content-box',
				border: '0',
				margin: '0'
			});
			document.body.appendChild(double);
		}
		for (const k of COPIES) double.style[k] = style[k];
		const pl = parseFloat(style.paddingLeft) || 0;
		const pr = parseFloat(style.paddingRight) || 0;
		const pt = parseFloat(style.paddingTop) || 0;
		const pb = parseFloat(style.paddingBottom) || 0;
		const edge = (parseFloat(style.borderTopWidth) || 0) + (parseFloat(style.borderBottomWidth) || 0);
		// La largeur du texte : celle du champ moins ses bords et marges internes.
		const large = field.clientWidth - pl - pr;
		if (large <= 0) return;
		double.style.width = large + 'px';
		// Une ligne vide finale compte (Shift+Entrée en fin de texte).
		double.textContent = field.value + '​';
		const row = parseFloat(style.lineHeight) || (parseFloat(style.fontSize) || 16) * 1.5;
		const text = Math.max(row, double.offsetHeight);
		const max = row * rows;
		const top = Math.min(text, max);
		const total = top + pt + pb + (style.boxSizing === 'border-box' ? edge : 0);
		const net = style.boxSizing === 'border-box' ? total : top;
		field.style.height = net + 'px';
		field.style.overflowY = text > max + 1 ? 'auto' : 'hidden';
		// Au-delà du maximum, garder le curseur en vue quand il est en fin de texte.
		if (text > max + 1 && field.selectionEnd === field.value.length) field.scrollTop = field.scrollHeight;
	}

	const onInput = () => measure();
	field.addEventListener('input', onInput);
	// La largeur change avec la fenêtre (et avec la carte du thread qu'on tire).
	const obs = typeof ResizeObserver === 'function' ? new ResizeObserver(() => measure()) : undefined;
	obs?.observe(field);
	if (!obs) window.addEventListener('resize', onInput);
	// Les polices arrivent parfois après le premier rendu.
	document.fonts?.ready.then(() => measure());
	queueMicrotask(measure);

	return {
		update(next) {
			rows = next?.rows ?? 4;
			// Après que Svelte a posé la nouvelle valeur dans le champ.
			queueMicrotask(measure);
		},
		destroy() {
			field.removeEventListener('input', onInput);
			obs?.disconnect();
			if (!obs) window.removeEventListener('resize', onInput);
			double?.remove();
		}
	};
};
