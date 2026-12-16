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
	| 'add_tab';

export interface ShortcutRow {
	id: ShortcutAction;
	name: string;
	combos: string[];
	defaults: string[];
	changed: boolean;
}

export interface ShortcutSettings {
	bindings: Record<ShortcutAction, string[]>;
	actions: ShortcutRow[];
	/** Ce que fait déjà une combinaison ailleurs (`warning`), ou pourquoi elle ne peut pas servir (`refused`). */
	notes: Record<string, { warning?: string; refused?: string }>;
}

/** Les défauts (les mêmes que le cœur), le temps de lire les réglages. */
const DEFAUTS: Record<ShortcutAction, string[]> = {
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
	add_tab: ['Ctrl+Shift+A', 'Super+A', 'Ctrl+Alt+A']
};

export const raccourcis = $state<{ bindings: Record<ShortcutAction, string[]> }>({
	bindings: { ...DEFAUTS }
});

/** Settings › Shortcuts enregistre une touche : les raccourcis ne font rien. */
export const enregistrement = $state({ actif: false });

/** Retient les raccourcis d'une réponse du cœur (get/set_settings). */
export function retenirRaccourcis<T>(settings: T): T {
	const s = (settings as { shortcuts?: ShortcutSettings } | null)?.shortcuts;
	if (s?.bindings) raccourcis.bindings = { ...DEFAUTS, ...s.bindings };
	return settings;
}

/** Les touches à nom, et le caractère qu'elles montrent. */
const NOMS: Record<string, string> = {
	Space: 'Space',
	Tab: 'Tab',
	Escape: 'Esc',
	Enter: 'Enter',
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
	Backquote: '`'
};
const PAR_CARACTERE: Record<string, string> = Object.fromEntries(
	Object.entries(NOMS)
		.filter(([, c]) => c.length === 1)
		.map(([n, c]) => [c, n])
);

/** Une combinaison à l'écran : `Ctrl+Comma` → `Ctrl ,`. */
export function afficher(combo: string, sep = ' '): string {
	return combo
		.split('+')
		.map((p) => NOMS[p] ?? p)
		.join(sep);
}

/** La première combinaison d'une action, à l'écran (`Ctrl J`, ou
 *  `Ctrl+J` dans une phrase avec `sep`), ou ''. */
export function touche(action: ShortcutAction, sep = ' '): string {
	const c = raccourcis.bindings[action]?.[0];
	return c ? afficher(c, sep) : '';
}

/** Le nom canonique d'une touche du clavier, ou null (modificateur seul, touche non prise en charge). */
function nomDeTouche(e: KeyboardEvent): string | null {
	const k = e.key;
	if (k.length === 1 && /[a-z0-9]/i.test(k)) return k.toUpperCase();
	if (k === ' ') return 'Space';
	if (k.length === 1 && PAR_CARACTERE[k]) return PAR_CARACTERE[k];
	if (k === 'Tab' || k === 'Escape' || k === 'Enter') return k;
	if (/^F([1-9]|1[0-2])$/.test(k)) return k;
	// Avec AltGr (Ctrl+Alt sur un clavier français) ou un chiffre AZERTY :
	// la place de la touche.
	const c = e.code;
	if (/^Key[A-Z]$/.test(c)) return c.slice(3);
	if (/^Digit[0-9]$/.test(c)) return c.slice(5);
	if (c in NOMS && c !== 'Escape') return c;
	return null;
}

/** La combinaison d'une touche appuyée (`Ctrl+Shift+H`), ou null. */
export function comboDe(e: KeyboardEvent): string | null {
	const touche = nomDeTouche(e);
	if (!touche) return null;
	return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', touche]
		.filter(Boolean)
		.join('+');
}

/** L'action liée à une touche appuyée, s'il y en a une. */
export function actionDe(e: KeyboardEvent): ShortcutAction | null {
	const combo = comboDe(e);
	if (!combo) return null;
	for (const [action, combos] of Object.entries(raccourcis.bindings)) {
		if (combos.includes(combo)) return action as ShortcutAction;
	}
	return null;
}
