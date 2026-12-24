// A box of a to-do list, ticked where a doc is only shown (a hub, Files): the
// core writes that one line of the doc, if it still says the same.

import { core } from './core.js';
import { boxes } from './boxes.js';

/** Ticks the `nth` box of the doc shown as `text`. False: it could not. */
export async function tick(path: string, text: string, nth: number, done: boolean): Promise<boolean> {
	const said = boxes(text)[nth]?.text;
	if (said === undefined) return false;
	try {
		await core.filesChange({ action: 'tick', path, nth, text: said, done });
		return true;
	} catch {
		// The doc changed since it was shown: what it says now comes next.
		return false;
	}
}
