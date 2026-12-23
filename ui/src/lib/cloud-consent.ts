// "Never ask" on a card that asks for the cloud model: this task goes, and
// what Hubio reads in the user's files may go from now on (Settings › Models,
// "Keep private tasks on this machine"). Pulse says so, with Undo.

import { core } from './core.js';
import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';

async function keepPrivateHere(on: boolean) {
	const { models } = await core.getSettings();
	session.settings = await core.setSettings({ models: { ...models, private_local: on } });
}

export async function filesMayGo(request: number) {
	await session.resolveRequest(request, 'once');
	try {
		await keepPrivateHere(false);
	} catch (e) {
		session.error = (e as Error).message;
		return;
	}
	pulse.say({
		key: 'files-may-go',
		class: 'message',
		rank: pulse.rank('message'),
		takes_bar: true,
		kind: 'result',
		source: { kind: 'system', id: 'settings' },
		icon: 'check',
		tone: 'accent',
		parts: [{ text: "Hubio won't ask again before using the cloud model" }],
		actions: [{ do: 'local', id: pulse.local(() => keepPrivateHere(true)), label: 'Undo' }],
		duration_ms: 6000
	});
}
