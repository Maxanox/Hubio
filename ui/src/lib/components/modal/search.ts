// Ce que Hubio propose quand on l'ouvre (Super+K) : sans rien taper, ce qui
// touche la page à l'écran, puis de quoi reprendre, des hubs et des apps ;
// en tapant, ce qui correspond, la page à l'écran d'abord. Pur : le modal
// fournit les données et sait ouvrir chaque chose.

import type { Emoji } from '#lib/emoji/search.js';
import type { AppInfo, OsItem, RecentUse, SearchHit, Task } from '#lib';
import type { HubMember, HubSummary } from '#lib/hubs.js';
import type { Here } from '#lib/here.js';
import type { Clip } from '#lib/shell.js';
import { instantAnswer } from '#lib/instant.js';
import { readWhen } from '#lib/when.js';
import { lasting, readTimer, type TimerAsked } from '#lib/timer.js';
import { comingUp, draftOf, repeatText, whenText } from '#lib/agenda.js';
import type { AgendaDraft, AgendaItem } from '#lib/core.js';
import { findCommands, isNamed, type Command, type CommandState } from './commands.js';
import { stripTags } from '#lib/objects.js';
import { threadTitle } from '#lib/threads.js';

export type Kind = 'ask' | 'conversation' | 'here' | 'hub' | 'app' | 'command' | 'doc' | 'file' | 'thread' | 'agent' | 'web' | 'answer' | 'clip' | 'emoji' | 'agenda' | 'planned' | 'note' | 'timer';

export interface Result {
	/** Offered, but Enter goes to Hubio unless the user picks it. */
	weak?: boolean;
	key: string;
	kind: Kind;
	title: string;
	sub?: string;
	/** Ce que fait Entrée, à droite (« Open hub », « App »). */
	what: string;
	/** Pour l'icône : l'identifiant de l'app, du hub ou de l'agent. */
	id?: string;
	/** Une étiquette en accent (« you are here »). */
	here?: boolean;
	/** Un accord attend dans ce hub. */
	pending?: number;
	/** What it is as a hub member: the line can be dragged into a hub
	 *  (#lib/drag.svelte.ts). */
	member?: HubMember;
	/** What Enter copies (an answer given while typing). */
	copy?: string;
	/** What Enter puts in the agenda. */
	agenda?: AgendaDraft;
	/** The timer Enter starts. */
	timer?: TimerAsked;
	/** What Enter adds to the quick notes. */
	note?: string;
	/** A colour to show beside it. */
	swatch?: string;
}

export interface ResultGroup {
	title: string;
	/** Le groupe de la page à l'écran : surligné. */
	here?: boolean;
	results: Result[];
}

export interface SearchData {
	query: string;
	here: Here | null;
	hubs: HubSummary[];
	/** Ce que le catalogue du cœur trouve dans tout l'OS (docs, fichiers, agents). */
	things?: OsItem[];
	apps: AppInfo[];
	/** The agenda, with the user's other calendars. */
	planned?: AgendaItem[];
	recent: RecentUse[];
	threads: Task[];
	/** Ce que l'index du cœur trouve dans le texte des conversations. */
	found?: SearchHit[];
	/** Il y a une conversation avec Hubio à reprendre : sa dernière demande. */
	last?: string;
	/** Accords en attente par hub. */
	waits: Record<string, number>;
	agent: (id?: string) => string | undefined;
	/** Le moteur de « Search the Web » (Settings › Interface). */
	engine?: SearchEngine;
	/** The look and Calm, as they are now. */
	state: CommandState;
}

/** Les moteurs de recherche Web proposés (Settings › Interface) : la page
 *  de leurs résultats s'ouvre en visite. Les clés sont celles du cœur
 *  (`interface.web_search`). */
