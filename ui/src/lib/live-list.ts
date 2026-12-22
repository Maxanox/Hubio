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
// Un élément est reconnu par son `data-live`, pas par son nœud : il peut
// être recréé dans un autre groupe et glisser quand même.

import type { Action } from 'svelte/action';

interface Place {
	x: number;
	y: number;
}

export const liveList: Action<HTMLElement> = (node) => {
	let places = new Map<string, Place>();
	let first = true;

	const reduced = () => document.documentElement.classList.contains('hb-reduce-motion');

	function measure(): Map<string, { el: HTMLElement; place: Place }> {
		const base = node.getBoundingClientRect();
		const seen = new Map<string, { el: HTMLElement; place: Place }>();
		for (const el of node.querySelectorAll<HTMLElement>('[data-live]')) {
			const r = el.getBoundingClientRect();
			seen.set(el.dataset.live!, { el, place: { x: r.left - base.left, y: r.top - base.top } });
		}
		return seen;
	}

	function remember(seen: Map<string, { el: HTMLElement; place: Place }>) {
		places = new Map([...seen].map(([key, v]) => [key, v.place]));
	}

	function play() {
		// Un élément encore en route repart de là où on le voit.
		const base = node.getBoundingClientRect();
		for (const el of node.querySelectorAll<HTMLElement>('[data-live]')) {
			if (!el.style.transform) continue;
			const r = el.getBoundingClientRect();
			places.set(el.dataset.live!, { x: r.left - base.left, y: r.top - base.top });
		}
		// Les places finales se mesurent sans les déplacements en cours.
		for (const el of node.querySelectorAll<HTMLElement>('[data-live]')) {
			el.style.transition = 'none';
			el.style.transform = '';
		}
		const seen = measure();
		if (first || reduced()) {
			first = false;
			for (const { el } of seen.values()) el.style.transition = '';
			remember(seen);
			return;
		}
		const movedItems: HTMLElement[] = [];
		for (const [key, { el, place }] of seen) {
			const before = places.get(key);
			if (!before) {
				el.classList.add('hb-enter');
				el.style.transition = '';
				continue;
			}
			const dx = before.x - place.x;
			const dy = before.y - place.y;
			if (Math.abs(dx) < 1 && Math.abs(dy) < 1) {
				el.style.transition = '';
				continue;
			}
			el.style.transform = `translate(${dx}px, ${dy}px)`;
			movedItems.push(el);
		}
		remember(seen);
		if (movedItems.length === 0) return;
		// Force la prise en compte de la place de départ avant de la quitter.
		void node.offsetHeight;
		requestAnimationFrame(() => {
			for (const el of movedItems) {
				el.style.transition = 'transform var(--hb-move-3) var(--hb-ease-out)';
				el.style.transform = '';
			}
		});
	}

	function end(e: TransitionEvent) {
		const el = e.target as HTMLElement;
		if (e.propertyName === 'transform' && el.dataset?.live !== undefined) el.style.transition = '';
	}

	play();
	const mutationObserver = new MutationObserver(play);
	mutationObserver.observe(node, { childList: true, subtree: true });
	// La liste change de taille sans changer d'éléments : on suit, sans animer.
	const size = new ResizeObserver(() => remember(measure()));
	size.observe(node);
	node.addEventListener('transitionend', end);

	return {
		destroy() {
			mutationObserver.disconnect();
			size.disconnect();
			node.removeEventListener('transitionend', end);
		}
	};
};
