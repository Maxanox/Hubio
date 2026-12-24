// The links to files that agents write in Markdown (see objects.ts for the
// chips themselves).

const FILE_LINK = /(^|[^!\\])\[([^\][\n]{1,200})\]\(\s*(?:<((?:file:)?[^<>\n]*)>|((?:file:)?(?:\/\/)?\/?~\/(?:[^()\n]|\([^()\n]*\))*?))\s*\)/g;
/** An agent is never told where the home folder is, and may make it up
 *  (`file:///Users/username/Documents/…`): what follows it is right. */
const ELSEWHERE = /(\]\(\s*<?)(?:file:(?:\/\/)?)?\/(?:home|Users)\/[^/\s()<>]+\//g;
/** Code is left as it is: a fenced block, or a piece between backquotes. */
const CODE = /(^[ \t]*(`{3,}|~{3,})[\s\S]*?(?:^[ \t]*\2[ \t]*$|$(?![\s\S]))|`[^`\n]+`(?!\]))/m;

/** A file of the user written as code (`~/Documents/b.xlsx`) is that file: its
 *  chip opens it. A folder, a command or a pattern stays code. */
function named(code: string): string {
	const path = /^`(~\/[^`"<>*?|{}$\n]{1,200}\.[A-Za-z0-9]{1,8})`$/.exec(code)?.[1];
	return path ? `<File id="${path}">${path.slice(path.lastIndexOf('/') + 1)}</File>` : code;
}

/** `text` with everything but its code changed. */
function outsideCode(md: string, change: (text: string) => string): string {
	let out = '';
	for (let rest = md; rest; ) {
		const code = CODE.exec(rest);
		out += change(code ? rest.slice(0, code.index) : rest);
		if (!code) break;
		out += code[0];
		rest = rest.slice(code.index + code[0].length);
	}
	return out;
}
const TARGET = /(!?\[[^\][\n]{0,200}\]\()(?:<([^<>\n]+)>|((?:[^()\s]|\([^()\s]*\))+))(?=\))/g;
const read = (to: string) => {
	try {
		return decodeURIComponent(to);
	} catch {
		// A lone %: the name as it is.
		return to;
	}
};

/** The text of a file of `dir`: what its links and pictures name beside it is
 *  named from the home folder. `[[A title]]` is that title. */
export function placed(md: string, dir: string): string {
	return outsideCode(md, (text) =>
		text
			.replace(TARGET, (whole, before: string, quoted?: string, bare?: string) => {
				const to = quoted ?? bare ?? '';
				if (/^([a-z][a-z0-9+.-]*:|[/#~])/i.test(to)) return whole;
				return `${before}<${dir}/${read(to).replace(/^\.\//, '')}>`;
			})
			.replace(/\[\[([^\][\n]+)\]\]/g, '$1')
	);
}

/** The pictures of the user a text shows (`![](~/Pictures/a.png)`), where the
 *  shell draws them (`url`). */
export function picturesIn(md: string, url: (path: string) => string): string {
	if (!md.includes('![')) return md;
	return outsideCode(md, (text) =>
		text.replace(TARGET, (whole, before: string, quoted?: string, bare?: string) => {
			const path = read(quoted ?? bare ?? '');
			return before[0] === '!' && path.startsWith('~/') ? `${before}<${url(path)}>` : whole;
		})
	);
}

/** A Markdown link to a file of the user (`[Budget](~/Documents/b.xlsx)`), as
 *  agents write them, becomes the chip of that file: a page can't open it, and
 *  the link would show as blocked. */
export function linkedFiles(md: string): string {
	if (md.includes('](')) md = md.replace(ELSEWHERE, '$1~/');
	if (!md.includes('~/')) return md;
	let out = '';
	for (let rest = md; rest; ) {
		const code = CODE.exec(rest);
		const text = code ? rest.slice(0, code.index) : rest;
		out += text.replace(FILE_LINK, (whole, before: string, label: string, quoted?: string, bare?: string) => {
			let path = (quoted ?? bare ?? '').replace(/^file:(?:\/\/)?\/?/, '').replace(/^\/~\//, '~/').trim();
			try {
				path = decodeURIComponent(path);
			} catch {
				// A lone %: the name as it is.
			}
			if (!path.startsWith('~/') || /["<>\n]/.test(path) || path.length > 200) return whole;
			return before + `<File id="${path}">${label.replace(/[`*<>]/g, '').slice(0, 120)}</File>`;
		});
		if (!code) break;
		out += named(code[0]);
		rest = rest.slice(code.index + code[0].length);
	}
	return out;
}
