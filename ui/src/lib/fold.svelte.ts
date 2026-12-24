// A side column that can be folded (Files, Agenda), and that is remembered.
// Same button and same keys as in Docs and Tables (ui/theme/pane.js).

import { keep, readKept } from './kept.js';

export class Fold {
	#name: string;
	/** The column is folded. */
	on = $state(false);

	constructor(name: string) {
		this.#name = `fold:${name}`;
		this.on = readKept<boolean>(this.#name) === true;
	}

	toggle = () => {
		this.on = !this.on;
		keep(this.#name, this.on);
	};

	/** Ctrl+Shift+L, on the window of the page. */
	key = (e: KeyboardEvent) => {
		if (!e.ctrlKey || !e.shiftKey || e.altKey || e.key.toLowerCase() !== 'l') return;
		e.preventDefault();
		this.toggle();
	};
}
