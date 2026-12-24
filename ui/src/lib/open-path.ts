// Opens a file of the user where it is read: a doc or a table in its app, any
// other file in Files.
import { resolve } from '$app/paths';
import { goto } from '$app/navigation';
import { files } from './files.svelte.js';
import { appFor } from './files.js';
import { session } from './session.svelte.js';

export function openPath(path: string) {
	if (session.modal) session.closeWithoutReturn();
	const app = appFor(path);
	if (app) void goto(resolve('/app') + '?id=' + app + '&item=' + encodeURIComponent(path));
	else void files.show(path, true);
}
