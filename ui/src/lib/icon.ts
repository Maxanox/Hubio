// Icons named by data (a widget, an app), from both sets of the OS: Lucide
// (`flame`) and Phosphor (`ph:guitar`). The shell serves the drawings
// (hubio://theme/icons/, docs/icons.md). Hubio's own pages import the icons
// they use from `@lucide/svelte` and `phosphor-svelte` instead.

import type { Component } from 'svelte';

/** An icon imported from either set. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type IconComponent = Component<any, {}, ''>;

export type IconWeight = 'regular' | 'bold' | 'fill' | 'duotone';

export interface Drawing {
	/** The side of its square viewBox. */
	box: number;
	/** What is inside the SVG, in `currentColor`. */
	inner: string;
	phosphor: boolean;
}

const drawings = new Map<string, Promise<Drawing | null>>();

export function drawing(name: string, weight: IconWeight = 'regular'): Promise<Drawing | null> {
	const phosphor = name.startsWith('ph:');
	const path = phosphor ? `ph/${weight}/${name.slice(3)}` : `lucide/${name}`;
	let found = drawings.get(path);
	if (!found) {
		found = fetch(`hubio://theme/icons/${path}.svg`).then(
			async (r) => {
				if (!r.ok) return null;
				const svg = await r.text();
				return {
					box: phosphor ? 256 : 24,
					inner: svg.slice(svg.indexOf('>') + 1, svg.lastIndexOf('</svg>')),
					phosphor
				};
			},
			() => {
				// Not reached (the shell restarts): asked again next time.
				drawings.delete(path);
				return null;
			}
		);
		drawings.set(path, found);
	}
	return found;
}
