// A right, as the user reads it: "write in ~/Documents" instead of
// `fs:~/Documents:write`. Same sentences as `describe_capability` in
// crates/hubio-core/src/apps.rs, said as an action.

const KNOWN: Record<string, string> = {
	'agenda:*:read': 'read your agenda',
	'agenda:item:write': 'change your agenda',
	'agenda:routine:write': 'change what Hubio does by itself on a schedule',
	'model:cloud:invoke': 'send this work to the cloud model',
	'model:cloud:private': 'send this private work to the cloud model'
};

const FILES: Record<string, string> = {
	list: 'see the files in',
	read: 'read',
	write: 'write in',
	move: 'move',
	delete: 'move to the trash'
};

/** What a right allows, starting with a verb; the right itself if unknown. */
export function describeRight(capability: string): string {
	const known = KNOWN[capability];
	if (known) return known;
	const kind = capability.slice(0, capability.indexOf(':'));
	const end = capability.lastIndexOf(':');
	const scope = capability.slice(kind.length + 1, end);
	const action = capability.slice(end + 1);
	if (kind === 'fs' && FILES[action]) {
		return `${FILES[action]} ${scope === '~' ? 'your files' : scope}`;
	}
	if (kind === 'tool') return `use the ${scope} tool`;
	if (kind === 'web') return scope === '*' ? 'go on the Web' : `open pages of ${scope}`;
	if (kind === 'widget') return `${action} a widget`;
	return capability;
}

/** Does this text look like a raw right (`fs:~/a:write`)? */
export const isRight = (text: string) => /^[a-z]+:\S.*:[a-z]+$/.test(text);

const upper = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** A reason given by the core or a model, with raw rights put into words. */
export const readable = (text: string) => (isRight(text) ? upper(describeRight(text)) : text);
