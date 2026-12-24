<script lang="ts">
	// Une brique d'un widget, et ses enfants. Le cœur a vérifié l'arbre
	// (types, bornes, contraste) : ici on le dessine, en HTML et SVG simples,
	// ce que Servo sait rendre (pas de -webkit-line-clamp ni d'aspect-ratio).
	import Brick from './Brick.svelte';
	import NamedIcon from '../NamedIcon.svelte';
	import type { IconWeight } from '#lib/icon.js';
	import { art, artWidth } from './art.js';
	import { frame as frameOf, color as colorOf, drawn, flex, WEIGHTS, time, fillStyle as fillOf, fontStyle, placeStyle, smooth, type Look, type WidgetNode } from './widget.js';
	import { n as number } from '#lib/svg-number.js';

	let { node, now, look }: { node: WidgetNode; now: number; look: Look } = $props();

	const frame = (n: WidgetNode, fallback = {}) => frameOf(look, n, fallback);
	const color = (p: unknown, fallback?: string) => colorOf(look, p, fallback);
	const fillStyle = (p: unknown) => fillOf(look, p);

	const num = (k: string, d: number) => (typeof node[k] === 'number' ? (node[k] as number) : d);
	const kids = $derived(node.children ?? []);

	// Le texte : une ligne coupée par « … », ou plusieurs lignes bornées en hauteur.
	function text(n: WidgetNode): string {
		const size = typeof n.size === 'number' ? n.size : 15;
		const lines = typeof n.lines === 'number' ? n.lines : 0;
		const leading = size >= 48 ? 1.05 : size >= 28 ? 1.1 : 1.25;
		const s = [
			`font-size: ${size}px`,
			`line-height: ${leading}`,
			...fontStyle(n.font ?? look.font, WEIGHTS[(n.weight as string) ?? 'regular'] ?? 400),
			`color: ${color(n.color)}`,
			`text-align: ${n.align === 'end' ? 'right' : n.align === 'center' ? 'center' : 'left'}`
		];
		if (size >= 34) s.push('letter-spacing: -0.02em');
		if (n.tabular) s.push('font-variant-numeric: tabular-nums');
		if (n.strike) s.push('text-decoration: line-through');
		if (lines === 1) s.push('white-space: nowrap', 'overflow: hidden', 'text-overflow: ellipsis');
		else if (lines > 1) s.push(`max-height: ${(lines * size * leading).toFixed(1)}px`, 'overflow: hidden');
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
		if (node.type !== 'chart') return { points: [], goal: null };
		const d = node.data as number[];
		const lo = typeof node.min === 'number' ? node.min : Math.min(0, ...d, num('goal', 0));
		const hi = typeof node.max === 'number' ? node.max : Math.max(...d, num('goal', -Infinity));
		const span = hi - lo || 1;
		const place = (v: number) => Math.max(0, Math.min(1, (v - lo) / span));
		return { points: d.map(place), goal: typeof node.goal === 'number' ? place(node.goal) : null };
	});
	const curve = $derived(
		smooth(series.points.map((v, i) => [(i / Math.max(1, series.points.length - 1)) * 100, 100 - v * 100]))
	);
	/** Le point marqué d'une courbe (`highlight`), en % du cadre. */
	const mark = $derived.by(() => {
		const i = node.highlight;
		if (typeof i !== 'number' || series.points[i] === undefined) return null;
		return { x: (i / Math.max(1, series.points.length - 1)) * 100, y: 100 - series.points[i] * 100 };
	});
	/** Les parts d'un camembert, en tracés (du haut, dans le sens horaire). */
	const slices = $derived.by(() => {
		if (node.kind !== 'pie') return [];
		const d = (node.data as number[]).map((v) => Math.max(0, v));
		const sum = d.reduce((a, b) => a + b, 0) || 1;
		let from = 0;
		return d.map((v) => {
			// Une part entière : juste sous un tour, sinon l'arc est vide.
			const to = from + Math.min(v / sum, 0.9999);
			const at = (t: number) => `${(50 + 48 * Math.sin(t * 2 * Math.PI)).toFixed(2)} ${(50 - 48 * Math.cos(t * 2 * Math.PI)).toFixed(2)}`;
			const path = `M50 50 L${at(from)} A48 48 0 ${to - from > 0.5 ? 1 : 0} 1 ${at(to)} Z`;
			from = to;
			return path;
		});
	});
	const shade = (i: number) => [1, 0.72, 0.44, 0.24][i] ?? 0.24;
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
		<div class="z" style="{frame(node)}" data-hit={shortcutKey}>
			{#each kids as c, i (i)}
				<div class="layer" style={placeStyle(c, node.align)}><Brick node={c} {now} {look} /></div>
			{/each}
		</div>
	{:else}
		<div
			class="stack"
			data-hit={shortcutKey}
			style="flex-direction: {dir === 'h' ? 'row' : 'column'}; gap: {num('gap', 0)}px; align-items: {flex(node.align ?? 'stretch')}; justify-content: {flex(node.justify ?? 'start')}; {frame(node)}"
		>
			{#each kids as c, i (i)}<Brick node={c} {now} {look} />{/each}
		</div>
	{/if}
{:else if node.type === 'grid'}
	<div class="tile-grid" data-hit={shortcutKey} style="grid-template-columns: repeat({num('columns', 2)}, minmax(0, 1fr)); gap: {num('gap', 0)}px; {frame(node)}">
		{#each kids as c, i (i)}<Brick node={c} {now} {look} />{/each}
	</div>
{:else if node.type === 'spacer'}
	<div style="flex: {num('grow', 1)} 1 0; {frame(node)}" data-hit={shortcutKey}></div>
{:else if node.type === 'text'}
	<span class="text" style="{text(node)}; {frame(node)}" data-hit={shortcutKey}>{node.text}</span>
{:else if node.type === 'time'}
	<span class="text" style="{text(node)}; {frame(node)}" data-hit={shortcutKey}>{time(node.at as number, node.style ?? 'countdown', now)}</span>
{:else if node.type === 'icon'}
	<span class="icon" style={frame(node)} data-hit={shortcutKey}>
		<NamedIcon
			name={node.name as string}
			weight={node.weight as IconWeight | undefined}
			size={num('size', 20)}
			color={color(node.color)}
			second={node.fill ? color(node.fill) : undefined}
		/>
	</span>
{:else if node.type === 'art'}
	{@const name = node.name as string}
	{@const size = num('size', 96)}
	{@const w = artWidth(name)}
	<svg class="art" data-hit={shortcutKey} width={(size * w) / 100} height={size} viewBox="0 0 {w} 100" style={frame(node)} data-n={id}>{@html art(name, node.value as number | undefined, look.bright ? color('text') : undefined)}</svg>
{:else if node.type === 'drawing'}
	{@const [w, h] = (node.box as [number, number] | undefined) ?? [100, 100]}
	{@const cover = node.fit === 'cover'}
	{@const size = num('size', 96)}
	<svg
		class={cover ? 'cover' : 'art'}
		data-hit={shortcutKey}
		width={cover ? undefined : (size * w) / h}
		height={cover ? undefined : size}
		viewBox="0 0 {w} {h}"
		preserveAspectRatio={cover ? 'xMidYMid slice' : undefined}
		fill={color('text')}
		style={frame(node, cover ? { width: '100%', height: '100%' } : {})}
		data-n={id}>{@html drawn(look, node.svg, `d${id}`)}</svg
	>
{:else if node.type === 'shape'}
	<div
		data-hit={shortcutKey}
		style="background: {fillStyle(node.fill) ?? 'transparent'}; {node.stroke ? `border: ${num('stroke_width', 1)}px solid ${color(node.stroke)};` : ''} border-radius: {node.shape === 'circle' ? '50%' : node.shape === 'capsule' ? '9999px' : '0'}; box-sizing: border-box; {frame(node, { width: '100%', height: '100%' })}"
	></div>
{:else if node.type === 'path'}
	<svg class="trace" data-hit={shortcutKey} viewBox="0 0 100 100" preserveAspectRatio="none" style={frame(node, { width: '100%', height: '100%' })} data-n={id}>
		<path
			d={trace(node.d)}
			fill={node.fill ? color(node.fill) : 'none'}
			stroke={node.stroke ? color(node.stroke) : 'none'}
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
	<div class="ring-gauge" data-hit={shortcutKey} style="width: {size}px; height: {size}px; {frame(node)}">
		<svg width={size} height={size} viewBox="0 0 {size} {size}" data-n={id}>
			<circle cx={size / 2} cy={size / 2} {r} fill="none" stroke={color(node.track, 'track')} stroke-width={thickness} />
			<circle
				cx={size / 2}
				cy={size / 2}
				{r}
				fill="none"
				stroke={color(node.color, 'accent')}
				stroke-width={thickness}
				stroke-linecap="round"
				stroke-dasharray="{(num('value', 0) * turn).toFixed(2)} {turn.toFixed(2)}"
				transform="rotate(-90 {size / 2} {size / 2})"
			/>
		</svg>
		{#if kids.length > 0}
			<div class="center">{#each kids as c, i (i)}<Brick node={c} {now} {look} />{/each}</div>
		{/if}
	</div>
{:else if node.type === 'bar'}
	{@const thickness = num('thickness', 6)}
	{@const steps = Math.min(31, Math.floor(num('steps', 0)))}
	{@const full = fillStyle(node.color) ?? color('accent')}
	{@const empty = fillStyle(node.track) ?? color('track')}
	{#if steps > 1}
		<div class="steps" data-hit={shortcutKey} style="height: {thickness}px; {frame(node)}">
			{#each { length: steps } as _, i (i)}
				<div style="background: {i < Math.round(num('value', 0) * steps) ? full : empty}"></div>
			{/each}
		</div>
	{:else}
		<div class="track" data-hit={shortcutKey} style="height: {thickness}px; background: {empty}; {frame(node)}">
			<div style="width: {(num('value', 0) * 100).toFixed(1)}%; height: 100%; border-radius: 9999px; background: {full}"></div>
		</div>
	{/if}
{:else if node.type === 'chart'}
	{@const labels = (node.labels as string[] | undefined) ?? []}
	{@const c = color(node.color, 'accent')}
	<div class="chart" data-hit={shortcutKey} style="{frame(node, { height: '100%' })}; color: {color('muted')}">
		{#if node.kind === 'pie'}
			<!-- Des parts, de la plus forte à la plus pâle, la légende est au widget. -->
			<div class="pie">
				<svg width="100%" height="100%" viewBox="0 0 100 100" data-n={id}>
					{#each slices as p, i (i)}<path d={p} fill={c} fill-opacity={shade(i)}/>{/each}
				</svg>
			</div>
		{:else if (node.kind ?? 'bars') === 'bars'}
			<div class="bars">
				{#if series.goal !== null}<div class="goal" style="bottom: {series.goal * 100}%"></div>{/if}
				{#each series.points as v, i (i)}
					<div class="column" style="opacity: {typeof node.highlight === 'number' && node.highlight !== i ? 0.4 : 1}">
						{#if node.values}<span class="value">{figure((node.data as number[])[i])}</span>{/if}
						<div class="bar" style="height: {Math.max(2, v * 100).toFixed(1)}%; background: {fillStyle(node.color) ?? c}"></div>
					</div>
				{/each}
			</div>
		{:else}
			<!-- Servo donne à un <svg> en flex sa taille intrinsèque : il remplit
			     une boîte placée en absolu. -->
			<div class="curve-frame">
				<svg class="curve" width="100%" height="100%" viewBox="0 0 100 100" preserveAspectRatio="none" data-n={id}>
					{#if node.kind === 'area'}
						<path d="{curve} L100 100 L0 100 Z" fill={c} fill-opacity="0.2" />
					{/if}
					<path d={curve} fill="none" stroke={c} stroke-width="3" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke" />
				</svg>
				{#if series.goal !== null}<div class="goal" style="bottom: {series.goal * 100}%"></div>{/if}
				{#if mark}<span class="mark-dot" style="left: {mark.x}%; top: {mark.y}%; background: {c}; border-color: {color('text')}"></span>{/if}
			</div>
		{/if}
		{#if labels.length > 0 && node.kind !== 'pie'}
			<div class="ticks">
				{#each labels as l, i (i)}<span>{l}</span>{/each}
			</div>
		{/if}
	</div>
{:else if node.type === 'dots'}
	{@const data = node.data as (number | null)[]}
	{@const full = color(node.color, 'accent')}
	{@const empty = color(node.empty, 'track')}
	<div class="points" data-hit={shortcutKey} style="grid-template-columns: repeat({num('columns', Math.min(7, data.length))}, minmax(0, 1fr)); gap: {num('gap', 3)}px; {frame(node)}">
		{#each data as v, i (i)}
			<span class="case">
				{#if v !== null}
					<span
						class="mark"
						style="background: {v > 0 ? full : empty}; opacity: {v > 0 ? Math.max(0.3, v) : 1}; border-radius: {node.shape === 'square' ? '22%' : '50%'}; {node.today === i ? `box-shadow: 0 0 0 2px ${color('text')};` : ''}"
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
		grid-template-columns: minmax(0, 1fr);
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
	.cover {
		display: block;
		overflow: hidden;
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
	.art {
		display: block;
		flex: none;
		overflow: visible;
	}
	.pie {
		flex: 1;
		min-height: 0;
	}
	.pie svg {
		display: block;
	}
	.steps {
		display: flex;
		gap: 5px;
		width: 100%;
		flex: none;
	}
	.steps > div {
		flex: 1;
		border-radius: 9999px;
	}
	.goal {
		position: absolute;
		left: 0;
		right: 0;
		border-top: 2px dashed currentColor;
		opacity: 0.6;
	}
	.mark-dot {
		position: absolute;
		width: 11px;
		height: 11px;
		margin: -6px 0 0 -6px;
		box-sizing: border-box;
		border: 2.5px solid;
		border-radius: 50%;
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
		position: relative;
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
		border-radius: 6px;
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
