// The small things this page keeps from one start of Hubio to the next. The
// engine writes no localStorage to disk for hubio:// addresses, so the shell
// keeps them (crates/hubio-shell/src/home_kept.rs) and gives them back in
// kept.js, which runs before everything else (app.html).

import { shell } from './shell.js';

const kept: Record<string, string> = (globalThis as { hubioKept?: Record<string, string> }).hubioKept ?? {};

/** What was kept under this name, or `null`. */
export function readKept<T>(name: string): T | null {
	try {
		return JSON.parse(kept[name] ?? 'null') as T | null;
	} catch {
		return null;
	}
}

export function keep(name: string, value: unknown) {
	const text = JSON.stringify(value);
	if (kept[name] === text) return;
	kept[name] = text;
	// Not kept: only for this time, then.
	shell.keep(name, text).catch(() => {});
}
