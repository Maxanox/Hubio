<script lang="ts">
	// Le schéma d'une mise en page d'agent (`<Diagram>` de #lib/view.ts) :
	// des boîtes rangées par niveaux de gauche à droite, reliées par des
	// flèches. L'agent ne donne que les boîtes et les liens ; les positions,
	// les tailles et le tracé sont calculés ici, sur une grille fixe.
	import { placer, type Balise, type Noeud } from '#lib/view.js';
	import Objet from './Objet.svelte';

	let { diagramme, onthread }: { diagramme: Balise; onthread?: (id: number) => void } = $props();

	// La grille, en pixels à 16 px de base ; tout est posé en rem.
	// Plus il y a de colonnes, plus elles se serrent : jusqu'à cinq tiennent
	// dans la colonne de lecture ; au-delà, le schéma défile.
	const schema = $derived(placer(diagramme));
	/** Largeur d'une boîte. */
	const L = $derived(schema.colonnes <= 3 ? 124 : schema.colonnes === 4 ? 112 : 96);
	/** Entre deux colonnes : la place d'une flèche et de son nom. */
	const GX = $derived(schema.colonnes <= 3 ? 60 : schema.colonnes === 4 ? 56 : 40);
	const H = 52; // hauteur d'une boîte
	const GY = 14; // entre deux rangs
	const largeur = $derived(Math.max(1, schema.colonnes) * (L + GX) - GX);
	const hauteur = $derived(Math.max(1, schema.rangs) * (H + GY) - GY);
	const rem = (px: number) => `${px / 16}rem`;

	const places = $derived(
		new Map(
			schema.boites.map((b) => {
				// Une colonne moins remplie est centrée en hauteur.
				const dans = schema.boites.filter((o) => o.colonne === b.colonne).length;
				const decal = ((schema.rangs - dans) * (H + GY)) / 2;
				return [b.id, { x: b.colonne * (L + GX), y: decal + b.rang * (H + GY) }];
			})
		)
	);

	interface Trait {
		x1: number;
		y1: number;
		x2: number;
		y2: number;
		longueur: number;
		angle: number;
		label: string;
	}

	const traits = $derived(
		schema.fleches.flatMap((f): Trait[] => {
			const a = places.get(f.de);
			const b = places.get(f.vers);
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
			return [{ x1, y1, x2, y2, longueur: d, angle: Math.atan2(uy, ux), label: f.label }];
		})
	);
</script>

{#snippet ligne(enfants: Noeud[])}
	{#each enfants as e, i (i)}
		{#if e.type === 'texte'}{e.texte}{:else if e.type === 'objet'}<Objet objet={e.objet} {onthread} />{/if}
	{/each}
{/snippet}

{#if schema.boites.length}
	<div class="defile">
		<div class="schema" style:width={rem(largeur)} style:height={rem(hauteur)}>
			<!-- Des traits en CSS : Servo ne colore pas un tracé SVG depuis un jeton du thème. -->
			{#each traits as t, i (i)}
				<i
					class="trait"
					style:left={rem(t.x1)}
					style:top={rem(t.y1)}
					style:width={rem(t.longueur)}
					style:transform="rotate({t.angle}rad)"
				></i>
			{/each}
			{#each traits as t, i (i)}
				{#if t.label}
					<span class="lien" style:left={rem((t.x1 + t.x2) / 2)} style:top={rem((t.y1 + t.y2) / 2)}>{t.label}</span>
				{/if}
			{/each}
			{#each schema.boites as b (b.id)}
				{@const p = places.get(b.id)}
				<div
					class="boite"
					data-ton={b.ton}
					style:left={rem(p?.x ?? 0)}
					style:top={rem(p?.y ?? 0)}
					style:width={rem(L)}
					style:height={rem(H)}
				>
					{#if b.titre}<span class="nom">{b.titre}</span>{/if}
					{#if b.texte.length}<span class="detail">{@render ligne(b.texte)}</span>{/if}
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
	.trait {
		position: absolute;
		height: 0;
		border-top: 1.25px solid var(--hb-text-3);
		transform-origin: 0 0;
	}
	/* La pointe, au bout du trait. */
	.trait::after {
		content: '';
		position: absolute;
		right: 0;
		top: -0.25rem;
		margin-top: -0.6px;
		border-left: 0.4375rem solid var(--hb-text-3);
		border-top: 0.25rem solid transparent;
		border-bottom: 0.25rem solid transparent;
	}
	.lien {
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
	.boite {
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
	.boite[data-ton='accent'] {
		border-color: var(--hb-accent);
		background: var(--hb-accent-soft);
	}
	.boite[data-ton='ok'] {
		border-color: var(--hb-ok);
	}
	.boite[data-ton='warn'] {
		border-color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.boite[data-ton='danger'] {
		border-color: var(--hb-danger);
		background: var(--hb-danger-soft);
	}
	.nom {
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
