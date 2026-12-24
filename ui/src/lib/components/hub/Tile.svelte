<script lang="ts" module>
	// The tiles the core makes of what a hub holds (board.rs): the next steps
	// of a list, a budget, the answers of a table, the date ahead, and the
	// widgets Hubio made. The other kinds are drawn by Block.svelte.
	import { n } from '#lib/svg-number.js';
	export const TILE_KINDS = ['steps', 'figures', 'states', 'trend', 'offers', 'next', 'card'];
</script>

<script lang="ts">
	import type { PendingRequest, Resolution } from '#lib';
	import { core } from '#lib/core.js';
	import { agenda } from '#lib/agenda.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { board, money, plainWords, type BoardStep, type BoardTile, type CardData, type FiguresData, type NextData, type OffersData, type PromiseData, type StatesData, type StepsData, type Tone, type TrendData } from '#lib/board.js';
	import { memberName, type Hub, type HubMember, type BlockSize, type NameOf } from '#lib/hubs.js';
	import { hubTheme, hubTint, hue, ink } from '#lib/palette.svelte.js';
	import ApprovalRow from './ApprovalRow.svelte';
	import FileIcon from '../files/FileIcon.svelte';
	import Widget from '../widget/Widget.svelte';
	import { art, artWidth, scene } from '../widget/art.js';
	import { blockLook } from '../widget/block-look.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import BellIcon from '@lucide/svelte/icons/bell';

	let {
		tile,
		hub,
		size,
		pending,
		agentName,
		onopen,
		onagenda,
		onresolve,
		onthread,
		onchanged
	}: {
		tile: BoardTile;
		hub: Hub;
		/** The room it was given, which may be more than it asked for. */
		size: BlockSize;
		pending: PendingRequest[];
		agentName: NameOf;
		onopen: (m: HubMember) => void;
		onagenda: () => void;
		onresolve: (request: number, decision: Resolution) => void;
		onthread: (task: number) => void;
		/** Something was ticked: what the tile says is to be read again. */
		onchanged: () => void;
	} = $props();

	const kind = $derived(tile.block.kind);
	const m = $derived(tile.block.member);
	const wide = $derived(size === 'wide' || size === 'large');
	const high = $derived(size === 'tall' || size === 'large');
	const steps = $derived(kind === 'steps' ? (tile.data as StepsData | null) : null);
	const figures = $derived(kind === 'figures' ? (tile.data as FiguresData | null) : null);
	const trend = $derived(kind === 'trend' ? (tile.data as TrendData | null) : null);
	const offers = $derived(kind === 'offers' ? (tile.data as OffersData | null) : null);
	const states = $derived(kind === 'states' ? (tile.data as StatesData | null) : null);
	const late = $derived(states?.states.filter((s) => s.tone === 'late') ?? []);
	const next = $derived(kind === 'next' ? (tile.data as NextData | null) : null);
	const card = $derived(kind === 'card' ? (tile.data as CardData | null) : null);
	const rgb = $derived(hubTint(hub.id).join(' '));
	/** The colour of the tile: what it is about, or coral when it is over. */
	const tone = $derived(
		(steps ? hue(0) : figures ? hue(figures.over ? 6 : 1) : states ? hue(late.length ? 6 : 2) : trend ? hue(3) : offers ? hue(5) : hubTint(hub.id)).join(' ')
	);
	/** The day ahead wears the hub's colour, whole, with a landscape. */
	const look = $derived(blockLook(hubTheme(hub.id)));
	const land = $derived.by(() => {
		const words = `${hub.name} ${next?.day?.title ?? ''}`;
		if (/trip|travel|voyage|holiday|vacance|beach|sea|mer\b|lisbon/i.test(words)) return 'waves';
		if (/move|moving|déménag|demenag|house|maison|home|city|office|studio/i.test(words)) return 'city';
		return 'hills';
	});
	/** What the day is, drawn, when the tile has the room. */
	const picture = $derived.by(() => {
		const words = `${hub.name} ${next?.day?.title ?? ''}`;
		const known: [RegExp, string][] = [
			[/wedding|mariage|birthday|anniversaire|baptism|bapt/i, 'cake'],
			[/noël|noel|christmas|gift|cadeau/i, 'gift'],
			[/mov(e|ing)|déménag|demenag|house|maison|flat|appart/i, 'house'],
			[/flight|vol\b|trip|travel|voyage|holiday|vacance/i, 'suitcase'],
			[/launch|lancement|release|demo/i, 'rocket'],
			[/exam|course|cours|thesis|book|livre|school/i, 'book'],
			[/race|marathon|run\b|training|course/i, 'shoe'],
			[/concert|show|festival|match|ticket/i, 'ticket']
		];
		return known.find(([re]) => re.test(words))?.[1] ?? 'calendar';
	});
	const lines = $derived(!!next && (next.then.length > 0 || next.marks.length > 0 || next.promises.length > 0));
	const dress = $derived.by(() => {
		if (kind !== 'next') return '';
		const t = look.tokens;
		return `; background: ${look.background}; --hb-text: ${t.text}; --hb-text-strong: ${t.text}; --hb-text-2: ${t.muted}; --hb-text-3: ${t.muted}; --hb-danger: ${t.danger}; --hb-surface-strong: ${t.track}; --ink: ${t.accent}; --track: ${t.track}`;
	});
	const name = $derived(m ? memberName(m, agentName) : card ? card.name : 'Coming up');

	const day = new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric', month: 'short' });
	const dayYear = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
	const short = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
	const hour = (ms: number) => new Date(ms).toTimeString().slice(0, 5);

	/** Lines that fit under the day. */
	const room = $derived(high ? 5 : 2);

	// ---- What a doc promises
	const vow = $derived(next?.day && 'path' in next.day ? next.day : null);
	const vows = $derived(next?.promises.slice(0, room) ?? []);
	let kept = $state.raw<Record<string, boolean>>({});
	// Once it is gone from here, it may come back: "Undo", or the doc says it again.
	$effect(() => {
		const here = [vow, ...(next?.promises ?? [])].map((p) => p?.id);
		if (Object.keys(kept).some((id) => !here.includes(id))) kept = Object.fromEntries(Object.entries(kept).filter(([id]) => here.includes(id)));
	});
	/** `hide`: done, or not worth it. `remind`: into the agenda, for that day.
	 *  It goes from here, and the bar can bring it back. */
	async function putAway(p: PromiseData, action: 'hide' | 'remind') {
		if (kept[p.id]) return;
		// The hub it belongs to: this tile may show another one by then.
		const at = hub.id;
		kept = { ...kept, [p.id]: true };
		const back = () => (kept = { ...kept, [p.id]: false });
		try {
			await board.putAway(at, p.id, action);
			agenda.say(
				`promise:${p.id}`,
				[{ text: p.title, data: true }, { text: action === 'hide' ? ' is done' : ` is in your agenda, ${short.format(p.at_ms)}` }],
				async () => {
					await board.act(at, 'show', p.id);
					back();
					if (action === 'remind') await agenda.read();
					onchanged();
				}
			);
			if (action === 'remind') void agenda.read();
			setTimeout(onchanged, action === 'hide' ? 700 : 0);
		} catch (e) {
			back();
			session.error = (e as Error).message;
		}
	}
	const openVow = (p: PromiseData) => onopen({ kind: 'doc', target: p.path });
	const docName = (path: string) => (path.split('/').pop() ?? path).replace(/\.md$/, '');

	const weeks = $derived(Math.floor((next?.day?.days ?? 0) / 7));

	// ---- Steps
	/** Ticked here, until the core says it too. */
	let ticked = $state.raw<Record<string, boolean>>({});
	const keyOf = (s: BoardStep) => `${s.nth} ${s.text}`;
	const shown = $derived((steps?.next ?? []).slice(0, high ? (wide ? 10 : 8) : steps && steps.next.length <= 5 ? 5 : 3));
	/** The steps by part, in the order of the list. */
	const parts = $derived.by(() => {
		const out: { name?: string; late?: boolean; by?: number; steps: BoardStep[] }[] = [];
		for (const s of shown) {
			const last = out.at(-1);
			if (last && last.name === s.part) last.steps.push(s);
			else out.push({ name: s.part, late: s.late, by: s.by_ms, steps: [s] });
		}
		return out;
	});
	async function tick(s: BoardStep) {
		if (!m) return;
		const done = !ticked[keyOf(s)];
		ticked = { ...ticked, [keyOf(s)]: done };
		try {
			await core.filesChange({ action: 'tick', path: m.target, nth: s.nth, text: s.text, done });
		} catch {
			// The list changed since: what it says now comes next.
			ticked = { ...ticked, [keyOf(s)]: !done };
		}
		setTimeout(onchanged, 700);
	}
	const share = $derived(steps ? steps.done / Math.max(1, steps.all) : 0);
	const round = 2 * Math.PI * 15;

	// ---- A figure day after day
	const number = new Intl.NumberFormat('en', { maximumFractionDigits: 1 });
	const measured = (x: number) => (/^[€$£¥]$/.test(trend?.unit ?? '') ? money(x, trend!.unit) : `${number.format(x)}${trend?.unit ? ` ${trend.unit}` : ''}`);
	/** The bars start under the lowest one when they are all alike (a weight). */
	const floor = $derived.by(() => {
		const all = trend?.points.map((p) => p.n) ?? [0];
		const [low, top] = [Math.min(...all), Math.max(...all)];
		return low > 0 && low > top * 0.6 ? low - (top - low || top) * 0.6 : Math.min(0, low);
	});
	const ceiling = $derived(Math.max(...(trend?.points.map((p) => p.n) ?? [1]), floor + 0.001));

	// ---- Figures
	const limit = $derived(figures?.limit ?? 0);
	const most = $derived(figures ? Math.max(limit, figures.planned ?? 0, figures.spent ?? 0, 1) : 1);
	const line = $derived.by(() => {
		const f = figures;
		if (!f) return { big: '', small: '' };
		const say = (n: number) => money(n, f.unit);
		if (f.over) {
			const planned = (f.spent ?? 0) <= limit;
			return { big: say(f.over), small: planned ? `planned over the ${say(limit)} budget` : `over the ${say(limit)} ${f.cap ? 'budget' : 'planned'}` };
		}
		if (f.spent && limit) return { big: say(limit - f.spent), small: `left of ${say(limit)}` };
		if (f.spent !== undefined && limit) return { big: say(limit), small: f.cap ? 'to spend, nothing spent yet' : 'planned, nothing spent yet' };
		return { big: say(f.planned ?? f.spent ?? 0), small: f.planned !== undefined ? 'planned' : 'spent' };
	});
	const partRows = $derived(high ? 6 : 3);
	/** The parts of the budget, side by side, each its colour; the small ones
	 *  that have no line of their own come together at the end. */
	const partHues = [0, 2, 4, 1, 5, 7];
	const slices = $derived.by(() => {
		const f = figures;
		if (!f) return [];
		const whole = f.planned ?? f.spent ?? 0;
		const out = f.parts.slice(0, partRows).map((p, i) => ({ n: p.planned ?? p.spent ?? 0, color: `rgb(${hue(partHues[i % 6]).join(' ')})` }));
		const rest = whole - out.reduce((n, s) => n + s.n, 0);
		return rest > whole / 200 ? [...out, { n: rest, color: 'var(--hb-text-3)' }] : out;
	});
	/** The same parts around a ring, when there is the room. */
	const around = 2 * Math.PI * 40;
	const arcs = $derived.by(() => {
		let at = 0;
		return slices.map((s) => {
			const arc = { from: (at / most) * around, long: Math.max(1, (s.n / most) * around - 2), color: s.color };
			at += s.n;
			return arc;
		});
	});
	const initials = (name: string) =>
		name.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0].toUpperCase()).join('');

	// ---- Prices side by side
	const dearest = $derived(offers ? Math.max(offers.limit ?? 0, ...offers.prices.map((o) => o.price)) : 1);
	const fits = $derived(offers?.limit ? offers.prices.filter((o) => o.price <= offers!.limit!).length : 0);

	// ---- States
	// Amber is for approvals only, and the user's accent may be the green of
	// “done”: what is still open wears hues of its own, so that “To do” and
	// “In progress” are told apart.
	const color: Record<Tone, string> = { good: 'var(--hb-ok)', waiting: '', late: 'var(--hb-danger)', bad: 'var(--hb-danger)', plain: 'var(--hb-text-3)' };
	const open = $derived(states?.states.filter((s) => s.tone === 'waiting') ?? []);
	const colorOf = (s: StatesData['states'][number]) => {
		const i = open.indexOf(s);
		return i < 0 ? color[s.tone] : `rgb(${hue([0, 5, 1][i % 3]).join(' ')})`;
	};
	/** Money on each line, or a count on each: never the two mixed. */
	const priced = $derived(states?.states.every((s) => s.amount != null) ?? false);
	/** What counts first: what is late, else what is still open. */
	const lead = $derived.by(() => {
		const of = late.length ? late : open;
		if (!of.length) return states?.states[0];
		const sum = (n: (s: (typeof of)[number]) => number) => of.reduce((t, s) => t + n(s), 0);
		return {
			name: of.length === 1 ? of[0].name : late.length ? 'Late' : 'still open',
			count: sum((s) => s.count),
			amount: of.every((s) => s.amount != null) ? sum((s) => s.amount ?? 0) : 0
		};
	});
