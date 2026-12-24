export interface Box {
	text: string;
	done: boolean;
}

/** Each box of the to-do lists of a doc, in order: what it says, ticked or not (as `box_of` in
 *  the core's file_manager.rs). Not those inside a block of code. */
export function boxes(markdown: string): Box[] {
	const out: Box[] = [];
	let fence: string | undefined;
	for (const line of markdown.split('\n')) {
		const mark = /^\s*(```|~~~)/.exec(line)?.[1];
		if (mark) {
			if (!fence) fence = mark;
			else if (fence === mark) fence = undefined;
		} else if (!fence) {
			const box = /^\s*(?:[-*+]|\d+[.)])\s+\[([ xX])\](\s.*)$/.exec(line);
			if (box) out.push({ text: box[2].trim(), done: box[1] !== ' ' });
		}
	}
	return out;
}
