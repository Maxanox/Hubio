// The icon of each command of Super+K (commands.ts).

import ActivityIcon from '@lucide/svelte/icons/activity';
import CameraIcon from '@lucide/svelte/icons/camera';
import ClipboardIcon from '@lucide/svelte/icons/clipboard';
import FilePlusIcon from '@lucide/svelte/icons/file-plus';
import FolderPlusIcon from '@lucide/svelte/icons/folder-plus';
import MoonIcon from '@lucide/svelte/icons/moon';
import MoonStarIcon from '@lucide/svelte/icons/moon-star';
import SettingsIcon from '@lucide/svelte/icons/settings';
import SunIcon from '@lucide/svelte/icons/sun';
import SunMoonIcon from '@lucide/svelte/icons/sun-moon';
import Trash2Icon from '@lucide/svelte/icons/trash-2';
import { PLACES, TOOLS } from '#lib/components/bar/places.js';

const ICONS: Record<string, typeof SettingsIcon> = {
	'place:trash': Trash2Icon,
	'do:clipboard': ClipboardIcon,
	'do:capture': CameraIcon,
	'do:folder': FolderPlusIcon,
	'do:text': FilePlusIcon,
	'do:dark': MoonIcon,
	'do:light': SunIcon,
	'do:auto': SunMoonIcon,
	'do:calm': MoonStarIcon,
	'do:uncalm': MoonStarIcon,
	'do:still': ActivityIcon,
	'do:motion': ActivityIcon
};
for (const p of [...PLACES, ...TOOLS]) ICONS['place:' + p.id] = p.icon;

export const commandIcon = (id: string) => ICONS[id] ?? SettingsIcon;