</script>

<article class={['tile', kind, size]} style="--hub: {rgb}; --tone: {tone}{dress}" title={card ? `${card.name}, by Hubio. ${tile.why}` : tile.why}>
	{#if kind === 'next'}
		{#key look}
			{#if high || !lines}
			<svg class="land" width="100%" height="100%" viewBox="0 0 760 385" preserveAspectRatio="xMidYMax slice" data-n={n()}>{@html scene(land, look)}</svg>
			{/if}
		{/key}
	{:else if !card}
		<header>
			{#if m}
				<FileIcon entry={{ name: m.kind === 'doc' ? 'doc.md' : m.target, dir: false }} />
				<button class="name" onclick={() => m && onopen(m)} title="Open">{name}</button>
			{:else}
				<span class="name">{name}</span>
			{/if}
		</header>
	{/if}

	{#if steps}
		<div class="hero">
			<svg class="progress-ring" viewBox="0 0 36 36" data-n={n()}>
				<circle cx="18" cy="18" r="15" fill="none" stroke={ink.faint} stroke-opacity="0.25" stroke-width="4" />
				{#if share > 0}
					<circle cx="18" cy="18" r="15" fill="none" stroke="rgb({tone.replaceAll(' ', ', ')})" stroke-width="4" stroke-linecap="round"
						stroke-dasharray="{share * round} {round}" transform="rotate(-90 18 18)" />
				{/if}
			</svg>
			<span class="said">
				<span class="big">{steps.all - steps.done}</span>
				<span class="small">to go, {steps.done} of {steps.all} done</span>
			</span>
			{#if steps.late}<span class="chip bad">{steps.late} late</span>{/if}
		</div>
		<div class={['parts', wide && high && 'two']}>
			{#each parts as p, i (i)}
				<div class="part">
					{#if p.name}
						<p class="part-name">
							<span class="ellipsis">{p.name}</span>
							{#if p.by}<span class={['by', p.late && 'late']}>{p.late ? 'was due' : 'by'} {short.format(p.by)}</span>{/if}
						</p>
					{/if}
					{#each p.steps as s (keyOf(s))}
						<button class={['step', ticked[keyOf(s)] && 'done']} onclick={() => tick(s)} title={ticked[keyOf(s)] ? 'Not done' : 'Done'}>
							<span class="box">{#if ticked[keyOf(s)]}<CheckIcon class="size-3" color={ink.onLight} strokeWidth={3} data-n={n()} />{/if}</span>
							<span class="words">{plainWords(s.text)}</span>
						</button>
					{/each}
				</div>
			{/each}
		</div>
	{:else if figures}
		{#if high && arcs.length > 1}
			<div class="donut">
				<svg viewBox="0 0 100 100" data-n={n()}>
					{#each arcs as a, i (i)}
						<circle cx="50" cy="50" r="40" fill="none" stroke={a.color.startsWith('var') ? ink.faint : a.color} stroke-width="11"
							stroke-dasharray="{a.long} {around}" stroke-dashoffset={-a.from} transform="rotate(-90 50 50)" />
					{/each}
				</svg>
				<span class="middle">
					<span class={['big', figures.over && 'bad']}>{line.big}</span>
					<span class="small">{line.small}</span>
				</span>
			</div>
		{:else}
		<div class="hero">
			<span class="said">
				<span class={['big', figures.over && 'bad']}>{line.big}</span>
				<span class="small">{line.small}</span>
			</span>
		</div>
		{/if}
		{#if limit && !(high && arcs.length > 1)}
			<div class="bar" title="{money(figures.spent ?? 0, figures.unit)} spent">
				{#each slices as s, i (i)}<span class="slice" style:width="{(s.n / most) * 100}%" style:background={s.color}></span>{/each}
				{#if most > limit}<span class="mark" style:left="{(limit / most) * 100}%"></span>{/if}
			</div>
			{#if figures.planned !== undefined && figures.spent}
				<div class="bar thin" title="Spent">
					<span class={['spent', figures.spent > limit && 'bad']} style:width="{(figures.spent / most) * 100}%"></span>
				</div>
			{/if}
		{/if}
		<ul class="lines">
			{#each figures.parts.slice(0, partRows) as p, i (i)}
				<li>
					<span class="dot" style:background={slices[i]?.color}></span>
					<span class="ellipsis">{p.label}</span>
					<span class="num">{money(p.planned ?? p.spent ?? 0, figures.unit)}</span>
				</li>
			{/each}
		</ul>
	{:else if trend}
		<div class="hero">
			<span class="said">
				<span class="big">{measured(trend.last)}</span>
				<span class="small">{trend.unit ? trend.about : `${trend.about},`} {trend.on}</span>
			</span>
			{#if trend.change}<span class="chip how">{trend.change > 0 ? '+' : '−'}{measured(Math.abs(trend.change))} since {trend.since}</span>{/if}
		</div>
		<div class="days-bars">
			{#each trend.points as p, i (i)}
				<span class={['day-bar', i === trend.points.length - 1 && 'last']} title="{p.at}: {measured(p.n)}">
					{#if trend.points.length <= (wide ? 14 : 7)}<span class="n">{number.format(p.n)}</span>{/if}
					<i style:height="{(Math.max(0.04, (p.n - floor) / (ceiling - floor)) * 100).toFixed(1)}%"></i>
				</span>
			{/each}
		</div>
		<p class="ends small"><span>{trend.since}</span><span>{trend.on}</span></p>
	{:else if offers}
		<div class="hero">
			<span class="said">
				{#if offers.limit}
					<span class="big">{fits}<span class="of">/{offers.prices.length}</span></span>
					<span class="small">within {money(offers.limit, offers.unit)}</span>
				{:else}
					<span class="big">{money(offers.prices[0].price, offers.unit)}</span>
					<span class="small">the lowest, {offers.prices[0].name}</span>
				{/if}
			</span>
		</div>
		<ul class="offers">
			{#each offers.prices.slice(0, high ? 8 : 3) as o, i (i)}
				{@const over = !!offers.limit && o.price > offers.limit}
				<li class={[over && 'over', i === 0 && 'low']}>
					<span class="row"><span class="ellipsis">{o.name}</span>{#if o.also}<span class="also">{o.also}</span>{/if}<span class="num">{money(o.price, offers.unit)}</span></span>
					<span class="bar">
						<i style:width="{(o.price / dearest) * 100}%"></i>
						{#if offers.limit && offers.limit < dearest}<span class="mark" style:left="{(offers.limit / dearest) * 100}%"></span>{/if}
					</span>
				</li>
			{/each}
		</ul>
	{:else if states}
		<div class="hero">
			{#if lead}
				<span class="said">
					{#if lead.amount}
						<span class="big">{money(lead.amount, states.unit ?? '')}</span>
						<span class="small">{lead.name}, {lead.count} of {states.all}</span>
					{:else}
						<span class="big">{lead.count}<span class="of">/{states.all}</span></span>
						<span class="small">{lead.name}</span>
					{/if}
				</span>
			{/if}
		</div>
		<div class="bar split">
			{#each states.states as s (s.name)}<span style:flex-grow={s.count} style:background={colorOf(s)}></span>{/each}
		</div>
		<ul class="answers">
			{#each states.states.slice(0, high ? 6 : 3) as s (s.name)}
				<li>
					<span class="dot" style:background={colorOf(s)}></span>
					<span class="what">{s.name}</span>
					<span class="faces">
						{#each s.who.slice(0, wide ? 5 : 3) as w (w)}<span class="face" title={w} style:color={colorOf(s)}><i style:background={colorOf(s)}></i><b>{initials(w)}</b></span>{/each}
					</span>
					<span class="who ellipsis">{s.who.join(', ')}{s.count > s.who.length ? '…' : ''}</span>
					<span class="num">{priced ? money(s.amount ?? 0, states.unit ?? '') : s.count}</span>
				</li>
			{/each}
		</ul>
	{:else if next}
		{#if next.day}
			{@const days = next.day.days}
			<button class="count" onclick={() => (vow ? openVow(vow) : onagenda())} title={vow ? 'Open the doc that says it' : 'Open the agenda'}>
				<span class="days">{days === 0 ? 'Today' : days === 1 ? 'Tomorrow' : Math.abs(days)}</span>
				{#if days > 1 || days < 0}<span class="unit">{Math.abs(days) === 1 ? 'day' : 'days'}{days < 0 ? ' late' : ''}</span>{/if}
			</button>
			<div class="event">
				<span class="title ellipsis">{next.day.title}</span>
				<span class="small">{dayYear.format(next.day.at_ms)}{next.day.all_day ? '' : `, ${hour(next.day.at_ms)}`}</span>
			</div>
			{#if vow}
				<div class="vow">
					<button class="hb-btn" onclick={() => putAway(vow, 'remind')}><BellIcon class="size-3.5" color={look.tokens.text} data-n={n()} /> Remind me</button>
					<button class="hb-btn quiet" onclick={() => putAway(vow, 'hide')}>Done</button>
					<button class="from ellipsis" title="Open" onclick={() => openVow(vow)}>{docName(vow.path)}</button>
				</div>
			{/if}
		{:else}
			<div class="event"><span class="title">Late</span></div>
		{/if}
		{#if next.day && (high || (wide && !lines))}
			<svg class={['picture', !high && 'aside']} viewBox="0 0 {artWidth(picture)} 100" data-n={n()}>{@html art(picture, undefined, look.bright ? look.tokens.text : undefined)}</svg>
		{/if}
		{#if lines}
			<ul class="then">
				{#each vows as p (p.id)}
					<li class={['promise', kept[p.id] && 'done']}>
						<button class="box" title="Done" aria-label="Done" onclick={() => putAway(p, 'hide')}>{#if kept[p.id]}<CheckIcon class="size-2.5" color={look.tokens.text} strokeWidth={3} data-n={n()} />{/if}</button>
						<button class="words ellipsis" title="From {docName(p.path)}" onclick={() => openVow(p)}>{p.title}</button>
						<button class="bell" title="Remind me that day" aria-label="Remind me that day" onclick={() => putAway(p, 'remind')}><BellIcon class="size-3" color={look.tokens.accent} data-n={n()} /></button>
						<span class={['num', p.days < 0 && 'bad']}>by {short.format(p.at_ms)}</span>
					</li>
				{/each}
				{#each next.then.slice(0, Math.max(0, room - vows.length)) as d (d.id)}
					<li>
						<CalendarIcon class="size-3" color={d.days < 0 ? look.tokens.danger : look.tokens.accent} data-n={n()} />
						<span class="ellipsis">{d.title}</span>
						<span class={['num', d.days < 0 && 'bad']}>{day.format(d.at_ms)}</span>
					</li>
				{/each}
				{#each next.marks.slice(0, Math.max(0, room - vows.length - next.then.length)) as k (k.name)}
					<li>
						<span class="count-left">{k.left}</span>
						<span class="ellipsis">{k.name}</span>
						<span class="num">by {short.format(k.by_ms)}</span>
					</li>
				{/each}
			</ul>
		{:else if weeks > 3}
			<!-- What is left, a dot a week. -->
			<div class="weeks" title="{weeks} weeks">
				{#each { length: Math.min(weeks, 78) } as _, i (i)}<i class={[i % 4 === 0 && 'month']}></i>{/each}
				<span class="small">{weeks} weeks</span>
			</div>
		{/if}
	{:else if card}
		<div class="widget">
			<Widget card={card.card} label={card.name} size={size === 'large' ? 'L' : wide ? 'M' : 'S'} updated={null} app={null} onopen={() => {}} />
		</div>
	{/if}

	{#each pending as p (p.request)}
		<ApprovalRow request={p} {agentName} label="approval" inHub={hub.tasks.some((t) => t.id === p.task)} {onresolve} onopen={onthread} />
	{/each}
</article>

<style>
	.tile {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		height: 100%;
		min-width: 0;
		padding: 0.875rem 1rem 1rem;
		border-radius: var(--hb-radius-lg);
		background: var(--hb-panel);
		border: 1px solid var(--hb-line);
		overflow: hidden;
	}
	.tile.steps,
	.tile.figures,
	.tile.trend,
	.tile.offers,
	.tile.states {
		background: linear-gradient(rgb(var(--tone) / 0.13), rgb(var(--tone) / 0.13)), var(--hb-panel);
		border-color: transparent;
	}
	.tile.next {
		position: relative;
		border-color: transparent;
	}
	.tile.next > :global(:not(svg)) {
		position: relative;
	}
	.land {
		position: absolute;
		left: 0;
		top: 0;
	}
	.picture {
		flex: 1;
		align-self: center;
		width: 70%;
		min-height: 0;
		max-height: 11rem;
		margin: auto 0;
	}
	.tile.next > :global(.picture.aside) {
		position: absolute;
		top: 1rem;
		right: 1.25rem;
		width: 8rem;
		height: 8rem;
		margin: 0;
	}
	/* A widget goes to the edge: its ground is the tile's. */
	.tile.card {
		padding: 0;
		border-color: transparent;
	}
	header {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-height: 1.5rem;
	}
	.name {
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text-2);
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button.name {
		cursor: pointer;
	}
	button.name:hover {
		color: var(--hb-text);
	}
	.ellipsis {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.hero {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.progress-ring {
		flex: none;
		width: 3rem;
		height: 3rem;
	}
	.said {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.big {
		font-size: 1.75rem;
		font-weight: 650;
		line-height: 1.15;
		letter-spacing: -0.03em;
		color: var(--hb-text-strong);
		font-variant-numeric: tabular-nums;
	}
	.of {
		color: var(--hb-text-3);
	}
	.small {
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
	}
	.bad,
	.big.bad {
		color: var(--hb-danger);
	}
	.chip {
		flex: none;
		padding: 0.125rem 0.5rem;
		border-radius: 1rem;
		font-size: var(--hb-text-xs);
		font-weight: 550;
	}
	.chip.how {
		margin-left: auto;
		background: rgb(var(--tone) / 0.2);
	}
	.chip.bad {
		background: var(--hb-danger-soft);
	}
	/* Steps */
	.parts {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		min-height: 0;
	}
	.parts.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 0.75rem 1.25rem;
	}
	.part {
		min-width: 0;
	}
	.part-name {
		display: flex;
		gap: 0.5rem;
		margin: 0 0 0.125rem;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-3);
	}
	.part-name .ellipsis {
		flex: 1;
	}
	.by {
		flex: none;
	}
	.by.late {
		color: var(--hb-danger);
	}
	.step {
		display: flex;
		align-items: flex-start;
		gap: 0.625rem;
		width: calc(100% + 0.75rem);
		margin: 0 -0.375rem;
		padding: 0.25rem 0.375rem;
		border: 0;
		border-radius: var(--hb-radius-sm);
		background: none;
		font-family: inherit;
		font-size: var(--hb-text-sm);
		line-height: 1.4;
		color: var(--hb-text);
		text-align: left;
		cursor: pointer;
	}
	.step:hover {
		background: var(--hb-surface-hover);
	}
	.box {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 1rem;
		height: 1rem;
		margin-top: 0.0625rem;
		border-radius: 0.3rem;
		border: 1.5px solid var(--hb-text-3);
	}
	.step:hover .box {
		border-color: var(--hb-ok);
	}
	.step.done .box {
		background: var(--hb-ok);
		border-color: var(--hb-ok);
	}
	.step.done .words {
		color: var(--hb-text-3);
		text-decoration: line-through;
	}
	/* A figure day after day */
	.days-bars {
		flex: 1;
		min-height: 3.5rem;
		display: flex;
		align-items: stretch;
		gap: 0.375rem;
	}
	.day-bar {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: flex-end;
		gap: 0.25rem;
	}
	.day-bar i {
		width: 100%;
		max-width: 3.5rem;
		border-radius: 0.375rem;
		background: rgb(var(--tone) / 0.35);
	}
	.day-bar.last i {
		background: rgb(var(--tone));
	}
	.day-bar .n {
		font-size: 0.6875rem;
		color: var(--hb-text-3);
	}
	.day-bar.last .n {
		color: var(--hb-text);
	}
	.ends {
		display: flex;
		justify-content: space-between;
		margin-top: 0.375rem;
	}
	/* Prices side by side */
	ul.offers {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		gap: 0.5rem;
		overflow: hidden;
	}
	.offers li {
		display: flex;
		flex-direction: column;
		align-items: stretch;
		gap: 0.25rem;
		font-size: var(--hb-text-sm);
	}
	.offers .row {
		display: flex;
		gap: 0.5rem;
		align-items: baseline;
	}
	.offers .row .ellipsis {
		flex: 1;
	}
	.offers .also {
		color: var(--hb-text-3);
	}
	.offers .bar i {
		display: block;
		height: 100%;
		border-radius: 0.25rem;
		background: rgb(var(--tone) / 0.55);
	}
	.offers .low .bar i {
		background: rgb(var(--tone));
	}
	.offers .over .bar i {
		background: var(--hb-text-3);
	}
	.offers .over .row {
		color: var(--hb-text-3);
	}
	/* Figures and states */
	.bar {
		position: relative;
		flex: none;
		height: 0.5rem;
		border-radius: 0.25rem;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.figures .bar {
		display: flex;
		height: 0.75rem;
		border-radius: 0.375rem;
	}
	.figures .bar.thin {
		height: 0.25rem;
		margin-top: -0.375rem;
	}
	.slice {
		flex: none;
		border-right: 2px solid var(--hb-panel);
	}
	.bar .spent {
		border-radius: 0.25rem;
		background: var(--hb-text-2);
	}
	.bar .spent.bad {
		background: var(--hb-danger);
	}
	.bar .mark {
		position: absolute;
		top: 0;
		bottom: 0;
		width: 2px;
		background: var(--hb-danger);
	}
	.bar.split {
		display: flex;
		gap: 2px;
		background: none;
	}
	.bar.split span {
		flex-basis: 0;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		margin: 0;
		padding: 0;
		list-style: none;
		font-size: var(--hb-text-sm);
	}
	li {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		min-width: 0;
	}
	.lines .ellipsis {
		flex: 1.4;
	}
	.num {
		flex: none;
		min-width: 3.5rem;
		text-align: right;
		color: var(--hb-text-2);
		font-variant-numeric: tabular-nums;
	}
	.answers .num {
		min-width: 1rem;
	}
	.num.bad {
		color: var(--hb-danger);
	}
	.dot {
		flex: none;
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 50%;
	}
	.what {
		flex: none;
	}
	.faces {
		flex: none;
		display: flex;
		gap: 0.1875rem;
	}
	.face {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 1.375rem;
		height: 1.375rem;
		border-radius: 50%;
		overflow: hidden;
	}
	.face i {
		position: absolute;
		inset: 0;
		opacity: 0.2;
	}
	.face b {
		position: relative;
		font-size: 0.5625rem;
		font-weight: 650;
	}
	.who {
		flex: 1;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	/* Next */
	.count {
		display: flex;
		align-items: baseline;
		gap: 0.5rem;
		align-self: flex-start;
		padding: 0;
		border: 0;
		background: none;
		font-family: inherit;
		color: var(--hb-text-strong);
		cursor: pointer;
	}
	.days {
		font-size: 3rem;
		font-weight: 650;
		line-height: 1.1;
		letter-spacing: -0.04em;
		font-variant-numeric: tabular-nums;
	}
	.unit {
		font-size: var(--hb-text-md);
		color: var(--ink);
		font-weight: 550;
	}
	.event {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.event .title {
		font-size: var(--hb-text-md);
		font-weight: 600;
		color: var(--hb-text);
	}
	.then {
		margin-top: auto;
		padding-top: 0.625rem;
		border-top: 1px solid var(--track);
	}
	.promise button {
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.promise .words {
		flex: 1;
		min-width: 0;
		text-align: left;
	}
	.promise .words:hover,
	.vow .from:hover {
		text-decoration: underline;
	}
	.promise .box {
		display: grid;
		place-items: center;
		flex: none;
		width: 0.9375rem;
		height: 0.9375rem;
		border: 1px solid var(--hb-text-2);
		border-radius: 0.25rem;
		position: relative;
	}
	/* Easier to reach than it looks: up to the words and the next line. */
	.promise .box::after {
		content: '';
		position: absolute;
		inset: -0.375rem -0.5625rem -0.375rem -0.5rem;
	}
	.promise .bell {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.375rem;
		height: 1.25rem;
		border-radius: 0.375rem;
	}
	.promise .bell:hover,
	.promise .box:hover {
		background: var(--track);
	}
	.promise.done .words {
		text-decoration: line-through;
		opacity: 0.6;
	}
	.vow {
		display: flex;
		align-items: center;
		gap: 0.375rem;
		min-width: 0;
		margin-top: auto;
	}
	.vow :global(.hb-btn) {
		border-color: var(--track);
		background: var(--track);
	}
	.vow .from {
		min-width: 0;
		margin-left: auto;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--hb-text-xs);
		color: var(--hb-text-2);
		cursor: pointer;
	}
	.count-left {
		flex: none;
		min-width: 1.125rem;
		padding: 0 0.25rem;
		border-radius: 0.3rem;
		background: var(--track);
		font-size: var(--hb-text-xs);
		text-align: center;
		color: var(--ink);
	}
	.weeks {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
		margin-top: auto;
	}
	.weeks i {
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 50%;
		background: var(--track);
	}
	.weeks .month {
		background: var(--ink);
	}
	.weeks .small {
		margin-left: 0.25rem;
	}
	.donut {
		position: relative;
		align-self: center;
		width: 11rem;
		height: 11rem;
		margin: 0.25rem 0 0.5rem;
	}
	.donut svg {
		width: 100%;
		height: 100%;
	}
	.middle {
		position: absolute;
		inset: 0;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		padding: 0 2rem;
		text-align: center;
	}
	.middle .big {
		font-size: 1.375rem;
	}
	.then .ellipsis {
		flex: 1;
		color: var(--hb-text-2);
	}
	.widget {
		flex: 1;
		min-height: 0;
	}
</style>
