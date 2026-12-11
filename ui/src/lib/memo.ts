// Les dernières données lues, gardées entre les pages de l'accueil.
//
// Le layout survit aux changements de page (routeur par fragment), mais chaque
// page repart de zéro à son montage. Sans ce mémo, la galerie des apps
// s'afficherait vide le temps de relire le cœur, puis se remplirait : un
// clignotement. Chaque page démarre donc sur ce qu'elle (ou une autre) a lu en
// dernier, puis le sondage habituel le met à jour. Ce n'est qu'un cache
// d'affichage : le cœur reste la source.

import { core, type AppInfo, type Component, type PendingRequest, type StoreCatalog, type Task } from './core.js';
import { shell, type NativeApp, type SteamLibrary, type SystemInfo, type WindowInfo } from './shell.js';
import { hubs, type HubSummary } from './hubs.js';

export const memo: {
	system: SystemInfo | null;
	components: Component[];
	apps: AppInfo[];
	natives: NativeApp[];
	steam: SteamLibrary | null;
	tasks: Task[];
	pending: PendingRequest[];
	hubs: HubSummary[];
	windows: WindowInfo[];
	compositor: boolean;
	store: StoreCatalog | null;
} = {
	system: null,
	components: [],
	apps: [],
	natives: [],
	steam: null,
	tasks: [],
	pending: [],
	hubs: [],
	windows: [],
	compositor: false,
	store: null
};

/** Lit d'avance ce que les pages d'entrée affichent (appelé au démarrage). */
export function prechauffer(): void {
	shell.system().then((s) => (memo.system = s), () => {});
	core.listComponents().then((c) => (memo.components = c), () => {});
	core.listApps().then((a) => (memo.apps = a), () => {});
	shell.nativeApps().then((n) => (memo.natives = n), () => {});
	shell.games().then((g) => (memo.steam = g), () => {});
	core.listTasks().then((t) => (memo.tasks = t), () => {});
	core.listPending().then((p) => (memo.pending = p), () => {});
	hubs.list().then((h) => (memo.hubs = h), () => {});
	core.storeCatalog().then((c) => (memo.store = c), () => {});
}
