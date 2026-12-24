<script lang="ts">
	// Les réglages par-dessus tout (Super+S, la roue crantée de la barre, un
	// lien #/settings?section=…) : le même partout, monté une fois par le
	// layout, comme Hubio (Super+K) mais plus grand. L'app devant reste à
	// l'écran, assombrie (over-app.svelte.ts). Passer de Hubio aux réglages
	// (ou l'inverse) reste par-dessus elle (session.relay).
	import { actionOf, saving } from '#lib/shortcuts.svelte.js';
	import { onMount, tick, untrack } from 'svelte';
	import { core } from '#lib';
	import { OverApp } from '#lib/over-app.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import Settings from '../settings/Settings.svelte';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import XIcon from '@lucide/svelte/icons/x';

	/** Shown over the app in front. */
	const over = new OverApp({ dims: true });
	let box: HTMLElement | undefined = $state();
	/** Ouvert à l'image d'avant : on n'agit que sur un vrai changement. */
	let wasOpen = false;
	/** Une ouverture ou une fermeture plus récente rend caduque celle en cours. */
	let generation = 0;
	/** Le modal se ferme sans revenir à l'app : on part vers une autre page. */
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
		await over.begin();
		if (g !== generation || session.settingsModal === null) return;
		await tick();
		box?.focus();
	}

	function closed() {
		++generation;
		const back = !noReturn;
		noReturn = false;
		// Hubio prend la place, par-dessus la même app.
		if (session.relay) {
			session.relay = false;
			over.pass();
			return;
		}
		over.end(back);
	}

	/** Une app est passée devant le modal ouvert : il revient par-dessus.
	 *  Vrai si c'était le cas. */
	async function overAgain(): Promise<boolean> {
		if (over.active) return false;
		await over.begin();
		if (!over.active || session.settingsModal === null) return false;
		await tick();
		box?.focus();
		return true;
	}

	async function toggle() {
		if (session.settingsModal === null) return session.openSettings();
		// Super+S remet le modal devant au lieu de fermer un modal qu'on ne voit pas.
		if (await overAgain()) return;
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
	<div class={['scrim hb-scrim-in', over.active && 'clear']} role="presentation" onclick={() => session.closeSettings()}></div>
	<div class="settings hb-rise-in" role="dialog" aria-label="Settings" tabindex="-1" bind:this={box} {@attach over.place}>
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
		z-index: 84;
		background: var(--hb-scrim);
	}
	/* The shell darkens everything around instead. */
	.scrim.clear {
		background: transparent;
	}
	/* Plus grand que Hubio : presque tout l'écran, centré par les marges (pas
	   par un transform : l'entrée en anime un). */
	.settings {
		position: fixed;
		z-index: 85;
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
