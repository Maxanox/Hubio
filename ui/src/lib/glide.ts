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
// `key` : le groupe est recréé à chaque page (la barre système) ; le
// surlignage repart alors de la place qu'il avait sur la page précédente.

import type { Action } from 'svelte/action';

interface Place {
	x: number;
	y: number;
	w: number;
	h: number;
}

export interface GlideOptions {
	/** Sélecteur de l'élément actif, dans le groupe. */
	active: string;
	/** Nom du groupe, pour retrouver la place précédente après un changement de page. */
	key?: string;
}

const latest = new Map<string, Place>();

export const glide: Action<HTMLElement, GlideOptions> = (node, options) => {
	let { active, key } = options;
	const background = document.createElement('span');
	background.className = 'hb-glide no-transition';
	background.setAttribute('aria-hidden', 'true');
	background.style.opacity = '0';
	node.prepend(background);
	node.classList.add('hb-glide-host');

	let place: Place | null = null;
	let placed = false;
	let current: HTMLElement | null = null;

	function measure(target: HTMLElement): Place | null {
		const a = node.getBoundingClientRect();
		const b = target.getBoundingClientRect();
		if (b.width === 0 || b.height === 0) return null;
		return {
			x: b.left - a.left - node.clientLeft + node.scrollLeft,
			y: b.top - a.top - node.clientTop + node.scrollTop,
			w: b.width,
			h: b.height
		};
	}

	function apply(p: Place) {
		background.style.width = `${p.w}px`;
		background.style.height = `${p.h}px`;
		background.style.transform = `translate(${p.x}px, ${p.y}px)`;
		background.style.opacity = '1';
	}

	/** Pose le surlignage d'un coup, sans transition. */
	function put(p: Place) {
		background.classList.add('no-transition');
		apply(p);
		// Le style est calculé sans transition avant de la remettre.
		void background.offsetWidth;
		background.classList.remove('no-transition');
	}

	function same(a: Place | null, b: Place | null): boolean {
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
	function reposition() {
		const target = node.querySelector<HTMLElement>(active);
		const p = target ? measure(target) : null;
		if (!p) {
			background.style.opacity = '0';
			place = null;
			placed = false;
			current = null;
			return;
		}
		if (placed && target === current && same(p, place)) return;
		if (key) latest.set(key, p);
		if (placed && target !== current) apply(p);
		else put(p);
		place = p;
		placed = true;
		current = target;
	}

	// Après un changement de page, on repart de la place précédente : le
	// premier placement glisse alors de l'ancienne page active à la nouvelle.
	const before = key ? latest.get(key) : undefined;
	if (before) {
		put(before);
		place = before;
		placed = true;
	}
	reposition();

	// L'élément actif change de classe, un onglet s'ajoute ou disparaît.
	const mutations = new MutationObserver((list) => {
		if (list.every((m) => m.target === background)) return;
		reposition();
	});
	mutations.observe(node, {
		subtree: true,
		childList: true,
		attributes: true,
		attributeFilter: ['class']
	});
	// La taille change (fenêtre, police chargée) ou le groupe défile.
	const sizes = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(reposition);
	sizes?.observe(node);
	node.addEventListener('scroll', reposition, true);
	document.fonts?.ready.then(reposition).catch(() => {});

	return {
		update(newOnes) {
			({ active, key } = newOnes);
			reposition();
		},
		destroy() {
			mutations.disconnect();
			sizes?.disconnect();
			node.removeEventListener('scroll', reposition, true);
			background.remove();
			node.classList.remove('hb-glide-host');
		}
	};
};
