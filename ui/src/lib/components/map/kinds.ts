// The kinds of things on the map: their names, their icons, and the same
// icons as paths for the canvas (Lucide, ISC licence, 24 × 24).
import type { OsMapItem } from '#lib';
import FileTextIcon from '@lucide/svelte/icons/file-text';
import FileIcon from '@lucide/svelte/icons/file';
import MessagesIcon from '@lucide/svelte/icons/messages-square';
import AppWindowIcon from '@lucide/svelte/icons/app-window';
import BotIcon from '@lucide/svelte/icons/bot';
import BlocksIcon from '@lucide/svelte/icons/blocks';
import GlobeIcon from '@lucide/svelte/icons/globe';
import ListIcon from '@lucide/svelte/icons/list';

export type MapKind = OsMapItem['kind'];
export interface KindInfo {
	one: string;
	many: string;
	icon: typeof FileIcon;
	path: string;
}

const SHEET =
	'M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z M14 2v5a1 1 0 0 0 1 1h5';

export const KINDS: Record<MapKind, KindInfo> = {
	doc: { one: 'Doc', many: 'Docs', icon: FileTextIcon, path: SHEET + ' M10 9H8 M16 13H8 M16 17H8' },
	file: { one: 'File', many: 'Files', icon: FileIcon, path: SHEET },
	thread: {
		one: 'Thread',
		many: 'Threads',
		icon: MessagesIcon,
		path: 'M16 10a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 14.286V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z M20 9a2 2 0 0 1 2 2v10.286a.71.71 0 0 1-1.212.502l-2.202-2.202A2 2 0 0 0 17.172 19H10a2 2 0 0 1-2-2v-1'
	},
	page: {
		one: 'Web page',
		many: 'Web pages',
		icon: GlobeIcon,
		path: 'M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0 M12 2a14.5 14.5 0 0 0 0 20a14.5 14.5 0 0 0 0-20 M2 12h20'
	},
	app: {
		one: 'App',
		many: 'Apps',
		icon: AppWindowIcon,
		path: 'M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-16a2 2 0 0 1-2-2v-12a2 2 0 0 1 2-2z M14 4v4 M18 4v4 M2 8h20'
	},
	agent: {
		one: 'Agent',
		many: 'Agents',
		icon: BotIcon,
		path: 'M12 8V4H8 M6 8h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-12a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2z M2 14h2 M20 14h2 M15 13v2 M9 13v2'
	},
	service: {
		one: 'Service',
		many: 'Services',
		icon: BlocksIcon,
		path: 'M4 4h7v7h-7z M13 4h7v7h-7z M4 13h7v7h-7z M13 13h7v7h-7z'
	},
	item: { one: 'In an app', many: 'In your apps', icon: ListIcon, path: 'M3 6h.01 M3 12h.01 M3 18h.01 M8 6h13 M8 12h13 M8 18h13' }
};
export const KIND_ORDER: MapKind[] = ['doc', 'file', 'thread', 'page', 'item', 'app', 'agent', 'service'];
