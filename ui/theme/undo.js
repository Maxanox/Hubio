// Ctrl+Z in a text field, which Servo does not have. hubio-shell injects this
// script in every window: home, apps and sites. A page that has its own (it
// stops the key) keeps it.
(() => {
	if (window.__hubioUndo) return;
	window.__hubioUndo = true;

	/** Letters typed one after the other come back together, a word at most. */
	const PAUSE_MS = 700;
	const MOST = 200;
	const TYPES = ['text', 'search', 'url', 'tel', 'email', 'number', ''];

	/** Of each field: { past, future, now, at, key }. `now` is what it held
	 *  last; `key`: a key was pressed in it since. */
	const kept = new WeakMap();

	const isField = (x) =>
		(x instanceof HTMLTextAreaElement ||
			(x instanceof HTMLInputElement && TYPES.includes(x.getAttribute('type')?.toLowerCase() ?? ''))) &&
		!x.readOnly &&
		!x.disabled;

	function snap(field) {
		let caret = null;
		// Not every type has one (number, email).
		try {
			caret = field.selectionStart;
		} catch {}
		return { value: field.value, caret: caret ?? field.value.length };
	}

	const space = (text) => /\s$/.test(text);

	/** Takes note of what it holds now. */
	function note(field) {
		const now = snap(field);
		const k = kept.get(field);
		// The page put something else in it, without a key: it starts from there.
		if (!k || (k.now.value !== now.value && !k.key)) {
			const start = { past: [], future: [], now, at: 0, key: false };
			kept.set(field, start);
			return start;
		}
		if (k.now.value === now.value) {
			k.now = now;
			return k;
		}
		const time = Date.now();
		const much = Math.abs(now.value.length - k.now.value.length) > 1;
		const word = space(now.value.slice(0, now.caret)) && !space(k.now.value.slice(0, k.now.caret));
		if (!k.past.length || much || word || time - k.at > PAUSE_MS) {
			k.past.push(k.now);
			if (k.past.length > MOST) k.past.shift();
		}
		Object.assign(k, { future: [], now, at: time });
		return k;
	}

	const field = (event) => {
		const x = event.composedPath?.()[0] ?? event.target;
		return isField(x) ? x : null;
	};

	/** The user is about to change it. Servo says `input` late, when the next
	 *  key can be there already: each key takes note of what the last one did. */
	function look(event) {
		const x = field(event);
		if (x) note(x).key = event.type !== 'focusin';
	}
	window.addEventListener('focusin', look, true);
	window.addEventListener('keydown', look, true);
	window.addEventListener('paste', look, true);
	window.addEventListener('input', (event) => event.isTrusted && field(event) && note(field(event)), true);

	// Last: the page had the key first.
	window.addEventListener('keydown', (event) => {
		if (event.defaultPrevented || !(event.ctrlKey || event.metaKey) || event.altKey) return;
		const key = event.key.toLowerCase();
		if (key !== 'z' && key !== 'y') return;
		const x = field(event);
		if (!x) return;
		event.preventDefault();
		const k = note(x);
		const redo = key === 'y' || event.shiftKey;
		const [from, to] = redo ? [k.future, k.past] : [k.past, k.future];
		const then = from.pop();
		if (!then) return;
		to.push(k.now);
		Object.assign(k, { now: then, at: 0 });
		// By the setter of the browser, not that of a framework, which would
		// take it for its own and say nothing.
		const type = x instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
		Object.getOwnPropertyDescriptor(type.prototype, 'value').set.call(x, then.value);
		try {
			x.setSelectionRange(then.caret, then.caret);
		} catch {}
		x.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
	});
})();
