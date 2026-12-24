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
	import { windows } from '#lib/floating.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import type { FloatFrame, WindowInfo } from '#lib';
	import { ink } from '#lib/palette.svelte.js';
	import AppIcon from './AppIcon.svelte';
	import Maximize2Icon from '@lucide/svelte/icons/maximize-2';
	import XIcon from '@lucide/svelte/icons/x';

	/** La zone qu'une fenêtre ne quitte jamais tout à fait : on garde
	 *  toujours de quoi attraper sa barre. */
	const GRIP = 80;

	function frame(w: WindowInfo): FloatFrame {
		return windows.gesture[w.id] ?? w.floating!;
	}

	type Gesture = { id: number; mode: 'move' | 'resize'; x: number; y: number; depart: FloatFrame };
	let gesture: Gesture | null = null;

	function grab(event: MouseEvent, w: WindowInfo, mode: Gesture['mode']) {
		if (event.button !== 0) return;
		// Un bouton de la barre garde son clic.
		if ((event.target as Element).closest('button')) return;
		event.preventDefault();
		gesture = { id: w.id, mode, x: event.clientX, y: event.clientY, depart: { ...frame(w) } };
	}

	function moveBy(event: MouseEvent) {
		if (!gesture) return;
		const dx = event.clientX - gesture.x;
		const dy = event.clientY - gesture.y;
		const d = gesture.depart;
		const W = window.innerWidth;
		const H = window.innerHeight;
		let next: FloatFrame;
		if (gesture.mode === 'move') {
			next = {
				...d,
				x: Math.min(Math.max(d.x + dx, GRIP - d.width), W - GRIP),
				y: Math.min(Math.max(d.y + dy, 0), H - d.bar)
			};
		} else {
			next = {
				...d,
				width: Math.min(Math.max(d.width + dx, 120), W - d.x),
				height: Math.min(Math.max(d.height + dy, d.bar + 60), H - d.y)
			};
		}
		windows.reposition(gesture.id, next);
	}

	function drop() {
		if (!gesture) return;
		const id = gesture.id;
		gesture = null;
		windows.drop(id);
	}

	async function enlarge(w: WindowInfo) {
		await windows.bringBack(w.id);
		goto(resolve('/app') + '?id=' + encodeURIComponent(w.app_id));
	}
</script>

<svelte:window onmousemove={moveBy} onmouseup={drop} />

<!-- Hubio ouvert par-dessus tout (Super+K) : le shell cache les apps qui flottent. -->
{#each session.modal ? [] : windows.floating as w (w.id)}
	{@const c = frame(w)}
	<div
		class="floating"
		style:left="{c.x}px"
		style:top="{c.y}px"
		style:width="{c.width}px"
		style:height="{c.height}px"
		style:--bar="{c.bar}px"
	>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="bar" onmousedown={(e) => grab(e, w, 'move')}>
			<AppIcon id={w.app_id} kind="app" size="xs" />
			<span class="name">{w.title}</span>
			<button class="button" title="Back to full size" onclick={() => enlarge(w)}>
				<Maximize2Icon class="size-3.5" color={ink.muted} />
			</button>
			<button class="button" title="Close {w.title}" onclick={() => windows.close(w.id)}>
				<XIcon class="size-3.5" color={ink.muted} />
			</button>
		</div>
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="handle" title="Resize" onmousedown={(e) => grab(e, w, 'resize')}>
			<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
				<path d="M11 3L3 11M11 7L7 11" stroke={ink.faint} stroke-width="1.3" stroke-linecap="round" />
			</svg>
		</div>
	</div>
{/each}

<style>
	/* Au-dessus de tout le reste de l'accueil : le shell garde ce cadre tel
	   que l'accueil le dessine, puis y met l'app. */
	.floating {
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
	.bar {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		box-sizing: border-box;
		height: calc(var(--bar) - 1px);
		padding: 0 0.3rem 0 0.6rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-menu);
		cursor: grab;
		user-select: none;
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		font-size: var(--hb-text-sm);
		font-weight: 500;
		color: var(--hb-text);
	}
	.button {
		display: grid;
		place-items: center;
		width: 1.6rem;
		height: 1.4rem;
		border: 0;
		border-radius: 0.4rem;
		background: none;
		cursor: pointer;
	}
	.button:hover {
		background: var(--hb-surface-strong);
	}
	/* FloatFrame::GRIP (16 px) : le shell laisse ce coin à l'accueil. */
	.handle {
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
