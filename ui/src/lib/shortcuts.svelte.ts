// Les raccourcis clavier de l'OS (Settings › Shortcuts).
//
// Le cœur les garde (crates/hubio-protocol/src/shortcuts.rs : actions,
// défauts, combinaisons refusées ou déjà prises par les apps) ; le shell les
// applique dès que l'accueil lit les réglages, et les passe au compositeur.
// Ici : l'état lu, de quoi afficher une combinaison, et de quoi reconnaître
// une touche dans la page (quand le shell ne l'a pas prise : hors de Servo,
// ou pendant l'enregistrement d'un raccourci).

/** Une action de l'OS qu'un raccourci déclenche. */
export type ShortcutAction =
	| 'search'
	| 'chat'
	| 'web'
	| 'settings'
	| 'home'
	| 'next_window'
	| 'close_app'
	| 'float'
	| 'anywhere'
	| 'web_sidebar'
	| 'add_tab'
	| 'clipboard'
	| 'beside'
	| 'capture'
	| 'find_in_page'
	| 'reading_mode'
	| 'reload_page'
	| 'reopen_page'
	| 'page_back'
	| 'page_forward'
	| 'zoom_in'
	| 'zoom_out'
	| 'zoom_reset';

export interface ShortcutRow {
	id: ShortcutAction;
	name: string;
	combos: string[];
	defaults: string[];
	/** Taken only over a Web page: elsewhere, the key stays the app's. */
	on_a_page?: boolean;
	changed: boolean;
}

export interface ShortcutSettings {
	bindings: Record<ShortcutAction, string[]>;
	actions: ShortcutRow[];
	/** Ce que fait déjà une combinaison ailleurs (`warning`), ou pourquoi elle ne peut pas servir (`refused`). */
	notes: Record<string, { warning?: string; refused?: string }>;
}

/** Les défauts (les mêmes que le cœur), le temps de lire les réglages. */
const DEFAULTS: Record<ShortcutAction, string[]> = {
	search: ['Ctrl+Space', 'Super+K', 'Ctrl+Alt+K'],
	chat: ['Ctrl+J', 'Super+J', 'Ctrl+Alt+J'],
	web: ['Ctrl+T', 'Super+T', 'Ctrl+Alt+T'],
	settings: ['Ctrl+Comma', 'Super+S', 'Ctrl+Alt+S'],
	home: ['Ctrl+Shift+H', 'Super+H', 'Super+Escape', 'Ctrl+Alt+H'],
	next_window: ['Ctrl+Tab', 'Alt+Tab', 'Super+Tab', 'Ctrl+Alt+N'],
	close_app: ['Ctrl+W', 'Super+Q', 'Ctrl+Alt+W'],
	float: ['Ctrl+Shift+P', 'Super+P', 'Ctrl+Alt+P'],
	anywhere: ['Ctrl+Shift+Space', 'Super+G', 'Ctrl+Alt+G'],
	web_sidebar: ['Ctrl+S', 'Super+B', 'Ctrl+Alt+B'],
	add_tab: ['Ctrl+Shift+A', 'Super+A', 'Ctrl+Alt+A'],
	clipboard: ['Ctrl+Shift+V', 'Super+V', 'Ctrl+Alt+V'],
	beside: ['Ctrl+Shift+D', 'Super+D', 'Ctrl+Alt+D'],
	capture: ['Print', 'Ctrl+Shift+S', 'Super+Shift+S'],
	find_in_page: ['Ctrl+F', 'F3'],
	reading_mode: ['F9', 'Ctrl+Alt+R'],
	reload_page: ['Ctrl+R', 'F5'],
	reopen_page: ['Ctrl+Shift+T'],
	page_back: ['Alt+Left'],
	page_forward: ['Alt+Right'],
	zoom_in: ['Ctrl+Equal', 'Ctrl+Shift+Equal'],
	zoom_out: ['Ctrl+Minus'],
	zoom_reset: ['Ctrl+0']
};

export const shortcuts = $state<{ bindings: Record<ShortcutAction, string[]> }>({
	bindings: { ...DEFAULTS }
});

/** Settings › Shortcuts enregistre une touche : les raccourcis ne font rien. */
export const saving = $state({ active: false });

/** Retient les raccourcis d'une réponse du cœur (get/set_settings). */
export function rememberShortcuts<T>(settings: T): T {
	const s = (settings as { shortcuts?: ShortcutSettings } | null)?.shortcuts;
	if (s?.bindings) shortcuts.bindings = { ...DEFAULTS, ...s.bindings };
	return settings;
}

/** Les touches à nom, et le caractère qu'elles montrent. */
const NAMES: Record<string, string> = {
	Space: 'Space',
	Tab: 'Tab',
	Escape: 'Esc',
	Enter: 'Enter',
	Left: '←',
	Right: '→',
	Comma: ',',
	Period: '.',
	Slash: '/',
	Semicolon: ';',
	Quote: "'",
	BracketLeft: '[',
	BracketRight: ']',
	Backslash: '\\',
	Minus: '-',
	Equal: '=',
	Backquote: '`',
	Print: 'Print'
};
const BY_CHARACTER: Record<string, string> = Object.fromEntries(
	Object.entries(NAMES)
		.filter(([, c]) => c.length === 1)
		.map(([n, c]) => [c, n])
);

/** Une combinaison à l'écran : `Ctrl+Comma` → `Ctrl ,`. */
export function display(combo: string, sep = ' '): string {
	return combo
		.split('+')
		.map((p) => NAMES[p] ?? p)
		.join(sep);
}

/** La première combinaison d'une action, à l'écran (`Ctrl J`, ou
 *  `Ctrl+J` dans une phrase avec `sep`), ou ''. */
export function shortcutKey(action: ShortcutAction, sep = ' '): string {
	const c = shortcuts.bindings[action]?.[0];
	return c ? display(c, sep) : '';
}

/** Le nom canonique d'une touche du clavier, ou null (modificateur seul, touche non prise en charge). */
function keyName(e: KeyboardEvent): string | null {
	const k = e.key;
	if (k.length === 1 && /[a-z0-9]/i.test(k)) return k.toUpperCase();
	if (k === ' ') return 'Space';
	if (k === 'ArrowLeft' || k === 'ArrowRight') return k.slice(5);
	if (k.length === 1 && BY_CHARACTER[k]) return BY_CHARACTER[k];
	if (k === 'PrintScreen') return 'Print';
	if (k === 'Tab' || k === 'Escape' || k === 'Enter') return k;
	if (/^F([1-9]|1[0-2])$/.test(k)) return k;
	// Avec AltGr (Ctrl+Alt sur un clavier français) ou un chiffre AZERTY :
	// la place de la touche.
	const c = e.code;
	if (/^Key[A-Z]$/.test(c)) return c.slice(3);
	if (/^Digit[0-9]$/.test(c)) return c.slice(5);
	if (c in NAMES && c !== 'Escape') return c;
	return null;
}

/** La combinaison d'une touche appuyée (`Ctrl+Shift+H`), ou null. */
export function comboOf(e: KeyboardEvent): string | null {
	const shortcutKey = keyName(e);
	if (!shortcutKey) return null;
	return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', shortcutKey]
		.filter(Boolean)
		.join('+');
}

/** L'action liée à une touche appuyée, s'il y en a une. */
export function actionOf(e: KeyboardEvent): ShortcutAction | null {
	const combo = comboOf(e);
	if (!combo) return null;
	for (const [action, combos] of Object.entries(shortcuts.bindings)) {
		if (combos.includes(combo)) return action as ShortcutAction;
	}
	return null;
}
