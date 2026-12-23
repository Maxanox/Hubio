// Replying to a passage: the user selects some text in a conversation (with
// Hubio, or in a thread), writes a reply to it, and each reply waits above
// the field until they send. The message carries every passage as Markdown
// `>` lines followed by its reply, which the agent and
// `RequestText.svelte` both read.
//
// A quoted passage is the agent's text, not the user's words: the tasks that
// wrote it go along (`quotes` of `create_task`), so the core gives their
// labels to the new request.

export interface QuotedReply {
	/** Unique in the list. */
	key: number;
	/** The passage. */
	quote: string;
	/** What the user answers to it. */
	reply: string;
	/** The tasks whose replies hold the passage. */
	tasks: number[];
	/** The conversation it was selected in: it only goes out there. */
	conversation: string;
}

/** A passage selected on the page. */
export interface Passage {
	quote: string;
	tasks: number[];
}

/** A longer passage is cut (a message to a thread holds 4000 characters). */
const MAX_QUOTE = 1200;

const BLOCKS = new Set([
	'P', 'DIV', 'LI', 'UL', 'OL', 'PRE', 'BLOCKQUOTE', 'TABLE', 'TR', 'SECTION', 'ARTICLE',
	'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'HR'
]);

/** The text of a selected fragment, one line per block. Not
 *  `Selection.toString()`, which leaves out links and object chips (they
 *  are `user-select: none` elsewhere) and differs between engines. */
function readText(node: Node): string {
	if (node.nodeType === Node.TEXT_NODE) return (node.nodeValue ?? '').replace(/\s+/g, ' ');
	if (node instanceof Element) {
		if (node.matches('svg, style, script, button:not(.hb-object), .katex-mathml')) return '';
		if (node.tagName === 'BR') return '\n';
		// Code keeps its lines.
		if (node.tagName === 'PRE') return `\n${node.textContent ?? ''}\n`;
	}
	const inner = [...node.childNodes].map(readText).join('');
	if (!(node instanceof Element)) return inner;
	if (/^T[DH]$/.test(node.tagName)) return inner + ' ';
	return BLOCKS.has(node.tagName) ? `\n${inner}\n` : inner;
}

const tidy = (text: string) =>
	text
		.replace(/[\u200B\u2060\uFEFF]/g, '')
		.replace(/[ \t]*\n[ \t]*/g, '\n')
		.replace(/\n{2,}/g, '\n')
		.trim();

/** The passage a range holds inside the conversation `feed`, or null. The
 *  text comes from the messages it crosses (`data-quotable`, with the task
 *  that wrote it if it is an agent's text), not from what surrounds them. */
export function passageOf(range: Range, feed: HTMLElement): Passage | null {
	const parts: string[] = [];
	const tasks = new Set<number>();
	for (const message of feed.querySelectorAll<HTMLElement>('[data-quotable]')) {
		if (!range.intersectsNode(message)) continue;
		const part = document.createRange();
		part.selectNodeContents(message);
		if (part.compareBoundaryPoints(Range.START_TO_START, range) < 0) part.setStart(range.startContainer, range.startOffset);
		if (part.compareBoundaryPoints(Range.END_TO_END, range) > 0) part.setEnd(range.endContainer, range.endOffset);
		const text = tidy(readText(part.cloneContents()));
		if (!text) continue;
		parts.push(text);
		const task = Number(message.dataset.quotable);
		if (task) tasks.add(task);
	}
	const all = Array.from(parts.join('\n'));
	if (all.length === 0) return null;
	const quote = all.length > MAX_QUOTE ? all.slice(0, MAX_QUOTE - 1).join('').trimEnd() + '…' : all.join('');
	return { quote, tasks: [...tasks] };
}

/** An object tag in a passage is not a reference the user chose. */
const neutral = (text: string) => text.replace(/<(?=\s*\/?\s*(Viewing|Hub|App|Thread|Agent|File|Item)\b)/gi, '‹');

/** The message to send: each passage with its reply, then the field's text. */
export function composeReplies(replies: QuotedReply[], text: string): string {
	const parts = replies.map(
		(r) =>
			neutral(r.quote)
				.split('\n')
				.map((l) => `> ${l}`)
				.join('\n') + `\n\n${r.reply}`
	);
	if (text) parts.push(text);
	return parts.join('\n\n');
}

export const quotedTasks = (replies: QuotedReply[]) => [...new Set(replies.flatMap((r) => r.tasks))];

export type MessagePart = { type: 'quote' | 'text'; text: string };

/** A message cut into its quoted passages and what the user wrote. */
export function splitQuotes(message: string): MessagePart[] {
	const out: MessagePart[] = [];
	for (const line of message.split('\n')) {
		const quoted = /^> ?(.*)$/.exec(line);
		const type = quoted ? 'quote' : 'text';
		const text = quoted ? quoted[1] : line;
		const last = out.at(-1);
		if (last?.type === type) last.text += '\n' + text;
		else out.push({ type, text });
	}
	return out
		.map((p) => ({ ...p, text: p.text.replace(/^\n+|\s+$/g, '') }))
		.filter((p) => p.text);
}

/** The message without the passages it quotes (titles, tooltips). */
export function withoutQuotes(message: string): string {
	const parts = splitQuotes(message);
	if (!parts.some((p) => p.type === 'quote')) return message;
	const own = parts.filter((p) => p.type === 'text').map((p) => p.text);
	return own.join('\n\n') || '(a quoted passage)';
}
