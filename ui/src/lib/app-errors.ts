// An app an agent wrote was never seen running by its author. When it hits an
// error it did not catch, Pulse says so, with « Fix it »: Hubio opens with the
// request ready, error included, for the user to send. Never sent by itself:
// the words of the error are the app's own.

import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';
import type { WindowInfo } from './shell.js';

const said = new Set<string>();

export function sayAppError(view: WindowInfo | undefined, app: { id: string; name: string; generated: boolean } | null) {
	if (!view?.error || !app?.generated) return;
	const key = `${view.id}:${view.error}`;
	if (said.has(key)) return;
	said.add(key);
	const error = view.error;
	pulse.say({
		key: `app-error:${app.id}`,
		class: 'message',
		rank: pulse.rank('message'),
		takes_bar: true,
		kind: 'result',
		source: { kind: 'app', id: app.id },
		icon: 'alert',
		tone: 'warn',
		parts: [{ text: `${app.name} hit an error` }],
		actions: [
			{
				do: 'local',
				id: pulse.local(async () => {
					session.draft = `Fix the app ${app.name} (${app.id}). It hits this error: “${error}”`;
					session.openModal('chat');
				}),
				label: 'Fix it'
			}
		],
		duration_ms: 12000
	});
}
