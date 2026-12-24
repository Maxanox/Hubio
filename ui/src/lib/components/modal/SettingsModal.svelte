<script lang="ts">
	// Les réglages par-dessus tout (Super+S, la roue crantée de la barre, un
	// lien #/settings?section=…) : le même partout, monté une fois par le
	// layout, comme Hubio (Super+K) mais plus grand. Une app WebView ne peut pas
	// passer sous le modal : elle est cachée le temps qu'il est ouvert, puis
	// ramenée. Passer de Hubio aux réglages (ou l'inverse) se fait sans la
	// ramener entre les deux (session.relais, session.handedApp).
	import { actionOf, saving } from '#lib/shortcuts.svelte.js';
	import { onMount, tick, untrack } from 'svelte';
	import { core, shell } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import Settings from '../settings/Settings.svelte';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import XIcon from '@lucide/svelte/icons/x';

	/** L'app qui était devant : cachée le temps du modal, ramenée à la fermeture. */
	let hiddenApp: number | null = null;
	let box: HTMLElement | undefined = $state();
	/** Ouvert à l'image d'avant : on n'agit que sur un vrai changement. */
	let wasOpen = false;
	/** Une ouverture ou une fermeture plus récente rend caduque celle en cours. */
	let generation = 0;
	/** Le modal se ferme sans ramener l'app : on part vers une autre page. */
	let noReturn = false;

	$effect(() => {
		const opens = session.settingsModal !== null;
		if (opens === wasOpen) return;
		wasOpen = opens;
		if (opens) untrack(open);
		else untrack(closed);
	});

	async function open() {
		core.noteUse('tool', 'settings').catch(() => {});
		const g = ++generation;
		const again = () => g === generation && session.settingsModal !== null;
		try {
			const w = await shell.windows();
			// Venu de Hubio (Super+K) : l'app qu'il cachait est à nous maintenant.
			const handedOver = session.handedApp;
			session.handedApp = null;
			if (handedOver !== null && again()) hiddenApp = handedOver;
			const front = w.windows.find((x) => x.focused && !x.home);
			if (front && again()) {
				hiddenApp = front.id;
				await shell.home();
			}
			// Les apps qui flottent et la page en visite passeraient devant.
			if (again() && (w.visit || w.windows.some((x) => x.floating))) await shell.hideFloating(true);
		} catch {
			// Hors du shell (aperçu dans un navigateur) : rien à cacher.
		}
		if (!again()) return;
		await tick();
		box?.focus();
	}

	function closed() {
		++generation;
		const id = hiddenApp;
		hiddenApp = null;
		const back = !noReturn;
		noReturn = false;
		// Hubio prend la place : l'app reste cachée, il la ramènera.
		if (session.relay) {
			session.relay = false;
			session.handedApp = id;
			return;
		}
		shell.hideFloating(false).catch(() => {});
		if (id !== null && back) shell.focus(id).catch(() => {});
	}

	/** Une app est passée devant le modal ouvert : on la recache. Vrai si c'était le cas. */
	async function hideAgain(): Promise<boolean> {
		try {
			const w = await shell.windows();
			const front = w.windows.find((x) => x.focused && !x.home);
			if (!front || session.settingsModal === null) return false;
			hiddenApp = front.id;
			await shell.home();
			if (w.visit || w.windows.some((x) => x.floating)) await shell.hideFloating(true);
			await tick();
			box?.focus();
			return true;
		} catch {
			return false;
		}
	}

	async function toggle() {
		if (session.settingsModal === null) return session.openSettings();
		// Super+S remet le modal devant au lieu de fermer un modal qu'on ne voit pas.
		if (await hideAgain()) return;
		session.closeSettings();
	}

	function leave() {
		noReturn = true;
		session.closeSettings();
	}

	function onGlobalKey(e: KeyboardEvent) {
		// Le raccourci des réglages (Settings › Shortcuts), quand le shell ne
		// l'a pas pris (hors de Servo).
		if (!saving.active && actionOf(e) === 'settings') {
			e.preventDefault();
			toggle();
			return;
		}
		if (e.key === 'Escape' && session.settingsModal !== null) {
			e.preventDefault();
			session.closeSettings();
		}
	}

	onMount(() => {
		// Le shell appelle ceci à Super+S, même quand une app a le clavier.
		const w = window as unknown as { __hubioSettings?: () => void };
		w.__hubioSettings = toggle;
		return () => {
			delete w.__hubioSettings;
		};
	});
</script>

<svelte:window onkeydown={onGlobalKey} />

{#if session.settingsModal}
	<div class="scrim hb-scrim-in" role="presentation" onclick={() => session.closeSettings()}></div>
	<div class="settings hb-rise-in" role="dialog" aria-label="Settings" tabindex="-1" bind:this={box}>
		<header class="header">
			<SettingsIcon class="size-4" color={ink.muted} />
			<span class="name">Settings</span>
			<span class="note">How Hubio works for you.</span>
			<span class="flex-1"></span>
			<span class="hb-kbd">Esc</span>
			<button type="button" class="hb-btn quiet close" aria-label="Close settings" title="Close (Esc)" onclick={() => session.closeSettings()}>
				<XIcon class="size-4" color={ink.muted} />
			</button>
		</header>
		{#key session.settingsModal.n}
			<Settings wanted={session.settingsModal.section} cell={session.settingsModal.cell} onleave={leave} />
		{/key}
	</div>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 40;
		background: var(--hb-scrim);
	}
	/* Plus grand que Hubio : presque tout l'écran, centré par les marges (pas
	   par un transform : l'entrée en anime un). */
	.settings {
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
		box-shadow: 0 2.5rem 5.5rem var(--hb-shadow);
		overflow: hidden;
		color: var(--hb-text);
		outline: none;
	}
	.header {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex: none;
		height: 3rem;
		padding: 0 0.75rem 0 1.25rem;
		border-bottom: 1px solid var(--hb-line);
		font-size: var(--hb-text-sm);
	}
	.name {
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	.note {
		color: var(--hb-text-2);
	}
	.close {
		padding: 0.375rem;
	}
</style>
