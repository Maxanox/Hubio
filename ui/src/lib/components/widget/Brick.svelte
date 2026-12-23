<script lang="ts">
	// Une brique d'un widget, et ses enfants. Le cœur a vérifié l'arbre
	// (types, bornes, contraste) : ici on le dessine, en HTML et SVG simples,
	// ce que Servo sait rendre (pas de -webkit-line-clamp ni d'aspect-ratio).
	import Brick from './Brick.svelte';
	import { ICONS } from './icons.js';
	import { frame, flex, WEIGHTS, time, type Painter, type WidgetNode } from './widget.js';
	import { n as number } from '#lib/svg-number.js';

	let { node, now, paint }: { node: WidgetNode; now: number; paint: Painter } = $props();

	const num = (k: string, d: number) => (typeof node[k] === 'number' ? (node[k] as number) : d);
	const kids = $derived(node.children ?? []);

	// Le texte : une ligne coupée par « … », ou plusieurs lignes bornées en hauteur.
	function text(n: WidgetNode): string {
		const size = typeof n.size === 'number' ? n.size : 15;
		const lines = typeof n.lines === 'number' ? n.lines : 0;
		const s = [
			`font-size: ${size}px`,
			`line-height: ${size >= 28 ? 1.1 : 1.25}`,
			`font-weight: ${WEIGHTS[(n.weight as string) ?? 'regular'] ?? 400}`,
			`color: ${paint.color(n.color)}`,
			`text-align: ${n.align === 'end' ? 'right' : n.align === 'center' ? 'center' : 'left'}`
		];
		if (n.font === 'mono') s.push('font-family: var(--hb-font-mono)');
		if (n.tabular) s.push('font-variant-numeric: tabular-nums');
		if (n.strike) s.push('text-decoration: line-through');
		if (lines === 1) s.push('white-space: nowrap', 'overflow: hidden', 'text-overflow: ellipsis');
		else if (lines > 1) s.push(`max-height: ${(lines * size * (size >= 28 ? 1.1 : 1.25)).toFixed(1)}px`, 'overflow: hidden');
		return s.join('; ');
	}

	// Un tracé : ses pas, du cadre 0..1 au viewBox 0..100.
	// Le cœur a vérifié les pas ; on ne garde quand même que M L Q C Z et
	// des nombres finis (une carte relue d'un vieux fichier, par exemple).
	function trace(d: unknown): string {
		if (!Array.isArray(d)) return '';
		return d
			.filter((s): s is unknown[] => Array.isArray(s) && ['M', 'L', 'Q', 'C', 'Z'].includes(s[0] as string))
			.map(([c, ...p]) => c + p.map((x) => (Number.isFinite(x) ? ((x as number) * 100).toFixed(2) : '0')).join(' '))
			.join(' ');
	}

	// Un graphique : les valeurs ramenées entre 0 et 1.
	const series = $derived.by(() => {
		if (node.type !== 'chart') return [];
		const d = node.data as number[];
		const lo = typeof node.min === 'number' ? node.min : Math.min(0, ...d);
		const hi = typeof node.max === 'number' ? node.max : Math.max(...d);
		const span = hi - lo || 1;
		return d.map((v) => Math.max(0, Math.min(1, (v - lo) / span)));
	});
	const row = $derived(
		series.map((v, i) => `${((i / Math.max(1, series.length - 1)) * 100).toFixed(2)},${(100 - v * 100).toFixed(2)}`).join(' ')
	);
	const id = number();
	// Une brique qu'on touche : `a:<action>` ou `i:<repère>`, lu par
	// Widget.svelte au clic (un seul écouteur pour tout le widget).
	const shortcutKey = $derived(
		typeof node.action === 'string' ? 'a:' + node.action : typeof node.item === 'string' ? 'i:' + node.item : undefined
	);
	const figure = (v: number) => v.toLocaleString('en-GB', { maximumFractionDigits: 2 });
</script>

