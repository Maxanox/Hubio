// Copying from the interface. Servo gives pages no `navigator.clipboard` (off,
// see SERVO_EXPERIMENTAL_PREFS) and its `execCommand('copy')` does nothing:
// the shell does it.

import { shell } from './shell.js';

export async function copyText(text: string): Promise<boolean> {
	try {
		await shell.copy(text);
		return true;
	} catch {
		// Out of the shell (a preview in a browser).
		return false;
	}
}

/** For the libraries that only know `navigator.clipboard` (the copy button of
 *  a code block). */
export function provideClipboard() {
	if (typeof navigator === 'undefined' || navigator.clipboard) return;
	const writeText = (text: string) => shell.copy(text).then(() => {});
	Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
}
