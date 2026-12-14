<script lang="ts">
	// Les réglages par-dessus tout (Super+S, la roue crantée de la barre, un
	// lien #/settings?section=…) : le même partout, monté une fois par le
	// layout, comme Hubio (Super+K) mais plus grand. Une app WebView ne peut pas
	// passer sous le modal : elle est cachée le temps qu'il est ouvert, puis
	// ramenée. Passer de Hubio aux réglages (ou l'inverse) se fait sans la
	// ramener entre les deux (session.relais, session.appTransmise).
	import { actionDe, enregistrement } from '#lib/raccourcis.svelte.js';
	import { onMount, tick, untrack } from 'svelte';
	import { core, shell } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.js';
	import Settings from '../settings/Settings.svelte';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import XIcon from '@lucide/svelte/icons/x';

	/** L'app qui était devant : cachée le temps du modal, ramenée à la fermeture. */
	let appCachee: number | null = null;
	let boite: HTMLElement | undefined = $state();
	/** Ouvert à l'image d'avant : on n'agit que sur un vrai changement. */
	let etaitOuvert = false;
	/** Une ouverture ou une fermeture plus récente rend caduque celle en cours. */
	let generation = 0;
	/** Le modal se ferme sans ramener l'app : on part vers une autre page. */
	let sansRetour = false;

	$effect(() => {
		const ouvre = session.modalReglages !== null;
		if (ouvre === etaitOuvert) return;
		etaitOuvert = ouvre;
		if (ouvre) untrack(ouvert);
		else untrack(ferme);
	});

	async function ouvert() {
		core.noteUse('tool', 'settings').catch(() => {});
		const g = ++generation;
		const encore = () => g === generation && session.modalReglages !== null;
		try {
			const w = await shell.windows();
			// Venu de Hubio (Super+K) : l'app qu'il cachait est à nous maintenant.
			const transmise = session.appTransmise;
			session.appTransmise = null;
			if (transmise !== null && encore()) appCachee = transmise;
			const devant = w.windows.find((x) => x.focused && !x.home);
			if (devant && encore()) {
				appCachee = devant.id;
				await shell.home();
			}
			// Les apps qui flottent et la page en visite passeraient devant.
			if (encore() && (w.visit || w.windows.some((x) => x.floating))) await shell.hideFloating(true);
		} catch {
			// Hors du shell (aperçu dans un navigateur) : rien à cacher.
		}
		if (!encore()) return;
		await tick();
		boite?.focus();
	}

	function ferme() {
		++generation;
		const id = appCachee;
		appCachee = null;
		const retour = !sansRetour;
		sansRetour = false;
		// Hubio prend la place : l'app reste cachée, il la ramènera.
		if (session.relais) {
			session.relais = false;
			session.appTransmise = id;
			return;
		}
		shell.hideFloating(false).catch(() => {});
		if (id !== null && retour) shell.focus(id).catch(() => {});
	}

	/** Une app est passée devant le modal ouvert : on la recache. Vrai si c'était le cas. */
	async function recacher(): Promise<boolean> {
		try {
			const w = await shell.windows();
			const devant = w.windows.find((x) => x.focused && !x.home);
			if (!devant || session.modalReglages === null) return false;
			appCachee = devant.id;
			await shell.home();
			if (w.visit || w.windows.some((x) => x.floating)) await shell.hideFloating(true);
			await tick();
			boite?.focus();
			return true;
		} catch {
			return false;
		}
	}

	async function basculer() {
		if (session.modalReglages === null) return session.ouvrirReglages();
		// Super+S remet le modal devant au lieu de fermer un modal qu'on ne voit pas.
		if (await recacher()) return;
		session.fermerReglages();
	}

	function partir() {
		sansRetour = true;
		session.fermerReglages();
	}

	function clavierGlobal(e: KeyboardEvent) {
		// Le raccourci des réglages (Settings › Shortcuts), quand le shell ne
		// l'a pas pris (hors de Servo).
		if (!enregistrement.actif && actionDe(e) === 'settings') {
			e.preventDefault();
			basculer();
			return;
		}
		if (e.key === 'Escape' && session.modalReglages !== null) {
			e.preventDefault();
			session.fermerReglages();
		}
	}

	onMount(() => {
		// Le shell appelle ceci à Super+S, même quand une app a le clavier.
		const w = window as unknown as { __hubioSettings?: () => void };
		w.__hubioSettings = basculer;
		return () => {
			delete w.__hubioSettings;
		};
	});
</script>

<svelte:window onkeydown={clavierGlobal} />

{#if session.modalReglages}
	<div class="voile hb-scrim-in" role="presentation" onclick={() => session.fermerReglages()}></div>
	<div class="reglages hb-rise-in" role="dialog" aria-label="Settings" tabindex="-1" bind:this={boite}>
		<header class="entete">
			<SettingsIcon class="size-4" color={ink.muted} />
			<span class="nom">Settings</span>
			<span class="note">How Hubio works for you.</span>
			<span class="flex-1"></span>
			<span class="hb-kbd">Esc</span>
			<button type="button" class="hb-btn quiet fermer" aria-label="Close settings" title="Close (Esc)" onclick={() => session.fermerReglages()}>
				<XIcon class="size-4" color={ink.muted} />
			</button>
		</header>
		{#key session.modalReglages.n}
			<Settings voulue={session.modalReglages.section} cell={session.modalReglages.cell} onleave={partir} />
		{/key}
	</div>
{/if}

<style>
	.voile {
		position: fixed;
		inset: 0;
		z-index: 40;
		background: rgb(6 7 10 / 0.62);
	}
	/* Plus grand que Hubio : presque tout l'écran, centré par les marges (pas
	   par un transform : l'entrée en anime un). */
	.reglages {
		position: fixed;
		z-index: 41;
		top: 2.5rem;
		bottom: 2.5rem;
		left: 0;
		right: 0;
		box-sizing: border-box;
		width: min(88rem, calc(100vw - 4rem));
		margin: 0 auto;
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: 1.25rem;
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-panel);
		box-shadow: 0 2.5rem 5.5rem rgb(0 0 0 / 0.6);
		overflow: hidden;
		color: var(--hb-text);
		outline: none;
	}
	.entete {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		height: 3rem;
		padding: 0 0.75rem 0 1.25rem;
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.nom {
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	.note {
		color: var(--hb-text-2);
	}
	.fermer {
		padding: 0.375rem;
	}
</style>
