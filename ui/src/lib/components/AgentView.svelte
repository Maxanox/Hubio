<script lang="ts">
	// Une petite mise en page posée par un agent dans sa réponse : le bloc
	// `<View>` de #lib/view.ts, déjà lu et validé (liste fermée, tailles
	// bornées). Chaque balise est rendue par l'OS : l'agent ne fournit ni
	// HTML, ni style, ni comportement.
	import type { ViewNode } from '#lib/view.js';
	import ObjectChip from './ObjectChip.svelte';
	import AgentChart from './AgentChart.svelte';
	import AgentDiagram from './AgentDiagram.svelte';
	import AgentView from './AgentView.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';

	let { viewNode, onthread }: { viewNode: ViewNode; onthread?: (id: number) => void } = $props();

	const tone = (n: ViewNode) => (n.type === 'tag' ? String(n.attributes.tone ?? 'neutral') : 'neutral');
</script>

{#snippet row(children: ViewNode[])}
	{#each children as e, i (i)}
		{#if e.type === 'text'}{e.text}{:else if e.type === 'object'}<ObjectChip object={e.object} {onthread} />{/if}
	{/each}
{/snippet}

{#snippet blocks(children: ViewNode[])}
	{#each children as e, i (i)}
		{#if e.type === 'text'}
			<p class="text">{e.text}</p>
		{:else if e.type === 'object'}
			<div><ObjectChip object={e.object} {onthread} /></div>
		{:else}
			<AgentView viewNode={e} {onthread} />
		{/if}
	{/each}
{/snippet}

{#if viewNode.type === 'tag'}
	{@const a = viewNode.attributes}
	{#if viewNode.name === 'View'}
		<div class="view">{@render blocks(viewNode.children)}</div>
	{:else if viewNode.name === 'Row'}
		<div class="line">{@render blocks(viewNode.children)}</div>
	{:else if viewNode.name === 'Column'}
		<div class="column">{@render blocks(viewNode.children)}</div>
	{:else if viewNode.name === 'Grid'}
		<div class="tile-grid" style:grid-template-columns="repeat({Number(a.columns ?? 2)}, minmax(0, 1fr))">
			{@render blocks(viewNode.children)}
		</div>
	{:else if viewNode.name === 'Card'}
		<section class="card">
			{#if a.title}
				<h4 class="card-title"><i class="point" data-tone={tone(viewNode)}></i>{a.title}</h4>
			{/if}
			{@render blocks(viewNode.children)}
		</section>
	{:else if viewNode.name === 'Heading'}
		<h4 class="title">{@render row(viewNode.children)}</h4>
	{:else if viewNode.name === 'Text'}
		<p class="text" class:subtle={a.tone === 'muted'}>{@render row(viewNode.children)}</p>
	{:else if viewNode.name === 'Badge'}
		<span class="badge" data-tone={tone(viewNode)}>{@render row(viewNode.children)}</span>
	{:else if viewNode.name === 'Meter'}
		{@const v = Number(a.value ?? 0)}
		<div class="gauge">
			{#if a.label}
				<div class="gauge-head"><span>{a.label}</span><span class="gauge-value">{Math.round(v)} %</span></div>
			{/if}
			<div class="track"><i data-tone={tone(viewNode)} style:transform="scaleX({v / 100})"></i></div>
		</div>
	{:else if viewNode.name === 'Stat'}
		<div class="figure">
			<strong>{a.value ?? ''}</strong>
			{#if a.label}<span>{a.label}</span>{/if}
		</div>
	{:else if viewNode.name === 'Steps'}
		<ul class="steps">
			{#each viewNode.children as e, i (i)}
				{#if e.type === 'tag' && e.name === 'Step'}
					{@const status = String(e.attributes.state ?? 'todo')}
					<li data-status={status}>
						<i class="mark">{#if status === 'done'}<CheckIcon class="size-2.5" />{/if}</i>
						<div>
							{#if e.attributes.title}<span class="step-title">{e.attributes.title}</span>{/if}
							{#if e.children.length}<span class="step-text">{@render row(e.children)}</span>{/if}
						</div>
					</li>
				{/if}
			{/each}
		</ul>
	{:else if viewNode.name === 'Diagram'}
		<AgentDiagram diagram={viewNode} {onthread} />
	{:else if viewNode.name === 'Chart'}
		<AgentChart chart={viewNode} />
	{/if}
{/if}

<style>
	.view {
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
	.line {
		display: flex;
		flex-wrap: wrap;
		gap: 0.625rem;
		align-items: stretch;
	}
	.line > :global(*) {
		flex: 1 1 9rem;
		min-width: 0;
	}
	.line > :global(.badge) {
		flex: none;
	}
	.column {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		min-width: 0;
	}
	.tile-grid {
		display: grid;
		gap: 0.625rem;
	}
	.tile-grid > :global(*) {
		min-width: 0;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		padding: 0.75rem 0.875rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		min-width: 0;
	}
	.card-title,
	.title {
		display: flex;
		align-items: center;
		gap: 0.4375rem;
		margin: 0;
		font-size: var(--hb-text-sm);
		font-weight: 600;
		color: var(--hb-text);
	}
	.title {
		font-size: var(--hb-text-md);
	}
	.point {
		flex: none;
		width: 0.4375rem;
		height: 0.4375rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.text {
		margin: 0;
		color: var(--hb-text);
		overflow-wrap: anywhere;
	}
	.text.subtle {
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
	.badge[data-tone='accent'] {
		color: var(--hb-accent);
		background: var(--hb-accent-soft);
		border-color: transparent;
	}
	.badge[data-tone='ok'] {
		color: var(--hb-ok);
	}
	.badge[data-tone='warn'] {
		color: var(--hb-warn);
		background: var(--hb-warn-soft);
		border-color: transparent;
	}
	.badge[data-tone='danger'] {
		color: var(--hb-danger);
		background: var(--hb-danger-soft);
		border-color: transparent;
	}
	.point[data-tone='accent'],
	.track > i[data-tone='accent'],
	.track > i[data-tone='neutral'] {
		background: var(--hb-accent);
	}
	.point[data-tone='ok'],
	.track > i[data-tone='ok'] {
		background: var(--hb-ok);
	}
	.point[data-tone='warn'],
	.track > i[data-tone='warn'] {
		background: var(--hb-warn);
	}
	.point[data-tone='danger'],
	.track > i[data-tone='danger'] {
		background: var(--hb-danger);
	}
	.gauge {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		min-width: 0;
	}
	.gauge-head {
		display: flex;
		justify-content: space-between;
		gap: 0.5rem;
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
	.gauge-value {
		font-variant-numeric: tabular-nums;
	}
	.track {
		height: 0.375rem;
		border-radius: 999px;
		background: var(--hb-surface-strong);
		overflow: hidden;
	}
	.track > i {
		display: block;
		height: 100%;
		border-radius: 999px;
		transform-origin: left center;
		transition: transform var(--hb-move-3) var(--hb-ease-out);
	}
	.figure {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.figure > strong {
		font-size: 1.375rem;
		font-weight: 600;
		line-height: 1.25;
		letter-spacing: -0.01em;
		color: var(--hb-text);
		font-variant-numeric: tabular-nums;
	}
	.figure > span {
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
	.steps {
		display: flex;
		flex-direction: column;
		gap: 0.4375rem;
		margin: 0;
		padding: 0;
		list-style: none !important;
	}
	.steps > li {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		list-style: none !important;
	}
	.steps > li > div {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.mark {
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
	li[data-status='active'] > .mark {
		border: 1.5px solid var(--hb-accent);
		box-shadow: inset 0 0 0 0.1875rem var(--hb-bg), inset 0 0 0 1rem var(--hb-accent);
	}
	li[data-status='done'] > .mark {
		border: none;
		background: var(--hb-ok);
	}
	.step-title {
		color: var(--hb-text);
		font-weight: 500;
	}
	li[data-status='todo'] .step-title {
		color: var(--hb-text-2);
	}
	.step-text {
		color: var(--hb-text-2);
		font-size: var(--hb-text-xs);
	}
</style>