export const ENGINES = {
	duckduckgo: { name: 'DuckDuckGo', url: 'https://duckduckgo.com/?q=' },
	google: { name: 'Google', url: 'https://www.google.com/search?q=' },
	bing: { name: 'Bing', url: 'https://www.bing.com/search?q=' },
	brave: { name: 'Brave Search', url: 'https://search.brave.com/search?q=' },
	ecosia: { name: 'Ecosia', url: 'https://www.ecosia.org/search?q=' }
} as const;
export type SearchEngine = keyof typeof ENGINES;

/** L'adresse de la page des résultats pour une recherche. */
export function searchUrl(engine: SearchEngine, query: string): string {
	return (ENGINES[engine] ?? ENGINES.duckduckgo).url + encodeURIComponent(query.trim());
}

/** Chercher sur le Web : la page des résultats, ouverte en visite. */
function searchResult(engine: SearchEngine, query: string): Result {
	const q = query.trim();
	return {
		key: 'search:' + searchUrl(engine, q),
		kind: 'web',
		title: q,
		sub: 'Search with ' + (ENGINES[engine] ?? ENGINES.duckduckgo).name,
		what: 'Search'
	};
}

export const stripAccents = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();

/** Le texte coupé autour de ce qui correspond, pour le surligner. */
export function splitObjects(text: string, query: string): [string, string, string] {
	const q = stripAccents(query.trim());
	if (!q) return [text, '', ''];
	const i = stripAccents(text).indexOf(q);
	if (i < 0) return [text, '', ''];
	return [text.slice(0, i), text.slice(i, i + q.length), text.slice(i + q.length)];
}

const FILE_ENDS =
	/^(md|markdown|txt|rtf|log|pdf|epub|jpe?g|png|gif|webp|bmp|svg|ico|heic|zip|tar|gz|xz|7z|rar|iso|mp3|m4a|flac|ogg|wav|mp4|mkv|webm|mov|avi|docx?|docm|pptx?|pptm|xlsx?|xlsm|od[tpsg]|csv|tsv|json|ya?ml|toml|xml|ini|conf|cfg|html?|css|jsx?|tsx?|svelte|vue|rs|py|sh|bash|c|h|cpp|hpp|java|go|rb|php|sql|db|torrent|apk|exe|deb|rpm|AppImage)$/i;

/** L'adresse https que l'utilisateur a tapée, s'il en a tapé une : une
 *  adresse entière (`https://…`, ou `http://…` qu'on ouvre en https) ou un
 *  nom de site (`google.com`, `www.lisboacard.org/prices`). Un mot seul,
 *  une phrase, une adresse IP ou un nom de fichier courant n'en sont pas. */
