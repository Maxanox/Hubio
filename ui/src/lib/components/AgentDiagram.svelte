<script lang="ts">
	// Le schéma d'une mise en page d'agent (`<Diagram>` de #lib/view.ts) :
	// des boîtes rangées par niveaux de gauche à droite, reliées par des
	// flèches. L'agent ne donne que les boîtes et les liens ; les positions,
	// les tailles et le tracé sont calculés ici, sur une grille fixe.
	import { reposition, type Tag, type ViewNode } from '#lib/view.js';
	import ObjectChip from './ObjectChip.svelte';

	let { diagram, onthread }: { diagram: Tag; onthread?: (id: number) => void } = $props();

	// La grille, en pixels à 16 px de base ; tout est posé en rem.
	// Plus il y a de colonnes, plus elles se serrent : jusqu'à cinq tiennent
	// dans la colonne de lecture ; au-delà, le schéma défile.
	const schema = $derived(reposition(diagram));
	/** Largeur d'une boîte. */
	const L = $derived(schema.columns <= 3 ? 124 : schema.columns === 4 ? 112 : 96);
	/** Entre deux colonnes : la place d'une flèche et de son nom. */
	const GX = $derived(schema.columns <= 3 ? 60 : schema.columns === 4 ? 56 : 40);
	const H = 52; // hauteur d'une boîte
	const GY = 14; // entre deux rangs
	const width = $derived(Math.max(1, schema.columns) * (L + GX) - GX);
	const height = $derived(Math.max(1, schema.ranks) * (H + GY) - GY);
	const rem = (px: number) => `${px / 16}rem`;

	const places = $derived(
		new Map(
			schema.boxes.map((b) => {
				// Une colonne moins remplie est centrée en hauteur.
				const inside = schema.boxes.filter((o) => o.column === b.column).length;
				const decal = ((schema.ranks - inside) * (H + GY)) / 2;
				return [b.id, { x: b.column * (L + GX), y: decal + b.rank * (H + GY) }];
			})
		)
	);

	interface Line {
		x1: number;
		y1: number;
		x2: number;
		y2: number;
		length: number;
		angle: number;
		label: string;
	}

	const lines = $derived(
		schema.arrows.flatMap((f): Line[] => {
			const a = places.get(f.from);
			const b = places.get(f.to);
			if (!a || !b) return [];
			let x1: number, y1: number, x2: number, y2: number;
			if (b.x > a.x) {
				[x1, y1, x2, y2] = [a.x + L, a.y + H / 2, b.x, b.y + H / 2];
			} else if (b.x < a.x) {
				// Un retour : par le bas des boîtes, pour ne pas se confondre avec l'aller.
				[x1, y1, x2, y2] = [a.x, a.y + H * 0.78, b.x + L, b.y + H * 0.78];
			} else if (b.y > a.y) {
				[x1, y1, x2, y2] = [a.x + L / 2, a.y + H, b.x + L / 2, b.y];
			} else {
				[x1, y1, x2, y2] = [a.x + L / 2, a.y, b.x + L / 2, b.y + H];
			}
			const d = Math.hypot(x2 - x1, y2 - y1) || 1;
			const [ux, uy] = [(x2 - x1) / d, (y2 - y1) / d];
			return [{ x1, y1, x2, y2, length: d, angle: Math.atan2(uy, ux), label: f.label }];
		})
	);
</script>

{#snippet row(children: ViewNode[])}
	{#each children as e, i (i)}
		{#if e.type === 'text'}{e.text}{:else if e.type === 'object'}<ObjectChip object={e.object} {onthread} />{/if}
	{/each}
{/snippet}

{#if schema.boxes.length}
	<div class="defile">
		<div class="schema" style:width={rem(width)} style:height={rem(height)}>
			<!-- Des traits en CSS : Servo ne colore pas un tracé SVG depuis un jeton du thème. -->
			{#each lines as t, i (i)}
				<i
					class="line"
					style:left={rem(t.x1)}
					style:top={rem(t.y1)}
					style:width={rem(t.length)}
					style:transform="rotate({t.angle}rad)"
				></i>
			{/each}
			{#each lines as t, i (i)}
				{#if t.label}
					<span class="link" style:left={rem((t.x1 + t.x2) / 2)} style:top={rem((t.y1 + t.y2) / 2)}>{t.label}</span>
				{/if}
			{/each}
			{#each schema.boxes as b (b.id)}
				{@const p = places.get(b.id)}
				<div
					class="box"
					data-tone={b.tone}
					style:left={rem(p?.x ?? 0)}
					style:top={rem(p?.y ?? 0)}
					style:width={rem(L)}
					style:height={rem(H)}
				>
					{#if b.title}<span class="name">{b.title}</span>{/if}
					{#if b.text.length}<span class="detail">{@render row(b.text)}</span>{/if}
				</div>
			{/each}
		</div>
	</div>
{/if}

<style>
	.defile {
		overflow-x: auto;
		padding: 0.25rem 0;
	}
	.schema {
		position: relative;
		flex: none;
	}
	.line {
		position: absolute;
		height: 0;
		border-top: 1.25px solid var(--hb-text-3);
		transform-origin: 0 0;
	}
	/* La pointe, au bout du trait. */
	.line::after {
		content: '';
		position: absolute;
		right: 0;
		top: -0.25rem;
		margin-top: -0.6px;
		border-left: 0.4375rem solid var(--hb-text-3);
		border-top: 0.25rem solid transparent;
		border-bottom: 0.25rem solid transparent;
	}
	.link {
		position: absolute;
		transform: translate(-50%, -50%);
		max-width: 3.5rem;
		padding: 0 0.1875rem;
		background: var(--hb-bg);
		color: var(--hb-text-2);
		font-size: 0.6875rem;
		line-height: 1.3;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.box {
		position: absolute;
		display: flex;
		flex-direction: column;
		justify-content: center;
		gap: 0.0625rem;
		padding: 0.25rem 0.5rem;
		border: 1px solid var(--hb-line-strong);
		border-radius: var(--hb-radius-sm);
		background: var(--hb-panel);
		text-align: center;
		overflow: hidden;
	}
	.box[data-tone='accent'] {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.box[data-tone='ok'] {
		border-color: var(--hb-ok);
	}
	.box[data-tone='warn'] {
		border-color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.box[data-tone='danger'] {
		border-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.name {
		color: var(--hb-text);
		font-size: var(--hb-text-xs);
		font-weight: 600;
		line-height: 1.25;
		max-height: 2.5em;
		overflow: hidden;
		overflow-wrap: anywhere;
	}
	.detail {
		color: var(--hb-text-2);
		font-size: 0.6875rem;
		line-height: 1.35;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
