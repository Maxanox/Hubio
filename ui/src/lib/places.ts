// Where one has been, latest last (`#/hub?id=…`): closing an app goes back
// there rather than leaving an empty page. Said by the layout.

const been: string[] = [];

export function wentTo(hash: string) {
	const place = hash || '#/';
	if (been.at(-1) === place) return;
	been.push(place);
	if (been.length > 30) been.shift();
}

/** The place before this one that is not an app closed since: opening it
 *  again would undo what one just did. */
export function placeBefore(here: string, isOpen: (app: string) => boolean): string {
	for (let i = been.length - 1; i >= 0; i--) {
		const place = been[i];
		if (place === here) continue;
		const app = place.startsWith('#/app?') ? new URLSearchParams(place.slice(6)).get('id') : null;
		if (app === null || isOpen(app)) return place;
	}
	return '#/';
}
