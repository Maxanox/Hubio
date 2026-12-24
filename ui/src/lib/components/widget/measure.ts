// What is wrong with a widget once drawn: cut texts, words too long, parts out
// of the card, empty space. Said in words for the agent that made it.

/** A pixel or two off is not worth a word. */
const SLACK = 2;
/** Under this share of the card between its first and last content, the rest is empty. */
const FULL_ENOUGH = 0.55;

const quoted = (s: string) => `"${s.length > 40 ? s.slice(0, 39) + '…' : s}"`;

let pen: CanvasRenderingContext2D | null | undefined;
/** The width of a word in this font. */
function widthOf(word: string, style: CSSStyleDeclaration): number {
	if (pen === undefined) pen = document.createElement('canvas').getContext('2d');
	if (!pen) return 0;
	pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
	const spacing = parseFloat(style.letterSpacing) || 0;
	return pen.measureText(word).width + spacing * word.length;
}

/** The faults of the widget drawn in `box`, in the size `size`. */
export function measure(box: HTMLElement, size: string): string[] {
	const facts: string[] = [];
	const card = box.getBoundingClientRect();
	let top = Infinity;
	let bottom = -Infinity;
	let left = Infinity;
	let right = -Infinity;
	const seen = (r: { top: number; bottom: number; left: number; right: number }) => {
		top = Math.min(top, r.top);
		bottom = Math.max(bottom, r.bottom);
		left = Math.min(left, r.left);
		right = Math.max(right, r.right);
	};

	for (const el of box.querySelectorAll<HTMLElement>('.text, .title, .value, .caption, .name, .when, .ticks span')) {
		const text = (el.textContent ?? '').trim();
		if (!text) continue;
		const r = el.getBoundingClientRect();
		const style = getComputedStyle(el);
		const oneLine = style.whiteSpace === 'nowrap';
		if (r.width < 1 || r.height < 1) {
			facts.push(`${size}: the text ${quoted(text)} has no room and does not show`);
			continue;
		}
		// The words themselves: the box of a text can be stretched.
		const long = widthOf(text, style) || r.width;
		const lines = oneLine ? 1 : Math.ceil(long / r.width);
		const wide = Math.min(r.width, long);
		const high = Math.min(r.height, lines * (parseFloat(style.lineHeight) || r.height));
		const start = r.left + (style.textAlign === 'right' ? r.width - wide : style.textAlign === 'center' ? (r.width - wide) / 2 : 0);
		seen({ top: r.top, bottom: r.top + high, left: start, right: start + wide });
		if (oneLine && el.scrollWidth > el.clientWidth + SLACK) {
			facts.push(`${size}: the text ${quoted(text)} is cut (needs ${el.scrollWidth} px, has ${el.clientWidth})`);
		} else if (!oneLine && style.overflow === 'hidden' && el.scrollHeight > el.clientHeight + 4) {
			facts.push(`${size}: the text ${quoted(text)} has more lines than it can show`);
		} else if (!oneLine) {
			const word = text.split(/\s+/).find((w) => widthOf(w, style) > r.width * 1.03 + SLACK);
			if (word) facts.push(`${size}: the word ${quoted(word)} does not fit (needs ${Math.ceil(widthOf(word, style))} px, has ${Math.floor(r.width)})`);
		}
		const out = Math.max(card.left - r.left, r.right - card.right, card.top - r.top, r.bottom - card.bottom);
		if (out > SLACK) facts.push(`${size}: the text ${quoted(text)} goes ${Math.round(out)} px out of the card`);
	}
	for (const el of box.querySelectorAll('.art, .icon, .ring-gauge, .chart, .points, .track, .steps, .simple > .bar')) {
		const r = el.getBoundingClientRect();
		if (r.width < 1 || r.height < 1) continue;
		seen(r);
		const kind = el.classList[0];
		const name = kind === 'art' ? 'drawing' : kind === 'ring-gauge' ? 'ring' : kind === 'points' ? 'dots' : kind === 'track' || kind === 'steps' ? 'bar' : kind;
		const wide = Math.min(r.right, card.right) - Math.max(r.left, card.left);
		const high = Math.min(r.bottom, card.bottom) - Math.max(r.top, card.top);
		const shown = (Math.max(0, wide) * Math.max(0, high)) / (r.width * r.height);
		if (shown < 0.9) facts.push(`${size}: ${Math.round((1 - shown) * 100)}% of a ${name} is out of the card (fine only if meant)`);
	}
	// A filled panel is content too.
	for (const el of box.querySelectorAll<HTMLElement>('.stack, .tile-grid, .z')) {
		if (el.style.background || el.style.backgroundColor) seen(el.getBoundingClientRect());
	}
	// A drawing or a shape that covers the card fills it.
	const covered = [...box.querySelectorAll('.cover, .scene')].some((el) => el.getBoundingClientRect().height > card.height * 0.8);
	if (!covered && bottom > top) {
		const high = (bottom - top) / card.height;
		const wide = (right - left) / card.width;
		if (high < FULL_ENOUGH) facts.push(`${size}: the content fills only ${Math.round(high * 100)}% of the height, the rest is empty (fine only if meant)`);
		else if (wide < FULL_ENOUGH) facts.push(`${size}: the content fills only ${Math.round(wide * 100)}% of the width, the rest is empty (fine only if meant)`);
	}
	return facts;
}