export function webAddress(query: string): string | null {
	const t = query.trim();
	if (!t || /\s/.test(t)) return null;
	const without = t.replace(/^https?:\/\//i, '');
	const explicit = without.length !== t.length;
	const host = without.split(/[/?#]/)[0].toLowerCase();
	if (!/^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(host)) return null;
	const end = host.slice(host.lastIndexOf('.') + 1);
	if (!/^[a-z][a-z0-9-]+$/.test(end)) return null;
	// « docs.md », « photo.jpg » : un fichier, sauf adresse écrite en entier.
	if (!explicit && FILE_ENDS.test(end)) return null;
	try {
		const u = new URL('https://' + without);
		return u.username || u.password || u.port ? null : u.href;
	} catch {
		return null;
	}
}

const commandResult = (c: Command): Result => ({ key: 'command:' + c.id, kind: 'command', title: c.title, sub: c.sub, what: c.what, id: c.id });

const nameOf = (target: string) => target.split('/').filter(Boolean).pop() ?? target;
const MAX = 4;

function threadState(t: Task): string {
	if (t.state === 'suspended') return t.suspended === 'paused' ? 'paused' : 'waiting for you';
	if (t.state === 'running') return 'working';
	if (t.state === 'done') return 'done';
	return t.state;
}

/**
 * L'extrait d'une conversation tel qu'on le lit : les pastilles (`<Hub …>`)
 * remplacées par leur nom, une balise coupée par l'extrait retirée.
 */
/** A line of a document without the marks of Markdown. */
export const plainText = (s: string) =>
	s
		.replace(/(^|\s)(?:#{1,6}|\||-{3,})(?=\s|$)/g, '$1')
		.replace(/\s[-*+](?=\s)/g, ' ·')
		.replace(/\*\*|__|~~|`/g, '')
		.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
		.replace(/\s+/g, ' ')
		.trim();

export function readableExcerpt(snippet: string): string {
	return stripTags(snippet)
		.replace(/<\/?[A-Za-z][^>]*$/, '')
		.replace(/^[^<]*?\/?>/, (m) => (/[="]/.test(m) ? '' : m))
		.replace(/<\/?[A-Z][A-Za-z]*(\s[^>]*)?\/?>/g, '')
		.trim();
}

/** `text` has the words of `q` (without accents, in lower case): as typed, or
 *  each at the start of one of its words, in any order ("lyon budget"). */
export function says(text: string, q: string): boolean {
	if (!q) return true;
	const plain = stripAccents(text);
	if (plain.includes(q)) return true;
	const asked = q.split(/\s+/);
	if (asked.length < 2) return false;
	const words = plain.split(/[^\p{L}\p{N}]+/u);
	return asked.every((a) => words.some((w) => w.startsWith(a)));
}

export function groupResults(d: SearchData): ResultGroup[] {
	const q = stripAccents(d.query.trim());
	const matches = (s: string) => says(s, q);
	const groups: ResultGroup[] = [];
	const add = (title: string, results: Result[], here = false) => {
		if (results.length) groups.push({ title, results: results.slice(0, MAX), here });
	};
	const hubHere = d.here?.hub;
	const hubLabel = (id?: string) => d.hubs.find((h) => h.id === id)?.name;

	const hubResult = (h: HubSummary): Result => ({
		key: 'hub:' + h.id,
		kind: 'hub',
		title: h.name,
		sub: h.live_tasks > 0 ? `${h.live_tasks} working` : h.description || undefined,
		what: h.id === hubHere ? 'You are here' : 'Open hub',
		id: h.id,
		here: h.id === hubHere,
		pending: d.waits[h.id]
	});
	const appResult = (a: AppInfo): Result => ({
		key: 'app:' + a.id,
		kind: 'app',
		title: a.name,
		sub: a.approved ? undefined : 'rights to approve',
		what: a.web ? 'Web app' : 'App',
		id: a.id,
		member: { kind: 'app', target: a.id }
	});

	// Ce que la page contient (les docs et fichiers du hub ouvert).
	const here = (d.here?.things ?? [])
		.filter((c) => matches(c.name))
		.map(
			(c): Result => ({
				key: 'here:' + c.key,
				kind: c.objectKind === 'doc' ? 'doc' : c.objectKind === 'file' ? 'file' : 'app',
				title: c.name,
				sub: c.objectKind === 'view' ? 'view' : undefined,
				what: 'Open here',
				id: c.key
			})
		);

	if (!q) {
		if (d.here) add(`Here · ${d.here.name}`, here, true);
		const continueList: Result[] = [];
		if (d.last) {
			continueList.push({
				key: 'conversation',
				kind: 'conversation',
				title: 'Conversation with Hubio',
				sub: `“${readableExcerpt(d.last)}”`,
				what: 'Continue'
			});
		}
		for (const u of d.recent) {
			if (u.kind === 'hub' && u.id !== hubHere) {
				const h = d.hubs.find((x) => x.id === u.id);
				if (h) continueList.push(hubResult(h));
			} else if (u.kind === 'app') {
				const a = d.apps.find((x) => x.id === u.id);
				if (a) continueList.push(appResult(a));
			}
			if (continueList.length >= 3) break;
		}
		add('Continue', continueList);
		const seen = new Set(continueList.map((r) => r.key));
		add(
			'Hubs',
			[...d.hubs]
				.sort((a, b) => b.updated_ms - a.updated_ms)
				.map(hubResult)
				.filter((r) => !seen.has(r.key))
				.slice(0, 3)
		);
		add(
			'Apps',
			d.apps
				.filter((a) => a.approved)
				.map(appResult)
				.filter((r) => !seen.has(r.key))
				.slice(0, 3)
		);
		return groups;
	}

	// Answered while typing, with no model: a sum, a conversion, the time
	// somewhere else. First, and Enter copies it.
	const answer = instantAnswer(d.query);
	if (answer)
		add('Answer', [
			{
				key: 'answer:' + answer.answer,
				kind: 'answer',
				title: answer.answer,
				sub: answer.about,
				what: 'Copy',
				copy: answer.copy,
				swatch: answer.swatch
			}
		]);

	// The OS itself: a place, a page of Settings, a change of look. Its exact
	// name puts it first.
	const asked = findCommands(d.query, d.state);
	if (isNamed(d.query, asked[0])) add('Hubio', asked.map(commandResult));

	// "Timer 10 min": counted down in the bar.
	const timer = readTimer(d.query);
	if (timer)
		add('Timer', [{
			key: 'timer',
			kind: 'timer',
			title: timer.title || 'Timer',
			sub: lasting(timer.ms),
			what: 'Start',
			timer
		}]);

	// "Remind me to call mum at 5": kept at once, no model needed.
	const now = new Date();
	const reading = readWhen(d.query, now);
	const plan: Result | null = !timer && reading.title && (reading.at || reading.asked)
		? {
				key: 'agenda',
				kind: 'agenda',
				title: reading.title,
				sub: reading.at
					? whenText(reading.at, reading.allDay, reading.end, now) + (reading.repeat ? ` · ${repeatText(reading.repeat, reading.at)}` : '')
					: 'No date',
				what: reading.asked ? 'Remind me' : 'Add to the agenda',
				agenda: draftOf(reading)
			}
		: null;
	// "todo app", "reminder": as likely the name of something.
	const firm = reading.asked && !/^\s*(?:to-?do|reminder|pense à)(?!\s*:)/i.test(d.query);
	if (plan && firm) add('Agenda', [plan]);

	// "Note the code is 4512": kept in the quick notes, no model needed.
	const words = /^\s*(?:note(?:\s+that|\s+que)?|jot(?:\s+down)?|noter?)\s*(?::\s*|\s)(\S.*)$/i.exec(d.query)?.[1].trim();
	const note = (text: string): Result => ({ key: 'note', kind: 'note', title: text, sub: 'Quick notes', what: 'Note it', note: text });
	if (words) add('Docs', [note(words)]);

	// Une adresse tapée : la page s'ouvre en visite, par-dessus (docs/visite.md).
	const toSite = typedSite(d.query, d.apps, appResult);
	// A file by that very name comes before a site that could have it.
	const named = (d.things ?? []).some((t) => stripAccents(nameOf(t.ref)) === q);
	if (toSite && !named) add('On the Web', toSite);
	// Le nom exact d'une app (« Docs ») : les apps passent devant, Entrée
	// l'ouvre (et non un fichier qui porte le même mot).
	const foundApps = d.apps.filter((a) => matches(a.name)).map(appResult);
	const frontApps = d.apps.some((a) => stripAccents(a.name) === q);
	const seenOnTheWeb = new Set(groups.flatMap((g) => g.results.map((r) => r.key)));
	if (frontApps) add('Apps', foundApps.filter((r) => !seenOnTheWeb.has(r.key)));
	if (d.here) add(`Here · ${d.here.name}`, here, true);
	// Les hubs : ceux dont le nom contient la recherche, et ceux que le
	// catalogue du cœur trouve par un nom approchant (« math course » →
	// « Maths courses »), dans son ordre.
	const byCatalog = (d.things ?? []).filter((c) => c.kind === 'hub').map((c) => c.ref.slice('hub:'.length));
	const rank = (id: string) => {
		const i = byCatalog.indexOf(id);
		return i < 0 ? byCatalog.length : i;
	};
	const foundHubs = d.hubs
		.filter((h) => matches(h.name) || matches(h.description) || byCatalog.includes(h.id))
		// Le hub où l'on est passe devant.
		.sort((a, b) => Number(b.id === hubHere) - Number(a.id === hubHere) || rank(a.id) - rank(b.id));
	const hubSays = (h: HubSummary) => matches(h.name) || matches(h.description);
	add('Hubs', foundHubs.filter(hubSays).map(hubResult));
	/** Close to one of the words only: "budget moving" finds the hub "Moving",
	 *  but after the table that has both words. */
	const nearHubs = foundHubs.some(hubSays) ? [] : foundHubs.map(hubResult);
	// Les docs et fichiers de tout l'OS, trouvés par le catalogue du cœur :
	// dans leur hub s'ils en ont un, sinon dans Docs.
	const inner: Result[] = [];
	/** Those whose text only has the words: after everything named so. */
	const within = new Set<string>();
	for (const c of d.things ?? []) {
		if (c.kind !== 'doc' && c.kind !== 'file') continue;
		const path = c.ref.slice(c.kind.length + 1);
		// Ce que le hub à l'écran contient est déjà sous « Here ».
		if (hubHere && c.hubs?.some((h) => h.id === hubHere)) continue;
		const h = c.hubs?.[0];
		// Trouvé par son contenu : l'extrait dit pourquoi.
		const said = c.snippet ? plainText(c.snippet) : '';
		const excerpt = said ? ` · “${said}”` : '';
		const count = inner.length;
		if (h) {
			inner.push({
				// Un doc du hub s'ouvre seule, dans son onglet (Docs, sur elle).
				key: `in:${h.id}:${c.kind}:${path}`,
				kind: c.kind,
				title: c.title,
				sub: h.name + excerpt,
				what: 'Open in hub',
				id: h.id,
				member: { kind: c.kind, target: path }
			});
		} else if (c.kind === 'doc') {
			inner.push({
				key: 'doc:' + path,
				kind: 'doc',
				title: c.title,
				sub: excerpt.replace(' · ', '') || undefined,
				what: 'Open in Docs',
				id: 'org.hubio.docs',
				member: { kind: 'doc', target: path }
			});
		} else {
			// A file outside any hub opens in Files, where Hubio is one click away.
			inner.push({
				key: 'file:' + path,
				kind: 'file',
				title: c.title,
				sub: path.slice(0, path.lastIndexOf('/')) + excerpt,
				what: 'Open',
				member: { kind: 'file', target: path }
			});
		}
		if (c.snippet && inner.length > count) within.add(inner[count].key);
	}
	add(
		'In your agenda',
		comingUp((d.planned ?? []).filter((i) => matches(i.title) || matches(i.place ?? '')), now)
			.slice(0, 4)
			.map((i) => ({
				key: 'planned:' + i.id,
				kind: 'planned' as const,
				title: i.title,
				sub: i.at_ms === undefined ? 'No date' : whenText(new Date(i.at_ms), !!i.all_day, i.end_ms ? new Date(i.end_ms) : null, now),
				what: 'Show',
				id: i.id
			}))
	);
	const files = inner.filter((r) => !within.has(r.key));
	const filesSay = files.some((r) => matches(r.title));
	if (!filesSay) add('Hubs', nearHubs);
	add('Docs and files', files);
	if (filesSay) add('Hubs', nearHubs);
	if (!frontApps) add('Apps', foundApps.filter((r) => !seenOnTheWeb.has(r.key)));
	// Ce que les apps ont donné à chercher : l'app s'ouvre.
	add(
		'In apps',
		(d.things ?? [])
			.filter((c) => c.kind === 'item')
			.map((c) => ({
				key: 'app-item:' + c.ref.slice(5),
				kind: 'app' as const,
				title: c.title,
				sub: d.apps.find((a) => a.id === c.scope)?.name ?? c.scope,
				what: 'Open app',
				id: c.scope
			}))
	);
	add(
		'Agents',
		(d.things ?? [])
			.filter((c) => c.kind === 'agent')
			.map((c) => ({
				key: 'agent:' + c.ref.slice(6),
				kind: 'agent' as const,
				title: c.title,
				sub: c.origin === 'system' ? undefined : c.origin === 'user' ? 'yours' : 'installed',
				what: 'Agent',
				id: c.ref.slice(6),
				member: { kind: 'agent' as const, target: c.ref.slice(6) }
			}))
	);
	if (!isNamed(d.query, asked[0])) add('Hubio', asked.map(commandResult));
	add(
		'Threads',
		d.threads
			.filter((t) => t.follows === undefined && (matches(threadTitle(t)) || matches(t.description)))
			.sort((a, b) => Number(b.hub === hubHere && !!hubHere) - Number(a.hub === hubHere && !!hubHere) || b.id - a.id)
			.map((t) => ({
				key: 'thread:' + t.id,
				kind: 'thread' as const,
				title: threadTitle(t),
				sub: [d.agent(t.agent), threadState(t), hubLabel(t.hub)].filter(Boolean).join(' · '),
				what: 'Thread',
				id: t.agent
			}))
	);
	add('Inside docs and files', inner.filter((r) => within.has(r.key)));
	// Dans le texte des conversations (demandes et réponses) : ce qui n'est
	// pas déjà sorti par son titre.
	const alreadyThere = new Set(groups.flatMap((g) => g.results.map((r) => r.key)));
	add(
		'In conversations',
		(d.found ?? [])
			// The word was only in what a page's tag says, not in a sentence.
			.filter((t) => readableExcerpt(t.snippet))
			.map(
				(t): Result =>
					t.thread === null
						? {
								key: 'found:hubio',
								kind: 'conversation',
								title: 'Conversation with Hubio',
								sub: `${t.from === 'user' ? 'You' : 'Hubio'}: “${readableExcerpt(t.snippet)}”`,
								what: 'Continue'
							}
						: {
								key: 'thread:' + t.thread,
								kind: 'thread',
								title: t.about ?? 'Thread',
								sub: `${t.from === 'user' ? 'You' : t.from === 'hubio' ? 'Hubio' : (t.agent_name ?? 'Agent')}: “${readableExcerpt(t.snippet)}”`,
								what: 'Thread',
								id: t.agent ?? undefined
							}
			)
			.filter((r) => !alreadyThere.has(r.key))
			// A sentence said before is more likely one to say again.
			.map((r) => ({ ...r, weak: d.query.trim().split(/\s+/).length > 3 }))
	);
	// En dernier, chercher sur le Web ce qu'on a tapé (sans prendre la place
	// d'une adresse, déjà proposée en tête).
	if (toSite && named) add('On the Web', toSite);
	if (!toSite && d.engine) add('On the Web', [searchResult(d.engine, d.query)]);
	// A line with an hour in it may be something to keep: offered last.
	if (plan && !firm && (reading.asked || !reading.allDay || reading.end) && !/\?|^(what|who|where|when|how|why|is|are|can|do|does|quel|qui|où|quand|comment|est-ce)\b/i.test(d.query.trim()))
		add('Agenda', [{ ...plan, weak: true }]);
	// A few words that ask nothing may be a thought to keep.
	else if (!words && !plan && d.query.trim().split(/\s+/).length > 3 && !/\?\s*$/.test(d.query)) add('Docs', [{ ...note(d.query.trim()), weak: true }]);

	return groups;
}

/** Super+V: what was copied lately, to paste again where the cursor was. */
export function groupClips(clips: Clip[], query: string, emoji: Emoji[] = [], now = Date.now()): ResultGroup[] {
	const q = stripAccents(query.trim());
	const results = clips
		.filter((c) => !q || stripAccents(c.text).includes(q))
		.map((c): Result => {
			const text = c.text.trim().replace(/\s+/g, ' ');
			const size = c.lines > 1 ? `${c.lines} lines` : c.characters > 160 ? `${c.characters} characters` : '';
			return {
				key: 'clip:' + c.id,
				kind: 'clip',
				title: text.length > 160 ? text.slice(0, 160) + '…' : text,
				sub: [size, ago(now - c.at_ms)].filter(Boolean).join(' · '),
				what: 'Paste',
				swatch: /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(text) ? text : undefined
			};
		});
	const faces = emoji.map((e): Result => ({ key: 'emoji:' + e.emoji, kind: 'emoji', title: e.name, what: 'Paste', id: e.emoji }));
	return [
		{ title: 'Copied lately', results },
		{ title: q ? 'Emoji' : 'Emoji used last', results: faces }
	].filter((g) => g.results.length);
}

function ago(ms: number): string {
	const min = Math.floor(ms / 60_000);
	if (min < 1) return 'just now';
	if (min < 60) return `${min} min ago`;
	return min < 1440 ? `${Math.floor(min / 60)} h ago` : `${Math.floor(min / 1440)} d ago`;
}

/** Une adresse tapée : la visite du site, et les apps Web installées de ce
 *  site (« youtube.com » ouvre l'app YouTube d'abord). Null sans adresse. */
function typedSite(query: string, apps: AppInfo[], appResult: (a: AppInfo) => Result): Result[] | null {
	const address = webAddress(query);
	if (!address) return null;
	const host = (u: string) => {
		try {
			return new URL(u.includes('://') ? u : 'https://' + u).hostname.replace(/^www\./, '');
		} catch {
			return '';
		}
	};
	const site = host(address);
	const siteResult = (h: string) => !!site && (h === site || h.endsWith('.' + site));
	const itsApps = apps.filter((a) => a.web && siteResult(host(a.web))).map(appResult);
	const visit: Result = {
		key: 'visit:' + address,
		kind: 'web',
		title: 'Visit ' + new URL(address).hostname,
		sub: address.length > 60 ? address.slice(0, 60) + '…' : address,
		what: 'Visit'
	};
	// Une page précise du site (une vidéo) : la visite d'abord.
	const root = new URL(address).pathname === '/' && !new URL(address).search;
	return root ? [...itsApps, visit] : [visit, ...itsApps];
}

/**
 * Super+T, chercher sur le Web : une adresse tapée s'ouvre en visite (ou dans
 * l'app Web du site) ; le reste se cherche avec le moteur choisi, la page des
 * résultats en visite par-dessus. Les apps Web dont le nom correspond suivent
 * (« youtube » : l'app YouTube). « Ask Hubio » (Tab) est ajouté par le modal.
 */
export function groupWebResults(d: { query: string; apps: AppInfo[]; engine: SearchEngine }): ResultGroup[] {
	const q = stripAccents(d.query.trim());
	if (!q) return [];
	const groups: ResultGroup[] = [];
	const appResult = (a: AppInfo): Result => ({
		key: 'app:' + a.id,
		kind: 'app',
		title: a.name,
		sub: a.approved ? a.web?.replace(/^https?:\/\//, '').replace(/\/$/, '') : 'rights to approve',
		what: 'Web app',
		id: a.id
	});
	const site = typedSite(d.query, d.apps, appResult);
	if (site) groups.push({ title: 'Go to', results: site.slice(0, MAX) });
	else groups.push({ title: 'Search the Web', results: [searchResult(d.engine, d.query)] });
	const views = new Set(groups.flatMap((g) => g.results.map((r) => r.key)));
	const webApps = d.apps
		.filter((a) => a.web && stripAccents(a.name).includes(q))
		.map(appResult)
		.filter((r) => !views.has(r.key))
		.slice(0, MAX);
	if (webApps.length) groups.push({ title: 'Web apps', results: webApps });
	return groups;
}
