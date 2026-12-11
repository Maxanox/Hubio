// Navigation entre les pages de l'accueil.
//
// L'interface utilise le routeur par fragment de SvelteKit (hubio://ui/#/apps,
// voir vite.config.ts) : passer d'une page à l'autre ne recharge rien. Les
// liens se construisent donc avec `resolve()` de `$app/paths`, jamais en dur
// (« /apps » rechargerait toute l'interface), et un fragment ne peut plus
// servir d'ancre : on fait défiler à la main.

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { page } from '$app/state';
import { tick } from 'svelte';

/** Mène aux threads de l'accueil (la cloche de la barre), depuis n'importe quelle page. */
export async function voirThreads(event?: MouseEvent): Promise<void> {
	event?.preventDefault();
	if (page.route.id !== '/') {
		await goto(resolve('/'));
		await tick();
	}
	document.getElementById('threads')?.scrollIntoView({ block: 'start' });
}

/**
 * Les paramètres de la page (`#/hub?id=…`). Avec le routeur par fragment, ils
 * sont dans le fragment : `page.url.searchParams` reste vide (le chemin et la
 * requête de l'URL hubio:// ne peuvent pas changer, voir plus haut).
 */
export function parametres(): URLSearchParams {
	const fragment = page.url.hash;
	const i = fragment.indexOf('?');
	return new URLSearchParams(i < 0 ? '' : fragment.slice(i + 1));
}
