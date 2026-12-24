/** What each box of the to-do lists of a doc says, in order (as `box_of` in
 *  the core's file_manager.rs). Not those inside a block of code. */
export function boxes(markdown: string): string[] {
	const out: string[] = [];
	let fence: string | undefined;
	for (const line of markdown.split('\n')) {
		const mark = /^\s*(```|~~~)/.exec(line)?.[1];
		if (mark) {
			if (!fence) fence = mark;
			else if (fence === mark) fence = undefined;
		} else if (!fence) {
			const said = /^\s*(?:[-*+]|\d+[.)])\s+\[[ xX]\](\s.*)$/.exec(line)?.[1];
			if (said !== undefined) out.push(said.trim());
		}
	}
	return out;
}
