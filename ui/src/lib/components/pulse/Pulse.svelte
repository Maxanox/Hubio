<script lang="ts">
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
	import { core, shell, type PulseAction, type PulseEntry, type PulsePart } from '#lib';
	import { pulse, type Centre } from '#lib/pulse.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { touche } from '#lib/raccourcis.svelte.js';
	import { ink } from '#lib/palette.js';
	import PulseIcone from './PulseIcone.svelte';
	import Compteur from '../Compteur.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import LockIcon from '@lucide/svelte/icons/lock';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import SkipForwardIcon from '@lucide/svelte/icons/skip-forward';
	import SkipBackIcon from '@lucide/svelte/icons/skip-back';
	import SquareIcon from '@lucide/svelte/icons/square';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import ShieldIcon from '@lucide/svelte/icons/shield';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import PinIcon from '@lucide/svelte/icons/pin';

	// Plusieurs SVG identiques à l'écran : chacun son data-n (Servo n'en
	// dessine parfois qu'un).
	let numero = 0;
	const suivant = () => numero++;
	const CONTROLES = {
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
	const PANNEAU = 460;
	const HAUT = 30;

	// ------------------------------------------------------------ Couches
	// Le contenu de la pastille : la couche courante suit l'état ; celles
	// qui partent gardent ce qu'elles montraient le temps de sortir.
	interface Couche {
		id: number;
		cle: string;
		snap: Centre | null;
		sort: boolean;
	}
	let n = 0;
	const cleDe = (c: Centre) => (c.vue === 'entry' ? c.entry.key : c.vue);
	let couches: Couche[] = $state([{ id: n, cle: cleDe(pulse.centre), snap: null, sort: false }]);
	const courante = $derived(couches[couches.length - 1]);
	const elements = new Map<number, HTMLElement>();

	let largeur = $state(300);
	let hauteur = $state(HAUT);
	let retrecit = $state(false);
	let pilule: HTMLElement | undefined = $state();

	// Ce que montrait la couche courante (pour la figer quand elle part).
	// En `pre` : la couche qui part reçoit son instantané avant que le
	// gabarit ne la redessine avec le nouveau centre (sinon ses nœuds sont
	// recréés et elle ne s'efface pas, elle disparaît d'un coup).
	let precedent: Centre = $state.snapshot(pulse.centre) as Centre;
	$effect.pre(() => {
		const c = pulse.centre;
		const cle = cleDe(c);
		untrack(() => {
			const avant = couches[couches.length - 1];
			if (cle !== avant.cle) {
				// 1. L'ancien sort (il garde ce qu'il montrait).
				const partante = { ...avant, snap: precedent, sort: true };
				couches = [...couches.slice(0, -1), partante, { id: ++n, cle, snap: null, sort: false }];
				minuter(() => (couches = couches.filter((x) => x.id !== partante.id)), 220);
			}
		});
		precedent = $state.snapshot(c) as Centre;
	});

	/** 2. La forme suit le contenu de la couche courante. */
	async function mesurer() {
		await tick();
		const el = elements.get(courante.id);
		if (!el) return;
		const c = pulse.centre;
		const panel = c.vue === 'open' || c.vue === 'site';
		const w = c.vue === 'rest' ? place : panel ? PANNEAU : Math.min(560, Math.ceil(el.offsetWidth) + 2);
		const h = panel ? Math.ceil(el.offsetHeight) + 2 : HAUT;
		retrecit = w < largeur || h < hauteur;
		largeur = w;
		hauteur = h;
	}
	$effect(() => {
		void pulse.centre;
		void pulse.vue;
		void pulse.resultats;
		void maintenant;
		void place;
		void courante.id;
		mesurer();
	});

	/** 3. Le nouveau entre, élément par élément, quand la forme est presque là. */
	function entree(node: HTMLElement, id: number) {
		elements.set(id, node);
		const premier = id === 0;
		const liste = node.classList.contains('liste');
		const reduit = document.documentElement.classList.contains('hb-reduce-motion');
		if (!premier) {
			node.classList.add('pre');
			[...node.children].forEach((enfant, i) => {
				if (!reduit) (enfant as HTMLElement).style.transitionDelay = `${(liste ? 40 : 110) + i * (liste ? 45 : 28)}ms`;
			});
			void node.offsetWidth;
			requestAnimationFrame(() => node.classList.remove('pre'));
		}
		// La vue dépliée suit sa hauteur (une ligne arrive, une autre part).
		const suivi = liste ? new ResizeObserver(() => mesurer()) : null;
		suivi?.observe(node);
		return {
			destroy() {
				elements.delete(id);
				suivi?.disconnect();
			}
		};
	}

	/** Une ligne qui arrive dans la vue déjà ouverte : elle seule grandit. */
	function arrivee(node: HTMLElement) {
		node.classList.add('neuve');
		void node.offsetWidth;
		requestAnimationFrame(() => node.classList.remove('neuve'));
	}

	/** Le trait qui compte le temps qui reste à un message : il part de ce
	 *  qui reste (un message revenu après une question n'a plus tout son
	 *  temps) et repart à chaque mise à jour sur place. */
	function sablier(node: HTMLElement, t: { fin: number; total: number }) {
		function armer({ fin, total }: { fin: number; total: number }) {
			const reste = Math.max(0, fin - Date.now());
			node.style.transition = 'none';
			node.style.transform = `scaleX(${Math.min(1, reste / Math.max(1, total))})`;
			void node.offsetWidth;
			requestAnimationFrame(() => {
				node.style.transition = `transform ${reste}ms linear`;
				node.style.transform = 'scaleX(0)';
			});
		}
		armer(t);
		return { update: armer };
	}

	// Une question qui arrive : un seul anneau, puis plus rien (pas de boucle).
	let anneau = $state(0);
	let questionVue = '';
	$effect(() => {
		const c = pulse.centre;
		const q = c.vue === 'entry' && c.entry.class === 'question' ? c.entry.key : '';
		if (q && q !== questionVue) {
			anneau = 1;
			minuter(() => (anneau = 2), 380);
		}
		questionVue = q;
	});

	// ---------------------------------------------------------- Le temps
	// Un compte à rebours se compte ici (l'app ne redonne pas chaque seconde).
	let maintenant = $state(Date.now());
	const compte = $derived((pulse.vue?.live ?? []).some((e) => e.ends_at));
	$effect(() => {
		if (!compte) return;
		const t = setInterval(() => (maintenant = Date.now()), 1000);
		return () => clearInterval(t);
	});
	function reste(fin: number): string {
		const s = Math.max(0, Math.round((fin - maintenant) / 1000));
		const h = Math.floor(s / 3600);
		const m = Math.floor((s % 3600) / 60);
		const ss = String(s % 60).padStart(2, '0');
		return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${String(m).padStart(2, '0')}:${ss}`;
	}
	const heure = (ms: number) => new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });

	// ---------------------------------------------------------- Ouvrir
	let survol: ReturnType<typeof setTimeout> | undefined;
	let repos: ReturnType<typeof setTimeout> | undefined;
	let quitter: ReturnType<typeof setTimeout> | undefined;
	let regarde = $state(false);
	let parSurvol = false;
	let appCachee: number | null = null;

	async function ouvrir(survole = false) {
		annulerRegard();
		if (pulse.ouvert) return;
		parSurvol = survole;
		pulse.ouvert = true;
		// Une app est dessinée par-dessus l'accueil : cachée le temps de la vue.
		try {
			const w = await shell.windows();
			const devant = w.windows.find((x) => x.focused && !x.home);
			if (devant && pulse.ouvert) {
				appCachee = devant.id;
				await shell.home();
			}
		} catch {
			// Hors du shell : rien à cacher.
		}
	}
	function fermer(ramener = true) {
		annulerRegard();
		if (!pulse.ouvert) return;
		pulse.ouvert = false;
		pulse.siteCard = false;
		parSurvol = false;
		const id = appCachee;
		appCachee = null;
		if (id !== null && ramener) shell.focus(id).catch(() => {});
	}
	function annulerRegard() {
		clearTimeout(survol);
		clearTimeout(repos);
		survol = undefined;
		repos = undefined;
		regarde = false;
	}
	function bouge(e: MouseEvent) {
		clearTimeout(quitter);
		if (pulse.ouvert) return;
		const cible = e.target as Element;
		if (cible.closest('button') || cible.closest('.pile')) {
			annulerRegard();
			ancre = null;
			return;
		}
		// 600 ms de repos (au repos aussi : la vue montre ce qui vient de se
		// passer, les threads au travail, Calm). Une vraie main tremble : seul
		// un déplacement de plus de 8 px remet le compte à zéro. Le trait part
		// après un premier temps immobile (120 ms), puis se remplit.
		if (ancre && Math.hypot(e.clientX - ancre[0], e.clientY - ancre[1]) <= 8 && (repos || survol)) return;
		ancre = [e.clientX, e.clientY];
		annulerRegard();
		repos = setTimeout(() => {
			regarde = true;
			survol = setTimeout(() => ouvrir(true), 480);
		}, 120);
	}
	/** Où le pointeur s'est posé (pour ignorer les tremblements). */
	let ancre: [number, number] | null = null;
	function sort() {
		ancre = null;
		annulerRegard();
		eventail = false;
		if (pulse.ouvert && parSurvol) quitter = minuter(() => fermer(), 250);
	}
	function clic(e: MouseEvent) {
		if ((e.target as Element).closest('button')) return;
		if (pulse.centre.vue === 'rest' && pulse.site) {
			// The site's card grows from the site (docs/web.md).
			if (!pulse.site.card) return pulse.site.onclick();
			pulse.siteCard = true;
			return void ouvrir(false);
		}
		if (pulse.centre.vue === 'rest') return session.ouvrirModal('search');
		if (pulse.ouvert) {
			// Opened by resting on the site: the click asks for its card.
			if (parSurvol && pulse.site?.card && !pulse.siteCard) {
				pulse.siteCard = true;
				parSurvol = false;
			}
			return;
		}
		ouvrir(false);
	}
	function touche_(e: KeyboardEvent) {
		if (e.key === 'Escape' && pulse.ouvert) fermer();
	}

	// Les minuteurs du composant, arrêtés s'il est démonté.
	const minuteurs = new Set<ReturnType<typeof setTimeout>>();
	function minuter(f: () => void, ms: number) {
		const t = setTimeout(() => {
			minuteurs.delete(t);
			f();
		}, ms);
		minuteurs.add(t);
		return t;
	}
	onDestroy(() => {
		annulerRegard();
		minuteurs.forEach(clearTimeout);
		if (pulse.ouvert) fermer();
	});
	// The page of the card went away (closed, archived): the card closes.
	$effect(() => {
		if (pulse.ouvert && pulse.siteCard && !pulse.site?.card) untrack(() => fermer(false));
	});
	// Changer de page (un raccourci, un lien d'ailleurs) ferme la vue.
	$effect(() => {
		void page.url.hash;
		untrack(() => pulse.ouvert && fermer(false));
	});

	// ---------------------------------------------------------- Agir
	/** Les demandes en cours de réponse : un double clic n'en envoie qu'une. */
	const enCours = new Set<string>();
	/** Où montrer le résultat d'une ligne de la vue dépliée. */
	const cleResultat = (e: PulseEntry) => (e.seq != null ? `ev:${e.seq}` : e.key);
	const message = (e: unknown) => String((e as Error)?.message ?? e).replace(/^Error: /, '');

	/** Le résultat d'une action, sur place dans la vue, ou dans la barre. */
	function montrer(texte: string, ok: boolean, dansListe: boolean, entree?: PulseEntry, echec = false) {
		if (dansListe && entree) {
			// La ligne devient son résultat, sur place ; la vue reste ouverte.
			const k = cleResultat(entree);
			pulse.resultats = { ...pulse.resultats, [k]: { texte, ok, echec } };
			minuter(
				() => {
					const { [k]: _, ...r } = pulse.resultats;
					pulse.resultats = r;
				},
				ok ? 2600 : 3200
			);
		} else {
			pulse.dire({
				key: 'local:result',
				class: 'message',
				rank: pulse.rang('message'),
				takes_bar: true,
				kind: 'result',
				source: { kind: 'hubio' },
				// Refuser n'est pas un échec : neutre ; un échec, en rouge.
				icon: echec ? 'alert' : ok ? 'check' : 'ask',
				tone: echec ? 'danger' : ok ? 'ok' : '',
				parts: [{ text: texte }],
				duration_ms: ok ? 3000 : 5000
			});
		}
	}

	async function agir(a: PulseAction, dansListe: boolean, entree?: PulseEntry) {
		// Répondre dans la vue dépliée la garde ouverte, même ouverte au survol.
		if (dansListe) {
			parSurvol = false;
			clearTimeout(quitter);
		}
		const cle = `${a.do}:${'request' in a ? a.request : 'task' in a ? a.task : ''}:${entree?.seq ?? entree?.key ?? ''}`;
		const unique = a.do === 'resolve' || a.do === 'undo_task' || a.do === 'home_undo' || a.do === 'local';
		if (unique) {
			if (enCours.has(cle)) return;
			enCours.add(cle);
		}
		try {
			switch (a.do) {
				case 'resolve': {
					try {
						await core.resolve(a.request, a.decision);
						const ok = a.decision !== 'deny';
						montrer(ok ? 'Allowed' : 'Denied: nothing was done', ok, dansListe, entree);
					} catch (e) {
						montrer(`Could not answer: ${message(e)}`, false, dansListe, entree, true);
					}
					session.rafraichir();
					return await pulse.lire();
				}
				case 'undo_task':
				case 'home_undo': {
					try {
						if (a.do === 'home_undo') {
							await core.homeRespond('undo');
							if (entree) pulse.effacer(entree.key);
							montrer('Undone', true, dansListe, entree);
						} else {
							const lignes = await core.undoTask(a.task);
							await pulse.lire();
							// Ce qui ne pouvait pas l'être reste à défaire : le cœur
							// garde alors Undo, et on dit pourquoi.
							const reste = (pulse.vue?.events ?? []).some(
								(e) => e.seq === entree?.seq && e.actions?.some((x) => x.do === 'undo_task')
							);
							if (entree) pulse.effacer(entree.key);
							if (!lignes.length) montrer('Nothing left to undo', false, dansListe, entree);
							else if (reste) montrer(lignes[0], false, dansListe, entree, true);
							else montrer('Undone', true, dansListe, entree);
						}
					} catch (e) {
						montrer(`Could not undo: ${message(e)}`, false, dansListe, entree, true);
					}
					return await pulse.lire();
				}
				case 'local': {
					try {
						const done = await pulse.runLocal(a.id);
						if (entree) pulse.effacer(entree.key);
						montrer(done ? 'Undone' : 'Nothing left to undo', done, dansListe, entree);
					} catch (e) {
						montrer(`Could not undo: ${message(e)}`, false, dansListe, entree, true);
					}
					return;
				}
				case 'control':
					await core.pulseControl(a.app, a.control).catch(() => {});
					return await pulse.lire();
				case 'open_thread':
					fermer(false);
					if (entree) pulse.effacer(entree.key);
					return session.ouvrirThread(a.task);
				case 'open_chat':
					fermer(false);
					if (entree) pulse.effacer(entree.key);
					return session.ouvrirModal('chat');
				case 'open_app':
					fermer(false);
					return goto(resolve('/app') + '?id=' + encodeURIComponent(a.app));
				case 'go':
					// Le résumé : ce qui est arrivé ensemble attend dans la vue dépliée.
					if (a.href === '#pulse-open') {
						pulse.effacer('summary');
						return ouvrir(false);
					}
					// Seulement une page de l'OS (« #/store »), jamais une adresse.
					if (!/^#\/[a-z][a-z0-9/-]*$/.test(a.href)) return;
					fermer(false);
					return goto(resolve('/') + a.href.slice(2));
			}
		} finally {
			if (unique) enCours.delete(cle);
		}
	}

	// ---------------------------------------------------------- Pile
	let eventail = $state(false);
	let nomSurvol = $state('');
	const pile = $derived(pulse.pile.slice(0, 3));
	const enPlus = $derived(Math.max(0, pulse.pile.length - 3));
	const OPACITE = [1, 0.55, 0.28];
	const nomDe = (e: PulseEntry) => {
		if (e.app_name) return e.app_name;
		const t = e.parts.map((p) => p.text).join('');
		return t.length > 48 ? t.slice(0, 47) + '…' : t;
	};
	function clicPile(e: PulseEntry) {
		if (e.class === 'activity') {
			pulse.epingler(e.key);
			eventail = false;
		} else ouvrir(false);
	}

	// ---------------------------------------------------------- Vue dépliée
	const live = $derived(pulse.vue?.live ?? []);
	const questions = $derived(live.filter((e) => e.class === 'question'));
	const activites = $derived(live.filter((e) => e.class !== 'question'));
	const plusTot = $derived([...(pulse.vue?.events ?? [])].reverse().slice(0, 5));
	const calmJusqua = $derived(pulse.vue?.calm.until_ms ?? null);
	const calmTexte = $derived(
		!calmJusqua ? 'Calm' : calmJusqua > Date.now() + 86_400_000 ? 'Calm until you turn it off' : `Calm until ${heure(calmJusqua)}`
	);
	const auTravail = $derived(pulse.vue?.working.length ?? 0);

	const tonClasse = (c: Centre) =>
		c.vue !== 'entry' ? '' : c.entry.class === 'question' ? 't-warn' : c.entry.tone === 'ok' ? 't-ok' : c.entry.tone === 'danger' ? 't-danger' : c.entry.tone === 'accent' ? 't-acc' : '';
</script>

<svelte:window onkeydown={touche_} />

{#snippet morceaux(parts: PulsePart[])}
	{#each parts as p, i (i)}<span class={p.data ? 'donnee' : 'phrase'}>{p.text}</span>{/each}
{/snippet}

{#snippet bouton(a: PulseAction, primaire: boolean, dansListe: boolean, e?: PulseEntry)}
	{#if a.do === 'control'}
		{@const Icone = CONTROLES[a.control] ?? PlayIcon}
		<button class="mb" title={a.label} aria-label={a.label} onclick={() => agir(a, dansListe, e)}>
			<Icone class="size-3.5" color={ink.muted} data-n="pc-{suivant()}" />
		</button>
	{:else}
		<button class={['b', primaire && 'p', a.do === 'undo_task' || a.do === 'home_undo' || a.do === 'local' ? 'q' : '']} onclick={() => agir(a, dansListe, e)}>{a.label}</button>
	{/if}
{/snippet}

{#snippet ligne(e: PulseEntry)}
	{#if e.open}
		{@const o = e.open}
		<button class="texte lien" onclick={() => agir(o, true, e)}>{@render morceaux(e.parts)}</button>
	{:else}
		<span class="texte">{@render morceaux(e.parts)}</span>
	{/if}
{/snippet}

{#snippet valeur(e: PulseEntry)}
	{#if e.ends_at}
		<span class="chiffres">{reste(e.ends_at)}</span>{#if e.caption}<span class="phrase discret">{e.caption.text}</span>{/if}
	{/if}
	{#if e.playing}
		<span class="onde"><i></i><i></i><i></i><i></i><i></i></span>
	{:else if e.playing === false}
		<span class="onde arret"><i></i><i></i><i></i><i></i><i></i></span>
	{/if}
	{#if e.step}
		<span class="mini"><i style:width="{Math.round((e.step[0] / e.step[1]) * 100)}%"></i></span>
	{:else if e.progress != null}
		<span class="mini"><i style:width="{Math.round(e.progress * 100)}%"></i></span>
		<span class="phrase discret chiffres"><Compteur valeur={Math.round(e.progress * 100)} /> %</span>
	{/if}
{/snippet}

{#snippet siteCard()}
	{@const w = pulse.site}
	{@const card = w?.card}
	{#if w && card}
		<div class="site-head">
			<span class="site-fav">{(w.site[0] ?? '?').toUpperCase()}</span>
			<span class="site">{w.site}</span>
			<span class="discret site-place">in {card.place}</span>
		</div>
		{#if w.title}<div class="site-title">{w.title}</div>{/if}
		<div class="it site-row">
			{#if w.secure}
				<LockIcon class="size-3.5" color={ink.ok} data-n="pc-lock-{suivant()}" />
				<span><b>Verified connection</b><span class="discret">This page comes from {w.site}, over https.</span></span>
			{:else}
				<LockIcon class="size-3.5" color={ink.faint} data-n="pc-lock-{suivant()}" />
				<span><b>Not loaded yet</b><span class="discret">The site is known once the page shows.</span></span>
			{/if}
		</div>
		{#if card.signIn !== 'unknown'}
			<div class="it site-row">
				<KeyRoundIcon class="size-3.5" color={ink.muted} data-n="pc-key-{suivant()}" />
				{#if card.signIn === 'kept'}
					<span><b>Kept page</b><span class="discret">Its sign-in stays until you close it.</span></span>
				{:else if card.signIn === 'until_archived'}
					<span><b>Open page</b><span class="discret">{card.archive ? `Its sign-in stays until you close it, or it is archived after ${card.archive} unused.` : 'Its sign-in stays until you close it.'}</span></span>
				{:else}
					<span><b>Open page</b><span class="discret">Its sign-in is forgotten when the page closes or Hubio restarts (Settings › Web pages).</span></span>
				{/if}
			</div>
		{/if}
		<div class="it site-row">
			<ShieldIcon class="size-3.5" color={ink.muted} data-n="pc-shield-{suivant()}" />
			<span><b>Cannot see Hubio</b><span class="discret">No files, no docs, no apps. Hubio reads what it shows only when you ask; it uses its title and address to name and group pages.</span></span>
		</div>
		<div class="site-url" title={card.url}>{card.url}</div>
		<div class="site-actions">
			<!-- The page stays hidden: the keyboard stays with the address field
			     (the field brings the page back on Enter or Escape). -->
			<button class="b" onclick={() => { fermer(false); card.edit(); }}>
				<PencilIcon class="size-3" color={ink.muted} data-n="pc-edit-{suivant()}" />Edit address
			</button>
			{#if card.toggleKeep}
				{@const toggle = card.toggleKeep}
				<button class="b" onclick={() => toggle()}>
					<PinIcon class="size-3" color={ink.muted} data-n="pc-pin-{suivant()}" />{card.kept ? 'Stop keeping' : 'Keep this page'}
				</button>
			{/if}
		</div>
	{/if}
{/snippet}

{#snippet contenu(c: Centre, transitoire: boolean)}
	{#if c.vue === 'rest' && pulse.site}
		{@const w = pulse.site}
		<span class="site-fav">{(w.site[0] ?? '?').toUpperCase()}</span>
		<span class="site">{w.site}</span>
		{#if w.secure}<span class="discret"><LockIcon class="size-3" color={ink.ok} data-n="pl-{suivant()}" /></span>{/if}
		<span class="discret large">{w.loading && !w.title ? 'Loading…' : w.title}</span>
	{:else if c.vue === 'rest'}
		<span class="discret"><SearchIcon class="size-3.5" color={ink.faint} data-n="ps-{suivant()}" /></span>
		<span class="discret large">Search or ask Hubio</span>
		{#if touche('search')}<span class="hb-kbd">{touche('search')}</span>{/if}
	{:else if c.vue === 'calm'}
		<span class="discret"><MoonIcon class="size-3.5" color={ink.faint} data-n="pm-{suivant()}" /></span>
		<span class="discret">{calmTexte}</span>
		{#if auTravail}<span class="discret">· {auTravail} {auTravail > 1 ? 'threads' : 'thread'} working</span>{/if}
	{:else if c.vue === 'entry'}
		{@const e = c.entry}
		<PulseIcone icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
		<span class="texte">{@render morceaux(e.parts)}</span>
		{@render valeur(e)}
		{#each e.actions ?? [] as a, i (i)}{@render bouton(a, e.class === 'question' && i === 0 && a.do === 'resolve', false, e)}{/each}
		{#if transitoire && c.transient && pulse.transitoire && pulse.transitoire.entry.key === e.key}<i class="temps" use:sablier={{ fin: pulse.transitoire.fin, total: pulse.transitoire.total }}></i>{/if}
	{:else if c.vue === 'site'}
		{@render siteCard()}
	{:else}
		<div class="ph">
			<span>Live now</span>
			<button class={['b', 'calmb', pulse.calme && 'on']} onclick={() => pulse.calm(!pulse.calme)}>
				{#key pulse.calme}<MoonIcon class="size-3" color={pulse.calme ? ink.accent : ink.muted} data-n="pm-{suivant()}" />{/key}
				{pulse.calme ? `${calmTexte} · Turn off` : 'Calm'}
			</button>
		</div>
		{#each questions as e (e.key)}
			{@const r = pulse.resultats[e.key]}
			<div class={['it', r ? (r.ok ? 'okrow' : r.echec ? 'koko' : '') : 'hl']} use:arrivee>
				{#if r}
					<PulseIcone icon={r.echec ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.echec ? 'danger' : r.ok ? 'ok' : ''} />
					<span class="texte">{r.texte}</span>
				{:else}
					<PulseIcone icon={e.icon} tone={e.tone} />
					{@render ligne(e)}
					<span class="r">{#each e.actions ?? [] as a, i (i)}{@render bouton(a, i === 0 && a.do === 'resolve', true, e)}{/each}</span>
				{/if}
			</div>
		{/each}
		{#each Object.keys(pulse.resultats).filter((k) => !k.startsWith('ev:') && !questions.some((q) => q.key === k)) as k (k)}
			{@const r = pulse.resultats[k]}
			<div class={['it', r.ok ? 'okrow' : r.echec ? 'koko' : '']}>
				<PulseIcone icon={r.echec ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.echec ? 'danger' : r.ok ? 'ok' : ''} />
				<span class="texte">{r.texte}</span>
			</div>
		{/each}
		{#each pulse.vue?.working ?? [] as w (w.key)}
			<div class="it" use:arrivee>
				<PulseIcone icon="thread" tone="accent" />
				<button class="texte lien" onclick={() => agir(w.open, true)}>{@render morceaux(w.parts)}</button>
				<span class="r">
					{#if w.waiting}waiting for you{:else if w.step}<Compteur valeur={w.step[0]} /> of {w.step[1]} steps<span class="mini"><i style:width="{Math.round((w.step[0] / w.step[1]) * 100)}%"></i></span>{:else}working…{/if}
				</span>
			</div>
		{/each}
		{#each activites as e (e.key)}
			<div class={['it', 'vivante', pulse.epingle === e.key && 'choisie']} use:arrivee>
				<PulseIcone icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
				<button class="texte lien" title="Show it in the bar" onclick={() => { pulse.epingler(e.key); fermer(); }}>{@render morceaux(e.parts)}</button>
				<span class="r">
					{@render valeur(e)}
					{#each e.actions ?? [] as a, i (i)}{@render bouton(a, false, true, e)}{/each}
				</span>
			</div>
		{/each}
		{#if !questions.length && !activites.length && !(pulse.vue?.working.length)}
			<div class="it vide">Nothing is happening right now.</div>
		{/if}
		{#if plusTot.length}
			<div class="sep"></div>
			<div class="ph sous"><span>Earlier</span></div>
			{#each plusTot as e (e.seq)}
				{@const r = pulse.resultats[cleResultat(e)]}
				{#if r}
					<div class={['it', r.ok ? 'okrow' : r.echec ? 'koko' : '']}>
						<PulseIcone icon={r.echec ? 'alert' : r.ok ? 'check' : 'ask'} tone={r.echec ? 'danger' : r.ok ? 'ok' : ''} />
						<span class="texte">{r.texte}</span>
					</div>
				{:else}
				<div class="it">
					<PulseIcone icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
					{@render ligne(e)}
					<span class="r">
						{heure(e.at_ms ?? 0)}
						{#each (e.actions ?? []).filter((a) => a.do === 'undo_task' || a.do === 'home_undo') as a, i (i)}{@render bouton(a, false, true, e)}{/each}
					</span>
				</div>
				{/if}
			{/each}
		{/if}
		<button class="it recherche" onclick={() => { fermer(false); session.ouvrirModal('search'); }}>
			<SearchIcon class="size-3.5" color={ink.faint} data-n="ps-{suivant()}" />
			<span class="discret">Search or ask Hubio…</span>
			{#if touche('search')}<span class="r"><span class="hb-kbd">{touche('search')}</span></span>{/if}
		</button>
	{/if}
{/snippet}

<div class="slot" bind:clientWidth={place}>
	<div class={['voile', pulse.ouvert && 'on']} role="presentation" onclick={() => fermer()}></div>
	<div class="rangee" role="presentation" onmousemove={bouge} onmouseleave={sort} onmouseenter={() => clearTimeout(quitter)}>
	<div
		bind:this={pilule}
		class={[
			'pulse',
			pulse.centre.vue !== 'rest' && pulse.centre.vue !== 'calm' && 'live',
			retrecit && 'shrink',
			(pulse.centre.vue === 'open' || pulse.centre.vue === 'site') && 'big',
			pulse.calme && pulse.centre.vue === 'calm' && 'calm',
			tonClasse(pulse.centre),
			regarde && 'peeking',
			anneau === 1 && 'ping',
			anneau === 2 && 'ping2'
		]}
		style:width="{largeur}px"
		style:height="{hauteur}px"
		role="button"
		tabindex="0"
		aria-label={pulse.centre.vue === 'site'
			? `About ${pulse.site?.site ?? 'this site'}`
			: pulse.centre.vue === 'rest' && pulse.site
				? `${pulse.site.site}: about this site`
				: pulse.centre.vue === 'rest'
					? 'Search or ask Hubio'
					: 'Pulse: what is happening now'}
		onclick={clic}
		onkeydown={(e) => {
			if ((e.key === 'Enter' || e.key === ' ') && e.target === pilule) {
				e.preventDefault();
				clic(e as unknown as MouseEvent);
			}
		}}
	>
		{#each couches as c (c.id)}
			<div class={['couche', c.sort && 'out', ['open', 'site'].includes((c.snap ?? pulse.centre).vue) && 'liste']} use:entree={c.id}>
				{@render contenu(c.id === courante.id ? pulse.centre : (c.snap as Centre), c.id === courante.id)}
			</div>
		{/each}
		<span class="anneau"></span>
		<i class="peek"></i>
	</div>
	<div
		class={['pile', eventail && 'fan']}
		style:width="{pile.length ? (eventail ? 30 + (pile.length - 1) * 34 : 30 + (pile.length - 1) * 12) : 0}px"
		role="presentation"
		onmouseenter={() => (eventail = true)}
		onmouseleave={() => {
			eventail = false;
			nomSurvol = '';
		}}
		onfocusin={() => (eventail = true)}
		onfocusout={() => {
			eventail = false;
			nomSurvol = '';
		}}
	>
		{#each pile as e, i (e.key)}
			<button
				class={['dot', e.class === 'question' && 'q']}
				style:left="{i * (eventail ? 34 : 12)}px"
				style:z-index={10 - i}
				style:opacity={eventail ? 1 : OPACITE[i]}
				style:transform={eventail ? 'none' : `scale(${1 - i * 0.1})`}
				aria-label={nomDe(e)}
				title={nomDe(e)}
				onmouseenter={() => (nomSurvol = `${nomDe(e)}${e.class === 'activity' ? ' · click to show' : ' · click to open'}`)}
				onfocus={() => (nomSurvol = nomDe(e))}
				onclick={() => clicPile(e)}
			>
				<PulseIcone icon={e.icon} tone={e.tone} app={e.source.kind === 'app' ? String(e.source.id) : undefined} />
			</button>
		{/each}
		{#if enPlus}<span class={['plus', eventail && 'cache']}>+{enPlus}</span>{/if}
		<span class={['nom', eventail && nomSurvol && 'on']}>{nomSurvol}</span>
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
	.rangee {
		position: absolute;
		top: 5px;
		left: 50%;
		transform: translateX(-50%);
		display: flex;
		align-items: flex-start;
		gap: 6px;
	}
	/* La page s'assombrit derrière la vue dépliée. */
	.voile {
		position: fixed;
		inset: 2.5rem 0 0 0;
		background: rgb(8 9 12 / 0.6);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--hb-motion-2) var(--hb-ease-out);
	}
	.voile.on {
		opacity: 1;
		pointer-events: auto;
	}
	/* The site at rest (a hub's Web tab): its domain, never the page's words first. */
	.site-fav {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.3125rem;
		background: var(--hb-accent);
		color: rgb(255 255 255);
		font-size: 0.625rem;
		font-weight: 600;
	}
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
		box-shadow: 0 6px 20px rgb(0 0 0 / 0.35);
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
		box-shadow: 0 24px 60px rgb(0 0 0 / 0.6);
		cursor: default;
	}
	.pulse.calm {
		box-shadow: none;
	}
	/* Un anneau quand une question arrive, une fois. */
	.anneau {
		position: absolute;
		inset: -1px;
		border-radius: inherit;
		pointer-events: none;
		opacity: 0;
		box-shadow: 0 0 0 0 var(--hb-warn-line);
	}
	.pulse.ping .anneau {
		opacity: 1;
	}
	.pulse.ping2 .anneau {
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
	.couche {
		position: absolute;
		left: 0;
		top: 0;
		height: 28px;
		display: flex;
		align-items: center;
		gap: 9px;
		padding: 0 6px 0 10px;
		white-space: nowrap;
	}
	.couche > :global(*) {
		transition:
			opacity var(--hb-motion-1) var(--hb-ease-out),
			transform var(--hb-motion-1) var(--hb-ease-out);
	}
	.couche:global(.pre) > :global(*) {
		opacity: 0;
		transform: translateY(7px);
	}
	.couche.out > :global(*) {
		opacity: 0;
		transform: translateY(-7px);
		transition-duration: var(--hb-motion-out);
		transition-delay: 0s !important;
	}
	.couche.liste {
		width: 460px;
		height: auto;
		flex-direction: column;
		align-items: stretch;
		gap: 2px;
		padding: 10px;
		white-space: normal;
	}
	.texte {
		display: inline-flex;
		align-items: baseline;
		min-width: 0;
		max-width: 22rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.liste .texte {
		max-width: none;
		flex: 1;
	}
	/* Ce qui vient d'une source (titre d'un thread, d'une app, un nom de
	   fichier) : une donnée, pas une phrase de Hubio. */
	.donnee {
		font-weight: 500;
		color: var(--hb-text);
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.phrase {
		color: var(--hb-text-2);
		white-space: pre;
	}
	.discret {
		color: var(--hb-text-3);
	}
	.large {
		flex: 1;
	}
	.chiffres {
		font-variant-numeric: tabular-nums;
		font-weight: 600;
	}
	.lien {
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
	.b.calmb {
		color: var(--hb-text-2);
	}
	.b.calmb.on {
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
	.onde {
		display: inline-flex;
		gap: 2px;
		align-items: center;
		height: 12px;
	}
	.onde i {
		display: block;
		width: 2px;
		height: 4px;
		border-radius: 1px;
		background: var(--hb-ok);
		animation: pulse-onde 900ms ease-in-out infinite alternate;
	}
	.onde i:nth-child(2) {
		animation-delay: -300ms;
	}
	.onde i:nth-child(3) {
		animation-delay: -600ms;
	}
	.onde i:nth-child(4) {
		animation-delay: -150ms;
	}
	.onde i:nth-child(5) {
		animation-delay: -450ms;
	}
	.onde.arret i {
		animation: none;
		height: 3px;
	}
	:global(html.hb-reduce-motion) .onde i {
		animation: none;
	}
	@keyframes pulse-onde {
		from {
			height: 3px;
		}
		to {
			height: 12px;
		}
	}
	/* Le temps qui reste à un message : un trait qui s'efface. */
	.temps {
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
	.ph.sous {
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
	.it:global(.neuve) {
		opacity: 0;
		transform: translateY(6px);
	}
	.it.hl {
		background: var(--hb-warn-soft);
	}
	.it.okrow {
		background: var(--hb-ok-soft);
	}
	.it.koko {
		background: var(--hb-danger-soft);
	}
	.it.vivante:hover {
		background: var(--hb-surface-hover);
	}
	.it.choisie {
		background: var(--hb-surface);
	}
	.it.vide {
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
	.it.recherche {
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
	.pile {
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
	.nom {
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
	.nom.on {
		opacity: 1;
		transform: none;
	}
	/* Au clavier, on voit où l'on est. */
	.b:focus-visible,
	.mb:focus-visible,
	.dot:focus-visible,
	.lien:focus-visible,
	.pulse:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
	}
	/* Mouvement réduit (réglage de Hubio) : ni dépassement, ni glissement,
	   ni trait qui se remplit ; seulement de courts fondus. */
	:global(html.hb-reduce-motion) .pulse {
		--grow: linear;
	}
	:global(html.hb-reduce-motion) .couche:global(.pre) > :global(*),
	:global(html.hb-reduce-motion) .couche.out > :global(*),
	:global(html.hb-reduce-motion) .it:global(.neuve),
	:global(html.hb-reduce-motion) .nom {
		transform: none;
	}
	:global(html.hb-reduce-motion) .peek,
	:global(html.hb-reduce-motion) .temps,
	:global(html.hb-reduce-motion) .anneau {
		display: none;
	}
	:global(html.hb-reduce-motion) .it,
	:global(html.hb-reduce-motion) .pile,
	:global(html.hb-reduce-motion) .dot {
		transition-duration: var(--hb-motion-1);
		transition-delay: 0s;
	}
</style>

