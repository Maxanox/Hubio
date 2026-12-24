<script lang="ts">
	// The map: everything Hubio knows of the computer (docs/map.md). One dot
	// per thing, one island per hub, folder or kind; the brighter, the more
	// recent. Zooming in turns dots into icons, then gives their names. A
	// click on a thing says what it is and draws its ties; the search is the
	// one Hubio uses, and lights up what it finds.
	//
	// The dots are on a canvas (thousands of them); names, search and details
	// are ordinary elements, so that the keyboard reaches everything.
	import { onMount, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { core, type OsItem, type OsLink, type OsMap } from '#lib';
	import { fit, glow, groupTitle, layout, SLOT, type MapGroup, type MapLayout, type MapThing, type Slots, type View } from '#lib/map.js';
	import { mention } from '#lib/mentions.js';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import { threadTitle } from '#lib/thread-list.js';
	import { stripTags } from '#lib/objects.js';
	import { ink } from '#lib/palette.svelte.js';
	import { hubIcon } from '../hub/HubIcon.svelte';
	import MapDetails from './MapDetails.svelte';
	import { KINDS, KIND_ORDER, type MapKind } from './kinds.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import MinusIcon from '@lucide/svelte/icons/minus';
	import ScanIcon from '@lucide/svelte/icons/scan';

	/** The details' width and its margin: the map leaves them their room. */
	const PANEL = 336;
	/** The same for the title, the search and the kinds, on the left. */
	const HEAD = 308;
	/** Pixels per slot from which a thing shows its icon, then its name. */
	const ICONS = 36;
	const NAMES = 84;
	/** An icon's largest side. */
	const ICON = 20;

	let map = $state.raw<OsMap | null>(null);
	let drawn = $state.raw<MapLayout | null>(null);
	let error = $state('');
	let memories = $state(0);
	const slots: Slots = new Map();

	let stage: HTMLElement | undefined = $state();
	let canvas: HTMLCanvasElement | undefined = $state();
	let width = $state(0);
	let height = $state(0);
	let view = $state.raw<View>({ k: 1, x: 0, y: 0 });
	/** The user moved the map: a refresh leaves it where it is. */
	let moved = false;

	let hovered = $state.raw<MapThing | null>(null);
	let pointer = $state({ x: 0, y: 0 });
	/** The ref of the thing, or the id of the hub, whose details are open. */
	let selected: string | null = $state(null);
	let details = $state.raw<{ item: OsItem; links: OsLink[] } | null>(null);
	let kind: MapKind | null = $state(null);

	let query = $state('');
	let field: HTMLInputElement | undefined = $state();
	let found = $state.raw<OsItem[] | null>(null);

	const panel = $derived(selected !== null || found !== null);
	/** Where the middle of the view is on the screen. */
	const left = $derived(width > 1000 ? HEAD : 0);
	const free = $derived(Math.max(240, width - left - (panel ? PANEL : 0)));
	const middle = $derived(left + free / 2);
	const byRef = $derived(new Map((drawn?.things ?? []).map((t) => [t.ref, t])));
	const groupById = $derived(new Map((drawn?.groups ?? []).map((g) => [g.id, g])));
	const total = $derived(map?.total ?? 0);
	const hubCount = $derived(map?.counts.hub ?? 0);

	// ------------------------------------------------------------- The data
	let seen = '';
	async function load() {
		try {
			const next = await core.osMap();
			error = '';
			const text = JSON.stringify(next);
			if (text === seen) return;
			seen = text;
			map = next;
			place();
		} catch (e) {
			error = (e as Error).message;
		}
	}
	/** Puts everything in its place, for the shape of the page. */
	function place() {
		if (!map || !width || !height) return;
		drawn = layout(map, (width - left) / (height - 40), slots);
		if (!moved) view = whole();
		if (hovered && !byRef.has(hovered.ref)) hovered = null;
	}
	const whole = (): View => (drawn ? fit(drawn.box, free, height, 24, 3.2) : view);

	onMount(() => {
		load();
		core.listMemories().then((m) => (memories = m.memories.length), () => {});
		const polling = setInterval(() => !dragging && load(), 10000);
		const measure = () => {
			if (!stage) return;
			const r = stage.getBoundingClientRect();
			if (r.width === width && r.height === height) return;
			width = r.width;
			height = r.height;
			place();
		};
		measure();
		window.addEventListener('resize', measure);
		return () => {
			clearInterval(polling);
			window.removeEventListener('resize', measure);
			cancelAnimationFrame(frame);
			cancelAnimationFrame(flight);
			clearTimeout(typing);
		};
	});

	// ----------------------------------------------------------- The search
	let typing: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const q = query.trim();
		clearTimeout(typing);
		if (!q) {
			found = null;
			return;
		}
		typing = setTimeout(async () => {
			const r = await core.osSearch(q, { kinds: ['hub', ...KIND_ORDER], limit: 50 }).catch(() => null);
			if (query.trim() !== q || !r) return;
			selected = null;
			found = r.items;
		}, 140);
	});
	const foundRefs = $derived(found ? new Set(found.map((i) => i.ref)) : null);

	// -------------------------------------------------------- The selection
	$effect(() => {
		const ref = selected;
		untrack(() => {
			if (!ref) return void (details = null);
			if (details?.item.ref !== ref) details = null;
			core.osRelated(ref, { limit: 60 }).then(
				(r) => selected === ref && (details = r),
				(e) => selected === ref && (error = (e as Error).message)
			);
		});
	});
	/** What is tied to the thing under the pointer, or to the selected one. */
	const focus = $derived(hovered?.ref ?? selected);
	const near = $derived(tiesOf(focus));
	/** The selected thing and its ties stay lit, the rest fades. Pointing at
	 *  something fades nothing: the map must not blink under the pointer. */
	const kept = $derived(tiesOf(selected));
	function tiesOf(ref: string | null): Set<string> {
		const out = new Set<string>();
		if (!ref || !drawn) return out;
		for (const r of drawn.ties.get(ref) ?? []) out.add(r);
		const own = byRef.get(ref)?.group;
		if (own?.startsWith('hub:')) out.add(own);
		return out;
	}

	/** Opens the details of a thing or a hub, and shows where it is. */
	function select(ref: string, go = false) {
		selected = ref;
		error = '';
		const g = groupById.get(ref);
		if (g) return zoomTo(g);
		const t = byRef.get(ref);
		if (t && go) showWithTies(t);
	}
	/** Shows a thing with the hubs and the things it is tied to. */
	function showWithTies(t: MapThing) {
		const all = [t.group, ...(drawn?.ties.get(t.ref) ?? [])].flatMap((ref) => {
			const at = groupById.get(ref) ?? byRef.get(ref);
			return at ? [{ x: at.x, y: at.y, r: 'r' in at ? at.r : SLOT }] : [];
		});
		const x = Math.min(...all.map((c) => c.x - c.r));
		const y = Math.min(...all.map((c) => c.y - c.r));
		const box = { x, y, width: Math.max(...all.map((c) => c.x + c.r)) - x, height: Math.max(...all.map((c) => c.y + c.r)) - y };
		fly(fit(box, free, height, 48, 4));
	}
	function zoomTo(g: MapGroup) {
		const box = { x: g.x - g.r, y: g.y - g.r, width: 2 * g.r, height: 2 * g.r };
		fly(fit(box, free, height, 48, 9));
	}
	// The card opens or closes: a map nobody moved is shown whole again.
	$effect(() => {
		void panel;
		untrack(() => {
			if (!drawn || moved) return;
			fly(whole());
			moved = false;
		});
	});
	function clear() {
		selected = null;
		hovered = null;
		query = '';
		found = null;
	}

	/** Opens the thing itself: its hub, its app, its thread, its page. */
	function open(item: OsItem) {
		const key = item.ref.slice(item.kind.length + 1);
		const hub = item.hubs?.[0]?.id;
		const at = (route: '/hub' | '/app', id: string) => `${resolve(route)}?id=${encodeURIComponent(id)}`;
		if (item.kind === 'hub') goto(at('/hub', key));
		else if (item.kind === 'thread') session.openThread(Number(key));
		else if (item.kind === 'page')
			goto(item.scope ? `${at('/hub', item.scope)}&tab=web&page=${encodeURIComponent(key)}` : `${resolve('/web')}?page=${encodeURIComponent(key)}`);
		else if (item.kind === 'agent' || item.kind === 'service') goto(resolve(item.kind === 'agent' ? '/agents/manage' : '/components'));
		else if (item.kind === 'app' || item.kind === 'item') {
			const id = item.kind === 'app' ? key : item.scope;
			goto(memo.apps.find((a) => a.id === id)?.approved === false ? resolve('/apps') : at('/app', id));
		} else if (hub) goto(`${at('/hub', hub)}&member=${encodeURIComponent(item.ref)}`);
		else if (item.kind === 'doc') goto(at('/app', 'org.hubio.docs'));
	}
	/** Hubio's conversation, with the thing already named in the field. */
	function ask(item: OsItem) {
		const name = mention({ tag: 'Item', id: item.id, label: nameOf(item) }, '#');
		session.draft = (session.draft.trim() ? session.draft.trimEnd() + ' ' : '') + name + ' ';
		session.openModal('chat');
	}

	// ---------------------------------------------------------- The drawing
	const paths = new Map<MapKind, Path2D>();
	const rgb = (id: string, title: string) => hubIcon(id, title).color.slice(4, -1);
	const colors = $derived(
		new Map((drawn?.groups ?? []).map((g) => [g.id, g.hub ? rgb(g.id.slice(4), g.title) : '178, 182, 196']))
	);
	const ALPHA = [0.12, 0.36, 0.56, 0.78, 1];

	let frame = 0;
	function schedule() {
		if (!frame) frame = requestAnimationFrame(draw);
	}
	$effect(() => {
		void [drawn, view, width, height, middle, focus, near, kept, foundRefs, kind, colors, ink.text, ink.accent];
		schedule();
	});

	/** Shown in full; the others fade. */
	const lit = (ref: string, k: MapKind) =>
		(!kind || k === kind) && (!foundRefs || foundRefs.has(ref)) && (!selected || !!foundRefs || ref === selected || kept.has(ref) || byRef.get(ref)?.group === selected);
	const screen = (p: { x: number; y: number }) => ({
		x: middle + (p.x - view.x) * view.k,
		y: height / 2 + (p.y - view.y) * view.k
	});

	/** Where a tie touches `p` on its way to `q`: a hub's edge, or the thing. */
	function edge(p: MapThing | MapGroup, q: { x: number; y: number }) {
		const d = Math.hypot(q.x - p.x, q.y - p.y);
		if (!('r' in p) || !d) return screen(p);
		return screen({ x: p.x + ((q.x - p.x) * p.r) / d, y: p.y + ((q.y - p.y) * p.r) / d });
	}

	function draw() {
		frame = 0;
		const c = canvas?.getContext('2d');
		if (!canvas || !c || !drawn || !width) return;
		const ratio = window.devicePixelRatio || 1;
		const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
		if (canvas.width !== w || canvas.height !== h) {
			canvas.width = w;
			canvas.height = h;
		}
		c.setTransform(ratio, 0, 0, ratio, 0, 0);
		c.clearRect(0, 0, width, height);
		const now = Date.now();
		const room = SLOT * view.k;
		const icons = room >= ICONS;

		// The islands.
		for (const g of drawn.groups) {
			const p = screen(g);
			const r = g.r * view.k;
			if (p.x + r < 0 || p.x - r > width || p.y + r < 0 || p.y - r > height) continue;
			const color = colors.get(g.id);
			const strong = g.id === focus || near.has(g.id) || !!foundRefs?.has(g.id);
			c.beginPath();
			c.arc(p.x, p.y, r, 0, Math.PI * 2);
			c.fillStyle = `rgba(${color}, ${g.hub ? 0.07 : 0.03})`;
			c.fill();
			c.strokeStyle = `rgba(${color}, ${strong ? 0.8 : g.hub ? 0.26 : 0.1})`;
			c.lineWidth = strong ? 1.5 : 1;
			c.stroke();
		}

		// The ties of the thing in focus, under the dots.
		const from = focus ? (byRef.get(focus) ?? groupById.get(focus)) : undefined;
		if (from && focus) {
			c.beginPath();
			for (const ref of near) {
				const to = byRef.get(ref) ?? groupById.get(ref);
				if (!to || ref === byRef.get(focus)?.group) continue;
				const b = edge(to, from);
				const a = edge(from, to);
				const bend = Math.min(60, Math.hypot(b.x - a.x, b.y - a.y) * 0.16);
				c.moveTo(a.x, a.y);
				c.quadraticCurveTo((a.x + b.x) / 2, (a.y + b.y) / 2 - bend, b.x, b.y);
			}
			c.strokeStyle = ink.accent.replace('rgb(', 'rgba(').replace(')', ', 0.5)');
			c.lineWidth = 1.25;
			c.stroke();
		}

		// The things: one path per color and brightness.
		const size = icons ? Math.min(ICON, room * 0.5) : Math.max(1.1, Math.min(4.2, room * 0.27));
		const batches = new Map<string, MapThing[]>();
		for (const t of drawn.things) {
			const p = screen(t);
			if (p.x < -40 || p.x > width + 40 || p.y < -40 || p.y > height + 40) continue;
			const step = !lit(t.ref, t.kind) ? 0 : foundRefs || t.ref === focus || near.has(t.ref) ? 4 : [0.36, 0.56, 0.78, 1].indexOf(glow(t.at_ms, now)) + 1;
			const key = `rgba(${colors.get(t.group)}, ${ALPHA[step]})`;
			const list = batches.get(key);
			if (list) list.push(t);
			else batches.set(key, [t]);
		}
		for (const [color, list] of batches) {
			if (icons) {
				c.strokeStyle = color;
				c.lineWidth = 1.75;
				c.lineCap = 'round';
				c.lineJoin = 'round';
				for (const t of list) {
					let path = paths.get(t.kind);
					if (!path) paths.set(t.kind, (path = new Path2D(KINDS[t.kind].path)));
					const p = screen(t);
					const s = Math.min(size, room * t.room * 0.56);
					c.save();
					c.translate(p.x - s / 2, p.y - s / 2);
					c.scale(s / 24, s / 24);
					c.stroke(path);
					c.restore();
				}
			} else {
				c.fillStyle = color;
				c.beginPath();
				for (const t of list) {
					const p = screen(t);
					const r = size * (t.room < 1 ? 0.85 : 1);
					c.moveTo(p.x + r, p.y);
					c.arc(p.x, p.y, r, 0, Math.PI * 2);
				}
				c.fill();
			}
		}

		// The thing in focus, circled.
		const ring = focus ? byRef.get(focus) : undefined;
		if (ring) {
			const p = screen(ring);
			c.beginPath();
			c.arc(p.x, p.y, icons ? size * 0.98 : size + 4, 0, Math.PI * 2);
			c.strokeStyle = ink.text;
			c.lineWidth = 1.5;
			c.stroke();
		}
	}

	// ---------------------------------------------------------- The gestures
	let flight = 0;
	/** Goes to a view: quickly, slowing down; at once with reduced motion. */
	function fly(to: View) {
		moved = true;
		cancelAnimationFrame(flight);
		if (document.documentElement.classList.contains('hb-reduce-motion')) return void (view = to);
		const from = view;
		const start = performance.now();
		const step = (t: number) => {
			const p = Math.min(1, Math.max(0, (t - start) / 420));
			const e = 1 - (1 - p) ** 3;
			const k = from.k * (to.k / from.k) ** e;
			// The place follows the zoom, so that the target grows straight ahead.
			const s = Math.abs(to.k - from.k) < 1e-6 ? e : (1 / from.k - 1 / k) / (1 / from.k - 1 / to.k);
			view = p === 1 ? to : { k, x: from.x + (to.x - from.x) * s, y: from.y + (to.y - from.y) * s };
			if (p < 1) flight = requestAnimationFrame(step);
		};
		flight = requestAnimationFrame(step);
	}
	const minimum = () => whole().k * 0.7;
	/** Zooms by `by`, keeping what is at (`x`, `y`) of the page in place. */
	function zoom(by: number, x = middle, y = height / 2): View {
		const k = Math.min(14, Math.max(minimum(), view.k * by));
		return {
			k,
			x: view.x + (x - middle) * (1 / view.k - 1 / k),
			y: view.y + (y - height / 2) * (1 / view.k - 1 / k)
		};
	}
	function wheel(e: WheelEvent) {
		e.preventDefault();
		cancelAnimationFrame(flight);
		moved = true;
		const r = stage!.getBoundingClientRect();
		const lines = e.deltaMode === 1 ? 30 : 1;
		const amount = Math.max(-120, Math.min(120, e.deltaY * lines));
		view = zoom(Math.exp(-amount * 0.0022), e.clientX - r.x, e.clientY - r.y);
	}
	function recenter() {
		fly(whole());
		moved = false;
	}

	/** What is under the pointer: the closest thing, otherwise its island. */
	function under(x: number, y: number): MapThing | MapGroup | null {
		if (!drawn) return null;
		const reach = Math.max(9, (SLOT * view.k) / 2);
		let best: MapThing | null = null;
		let distance = reach * reach;
		for (const t of drawn.things) {
			const p = screen(t);
			const d = (p.x - x) ** 2 + (p.y - y) ** 2;
			if (d < distance) {
				distance = d;
				best = t;
			}
		}
		if (best) return best;
		return drawn.groups.find((g) => {
			const p = screen(g);
			return (p.x - x) ** 2 + (p.y - y) ** 2 < (g.r * view.k) ** 2;
		}) ?? null;
	}

	let press: { x: number; y: number; view: View } | null = null;
	let dragging = $state(false);
	function down(e: PointerEvent) {
		if (e.button !== 0) return;
		cancelAnimationFrame(flight);
		press = { x: e.clientX, y: e.clientY, view };
	}
	function move(e: PointerEvent) {
		if (press) {
			const [dx, dy] = [e.clientX - press.x, e.clientY - press.y];
			if (!dragging && Math.hypot(dx, dy) > 4) dragging = moved = true;
			if (dragging) {
				hovered = null;
				view = { k: view.k, x: press.view.x - dx / view.k, y: press.view.y - dy / view.k };
			}
			return;
		}
		if (e.target !== canvas) return void (hovered = null);
		const r = stage!.getBoundingClientRect();
		pointer = { x: e.clientX - r.x, y: e.clientY - r.y };
		const u = under(pointer.x, pointer.y);
		hovered = u && 'ref' in u ? u : null;
	}
	function up(e: PointerEvent) {
		if (!press) return;
		press = null;
		if (dragging) return void (dragging = false);
		const r = stage!.getBoundingClientRect();
		const u = under(e.clientX - r.x, e.clientY - r.y);
		if (!u) selected = null;
		else if ('ref' in u) select(u.ref);
		else chooseGroup(u);
	}
	function chooseGroup(g: MapGroup) {
		if (g.hub) return select(g.id);
		selected = null;
		zoomTo(g);
	}

	function keydown(e: KeyboardEvent) {
		if (session.modal || session.settingsModal || e.defaultPrevented) return;
		const typingNow = /^(INPUT|TEXTAREA|SELECT)$/.test((e.target as HTMLElement | null)?.tagName ?? '');
		if (e.key === 'Escape') {
			if (panel || query) clear();
			else recenter();
			e.preventDefault();
		} else if (typingNow || e.ctrlKey || e.altKey || e.metaKey) return;
		else if (e.key === '/') {
			e.preventDefault();
			field?.focus();
		} else if (e.key === '+' || e.key === '=') fly(zoom(1.6));
		else if (e.key === '-') fly(zoom(1 / 1.6));
		else if (e.key === '0') recenter();
	}

	/** The names of the islands: a hub's always, another's if it has the room. */
	const labels = $derived.by(() =>
		(drawn?.groups ?? []).flatMap((g) => {
			const p = screen(g);
			const y = p.y + g.r * view.k + 6;
			if (p.x < -80 || p.x > width + 80 || y < 60 || y > height - 16) return [];
			const dim = (foundRefs !== null && !drawn!.things.some((t) => t.group === g.id && foundRefs.has(t.ref)) && !foundRefs.has(g.id)) || false;
			return [{ g, x: p.x, y, dim, room: Math.max(132, 2 * g.r * view.k) }];
		})
	);
	/** The names of the things on the screen, once there is room for them.
	 *  Elements, not `fillText`: each text drawn on a canvas sends its font
	 *  along, and Servo stops the whole shell past 64 in one go. */
	const names = $derived.by(() => {
		const room = SLOT * view.k;
		if (room < NAMES) return [];
		return (drawn?.things ?? []).flatMap((t) => {
			const p = screen(t);
			const w = room * t.room * 0.94;
			if (p.x < -w || p.x > width + w || p.y < -40 || p.y > height) return [];
			return [{ t, x: p.x - w / 2, y: p.y + ICON / 2 + 4, w, lit: lit(t.ref, t.kind) }];
		});
	});
	/** The threads at work: their dot breathes. */
	const working = $derived(
		session.running.slice(0, 6).flatMap((t) => {
			const at = byRef.get(`thread:${t.id}`);
			return at ? [{ id: t.id, lit: lit(at.ref, at.kind), ...screen(at) }] : [];
		})
	);
	/** `text` cut to about `room` px, for letters `letter` px wide: Servo has
	 *  no `text-overflow: ellipsis`. */
	function shorten(text: string, room: number, letter: number): string {
		const most = Math.max(4, Math.floor(room / letter));
		return text.length <= most ? text : `${text.slice(0, most - 1).trimEnd()}…`;
	}
	/** A thing's name, as elsewhere in Hubio: a thread's is its short title. */
	function nameOf(t: { ref: string; kind: string; title: string }): string {
		const task = t.kind === 'thread' ? session.tasks.find((x) => `thread:${x.id}` === t.ref) : undefined;
		return task ? threadTitle(task) : stripTags(t.title);
	}
	const ago = (ms: number) => {
		const m = Math.round((Date.now() - ms) / 60000);
		if (m < 2) return 'just now';
		if (m < 60) return `${m} min ago`;
		const h = Math.round(m / 60);
		if (h < 24) return `${h} h ago`;
		return h < 48 ? 'yesterday' : `${Math.round(h / 24)} days ago`;
	};
	const count = (n: number) => n.toLocaleString('en-US');
