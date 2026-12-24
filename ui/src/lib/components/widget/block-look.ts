// The colours of the blocks Hubio draws by itself: a theme of their own, or
// the page's when the user wants quiet blocks (Settings › Appearance).
import { appearance } from '#lib/appearance.svelte.js';
import { lookOf, pageLook, type Look } from './widget.js';

export const blockLook = (theme: string): Look =>
	appearance.now.blocks === 'quiet' ? { ...pageLook(), background: 'var(--hb-surface)' } : lookOf(theme);
