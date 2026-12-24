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
