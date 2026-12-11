// Les pages de base de l'accueil (Hubs, Apps, puis Jeux, Store…) : celles
// entre lesquelles on passe par la barre système. Le layout les monte une
// fois et les garde en mémoire ; passer de l'une à l'autre ne fait que
// montrer la page déjà prête (pas de montage, pas de relecture, le
// défilement et la saisie restent en place).
//
// Ajouter une page de base :
//   1. écrire son composant ici (`#lib/pages/Jeux.svelte`), avec la prop
//      `active` : ne sonder, n'écouter et ne parler au shell que si elle est
//      vraie (un `$effect` qui commence par `if (!active) return;`) ;
//   2. l'ajouter à `PAGES_DE_BASE` ;
//   3. garder un `+page.svelte` vide pour sa route (la route doit exister) ;
//   4. ajouter son onglet à la barre système (`TopBar.svelte`).
//
// Une page de base ne lit pas de paramètres d'URL (elle n'est pas recréée
// quand ils changent) et ne s'anime pas en entier à son arrivée.

import type { Component } from 'svelte';
import Home from './Home.svelte';
import Hubs from './Hubs.svelte';
import Apps from './Apps.svelte';
import Games from './Games.svelte';
import Store from './Store.svelte';

export interface PageDeBase {
	/** L'identifiant de la route (`page.route.id`). */
	route: string;
	/** L'onglet de la barre système que la page allume. */
	section: string;
	component: Component<{ active?: boolean }>;
}

export const PAGES_DE_BASE: PageDeBase[] = [
	{ route: '/', section: 'home', component: Home },
	{ route: '/hubs', section: 'hubs', component: Hubs },
	{ route: '/apps', section: 'apps', component: Apps },
	{ route: '/games', section: 'games', component: Games },
	{ route: '/store', section: 'store', component: Store }
];

export const pageDeBase = (route: string | null) => PAGES_DE_BASE.find((p) => p.route === route);
