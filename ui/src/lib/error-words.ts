// What may go in a request to Hubio of an error an app hit. The user sends the
// request in their own name, and an error often quotes what the app was
// reading (a file, a page of the Web): only the engine's own words are kept,
// with the names of the code, never a message from elsewhere.

const NAME = String.raw`[\w$.()\[\]]{1,60}`;
const ENGINE = new RegExp(
	`^(?:${NAME} is (?:not defined|not a function|not a constructor|not iterable|undefined|null)` +
		`|can't access property "?[\\w$]{1,60}"?(?:, ${NAME} is (?:undefined|null))?` +
		`|(?:ambiguous |indirect )?import not found: [\\w$]{1,60}` +
		`|too much recursion|invalid array length|invalid assignment to const '?[\\w$]{1,60}'?)$`
);

/** "ReferenceError: total is not defined (app.js:12)"; without the message if
 *  it is not one of the engine's. */
export function errorWords(said: string): string {
	const [, kind = 'Error', message = '', at = ''] = /^(?:(\w{0,20}Error): )?(.*?)(?: \(([\w.-]{1,60}:\d+)\))?$/.exec(said) ?? [];
	const known = ENGINE.test(message) ? `: ${message}` : '';
	return `${kind}${known}${at ? ` (${at})` : ''}`;
}
