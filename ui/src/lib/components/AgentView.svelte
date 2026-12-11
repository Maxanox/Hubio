<script lang="ts">
	// Une petite mise en page posée par un agent dans sa réponse : le bloc
	// `<View>` de #lib/view.ts, déjà lu et validé (liste fermée, tailles
	// bornées). Chaque balise est rendue par l'OS : l'agent ne fournit ni
	// HTML, ni style, ni comportement.
	import type { Noeud } from '#lib/view.js';
	import Objet from './Objet.svelte';
	import AgentDiagram from './AgentDiagram.svelte';
	import AgentView from './AgentView.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';

	let { noeud, onthread }: { noeud: Noeud; onthread?: (id: number) => void } = $props();

	const ton = (n: Noeud) => (n.type === 'balise' ? String(n.attributs.tone ?? 'neutral') : 'neutral');
</script>

{#snippet ligne(enfants: Noeud[])}
	{#each enfants as e, i (i)}
		{#if e.type === 'texte'}{e.texte}{:else if e.type === 'objet'}<Objet objet={e.objet} {onthread} />{/if}
	{/each}
{/snippet}

{#snippet blocs(enfants: Noeud[])}
	{#each enfants as e, i (i)}
		{#if e.type === 'texte'}
			<p class="texte">{e.texte}</p>
		{:else if e.type === 'objet'}
			<div><Objet objet={e.objet} {onthread} /></div>
		{:else}
			<AgentView noeud={e} {onthread} />
		{/if}
	{/each}
{/snippet}

{#if noeud.type === 'balise'}
	{@const a = noeud.attributs}
	{#if noeud.nom === 'View'}
		<div class="vue">{@render blocs(noeud.enfants)}</div>
	{:else if noeud.nom === 'Row'}
		<div class="rangee">{@render blocs(noeud.enfants)}</div>
	{:else if noeud.nom === 'Column'}
		<div class="colonne">{@render blocs(noeud.enfants)}</div>
	{:else if noeud.nom === 'Grid'}
		<div class="grille" style:grid-template-columns="repeat({Number(a.columns ?? 2)}, minmax(0, 1fr))">
			{@render blocs(noeud.enfants)}
		</div>
	{:else if noeud.nom === 'Card'}
		<section class="carte">
			{#if a.title}
				<h4 class="titre-carte"><i class="point" data-ton={ton(noeud)}></i>{a.title}</h4>
			{/if}
			{@render blocs(noeud.enfants)}
		</section>
	{:else if noeud.nom === 'Heading'}
		<h4 class="titre">{@render ligne(noeud.enfants)}</h4>
	{:else if noeud.nom === 'Text'}
		<p class="texte" class:discret={a.tone === 'muted'}>{@render ligne(noeud.enfants)}</p>
	{:else if noeud.nom === 'Badge'}
		<span class="badge" data-ton={ton(noeud)}>{@render ligne(noeud.enfants)}</span>
	{:else if noeud.nom === 'Meter'}
		{@const v = Number(a.value ?? 0)}
		<div class="jauge">
			{#if a.label}
				<div class="jauge-tete"><span>{a.label}</span><span class="jauge-valeur">{Math.round(v)} %</span></div>
			{/if}
			<div class="piste"><i data-ton={ton(noeud)} style:transform="scaleX({v / 100})"></i></div>
		</div>
	{:else if noeud.nom === 'Stat'}
		<div class="chiffre">
			<strong>{a.value ?? ''}</strong>
			{#if a.label}<span>{a.label}</span>{/if}
		</div>
	{:else if noeud.nom === 'Steps'}
		<ul class="etapes">
			{#each noeud.enfants as e, i (i)}
				{#if e.type === 'balise' && e.nom === 'Step'}
					{@const etat = String(e.attributs.state ?? 'todo')}
					<li data-etat={etat}>
						<i class="marque">{#if etat === 'done'}<CheckIcon class="size-2.5" />{/if}</i>
						<div>
							{#if e.attributs.title}<span class="etape-titre">{e.attributs.title}</span>{/if}
							{#if e.enfants.length}<span class="etape-texte">{@render ligne(e.enfants)}</span>{/if}
						</div>
					</li>
				{/if}
			{/each}
		</ul>
	{:else if noeud.nom === 'Diagram'}
		<AgentDiagram diagramme={noeud} {onthread} />
	{/if}
{/if}

<style>
	.vue {
		display: flex;
		flex-direction: column;
		gap: 0.625rem;
		margin: 0.5rem 0;
		font-size: var(--hb-text-sm);
		line-height: 1.5;
		/* Une mise en page reste petite : au-delà, elle défile. */
		max-height: 32rem;
		overflow: auto;
	}
	.rangee {
		display: flex;
		flex-wrap: wrap;
		gap: 0.625rem;
		align-items: stretch;
	}
	.rangee > :global(*) {
		flex: 1 1 9rem;
		min-width: 0;
	}
	.rangee > :global(.badge) {
		flex: none;
	}
	.colonne {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		min-width: 0;
	}
	.grille {
		display: grid;
		gap: 0.625rem;
	}
	.grille > :global(*) {
		min-width: 0;
	}
	.carte {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem 0.875rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		min-width: 0;
	}
	.titre-carte,
	.titre {
		display: flex;
		align-items: center;
		gap: 0.4375rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 600;
		color: var(--hb-text);
	}
	.titre {
		font-size: var(--hb-text-md);
	}
	.point {
		flex: none;
		width: 0.4375rem;
		height: 0.4375rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.texte {
		margin: 0;
		color: var(--hb-text);
		overflow-wrap: anywhere;
	}
	.texte.discret {
		color: var(--hb-text-2);
	}
	.badge {
		display: inline-flex;
		align-items: center;
		align-self: flex-start;
		padding: 0.0625rem 0.5rem;
		border-radius: 999px;
		border: 1px solid var(--hb-line);
		background: var(--hb-surface);
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
		font-weight: 500;
		white-space: nowrap;
	}
	.badge[data-ton='accent'] {
		color: var(--hb-accent);
		background: var(--hb-accent-soft);
		border-color: transparent;
	}
	.badge[data-ton='ok'] {
		color: var(--hb-ok);
	}
	.badge[data-ton='warn'] {
		color: var(--hb-warn);
		background: var(--hb-warn-soft);
		border-color: transparent;
	}
	.badge[data-ton='danger'] {
		color: var(--hb-danger);
		background: var(--hb-danger-soft);
		border-color: transparent;
	}
	.point[data-ton='accent'],
	.piste > i[data-ton='accent'],
	.piste > i[data-ton='neutral'] {
		background: var(--hb-accent);
	}
	.point[data-ton='ok'],
	.piste > i[data-ton='ok'] {
		background: var(--hb-ok);
	}
	.point[data-ton='warn'],
	.piste > i[data-ton='warn'] {
		background: var(--hb-warn);
	}
	.point[data-ton='danger'],
	.piste > i[data-ton='danger'] {
		background: var(--hb-danger);
	}
	.jauge {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		min-width: 0;
	}
	.jauge-tete {
		display: flex;
		justify-content: space-between;
		gap: 0.5rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
	.jauge-valeur {
		font-variant-numeric: tabular-nums;
	}
	.piste {
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.piste > i {
		display: block;
		height: 100%;
		border-radius: 999px;
		transform-origin: left center;
		transition: transform var(--hb-move-3) var(--hb-ease-out);
	}
	.chiffre {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.chiffre > strong {
		font-size: 1.375rem;
		font-weight: 600;
		line-height: 1.25;
		letter-spacing: -0.01em;
		color: var(--hb-text);
		font-variant-numeric: tabular-nums;
	}
	.chiffre > span {
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
	.etapes {
		display: flex;
		flex-direction: column;
		gap: 0.4375rem;
		margin: 0;
		padding: 0;
		list-style: none !important;
	}
	.etapes > li {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		list-style: none !important;
	}
	.etapes > li > div {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.marque {
		flex: none;
		display: grid;
		place-items: center;
		width: 0.9375rem;
		height: 0.9375rem;
		margin-top: 0.1875rem;
		border-radius: 50%;
		border: 1.5px dashed var(--hb-text-3);
		color: var(--hb-on-light);
	}
	li[data-etat='active'] > .marque {
		border: 1.5px solid var(--hb-accent);
		box-shadow: inset 0 0 0 0.1875rem var(--hb-bg), inset 0 0 0 1rem var(--hb-accent);
	}
	li[data-etat='done'] > .marque {
		border: none;
		background: var(--hb-ok);
	}
	.etape-titre {
		color: var(--hb-text);
		font-weight: 500;
	}
	li[data-etat='todo'] .etape-titre {
		color: var(--hb-text-2);
	}
	.etape-texte {
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
</style>
