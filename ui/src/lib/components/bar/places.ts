// Hubio's places (the breadcrumb's first segment, the Go anywhere tiles)
// and its tools (pages outside the places).

import HouseIcon from '@lucide/svelte/icons/house';
import CalendarDaysIcon from '@lucide/svelte/icons/calendar-days';
import FolderIcon from '@lucide/svelte/icons/folder';
import LayersIcon from '@lucide/svelte/icons/layers';
import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
import Gamepad2Icon from '@lucide/svelte/icons/gamepad-2';
import ShoppingBagIcon from '@lucide/svelte/icons/shopping-bag';
import BlocksIcon from '@lucide/svelte/icons/blocks';
import BotIcon from '@lucide/svelte/icons/bot';
import MapIcon from '@lucide/svelte/icons/map';
import SettingsIcon from '@lucide/svelte/icons/settings';

export interface Place {
	/** The base page's section (#lib/pages/base.ts). */
	id: string;
	route: '/' | '/agenda' | '/files' | '/hubs' | '/apps' | '/games' | '/store';
	label: string;
	icon: typeof HouseIcon;
}

export const PLACES: Place[] = [
	{ id: 'home', route: '/', label: 'Home', icon: HouseIcon },
	{ id: 'agenda', route: '/agenda', label: 'Agenda', icon: CalendarDaysIcon },
	{ id: 'files', route: '/files', label: 'Files', icon: FolderIcon },
	{ id: 'hubs', route: '/hubs', label: 'Hubs', icon: LayersIcon },
	{ id: 'apps', route: '/apps', label: 'Apps', icon: LayoutGridIcon },
	{ id: 'games', route: '/games', label: 'Games', icon: Gamepad2Icon },
	{ id: 'store', route: '/store', label: 'Store', icon: ShoppingBagIcon }
];

export interface Tool {
	/** The same id as the layout's `noteUse('tool', …)`. */
	id: string;
	route?: '/map' | '/components' | '/agents/manage';
	label: string;
	icon: typeof HouseIcon;
}

export const TOOLS: Tool[] = [
	{ id: 'map', route: '/map', label: 'Map', icon: MapIcon },
	{ id: 'components', route: '/components', label: 'Components', icon: BlocksIcon },
	{ id: 'agents', route: '/agents/manage', label: 'Agents', icon: BotIcon },
	{ id: 'settings', label: 'Settings', icon: SettingsIcon }
];
