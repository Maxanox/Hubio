// The part of the screen the user drags over (components/asks/Capture.svelte).
// Pure: tested in ui/tests/capture.test.ts.

export interface Box {
	x: number;
	y: number;
	width: number;
	height: number;
}

/** The part between two corners, whichever way it is dragged, within the
 *  screen. */
export function between(a: { x: number; y: number }, b: { x: number; y: number }, width: number, height: number): Box {
	const within = (v: number, max: number) => Math.max(0, Math.min(max, v));
	const [x1, x2] = [within(a.x, width), within(b.x, width)].sort((m, n) => m - n);
	const [y1, y2] = [within(a.y, height), within(b.y, height)].sort((m, n) => m - n);
	return { x: x1, y: y1, width: x2 - x1, height: y2 - y1 };
}

/** The name of its file, by the time it was taken: they sort by date. */
export function shotName(at: Date): string {
	const two = (n: number) => String(n).padStart(2, '0');
	const day = `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;
	return `Screenshot ${day} at ${two(at.getHours())}.${two(at.getMinutes())}.${two(at.getSeconds())}.png`;
}
