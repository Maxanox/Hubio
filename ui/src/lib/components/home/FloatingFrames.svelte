<script lang="ts">
	// Le cadre des apps qui flottent (picture-in-picture) : la barre de titre
	// (icône, nom, revenir en grand, fermer), le bord et la poignée du coin.
	// L'app elle-même est dessinée par le shell dans ce cadre, sous la barre,
	// avec les mêmes coins arrondis (FloatFrame::RADIUS côté shell). On
	// déplace en tenant la barre, on redimensionne par le coin.
	//
	// Souris plutôt que pointer events : pendant un geste, le shell donne à
	// l'accueil tous les mouvements jusqu'au relâchement, même au-dessus d'une
	// app.
	import { resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { fenetres } from '#lib/flottantes.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import type { FloatFrame, WindowInfo } from '#lib';
	import { ink } from '#lib/palette.js';
	import AppIcon from './AppIcon.svelte';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import XIcon from '@lucide/svelte/icons/x';

	/** La zone qu'une fenêtre ne quitte jamais tout à fait : on garde
	 *  toujours de quoi attraper sa barre. */
	const PRISE = 80;

	function cadre(w: WindowInfo): FloatFrame {
		return fenetres.geste[w.id] ?? w.floating!;
	}

	type Geste = { id: number; mode: 'move' | 'resize'; x: number; y: number; depart: FloatFrame };
	let geste: Geste | null = null;

	function saisir(event: MouseEvent, w: WindowInfo, mode: Geste['mode']) {
		if (event.button !== 0) return;
		// Un bouton de la barre garde son clic.
		if ((event.target as Element).closest('button')) return;
		event.preventDefault();
		geste = { id: w.id, mode, x: event.clientX, y: event.clientY, depart: { ...cadre(w) } };
	}

	function bouger(event: MouseEvent) {
		if (!geste) return;
		const dx = event.clientX - geste.x;
		const dy = event.clientY - geste.y;
		const d = geste.depart;
		const W = window.innerWidth;
		const H = window.innerHeight;
		let suivant: FloatFrame;
		if (geste.mode === 'move') {
			suivant = {
				...d,
				x: Math.min(Math.max(d.x + dx, PRISE - d.width), W - PRISE),
				y: Math.min(Math.max(d.y + dy, 0), H - d.bar)
			};
		} else {
			suivant = {
				...d,
				width: Math.min(Math.max(d.width + dx, 120), W - d.x),
				height: Math.min(Math.max(d.height + dy, d.bar + 60), H - d.y)
			};
		}
		fenetres.placer(geste.id, suivant);
	}

	function lacher() {
		if (!geste) return;
		const id = geste.id;
		geste = null;
		fenetres.lacher(id);
	}

	async function agrandir(w: WindowInfo) {
		await fenetres.ramener(w.id);
		goto(resolve('/app') + '?id=' + encodeURIComponent(w.app_id));
	}
</script>

<svelte:window onmousemove={bouger} onmouseup={lacher} />

<!-- Hubio ouvert par-dessus tout (Super+K) : le shell cache les apps qui flottent. -->
{#each session.modal ? [] : fenetres.flottantes as w (w.id)}
	{@const c = cadre(w)}
	<div
		class="flottante"
		style:left="{c.x}px"
		style:top="{c.y}px"
		style:width="{c.width}px"
		style:height="{c.height}px"
		style:--barre="{c.bar}px"
	>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="barre" onmousedown={(e) => saisir(e, w, 'move')}>
			<AppIcon id={w.app_id} kind="app" size="xs" />
			<span class="nom">{w.title}</span>
			<button class="bouton" title="Back to full size" onclick={() => agrandir(w)}>
				<Maximize2Icon class="size-3.5" color={ink.muted} />
			</button>
			<button class="bouton" title="Close {w.title}" onclick={() => fenetres.fermer(w.id)}>
				<XIcon class="size-3.5" color={ink.muted} />
			</button>
		</div>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="poignee" title="Resize" onmousedown={(e) => saisir(e, w, 'resize')}>
			<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
				<path d="M11 3L3 11M11 7L7 11" stroke={ink.faint} stroke-width="1.3" stroke-linecap="round" />
			</svg>
		</div>
	</div>
{/each}

<style>
	/* Au-dessus de tout le reste de l'accueil : le shell garde ce cadre tel
	   que l'accueil le dessine, puis y met l'app. */
	.flottante {
		position: fixed;
		z-index: 50;
		box-sizing: border-box;
		border: 1px solid var(--hb-line-strong);
		/* Le même rayon que FloatFrame::RADIUS (shell). */
		border-radius: 14px;
		/* Le fond des apps (hb-app) : la poignée s'y fond. */
		background: var(--hb-bg);
		overflow: hidden;
	}
	.barre {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		box-sizing: border-box;
		height: calc(var(--barre) - 1px);
		padding: 0 0.3rem 0 0.6rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
		cursor: grab;
		user-select: none;
	}
	.nom {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
	}
	.bouton {
		display: grid;
		place-items: center;
		width: 1.6rem;
		height: 1.4rem;
		border: 0;
		border-radius: 0.4rem;
		background: none;
		cursor: pointer;
	}
	.bouton:hover {
		background: var(--hb-surface-strong);
	}
	/* FloatFrame::GRIP (16 px) : le shell laisse ce coin à l'accueil. */
	.poignee {
		position: absolute;
		right: 0;
		bottom: 0;
		width: 15px;
		height: 15px;
		display: grid;
		place-items: center;
		cursor: nwse-resize;
	}
</style>
