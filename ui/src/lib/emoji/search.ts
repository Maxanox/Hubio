// Emoji by what they are called, in English and in French. The list
// (emoji.txt: the emoji, its two names, other words; from emojibase-data) is only
// read when something is searched in the clipboard.

export interface Emoji {
	emoji: string;
	name: string;
	/** Its name in French, without accents. */
	french: string;
	words: string;
}

const plain = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[\u0300-\u036f]/g, '')
		.toLowerCase()
		.replaceAll('œ', 'oe');

export function readEmoji(list: string): Emoji[] {
	return list.split('\n').map((line) => {
		const [emoji, name, french, words] = line.split('\t');
		return { emoji, name, french: plain(french), words: ` ${plain(`${name} ${french} ${words}`)}` };
	});
}

/** Of those that match as well, the ones that people mean most of the time. */
const USUAL = [...new Intl.Segmenter().segment('❤️👍😂🎉🙏😊🔥✅👏😍🚀👀🤔😢😭😉🥳💪👌✨⭐☀️🎄🎁😅💡⚠️❌👋😀😎😡😱🌍☕🍕🍷🎂🏠📅📌📎🔒🔑')].map((x) => x.segment);

/** Those that have all these words, the closest first: by its name, then by
 *  a whole word, then by the start of one. */
export function searchEmoji(all: Emoji[], query: string, most = 8): Emoji[] {
	const asked = plain(query).split(/\s+/).filter(Boolean);
	if (!asked.length || asked.join('').length < 2) return [];
	const score = (e: Emoji) => {
		const names = [plain(e.name), e.french];
		if (names.includes(asked.join(' '))) return 4;
		const whole = asked.every((w) => `${e.words} `.includes(` ${w} `));
		const usual = USUAL.indexOf(e.emoji);
		if (whole && usual >= 0) return 6 - usual / USUAL.length;
		if (names.some((n) => n.startsWith(asked[0]))) return 3;
		return whole ? 2 : 1;
	};
	return all
		.filter((e) => asked.every((w) => e.words.includes(' ' + w)))
		.map((e, i) => ({ e, i, s: score(e) }))
		.sort((a, b) => b.s - a.s || a.i - b.i)
		.slice(0, most)
		.map((x) => x.e);
}

let list: Promise<Emoji[]> | null = null;
export const allEmoji = () => (list ??= import('./emoji.txt?raw').then((m) => readEmoji(m.default)));
