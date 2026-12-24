// What Super+K can do on the OS itself: go to a place, open a page of
// Settings, change the look, go quiet. Pure (tested in ui/tests):
// run-command.ts carries them out, HubioModal draws them.

export interface Command {
	/** `place:files`, `settings:models`, `do:dark`: what to do. */
	id: string;
	title: string;
	/** Other words that lead here, French ones included. */
	words: string;
	what: string;
	sub?: string;
}

/** How things are now: what is already so isn't offered. */
export interface CommandState {
	theme: 'dark' | 'light' | 'auto';
	calm: boolean;
	reducedMotion: boolean;
}

const place = (id: string, title: string, words = ''): Command => ({ id: 'place:' + id, title, words, what: 'Go to' });
const page = (id: string, title: string, words: string): Command => ({
	id: 'settings:' + id,
	title,
	sub: 'Settings',
	words: words + ' settings preferences réglages',
	what: 'Open'
});
const act = (id: string, title: string, words: string, sub?: string): Command => ({ id: 'do:' + id, title, words, sub, what: 'Do it' });

const FIXED: Command[] = [
	place('home', 'Home', 'start today accueil'),
	place('agenda', 'Agenda', 'calendar events reminders routines calendrier rappels'),
	place('files', 'Files', 'folders documents downloads pictures fichiers dossiers'),
	place('map', 'Map', 'everything knows catalogue carte plan tout'),
	place('hubs', 'Hubs', 'projects projets'),
	place('apps', 'Apps', 'applications'),
	place('games', 'Games', 'steam jeux'),
	place('store', 'Store', 'install download apps magasin installer'),
	place('agents', 'Agents', 'manage'),
	place('components', 'Components', 'rights installed droits composants'),
	place('trash', 'Trash', 'deleted bin corbeille supprimés'),
	{ id: 'settings:', title: 'Settings', words: 'preferences options réglages paramètres', what: 'Open' },
	page('profile', 'Profile', 'name email phone address birthday about me profil nom prénom adresse téléphone moi'),
	page('models', 'Models', 'ai provider cloud key gemini mistral claude local modèles clé'),
	page('safety', 'Safety', 'security approvals permissions strict balanced open sécurité accords'),
	page('connected', 'Connected agents', 'mcp claude code desktop external token connect externes connectés'),
	page('limits', 'Limits', 'agents threads steps minutes limites'),
	page('memory', 'Memory', 'remember facts mémoire souvenirs'),
	page('web', 'Web search', 'engine recherche moteur'),
	page('webpages', 'Web pages', 'sites cookies navigation'),
	page('audit', 'Audit log', 'journal history activity historique'),
	page('privacy', 'Privacy', 'conversations retention confidentialité'),
	page('interface', 'Appearance', 'theme accent colour color backdrop wallpaper size scale apparence thème couleur fond taille'),
	page('pulse', 'Pulse', 'notifications bar calm quiet hours barre'),
	page('shortcuts', 'Keyboard shortcuts', 'keys raccourcis clavier'),
	page('updates', 'Updates', 'update upgrade version mise à jour'),
	page('about', 'About Hubio', 'version à propos'),
	act('machine', 'This computer', 'sound volume brightness battery processor memory disk busy monitor son luminosité batterie mémoire disque moniteur sleep restart shut down éteindre redémarrer veille'),
	act('wifi', 'Wi-Fi', 'wifi network internet connection réseau connexion'),
	act('clipboard', 'Copied lately, and emoji', 'clipboard history paste emoji smiley symbol presse-papiers copier coller émoji'),
	act('capture', 'Capture the screen', 'screenshot screen shot picture print copie capture écran image'),
	act('folder', 'New folder', 'create files nouveau dossier créer', 'In Files'),
	act('text', 'New text file', 'create files nouveau fichier texte créer', 'In Files')
];

/** Everything that can be done now. */
export function commands(state: CommandState): Command[] {
	const looks: Command[] = [];
	if (state.theme !== 'dark') looks.push(act('dark', 'Dark theme', 'night mode sombre nuit appearance'));
	if (state.theme !== 'light') looks.push(act('light', 'Light theme', 'day mode clair jour appearance'));
	if (state.theme !== 'auto') looks.push(act('auto', 'Theme by the hour', 'auto automatic mode automatique', 'Light by day, dark by night'));
	return [
		...FIXED,
		...looks,
		state.calm
			? act('uncalm', 'Leave Calm', 'notifications do not disturb calme')
			: act('calm', 'Calm', 'do not disturb quiet focus silence notifications calme ne pas déranger', 'Only what needs you gets through'),
		state.reducedMotion
			? act('motion', 'Full motion', 'animations mouvement')
			: act('still', 'Reduce motion', 'animations mouvement réduire')
	];
}

const plain = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[\u0300-\u036f]/g, '')
		.toLowerCase();
const wordsOf = (s: string) => plain(s).split(/[^a-z0-9]+/).filter(Boolean);

/** The commands a query names, best first. Every word typed must begin a
 *  word of the command, so a sentence never brings one up by chance. */
export function findCommands(query: string, state: CommandState): Command[] {
	const typed = wordsOf(query);
	if (!typed.length || typed.join('').length < 2) return [];
	const q = typed.join(' ');
	const found: { c: Command; score: number }[] = [];
	for (const c of commands(state)) {
		const title = wordsOf(c.title);
		const all = [...title, ...wordsOf(c.words)];
		if (!typed.every((t) => all.some((w) => w.startsWith(t)))) continue;
		const name = title.join(' ');
		const score = name === q ? 0 : name.startsWith(q) ? 1 : typed.every((t) => title.some((w) => w.startsWith(t))) ? 2 : 3;
		found.push({ c, score });
	}
	return found.sort((a, b) => a.score - b.score).map((f) => f.c);
}

/** The query is a command's own name ("files", "dark theme"): it goes first. */
export const isNamed = (query: string, c: Command | undefined) =>
	!!c && wordsOf(query).join(' ') === wordsOf(c.title).join(' ');