{#if node.type === 'stack'}
	{@const dir = node.dir ?? 'v'}
	{#if dir === 'z'}
		<div class="z" style="{frame(paint, node)}" data-hit={shortcutKey}>
			{#each kids as c, i (i)}
				<div class="layer" style="place-self: {flex(node.align ?? 'center')}"><Brick node={c} {now} {paint} /></div>
			{/each}
		</div>
	{:else}
		<div
			class="stack"
			data-hit={shortcutKey}
			style="flex-direction: {dir === 'h' ? 'row' : 'column'}; gap: {num('gap', 0)}px; align-items: {flex(node.align ?? 'stretch')}; justify-content: {flex(node.justify ?? 'start')}; {frame(paint, node)}"
		>
			{#each kids as c, i (i)}<Brick node={c} {now} {paint} />{/each}
		</div>
	{/if}
{:else if node.type === 'grid'}
	<div class="tile-grid" data-hit={shortcutKey} style="grid-template-columns: repeat({num('columns', 2)}, minmax(0, 1fr)); gap: {num('gap', 0)}px; {frame(paint, node)}">
		{#each kids as c, i (i)}<Brick node={c} {now} {paint} />{/each}
	</div>
{:else if node.type === 'spacer'}
	<div style="flex: {num('grow', 1)} 1 0; {frame(paint, node)}" data-hit={shortcutKey}></div>
{:else if node.type === 'text'}
	<span class="text" style="{text(node)}; {frame(paint, node)}" data-hit={shortcutKey}>{node.text}</span>
{:else if node.type === 'time'}
	<span class="text" style="{text(node)}; {frame(paint, node)}" data-hit={shortcutKey}>{time(node.at as number, node.style ?? 'countdown', now)}</span>
{:else if node.type === 'icon'}
	{@const Icon = ICONS[node.name as string]}
	<span class="icon" style={frame(paint, node)} data-hit={shortcutKey}>
		{#if Icon}<Icon size={num('size', 20)} color={paint.color(node.color)} data-n={id} />{/if}
	</span>
{:else if node.type === 'shape'}
	<div
		data-hit={shortcutKey}
		style="background: {paint.fill(node.fill) ?? 'transparent'}; {node.stroke ? `border: ${num('stroke_width', 1)}px solid ${paint.color(node.stroke)};` : ''} border-radius: {node.shape === 'circle' ? '50%' : node.shape === 'capsule' ? '9999px' : '0'}; box-sizing: border-box; {frame(paint, node, { width: '100%', height: '100%' })}"
	></div>
{:else if node.type === 'path'}
	<svg class="trace" data-hit={shortcutKey} viewBox="0 0 100 100" preserveAspectRatio="none" style={frame(paint, node, { width: '100%', height: '100%' })} data-n={id}>
		<path
			d={trace(node.d)}
			fill={node.fill ? paint.color(node.fill) : 'none'}
			stroke={node.stroke ? paint.color(node.stroke) : 'none'}
			stroke-width={num('stroke_width', 2)}
			stroke-linecap={(node.cap as 'round' | 'butt' | 'square') ?? 'round'}
			stroke-linejoin="round"
			stroke-dasharray={Array.isArray(node.dash) ? node.dash.join(' ') : undefined}
			vector-effect="non-scaling-stroke"
		/>
	</svg>
{:else if node.type === 'ring'}
	{@const size = num('size', 64)}
	{@const thickness = num('thickness', 6)}
	{@const r = (size - thickness) / 2}
	{@const turn = 2 * Math.PI * r}
	<div class="ring-gauge" data-hit={shortcutKey} style="width: {size}px; height: {size}px; {frame(paint, node)}">
		<svg width={size} height={size} viewBox="0 0 {size} {size}" data-n={id}>
			<circle cx={size / 2} cy={size / 2} {r} fill="none" stroke={paint.color(node.track, 'surface-strong')} stroke-width={thickness} />
			<circle
				cx={size / 2}
				cy={size / 2}
				{r}
				fill="none"
				stroke={paint.color(node.color, 'accent')}
				stroke-width={thickness}
				stroke-linecap="round"
				stroke-dasharray="{(num('value', 0) * turn).toFixed(2)} {turn.toFixed(2)}"
				transform="rotate(-90 {size / 2} {size / 2})"
			/>
		</svg>
		{#if kids.length > 0}
			<div class="center">{#each kids as c, i (i)}<Brick node={c} {now} {paint} />{/each}</div>
		{/if}
	</div>
{:else if node.type === 'bar'}
	{@const thickness = num('thickness', 6)}
	<div class="track" data-hit={shortcutKey} style="height: {thickness}px; background: {paint.fill(node.track, 'surface-strong')}; {frame(paint, node)}">
		<div style="width: {(num('value', 0) * 100).toFixed(1)}%; height: 100%; border-radius: 9999px; background: {paint.fill(node.color, 'accent')}"></div>
	</div>
{:else if node.type === 'chart'}
	{@const labels = (node.labels as string[] | undefined) ?? []}
	{@const c = paint.color(node.color, 'accent')}
	<div class="chart" data-hit={shortcutKey} style={frame(paint, node, { height: '100%' })}>
		{#if (node.kind ?? 'bars') === 'bars'}
			<div class="bars">
				{#each series as v, i (i)}
					<div class="column" style="opacity: {typeof node.highlight === 'number' && node.highlight !== i ? 0.45 : 1}">
						{#if node.values}<span class="value" style="color: {paint.color('muted')}">{figure((node.data as number[])[i])}</span>{/if}
						<div class="bar" style="height: {Math.max(2, v * 100).toFixed(1)}%; background: {paint.fill(node.color) ?? c}"></div>
					</div>
				{/each}
			</div>
		{:else}
			<!-- Servo donne à un <svg> en flex sa taille intrinsèque : il remplit
			     une boîte placée en absolu. -->
			<div class="curve-frame">
				<svg class="curve" width="100%" height="100%" viewBox="0 0 100 100" preserveAspectRatio="none" data-n={id}>
					{#if node.kind === 'area'}
						<polygon points="0,100 {row} 100,100" fill={c} fill-opacity="0.22" />
					{/if}
					<polyline points={row} fill="none" stroke={c} stroke-width="2" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke" />
				</svg>
			</div>
		{/if}
		{#if labels.length > 0}
			<div class="ticks">
				{#each labels as l, i (i)}<span style="color: {paint.color('muted')}">{l}</span>{/each}
			</div>
		{/if}
	</div>
{:else if node.type === 'dots'}
	{@const data = node.data as (number | null)[]}
	{@const full = paint.color(node.color, 'accent')}
	{@const empty = paint.color(node.empty, 'surface-strong')}
	<div class="points" data-hit={shortcutKey} style="grid-template-columns: repeat({num('columns', Math.min(7, data.length))}, minmax(0, 1fr)); gap: {num('gap', 3)}px; {frame(paint, node)}">
		{#each data as v, i (i)}
			<span class="case">
				{#if v !== null}
					<span
						class="mark"
						style="background: {v > 0 ? full : empty}; opacity: {v > 0 ? Math.max(0.3, v) : 1}; border-radius: {node.shape === 'square' ? '22%' : '50%'}; {node.today === i ? 'box-shadow: 0 0 0 2px ' + paint.color('text') + ';' : ''}"
					></span>
				{/if}
			</span>
		{/each}
	</div>
{/if}

<style>
	[data-hit] {
		cursor: pointer;
	}
	.stack {
		display: flex;
		min-width: 0;
		min-height: 0;
		box-sizing: border-box;
	}
	.z {
		display: grid;
		min-width: 0;
		box-sizing: border-box;
	}
	.layer {
		grid-area: 1 / 1;
		display: flex;
		min-width: 0;
	}
	.tile-grid {
		display: grid;
		min-width: 0;
		box-sizing: border-box;
	}
	.text {
		display: block;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.icon {
		display: inline-flex;
		flex: none;
	}
	.trace {
		display: block;
		overflow: visible;
	}
	.ring-gauge {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
	}
	.ring-gauge svg {
		grid-area: 1 / 1;
	}
	.center {
		grid-area: 1 / 1;
		display: flex;
		flex-direction: column;
		align-items: center;
	}
	.track {
		width: 100%;
		border-radius: 9999px;
		overflow: hidden;
		flex: none;
	}
	.chart {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		min-height: 2.5rem;
	}
	.bars {
		display: flex;
		align-items: flex-end;
		gap: 4px;
		flex: 1;
		min-height: 0;
	}
	.column {
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		align-items: center;
		flex: 1;
		height: 100%;
		min-width: 0;
	}
	.bar {
		width: 100%;
		border-radius: 4px 4px 2px 2px;
	}
	.value {
		font-size: 11px;
		margin-bottom: 2px;
	}
	.curve-frame {
		position: relative;
		flex: 1;
		width: 100%;
		min-height: 0;
	}
	.curve {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		overflow: visible;
	}
	.ticks {
		display: flex;
		gap: 4px;
	}
	.ticks span {
		flex: 1;
		min-width: 0;
		text-align: center;
		font-size: 11px;
		white-space: nowrap;
		overflow: hidden;
	}
	/* Les rangs ne s'étirent pas : une case reste carrée. */
	.points {
		display: grid;
		align-content: start;
		align-items: start;
		min-width: 0;
	}
	/* Une case carrée sans aspect-ratio : la marge haute en % suit la largeur. */
	.case {
		position: relative;
		display: block;
		padding-top: 100%;
	}
	.mark {
		position: absolute;
		inset: 0;
	}
</style>
