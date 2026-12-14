// Un champ de saisie qui grandit avec son texte : une ligne au départ, puis
// jusqu'à `lignes` lignes, et au-delà il défile verticalement. Sert aux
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
	lignes?: number;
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

export const autogrow: Action<HTMLTextAreaElement, AutogrowOptions | undefined> = (champ, options) => {
	let lignes = options?.lignes ?? 4;
	let double: HTMLDivElement | undefined;

	function mesurer() {
		if (!champ.isConnected) return;
		const style = getComputedStyle(champ);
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
		const bord = (parseFloat(style.borderTopWidth) || 0) + (parseFloat(style.borderBottomWidth) || 0);
		// La largeur du texte : celle du champ moins ses bords et marges internes.
		const large = champ.clientWidth - pl - pr;
		if (large <= 0) return;
		double.style.width = large + 'px';
		// Une ligne vide finale compte (Shift+Entrée en fin de texte).
		double.textContent = champ.value + '​';
		const ligne = parseFloat(style.lineHeight) || (parseFloat(style.fontSize) || 16) * 1.5;
		const texte = Math.max(ligne, double.offsetHeight);
		const max = ligne * lignes;
		const haut = Math.min(texte, max);
		const total = haut + pt + pb + (style.boxSizing === 'border-box' ? bord : 0);
		const net = style.boxSizing === 'border-box' ? total : haut;
		champ.style.height = net + 'px';
		champ.style.overflowY = texte > max + 1 ? 'auto' : 'hidden';
		// Au-delà du maximum, garder le curseur en vue quand il est en fin de texte.
		if (texte > max + 1 && champ.selectionEnd === champ.value.length) champ.scrollTop = champ.scrollHeight;
	}

	const surSaisie = () => mesurer();
	champ.addEventListener('input', surSaisie);
	// La largeur change avec la fenêtre (et avec la carte du thread qu'on tire).
	const obs = typeof ResizeObserver === 'function' ? new ResizeObserver(() => mesurer()) : undefined;
	obs?.observe(champ);
	if (!obs) window.addEventListener('resize', surSaisie);
	// Les polices arrivent parfois après le premier rendu.
	document.fonts?.ready.then(() => mesurer());
	queueMicrotask(mesurer);

	return {
		update(next) {
			lignes = next?.lignes ?? 4;
			// Après que Svelte a posé la nouvelle valeur dans le champ.
			queueMicrotask(mesurer);
		},
		destroy() {
			champ.removeEventListener('input', surSaisie);
			obs?.disconnect();
			if (!obs) window.removeEventListener('resize', surSaisie);
			double?.remove();
		}
	};
};
