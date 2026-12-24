import { keep, readKept } from '../kept.js';
import type { Emoji } from './search.js';

const LAST = 'emoji';
/** Those used last, the last first. */
export const lastEmoji = (): Emoji[] => readKept<Emoji[]>(LAST) ?? [];
export function usedEmoji({ emoji, name, french, words }: Emoji) {
	keep(LAST, [{ emoji, name, french, words }, ...lastEmoji().filter((x) => x.emoji !== emoji)].slice(0, 6));
}