</script>

<svelte:window onkeydown={keydown} onpointermove={move} onpointerup={up} />

<div class="hb-page map">
	<div class={['stage', dragging && 'dragging', hovered && 'on-thing']} bind:this={stage} onwheel={wheel}>
		<canvas bind:this={canvas} style:width="{width}px" style:height="{height}px" onpointerdown={down} aria-hidden="true"></canvas>

		{#each names as l (l.t.ref)}
			<span class={['thing', !l.lit && 'dim']} style:transform="translate({l.x}px, {l.y}px)" style:width="{l.w}px" aria-hidden="true">{shorten(nameOf(l.t), l.w, 6.8)}</span>
		{/each}
		{#each labels as l (l.g.id)}
			<button
				class={['island', l.g.hub && 'hub', l.dim && 'dim']}
				style:transform="translate({Math.round(l.x)}px, {Math.round(l.y)}px) translateX(-50%)"
				style:max-width="{Math.round(l.room)}px"
				onclick={() => chooseGroup(l.g)}
			>
				<span class="name">{shorten(l.g.title, l.room - 32, 7)}</span>
				<span class="count">{count(l.g.count)}</span>
			</button>
		{/each}
		{#each working as w (w.id)}
			<span class={['working', SLOT * view.k >= ICONS && 'wide', !w.lit && 'dim']} style:left="{w.x}px" style:top="{w.y}px"><i class="hb-breathe"></i></span>
		{/each}

		<header class="head">
			<div class="title">
				<h1>Everything Hubio knows</h1>
				{#if map}
					<p>
						{count(total)} things in {count(hubCount)} {hubCount === 1 ? 'hub' : 'hubs'} and around{#if memories}, and
							<a href="{resolve('/settings')}?section=memory">{memories === 1 ? '1 memory' : `${count(memories)} memories`}</a>{/if}
					</p>
				{/if}
			</div>
			<label class="search">
				<SearchIcon class="size-3.5" color={ink.faint} data-n="map-search" />
				<!-- The placeholder is drawn by the page (see GoAnywhere.svelte). -->
				<span class="field">
					<input bind:this={field} bind:value={query} aria-label="Find on the map" autocomplete="off" spellcheck="false" />
					{#if !query}<span class="placeholder" aria-hidden="true">Find on the map…</span>{/if}
				</span>
				{#if query}
					<button type="button" class="clear" aria-label="Clear" onclick={clear}><XIcon class="size-3.5" color={ink.muted} data-n="map-clear" /></button>
				{:else}<span class="hb-kbd">/</span>{/if}
			</label>
			{#if map}
				<div class="kinds" role="group" aria-label="Show one kind">
					{#each KIND_ORDER.filter((k) => map?.counts[k]) as k (k)}
						<button class={[kind === k && 'on']} aria-pressed={kind === k} onclick={() => (kind = kind === k ? null : k)}>
							{KINDS[k].many} <span>{count(map.counts[k] ?? 0)}</span>
						</button>
					{/each}
				</div>
			{/if}
			{#if error}<p class="hb-error">{error}</p>{/if}
		</header>

		<div class="legend" aria-hidden="true">
			<i style:opacity="1"></i><i style:opacity="0.7"></i><i style:opacity="0.4"></i> Recent to old
		</div>
		<div class="zoom" style:right={panel ? `${PANEL}px` : '1rem'}>
			<button aria-label="Zoom in" title="Zoom in (+)" onclick={() => fly(zoom(1.6))}><PlusIcon class="size-4" color={ink.muted} data-n="map-in" /></button>
			<button aria-label="Zoom out" title="Zoom out (-)" onclick={() => fly(zoom(1 / 1.6))}><MinusIcon class="size-4" color={ink.muted} data-n="map-out" /></button>
			<button aria-label="See everything" title="See everything (0)" onclick={recenter}><ScanIcon class="size-4" color={ink.muted} data-n="map-all" /></button>
		</div>

		{#if hovered && hovered.ref !== selected}
			<div class="tip" style:left="{Math.min(pointer.x + 14, width - 270)}px" style:top="{Math.min(pointer.y + 16, height - 64)}px">
				<span class="tip-title">{nameOf(hovered)}</span>
				<span class="tip-sub">
					{KINDS[hovered.kind].one} · {groupById.get(hovered.group)?.title ?? groupTitle(hovered.group)}{hovered.at_ms ? ` · ${ago(hovered.at_ms)}` : ''}
				</span>
			</div>
		{/if}

		{#if panel}
			<MapDetails
				{found}
				{query}
				{selected}
				{details}
				{ago}
				{nameOf}
				onselect={(ref) => select(ref, true)}
				onback={() => (selected = null)}
				onclose={clear}
				onopen={open}
				onask={ask}
			/>
		{/if}
	</div>
</div>

<style>
	.map {
		background-image: radial-gradient(56rem 28rem at 40% -8rem, rgb(142 150 255 / 0.1), transparent 70%);
	}
	.stage {
		position: relative;
		flex: 1;
		height: 100%;
		min-height: 0;
		overflow: hidden;
		user-select: none;
	}
	canvas {
		position: absolute;
		inset: 0;
		cursor: grab;
	}
	.on-thing canvas {
		cursor: pointer;
	}
	.dragging canvas {
		cursor: grabbing;
	}
	.island {
		position: absolute;
		top: 0;
		left: 0;
		display: flex;
		align-items: baseline;
		justify-content: center;
		gap: 0.375rem;
		padding: 0.0625rem 0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		line-height: 1.5;
		white-space: nowrap;
		cursor: pointer;
	}
	.island.hub {
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
		font-weight: 600;
	}
	.island:hover,
	.island:focus-visible {
		background: var(--hb-surface-strong);
		outline: none;
	}
	.island.dim {
		opacity: 0.35;
	}
	.island .name {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.island .count {
		font-size: var(--hb-text-xs);
		font-weight: 400;
		color: var(--hb-text-3);
	}
	.thing {
		position: absolute;
		top: 0;
		left: 0;
		overflow: hidden;
		white-space: nowrap;
		text-align: center;
		font-size: 0.6875rem;
		font-weight: 500;
		line-height: 1.5;
		color: var(--hb-text-2);
		pointer-events: none;
	}
	.thing.dim {
		opacity: 0.3;
	}
	.working {
		position: absolute;
		width: 0;
		height: 0;
		pointer-events: none;
	}
	.working i {
		position: absolute;
		left: -0.5rem;
		top: -0.5rem;
		width: 1rem;
		height: 1rem;
		border-radius: 50%;
		border: 1.5px solid var(--hb-ok);
		box-sizing: border-box;
	}
	.working.dim {
		opacity: 0.3;
	}
	/* Around an icon, not across it. */
	.working.wide i {
		left: -1.0625rem;
		top: -1.0625rem;
		width: 2.125rem;
		height: 2.125rem;
	}
	.head {
		position: absolute;
		top: 1rem;
		left: 1.25rem;
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		width: 17rem;
		pointer-events: none;
	}
	.head > :global(*) {
		pointer-events: auto;
	}
	.title {
		pointer-events: none;
	}
	h1 {
		margin: 0;
		font-size: 1.125rem;
		font-weight: 600;
		letter-spacing: -0.015em;
		line-height: 1.4;
	}
	.title p {
		margin: 0;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		color: var(--hb-text-3);
	}
	.title a {
		color: var(--hb-text-2);
		pointer-events: auto;
	}
	.search {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		height: 2.125rem;
		padding: 0 0.625rem;
		border: 1px solid var(--hb-line);
		border-radius: 0.5625rem;
		background: var(--hb-menu);
	}
	.field {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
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
	.search input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-sm);
		user-select: text;
	}
	.clear {
		display: grid;
		place-items: center;
		width: 1.25rem;
		height: 1.25rem;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
	.clear:hover {
		background: var(--hb-surface-hover);
	}
	.kinds {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem;
	}
	.kinds button {
		padding: 0.1875rem 0.5rem;
		border: 1px solid var(--hb-line);
		border-radius: 999px;
		background: var(--hb-panel);
		color: var(--hb-text-2);
		font: inherit;
		font-size: var(--hb-text-xs);
		line-height: 1.4;
		cursor: pointer;
		transition: background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.kinds button:hover {
		background: var(--hb-menu);
		color: var(--hb-text);
	}
	.kinds button.on {
		border-color: var(--hb-accent-line);
		color: var(--hb-text);
	}
	.kinds span {
		color: var(--hb-text-3);
	}
	.legend {
		position: absolute;
		left: 1.25rem;
		bottom: 1rem;
		display: flex;
		align-items: center;
		gap: 0.3125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		pointer-events: none;
	}
	.legend i {
		width: 0.4375rem;
		height: 0.4375rem;
		border-radius: 50%;
		background: var(--hb-text);
	}
	.legend i:last-of-type {
		margin-right: 0.25rem;
	}
	.zoom {
		position: absolute;
		bottom: 1rem;
		display: flex;
		border: 1px solid var(--hb-line);
		border-radius: 0.5625rem;
		background: var(--hb-panel);
		overflow: hidden;
	}
	.zoom button {
		display: grid;
		place-items: center;
		width: 2rem;
		height: 2rem;
		padding: 0;
		border: 0;
		background: none;
		cursor: pointer;
	}
	.zoom button:hover {
		background: var(--hb-surface-hover);
	}
	.tip {
		position: absolute;
		display: flex;
		flex-direction: column;
		max-width: 16rem;
		padding: 0.375rem 0.625rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-sm);
		background: var(--hb-menu);
		box-shadow: 0 0.5rem 1.5rem rgb(0 0 0 / 0.4);
		pointer-events: none;
	}
	.tip-title {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--hb-text-sm);
		font-weight: 500;
	}
	.tip-sub {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
