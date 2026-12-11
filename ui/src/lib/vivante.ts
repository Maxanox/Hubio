// Une liste vivante : quand ses éléments changent de place (un thread passe
// de « En cours » à « Résolus », un autre arrive), chacun glisse de son
// ancienne place à la nouvelle, et un nouveau venu entre en fondu.
// Voir docs/mouvement.md.
//
// Servo 0.8 n'a pas `animate:flip` (pas d'API Web Animations) : c'est la
// même technique (premier, dernier, inverser, jouer) faite d'une transition
// CSS sur `transform`.
//
//   <section use:vivante> … <article data-vivant={t.id}>…</article> … </section>
//
// Un élément est reconnu par son `data-vivant`, pas par son nœud : il peut
// être recréé dans un autre groupe et glisser quand même.

import type { Action } from 'svelte/action';

interface Place {
	x: number;
	y: number;
}

export const vivante: Action<HTMLElement> = (node) => {
	let places = new Map<string, Place>();
	let premiere = true;

	const reduit = () => document.documentElement.classList.contains('hb-reduce-motion');

	function mesurer(): Map<string, { el: HTMLElement; place: Place }> {
		const base = node.getBoundingClientRect();
		const vus = new Map<string, { el: HTMLElement; place: Place }>();
		for (const el of node.querySelectorAll<HTMLElement>('[data-vivant]')) {
			const r = el.getBoundingClientRect();
			vus.set(el.dataset.vivant!, { el, place: { x: r.left - base.left, y: r.top - base.top } });
		}
		return vus;
	}

	function retenir(vus: Map<string, { el: HTMLElement; place: Place }>) {
		places = new Map([...vus].map(([cle, v]) => [cle, v.place]));
	}

	function jouer() {
		// Un élément encore en route repart de là où on le voit.
		const base = node.getBoundingClientRect();
		for (const el of node.querySelectorAll<HTMLElement>('[data-vivant]')) {
			if (!el.style.transform) continue;
			const r = el.getBoundingClientRect();
			places.set(el.dataset.vivant!, { x: r.left - base.left, y: r.top - base.top });
		}
		// Les places finales se mesurent sans les déplacements en cours.
		for (const el of node.querySelectorAll<HTMLElement>('[data-vivant]')) {
			el.style.transition = 'none';
			el.style.transform = '';
		}
		const vus = mesurer();
		if (premiere || reduit()) {
			premiere = false;
			for (const { el } of vus.values()) el.style.transition = '';
			retenir(vus);
			return;
		}
		const bouges: HTMLElement[] = [];
		for (const [cle, { el, place }] of vus) {
			const avant = places.get(cle);
			if (!avant) {
				el.classList.add('hb-enter');
				el.style.transition = '';
				continue;
			}
			const dx = avant.x - place.x;
			const dy = avant.y - place.y;
			if (Math.abs(dx) < 1 && Math.abs(dy) < 1) {
				el.style.transition = '';
				continue;
			}
			el.style.transform = `translate(${dx}px, ${dy}px)`;
			bouges.push(el);
		}
		retenir(vus);
		if (bouges.length === 0) return;
		// Force la prise en compte de la place de départ avant de la quitter.
		void node.offsetHeight;
		requestAnimationFrame(() => {
			for (const el of bouges) {
				el.style.transition = 'transform var(--hb-move-3) var(--hb-ease-out)';
				el.style.transform = '';
			}
		});
	}

	function fin(e: TransitionEvent) {
		const el = e.target as HTMLElement;
		if (e.propertyName === 'transform' && el.dataset?.vivant !== undefined) el.style.transition = '';
	}

	jouer();
	const veille = new MutationObserver(jouer);
	veille.observe(node, { childList: true, subtree: true });
	// La liste change de taille sans changer d'éléments : on suit, sans animer.
	const taille = new ResizeObserver(() => retenir(mesurer()));
	taille.observe(node);
	node.addEventListener('transitionend', fin);

	return {
		destroy() {
			veille.disconnect();
			taille.disconnect();
			node.removeEventListener('transitionend', fin);
		}
	};
};
