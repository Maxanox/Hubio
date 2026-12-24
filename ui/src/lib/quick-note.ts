// A thought kept without leaving what one does: a line of the doc "Quick
// notes", under its day.

import { core } from './core.js';
import { pulse } from './pulse.svelte.js';

export async function keepNote(text: string) {
	const day = new Date().toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
	const { undo } = await core.filesChange({ action: 'note', text, day });
	pulse.say({
		key: 'note:kept',
		class: 'message',
		rank: pulse.rank('message'),
		takes_bar: true,
		kind: 'result',
		source: { kind: 'system', id: 'docs' },
		icon: 'doc',
		tone: 'accent',
		parts: [{ text: 'Kept in ' }, { text: 'Quick notes', data: true }],
		actions: undo === undefined ? [] : [{ do: 'local', id: pulse.local(async () => void (await core.filesUndo(undo))), label: 'Undo' }],
		duration_ms: 5000
	});
}
