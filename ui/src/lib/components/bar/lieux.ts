// Les lieux de Hubio (le premier segment du fil d'Ariane, les tuiles de Go
// anywhere) et les outils (pages hors des lieux).

import HouseIcon from '@lucide/svelte/icons/house';
import LayersIcon from '@lucide/svelte/icons/layers';
import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
import Gamepad2Icon from '@lucide/svelte/icons/gamepad-2';
import ShoppingBagIcon from '@lucide/svelte/icons/shopping-bag';
import BlocksIcon from '@lucide/svelte/icons/blocks';
import BotIcon from '@lucide/svelte/icons/bot';
import SettingsIcon from '@lucide/svelte/icons/settings';

export interface Lieu {
	/** La section de la page de base (#lib/pages/base.ts). */
	id: string;
	route: '/' | '/hubs' | '/apps' | '/games' | '/store';
	libelle: string;
	icone: typeof HouseIcon;
}

export const LIEUX: Lieu[] = [
	{ id: 'home', route: '/', libelle: 'Home', icone: HouseIcon },
	{ id: 'hubs', route: '/hubs', libelle: 'Hubs', icone: LayersIcon },
	{ id: 'apps', route: '/apps', libelle: 'Apps', icone: LayoutGridIcon },
	{ id: 'games', route: '/games', libelle: 'Games', icone: Gamepad2Icon },
	{ id: 'store', route: '/store', libelle: 'Store', icone: ShoppingBagIcon }
];

export interface Outil {
	/** Le même identifiant que `noteUse('tool', …)` du layout. */
	id: string;
	route?: '/components' | '/agents/manage';
	libelle: string;
	icone: typeof HouseIcon;
}

export const OUTILS: Outil[] = [
	{ id: 'components', route: '/components', libelle: 'Components', icone: BlocksIcon },
	{ id: 'agents', route: '/agents/manage', libelle: 'Agents', icone: BotIcon },
	{ id: 'settings', libelle: 'Settings', icone: SettingsIcon }
];
