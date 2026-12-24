<script lang="ts" module>
	/** The page last in front in each hub's Web tab, to bring back on return. */
	const lastPage: Record<string, number> = {};
	/** The page asked for by the address, once shown (per hub): coming
	 *  back to the tab shows the page used last, not that one again. */
	const askedShown: Record<string, string> = {};
	/** Focus mode (sidebar hidden), kept while Hubio runs. */
	let focusMode = false;
	/** "New Web page" in the hub's tab menu: the New tab field opens as
	 *  soon as the Web tab is on screen. */
	export const newTab = $state({ pending: false });
</script>

<script lang="ts">
	// A hub's Web tab (docs/web.md): the hub's Web pages, Dia-style. On the
	// left a 232 px sidebar (New tab, then the pages); on the right the page
	// on screen, drawn by the shell in the "stage" this component declares.
	// The site shows in Pulse at rest (its domain comes from the shell,
	// never from the page).
	//
	// Focus mode (Ctrl+S): the sidebar hides and the page takes the whole
	// width. Resting the pointer on the left edge for 150 ms brings the
	// sidebar back over the page (the shell draws the home page over that
	// part, see `shell.overlay`); it folds 250 ms after the pointer leaves.
	import SiteMark from './SiteMark.svelte';
	import ZoomChip from './ZoomChip.svelte';
	import ReaderButton from './ReaderButton.svelte';
	import { onMount, tick, untrack } from 'svelte';
	import { core, shell, WEB_PAGE_APP, type WebGroup, type WebPagePrefs, type WebPageRecord, type WindowInfo } from '#lib';
	import { beside } from '#lib/beside.svelte.js';
	import { webAddress, searchUrl, ENGINES, type SearchEngine } from '#lib/components/modal/search.js';
	import { pulse } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { actionOf, shortcutKey } from '#lib/shortcuts.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import XIcon from '@lucide/svelte/icons/x';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import PanelLeftIcon from '@lucide/svelte/icons/panel-left';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import PinIcon from '@lucide/svelte/icons/pin';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import UngroupIcon from '@lucide/svelte/icons/ungroup';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import ArrowLeftToLineIcon from '@lucide/svelte/icons/chevron-left';
	import CornerUpRightIcon from '@lucide/svelte/icons/corner-up-right';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import HouseIcon from '@lucide/svelte/icons/house';
	import LayersPlusIcon from '@lucide/svelte/icons/layers-plus';
	import WebForm from '#lib/components/WebForm.svelte';
	import { WebFormFiller } from '#lib/web-form.svelte.js';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { hubs as hubsApi } from '#lib/hubs.js';

	let {
		hubId,
		hubName,
		askedPage = null,
		stage = $bindable()
	}: {
		hubId: string;
		hubName: string;
		/** A page asked for by the address (&page=, a page Hubio cited). */
		askedPage?: string | null;
		/** Where the page on screen is drawn (the parent declares it to the shell). */
		stage?: HTMLElement;
	} = $props();

	let windows: WindowInfo[] = $state([]);
	/** The views of this hub's pages, as the shell draws them. */
	// Home's Web tab (hubId ""): the pages without a hub (lot W6).
	const views = $derived(windows.filter((w) => w.app_id === WEB_PAGE_APP && (w.hub ?? '') === hubId));
	const home = $derived(hubId === '');
	const front = $derived(views.find((w) => w.focused));
	/** The page shown: the one in front, or the last one (behind a menu or Hubio). */
	const current = $derived(front ?? views.find((w) => w.id === lastPage[hubId] && !w.beside));

	// The hub's pages as the core remembers them (lot W2): kept ones, open
	// ones (archived after a while), closed ones. A page asleep (after a
	// restart) has no view until it is chosen.
	let records: WebPageRecord[] = $state([]);
	let closed: WebPageRecord[] = $state([]);
	let prefs = $state<WebPagePrefs | null>(null);
	/** Groups of pages (W3: made by Hubio, or by the user). */
	let groups: WebGroup[] = $state([]);
	/** Hubio is naming and grouping these pages right now. */
	let tidying = $state(false);
	/** Bumped by each change, so that an older list does not overwrite it. */
	let changes = 0;

	type Row = { key: string; record?: WebPageRecord; view?: WindowInfo };
	const rows: Row[] = $derived.by(() => {
		const used = new Set<number>();
		const list: Row[] = [...records]
			.sort((a, b) => Number(b.kept) - Number(a.kept))
			.map((r) => {
				const view = views.find((w) => w.web?.page === r.id);
				if (view) used.add(view.id);
				return { key: r.id, record: r, view };
			});
		// A view the core does not know (it did not answer), or a second view
		// of the same page: shown all the same, so that it can be closed.
		for (const w of views) if (!used.has(w.id)) list.push({ key: 'v' + w.id, view: w });
		return list;
	});
	const groupOf = (r: Row) => (r.record?.group ? groups.find((g) => g.id === r.record!.group) : undefined);
	const kept = $derived(rows.filter((r) => r.record?.kept && !groupOf(r)));
	const open = $derived(rows.filter((r) => !r.record?.kept && !groupOf(r)));
	/** The groups with their pages (empty ones are not shown). */
	const blocks = $derived(
		groups.map((g) => ({ group: g, rows: rows.filter((r) => r.record?.group === g.id) })).filter((b) => b.rows.length)
	);
	const currentRow = $derived(current ? rows.find((r) => r.view?.id === current.id) : undefined);

	let engine = $state<SearchEngine>('duckduckgo');
	let field: HTMLInputElement | undefined = $state();
	let text = $state('');
	/** The field is open: a new tab, or (`editing`) another address for the page. */
	let typing = $state(false);
	let editing = $state(false);
	let error = $state('');
	let focus = $state(focusMode);
	let peek = $state(false);
	let showClosed = $state(false);
	let sidebar: HTMLElement | undefined = $state();

	async function refresh() {
		try {
			const w = (await shell.windows()).windows;
			const before = currentRow;
			const at = before ? rows.findIndex((r) => r.key === before.key) : -1;
			if (JSON.stringify(w) !== JSON.stringify(windows)) windows = w;
			// Closed from the keyboard, or by itself: its neighbour comes.
			if (before?.view && !closing.has(before.view.id) && !w.some((x) => x.id === before.view!.id)) closedElsewhere(before, at);
		} catch {
			// Outside the shell: no pages.
		}
		syncRecords();
	}

	/** The views being closed from here. */
	const closing = new Set<number>();
	function closedElsewhere(row: Row, at: number) {
		if (row.record) {
			changes++;
			records = records.filter((x) => x.id !== row.record!.id);
			setTimeout(loadRecords, 600);
		}
		if (session.modal || session.settingsModal) return;
		const next = rows[at] ?? rows[at - 1];
		if (next) choose(next);
		else {
			delete lastPage[hubId];
			openField(false);
		}
	}

	async function loadRecords() {
		const at = changes;
		try {
			const l = await core.webPages(hubId);
			if (at !== changes) return;
			if (JSON.stringify(l.open) !== JSON.stringify(records)) records = l.open;
			if (JSON.stringify(l.closed) !== JSON.stringify(closed)) closed = l.closed;
			prefs = l.prefs;
			if (JSON.stringify(l.groups) !== JSON.stringify(groups)) groups = l.groups;
			tidying = l.tidying;
			// Pages archived meanwhile: their views close (and their sites
			// are forgotten, unless something else keeps them).
			const gone = new Set(l.closed.map((r) => r.id));
			for (const w of views) if (w.web?.page && gone.has(w.web.page)) shell.close(w.id).catch(() => {});
		} catch {
			// No core: the views alone.
		}
	}

	function replace(r: WebPageRecord) {
		changes++;
		const i = records.findIndex((x) => x.id === r.id);
		records = i < 0 ? [...records, r] : records.map((x) => (x.id === r.id ? r : x));
	}

	/** The pages the user navigated: their new address and title go to the
	 *  core; the page on screen counts as used every few minutes, so it is
	 *  never archived while one reads it. */
	const saving = new Set<string>();
	/** Addresses the core refused (http, an IP…): not sent again. */
	const refused = new Map<string, string>();
	function save(id: string, p: { url: string; title?: string; sites?: string[]; kept?: boolean }) {
		if (saving.has(id)) return Promise.resolve();
		saving.add(id);
		return core
			.webPageSave({ id, ...p })
			.then(replace)
			.finally(() => saving.delete(id));
	}
	function syncRecords() {
		const now = Date.now();
		for (const r of records) {
			const w = views.find((v) => v.web?.page === r.id);
			const url = w?.web?.url;
			if (!w || !url || saving.has(r.id)) continue;
			const title = w.web?.title ?? '';
			const sites = (w.web?.sites ?? []).filter((x) => !r.sites?.includes(x));
			const fresh = refused.get(r.id) !== url;
			const moved = fresh && (url !== r.url || (title !== '' && title !== r.title) || sites.length > 0);
			const used = w.id === current?.id && now - r.used_ms > 5 * 60_000;
			if (moved) {
				save(r.id, { url, title: title || undefined, sites: w.web?.sites }).catch(() => {
					// Only https pages on a domain name are remembered: this one
					// keeps its last address, and still counts as used.
					refused.set(r.id, url);
					if (used) save(r.id, { url: r.url }).catch(() => {});
				});
			} else if (used) {
				save(r.id, { url: r.url }).catch(() => {});
			}
		}
	}

	onMount(() => {
		core.getSettings().then(
			(s) => {
				const m = s.interface?.web_search;
				if (m && m in ENGINES) engine = m as SearchEngine;
			},
			() => {}
		);
		Promise.all([refresh(), loadRecords()]).then(() => {
			// Back to the Web tab: its page comes back in front; after a
			// restart, the page used last wakes up.
			loaded = true;
			const asked = untrack(
				() => askedPage && askedShown[hubId] !== askedPage && records.find((r) => r.id === askedPage)
			);
			const p = untrack(() => current ?? views.findLast((w) => !w.beside));
			if (asked) {
				askedShown[hubId] = asked.id;
				wake(asked);
			} else if (p) {
				if (!p.focused) shell.focus(p.id).catch(() => {});
			} else {
				const r = untrack(() => [...records].filter((x) => !views.some((v) => v.beside && v.web?.page === x.id)).sort((a, b) => b.used_ms - a.used_ms)[0]);
				if (r) wake(r);
				else openField(false);
			}
		});
		const poll = setInterval(refresh, 700);
		const pollRecords = setInterval(loadRecords, 15_000);
		const w = window as unknown as { __hubioWebSidebar?: () => void; __hubioReopenPage?: () => void };
		const takes = (link: { view: number; url: string }) => {
			const mine = views.some((v) => v.id === link.view);
			if (mine) void openLink(link);
			return mine;
		};
		beside.linkTakers.add(takes);
		w.__hubioWebSidebar = toggleFocus;
		w.__hubioReopenPage = reopenLast;
		return () => {
			clearInterval(poll);
			clearInterval(pollRecords);
			delete w.__hubioWebSidebar;
			delete w.__hubioReopenPage;
			beside.linkTakers.delete(takes);
			shell.overlay(null).catch(() => {});
			pulse.site = null;
		};
	});

	$effect(() => {
		if (front) lastPage[hubId] = front.id;
	});
	// The page on screen went beside: another one comes, or the field.
	$effect(() => {
		const gone = views.find((w) => w.beside);
		if (!gone || lastPage[hubId] !== gone.id) return;
		untrack(() => {
			delete lastPage[hubId];
			if (front) return;
			const next = [...rows].reverse().find((r) => r.view && !r.view.beside);
			if (next) void choose(next);
			else openField(false);
		});
	});

	// Another page asked for while the tab is open (a page Hubio cited).
	let loaded = false;
	$effect(() => {
		const asked = askedPage;
		if (!asked) return;
		untrack(async () => {
			if (!loaded || askedShown[hubId] === asked) return;
			let r = records.find((x) => x.id === asked);
			// Just added (a visit opened as a tab): read the list again.
			if (!r) {
				await loadRecords();
				r = records.find((x) => x.id === asked);
			}
			if (!r || askedShown[hubId] === asked || askedPage !== asked) return;
			askedShown[hubId] = asked;
			wake(r);
		});
	});

	// Asked from the tab menu ("New Web page"): the field, ready to type.
	$effect(() => {
		if (!newTab.pending) return;
		newTab.pending = false;
		untrack(() => openField(false));
	});

	// The site in Pulse at rest: the page on screen's domain, said by the shell.
	$effect(() => {
		const p = current?.web;
		const site = p?.site ?? p?.host;
		pulse.site = p
			? {
					// Until a page shows, only the host asked for, and no lock.
					site: site ?? p.pending_host ?? '…',
					// Hubio's (or the user's) name for the page, else its own title.
					title: site ? currentRow?.record?.name || (p.title ?? '') : '',
					proven: site ? (p.proven ?? null) : null,
					loading: p.loading,
					onclick: () => openField(true),
					card: {
						url: p.url || p.pending_url || '',
						place: home ? 'Home' : hubName,
						kept: !!currentRow?.record?.kept,
						signIn: !currentRow?.record
							? 'unknown'
							: currentRow.record.kept
								? 'kept'
								: !prefs
									? 'unknown'
									: prefs.keep_signed_in
										? 'until_archived'
										: 'forgotten',
						archive: archiveAfter,
						edit: () => openField(true),
						fillForm: p.url ? askForm : undefined,
						toggleKeep: currentRow?.record ? toggleKeep : undefined
					}
				}
			: null;
	});

	// The form of the page on screen, filled with the profile (docs/web.md).
	const form = new WebFormFiller();
	const formView = $derived(current?.id ?? null);
	const formUrl = $derived(current?.web?.url ?? '');
	const formLoading = $derived(!!current?.web?.loading);
	const formLoad = $derived(current?.web?.loads ?? 0);
	$effect(() => {
		const [view, url, loading, load] = [formView, formUrl, formLoading, formLoad];
		return untrack(() => {
			form.reset(view, url, load);
			return loading ? undefined : form.watch();
		});
	});
	/** From the site's card: whatever the settings say. */
	function askForm() {
		form.asked = true;
		if (focus) peekNow(true);
		form.scan();
	}
	function closeForm() {
		form.asked = false;
		form.dismissed = true;
		form.done = null;
		toPage();
	}
	/** The keyboard goes back to the page. */
	function toPage() {
		if (current) shell.focus(current.id).catch(() => {});
	}

	function hostOf(url: string): string {
		try {
			return new URL(url).hostname.replace(/^www\./, '');
		} catch {
			return url;
		}
	}
	function siteOf(row: Row): string {
		const w = row.view?.web;
		return w?.site ?? w?.pending_host ?? (row.record ? hostOf(row.record.url) : (row.view?.title ?? ''));
	}
	/** The host whose mark the row shows. */
	function hostOfRow(row: Row): string {
		const w = row.view?.web;
		return w?.host ?? w?.pending_host ?? siteOf(row);
	}
	function label(row: Row): string {
		const w = row.view;
		return (
			row.record?.name ||
			w?.web?.title ||
			row.record?.title ||
			w?.web?.host ||
			w?.web?.pending_host ||
			(row.record ? hostOf(row.record.url) : w?.title) ||
			''
		);
	}
	function closedLabel(r: WebPageRecord): string {
		return r.name || r.title || hostOf(r.url);
	}
	function ago(ms: number | null): string {
		if (!ms) return '';
		const m = Math.round((Date.now() - ms) / 60_000);
		if (m < 1) return 'just now';
		if (m < 60) return `${m} min ago`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h ago`;
		return new Date(ms).toLocaleDateString([], { day: 'numeric', month: 'short' });
	}
	/** "12 h", "a day", "3 days" ("" when pages are never archived). */
	const archiveAfter = $derived(
		!prefs || prefs.archive_after_hours === 0
			? ''
			: prefs.archive_after_hours < 24
				? `${prefs.archive_after_hours} h`
				: prefs.archive_after_hours === 24
					? 'a day'
					: `${Math.round(prefs.archive_after_hours / 24)} days`
	);
	const archiveHint = $derived(
		!prefs || prefs.archive_after_hours === 0
			? 'Open'
			: prefs.archive_after_hours < 24
				? `Open · archived after ${prefs.archive_after_hours} h`
				: prefs.archive_after_hours === 24
					? 'Open · archived after a day'
					: `Open · archived after ${Math.round(prefs.archive_after_hours / 24)} days`
	);

	async function openField(edit: boolean) {
		editing = edit && !!current;
		text = editing ? (current?.web?.url ?? '') : '';
		error = '';
		typing = true;
		showClosed = false;
		if (focus) peekNow(true);
		await tick();
		field?.focus({ preventScroll: true });
		if (editing) field?.select();
	}
	function closeField() {
		typing = false;
		editing = false;
		text = '';
		error = '';
		// The keyboard goes back to the page.
		if (current) shell.focus(current.id).catch(() => {});
		sidebarLeave();
	}

	/** A page being opened (Enter twice, a double click): only one view. */
	let opening = false;
	async function submit(e: SubmitEvent) {
		e.preventDefault();
		const t = text.trim();
		if (!t || opening) return;
		opening = true;
		const url = webAddress(t) ?? searchUrl(engine, t);
		try {
			if (editing && current) {
				await shell.pageLoad(current.id, url);
				await shell.focus(current.id);
			} else {
				// Remembered first, so that its view carries its id.
				const r = await core.webPageSave({ hub: hubId, url }).catch(() => null);
				if (r) replace(r);
				const id = await shell.pageOpen(url, hubId, r?.id);
				lastPage[hubId] = id;
				if (hubId) core.noteUse('hub', hubId).catch(() => {});
			}
			typing = false;
			editing = false;
			text = '';
			sidebarLeave();
			await refresh();
		} catch (err) {
			error = (err as Error).message;
		} finally {
			opening = false;
		}
	}

	/** A link of the page `from` that wants a page of its own (the shell
	 *  checked that it was clicked). */
	async function openLink({ view, url }: { view: number; url: string }) {
		if (opening || !views.some((w) => w.id === view)) return;
		opening = true;
		try {
			const r = await core.webPageSave({ hub: hubId, url }).catch(() => null);
			if (r) replace(r);
			lastPage[hubId] = await shell.pageOpen(url, hubId, r?.id);
			await refresh();
		} catch (err) {
			error = (err as Error).message;
		} finally {
			opening = false;
		}
	}

	/** Opens a page that has no view (asleep after a restart, or reopened). */
	async function wake(r: WebPageRecord) {
		if (opening) return;
		opening = true;
		try {
			// Woken elsewhere meanwhile (another mount): that view, not a second.
			await refresh();
			const there = views.find((w) => w.web?.page === r.id);
			const id = there ? there.id : await shell.pageOpen(r.url, hubId, r.id);
			if (there) await shell.focus(id).catch(() => {});
			lastPage[hubId] = id;
			save(r.id, { url: r.url }).catch(() => {});
			await refresh();
		} catch (err) {
			error = (err as Error).message;
		} finally {
			opening = false;
		}
	}

	async function choose(row: Row) {
		typing = false;
		if (!row.view) {
			if (row.record) await wake(row.record);
			return;
		}
		lastPage[hubId] = row.view.id;
		await shell.focus(row.view.id).catch(() => {});
		refresh();
	}

	async function close(row: Row) {
		const i = rows.findIndex((r) => r.key === row.key);
		const isCurrent = !!row.view && row.view.id === current?.id;
		const next = isCurrent ? (rows[i + 1] ?? rows[i - 1]) : undefined;
		if (row.record) {
			// Shown closed at once; the core is told by the shell when it
			// closes the view (Ctrl+W too), or here for a page asleep.
			changes++;
			const r = { ...row.record, closed_ms: Date.now(), archived: false };
			records = records.filter((x) => x.id !== r.id);
			closed = [r, ...closed];
		}
		if (row.view) {
			closing.add(row.view.id);
			await shell.close(row.view.id).catch(() => {});
		} else if (row.record) {
			await core.webPageClose(row.record.id).catch(() => {});
			// Its sites lose their sign-ins, unless something else keeps them.
			shell.webSweep().catch(() => {});
		}
		if (next) await choose(next);
		else if (isCurrent) {
			delete lastPage[hubId];
			openField(false);
		}
		refresh();
		setTimeout(loadRecords, 600);
	}

	/** Keep the page on screen in the hub (or stop keeping it). */
	async function toggleKeep() {
		const r = currentRow?.record;
		if (!r) return;
		try {
			const url = current?.web?.url;
			replace(await core.webPageSave({ id: r.id, url: url?.startsWith('https://') ? url : r.url, kept: !r.kept }));
		} catch (err) {
			error = (err as Error).message;
		}
	}

	async function reopen(r: WebPageRecord) {
		try {
			const back = await core.webPageReopen(r.id);
			changes++;
			closed = closed.filter((x) => x.id !== r.id);
			replace(back);
			showClosed = false;
			await wake(back);
		} catch (err) {
			error = (err as Error).message;
		}
	}

	/** The page closed last, back (Ctrl+Shift+T). */
	function reopenLast() {
		const last = closed.filter((r) => !r.archived).sort((a, b) => (b.closed_ms ?? 0) - (a.closed_ms ?? 0))[0];
		if (last) reopen(last);
	}

	async function clearClosed() {
		try {
			await core.webPagesClearClosed(hubId);
			changes++;
			closed = [];
			showClosed = false;
		} catch (err) {
			error = (err as Error).message;
		}
	}

	// ---- Moving a page (W6): to another hub, or to Home from a hub ----------
	/** The page whose "Move to" list is open, and where it can go. */
	let moving = $state<string | null>(null);
	let hubChoice = $state<{ id: string; name: string }[]>([]);
	async function startMove(row: Row) {
		if (!row.record) return;
		if (moving === row.record.id) {
			moving = null;
			return;
		}
		error = '';
		try {
			const h = await hubsApi.list();
			const others = [...h].filter((x) => x.id !== hubId).sort((a, b) => b.updated_ms - a.updated_ms);
			// From a hub, a page can also go back to Home's Web tab.
			hubChoice = hubId ? [{ id: '', name: 'Home · no hub' }, ...others] : others;
			moving = row.record.id;
		} catch (err) {
			error = (err as Error).message;
		}
	}
	/** Its view follows the page, so that the hub's Web tab shows it. */
	async function moveViews(pages: string[], hub: string) {
		for (const w of views) if (w.web?.page && pages.includes(w.web.page)) await shell.pageHub(w.id, hub);
	}
	async function moveTo(row: Row, hub: { id: string; name: string }) {
		if (!row.record) return;
		moving = null;
		error = '';
		const id = row.record.id;
		const i = rows.findIndex((r) => r.key === row.key);
		const isCurrent = !!row.view && row.view.id === current?.id;
		const next = isCurrent ? (rows[i + 1] ?? rows[i - 1]) : undefined;
		try {
			await core.webPageMove(id, hub.id);
		} catch (err) {
			error = (err as Error).message;
			return;
		}
		try {
			await moveViews([id], hub.id);
		} catch (err) {
			// The view could not follow: the page goes back where it is shown.
			await core.webPageMove(id, hubId).catch(() => {});
			error = (err as Error).message;
			await Promise.all([refresh(), loadRecords()]);
			return;
		}
		changes++;
		records = records.filter((x) => x.id !== id);
		if (next && next.key !== row.key) await choose(next);
		else if (isCurrent) {
			delete lastPage[hubId];
			await shell.home().catch(() => {});
			openField(false);
		}
		await Promise.all([refresh(), loadRecords()]);
	}
	async function makeHub(g: WebGroup) {
		error = '';
		try {
			const r = await core.webGroupMakeHub(g.id);
			await moveViews(r.pages, r.hub.id);
			changes++;
			await goto(resolve('/hub') + '?id=' + encodeURIComponent(r.hub.id) + '&tab=web');
		} catch (err) {
			error = (err as Error).message;
		}
	}

	// ---- Names and groups (W3) ---------------------------------------------
	/** What is being renamed: a page (`p:<id>`) or a group (`g:<id>`). */
	let renaming = $state<string | null>(null);
	let renameText = $state('');
	/** The text the field opened with: left as is, nothing is saved. */
	let renameInitial = '';
	let renameField: HTMLInputElement | undefined = $state();
	async function startRename(key: string, current: string) {
		error = '';
		renaming = key;
		renameText = current;
		renameInitial = current.trim();
		await tick();
		renameField?.focus({ preventScroll: true });
		renameField?.select();
	}
	async function commitRename() {
		const key = renaming;
		if (!key) return;
		renaming = null;
		const name = renameText.trim();
		// Unchanged: Hubio's name stays Hubio's (not taken as the user's).
		if (name === renameInitial) return;
		try {
			if (key.startsWith('p:')) {
				replace(await core.webPageRename(key.slice(2), name));
			} else if (name) {
				const g = await core.webGroupRename(key.slice(2), name);
				changes++;
				groups = groups.map((x) => (x.id === g.id ? g : x));
			}
		} catch (err) {
			error = (err as Error).message;
		}
	}
	function renameKey(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			commitRename();
		} else if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			renaming = null;
		}
	}
	async function ungroup(g: WebGroup) {
		try {
			await core.webGroupRemove(g.id);
			changes++;
			groups = groups.filter((x) => x.id !== g.id);
			records = records.map((r) => (r.group === g.id ? { ...r, group: null } : r));
		} catch (err) {
			error = (err as Error).message;
		}
	}
	async function tidyNow() {
		error = '';
		try {
			await core.webPagesTidy(hubId);
			tidying = true;
			setTimeout(loadRecords, 3000);
		} catch (err) {
			error = (err as Error).message;
		}
	}

	function nav(action: 'back' | 'forward' | 'reload') {
		if (current) shell.pageNav(current.id, action).catch(() => {});
	}

	// ---- Focus mode ---------------------------------------------------------
	function toggleFocus() {
		focus = focusMode = !focus;
		peek = false;
	}

	/** The left edge in focus mode, or the sidebar over the page when it peeks. */
	function declareOverlay() {
		if (!focus || !stage) {
			shell.overlay(null).catch(() => {});
			return;
		}
		const r = stage.getBoundingClientRect();
		const width = peek && sidebar ? sidebar.getBoundingClientRect().width : 6;
		shell.overlay({ x: r.x, y: r.y, width, height: r.height }).catch(() => {});
	}
	$effect(() => {
		void focus;
		void peek;
		void stage;
		// After the layout (and the sidebar's slide) settles.
		const t = setTimeout(declareOverlay, peek ? 0 : 260);
		declareOverlay();
		return () => clearTimeout(t);
	});
	$effect(() => {
		const onResize = () => declareOverlay();
		window.addEventListener('resize', onResize);
		return () => window.removeEventListener('resize', onResize);
	});

	let enterTimer: ReturnType<typeof setTimeout> | undefined;
	let leaveTimer: ReturnType<typeof setTimeout> | undefined;
	function edgeEnter() {
		clearTimeout(leaveTimer);
		// The pointer rests: the timer is not restarted by each move.
		if (enterTimer !== undefined) return;
		enterTimer = setTimeout(() => peekNow(true), 150);
	}
	function edgeLeave() {
		clearTimeout(enterTimer);
		enterTimer = undefined;
	}
	function peekNow(on: boolean) {
		clearTimeout(enterTimer);
		enterTimer = undefined;
		clearTimeout(leaveTimer);
		peek = on;
	}
	function sidebarLeave() {
		// Crossed the edge onto the page: no peek.
		clearTimeout(enterTimer);
		enterTimer = undefined;
		if (!focus || typing) return;
		clearTimeout(leaveTimer);
		leaveTimer = setTimeout(() => (peek = false), 250);
	}
	function sidebarEnter() {
		clearTimeout(leaveTimer);
	}
	// The pointer left the home page for the page: the shell says so
	// (Servo fires no mouseleave there).
	$effect(() => {
		const w = window as unknown as { __hubioPointerLeft?: () => void };
		w.__hubioPointerLeft = sidebarLeave;
		return () => {
			delete w.__hubioPointerLeft;
		};
	});

	function keydown(e: KeyboardEvent) {
		if (session.modal || session.settingsModal) return;
		const key = e.key.toLowerCase();
		// Ctrl+S here, when the home page has the keyboard (over a page, the
		// shell takes it and calls __hubioWebSidebar).
		if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && key === 's') {
			e.preventDefault();
			toggleFocus();
		} else if (actionOf(e) === 'reopen_page') {
			e.preventDefault();
			reopenLast();
		} else if (e.key === 'Escape' && typing) {
			e.preventDefault();
			closeField();
		}
	}
</script>

{#snippet pageRow(row: Row, i: number)}
	<div
		class={['row', 'page', row.view && row.view.id === current?.id && 'current', !row.view && 'asleep', !row.record?.kept && 'open']}
		style:animation-delay="{110 + 28 * Math.min(i, 10)}ms"
	>
		{#if row.record && renaming === 'p:' + row.record.id}
			<span class="pick">
				<span class="fav"><SiteMark host={hostOfRow(row)} /></span>
				<input class="rename" bind:this={renameField} bind:value={renameText} aria-label="Page name" onkeydown={renameKey} onblur={commitRename} />
			</span>
		{:else}
			<button
				class="pick"
				onclick={() => choose(row)}
				onmouseup={(e) => e.button === 1 && close(row)}
				ondblclick={() => row.record && startRename('p:' + row.record.id, label(row))}
				title={row.view?.web?.url || row.view?.web?.pending_url || row.record?.url || ''}
			>
				<span class="fav"><SiteMark host={hostOfRow(row)} /></span>
				<span class="name">{label(row)}</span>
			</button>
		{/if}
		{#if row.record && renaming !== 'p:' + row.record.id}
			<button class="x" title="Rename" aria-label="Rename {label(row)}" onclick={() => row.record && startRename('p:' + row.record.id, label(row))}>
				<PencilIcon class="size-3" color={ink.muted} data-n="web-rename-{row.key}" />
			</button>
		{/if}
		{#if row.record && renaming !== 'p:' + row.record.id}
			<button class="x" title={home ? 'Move to a hub' : 'Move to another hub or Home'} aria-label="Move {label(row)} elsewhere" onclick={() => startMove(row)}>
				<CornerUpRightIcon class="size-3" color={ink.muted} data-n="web-move-{row.key}" />
			</button>
		{/if}
		<button class="x" title="Close" aria-label="Close {label(row)}" onclick={() => close(row)}>
			<XIcon class="size-3" color={ink.muted} data-n="web-x-{row.key}" />
		</button>
	</div>
	{#if row.record && moving === row.record.id}
		<div class="move-list">
			<p class="section">Move to</p>
			{#each hubChoice as h (h.id)}
				<button class="row move" onclick={() => moveTo(row, h)}>
					{#if h.id}
						<LayersIcon class="size-3.5" color={ink.accent} data-n="web-move-hub-{h.id}" />
					{:else}
						<HouseIcon class="size-3.5" color={ink.accent} data-n="web-move-home" />
					{/if}
					<span class="name grow">{h.name}</span>
				</button>
			{:else}
				<p class="section">No hub yet.</p>
			{/each}
		</div>
	{/if}
{/snippet}

<svelte:window onkeydown={keydown} />

<div class={['web', focus && 'focus', peek && 'peek']}>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<aside class="side" bind:this={sidebar} onmouseenter={sidebarEnter} onmouseleave={sidebarLeave}>
		<div class="top">
			<button class="ic" title="Back" aria-label="Back" disabled={!current?.web?.can_go_back} onclick={() => nav('back')}>
				<ArrowLeftIcon class="size-3.5" color={current?.web?.can_go_back ? ink.muted : ink.faint} data-n="web-back" />
			</button>
			<button class="ic" title="Forward" aria-label="Forward" disabled={!current?.web?.can_go_forward} onclick={() => nav('forward')}>
				<ArrowRightIcon class="size-3.5" color={current?.web?.can_go_forward ? ink.muted : ink.faint} data-n="web-fwd" />
			</button>
			<button class="ic" title="Reload" aria-label="Reload" disabled={!current} onclick={() => nav('reload')}>
				<RotateCwIcon class={['size-3.5', current?.web?.loading && 'spin']} color={current ? ink.muted : ink.faint} data-n="web-reload" />
			</button>
			{#if current?.web}
				<ZoomChip view={current.id} zoom={current.web.zoom} />
				<ReaderButton view={current.id} url={current.web.url} />
			{/if}
			<span class="grow"></span>
			{#if prefs?.tidy && records.length}
				<button
					class={['ic', tidying && 'on']}
					title={tidying ? 'Hubio is naming and grouping the pages' : 'Name and group the pages with Hubio'}
					aria-label="Name and group the pages with Hubio"
					disabled={tidying}
					onclick={tidyNow}
				>
					<SparklesIcon class={['size-3.5', tidying && 'breathe']} color={tidying ? ink.text : ink.muted} data-n="web-tidy" />
				</button>
			{/if}
			{#if currentRow?.record}
				{@const isKept = currentRow.record.kept}
				<button
					class={['ic', isKept && 'on']}
					title={isKept ? 'Kept in this hub: click to stop keeping it' : 'Keep this page in the hub, signed in'}
					aria-label={isKept ? 'Stop keeping this page' : 'Keep this page'}
					aria-pressed={isKept}
					onclick={toggleKeep}
				>
					<PinIcon class="size-3.5" color={isKept ? ink.text : ink.muted} fill={isKept ? ink.text : 'none'} data-n="web-keep" />
				</button>
			{/if}
			<button class="ic" title="Focus ({shortcutKey('web_sidebar') || 'Ctrl S'})" aria-label="Hide the sidebar" onclick={toggleFocus}>
				<PanelLeftIcon class="size-3.5" color={ink.muted} data-n="web-panel" />
			</button>
		</div>

		{#if typing}
			<form class="field" onsubmit={submit}>
				<GlobeIcon class="size-3.5" color={ink.faint} data-n="web-field" />
				<!-- The placeholder is drawn by the page (Servo selects an input's own). -->
				<span class="wrap">
					<input bind:this={field} bind:value={text} aria-label="Address or search" autocomplete="off" spellcheck="false" onblur={() => !text.trim() && rows.length && closeField()} />
					{#if !text}<span class="placeholder" aria-hidden="true">Search or type an address</span>{/if}
				</span>
			</form>
		{:else}
			<button class="row new" onclick={() => openField(false)}>
				<PlusIcon class="size-3.5" color={ink.muted} data-n="web-new" />
				<span class="name">New tab</span>
			</button>
		{/if}
		{#if error}<p class="error">{error}</p>{/if}

		{#if showClosed}
			<div class="closed-head">
				<button class="ic" title="Back to the pages" aria-label="Back to the pages" onclick={() => (showClosed = false)}>
					<ArrowLeftToLineIcon class="size-3.5" color={ink.muted} data-n="web-closed-back" />
				</button>
				<span class="section grow">Closed pages</span>
				{#if closed.length}<button class="link" onclick={clearClosed}>Clear</button>{/if}
			</div>
			<div class="pages">
				{#each closed as r, i (r.id)}
					<button class="row page closed-row" style:animation-delay="{45 * Math.min(i, 10)}ms" title={r.url} onclick={() => reopen(r)}>
						<span class="fav"><SiteMark host={hostOf(r.url)} /></span>
						<span class="text">
							<span class="name">{closedLabel(r)}</span>
							<span class="when">{r.archived ? 'Archived' : 'Closed'} {ago(r.closed_ms)}</span>
						</span>
					</button>
				{:else}
					<p class="hint">Pages you close, and open pages archived after a while, wait here.</p>
				{/each}
			</div>
		{:else}
			<div class="pages">
				{#if kept.length}
					<p class="section">Kept</p>
					{#each kept as row, i (row.key)}
						{@render pageRow(row, i)}
					{/each}
				{/if}
				{#each blocks as b (b.group.id)}
					<div class="group">
						<div class="group-head">
							{#if renaming === 'g:' + b.group.id}
								<input class="rename" bind:this={renameField} bind:value={renameText} aria-label="Group name" onkeydown={renameKey} onblur={commitRename} />
							{:else}
								<!-- svelte-ignore a11y_no_static_element_interactions -->
								<span class="group-name" title="Double-click to rename" ondblclick={() => startRename('g:' + b.group.id, b.group.name)}>{b.group.name}</span>
								{#if !b.group.by_user}<span class="by">by Hubio</span>{/if}
								<button class="x show" title="Rename" aria-label="Rename {b.group.name}" onclick={() => startRename('g:' + b.group.id, b.group.name)}>
									<PencilIcon class="size-3" color={ink.muted} data-n="web-grename-{b.group.id}" />
								</button>
								<button class="x show tight" title="Ungroup" aria-label="Ungroup {b.group.name}" onclick={() => ungroup(b.group)}>
									<UngroupIcon class="size-3" color={ink.muted} data-n="web-ungroup-{b.group.id}" />
								</button>
							{/if}
						</div>
						{#if home}
							<button class="make-hub" onclick={() => makeHub(b.group)} title="A new hub named “{b.group.name}”, with these pages in its Web tab">
								<LayersPlusIcon class="size-3.5" color={ink.accent} data-n="web-makehub-{b.group.id}" />
								<span>Make it a hub</span>
							</button>
						{/if}
						{#each b.rows as row, i (row.key)}
							{@render pageRow(row, i)}
						{/each}
					</div>
				{/each}
				{#if open.length && (kept.length || blocks.length)}<p class="section">{archiveHint}</p>{/if}
				{#each open as row, i (row.key)}
					{@render pageRow(row, kept.length + i)}
				{/each}
			</div>
		{/if}
		{#if current && form.shown && !showClosed}
			<div class="form-slot"><WebForm {form} onfilled={toPage} onclose={closeForm} /></div>
		{/if}
		<button class={['row', 'foot', showClosed && 'current']} onclick={() => (showClosed = !showClosed)}>
			<HistoryIcon class="size-3.5" color={ink.muted} data-n="web-closed" />
			<span class="name grow">Closed pages</span>
			{#if closed.length}<span class="count">{closed.length}</span>{/if}
		</button>
	</aside>

	<div class="stage" bind:this={stage}>
		{#if !current}
			<div class="empty">
				{#if home}
					<p class="hb-heading">The Web, outside your hubs</p>
					<p class="hb-hint">Type an address or a search on the left. Pages that belong to no hub wait here; move one to a hub, or make a group a hub.</p>
				{:else}
					<p class="hb-heading">The Web, in “{hubName}”</p>
					<p class="hb-hint">Type an address or a search on the left. Pages open here, as tabs of this hub.</p>
				{/if}
			</div>
		{/if}
		{#if focus && !peek}
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<div class="edge" onmousemove={edgeEnter} onmouseleave={edgeLeave}></div>
		{/if}
	</div>
</div>

<style>
	.web {
		--side: 232px;
		position: relative;
		display: flex;
		height: 100%;
		min-height: 0;
	}
	.side {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		flex: none;
		width: var(--side);
		padding: 0.5rem 0.5rem 0.75rem;
		background: var(--hb-bg);
		border-right: 1px solid var(--hb-line);
		overflow: hidden;
		transition:
			margin-left var(--hb-motion-2) var(--hb-ease-out),
			transform var(--hb-motion-2) cubic-bezier(0.3, 1.18, 0.5, 1),
			box-shadow var(--hb-motion-2) var(--hb-ease-out);
	}
	/* Focus mode: the sidebar slides out, the page takes the width. */
	.web.focus .side {
		margin-left: calc(-1 * var(--side));
	}
	/* It comes back over the page (the shell draws this part of the home
	   page above the page). */
	.web.focus.peek .side {
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		z-index: 3;
		margin-left: 0;
		box-shadow: 12px 0 40px var(--hb-shadow);
		animation: side-in var(--hb-motion-2) var(--hb-ease-out) both;
	}
	@keyframes side-in {
		from {
			transform: translateX(-24px);
			opacity: 0;
		}
		to {
			transform: none;
			opacity: 1;
		}
	}
	.top {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		height: 1.875rem;
	}
	.grow {
		flex: 1;
	}
	.ic {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border: 0;
		border-radius: 0.4375rem;
		background: none;
		cursor: pointer;
	}
	.ic:hover:not(:disabled) {
		background: var(--hb-surface-hover);
	}
	.ic:disabled {
		cursor: default;
	}
	.ic :global(.spin) {
		animation: spin 900ms linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.field {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.125rem;
		padding: 0 0.625rem;
		border-radius: 0.5625rem;
		background: var(--hb-surface);
		border: 1px solid var(--hb-accent);
	}
	.wrap {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
	}
	.wrap input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.placeholder {
		position: absolute;
		left: 0;
		top: 50%;
		transform: translateY(-50%);
		color: var(--hb-text-3);
		font-size: var(--hb-text-sm);
		pointer-events: none;
		white-space: nowrap;
	}
	.error {
		margin: 0;
		padding: 0 0.625rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-danger);
	}
	.pages {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		min-height: 0;
		overflow: auto;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		width: 100%;
		min-height: 2.125rem;
		border-radius: 0.5625rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
	}
	.row.new {
		padding: 0 0.625rem;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.row.new:hover,
	.row.page:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.row.page {
		animation: row-in var(--hb-motion-1) var(--hb-ease-out) both;
	}
	.row.page.current {
		background: var(--hb-surface-strong);
		color: var(--hb-text);
	}
	@keyframes row-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.pick {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		flex: 1;
		min-width: 0;
		height: 2.125rem;
		padding: 0 0 0 0.5rem;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.fav {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.3125rem;
	}
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.x {
		display: none;
		place-items: center;
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		margin-right: 0.25rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
	.row.page:hover .x,
	.row.page.current .x {
		display: grid;
	}
	.x:hover {
		background: var(--hb-surface-hover);
	}
	.form-slot {
		--form-rows: 24rem;
		flex: none;
		margin-top: auto;
		padding-top: 0.5rem;
	}
	.form-slot + .row.foot {
		margin-top: 0;
	}
	.row.foot {
		flex: none;
		margin-top: auto;
		padding: 0 0.625rem;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.row.foot:hover,
	.row.foot.current {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.count {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.section {
		margin: 0.5rem 0 0.125rem;
		padding: 0 0.625rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.closed-head {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		margin-top: 0.25rem;
	}
	.closed-head .section {
		margin: 0;
		padding: 0;
		color: var(--hb-text-2);
	}
	.link {
		border: 0;
		background: none;
		padding: 0.25rem 0.5rem;
		border-radius: 0.375rem;
		color: var(--hb-text-3);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
	}
	.link:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.hint {
		margin: 0.5rem 0;
		padding: 0 0.625rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.closed-row {
		gap: 0.5rem;
		padding: 0.3125rem 0.5rem;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.closed-row .text {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.when {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	/* An open page (archived after a while): its tile is drawn dotted. */
	.row.page.open .fav {
		outline: 1px dashed var(--hb-line-strong);
		outline-offset: 2px;
	}
	/* Asleep (no view since a restart): it wakes when chosen. */
	.row.page.asleep .name {
		color: var(--hb-text-3);
	}
	.ic.on {
		background: var(--hb-surface-strong);
	}
	.ic :global(.breathe) {
		animation: breathe 1600ms ease-in-out infinite;
	}
	@keyframes breathe {
		50% {
			opacity: 0.45;
		}
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		margin-top: 0.375rem;
		padding: 0.25rem;
		border-radius: 0.625rem;
		background: var(--hb-surface);
	}
	.make-hub {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		order: 99;
		margin: 0.15rem 0 0.1rem;
		padding: 0.25rem 0.375rem;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		color: var(--hb-accent);
		font: inherit;
		font-size: var(--hb-text-xs);
		cursor: pointer;
	}
	.make-hub:hover {
		background: var(--hb-surface-hover);
	}
	.move-list {
		margin: 0 0 0.25rem 1.25rem;
		padding-left: 0.5rem;
		border-left: 1px solid var(--hb-line);
	}
	.move-list {
		max-height: 13rem;
		overflow-y: auto;
	}
	.move-list .name {
		text-align: left;
	}
	.group-head {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		min-height: 1.75rem;
		padding: 0 0 0 0.375rem;
	}
	.group-name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
		cursor: default;
	}
	.by {
		flex: none;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		white-space: nowrap;
	}
	.group-head .x {
		margin-left: auto;
	}
	.group-head .x.tight {
		margin-left: 0;
	}
	/* Two buttons on a row: the rename one sits next to the close one. */
	.row.page .x + .x {
		margin-left: -0.25rem;
	}
	.group:hover .x.show {
		opacity: 1;
	}
	.rename {
		flex: 1;
		min-width: 0;
		height: 1.625rem;
		padding: 0 0.375rem;
		border: 1px solid var(--hb-accent);
		border-radius: 0.375rem;
		outline: 0;
		background: var(--hb-bg);
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
	}
	.stage {
		position: relative;
		flex: 1;
		min-width: 0;
	}
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.5rem;
		height: 100%;
		text-align: center;
	}
	.edge {
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		width: 6px;
	}
	:global(html.hb-reduce-motion) .side,
	:global(html.hb-reduce-motion) .row.page {
		transition-duration: 1ms;
		animation-duration: 1ms;
		animation-delay: 0ms;
	}
</style>
