<script lang="ts">
	// Home, la page d'ouverture : la vue d'ensemble de tout l'OS, vivante.
	// Une mosaïque de blocs alignés sur une grille : ce qui avance (avec son
	// « n/N »), de quoi reprendre en un clic (hubs, apps, outils, le jeu en
	// cours), et à droite la carte des threads, fixe. Pas de conversation ici :
	// on parle à Hubio par le panneau flottant.
	//
	// L'arrangement est gardé par le cœur (docs/home.md). L'utilisateur le
	// modifie (Edit Home) ; Hubio l'arrange de lui-même quand la journée
	// change ou qu'un thread attend ou finit, et écrit le brief du bloc
	// Today. Chaque arrangement de Hubio s'annonce en haut, avec Undo, Keep
	// et Don't do this again ; « Arranged by Hubio » ouvre ses réglages.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { core, shell, type Game, type HomeAction, type HomeBlock, type HomeBlockSize, type HomeBriefPoint, type HomeLayout, type HomeSettings, type RecentUse, type Resolution, type Task, type WindowInfo } from '#lib';
	import { NEEDS_MENU, breadcrumb } from '#lib/breadcrumb.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { fitWidths } from '#lib/home-fit.js';
	import HubsCard from '#lib/components/home/HubsCard.svelte';
	import FileIcon from '#lib/components/files/FileIcon.svelte';
	import { board, plainWords, type HubGlance } from '#lib/board.js';
	import { openPath } from '#lib/open-path.js';
	import type { FileEntry } from '#lib';
	import { hubs as hubsApi, type HubSummary } from '#lib/hubs.js';
	import { memo } from '#lib/memo.js';
	import { appTheme, ink, isLight } from '#lib/palette.svelte.js';
	import { appearance } from '#lib/appearance.svelte.js';
	import AppIcon from '#lib/components/home/AppIcon.svelte';
	import HubIcon from '#lib/components/hub/HubIcon.svelte';
	import ThreadsCard from '#lib/components/home/ThreadsCard.svelte';
	import ThreadDetail from '#lib/components/home/ThreadDetail.svelte';
	import { n } from '#lib/components/hub/Block.svelte';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import BotIcon from '@lucide/svelte/icons/bot';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import GamepadIcon from '@lucide/svelte/icons/gamepad-2';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import PinIcon from '@lucide/svelte/icons/pin';
	import EyeOffIcon from '@lucide/svelte/icons/eye-off';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LockIcon from '@lucide/svelte/icons/lock';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import Undo2Icon from '@lucide/svelte/icons/undo-2';
	import DayStrip from '#lib/components/agenda/DayStrip.svelte';
	import DaysAhead from '#lib/components/agenda/DaysAhead.svelte';
	import AgendaBlock from '#lib/components/agenda/AgendaBlock.svelte';
	import ModelSetup from '#lib/components/ModelSetup.svelte';
	import GetStarted from '#lib/components/home/GetStarted.svelte';
	import { agenda } from '#lib/agenda.svelte.js';
	import { atOf, hour, sections } from '#lib/agenda.js';
	import Toggle from '#lib/components/home/Toggle.svelte';
	import Widget from '#lib/components/widget/Widget.svelte';
	import { dayCard } from '#lib/components/widget/system.js';
	import { art as drawing, scene } from '#lib/components/widget/art.js';
	import { color, lookOf, type Look } from '#lib/components/widget/widget.js';
	import { isUnread, threadTitle } from '#lib/thread-list.js';

	// Page de base : montée une fois par le layout et gardée en mémoire
	// (#lib/pages/base.ts). Cachée, elle ne sonde rien.
	let { active = true }: { active?: boolean } = $props();

	const now = $derived(session.now);
	const tasks = $derived(session.tasks);
	const pending = $derived(session.pending);
	const threads = $derived(session.threads);

	let recentUses: RecentUse[] = $state([]);
	let recentFiles = $state.raw<FileEntry[]>([]);
	let glances = $state.raw<HubGlance[]>([]);
	let hubs: HubSummary[] = $state(memo.hubs);
	let windows: WindowInfo[] = $state(memo.windows);
	let games: Game[] = $state(memo.steam?.games ?? []);
	let loaded = $state(false);
	let openThreadId: number | null = $state(null);
	let error = $state('');
	let launch = $state(false);

	const greeting = $derived(
		now.getHours() < 5 ? 'Good night' : now.getHours() >= 18 ? 'Good evening' : now.getHours() < 12 ? 'Good morning' : 'Hello'
	);

	// ---- L'arrangement : quels blocs, dans quel ordre, de quelle taille ----
	// S : 3 colonnes sur 1 rang ; M : 6 sur 1 ; L : 6 sur 2 (sur les 9
	// colonnes de gauche, la carte des threads tenant les 3 de droite).
	const KINDS: Record<string, { name: string; what: string; sizes: HomeBlockSize[] }> = {
		today: { name: 'Today', what: 'What waits for you, what moves forward', sizes: ['M', 'L'] },
		agenda: { name: 'Agenda', what: 'What is planned and what is to do', sizes: ['S', 'M', 'L'] },
		day: { name: 'Day', what: 'The date and its month', sizes: ['S', 'M'] },
		pickup: { name: 'Pick up', what: 'The files, hubs and apps you had in hand', sizes: ['S', 'M'] },
		recent: { name: 'Recent apps and tools', what: 'Icons, one click away', sizes: ['S', 'M'] },
		game: { name: 'Game in progress', what: 'The game you played last, with Play', sizes: ['S', 'M'] },
		hubs: { name: 'Hubs', what: 'How far each one is, what to do first', sizes: ['S', 'M'] },
		continue: { name: 'Continue', what: 'The last app you opened, in big', sizes: ['S', 'M'] }
	};
	const DEFAULT: HomeBlock[] = [
		{ kind: 'today', size: 'L' },
		{ kind: 'agenda', size: 'S' },
		{ kind: 'pickup', size: 'S' },
		{ kind: 'hubs', size: 'M' },
		{ kind: 'recent', size: 'S' },
		{ kind: 'game', size: 'S' }
	];
	/** L'arrangement enregistré (null : celui par défaut). */
	let saved: HomeBlock[] | null = $state(null);
	/** Tout ce que le cœur garde du Home : réglages, brief, dernier changement de Hubio. */
	let home = $state<HomeLayout | null>(null);
	/** Le menu « Arranged by Hubio » est ouvert. */
	let settings = $state(false);
	function receive(h: HomeLayout) {
		home = h;
		saved = h.blocks ?? null;
	}
	let edition = $state(false);
	/** Les widgets des apps (blocs `widget:<app>`), que le cœur donne avec le Home. */
	const widgets = $derived(home?.widgets ?? []);
	/** Tous les genres : les fixes, puis un par widget d'app (toutes les tailles). */
	const objectKinds = $derived<Record<string, { name: string; what: string; sizes: HomeBlockSize[] }>>({
		...KINDS,
		...Object.fromEntries(widgets.map((w) => [w.kind, { name: w.name, what: w.app ? w.label : `Made by Hubio: ${w.request ?? w.name}`, sizes: ['S', 'M', 'L'] as HomeBlockSize[] }]))
	});
	const widgetOf = (kind: string) => widgets.find((w) => w.kind === kind);
	/** A block with nothing to say yet: left out of a Home the user has not
	 *  arranged themselves. */
	const silent = (kind: string) =>
		kind === 'pickup'
			? continueList.length === 0
			: kind === 'recent'
				? icons.length === 0
				: kind === 'continue'
					? !last
					: kind === 'game'
						? !lastGame
						: kind === 'hubs' && hubs.length === 0;
	const blocks = $derived(
		(saved ?? DEFAULT).filter((b) => objectKinds[b.kind] && (edition || (saved && home?.arranged_by === 'user') || !silent(b.kind)))
	);
	/** A Home that has just started: a few things to try, until it lives. */
	const fresh = $derived.by(() => loaded && !edition && threads.length + hubs.length + continueList.length < 3);
	/** The width of the page: narrow, `.is-tight` leaves two columns of blocks. */
	let pageWidth = $state(0);
	const tight = $derived(pageWidth > 0 && pageWidth < 1000);
	/** A Home the user has not arranged leaves no hole: a block with nothing at
	 *  its right takes the rest of the row. While editing, the true sizes. */
	const columns = $derived(edition || fresh || (saved && home?.arranged_by === 'user') ? [] : fitWidths(blocks.map((b) => b.size), tight ? 2 : 3));
	const missing = $derived(Object.keys(objectKinds).filter((k) => !blocks.some((b) => b.kind === k)));

	async function save(list: HomeBlock[] | null) {
		const before = saved;
		saved = list;
		try {
			receive(await core.setHomeLayout(list));
		} catch (e) {
			saved = before;
			error = (e as Error).message;
		}
	}
	const copy = () => blocks.map((b) => ({ ...b }));
	function move(i: number, direction: -1 | 1) {
		const l = copy();
		[l[i], l[i + direction]] = [l[i + direction], l[i]];
		save(l);
	}
	function resize(i: number, size: HomeBlockSize) {
		const l = copy();
		l[i].size = size;
		save(l);
	}
	function pin(i: number) {
		const l = copy();
		l[i].pinned = !l[i].pinned;
		save(l);
	}
	function hide(i: number) {
		const l = copy();
		l.splice(i, 1);
		save(l);
	}
	function add(kind: string) {
		save([...copy(), { kind, size: objectKinds[kind].sizes[0] }]);
	}
	function reset() {
		save(null);
	}

	// ---- Les outils du système (pages de l'OS) ----
	const TOOLS: Record<string, { name: string; route: '/settings' | '/agents/manage' | '/components'; icon: typeof SettingsIcon }> = {
		settings: { name: 'Settings', route: '/settings', icon: SettingsIcon },
		agents: { name: 'Agents', route: '/agents/manage', icon: BotIcon },
		components: { name: 'Components', route: '/components', icon: BlocksIcon }
	};

	const appLabel = (id: string) =>
		memo.apps.find((a) => a.id === id)?.name ?? memo.natives.find((a) => a.id === id)?.name ?? id;
	const hubOf = (id?: string) => hubs.find((h) => h.id === id);
	const isOpen = (u: RecentUse) =>
		windows.some((w) => !w.home && (u.kind === 'native' ? w.guest && w.app_id === u.id : !w.guest && w.app_id === u.id));

	/** Ce qui existe encore (une app désinstallée ne revient pas). */
	const known = $derived(
		recentUses.filter((u) =>
			u.kind === 'hub'
				? !!hubOf(u.id)
				: u.kind === 'tool'
					? !!TOOLS[u.id]
					: u.kind === 'app'
						? memo.apps.some((a) => a.id === u.id)
						: memo.natives.some((a) => a.id === u.id)
		)
	);
	/** "Pick up": what was being done, never the tool alone. The files and docs
	 *  changed last, the hubs, and the apps that are a place of their own. */
	type Pick = { key: string; at_ms: number; use?: RecentUse; file?: FileEntry };
	const continueList = $derived.by((): Pick[] => {
		const uses = known
			.filter((u) => u.kind !== 'tool' && !(u.kind === 'app' && u.id.startsWith('org.hubio.')))
			.map((u) => ({ key: u.kind + u.id, at_ms: u.at_ms, use: u }));
		const files = recentFiles.slice(0, 3).map((f) => ({ key: f.path, at_ms: f.modified_ms, file: f }));
		return [...uses, ...files].sort((a, b) => b.at_ms - a.at_ms).slice(0, 4);
	});
	/** Apps et outils récents, en icônes. */
	const icons = $derived(known.filter((u) => u.kind !== 'hub').slice(0, 8));

	/** La dernière app ouverte (pas un outil). */
	const last = $derived(icons.find((u) => u.kind !== 'tool'));

	/** Le jeu en cours : le dernier lancé dans Steam. */
	const lastGame = $derived(games.filter((g) => g.last_played > 0).sort((a, b) => b.last_played - a.last_played)[0]);

	// ---- La vue d'ensemble : ce qui attend, ce qui avance ----
	const waitingTasks = $derived(threads.filter((t) => t.state === 'suspended' && t.suspended !== 'paused'));
	const progressing = $derived(threads.filter((t) => t.state === 'running').slice(0, 4));
	const finished = $derived(threads.filter((t) => t.state === 'done').length);
	const due = $derived(sections(agenda.all, now).filter((s) => s.id === 'late' || s.id === 'today'));
	const todayCount = $derived(due.reduce((sum, s) => sum + s.items.length, 0));
	/** The next thing with an hour, today. */
	const next = $derived(due.find((s) => s.id === 'today')?.items.find((i) => !i.all_day && i.at_ms! > now.getTime()));
	/** Answers owed that no thread of the list shows: Hubio's own questions,
	 *  or what came after its brief. The bell has them all. */
	const owed = $derived(session.pending.length + session.waitingQuestions.length);
	const owedTitle = $derived(owed === 1 ? 'One answer is waiting for you.' : `${owed} answers are waiting for you.`);
	/** What is late in the hubs: said here first, one line for each. */
	const lateHubs = $derived(glances.filter((g) => g.first?.late || g.glance.some((x) => x.tone === 'bad')));
	const lateTitle = $derived.by(() => {
		const g = lateHubs[0];
		const bad = g?.glance.find((x) => x.tone === 'bad');
		return bad ? `${g.name}: ${bad.text}.` : '';
	});
	const title = $derived(
		owed > 0 && waitingTasks.length === 0
			? owedTitle
			: waitingTasks.length === 1
			? 'One thread is waiting for you.'
			: waitingTasks.length > 1
				? `${waitingTasks.length} threads are waiting for you.`
				: progressing.length > 0
					? 'Your agents are on it.'
					: next
						? `${next.title}, at ${hour(atOf(next)!)}.`
						: lateTitle || 'All quiet.'
	);
	/** Never “on track” when a hub is late. */
	const restLine = $derived(
		lateHubs.length === 0
			? 'Everything else is on track.'
			: lateHubs.length === 1
				? `${lateHubs[0].name} is behind.`
				: `${lateHubs.length} hubs are behind.`
	);
	const subtitle = $derived(
		waitingTasks.length + owed > 0
			? progressing.length > 0 || lateHubs.length > 0
				? restLine
				: 'Nothing else is running.'
			: progressing.length > 0
				? `${progressing.length} ${progressing.length === 1 ? 'thread' : 'threads'} working.`
				: todayCount > 0
					? `${todayCount} ${todayCount === 1 ? 'thing' : 'things'} for today.`
					: lateTitle
						? 'Nothing else waits for you.'
						: 'Nothing waits for you.'
	);
	function headway(t: Task): [number, number] | null {
		const items = t.todo;
		if (!items || items.length === 0) return null;
		return [items.filter((i) => i.status === 'done').length, items.length];
	}

	// ---- Le brief de Hubio, et ce qu'il fait du Home ----
	const setting = $derived(home?.settings);
	/** Le brief s'affiche tant que Hubio a le droit de l'écrire. */
	/** What it says waits was answered since: what we know now instead. */
	const answered = $derived(!!home?.brief?.approvals?.some((id) => !session.pending.some((p) => p.request === id)));
	/** What it said to do first in a hub is done. */
	const done = $derived(
		!!home?.brief?.points.some((p) => {
			const g = p.first && glances.find((x) => x.hub === p.hub);
			return g && g.key !== p.first;
		})
	);
	const brief = $derived(home?.brief && !answered && !done && (home.brief.asked || (setting?.arrange && setting.brief)) ? home.brief : undefined);
	const MOMENTS: Record<string, string> = { morning: 'Morning', afternoon: 'Afternoon', evening: 'Evening', night: 'Night' };
	const briefName = $derived(brief ? `${MOMENTS[brief.moment] ?? 'Your'} brief` : 'Today');
	/** Le thread dont parle un point, au dernier état connu. */
	const threadOf = (p: HomeBriefPoint) =>
		p.thread === undefined ? undefined : threads.find((t) => (t.follows ?? t.id) === p.thread);
	const isWaiting = (t?: Task) => !!t && (session.waitingTasks.has(t.id) || (t.state === 'suspended' && t.suspended !== 'paused'));
	/** Un point attend l'utilisateur : d'après l'état en direct de son thread s'il en a un. */
	const waitingPoint = (p: HomeBriefPoint) => {
		const t = threadOf(p);
		return t ? isWaiting(t) : !!p.waiting && p.thread === undefined && !p.hub;
	};
	const briefWaiting = $derived(brief?.points.some(waitingPoint) ?? false);
	/** Something waits and it doesn't say so, whether it came after or was
	 *  left out: “everything is on track” would be wrong. */
	const briefLate = $derived(
		!!brief &&
			owed > 0 &&
			(session.pending.some((p) => !brief.approvals?.includes(p.request)) ||
				(!brief.points.some(waitingPoint) && !/wait|approv|answer|need/i.test(`${brief.headline} ${brief.subline ?? ''}`)))
	);
	/** What finished after it was written, and was not read yet. */
	const news = $derived(
		brief
			? threads
					.filter((t) => t.state === 'done' && isUnread(t, 'done', now.getTime()) && (t.updated_ms ?? 0) > brief.updated_ms)
					.filter((t) => !brief.points.some((p) => threadOf(p)?.id === t.id))
			: []
	);
	const newsTitle = $derived(news.length === 1 ? 'One thread is done.' : `${news.length} threads are done.`);
	/** Hubio passe sur le Home en ce moment. */
	const arrange = $derived(!!home?.last_run && !['done', 'failed', 'cancelled'].includes(home.last_run.state));
	const time = (ms: number) => new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	const NAMES = $derived(Object.fromEntries(Object.entries(objectKinds).map(([k, g]) => [k, g.name])));

	async function reply(action: HomeAction) {
		try {
			receive(await core.homeRespond(action));
		} catch (e) {
			error = (e as Error).message;
		}
	}
	async function adjust(r: Partial<HomeSettings> & { clear_hands_off?: boolean }) {
		try {
			receive(await core.setHomeSettings(r));
		} catch (e) {
			error = (e as Error).message;
		}
	}
	function reviewBrief() {
		const p = brief?.points.find(waitingPoint);
		const t = p ? threadOf(p) : undefined;
		if (t) openThreadId = t.id;
		else review();
	}

	// ---- Les couleurs des blocs ----
	// Le bloc Today suit le ciel : l'heure du brief, sinon l'heure qu'il est.
	interface Sky {
		theme: string;
		scene: string;
		art: string;
		level?: number;
	}
	const SKY: Record<string, Sky> = {
		morning: { theme: 'cobalt', scene: 'hills', art: 'cloud-sun' },
		afternoon: { theme: 'ocean', scene: 'dunes', art: 'sun' },
		evening: { theme: 'indigo', scene: 'hills', art: 'moon', level: 0.2 },
		night: { theme: 'night', scene: 'stars', art: 'moon', level: 0.3 }
	};
	// The same sky in a light theme, on a bright ground.
	const BRIGHT: Record<string, string> = { morning: 'ice', afternoon: 'cream', evening: 'rose', night: 'lilac' };
	const clock = $derived(now.getHours());
	const moment = $derived(clock < 5 || clock >= 22 ? 'night' : clock < 12 ? 'morning' : clock < 18 ? 'afternoon' : 'evening');
	const sky: Sky = $derived.by(() => {
		const at = SKY[brief?.moment ?? ''] ? brief!.moment! : moment;
		return isLight() ? { ...SKY[at], theme: BRIGHT[at] } : SKY[at];
	});
	/** La carte du jour ne change qu'à minuit. */
	const dayKey = $derived(now.toDateString());
	const day = $derived(dayCard(new Date(dayKey)));
	/** Un bloc habillé : le fond, et les jetons --hb-* que lisent ses textes. */
	const dress = (l: Look) =>
		`background: ${l.background}; border-color: transparent; color: ${color(l, 'text')}; --hb-text: ${color(l, 'text')}; --hb-text-2: ${color(l, 'muted')}; --hb-text-3: ${color(l, 'muted')}; --hb-accent: ${color(l, 'accent')}; --hb-warn: ${color(l, 'warn')}; --hb-ok: ${color(l, 'ok')}; --hb-line: ${color(l, 'line')}; --hb-surface: ${color(l, 'surface')}; --hb-surface-strong: ${color(l, 'track')}; --hb-surface-hover: ${color(l, 'track')}; --hb-line-strong: ${color(l, 'track')}; --hb-on-light: ${l.bright ? 'rgb(255, 255, 255)' : 'rgb(19, 20, 26)'}; --hb-text-strong: ${color(l, 'text')}`;
	/** Settings › Appearance: Hubio's own blocks in the colours of the page. */
	const quiet = $derived(appearance.now.blocks === 'quiet');
	const dressOf = (kind: string) =>
		quiet
			? undefined
			: kind === 'today'
			? dress(lookOf(sky.theme))
			: kind === 'game'
				? dress(lookOf(isLight() ? 'lilac' : 'plum'))
				: kind === 'continue' && last
					? dress(lookOf(appTheme(last.id)))
					: undefined;

	// ---- Temps ----
	function timeAgo(ms: number): string {
		const s = Math.max(0, Math.round((now.getTime() - ms) / 1000));
		if (s < 90) return 'just now';
		const m = Math.round(s / 60);
		if (m < 60) return `${m} min ago`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h ago`;
		const j = Math.round(h / 24);
		return j === 1 ? 'yesterday' : `${j} days ago`;
	}
	const duration = (min: number) => (min < 60 ? `${min} min` : `${Math.round(min / 60)} h`);

	// ---- Actions ----
	function open(u: RecentUse) {
		if (u.kind === 'hub') return void goto(resolve('/hub') + '?id=' + encodeURIComponent(u.id));
		if (u.kind === 'app') return void goto(resolve('/app') + '?id=' + encodeURIComponent(u.id));
		if (u.kind === 'tool' && u.id === 'settings') return session.openSettings();
		if (u.kind === 'tool') return void goto(resolve(TOOLS[u.id].route));
		shell.launchNative(u.id).catch((e) => (error = (e as Error).message));
	}
	async function play(g: Game) {
		if (launch) return;
		launch = true;
		try {
			await shell.launchGame(g.id);
		} catch (e) {
			error = (e as Error).message;
		}
		setTimeout(() => (launch = false), 5000);
	}
	async function resolveRequest(request: number, decision: Resolution) {
		await session.resolveRequest(request, decision);
	}
	function review() {
		const t = waitingTasks[0];
		if (t) openThreadId = t.id;
		else breadcrumb.open(NEEDS_MENU);
	}

	// ---- Sondage (seulement à l'écran) ----
	const seen: Record<string, string> = {};
	function change(key: string, value: unknown): boolean {
		const json = JSON.stringify(value);
		if (json === seen[key]) return false;
		seen[key] = json;
		return true;
	}
	async function poll() {
		const [r, h, w, l] = await Promise.all([
			core.recentUses(24).catch(() => recentUses),
			hubsApi.list().catch(() => hubs),
			shell.windows().catch(() => ({ available: false, windows })),
			core.getHomeLayout().catch(() => null)
		]);
		void pollHubs();
		// Hubio a pu arranger le Home ou réécrire le brief entre-temps.
		if (l && !edition && change('home', l)) receive(l);
		if (change('recent', r)) recentUses = r;
		loaded = true;
		if (change('hubs', h)) hubs = memo.hubs = h;
		if (change('windows', w.windows)) windows = memo.windows = w.windows;
	}
	let hubsAt = 0;
	/** What the hubs and the files say: read from the disk, so less often. */
	async function pollHubs() {
		if (Date.now() - hubsAt < 15_000) return;
		hubsAt = Date.now();
		const [g, f] = await Promise.all([board.glances().catch(() => glances), core.filesRecent().then((r) => r.entries, () => recentFiles)]);
		if (change('glances', g)) glances = g;
		const mine = f.filter((e) => !e.untrusted).slice(0, 6);
		if (change('files', mine)) recentFiles = mine;
	}
	async function pollGames() {
		try {
			const s = await shell.games();
			memo.steam = s;
			if (change('games', s.games)) games = s.games;
		} catch {
			// Hors du shell, ou Steam jamais lancé : pas de jeu en cours.
		}
	}
	$effect(() => {
		if (!active) return;
		const unfollow = agenda.follow();
		poll();
		pollGames();
		const a = setInterval(poll, 3000);
		const b = setInterval(pollGames, 30000);
		return () => {
			clearInterval(a);
			clearInterval(b);
			unfollow();
		};
	});

	const openTask = $derived(tasks.find((t) => t.id === openThreadId));
	const art = (g: Game) =>
		g.art.includes('header') ? shell.gameArt(g.id, 'header') : g.art.includes('hero') ? shell.gameArt(g.id, 'hero') : null;
</script>

<!-- Le contenu de chaque genre de bloc ; la grille les pose dans l'ordre de
     l'arrangement (le sien, sinon celui par défaut). -->
{#snippet matters(room: number)}
	{@const left = lateHubs.filter((g) => !brief?.points.some((p) => p.hub === g.hub))}
	{#if left.length && room > 0}
		<ul class="points">
			{#each left.slice(0, room) as g (g.hub)}
				<li>
					<button onclick={() => goto(resolve('/hub') + '?id=' + encodeURIComponent(g.hub))}>
						<span class="bullet late"></span>
						<span class="text">{g.first?.late ? plainWords(g.first.text) : (g.glance.find((x) => x.tone === 'bad')?.text ?? '')}</span>
						<span class="nN">{g.first?.late ? 'late, ' : ''}{g.name}</span>
					</button>
				</li>
			{/each}
		</ul>
	{/if}
{/snippet}

{#snippet ahead()}<DaysAhead {now} {glances} />{/snippet}

{#snippet today(size: HomeBlockSize)}
		{#if brief}
			<header class="header">
				<h2 class="etiquette"><span class="mark"><SparklesIcon class="size-3" color={ink.accent} data-n={n()} /></span> {briefName}</h2>
				<span class="by-hubio">Written by {brief.by ?? 'Hubio'}</span>
			</header>
			{#if briefLate}
				<p class="title">{owedTitle}<br /><span class="sub">{restLine}</span></p>
			{:else if news.length > 0 && !briefWaiting}
				<p class="title">{newsTitle}<br /><span class="sub">{lateHubs.length ? restLine : waitingTasks.length + owed + progressing.length === 0 ? 'Nothing else is waiting.' : 'Since the last brief.'}</span></p>
			{:else}
				<p class="title">{brief.headline}{#if brief.subline}<br /><span class="sub">{brief.subline}</span>{/if}</p>
			{/if}
			{#if brief.points.length + news.length > 0}
				<ul class="points">
					{#each news.slice(0, 3) as t (t.id)}
						<li>
							<button onclick={() => (openThreadId = t.id)}>
								<span class="bullet new"></span>
								<span class="text">{threadTitle(t)}</span>
								<span class="nN"><CheckIcon class="size-3.5" color={ink.ok} data-n={n()} /> done</span>
							</button>
						</li>
					{/each}
					{#each brief.points as p, i (i)}
						{@const t = threadOf(p)}
						{@const a = t ? headway(t) : null}
						{@const awaiting = waitingPoint(p)}
						<li>
							<button disabled={!t && !p.hub} onclick={() => (t ? (openThreadId = t.id) : p.hub && goto(resolve('/hub') + '?id=' + encodeURIComponent(p.hub)))}>
								<span class={['bullet', awaiting && 'pending', !!p.hub && lateHubs.some((g) => g.hub === p.hub) && 'late']}></span>
								<span class="text">{p.text}</span>
								{#if t && awaiting}<span class="nN pending">waiting for you</span>
								{:else if t && t.state === 'done'}<span class="nN"><CheckIcon class="size-3.5" color={ink.ok} data-n={n()} /> done</span>
								{:else if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>
								{:else if p.hub}<span class="nN">{hubOf(p.hub)?.name}</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
			{@render matters(size === 'L' ? 3 - Math.min(3, brief.points.length + news.length) : 0)}
			{#if size === 'L'}<DayStrip {now} otherwise={ahead} />{/if}
			<footer class="foot">
				{#if briefWaiting || briefLate}<button class="hb-btn primary" onclick={reviewBrief}>Review</button>{/if}
				<button class="hb-btn quiet" title="Put back the previous brief" onclick={() => reply('undo_brief')}>
					<Undo2Icon class="size-3.5" color={ink.text} data-n={n()} /> Undo
				</button>
				<span class="subtle">Updated {time(brief.updated_ms)}</span>
			</footer>
		{:else}
			<h2 class="etiquette">Today</h2>
			<p class="title">{title}<br /><span class="sub">{subtitle}</span></p>
			{#if waitingTasks.length + progressing.length > 0}
				<ul class="points">
					{#each waitingTasks.slice(0, 2) as t (t.id)}
						<li>
							<button onclick={() => (openThreadId = t.id)}>
								<span class="bullet pending"></span>
								<span class="text">{threadTitle(t)}</span>
								<span class="nN pending">waiting for you</span>
							</button>
						</li>
					{/each}
					{#each progressing as t (t.id)}
						{@const a = headway(t)}
						<li>
							<button onclick={() => (openThreadId = t.id)}>
								<span class="bullet"></span>
								<span class="text">{threadTitle(t)}</span>
								{#if a}<span class="nN"><b>{a[0]}</b>/{a[1]} steps</span>{:else}<span class="nN">working</span>{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
			{@render matters(size === 'L' ? 3 - Math.min(3, waitingTasks.length + progressing.length) : 0)}
			{#if size === 'L'}<DayStrip {now} otherwise={ahead} />{/if}
			<footer class="foot">
				{#if waitingTasks.length + owed > 0}
					<button class="hb-btn primary" onclick={review}>Review</button>
				{/if}
				<span class="subtle">
					{#if finished > 0}<CheckIcon class="size-3.5" color={ink.text} data-n={n()} /> {finished} done{/if}
				</span>
			</footer>
		{/if}
{/snippet}

{#snippet agendaBlock(size: HomeBlockSize)}
			<header class="header">
				<h2 class="etiquette">Agenda</h2>
				<a class="all" href={resolve('/agenda')}>All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} /></a>
			</header>
			<AgendaBlock rows={size === 'L' ? 8 : 4} wide={size !== 'S'} />
{/snippet}

{#snippet pickup()}
			<h2 class="etiquette">Pick up</h2>
			{#if continueList.length === 0}
				<p class="empty">The hubs and apps you open will show up here.</p>
			{:else}
				<ul class="rows">
					{#each continueList as c (c.key)}
						{@const u = c.use}
						{@const f = c.file}
						<li>
							<button onclick={() => (f ? openPath(f.path) : u && open(u))}>
								{#if f}
									<span class="slot"><FileIcon entry={f} /></span>
									<span class="text">{f.path.startsWith('~/Documents/Docs/') ? f.name.replace(/\.md$/, '') : f.name}</span>
									<span class="when">{timeAgo(f.modified_ms)}</span>
								{:else if u}
									{#if u.kind === 'hub'}
										<span class="slot"><HubIcon id={u.id} name={hubOf(u.id)?.name ?? u.id} size="sm" /></span>
										<span class="text">{hubOf(u.id)?.name}</span>
									{:else}
										<span class="slot"><AppIcon id={u.id} kind="app" size="xs" /></span>
										<span class="text">{appLabel(u.id)}</span>
									{/if}
									{#if isOpen(u)}<span class="live">open</span>{:else}<span class="when">{timeAgo(u.at_ms)}</span>{/if}
								{/if}
							</button>
						</li>
					{/each}
				</ul>
			{/if}
{/snippet}

{#snippet recent()}
			<header class="header">
				<h2 class="etiquette">Recent apps and tools</h2>
				<a class="all" href={resolve('/apps')}>All <ChevronRightIcon class="size-3.5" color={ink.faint} data-n={n()} /></a>
			</header>
			{#if icons.length === 0}
				<p class="empty">Nothing opened yet.</p>
			{:else}
				<div class="tiles">
					{#each icons as u (u.kind + u.id)}
						<button class="tile" onclick={() => open(u)} title={u.kind === 'tool' ? TOOLS[u.id].name : appLabel(u.id)}>
							<span class="icon">
								{#if u.kind === 'tool'}
									{@const Icon = TOOLS[u.id].icon}
									<span class="tool"><Icon class="size-5" color={ink.muted} data-n={n()} /></span>
								{:else}
									<AppIcon id={u.id} kind="app" size="lg" />
								{/if}
								{#if isOpen(u)}<i class="open"></i>{/if}
							</span>
							<span class="name">{u.kind === 'tool' ? TOOLS[u.id].name : appLabel(u.id)}</span>
						</button>
					{/each}
				</div>
			{/if}
{/snippet}

{#snippet game()}
		{#if !lastGame}
				<header class="header">
					<h2 class="etiquette"><GamepadIcon class="size-3.5" color={ink.text} data-n={n()} /> Games</h2>
				</header>
				<div class="pads"><GamepadIcon class="size-16" color="rgb(240, 166, 255)" strokeWidth={1.25} data-n={n()} /></div>
				<p class="invite">Ready when you are</p>
				<footer class="foot"><a class="hb-btn" href={resolve('/games')}>Open Games</a></footer>
		{:else}
			{@const image = art(lastGame)}
				<header class="header">
					<h2 class="etiquette"><GamepadIcon class="size-3.5" color={ink.text} data-n={n()} /> Games</h2>
					<span class="when">{timeAgo(lastGame.last_played * 1000)}</span>
				</header>
				<div class="shown">
					{#if image}<img src={image} alt="" />{:else}<span class="no-image">{lastGame.name}</span>{/if}
				</div>
				<p class="game-name">{lastGame.name}</p>
				<p class="sub">{lastGame.minutes > 0 ? `${duration(lastGame.minutes)} played` : 'Not played yet'}</p>
				<footer class="foot">
					<button class="hb-btn primary" disabled={!lastGame.installed || launch} onclick={() => play(lastGame)}>
						<PlayIcon class="size-3.5" color={ink.onLight} data-n={n()} />
						{launch ? 'Starting…' : lastGame.installed ? 'Play' : 'Installing'}
					</button>
					<a class="subtle" href={resolve('/games')}>Library</a>
				</footer>
		{/if}
{/snippet}

{#snippet hubsBlock(across: number)}
			<HubsCard {hubs} {glances} columns={across} />
{/snippet}

{#snippet resumeWork()}
		{#if !last}
				<header class="header"><h2 class="etiquette">Continue</h2></header>
				<p class="empty">The last app you opened will be here.</p>
		{:else}
			{@const u = last}
				<header class="header">
					<h2 class="etiquette">Continue</h2>
					{#if isOpen(u)}<span class="live">open</span>{:else}<span class="when">{timeAgo(u.at_ms)}</span>{/if}
				</header>
				<div class="large">
					<AppIcon id={u.id} kind="app" size="xl" />
				</div>
				<p class="game-name">{appLabel(u.id)}</p>
				<p class="sub">Opened {u.count} {u.count === 1 ? 'time' : 'times'}</p>
				<footer class="foot">
					<button class="hb-btn" onclick={() => open(u)}>
						<ArrowRightIcon class="size-3.5" color={ink.text} data-n={n()} /> Resume
					</button>
				</footer>
		{/if}
{/snippet}

<svelte:window onkeydown={(e) => e.key === 'Escape' && settings && (settings = false)} />

<div class="home">
<div class="page" bind:clientWidth={pageWidth}>
	<header class="head">
		<h1>{greeting}{home?.user_name ? `, ${home.user_name}` : ''}</h1>
		{#if error || session.error}<p class="error">{error || session.error}</p>{/if}
		<span class="spacer"></span>
		{#if edition}
			<span class="help">Move blocks with the arrows. Pinned blocks stay put when Hubio arranges.</span>
			<button class="hb-btn quiet" onclick={reset}>
				<RotateCcwIcon class="size-3.5" color={ink.muted} data-n={n()} /> Reset to default
			</button>
			<button class="hb-btn primary" onclick={() => (edition = false)}>Done</button>
		{:else}
			{#if home?.change}
				{@const c = home.change}
				<div class="notice">
					<span class="mark large-mark"><SparklesIcon class="size-4" color={ink.accent} data-n={n()} /></span>
					<span class="said">
						<span class="l1"><b>{c.summary.replace(/\.$/, '')}.</b>{#if c.reason}{' '}{c.reason.replace(/\.$/, '')}.{/if}</span>
						<span class="l2">{[...(c.by ? [`By ${c.by}`] : []), ...c.details, ...(c.pinned_untouched > 0 ? [`${c.pinned_untouched} pinned ${c.pinned_untouched === 1 ? 'block' : 'blocks'} untouched`] : [])].join(' · ')}</span>
					</span>
					<button class="hb-btn" onclick={() => reply('undo')}><Undo2Icon class="size-3.5" color={ink.text} data-n={n()} /> Undo</button>
					<button class="hb-btn primary" onclick={() => reply('keep')}>Keep</button>
					{#if !c.asked}
						<button class="no" title="Undo, and Hubio won't touch these blocks on its own again" onclick={() => reply('stop')}>Don't do this again</button>
					{/if}
				</div>
			{/if}
			<span class="anchor">
				<button class={['by', setting?.arrange && 'active']} onclick={() => (settings = !settings)}>
					{#if setting?.arrange}
						<SparklesIcon class="size-3.5" color={ink.accent} data-n={n()} />
						{arrange ? 'Hubio is arranging…' : home?.arranged_by === 'hubio' ? 'Arranged by Hubio' : home?.arranged_by === 'agent' ? 'Arranged by an agent' : 'Hubio arranges'}
					{:else}
						{home?.arranged_by === 'agent' ? 'Arranged by an agent' : 'Arranged by me'}
					{/if}
					<ChevronDownIcon class="size-3.5" color={ink.muted} data-n={n()} />
				</button>
				{#if settings && setting}
					<button class="scrim" aria-label="Close" onclick={() => (settings = false)}></button>
					<div class="menu" role="dialog" aria-label="Let Hubio arrange my Home">
						<div class="row menu-head">
							<span class="x"><b>Let Hubio arrange my Home</b><small>It keeps what matters now near the top.</small></span>
							<Toggle label="Let Hubio arrange my Home" on={setting.arrange} onchange={(v) => adjust({ arrange: v })} />
						</div>
						<p class="group">Hubio may</p>
						<div class="row"><span class="x">Move and resize blocks</span><Toggle label="Move and resize blocks" disabled={!setting.arrange} on={setting.move} onchange={(v) => adjust({ move: v })} /></div>
						<div class="row"><span class="x">Add and hide blocks</span><Toggle label="Add and hide blocks" disabled={!setting.arrange} on={setting.add_hide} onchange={(v) => adjust({ add_hide: v })} /></div>
						<div class="row"><span class="x">Write the brief</span><Toggle label="Write the brief" disabled={!setting.arrange} on={setting.brief} onchange={(v) => adjust({ brief: v })} /></div>
						<p class="note"><PinIcon class="size-3.5" color={ink.accent} data-n={n()} /> Pinned blocks never move. Hubio's last change can always be undone.</p>
						{#if home?.hands_off?.length}
							<div class="row">
								<span class="x">Left alone<small>{home.hands_off.map((k) => NAMES[k] ?? k).join(', ')}</small></span>
								<button class="hb-btn quiet" onclick={() => adjust({ clear_hands_off: true })}>Give back</button>
							</div>
						{/if}
						<p class="group">How often</p>
						<div class="row"><span class="x">When your day changes<small>Morning, afternoon, evening, and when a thread waits or finishes</small></span></div>
						<div class="row off"><span class="x">Use my habits<small>e.g. games on Friday evening</small></span><span class="soon">Coming with memory</span></div>
						<div class="menu-foot">
							<button class="hb-btn" disabled={arrange || !setting.arrange} onclick={() => reply('refresh')}>
								<SparklesIcon class="size-3.5" color={ink.accent} data-n={n()} /> {arrange ? 'Arranging…' : 'Arrange now'}
							</button>
							{#if home?.schedule?.last_run_ms}<span class="subtle">Last {time(home.schedule.last_run_ms)}</span>{/if}
							<button class="hb-btn quiet" onclick={() => ((settings = false), (edition = true))}>
								<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} /> Edit Home
							</button>
						</div>
					</div>
				{/if}
			</span>
			{#if !settings}
			<button class="hb-btn quiet" onclick={() => (edition = true)}>
				<LayoutGridIcon class="size-3.5" color={ink.muted} data-n={n()} /> Edit Home
			</button>
			{/if}
		{/if}
	</header>

	<div class="tile-grid">
		<div class={['blocks', fresh && 'fresh']}>
			{#each blocks as b, i (b.kind)}
				{@const w = widgetOf(b.kind)}
				<section class={['block-item', w ? 'b-widget' : `b-${b.kind}`, `t-${b.size}`, columns[i] === 3 && 'wide', edition && 'edition', b.pinned && 'pinned']} style="{dressOf(b.kind) ?? ''}{columns[i] ? `; grid-column: span ${columns[i] * 3}` : ''}">
					<div class="content" inert={edition}>
						{#if w}
							<Widget
								card={w.card}
								label={w.label}
								size={b.size}
								updated={w.updated_ms}
								app={w.app}
								openable={!!w.app}
								onchange={() => void poll()}
								onopen={(item) => {
									// Un widget fait par Hubio n'a pas d'app à ouvrir.
									if (w.app) goto(resolve('/app') + '?id=' + encodeURIComponent(w.app) + (item ? '&item=' + encodeURIComponent(item) : ''));
								}}
							/>
						{:else if b.kind === 'day'}<Widget card={day} label="Day" plain={quiet} size={b.size} openable={false} onopen={() => {}} />
						{:else if b.kind === 'agenda'}{@render agendaBlock(b.size)}
						{:else if b.kind === 'today'}
							{#key sky}
								{@const l = lookOf(sky.theme)}
								{#if !quiet}<svg class="behind" width="100%" height="100%" viewBox="0 0 760 385" preserveAspectRatio="xMidYMax slice" data-n={n()}>{@html scene(sky.scene, l)}</svg>{/if}
								{#if !quiet || !appearance.light}<svg class="sky" width="132" height="132" viewBox="0 0 100 100" data-n={n()}>{@html drawing(sky.art, sky.level)}</svg>{/if}
							{/key}
							{@render today(b.size)}
						{:else if b.kind === 'pickup'}{@render pickup()}
						{:else if b.kind === 'recent'}{@render recent()}
						{:else if b.kind === 'game'}{@render game()}
						{:else if b.kind === 'hubs'}{@render hubsBlock(columns[i] ?? (b.size === 'S' ? 1 : 2))}
						{:else if b.kind === 'continue'}{@render resumeWork()}{/if}
					</div>
					{#if edition}
						<div class="tools">
							<button class="tool-btn" title="Move earlier" disabled={i === 0} onclick={() => move(i, -1)}>
								<ArrowLeftIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
							<button class="tool-btn" title="Move later" disabled={i === blocks.length - 1} onclick={() => move(i, 1)}>
								<ArrowRightIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
							<span class="sizes">
								{#each objectKinds[b.kind].sizes as t (t)}
									<button class={[t === b.size && 'chosen']} onclick={() => resize(i, t)}>{t}</button>
								{/each}
							</span>
							<button class={['tool-btn', b.pinned && 'active']} title={b.pinned ? 'Unpin' : 'Pin: Hubio will not move it'} onclick={() => pin(i)}>
								<PinIcon class="size-3.5" color={b.pinned ? ink.accent : ink.muted} data-n={n()} />
							</button>
							<button class="tool-btn" title="Hide" onclick={() => hide(i)}>
								<EyeOffIcon class="size-3.5" color={ink.muted} data-n={n()} />
							</button>
						</div>
					{:else if b.pinned}
						<span class="pushpin" title="Pinned"><PinIcon class="size-3" color={ink.faint} data-n={n()} /></span>
					{/if}
				</section>
			{/each}
			{#if fresh}<GetStarted />{:else if session.needsModel}<div class="setup"><ModelSetup /></div>{/if}
		</div>

		<div class="threads">
			{#if edition}
				<section class="catalog">
					<h2>Add a block</h2>
					{#if missing.length === 0}<p class="empty">Every block is on Home.</p>{/if}
					<ul>
						{#each missing as k (k)}
							<li>
								<span class="text">{objectKinds[k].name}<span class="sub">{objectKinds[k].what}</span></span>
								<button class="tool-btn" title="Add" onclick={() => add(k)}>
									<PlusIcon class="size-3.5" color={ink.text} data-n={n()} />
								</button>
							</li>
						{/each}
						<li class="lock">
							<span class="text">Threads<span class="sub">Always on Home, on the right</span></span>
							<LockIcon class="size-3.5" color={ink.faint} data-n={n()} />
						</li>
					</ul>
				</section>
			{:else}
			<ThreadsCard
				{threads}
				{pending}
				hubName={(id) => hubOf(id)?.name}
				onopen={(id) => (openThreadId = id)}
				onresolve={resolveRequest}
				onall={() => session.openThread()}
			/>
			{/if}
		</div>
	</div>
</div>
</div>

{#if openTask}
	<ThreadDetail
		task={openTask}
		{pending}
		agentName={session.name}
		onclose={() => (openThreadId = null)}
		onchange={() => session.refresh()}
	/>
{/if}

<style>
	.home {
		box-sizing: border-box;
		height: 100%;
		/* The system bar is laid over the top of the page: what scrolls stops
		   under it, the background goes on behind. */
		padding-top: var(--hb-topbar);
		color: var(--hb-text);
		background-color: var(--hb-bg);
		background-image: var(--hb-backdrop);
	}
	.page {
		box-sizing: border-box;
		height: 100%;
		overflow-y: auto;
		padding: 1.75rem 2rem 2rem;
	}
	.head {
		display: flex;
		align-items: baseline;
		gap: 1rem;
		max-width: 96rem;
		margin: 0 auto 1.25rem;
	}
	h1 {
		margin: 0;
		white-space: nowrap;
		font-size: 1.6rem;
		font-weight: 600;
		letter-spacing: -0.02em;
	}
	.error {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-danger);
	}

	/* Douze colonnes : les blocs sur les neuf premières (dans l'ordre de
	   l'arrangement, sans trou : dense), la carte des threads sur les trois
	   dernières, aussi haute que les blocs. */
	.tile-grid {
		display: grid;
		grid-template-columns: repeat(12, minmax(0, 1fr));
		gap: 0.9rem;
		max-width: 96rem;
		margin: 0 auto;
	}
	.blocks {
		grid-column: 1 / span 9;
		display: grid;
		grid-template-columns: repeat(9, minmax(0, 1fr));
		grid-auto-rows: minmax(11.5rem, auto);
		grid-auto-flow: row dense;
		gap: 0.9rem;
	}
	/* A first Home: the brief has little to say, what to do comes higher. */
	.fresh .t-L {
		grid-row: span 1;
	}
	.setup {
		grid-column: 1 / -1;
	}
	.t-S {
		grid-column: span 3;
	}
	.t-M {
		grid-column: span 6;
	}
	.t-L {
		grid-column: span 6;
		grid-row: span 2;
	}
	/* A list as wide as the page reads better on two columns. */
	.wide .rows {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		column-gap: 2rem;
	}
	/* Hub and app icons are not as wide: the names still line up. */
	.slot {
		display: inline-flex;
		flex: none;
		justify-content: center;
		width: 1.5rem;
	}
	.threads {
		grid-column: 10 / span 3;
		position: relative;
		min-height: 24rem;
	}
	.threads > :global(*) {
		position: absolute;
		inset: 0;
	}

	.block-item {
		position: relative;
		display: flex;
		min-width: 0;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.content {
		display: flex;
		flex-direction: column;
		gap: 0.6rem;
		flex: 1;
		min-width: 0;
		padding: 1.1rem 1.2rem;
		overflow: hidden;
	}
	/* Un widget prend tout le bloc : son fond va jusqu'au bord. */
	.b-day,
	.b-widget {
		border-color: transparent;
	}
	.b-day .content,
	.b-widget .content {
		padding: 0;
		border-radius: inherit;
	}
	.b-today .content {
		gap: 1rem;
	}
	/* Le ciel du bloc Today : le décor en bas, l'astre en haut à droite. */
	.b-today .content {
		position: relative;
		border-radius: inherit;
	}
	.b-today .content > :global(:not(svg)) {
		position: relative;
	}
	.b-today .header,
	.b-today .title,
	.b-today > .content > .etiquette {
		max-width: calc(100% - 9rem);
	}
	.behind {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
	}
	.sky {
		position: absolute;
		top: 1.1rem;
		right: 1.4rem;
	}
	.pads {
		position: absolute;
		right: 1.2rem;
		top: 1rem;
		opacity: 0.55;
	}
	.invite {
		max-width: 60%;
		margin: 0.2rem 0 0;
		font-size: 1.35rem;
		font-weight: 600;
		line-height: 1.2;
		letter-spacing: -0.02em;
	}

	/* Ce que Hubio fait du Home */
	.head {
		align-items: center;
		min-height: 2.75rem;
	}
	.mark {
		display: inline-grid;
		place-items: center;
		width: 1.35rem;
		height: 1.35rem;
		border-radius: 0.45rem;
		background: var(--hb-accent-soft);
	}
	.large-mark {
		flex: none;
		width: 2rem;
		height: 2rem;
		border-radius: 0.6rem;
	}
	.by-hubio {
		font-size: var(--hb-text-sm);
		color: var(--hb-accent);
	}
	.notice {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		min-width: 0;
		margin-left: auto;
		padding: 0.45rem 0.6rem 0.45rem 0.5rem;
		border: 1px solid rgb(var(--hb-accent-c) / 0.3);
		border-radius: 0.9rem;
		background: rgb(var(--hb-accent-c) / 0.08);
	}
	.notice .said {
		display: flex;
		flex-direction: column;
		min-width: 0;
		margin-right: 0.4rem;
		line-height: 1.35;
	}
	.notice .l1 {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.notice .l1 b {
		font-weight: 600;
		color: var(--hb-text);
	}
	.notice .l2 {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.notice .no {
		padding: 0 0.2rem 0 0.8rem;
		border-left: 1px solid var(--hb-line-strong);
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.anchor {
		position: relative;
		flex: none;
	}
	.by {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		height: 2rem;
		padding: 0 0.6rem 0 0.7rem;
		border-radius: 0.55rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.by.active {
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
	}
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 20;
		cursor: default;
	}
	.menu {
		position: absolute;
		top: calc(100% + 0.5rem);
		right: 0;
		z-index: 21;
		display: flex;
		flex-direction: column;
		width: 23rem;
		box-sizing: border-box;
		padding: 1.1rem 1.1rem 0.9rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 1rem;
		background: var(--hb-menu);
		box-shadow: 0 1.5rem 3.75rem var(--hb-shadow);
	}
	.menu .row {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		min-height: 2.25rem;
		font-size: var(--hb-text-md);
	}
	.menu .x {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		line-height: 1.3;
	}
	.menu .x b {
		font-weight: 600;
	}
	.menu small {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.menu .menu-head {
		padding-bottom: 0.9rem;
		border-bottom: 1px solid var(--hb-line);
	}
	.menu .group {
		margin: 0.9rem 0 0.2rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.menu .note {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0.5rem 0 0.3rem;
		padding: 0.55rem 0.7rem;
		border-radius: 0.6rem;
		background: var(--hb-surface);
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.menu .off .x {
		color: var(--hb-text-3);
	}
	.soon {
		padding: 0.2rem 0.55rem;
		border: 1px dashed var(--hb-line-strong);
		border-radius: 0.45rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		white-space: nowrap;
	}
	.menu-foot {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		margin-top: 0.7rem;
		padding-top: 0.8rem;
		border-top: 1px solid var(--hb-line);
	}
	.menu-foot .subtle {
		margin-left: 0;
		white-space: nowrap;
	}
	.menu .row + .row {
		margin-top: 0.35rem;
	}
	.menu-foot > :last-child {
		margin-left: auto;
	}
	.points button:disabled {
		cursor: default;
	}

	/* Modifier le Home */
	.spacer {
		flex: 1;
	}
	.help {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.block-item.edition {
		border-style: dashed;
		border-color: var(--hb-line-strong);
	}
	.block-item.edition .content {
		opacity: 0.45;
	}
	.tools {
		position: absolute;
		top: 0.6rem;
		right: 0.6rem;
		display: flex;
		align-items: center;
		gap: 0.15rem;
		padding: 0.2rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.6rem;
		background: var(--hb-menu);
	}
	.tool-btn {
		display: grid;
		place-items: center;
		width: 1.6rem;
		height: 1.6rem;
		border-radius: 0.4rem;
	}
	.tool-btn:hover:not(:disabled),
	.tool-btn.active {
		background: var(--hb-surface-strong);
	}
	.tool-btn:disabled {
		opacity: 0.35;
	}
	.sizes {
		display: inline-flex;
		margin: 0 0.15rem;
		padding: 0.1rem;
		border-radius: 0.45rem;
		background: var(--hb-surface);
	}
	.sizes button {
		min-width: 1.5rem;
		height: 1.4rem;
		border-radius: 0.35rem;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		color: var(--hb-text-3);
	}
	.sizes button.chosen {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	.pushpin {
		position: absolute;
		top: 0.75rem;
		right: 0.75rem;
		display: grid;
	}
	.catalog {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 1.1rem;
		overflow-y: auto;
		border: 1px solid var(--hb-line);
		border-radius: 1rem;
		background: var(--hb-panel);
	}
	.catalog h2 {
		margin: 0;
		font-size: var(--hb-text-md);
		font-weight: 600;
	}
	.catalog ul {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.catalog li {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.6rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.catalog li .text {
		display: flex;
		flex-direction: column;
		white-space: normal;
	}
	.catalog .tool-btn {
		background: var(--hb-surface-strong);
	}
	.catalog .lock {
		opacity: 0.7;
	}

	.header {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.etiquette {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text-2);
	}
	.header .etiquette {
		flex: 1;
	}
	.all {
		display: inline-flex;
		align-items: center;
		gap: 0.15rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.all:hover {
		color: var(--hb-text-2);
	}
	.empty,
	.sub,
	.when,
	.subtle {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
	.subtle {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		margin-left: auto;
	}
	.live {
		font-size: var(--hb-text-sm);
		color: var(--hb-ok);
	}
	.foot {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		margin-top: auto;
	}
	/* The day stands right above it. */
	:global(.day) + .foot {
		margin-top: 0;
	}

	/* Vue d'ensemble */
	.title {
		margin: 0.25rem 0 0;
		font-size: 1.65rem;
		font-weight: 600;
		line-height: 1.2;
		letter-spacing: -0.02em;
	}
	.title .sub {
		font-size: inherit;
		color: var(--hb-text-2);
	}
	.points {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.points li + li {
		border-top: 1px solid var(--hb-line);
	}
	.points button {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		width: 100%;
		padding: 0.6rem 0;
		text-align: left;
	}
	.bullet {
		flex: none;
		width: 0.35rem;
		height: 0.35rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.bullet.new {
		background: var(--hb-accent);
	}
	.bullet.late {
		background: var(--hb-danger);
	}
	.bullet.pending {
		background: var(--hb-warn);
	}

	.text {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--hb-text);
	}
	.nN {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		flex: none;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
		font-variant-numeric: tabular-nums;
	}
	.nN b {
		font-weight: 600;
		color: var(--hb-text);
	}
	.nN.pending {
		color: var(--hb-warn);
	}

	/* Lignes (Pick up, Hubs) */
	.rows {
		display: flex;
		flex-direction: column;
		gap: 0.15rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.rows button,
	.rows a {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		width: 100%;
		padding: 0.45rem 0.5rem;
		margin: 0 -0.5rem;
		box-sizing: content-box;
		border-radius: 0.6rem;
		text-align: left;
	}
	.rows button:hover,
	.rows a:hover {
		background: var(--hb-surface);
	}

	/* Tuiles d'apps */
	.tiles {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 0.6rem 0.4rem;
	}
	.tile {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		padding: 0.4rem 0.2rem;
		border-radius: 0.75rem;
	}
	.tile:hover {
		background: var(--hb-surface);
	}
	.icon {
		position: relative;
		display: grid;
	}
	.tool {
		display: grid;
		place-items: center;
		width: 3rem;
		height: 3rem;
		box-sizing: border-box;
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface-strong);
	}
	.open {
		position: absolute;
		top: -0.15rem;
		right: -0.15rem;
		width: 0.55rem;
		height: 0.55rem;
		border-radius: 50%;
		background: var(--hb-ok);
		box-shadow: 0 0 0 2px var(--hb-panel);
	}
	.tile .name {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}

	/* Jeu en cours, dernière app */
	.shown,
	.large {
		display: grid;
		place-items: center;
		height: 7.5rem;
		overflow: hidden;
		border-radius: 0.75rem;
		background: var(--hb-surface);
	}
	.shown img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.no-image {
		padding: 0 1rem;
		font-weight: 600;
		color: var(--hb-text-2);
		text-align: center;
	}
	.game-name {
		margin: 0.2rem 0 -0.4rem;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* Little room (a small window, an app beside): the threads under the
	   blocks, two small blocks side by side; what Hubio changed on its own
	   line. */
	:global(.is-tight) .head {
		flex-wrap: wrap;
	}
	:global(.is-tight) .notice {
		order: 1;
		flex: 1 0 100%;
		box-sizing: border-box;
		margin-left: 0;
	}
	:global(.is-tight) .notice .said {
		flex: 1;
	}
	:global(.is-tight) .head .anchor {
		margin-left: auto;
	}
	:global(.is-tight) .blocks {
		grid-column: 1 / -1;
		grid-template-columns: repeat(6, minmax(0, 1fr));
	}
	:global(.is-tight) .threads {
		grid-column: 1 / -1;
		min-height: 0;
	}
	:global(.is-tight) .threads > :global(*) {
		position: static;
	}
</style>
