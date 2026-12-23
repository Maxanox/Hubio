// Copying from the interface. Servo has no `navigator.clipboard` here (it is
// off for every page, see SERVO_EXPERIMENTAL_PREFS): the text goes through a
// field out of sight and `execCommand('copy')`.

export function copyText(text: string): boolean {
	const back = document.activeElement as HTMLElement | null;
	const field = document.createElement('textarea');
	field.value = text;
	field.setAttribute('aria-hidden', 'true');
	field.style.cssText = 'position:fixed;left:-100rem;top:0;width:1rem;height:1rem';
	document.body.append(field);
	field.focus();
	field.select();
	let done = false;
	try {
		done = document.execCommand('copy');
	} catch {
		done = false;
	}
	field.remove();
	back?.focus?.();
	return done;
}

/** For the libraries that only know `navigator.clipboard` (the copy button of
 *  a code block). */
export function provideClipboard() {
	if (typeof navigator === 'undefined' || navigator.clipboard) return;
	const writeText = async (text: string) => {
		if (!copyText(text)) throw new Error('copy refused');
	};
	Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
}
