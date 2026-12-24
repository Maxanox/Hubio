// "Never ask" on a card that asks for the cloud model: this task goes, and
// what Hubio reads may go from now on. For a task that read only the user's
// files, `model.private` of Settings › Safety; for one that also read what
// others wrote (an invitation, a Web page), `model.both` too. What such a task
// may do stays as it is: only where its model runs changes. Pulse says so,
// with Undo.

import { asksForCloud, core, type PendingRequest, type SafetyChoice } from './core.js';
import { pulse } from './pulse.svelte.js';
import { session } from './session.svelte.js';

export async function neverAskForCloud(p: PendingRequest) {
	const cells = p.labels?.untrusted ? ['model.private', 'model.both'] : ['model.private'];
	const before: Record<string, SafetyChoice | null> = {};
	try {
		const { overrides } = await core.getSafety();
		for (const c of cells) before[c] = overrides[c] ?? null;
		const said = await core.setSafety({ overrides: Object.fromEntries(cells.map((c) => [c, 'cloud' as const])) });
		if ('needs_confirmation' in said) {
			// Something else is open that makes this one risky: not from a card.
			session.error = `${said.needs_confirmation[0].risk} To allow it anyway: Settings › Safety › Private and untrusted task.`;
			return;
		}
	} catch (e) {
		session.error = (e as Error).message;
		return;
	}
	await session.resolveRequest(p.request, 'once');
	// The others that wait for the same answer have it.
	for (const other of session.pending)
		if (other.request !== p.request && asksForCloud(other) && (p.labels?.untrusted || !other.labels?.untrusted))
			await session.resolveRequest(other.request, 'once');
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
		actions: [{ do: 'local', id: pulse.local(async () => void (await core.setSafety({ overrides: before }))), label: 'Undo' }],
		duration_ms: 6000
	});
}
