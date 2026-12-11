// Le surlignage qui glisse sous l'élément actif d'un groupe de boutons
// (Hubs | Apps dans la barre, onglets d'un hub). Voir docs/mouvement.md.
//
// Servo 0.8 n'a pas l'API Web Animations (`element.animate`), donc pas les
// `transition:` ni `animate:flip` de Svelte : le déplacement est une simple
// transition CSS sur un élément `.hb-glide` (ui/theme/hubio.css), que cette
// action pose sous l'élément actif et déplace quand il change.
//
//   <nav use:glisse={{ actif: 'a.actif', cle: 'sections' }}>…</nav>
//
// `cle` : le groupe est recréé à chaque page (la barre système) ; le
// surlignage repart alors de la place qu'il avait sur la page précédente.

import type { Action } from 'svelte/action';

interface Place {
	x: number;
	y: number;
	w: number;
	h: number;
}

export interface GlisseOptions {
	/** Sélecteur de l'élément actif, dans le groupe. */
	actif: string;
	/** Nom du groupe, pour retrouver la place précédente après un changement de page. */
	cle?: string;
}

const dernieres = new Map<string, Place>();

export const glisse: Action<HTMLElement, GlisseOptions> = (node, options) => {
	let { actif, cle } = options;
	const fond = document.createElement('span');
	fond.className = 'hb-glide sans-transition';
	fond.setAttribute('aria-hidden', 'true');
	fond.style.opacity = '0';
	node.prepend(fond);
	node.classList.add('hb-glide-host');

	let place: Place | null = null;
	let pose = false;
	let courant: HTMLElement | null = null;

	function mesurer(cible: HTMLElement): Place | null {
		const a = node.getBoundingClientRect();
		const b = cible.getBoundingClientRect();
		if (b.width === 0 || b.height === 0) return null;
		return {
			x: b.left - a.left - node.clientLeft + node.scrollLeft,
			y: b.top - a.top - node.clientTop + node.scrollTop,
			w: b.width,
			h: b.height
		};
	}

	function appliquer(p: Place) {
		fond.style.width = `${p.w}px`;
		fond.style.height = `${p.h}px`;
		fond.style.transform = `translate(${p.x}px, ${p.y}px)`;
		fond.style.opacity = '1';
	}

	/** Pose le surlignage d'un coup, sans transition. */
	function poser(p: Place) {
		fond.classList.add('sans-transition');
		appliquer(p);
		// Le style est calculé sans transition avant de la remettre.
		void fond.offsetWidth;
		fond.classList.remove('sans-transition');
	}

	function memes(a: Place | null, b: Place | null): boolean {
		if (!a || !b) return a === b;
		return (
			Math.abs(a.x - b.x) < 0.5 &&
			Math.abs(a.y - b.y) < 0.5 &&
			Math.abs(a.w - b.w) < 0.5 &&
			Math.abs(a.h - b.h) < 0.5
		);
	}

	/**
	 * Met le surlignage sous l'élément actif. Il glisse quand l'élément actif
	 * a changé ; il suit sans transition quand c'est le même qui a bougé
	 * (fenêtre redimensionnée, police chargée, défilement).
	 */
	function placer() {
		const cible = node.querySelector<HTMLElement>(actif);
		const p = cible ? mesurer(cible) : null;
		if (!p) {
			fond.style.opacity = '0';
			place = null;
			pose = false;
			courant = null;
			return;
		}
		if (pose && cible === courant && memes(p, place)) return;
		if (cle) dernieres.set(cle, p);
		if (pose && cible !== courant) appliquer(p);
		else poser(p);
		place = p;
		pose = true;
		courant = cible;
	}

	// Après un changement de page, on repart de la place précédente : le
	// premier placement glisse alors de l'ancienne page active à la nouvelle.
	const avant = cle ? dernieres.get(cle) : undefined;
	if (avant) {
		poser(avant);
		place = avant;
		pose = true;
	}
	placer();

	// L'élément actif change de classe, un onglet s'ajoute ou disparaît.
	const mutations = new MutationObserver((liste) => {
		if (liste.every((m) => m.target === fond)) return;
		placer();
	});
	mutations.observe(node, {
		subtree: true,
		childList: true,
		attributes: true,
		attributeFilter: ['class']
	});
	// La taille change (fenêtre, police chargée) ou le groupe défile.
	const tailles = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(placer);
	tailles?.observe(node);
	node.addEventListener('scroll', placer, true);
	document.fonts?.ready.then(placer).catch(() => {});

	return {
		update(nouvelles) {
			({ actif, cle } = nouvelles);
			placer();
		},
		destroy() {
			mutations.disconnect();
			tailles?.disconnect();
			node.removeEventListener('scroll', placer, true);
			fond.remove();
			node.classList.remove('hb-glide-host');
		}
	};
};
