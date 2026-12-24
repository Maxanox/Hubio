<script lang="ts">
	import { agenda } from '#lib/agenda.svelte.js';
	// Pulse : le centre vivant de la barre du haut (docs/pulse.md).
	//
	// Au repos, la recherche. Quand quelque chose se passe, la même pastille
	// change de forme en trois temps (règles « OS vivant », mouvement-os-vivant) :
	//   1. l'ancien contenu sort vite (160 ms) ;
	//   2. la forme change (360 ms ; léger dépassement en grandissant, jamais
	//      en rétrécissant) ;
	//   3. le nouveau entre quand la forme est presque là, élément par élément.
	// Tout est transition CSS (largeur, hauteur, opacité, transform, couleurs,
	// ombre) : ce que Servo sait jouer, sans backdrop-filter ni WAAPI.
	//
	// Rien ne bouge sous le pointeur : la vue dépliée s'ouvre après 600 ms de
	// repos hors d'un bouton (un trait se remplit) ou au clic.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { onDestroy, tick, untrack } from 'svelte';
	import { page } from '$app/state';
	import SiteMark from '#lib/components/hub/SiteMark.svelte';
	import { covered, OverApp } from '#lib/over-app.svelte.js';
	import { windows } from '#lib/floating.svelte.js';
	import { core, type PulseAction, type PulseEntry, type PulsePart } from '#lib';
	import { pulse, type Center } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { shortcutKey } from '#lib/shortcuts.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import PulseIcon from './PulseIcon.svelte';
	import Counter from '../Counter.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import ProofMark from '../hub/ProofMark.svelte';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import SkipForwardIcon from '@lucide/svelte/icons/skip-forward';
	import SkipBackIcon from '@lucide/svelte/icons/skip-back';
	import SquareIcon from '@lucide/svelte/icons/square';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import ShieldIcon from '@lucide/svelte/icons/shield';
	import IdCardIcon from '@lucide/svelte/icons/id-card';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import PinIcon from '@lucide/svelte/icons/pin';

	// Plusieurs SVG identiques à l'écran : chacun son data-n (Servo n'en
	// dessine parfois qu'un).
	let number = 0;
	const next = () => number++;
	const CONTROLS = {
		play: PlayIcon,
		pause: PauseIcon,
		next: SkipForwardIcon,
		previous: SkipBackIcon,
		stop: SquareIcon,
		open: ExternalLinkIcon
	} as Record<string, typeof PlayIcon>;

	/** Largeur de la recherche au repos, de la vue dépliée (px). */
	// Au repos, la pastille prend la place de Pulse dans la barre (300 px,
	// moins sur un petit écran).
	let place = $state(300);
	const PANEL = 460;
	const TOP = 30;

	// ------------------------------------------------------------ Couches
	// Le contenu de la pastille : la couche courante suit l'état ; celles
	// qui partent gardent ce qu'elles montraient le temps de sortir.
	interface Layer {
		id: number;
		key: string;
		snap: Center | null;
		leaving: boolean;
	}
	let n = 0;
	const keyOf = (c: Center) => (c.view === 'entry' ? c.entry.key : c.view);
	let layers: Layer[] = $state([{ id: n, key: keyOf(pulse.center), snap: null, leaving: false }]);
	const current = $derived(layers[layers.length - 1]);
	const elements = new Map<number, HTMLElement>();

	let width = $state(300);
	let height = $state(TOP);
	let shrinks = $state(false);
	let pill: HTMLElement | undefined = $state();

	// Ce que montrait la couche courante (pour la figer quand elle part).
	// En `pre` : la couche qui part reçoit son instantané avant que le
	// gabarit ne la redessine avec le nouveau centre (sinon ses nœuds sont
	// recréés et elle ne s'efface pas, elle disparaît d'un coup).
	let previous: Center = $state.snapshot(pulse.center) as Center;
	$effect.pre(() => {
		const c = pulse.center;
		const key = keyOf(c);
		untrack(() => {
			const before = layers[layers.length - 1];
			if (key !== before.key) {
				// 1. L'ancien sort (il garde ce qu'il montrait).
				const leavingLayer = { ...before, snap: previous, leaving: true };
				layers = [...layers.slice(0, -1), leavingLayer, { id: ++n, key, snap: null, leaving: false }];
				schedule(() => (layers = layers.filter((x) => x.id !== leavingLayer.id)), 220);
			}
		});
		previous = $state.snapshot(c) as Center;
	});

	/** 2. La forme suit le contenu de la couche courante. */
	async function measure() {
		await tick();
		const el = elements.get(current.id);
		if (!el) return;
		const c = pulse.center;
		const panel = c.view === 'open' || c.view === 'site';
		const w = c.view === 'rest' ? place : panel ? PANEL : Math.ceil(el.offsetWidth) + 2;
		const h = panel ? Math.ceil(el.offsetHeight) + 2 : TOP;
		shrinks = w < width || h < height;
		width = w;
		height = h;
	}
	$effect(() => {
		void pulse.center;
		void pulse.view;
		void pulse.results;
		void now;
		void place;
		void current.id;
		measure();
	});

	/** 3. Le nouveau entre, élément par élément, quand la forme est presque là. */
	function entry(node: HTMLElement, id: number) {
		elements.set(id, node);
		const first = id === 0;
		const list = node.classList.contains('list');
		const reduced = document.documentElement.classList.contains('hb-reduce-motion');
		if (!first) {
			node.classList.add('pre');
			[...node.children].forEach((child, i) => {
				if (!reduced) (child as HTMLElement).style.transitionDelay = `${(list ? 40 : 110) + i * (list ? 45 : 28)}ms`;
			});
			void node.offsetWidth;
			requestAnimationFrame(() => node.classList.remove('pre'));
		}
		// La vue dépliée suit sa hauteur (une ligne arrive, une autre part).
		const watcher = list ? new ResizeObserver(() => measure()) : null;
		watcher?.observe(node);
		return {
			destroy() {
				elements.delete(id);
				watcher?.disconnect();
			}
		};
	}

	/** Une ligne qui arrive dans la vue déjà ouverte : elle seule grandit. */
	function arrival(node: HTMLElement) {
		node.classList.add('fresh');
		void node.offsetWidth;
		requestAnimationFrame(() => node.classList.remove('fresh'));
	}

	/** Le trait qui compte le temps qui reste à un message : il part de ce
	 *  qui reste (un message revenu après une question n'a plus tout son
	 *  temps) et repart à chaque mise à jour sur place. */
	function countdown(node: HTMLElement, t: { end: number; total: number }) {
		function arm({ end, total }: { end: number; total: number }) {
			const remaining = Math.max(0, end - Date.now());
			node.style.transition = 'none';
			node.style.transform = `scaleX(${Math.min(1, remaining / Math.max(1, total))})`;
			void node.offsetWidth;
			requestAnimationFrame(() => {
				node.style.transition = `transform ${remaining}ms linear`;
				node.style.transform = 'scaleX(0)';
			});
		}
		arm(t);
		return { update: arm };
	}

	// Une question qui arrive : un seul anneau, puis plus rien (pas de boucle).
	let ring = $state(0);
	let questionSeen = '';
	$effect(() => {
		const c = pulse.center;
		const q = c.view === 'entry' && c.entry.class === 'question' ? c.entry.key : '';
		if (q && q !== questionSeen) {
			ring = 1;
			schedule(() => (ring = 2), 380);
		}
		questionSeen = q;
	});

	// ---------------------------------------------------------- Le temps
	// Un compte à rebours se compte ici (l'app ne redonne pas chaque seconde).
	let now = $state(Date.now());
	const count = $derived((pulse.view?.live ?? []).some((e) => e.ends_at));
	$effect(() => {
		if (!count) return;
		const t = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(t);
	});
	// It rings when it ends, not at the next look.
	$effect(() => {
		const ends = (pulse.view?.live ?? []).map((e) => (e.kind === 'timer' && e.ends_at) || Infinity);
		const end = Math.min(...ends);
		if (end === Infinity) return;
		const t = setTimeout(() => pulse.read(), Math.max(0, end - Date.now()) + 50);
		return () => clearTimeout(t);
	});
	function remaining(end: number): string {
		const s = Math.max(0, Math.round((end - now) / 1000));
		const h = Math.floor(s / 3600);
		const m = Math.floor((s % 3600) / 60);
		const ss = String(s % 60).padStart(2, '0');
		return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${String(m).padStart(2, '0')}:${ss}`;
	}
	const time = (ms: number) => new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });

	// ---------------------------------------------------------- Ouvrir
	let hover: ReturnType<typeof setTimeout> | undefined;
	let restTimer: ReturnType<typeof setTimeout> | undefined;
	let exit: ReturnType<typeof setTimeout> | undefined;
	let looking = $state(false);
	let byHover = false;
	/** Unfolded over the app in front. */
	const over = new OverApp({ gives: () => closed() && over.pass() });

	async function open(hovered = false) {
		cancelPeek();
		if (pulse.open) return;
		byHover = hovered;
		pulse.open = true;
		await over.begin();
	}
	function close(bringBack = true) {
		if (closed()) over.end(bringBack);
	}
	/** Folds the view. False: it was not open. */
	function closed() {
		cancelPeek();
		if (!pulse.open) return false;
		pulse.open = false;
		pulse.siteCard = false;
		byHover = false;
		return true;
	}
	function cancelPeek() {
		clearTimeout(hover);
		clearTimeout(restTimer);
		hover = undefined;
		restTimer = undefined;
		looking = false;
	}
	function moves(e: MouseEvent) {
		clearTimeout(exit);
		if (pulse.open) return;
		const target = e.target as Element;
		if (target.closest('button') || target.closest('.stack')) {
			cancelPeek();
			anchor = null;
			return;
		}
		// 600 ms de repos (au repos aussi : la vue montre ce qui vient de se
		// passer, les threads au travail, Calm). Une vraie main tremble : seul
		// un déplacement de plus de 8 px remet le compte à zéro. Le trait part
		// après un premier temps immobile (120 ms), puis se remplit.
		if (anchor && Math.hypot(e.clientX - anchor[0], e.clientY - anchor[1]) <= 8 && (restTimer || hover)) return;
		anchor = [e.clientX, e.clientY];
		cancelPeek();
		restTimer = setTimeout(() => {
			looking = true;
			hover = setTimeout(() => open(true), 480);
		}, 120);
	}
	/** Où le pointeur s'est posé (pour ignorer les tremblements). */
	let anchor: [number, number] | null = null;
	function leaving() {
		anchor = null;
		cancelPeek();
		fanned = false;
		if (pulse.open && byHover) exit = schedule(() => close(), 250);
	}
	function onClick(e: MouseEvent) {
		if ((e.target as Element).closest('button')) return;
		if (pulse.center.view === 'rest' && pulse.site) {
			// The site's card grows from the site (docs/web.md).
			if (!pulse.site.card) return pulse.site.onclick();
			pulse.siteCard = true;
			return void open(false);
		}
		if (pulse.center.view === 'rest') return session.openModal('search');
		if (pulse.open) {
			// Opened by resting on the site: the click asks for its card.
			if (byHover && pulse.site?.card && !pulse.siteCard) {
				pulse.siteCard = true;
				byHover = false;
			}
			return;
		}
		open(false);
	}
	function hitButton(e: KeyboardEvent) {
		if (e.key === 'Escape' && pulse.open) close();
	}

	// Les minuteurs du composant, arrêtés s'il est démonté.
	const timers = new Set<ReturnType<typeof setTimeout>>();
	function schedule(f: () => void, ms: number) {
		const t = setTimeout(() => {
			timers.delete(t);
			f();
		}, ms);
		timers.add(t);
		return t;
	}
	onDestroy(() => {
		cancelPeek();
		timers.forEach(clearTimeout);
		if (pulse.open) close();
	});
	// The page of the card went away (closed, archived): the card closes.
	$effect(() => {
		if (pulse.open && pulse.siteCard && !pulse.site?.card) untrack(() => close(false));
	});
	// Another app came in front: the view does not stay cut behind it.
	const front = $derived(windows.list.find((w) => w.focused && !w.home)?.id ?? null);
	$effect(() => {
		void front;
		untrack(() => close());
	});
	// Changer de page (un raccourci, un lien d'ailleurs) ferme la vue.
	$effect(() => {
		void page.url.hash;
		untrack(() => pulse.open && close(false));
	});

	// ---------------------------------------------------------- Agir
	/** Les demandes en cours de réponse : un double clic n'en envoie qu'une. */
	const running = new Set<string>();
	/** Où montrer le résultat d'une ligne de la vue dépliée. */
	const resultKey = (e: PulseEntry) => (e.seq != null ? `ev:${e.seq}` : e.key);
	const message = (e: unknown) => String((e as Error)?.message ?? e).replace(/^Error: /, '');

	/** Le résultat d'une action, sur place dans la vue, ou dans la barre. */
	function show(text: string, ok: boolean, inList: boolean, entry?: PulseEntry, failure = false) {
		if (inList && entry) {
			// La ligne devient son résultat, sur place ; la vue reste ouverte.
			const k = resultKey(entry);
			pulse.results = { ...pulse.results, [k]: { text, ok, failure } };
			schedule(
				() => {
					const { [k]: _, ...r } = pulse.results;
					pulse.results = r;
				},
				ok ? 2600 : 3200
			);
		} else {
			pulse.say({
				key: 'local:result',
				class: 'message',
				rank: pulse.rank('message'),
				takes_bar: true,
				kind: 'result',
				source: { kind: 'hubio' },
				// Refuser n'est pas un échec : neutre ; un échec, en rouge.
				icon: failure ? 'alert' : ok ? 'check' : 'ask',
				tone: failure ? 'danger' : ok ? 'ok' : '',
				parts: [{ text: text }],
				duration_ms: ok ? 3000 : 5000
			});
		}
	}

	async function act(a: PulseAction, inList: boolean, entry?: PulseEntry) {
		// Répondre dans la vue dépliée la garde ouverte, même ouverte au survol.
		if (inList) {
			byHover = false;
			clearTimeout(exit);
		}
		const key = `${a.do}:${'request' in a ? a.request : 'task' in a ? a.task : 'item' in a ? a.item : ''}:${entry?.seq ?? entry?.key ?? ''}`;
		const unique = a.do === 'resolve' || a.do === 'undo_task' || a.do === 'home_undo' || a.do === 'local' || a.do === 'agenda';
		if (unique) {
			if (running.has(key)) return;
			running.add(key);
		}
		// Answered from the bar, without a stop: back to what was being typed.
		if (unique && !inList) OverApp.keyboardBack();
		try {
			switch (a.do) {
				case 'resolve': {
					try {
						await core.resolve(a.request, a.decision);
						const ok = a.decision !== 'deny';
						show(ok ? 'Allowed' : 'Denied: nothing was done', ok, inList, entry);
					} catch (e) {
						show(`Could not answer: ${message(e)}`, false, inList, entry, true);
					}
					session.refresh();
					return await pulse.read();
				}
				case 'undo_task':
				case 'home_undo': {
					try {
						if (a.do === 'home_undo') {
							await core.homeRespond('undo');
							if (entry) pulse.clear(entry.key);
							show('Undone', true, inList, entry);
						} else {
							const rows = await core.undoTask(a.task);
							await pulse.read();
							// Ce qui ne pouvait pas l'être reste à défaire : le cœur
							// garde alors Undo, et on dit pourquoi.
							const remaining = (pulse.view?.events ?? []).some(
								(e) => e.seq === entry?.seq && e.actions?.some((x) => x.do === 'undo_task')
							);
							if (entry) pulse.clear(entry.key);
							if (!rows.length) show('Nothing left to undo', false, inList, entry);
							else if (remaining) show(rows[0], false, inList, entry, true);
							else show('Undone', true, inList, entry);
						}
					} catch (e) {
						show(`Could not undo: ${message(e)}`, false, inList, entry, true);
					}
					return await pulse.read();
				}
				case 'local': {
					try {
						const done = await pulse.runLocal(a.id);
						if (entry) pulse.clear(entry.key);
						// « Fix it » shows its own result: it took the user there.
						if (done && a.label !== 'Undo') return;
						show(done ? 'Undone' : 'Nothing left to undo', done, inList, entry);
					} catch (e) {
						show(`Could not undo: ${message(e)}`, false, inList, entry, true);
					}
					return;
				}
				case 'agenda': {
					try {
						await agenda.mark(a.item, a.mark, a.minutes);
						if (a.mark === 'done') show('Done', true, inList, entry);
						else if (a.mark === 'snooze') show(`Back in ${a.minutes} minutes`, true, inList, entry);
					} catch (e) {
						show(`Could not change it: ${message(e)}`, false, inList, entry, true);
					}
					return await pulse.read();
				}
				case 'control':
					await core.pulseControl(a.app, a.control).catch(() => {});
					return await pulse.read();
				case 'open_thread':
					close(false);
					if (entry) pulse.clear(entry.key);
					return session.openThread(a.task);
				case 'open_chat':
					close(false);
					if (entry) pulse.clear(entry.key);
					return session.openConversationOf(a.task);
				case 'open_app':
					close(false);
					return goto(resolve('/app') + '?id=' + encodeURIComponent(a.app));
				case 'go':
					// Le résumé : ce qui est arrivé ensemble attend dans la vue dépliée.
					if (a.href === '#pulse-open') {
						pulse.clear('summary');
						return open(false);
					}
					// Seulement une page de l'OS (« #/store »), jamais une adresse.
					if (!/^#\/[a-z][a-z0-9/-]*$/.test(a.href)) return;
					close(false);
					return goto(resolve('/') + a.href.slice(2));
			}
		} finally {
			if (unique) running.delete(key);
		}
	}

	// ---------------------------------------------------------- Pile
	let fanned = $state(false);
	let hoverName = $state('');
	const stack = $derived(pulse.stack.slice(0, 3));
	const extraCount = $derived(Math.max(0, pulse.stack.length - 3));
	const OPACITY = [1, 0.55, 0.28];
	const nameOf = (e: PulseEntry) => {
		if (e.app_name) return e.app_name;
		const t = e.parts.map((p) => p.text).join('');
		return t.length > 48 ? t.slice(0, 47) + '…' : t;
	};
	function onStackClick(e: PulseEntry) {
		if (e.class === 'activity') {
			pulse.pin(e.key);
			fanned = false;
		} else open(false);
	}

	// ---------------------------------------------------------- Vue dépliée
	const live = $derived(pulse.view?.live ?? []);
	const questions = $derived(live.filter((e) => e.class === 'question'));
	const activities = $derived(live.filter((e) => e.class !== 'question'));
	const earlier = $derived([...(pulse.view?.events ?? [])].reverse().slice(0, 5));
	const calmUntil = $derived(pulse.view?.calm.until_ms ?? null);
	const calmText = $derived(
		!calmUntil ? 'Calm' : calmUntil > Date.now() + 86_400_000 ? 'Calm until you turn it off' : `Calm until ${time(calmUntil)}`
	);
	const atWork = $derived(pulse.view?.working.length ?? 0);

	const toneClass = (c: Center) =>
		c.view !== 'entry' ? '' : c.entry.class === 'question' ? 't-warn' : c.entry.tone === 'ok' ? 't-ok' : c.entry.tone === 'danger' ? 't-danger' : c.entry.tone === 'accent' ? 't-acc' : '';
</script>

<svelte:window onkeydown={hitButton} />

{#snippet pieces(parts: PulsePart[])}
	{#each parts as p, i (i)}<span class={p.data ? 'data-part' : 'phrase'}>{p.text}</span>{/each}
{/snippet}

{#snippet button(a: PulseAction, primary: boolean, inList: boolean, e?: PulseEntry)}
	{#if a.do === 'control'}
		{@const Icon = CONTROLS[a.control] ?? PlayIcon}
		<button class="mb" title={a.label} aria-label={a.label} onclick={() => act(a, inList, e)}>
			<Icon class="size-3.5" color={ink.muted} data-n="pc-{next()}" />
		</button>
	{:else}
		<button class={['b', primary && 'p', a.do === 'undo_task' || a.do === 'home_undo' || a.do === 'local' ? 'q' : '']} onclick={() => act(a, inList, e)}>{a.label}</button>
	{/if}
{/snippet}

{#snippet row(e: PulseEntry)}
	{#if e.open}
		{@const o = e.open}
		<button class="text link" onclick={() => act(o, true, e)}>{@render pieces(e.parts)}</button>
	{:else}
		<span class="text">{@render pieces(e.parts)}</span>
	{/if}
{/snippet}

{#snippet value(e: PulseEntry)}
	{#if e.ends_at}
		<span class="figures">{remaining(e.ends_at)}</span>{#if e.caption}<span class="phrase subtle">{e.caption.text}</span>{/if}
	{/if}
	{#if e.playing}
		<span class="wave"><i></i><i></i><i></i><i></i><i></i></span>
	{:else if e.playing === false}
		<span class="wave stop"><i></i><i></i><i></i><i></i><i></i></span>
	{/if}
	{#if e.step}
		<span class="mini"><i style:width="{Math.round((e.step[0] / e.step[1]) * 100)}%"></i></span>
	{:else if e.progress != null}
		<span class="mini"><i style:width="{Math.round(e.progress * 100)}%"></i></span>
		<span class="phrase subtle figures"><Counter value={Math.round(e.progress * 100)} /> %</span>
	{/if}
{/snippet}

{#snippet siteCard()}
	{@const w = pulse.site}
	{@const card = w?.card}
	{#if w && card}
		<div class="site-head">
			<SiteMark host={w.site} />
			<span class="site">{w.site}</span>
			<span class="subtle site-place">in {card.place}</span>
		</div>
		{#if w.title}<div class="site-title">{w.title}</div>{/if}
		<div class="it site-row">
			<ProofMark proven={w.proven} site={w.site} told />
		</div>
		{#if card.signIn !== 'unknown'}
			<div class="it site-row">
				<KeyRoundIcon class="size-3.5" color={ink.muted} data-n="pc-key-{next()}" />
				{#if card.signIn === 'kept'}
					<span><b>Kept page</b><span class="subtle">Its sign-in stays until you close it.</span></span>
				{:else if card.signIn === 'until_archived'}
					<span><b>Open page</b><span class="subtle">{card.archive ? `Its sign-in stays until you close it, or it is archived after ${card.archive} unused.` : 'Its sign-in stays until you close it.'}</span></span>
				{:else}
					<span><b>Open page</b><span class="subtle">Its sign-in is forgotten when the page closes or Hubio restarts (Settings › Web pages).</span></span>
				{/if}
			</div>
		{/if}
		<div class="it site-row">
			<ShieldIcon class="size-3.5" color={ink.muted} data-n="pc-shield-{next()}" />
			<span><b>Cannot see Hubio</b><span class="subtle">No files, no docs, no apps. Hubio reads what it shows only when you ask; it uses its title and address to name and group pages.</span></span>
		</div>
		<div class="site-url" title={card.url}>{card.url}</div>
		<div class="site-actions">
			<!-- The page stays hidden: the keyboard stays with the address field
			     (the field brings the page back on Enter or Escape). -->
			<button class="b" onclick={() => { close(false); card.edit(); }}>
				<PencilIcon class="size-3" color={ink.muted} data-n="pc-edit-{next()}" />Edit address
			</button>
			{#if card.fillForm}
				{@const fill = card.fillForm}
				<button class="b" onclick={() => { close(true); fill(); }}>
					<IdCardIcon class="size-3" color={ink.muted} data-n="pc-form-{next()}" />Fill the form
				</button>
			{/if}
			{#if card.toggleKeep}
				{@const toggle = card.toggleKeep}
				<button class="b" onclick={() => toggle()}>
					<PinIcon class="size-3" color={ink.muted} data-n="pc-pin-{next()}" />{card.kept ? 'Stop keeping' : 'Keep this page'}
				</button>
			{/if}
		</div>
	{/if}
{/snippet}

{#snippet content(c: Center, transient: boolean)}
	{#if c.view === 'rest' && pulse.site}
		{@const w = pulse.site}
		<SiteMark host={w.site} />
		<span class="site">{w.site}</span>
		{#if w.proven !== null}<span class="subtle"><ProofMark proven={w.proven} site={w.site} size="size-3" /></span>{/if}
		{#if w.proven === false}<span class="not-secure">Not secure</span>{/if}
		<span class="subtle large">{w.loading && !w.title ? 'Loading…' : w.title}</span>
	{:else if c.view === 'rest'}
		<span class="subtle"><SearchIcon class="size-3.5" color={ink.faint} data-n="ps-{next()}" /></span>
		<span class="subtle large">Search or ask Hubio</span>
		{#if shortcutKey('search')}<span class="hb-kbd rest-key">{shortcutKey('search')}</span>{/if}
	{:else if c.view === 'calm'}
		<span class="subtle"><MoonIcon class="size-3.5" color={ink.faint} data-n="pm-{next()}" /></span>
		<span class="subtle">{calmText}</span>
		{#if atWork}<span class="subtle">· {atWork} {atWork > 1 ? 'threads' : 'thread'} working</span>{/if}
	{:else if c.view === 'entry'}
		{@const e = c.entry}
		<PulseIcon icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
		<span class={['text', e.class === 'question' && 'asked']}>{@render pieces(e.parts)}</span>
		{@render value(e)}
		{#each e.actions ?? [] as a, i (i)}{@render button(a, e.class === 'question' && i === 0 && a.do === 'resolve', false, e)}{/each}
		{#if transient && c.transient && pulse.transient && pulse.transient.entry.key === e.key}<i class="time" use:countdown={{ end: pulse.transient.end, total: pulse.transient.total }}></i>{/if}
	{:else if c.view === 'site'}
		{@render siteCard()}
	{:else}
		<div class="ph">
			<span>Live now</span>
			<button class={['b', 'calm-button', pulse.isCalm && 'on']} onclick={() => pulse.calm(!pulse.isCalm)}>
				{#key pulse.isCalm}<MoonIcon class="size-3" color={pulse.isCalm ? ink.accent : ink.muted} data-n="pm-{next()}" />{/key}
				{pulse.isCalm ? `${calmText} · Turn off` : 'Calm'}
			</button>
		</div>
		{#each questions as e (e.key)}
			{@const r = pulse.results[e.key]}
			<div class={['it', r ? (r.ok ? 'okrow' : r.failure ? 'failrow' : '') : 'hl']} use:arrival>
				{#if r}
					<PulseIcon icon={r.failure ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.failure ? 'danger' : r.ok ? 'ok' : ''} />
					<span class="text">{r.text}</span>
				{:else}
					<PulseIcon icon={e.icon} tone={e.tone} />
					{@render row(e)}
					<span class="r">{#each e.actions ?? [] as a, i (i)}{@render button(a, i === 0 && a.do === 'resolve', true, e)}{/each}</span>
				{/if}
			</div>
		{/each}
		{#each Object.keys(pulse.results).filter((k) => !k.startsWith('ev:') && !questions.some((q) => q.key === k)) as k (k)}
			{@const r = pulse.results[k]}
			<div class={['it', r.ok ? 'okrow' : r.failure ? 'failrow' : '']}>
				<PulseIcon icon={r.failure ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.failure ? 'danger' : r.ok ? 'ok' : ''} />
				<span class="text">{r.text}</span>
			</div>
		{/each}
		{#each pulse.view?.working ?? [] as w (w.key)}
			<div class="it" use:arrival>
				<PulseIcon icon="thread" tone="accent" />
				<button class="text link" onclick={() => act(w.open, true)}>{@render pieces(w.parts)}</button>
				<span class="r">
					{#if w.waiting}waiting for you{:else if w.step}<Counter value={w.step[0]} /> of {w.step[1]} steps<span class="mini"><i style:width="{Math.round((w.step[0] / w.step[1]) * 100)}%"></i></span>{:else}working…{/if}
				</span>
			</div>
		{/each}
		{#each activities as e (e.key)}
			<div class={['it', 'is-live', pulse.pinned === e.key && 'chosen']} use:arrival>
				<PulseIcon icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
				<button class="text link" title="Show it in the bar" onclick={() => { pulse.pin(e.key); close(); }}>{@render pieces(e.parts)}</button>
				<span class="r">
					{@render value(e)}
					{#each e.actions ?? [] as a, i (i)}{@render button(a, false, true, e)}{/each}
				</span>
			</div>
		{/each}
		{#if !questions.length && !activities.length && !(pulse.view?.working.length)}
			<div class="it empty">Nothing is happening right now.</div>
		{/if}
		{#if earlier.length}
			<div class="sep"></div>
			<div class="ph sub"><span>Earlier</span></div>
			{#each earlier as e (e.seq)}
				{@const r = pulse.results[resultKey(e)]}
				{#if r}
					<div class={['it', r.ok ? 'okrow' : r.failure ? 'failrow' : '']}>
						<PulseIcon icon={r.failure ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.failure ? 'danger' : r.ok ? 'ok' : ''} />
						<span class="text">{r.text}</span>
					</div>
				{:else}
				<div class="it">
					<PulseIcon icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
					{@render row(e)}
					<span class="r">
						{time(e.at_ms ?? 0)}
						{#each (e.actions ?? []).filter((a) => a.do === 'undo_task' || a.do === 'home_undo') as a, i (i)}{@render button(a, false, true, e)}{/each}
					</span>
				</div>
				{/if}
			{/each}
		{/if}
		<button class="it search" onclick={() => { close(false); session.openModal('search'); }}>
			<SearchIcon class="size-3.5" color={ink.faint} data-n="ps-{next()}" />
			<span class="subtle">Search or ask Hubio…</span>
			{#if shortcutKey('search')}<span class="r"><span class="hb-kbd">{shortcutKey('search')}</span></span>{/if}
		</button>
	{/if}
{/snippet}

<div class="slot" bind:clientWidth={place}>
	<div class={['scrim', pulse.open && 'on', covered() && 'clear']} role="presentation" onclick={() => close()}></div>
	<div class="line" role="presentation" onmousemove={moves} onmouseleave={leaving} onmouseenter={() => clearTimeout(exit)}>
	<div
		bind:this={pill}
		{@attach over.place}
		class={[
			'pulse',
			pulse.center.view !== 'rest' && pulse.center.view !== 'calm' && 'live',
			shrinks && 'shrink',
			(pulse.center.view === 'open' || pulse.center.view === 'site') && 'big',
			pulse.isCalm && pulse.center.view === 'calm' && 'calm',
			toneClass(pulse.center),
			looking && 'peeking',
			ring === 1 && 'ping',
			ring === 2 && 'ping2'
		]}
		style:width="{width}px"
		style:height="{height}px"
		role="button"
		tabindex="0"
		aria-label={pulse.center.view === 'site'
			? `About ${pulse.site?.site ?? 'this site'}`
			: pulse.center.view === 'rest' && pulse.site
				? `${pulse.site.site}: about this site`
				: pulse.center.view === 'rest'
					? 'Search or ask Hubio'
					: 'Pulse: what is happening now'}
		onclick={onClick}
		onkeydown={(e) => {
			if ((e.key === 'Enter' || e.key === ' ') && e.target === pill) {
				e.preventDefault();
				onClick(e as unknown as MouseEvent);
			}
		}}
	>
		{#each layers as c (c.id)}
			<div class={['layer', c.leaving && 'out', ['open', 'site'].includes((c.snap ?? pulse.center).view) && 'list']} use:entry={c.id}>
				{@render content(c.id === current.id ? pulse.center : (c.snap as Center), c.id === current.id)}
			</div>
		{/each}
		<span class="ring-gauge"></span>
		<i class="peek"></i>
	</div>
	<div
		class={['stack', fanned && 'fan']}
		style:width="{stack.length ? (fanned ? 30 + (stack.length - 1) * 34 : 30 + (stack.length - 1) * 12) : 0}px"
		role="presentation"
		onmouseenter={() => (fanned = true)}
		onmouseleave={() => {
			fanned = false;
			hoverName = '';
		}}
		onfocusin={() => (fanned = true)}
		onfocusout={() => {
			fanned = false;
			hoverName = '';
		}}
	>
		{#each stack as e, i (e.key)}
			<button
				class={['dot', e.class === 'question' && 'q']}
				style:left="{i * (fanned ? 34 : 12)}px"
				style:z-index={10 - i}
				style:opacity={fanned ? 1 : OPACITY[i]}
				style:transform={fanned ? 'none' : `scale(${1 - i * 0.1})`}
				aria-label={nameOf(e)}
				title={nameOf(e)}
				onmouseenter={() => (hoverName = `${nameOf(e)}${e.class === 'activity' ? ' · click to show' : ' · click to open'}`)}
				onfocus={() => (hoverName = nameOf(e))}
				onclick={() => onStackClick(e)}
			>
				<PulseIcon icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
			</button>
		{/each}
		{#if extraCount}<span class={['plus', fanned && 'cache']}>+{extraCount}</span>{/if}
		<span class={['name', fanned && hoverName && 'on']}>{hoverName}</span>
	</div>
	</div>
</div>

<style>
	/* La place de Pulse dans la barre : fixe. Ce qui grandit déborde par-
	   dessus, sans pousser le reste de la barre. */
	.slot {
		position: relative;
		width: clamp(180px, 24vw, 300px);
		height: 2.5rem;
		z-index: 2;
	}
	.line {
		position: absolute;
		top: 5px;
		left: 50%;
		transform: translateX(-50%);
		display: flex;
		align-items: flex-start;
		gap: 6px;
	}
	/* La page s'assombrit derrière la vue dépliée. */
	.scrim {
		position: fixed;
		inset: 2.5rem 0 0 0;
		background: var(--hb-scrim);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--hb-motion-2) var(--hb-ease-out);
	}
	.scrim.clear {
		background: none;
	}
	.scrim.on {
		opacity: 1;
		pointer-events: auto;
	}
	/* The site at rest (a hub's Web tab): its domain, never the page's words first. */
	/* The site's card (a Web page): the site, then what it can and cannot do. */
	.site-head {
		display: flex;
		align-items: center;
		gap: 9px;
		padding: 2px 8px 4px;
	}
	.site-place {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.site-title {
		padding: 0 8px 6px 35px;
		color: var(--hb-text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.it.site-row {
		align-items: flex-start;
	}
	/* The icon beside the row's first line. */
	.site-row > :global(svg) {
		flex: none;
		margin-top: 2px;
	}
	.site-row > span {
		display: flex;
		flex-direction: column;
		gap: 1px;
		min-width: 0;
	}
	.site-row b {
		font-weight: 600;
	}
	.site-url {
		margin: 4px 8px 0;
		padding: 6px 8px;
		border-radius: 8px;
		background: var(--hb-surface-hover);
		color: var(--hb-text-3);
		font-family: var(--hb-font-mono);
		font-size: var(--hb-text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.site-actions {
		display: flex;
		gap: 6px;
		padding: 8px 8px 2px;
	}
	.site {
		flex: none;
		color: var(--hb-text);
		font-weight: 600;
		white-space: nowrap;
	}
	.pulse {
		--grow: cubic-bezier(0.3, 1.18, 0.5, 1);
		position: relative;
		flex: none;
		border-radius: 15px;
		background: var(--hb-surface);
		border: 1px solid var(--hb-line);
		overflow: hidden;
		cursor: pointer;
		color: var(--hb-text);
		font-size: var(--hb-text-sm);
		transition:
			width var(--hb-motion-2) var(--grow),
			height var(--hb-motion-2) var(--grow),
			border-radius var(--hb-motion-2) var(--hb-ease-out),
			background-color var(--hb-motion-2) var(--hb-ease-out),
			border-color var(--hb-motion-2) var(--hb-ease-out),
			box-shadow var(--hb-motion-2) var(--hb-ease-out);
	}
	/* Rétrécir ou se fermer : jamais de dépassement. */
	.pulse.shrink {
		--grow: var(--hb-ease-out);
	}
	.pulse.live {
		background: var(--hb-menu);
		border-color: var(--hb-line-strong);
		box-shadow: 0 6px 20px var(--hb-shadow);
	}
	.pulse.t-warn {
		border-color: var(--hb-warn-line);
	}
	.pulse.t-ok {
		border-color: var(--hb-ok-line);
	}
	.pulse.t-acc {
		border-color: var(--hb-accent-line);
	}
	.pulse.t-danger {
		border-color: var(--hb-danger-line);
	}
	.pulse.big {
		border-radius: 20px;
		box-shadow: 0 24px 60px var(--hb-shadow);
		cursor: default;
	}
	.pulse.calm {
		box-shadow: none;
	}
	/* Un anneau quand une question arrive, une fois. */
	.ring-gauge {
		position: absolute;
		inset: -1px;
		border-radius: inherit;
		pointer-events: none;
		opacity: 0;
		box-shadow: 0 0 0 0 var(--hb-warn-line);
	}
	.pulse.ping .ring-gauge {
		opacity: 1;
	}
	.pulse.ping2 .ring-gauge {
		opacity: 0;
		box-shadow: 0 0 0 9px transparent;
		transition:
			box-shadow 700ms var(--hb-ease-out),
			opacity 700ms var(--hb-ease-out);
	}
	/* Le trait qui se remplit pendant les 600 ms de repos avant de déplier. */
	.peek {
		position: absolute;
		left: 50%;
		bottom: 1px;
		width: 18px;
		height: 2px;
		margin-left: -9px;
		border-radius: 2px;
		background: var(--hb-text-3);
		opacity: 0;
		transform: scaleX(0.3);
		transition:
			opacity var(--hb-motion-1) var(--hb-ease-out),
			transform 600ms linear;
	}
	.pulse.peeking .peek {
		opacity: 0.8;
		transform: scaleX(1);
	}
	.layer {
		position: absolute;
		left: 0;
		top: 0;
		height: 28px;
		display: flex;
		align-items: center;
		gap: 9px;
		padding: 0 6px 0 10px;
		white-space: nowrap;
		max-width: clamp(26rem, 46vw, 40rem);
		box-sizing: border-box;
	}
	/* The buttons keep their room: the words give way. */
	.layer > .b,
	.layer > .mb {
		flex: none;
	}
	.layer > :global(*) {
		transition:
			opacity var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.layer:global(.pre) > :global(*) {
		opacity: 0;
		transform: translateY(7px);
	}
	.layer.out > :global(*) {
		opacity: 0;
		transform: translateY(-7px);
		transition-duration: var(--hb-motion-out);
		transition-delay: 0s !important;
	}
	.layer.list {
		max-width: none;
		width: 460px;
		height: auto;
		flex-direction: column;
		align-items: stretch;
		gap: 2px;
		padding: 10px;
		white-space: normal;
	}
	.text {
		display: inline-flex;
		align-items: baseline;
		min-width: 0;
		max-width: 22rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* A question is read from its start, and cut at its end only when the
	   screen has no more room: what it is about is never squeezed out. */
	.text.asked {
		display: block;
		flex: 0 1 auto;
		max-width: none;
	}
	.list .text {
		max-width: none;
		flex: 1;
	}
	/* Opened, it says it all, on two lines if it must. */
	.list .it.hl .text {
		display: block;
		white-space: normal;
		overflow-wrap: anywhere;
	}
	.asked .phrase,
	.it.hl .phrase {
		white-space: inherit;
	}
	/* Ce qui vient d'une source (titre d'un thread, d'une app, un nom de
	   fichier) : une donnée, pas une phrase de Hubio. */
	.data-part {
		font-weight: 500;
		color: var(--hb-text);
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.phrase {
		color: var(--hb-text-2);
		white-space: pre;
	}
	.subtle {
		color: var(--hb-text-3);
	}
	.large {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.figures {
		font-variant-numeric: tabular-nums;
		font-weight: 600;
	}
	.link {
		border: 0;
		padding: 0;
		background: none;
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}
	.b {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		height: 22px;
		padding: 0 9px;
		border-radius: 11px;
		border: 1px solid var(--hb-line-strong);
		background: none;
		color: var(--hb-text);
		font: inherit;
		font-size: var(--hb-text-xs);
		font-weight: 500;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			color var(--hb-motion-1) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.b:hover {
		background: var(--hb-surface-hover);
	}
	.b.p {
		background: var(--hb-text);
		color: var(--hb-on-light);
		border-color: transparent;
	}
	.b.q {
		border-color: transparent;
		color: var(--hb-text-2);
	}
	.b.calm-button {
		color: var(--hb-text-2);
	}
	.b.calm-button.on {
		background: var(--hb-accent-soft);
		color: var(--hb-accent);
		border-color: transparent;
	}
	.mb {
		display: inline-grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border-radius: 12px;
		border: 0;
		padding: 0;
		background: none;
		cursor: pointer;
		transition:
			background-color var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.mb:hover {
		background: var(--hb-surface-strong);
	}
	.mb:active {
		transform: scale(0.88);
	}
	.mini {
		display: inline-block;
		width: 46px;
		height: 4px;
		border-radius: 2px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.mini i {
		display: block;
		height: 100%;
		background: var(--hb-accent);
		transition: width var(--hb-motion-3) var(--hb-ease-out);
	}
	/* La musique : des barres qui bougent avec elle (une seule boucle). */
	.wave {
		display: inline-flex;
		gap: 2px;
		align-items: center;
		height: 12px;
	}
	.wave i {
		display: block;
		width: 2px;
		height: 4px;
		border-radius: 1px;
		background: var(--hb-ok);
		animation: pulse-wave 900ms ease-in-out infinite alternate;
	}
	.wave i:nth-child(2) {
		animation-delay: -300ms;
	}
	.wave i:nth-child(3) {
		animation-delay: -600ms;
	}
	.wave i:nth-child(4) {
		animation-delay: -150ms;
	}
	.wave i:nth-child(5) {
		animation-delay: -450ms;
	}
	.wave.stop i {
		animation: none;
		height: 3px;
	}
	:global(html.hb-reduce-motion) .wave i {
		animation: none;
	}
	@keyframes pulse-wave {
		from {
			height: 3px;
		}
		to {
			height: 12px;
		}
	}
	/* Le temps qui reste à un message : un trait qui s'efface. */
	.time {
		position: absolute;
		left: 12px;
		right: 12px;
		bottom: 1px;
		height: 1.5px;
		border-radius: 1px;
		background: currentColor;
		opacity: 0.3;
		transform-origin: left;
	}
	/* La vue dépliée. */
	.ph {
		display: flex;
		justify-content: space-between;
		align-items: center;
		padding: 2px 8px 8px;
		font-weight: 600;
	}
	.ph.sub {
		padding-bottom: 2px;
		font-weight: 400;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
	}
	.it {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 7px 10px;
		border-radius: 11px;
		transition:
			opacity var(--hb-motion-1) var(--hb-ease-out) 120ms,
			transform var(--hb-motion-1) var(--hb-ease-out) 120ms,
			background-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.it:global(.fresh) {
		opacity: 0;
		transform: translateY(6px);
	}
	.it.hl {
		background: var(--hb-warn-soft);
	}
	.it.okrow {
		background: var(--hb-ok-soft);
	}
	.it.failrow {
		background: var(--hb-danger-soft);
	}
	.it.is-live:hover {
		background: var(--hb-surface-hover);
	}
	.it.chosen {
		background: var(--hb-surface);
	}
	.it.empty {
		color: var(--hb-text-3);
	}
	.it .r {
		margin-left: auto;
		display: flex;
		gap: 6px;
		align-items: center;
		color: var(--hb-text-3);
		font-size: var(--hb-text-xs);
		white-space: nowrap;
	}
	.it.search {
		margin-top: 4px;
		border: 1px solid var(--hb-line);
		background: none;
		font: inherit;
		color: inherit;
		cursor: text;
		text-align: left;
	}
	.sep {
		height: 1px;
		background: var(--hb-line);
		margin: 6px 4px;
	}
	/* La pile : ce qui vit sans être au centre. */
	.stack {
		position: relative;
		flex: none;
		height: 30px;
		transition: width var(--hb-motion-2) cubic-bezier(0.3, 1.18, 0.5, 1);
	}
	.dot {
		position: absolute;
		top: 0;
		width: 30px;
		height: 30px;
		padding: 0;
		border-radius: 15px;
		background: var(--hb-menu);
		border: 1px solid var(--hb-line-strong);
		display: grid;
		place-items: center;
		cursor: pointer;
		transition:
			left var(--hb-motion-2) cubic-bezier(0.3, 1.18, 0.5, 1),
			opacity var(--hb-motion-2) var(--hb-ease-out),
			transform var(--hb-motion-2) var(--hb-ease-out),
			border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.dot.q {
		border-color: var(--hb-warn-line);
	}
	.fan .dot:hover {
		border-color: var(--hb-accent);
	}
	.plus {
		position: absolute;
		right: -4px;
		top: -5px;
		font-size: 10px;
		font-weight: 600;
		color: var(--hb-text-2);
		background: var(--hb-surface-strong);
		border-radius: 7px;
		padding: 0 4px;
		line-height: 14px;
		transition: opacity var(--hb-motion-1) var(--hb-ease-out);
	}
	.plus.cache {
		opacity: 0;
	}
	.name {
		position: absolute;
		top: 36px;
		left: 0;
		white-space: nowrap;
		font-size: var(--hb-text-xs);
		color: var(--hb-text);
		background: var(--hb-menu);
		border: 1px solid var(--hb-line-strong);
		border-radius: 8px;
		padding: 3px 8px;
		opacity: 0;
		transform: translateY(-3px);
		pointer-events: none;
		transition:
			opacity var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.name.on {
		opacity: 1;
		transform: none;
	}
	/* Au clavier, on voit où l'on est. */
	.b:focus-visible,
	.mb:focus-visible,
	.dot:focus-visible,
	.link:focus-visible,
	.pulse:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
	}
	/* Mouvement réduit (réglage de Hubio) : ni dépassement, ni glissement,
	   ni trait qui se remplit ; seulement de courts fondus. */
	:global(html.hb-reduce-motion) .pulse {
		--grow: linear;
	}
	:global(html.hb-reduce-motion) .layer:global(.pre) > :global(*),
	:global(html.hb-reduce-motion) .layer.out > :global(*),
	:global(html.hb-reduce-motion) .it:global(.fresh),
	:global(html.hb-reduce-motion) .name {
		transform: none;
	}
	:global(html.hb-reduce-motion) .peek,
	:global(html.hb-reduce-motion) .time,
	:global(html.hb-reduce-motion) .ring-gauge {
		display: none;
	}
	:global(html.hb-reduce-motion) .it,
	:global(html.hb-reduce-motion) .stack,
	:global(html.hb-reduce-motion) .dot {
		transition-duration: var(--hb-motion-1);
		transition-delay: 0s;
	}
	.not-secure {
		flex: none;
		color: var(--hb-danger);
		font-weight: 500;
	}
	/* A narrow bar has room for the words only. */
	@media (max-width: 960px) {
		.rest-key {
			display: none;
		}
	}
</style>

